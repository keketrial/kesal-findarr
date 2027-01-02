//! Plex : bibliothèques, présence, épisodes.
use crate::http::{client, is_unreachable, send, AppError, Res};
use crate::i18n::{t, tf};
use crate::matching::*;
use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

pub struct Plex {
    cache: Mutex<HashMap<String, (Instant, Vec<Entry>)>>,
}

async fn get(base: &str, token: &str, path: &str, params: &[(&str, &str)]) -> Res<Value> {
    send(client().get(format!("{base}{path}")).query(params).header("X-Plex-Token", token.trim()).header("Accept", "application/json"), 15_000).await?.json()
}

fn container(v: &Value) -> &Value {
    &v["MediaContainer"]
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(|a| a.as_slice()).unwrap_or(&[])
}

fn file_of(media: &Value, key: &str) -> String {
    arr(media, "Part").first().and_then(|p| p["file"].as_str()).map(String::from).unwrap_or_else(|| format!("{key}-{media}"))
}

/// Un « Media » de Plex : poids, qualité, codec et pistes audio (ces dernières absentes des listes d'épisodes).
fn owned_of(media: &Value) -> Owned {
    let parts = arr(media, "Part");
    let bytes: f64 = parts.iter().filter_map(|p| p["size"].as_f64()).sum();
    let streams: Vec<&Value> = parts.iter().flat_map(|p| arr(p, "Stream")).collect();
    let audio = streams.iter().filter(|s| as_i64(&s["streamType"]) == Some(2)).filter_map(|s| s["languageCode"].as_str().map(String::from)).collect();
    let hdr = streams.iter().any(|s| matches!(s["colorTrc"].as_str(), Some("smpte2084" | "arib-std-b67")) || truthy(s.get("DOVIPresent")));
    let (mut w, mut h) = (as_i64(&media["width"]).unwrap_or(0), as_i64(&media["height"]).unwrap_or(0));
    if w == 0 && h == 0 {
        (w, h) = match media["videoResolution"].as_str() { Some("4k") => (3840, 2160), Some("1080") => (1920, 1080), Some("720") => (1280, 720), Some(_) => (640, 480), None => (0, 0) };
    }
    Owned::new(w, h, media["videoCodec"].as_str().unwrap_or(""), bytes, audio, hdr)
}

impl Plex {
    pub fn new() -> Self {
        Plex { cache: Mutex::new(HashMap::new()) }
    }

    /// Oublie la bibliothèque gardée en mémoire : un fichier vient d'y arriver.
    pub fn forget(&self) {
        self.cache.lock().unwrap().clear();
    }

    /// Contenu de toutes les bibliothèques d'un type, avec l'identifiant TMDB que Plex connaît pour chaque fiche.
    /// Gardé 60 s en mémoire : une seule requête par bibliothèque au lieu d'une par recherche.
    pub async fn library(&self, base: &str, token: &str, tv: bool) -> Res<Vec<Entry>> {
        let key = format!("{base}|{}", if tv { "tv" } else { "movie" });
        if let Some((at, items)) = self.cache.lock().unwrap().get(&key) {
            if at.elapsed().as_secs() < 60 {
                return Ok(items.clone());
            }
        }
        let sections = get(base, token, "/library/sections", &[]).await?;
        let want = if tv { "show" } else { "movie" };
        let mut items = Vec::new();
        for section in arr(container(&sections), "Directory").iter().filter(|s| s["type"].as_str() == Some(want)) {
            let all = get(base, token, &format!("/library/sections/{}/all", js_str(&section["key"])), &[("includeGuids", "1")]).await?;
            for m in arr(container(&all), "Metadata") {
                let g = arr(m, "Guid").iter().filter_map(|g| g["id"].as_str()).find(|id| id.starts_with("tmdb://"));
                items.push(Entry {
                    rating_key: s(m, "ratingKey").map(String::from),
                    title: m["title"].as_str().unwrap_or("").to_string(),
                    original_title: s(m, "originalTitle").map(String::from),
                    year: as_i64(&m["year"]),
                    tmdb: g.map(|g| g[7..].to_string()),
                });
            }
        }
        self.cache.lock().unwrap().insert(key, (Instant::now(), items.clone()));
        Ok(items)
    }

    async fn find(&self, base: &str, token: &str, q: &Query) -> Res<Option<Entry>> {
        let lib = self.library(base, token, q.tv).await?;
        Ok(find_in(&lib, q.tmdb_id.as_deref(), &q.titles, q.year.as_deref(), q.tv).cloned())
    }

