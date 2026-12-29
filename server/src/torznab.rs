//! Client Torznab (le protocole des indexeurs lus par Prowlarr / Jackett / Sonarr / Radarr) :
//!   recherche : GET {URL}/api?t=search|movie|tvsearch&q=...&apikey=CLE   → flux RSS/XML
//!   fichier   : le <link> de chaque résultat (contient déjà la clé)
use crate::http::{client, is_unreachable, send, AppError, Res};
use crate::i18n::{t, tf};
use crate::util::*;
use indexmap::IndexMap;
use regex::Regex;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, RwLock};
use std::time::Duration;

const MAX_LINKS: usize = 3000;
/// Films (2xxx) et séries (5xxx) : le reste d'un indexeur (musique, livres, jeux, logiciels…) n'a rien à faire ici.
const VIDEO: &str = "2000,5000";
static RE_NOT_VIDEO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(flac|mp3|m4a|m4b|ogg|wma|soundtrack|discographie|audiobook|epub|mobi|azw3|pdf|cbr|cbz)\b").unwrap());
static RE_VIDEO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b([0-9]{3,4}[pi]|4k|uhd|[xh]\.?26[45]|hevc|avc|av1|xvid|divx|blu-?ray|b[dr]rip|dvd\w*|web-?(dl|rip)|hdtv|hdrip|mkv|mp4|avi|s[0-9]{1,2}(e[0-9]{1,3})?)\b").unwrap());

/// Est-ce une vidéo ? La catégorie tranche ; si l'indexeur n'en donne pas (ou « autre »), on lit le nom.
fn is_video(categories: &[String], name: &str) -> bool {
    let has = |a: u32, z: u32| categories.iter().filter_map(|c| c.trim().parse::<u32>().ok()).any(|c| (a..=z).contains(&c));
    if has(2000, 2999) || has(5000, 5999) {
        return true;
    }
    !has(1000, 7999) && (RE_VIDEO.is_match(name) || !RE_NOT_VIDEO.is_match(name))
}

#[derive(Debug, Clone)]
pub struct Release {
    pub id: String,
    pub name: String,
    pub size: f64,
    pub seeders: f64,
    pub tmdbid: String,
}

#[derive(Debug, Clone)]
struct Link {
    link: String,
    name: String,
    size: f64,
    /// La clé et le nom de l'indexeur qui a donné ce lien : la clé d'un indexeur ne part jamais chez un autre.
    token: String,
    site: String,
}

/// Une entrée du flux : champs utiles seulement.
struct Item {
    title: String,
    link: Option<String>,
    enclosure_url: Option<String>,
    enclosure_length: Option<String>,
    size: Option<String>,
    pub_date: Option<String>,
    /// Un indexeur peut en donner plusieurs (la générale, la précise, la sienne).
    categories: Vec<String>,
    attrs: HashMap<String, String>,
}

pub struct Torznab {
    name: RwLock<String>,
    /// id (court, côté navigateur) → lien de téléchargement + nom. Le navigateur ne fournit jamais d'URL : pas de SSRF.
    links: Mutex<IndexMap<String, Link>>,
    /// Pause entre deux tentatives après un « 429 » (réglable pour les tests).
    pub retry_unit: Duration,
}

pub struct Feed {
    pub items: Vec<FeedItem>,
    pub complete: bool,
}

pub struct FeedItem {
    pub date: i64,
    pub tmdbid: String,
    pub kind: &'static str,
}

#[derive(Default, Clone)]
pub struct Opts {
    pub kind_tv: bool,
    pub season: Option<String>,
    pub episode: Option<String>,
    pub tmdb_id: Option<String>,
}

impl Torznab {
    pub fn new() -> Self {
        let unit = std::env::var("TORZNAB_RETRY_MS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(1000);
        Torznab { name: RwLock::new("Indexeur".into()), links: Mutex::new(IndexMap::new()), retry_unit: Duration::from_millis(unit) }
    }

    pub fn configure(&self, name: &str) {
        if !name.is_empty() {
            *self.name.write().unwrap() = name.to_string();
        }
    }
    pub fn name(&self) -> String {
        self.name.read().unwrap().clone()
    }

    /// Messages clairs plutôt qu'une erreur technique quand l'indexeur n'est pas encore réglé.
    fn need_config(&self, base: &str, token: &str) -> Res<()> {
        if base.is_empty() || token.is_empty() {
            return Err(AppError::new(tf("{site} n'est pas configuré : renseignez son adresse et sa clé API dans ⚙️ Réglages.", &[("site", &self.name())])));
        }
        Ok(())
    }

    fn api(base: &str) -> String {
        format!("{}/api", base.trim_end_matches('/'))
    }

    fn unreachable_err(&self, base: &str, e: &AppError) -> Option<AppError> {
        is_unreachable(e).then(|| AppError::new(tf("{site} injoignable ({url}) : vérifiez l'adresse (le domaine est peut-être bloqué par votre DNS).", &[("site", &self.name()), ("url", &base)])))
    }

    fn too_many_message(&self) -> String {
        tf("{site} limite les demandes (trop rapprochées) : réessayez dans une minute.", &[("site", &self.name())])
    }

    /// Les indexeurs limitent le rythme des demandes (429) : on patiente puis on réessaie, au lieu d'échouer tout de suite.
    async fn patient<F, Fut, T>(&self, mut request: F) -> Res<T>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Res<T>>,
    {
        let mut attempt = 0u32;
        loop {
            match request().await {
                Ok(v) => return Ok(v),
                Err(e) => {
                    let wait = match e.retry_after {
                        Some(a) if a > 0.0 => a,
                        _ => 5.0 * (attempt as f64 + 1.0),
                    };
                    if e.status != Some(429) || attempt >= 2 || wait > 30.0 {
                        return Err(e);
                    }
                    tokio::time::sleep(self.retry_unit.mul_f64(wait)).await;
                    attempt += 1;
                }
            }
        }
    }

    async fn query_page(&self, base: &str, token: &str, params: &[(&str, String)], offset: usize) -> Res<Vec<Item>> {
        let resp = self
            .patient(|| {
                let mut q: Vec<(String, String)> = params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
                q.push(("apikey".into(), token.into()));
                q.push(("limit".into(), "100".into()));
                q.push(("offset".into(), offset.to_string()));
                q.push(("extended".into(), "1".into()));
                let rb = client()
                    .get(Self::api(base))
                    .query(&q)
                    .header("Accept", "application/xml,text/xml,*/*")
                    .header("Authorization", format!("Bearer {token}"));
                send(rb, 20_000)
            })
            .await?;
        self.parse(&resp.text())
    }

    fn parse(&self, xml: &str) -> Res<Vec<Item>> {
        // Une page web au lieu d'un flux : l'adresse est celle du site, pas celle de l'indexeur (Prowlarr sans son numéro, par exemple).
        let not_a_feed = || AppError { msg: t("la réponse n'est pas celle d'un indexeur Torznab (adresse incorrecte ?)"), code: Some("NOTTORZNAB"), ..Default::default() };
        let doc = roxmltree::Document::parse_with_options(xml, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() })
            .map_err(|_| not_a_feed())?;
        let root = doc.root_element();
        if root.tag_name().name().eq_ignore_ascii_case("html") {
            return Err(not_a_feed());
        }
        if root.tag_name().name() == "error" {
            let code = root.attribute("code").and_then(|c| c.parse::<i64>().ok()).unwrap_or(0);
            let desc = root.attribute("description").filter(|d| !d.is_empty()).map(|d| d.to_string()).unwrap_or_else(|| tf("Erreur Torznab {code}", &[("code", &code)]));
            return Err(AppError { msg: desc, torznab: Some(code), ..Default::default() });
        }
        let channel = root.children().find(|n| n.is_element() && n.tag_name().name() == "channel");
        let Some(channel) = channel else { return Ok(vec![]) };
        let text_of = |n: roxmltree::Node, name: &str| -> Option<String> {
            n.children().find(|c| c.is_element() && c.tag_name().name() == name).map(|c| c.text().unwrap_or("").to_string())
        };
        Ok(channel
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "item")
            .map(|n| {
                let mut attrs = HashMap::new();
                let mut categories = Vec::new();
                for a in n.children().filter(|c| c.is_element() && c.tag_name().name() == "attr") {
                    if let (Some(k), Some(v)) = (a.attribute("name"), a.attribute("value")) {
                        if k == "category" {
                            categories.push(v.to_string());
                        }
                        attrs.insert(k.to_string(), v.to_string());
                    }
                }
                if categories.is_empty() {
                    categories.extend(text_of(n, "category"));
                }
                let enc = n.children().find(|c| c.is_element() && c.tag_name().name() == "enclosure");
                Item {
                    title: text_of(n, "title").unwrap_or_default(),
                    link: text_of(n, "link").filter(|l| !l.is_empty()),
                    enclosure_url: enc.and_then(|e| e.attribute("url")).filter(|u| !u.is_empty()).map(|u| u.to_string()),
                    enclosure_length: enc.and_then(|e| e.attribute("length")).map(|u| u.to_string()),
                    size: text_of(n, "size").filter(|l| !l.is_empty()),
                    pub_date: text_of(n, "pubDate"),
                    categories,
                    attrs,
                }
            })
            .collect())
    }

    fn to_release(&self, item: &Item, base: &str, token: &str) -> Option<Release> {
        if !is_video(&item.categories, &item.title) {
            return None;
        }
        // <enclosure> = le fichier .torrent (API « t=get ») ; <link> n'est que la page web du torrent.
        let link = item.enclosure_url.clone().or_else(|| item.link.clone())?;
        let link = {
            let b = url::Url::parse(base).ok();
            let mut u = match &b {
                Some(b) => b.join(&link).ok()?,
                None => url::Url::parse(&link).ok()?,
            };
            if !u.query_pairs().any(|(k, _)| k == "apikey") {
                u.query_pairs_mut().append_pair("apikey", token);
            }
            u.to_string()
        };
        let id: String = hex::encode(Sha1::digest(link.as_bytes())).chars().take(16).collect();
        let size = num_of(item.attrs.get("size").map(|s| s.as_str()).filter(|s| !s.is_empty()).or(item.size.as_deref()).or(item.enclosure_length.as_deref()));
        {
            let mut links = self.links.lock().unwrap();
            if links.len() >= MAX_LINKS {
                links.shift_remove_index(0);
            }
            links.insert(id.clone(), Link { link, name: item.title.clone(), size, token: token.to_string(), site: self.name() });
        }
        Some(Release {
            id,
            name: item.title.clone(),
            size,
            seeders: num_of(item.attrs.get("seeders").map(|s| s.as_str()).filter(|s| !s.is_empty())),
            tmdbid: item.attrs.get("tmdbid").filter(|s| !s.is_empty()).cloned().unwrap_or_default(),
        })
    }

    fn map_error(&self, base: &str, e: AppError, with_unreachable: bool) -> AppError {
        if e.is_auth() || matches!(e.torznab, Some(c) if (100..200).contains(&c)) {
            return AppError::new(tf("Clé API {site} invalide ou expirée", &[("site", &self.name())]));
        }
        if e.status == Some(429) {
            return AppError::new(self.too_many_message());
        }
        if with_unreachable {
            if let Some(u) = self.unreachable_err(base, &e) {
                return u;
            }
        }
        AppError::new(tf("Erreur {site} : {msg}", &[("site", &self.name()), ("msg", &e.msg)]))
    }

    /// Recherche (tmdbId → recherche exacte, sans texte).
    pub async fn search_releases(&self, base: &str, token: &str, q: &str, opts: &Opts) -> Res<Vec<Release>> {
        self.need_config(base, token)?;
        let r: Res<Vec<Item>> = async {
            let tv = opts.kind_tv;
            let mut params: Vec<(&str, String)> = vec![("t", if tv { "tvsearch" } else { "movie" }.into())];
            match &opts.tmdb_id {
                Some(i) if !i.is_empty() => params.push(("tmdbid", i.clone())),
                // Par titre, certains indexeurs renvoient aussi la bande originale ou le livre du même nom.
                _ => params.extend([("q", q.to_string()), ("cat", VIDEO.into())]),
            }
            if tv {
                if let Some(s) = opts.season.as_ref().filter(|s| !s.is_empty()) {
                    params.push(("season", s.clone()));
                }
                if let Some(e) = opts.episode.as_ref().filter(|s| !s.is_empty()) {
                    params.push(("ep", e.clone()));
                }
            }
            let first = self.query_page(base, token, &params, 0).await;
            match first {
                Ok(mut items) => {
                    // Saison entière : au-delà de 100 résultats on lit les pages suivantes, sinon des épisodes sembleraient manquer.
                    if tv && opts.season.as_deref().map(|s| !s.is_empty()).unwrap_or(false) && opts.episode.as_deref().map(|s| s.is_empty()).unwrap_or(true) {
                        let mut offset = 100;
                        let mut last = items.len();
                        while last == 100 && offset < 500 {
                            let page = self.query_page(base, token, &params, offset).await?;
                            last = page.len();
                            items.extend(page);
                            offset += 100;
                        }
                    }
                    Ok(items)
                }
                // Fonction spécialisée absente (code 202/203) : recherche générale avec SxxExx dans le texte.
                Err(e) if matches!(e.torznab, Some(202) | Some(203)) => {
                    let suffix = if tv && opts.season.as_deref().map(|s| !s.is_empty()).unwrap_or(false) {
                        format!(" S{}{}", pad2(opts.season.as_deref().unwrap()), opts.episode.as_deref().filter(|e| !e.is_empty()).map(|e| format!("E{}", pad2(e))).unwrap_or_default())
                    } else {
                        String::new()
                    };
                    self.query_page(base, token, &[("t", "search".into()), ("q", format!("{q}{suffix}")), ("cat", VIDEO.into())], 0).await
                }
                Err(e) => Err(e),
            }
        }
        .await;
        match r {
            Ok(items) => Ok(items.iter().filter_map(|i| self.to_release(i, base, token)).collect()),
            Err(e) => Err(self.map_error(base, e, true)),
        }
    }

    /// Toutes les releases d'une série (toutes saisons) : 100 par page, jusqu'à 1000.
    pub async fn list_series(&self, base: &str, token: &str, tmdb_id: &str) -> Res<Vec<Release>> {
        self.need_config(base, token)?;
        let r: Res<Vec<Item>> = async {
            let mut out = Vec::new();
            let mut offset = 0;
            while offset < 1000 {
                let items = self.query_page(base, token, &[("t", "tvsearch".into()), ("tmdbid", tmdb_id.to_string())], offset).await?;
                let n = items.len();
                out.extend(items);
                if n < 100 {
                    break;
                }
                offset += 100;
            }
            Ok(out)
        }
        .await;
        match r {
            Ok(items) => Ok(items.iter().filter_map(|i| self.to_release(i, base, token)).collect()),
            Err(e) => Err(self.map_error(base, e, true)),
        }
    }

    /// Flux des derniers ajouts (le « RSS ») : films (catégories 2xxx) et séries (5xxx), 100 par page.
    /// Renvoie ce qui est plus récent que `since` ; complete = false si on n'a pas pu remonter jusque-là.
    pub async fn latest(&self, base: &str, token: &str, since: i64) -> Res<Feed> {
        self.need_config(base, token)?;
        let r: Res<Feed> = async {
            let mut out = Vec::new();
            for page in 0..5 {
                let items = self.query_page(base, token, &[("t", "search".into()), ("cat", VIDEO.into())], page * 100).await?;
                // Certains ajouts gardent une vieille date au milieu des récents : on ne s'arrête que si la fin de la page est déjà connue.
                let known = items.iter().rev().take(10).filter(|i| i.pub_date.as_deref().map(parse_date_ms).unwrap_or(0) <= since).count();
                let reached = items.len() < 100 || known > 5;
                for i in &items {
                    let date = i.pub_date.as_deref().map(parse_date_ms).unwrap_or(0);
                    if date <= since || !is_video(&i.categories, &i.title) {
                        continue;
                    }
                    let tv = i.categories.iter().any(|c| c.len() == 4 && c.starts_with('5'));
                    out.push(FeedItem { date, tmdbid: i.attrs.get("tmdbid").filter(|s| !s.is_empty()).cloned().unwrap_or_default(), kind: if tv { "tv" } else { "movie" } });
                }
                if reached {
                    return Ok(Feed { items: out, complete: true });
                }
            }
            Ok(Feed { items: out, complete: false })
        }
        .await;
        r.map_err(|e| self.map_error(base, e, true))
    }

    /// Indexeur de secours : le nom à noter sur les liens qu'il vient de donner (pour les messages d'erreur).
    pub fn label(&self, releases: &[Release], site: &str) {
        let mut links = self.links.lock().unwrap();
        for r in releases {
            if let Some(l) = links.get_mut(&r.id) {
                l.site = site.to_string();
            }
        }
    }

    pub async fn get_release_file(&self, id: &str) -> Res<Vec<u8>> {
        let found = self.links.lock().unwrap().get(id).cloned();
        let Some(Link { link, token, site, .. }) = found else { return Err(AppError::new(t("Résultat expiré : relancez la recherche puis cliquez sur Récupérer."))) };
        let r = self
            .patient(|| send(client().get(&link).header("Authorization", format!("Bearer {token}")), 30_000))
            .await;
        match r {
            Ok(resp) => {
                // Un vrai .torrent commence par « d » (bencode) ; sinon c'est une page ou une erreur.
                if resp.body.is_empty() || resp.body[0] != 0x64 {
                    return Err(AppError::new(tf("Erreur récupération du fichier : {msg}", &[("msg", &t("la réponse n'est pas un fichier .torrent"))])));
                }
                Ok(resp.body)
            }
            Err(e) => {
                if e.is_auth() {
                    return Err(AppError::new(tf("Clé API {site} invalide ou expirée", &[("site", &site)])));
                }
                if e.status == Some(429) {
                    return Err(AppError::new(tf("{site} limite les demandes (trop rapprochées) : réessayez dans une minute.", &[("site", &site)])));
                }
                if is_unreachable(&e) {
                    return Err(AppError::new(tf("{site} injoignable ({url}) : vérifiez l'adresse (le domaine est peut-être bloqué par votre DNS).", &[("site", &site), ("url", &url::Url::parse(&link).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default())])));
                }
                Err(AppError::new(tf("Erreur récupération du fichier : {msg}", &[("msg", &e.msg)])))
            }
        }
    }

    /// Nom et taille d'une release vue récemment (pour l'historique).
    pub fn release_info(&self, id: &str) -> (String, f64) {
        match self.links.lock().unwrap().get(id) {
            Some(l) => (l.name.clone(), l.size),
            None => (id.to_string(), 0.0),
        }
    }

    /// Test de connexion : la fiche « caps » de l'indexeur (sans recherche), qui exige quand même une clé valide.
    pub async fn ping(&self, base: &str, token: &str) -> Res<()> {
        self.need_config(base, token)?;
        match self.query_page(base, token, &[("t", "caps".into())], 0).await {
            Ok(_) => Ok(()),
            Err(e) => {
                if e.is_auth() || matches!(e.torznab, Some(c) if (100..200).contains(&c)) {
                    return Err(AppError::new(tf("Clé API {site} invalide ou expirée", &[("site", &self.name())])));
                }
                if let Some(u) = self.unreachable_err(base, &e) {
                    return Err(u);
                }
                if e.status == Some(404) || e.code == Some("NOTTORZNAB") {
                    return Err(AppError::new(tf("{site} : adresse incorrecte. Avec Prowlarr, elle se termine par le numéro de l'indexeur : http://prowlarr:9696/1/", &[("site", &self.name())])));
                }
                Err(AppError::new(tf("Erreur {site} : {msg}", &[("site", &self.name()), ("msg", &e.msg)])))
            }
        }
    }
}