    pub async fn check(&self, base: &str, token: &str, q: &Query) -> Res<Map<String, Value>> {
        let mut r = self.check0(base, token, q).await?;
        r.entry("present").or_insert(json!(true));
        Ok(r)
    }

    async fn check0(&self, base: &str, token: &str, q: &Query) -> Res<Map<String, Value>> {
        let run = async {
            let Some(found) = self.find(base, token, q).await? else {
                let mut m = Map::new();
                m.insert("available".into(), json!(false));
                m.insert("present".into(), json!(false));
                m.insert("detail".into(), json!(if q.tv { t("Série absente de {srv}") } else { t("Pas sur {srv}") }));
                return Ok(m);
            };
            if !q.tv {
                let mut m = Map::new();
                m.insert("ratingKey".into(), json!(found.rating_key));
                m.insert("available".into(), json!(true));
                m.insert("detail".into(), json!(t("Film présent sur {srv}")));
                return Ok(m);
            }
            // Numéros réels des épisodes présents de la saison demandée (le nombre seul ne dit pas LESQUELS manquent).
            let mut eps: HashMap<String, Vec<i64>> = HashMap::new();
            if let Some(season) = q.season.as_deref().filter(|s| !s.is_empty()) {
                let key = found.rating_key.clone().unwrap_or_default();
                let seasons = get(base, token, &format!("/library/metadata/{key}/children"), &[]).await?;
                let wanted = js_number(season);
                if let Some(sn) = arr(container(&seasons), "Metadata").iter().find(|x| js_num(&x["index"]) == wanted) {
                    let kids = get(base, token, &format!("/library/metadata/{}/children", js_str(&sn["ratingKey"])), &[]).await?;
                    eps.insert(season.to_string(), arr(container(&kids), "Metadata").iter().filter_map(|e| as_i64(&e["index"])).collect());
                }
            }
            Ok::<_, AppError>(check_series(&found, &eps, q))
        };
        run.await.map_err(|e: AppError| AppError::new(tf("Erreur {srv} : {msg}", &[("msg", &e.msg)])))
    }

    /// Qualité, codec et poids des exemplaires d'un film.
    pub async fn versions(&self, base: &str, token: &str, q: &Query) -> Res<Vec<Owned>> {
        let lib = self.library(base, token, false).await?;
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for found in all_matching(&lib, q.tmdb_id.as_deref(), &q.titles, q.year.as_deref(), false) {
            let Some(key) = found.rating_key.as_deref() else { continue };
            let full = get(base, token, &format!("/library/metadata/{key}"), &[]).await?;
            for media in arr(container(&full), "Metadata").iter().flat_map(|m| arr(m, "Media")) {
                // le même fichier vu par deux bibliothèques n'est montré qu'une fois
                if seen.insert(file_of(media, key)) {
                    out.push(owned_of(media));
                }
            }
        }
        Ok(out)
    }

    /// Les épisodes d'une saison (ou un seul), regroupés par qualité et codec.
    pub async fn season_versions(&self, base: &str, token: &str, q: &Query, season: i64, episode: Option<i64>) -> Res<Vec<Owned>> {
        let lib = self.library(base, token, true).await?;
        let mut eps: std::collections::BTreeMap<i64, Owned> = Default::default();
        let mut files = std::collections::HashSet::new();
        for found in all_matching(&lib, q.tmdb_id.as_deref(), &q.titles, q.year.as_deref(), true) {
            let Some(key) = found.rating_key.as_deref() else { continue };
            let seasons = get(base, token, &format!("/library/metadata/{key}/children"), &[]).await?;
            let Some(sn) = arr(container(&seasons), "Metadata").iter().find(|x| as_i64(&x["index"]) == Some(season)) else { continue };
            let kids = get(base, token, &format!("/library/metadata/{}/children", js_str(&sn["ratingKey"])), &[]).await?;
            let list: Vec<&Value> = arr(container(&kids), "Metadata").iter().filter(|e| as_i64(&e["index"]).is_some_and(|n| episode.is_none_or(|w| w == n))).collect();
            // La liste d'une saison ne dit ni le HDR ni les langues : on relit les fiches complètes, toutes ensemble.
            let mut full: HashMap<String, Value> = HashMap::new();
            for some in list.chunks(100) {
                let ids = some.iter().map(|e| js_str(&e["ratingKey"])).filter(|k| !k.is_empty()).collect::<Vec<_>>().join(",");
                if ids.is_empty() {
                    continue;
                }
                match get(base, token, &format!("/library/metadata/{ids}"), &[]).await {
                    Ok(r) => full.extend(arr(container(&r), "Metadata").iter().map(|m| (js_str(&m["ratingKey"]), m.clone()))),
                    Err(e) => eprintln!("plex : détail des épisodes illisible, liste simple utilisée ({})", e.msg),
                }
            }
            for e in list {
                let Some(n) = as_i64(&e["index"]) else { continue };
                let key = js_str(&e["ratingKey"]);
                let media = full.get(&key).and_then(|m| arr(m, "Media").first()).or_else(|| arr(e, "Media").first());
                if let (Some(media), std::collections::btree_map::Entry::Vacant(slot)) = (media, eps.entry(n)) {
                    let mut own = owned_of(media);
                    if !files.insert(file_of(media, &format!("{key}-{n}"))) {
                        own.weightless(); // fichier double (E01-E02) : son poids ne compte qu'une fois
                    }
                    slot.insert(own);
                }
            }
        }
        Ok(group_episodes(eps.into_values().collect()))
    }