/// `Number(texte || 0)` : un texte illisible donne 0 ici (NaN n'a pas de sens pour une taille).
fn num_of(v: Option<&str>) -> f64 {
    let n = v.map(js_number).unwrap_or(0.0);
    if n.is_nan() { 0.0 } else { n }
}

#[cfg(test)]
mod tests {
    use super::is_video;

    #[test]
    fn seules_les_videos_sont_gardees() {
        let v = |cats: &[&str], n: &str| is_video(&cats.iter().map(|c| c.to_string()).collect::<Vec<_>>(), n);
        // la catégorie tranche, même quand le nom parle d'autre chose
        assert!(!v(&["3010"], "Artiste.Le.Film.Original.Motion.Picture.Soundtrack.2026.FLAC"));
        assert!(!v(&["7020"], "Un.Livre.2018") && !v(&["4050"], "Un.Jeu.1080p") && !v(&["6010"], "X.1080p"));
        for c in ["2000", "2030", "2070", "5000", "5070", "5080"] {
            assert!(v(&[c], "Titre.FLAC"), "film, documentaire, série, animé, émission : {c}");
        }
        assert!(v(&["100123", "2040"], "Titre") && !v(&["100123", "3010"], "Titre"), "catégorie propre au site : la générale compte");
        // sans catégorie utile : le nom
        for n in ["Film.2020.1080p.BluRay.FLAC.x264", "Film.2020", "Film.FRENCH.DVDRip.XviD.MP3", "Serie.S01E02.FLAC"] {
            assert!(v(&[], n) && v(&["8000"], n), "{n}");
        }
        for n in ["Artiste.Album.WEB.2021.FLAC.[16bit]", "Roman.2018.FR.[EPUB]", "Roman.2022.[M4B.128.kbps]", "BD.T01.CBZ"] {
            assert!(!v(&[], n) && !v(&["100123"], n), "{n}");
        }
    }
}