    /// Épisodes présents sur Plex pour chaque saison d'une série : { present, ratingKey, seasons: { 1: 8, 2: 3 } }
    pub async fn seasons(&self, base: &str, token: &str, titles: &[String], tmdb_id: Option<&str>) -> Res<SeasonsOnServer> {
        let q = Query { tmdb_id: tmdb_id.map(String::from), titles: titles.to_vec(), tv: true, ..Default::default() };
        let Some(found) = self.find(base, token, &q).await? else { return Ok(SeasonsOnServer::default()) };
        let kids = get(base, token, &format!("/library/metadata/{}/children", found.rating_key.clone().unwrap_or_default()), &[]).await?;
        let mut seasons = HashMap::new();
        for k in arr(container(&kids), "Metadata") {
            if let Some(i) = as_i64(&k["index"]).filter(|i| *i > 0) {
                seasons.insert(i, as_i64(&k["leafCount"]).unwrap_or(0));
            }
        }
        Ok(SeasonsOnServer { present: true, rating_key: found.rating_key, seasons })
    }

    /// La plus haute saison présente de chaque série (par ratingKey) : une seule demande par bibliothèque.
    pub async fn tops(&self, base: &str, token: &str) -> Res<HashMap<String, i64>> {
        let sections = get(base, token, "/library/sections", &[]).await?;
        let mut out: HashMap<String, i64> = HashMap::new();
        for section in arr(container(&sections), "Directory").iter().filter(|s| s["type"].as_str() == Some("show")) {
            let all = get(base, token, &format!("/library/sections/{}/all", js_str(&section["key"])), &[("type", "3")]).await?;
            for m in arr(container(&all), "Metadata") {
                let top = out.entry(js_str(&m["parentRatingKey"])).or_default();
                *top = (*top).max(as_i64(&m["index"]).unwrap_or(0));
            }
        }
        Ok(out)
    }

    /// Identifiant du serveur Plex (nécessaire pour construire un lien direct vers une fiche).
    pub async fn identity(&self, base: &str, token: &str) -> Res<String> {
        let r = send(client().get(format!("{base}/identity")).header("X-Plex-Token", token.trim()).header("Accept", "application/json"), 8_000).await?.json()?;
        Ok(js_str(&r["MediaContainer"]["machineIdentifier"]))
    }

    /// Présence simple (oui / non + lien) d'une longue liste de films et séries : une seule lecture de la bibliothèque.
    pub async fn presence(&self, base: &str, token: &str, items: &[Value]) -> Res<Vec<Value>> {
        let (movies, shows) = futures::try_join!(self.library(base, token, false), self.library(base, token, true))?;
        Ok(presence_in(&movies, &shows, items))
    }

    /// Test de connexion : le token est vérifié en lisant les bibliothèques (l'adresse /identity ne le demande pas).
    pub async fn ping(&self, base: &str, token: &str) -> Res<String> {
        match get(base, token, "/library/sections", &[]).await {
            Ok(r) => {
                let n = arr(container(&r), "Directory").len();
                Ok(tf(if n > 1 { "{n} bibliothèques" } else { "{n} bibliothèque" }, &[("n", &n)]))
            }
            Err(e) => {
                if e.status == Some(401) {
                    return Err(AppError::new(t("Plex refuse ce token (⚙️ Réglages).")));
                }
                if is_unreachable(&e) {
                    return Err(AppError::new(tf("Plex injoignable ({url}) : vérifiez l'adresse.", &[("url", &base)])));
                }
                Err(AppError::new(tf("Erreur Plex : {msg}", &[("msg", &e.msg)])))
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SeasonsOnServer {
    pub present: bool,
    pub rating_key: Option<String>,
    pub seasons: HashMap<i64, i64>,
}
