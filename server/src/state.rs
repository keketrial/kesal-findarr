//! État partagé de l'application : réglages, services, petits caches.
use crate::pushes::{Event, Note, Pushes};
use crate::alerts::Alerts;
use crate::auth::Auth;
use crate::history::History;
use crate::http::Res;
use crate::i18n::{self, t, tf};
use crate::jellyfin::Jellyfin;
use crate::matching::{Entry, Owned, Query};
use crate::countries::Countries;
use crate::mylist::MyList;
use crate::plexlink::PlexLinks;
use crate::plex::{Plex, SeasonsOnServer};
use crate::downloader::{Conf as DlConf, Downloader, Kind as DlKind};
use crate::qbit::Added;
use crate::release;
use crate::requests::Requests;
use crate::store::*;
use crate::tmdb::{Tmdb, TvDetails};
use crate::torznab::{Feed, Opts, Release, Torznab};
use crate::util::*;
use crate::watch::{Deps, Watcher};
use async_trait::async_trait;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Instant;

pub const MAX_BACKUPS: usize = 3;
/// Le serveur de médias met un moment à voir un fichier qui vient d'être rangé : on regarde souvent au début, puis de moins en moins
/// (secondes entre deux essais, 10 minutes en tout).
const FILED_CHECKS: [u64; 6] = [10, 20, 30, 60, 180, 300];

pub struct AppState {
    pub config: RwLock<Value>,
    pub config_file: PathBuf,
    pub tmdb: Tmdb,
    pub torznab: Torznab,
    pub dl: &'static Downloader,
    pub plex: Plex,
    pub jellyfin: Jellyfin,
    pub history: Arc<History>,
    pub journal: crate::journal::Journal,
    pub seasons: crate::seasons::Seasons,
    pub requests: Requests,
    /// Titres demandés qui viennent d'être rangés → numéro du dernier rangement (voir `announce_filed`).
    pub filed: Mutex<std::collections::HashMap<String, u64>>,
    pub mylist: MyList,
    pub countries: Countries,
    pub plexlinks: PlexLinks,
    pub pushes: Arc<Pushes>,
    pub auth: Auth,
    pub watcher: OnceLock<Arc<Watcher>>,
    pub alerts: OnceLock<Alerts>,
    pub rangement: OnceLock<Arc<crate::rangement::api::AppState>>,
    pub cache: Mutex<IndexMap<String, (Instant, Value)>>,
    pub health: Mutex<Option<(i64, Value)>>,
    pub port: Mutex<crate::port::Port>,
    pub trust: crate::net::Trust,
    pub static_dir: Option<PathBuf>,
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

fn obj(pairs: Vec<(&str, Option<String>)>) -> Value {
    let mut m = Map::new();
    for (k, v) in pairs {
        if let Some(v) = v {
            m.insert(k.to_string(), Value::String(v));
        }
    }
    Value::Object(m)
}

/// Réglages de départ, tirés des variables d'environnement.
pub fn config_from_env() -> Value {
    let mut cfg = Map::new();
    cfg.insert("indexer".into(), obj(vec![("name", env("INDEXER_NAME")), ("url", env("INDEXER_URL")), ("key", env("INDEXER_KEY"))]));
    cfg.insert(
        "qbittorrent".into(),
        obj(vec![
            ("url", env("QBIT_URL")),
            ("user", env("QBIT_USER")),
            ("pass", env("QBIT_PASS")),
            // Vide = le dossier par défaut du client (détecté et affiché dans les réglages) : rien à deviner au premier lancement.
            ("savepath", env("QBIT_SAVEPATH")),
            ("category", Some(env("QBIT_CATEGORY").unwrap_or_else(|| "arr".into()))),
        ]),
    );
    if let Some(d) = env("DOWNLOADER") {
        cfg.insert("downloader".into(), json!(d)); // 'qbittorrent' (défaut) | 'transmission' | 'deluge' | 'folder'
    }
    if let Some(p) = env("DOWNLOAD_PATHS") {
        cfg.insert("downloadPaths".into(), json!(p)); // « chemin vu par le client = chemin sur cette machine », un par ligne
    }
    if let Some(f) = env("DOWNLOAD_FOLDER") {
        cfg.insert("downloadFolder".into(), json!(f)); // client « folder » : dossier où déposer les .torrent
    }
    if let Some(m) = env("MEDIA_SERVER") {
        cfg.insert("mediaServer".into(), json!(m)); // 'plex' | 'jellyfin' ; vide = celui qui est renseigné
    }
    if let Some(l) = env("RELEASE_LANG") {
        cfg.insert("releaseLang".into(), json!(l)); // 'fr' (défaut) | 'vostfr' | 'any'
    }
    if let Some(u) = env("PUBLIC_URL") {
        cfg.insert("publicUrl".into(), json!(u)); // adresse à donner aux invités (message d'invitation)
    }
    cfg.insert("plex".into(), obj(vec![("url", env("PLEX_URL")), ("token", env("PLEX_TOKEN"))]));
    cfg.insert("jellyfin".into(), obj(vec![("url", env("JELLYFIN_URL")), ("key", env("JELLYFIN_KEY"))]));
    cfg.insert("tmdb".into(), obj(vec![("key", env("TMDB_KEY")), ("language", env("TMDB_LANGUAGE")), ("region", env("TMDB_REGION"))]));
    let f = |k: &str, d: f64| env(k).map(|v| js_number(&v)).filter(|n| !n.is_nan() && *n != 0.0).unwrap_or(d);
    cfg.insert("downloadSpeedMbps".into(), num(f("DOWNLOAD_SPEED_MBPS", 100.0)));
    cfg.insert("processingTimeSeconds".into(), num(f("PROCESSING_TIME_SECONDS", 120.0)));
    Value::Object(cfg)
}

/// Fusionne en ignorant les champs vides / NaN (le formulaire ne doit pas écraser le .env par du vide).
pub fn merge_defined(target: &mut Value, patch: &Value) {
    let Some(p) = patch.as_object() else { return };
    if !target.is_object() {
        *target = json!({});
    }
    for (k, v) in p {
        if k == "__proto__" || k == "constructor" || k == "prototype" {
            continue;
        }
        if v.is_object() {
            let mut sub = target.get(k).filter(|x| x.is_object()).cloned().unwrap_or_else(|| json!({}));
            merge_defined(&mut sub, v);
            target[k] = sub;
        } else if !(v.is_null() || v.as_str() == Some("") || v.as_f64().map(|f| f.is_nan()).unwrap_or(false)) {
            target[k] = v.clone();
        }
    }
}

const TMDB_BY_LANG: [(&str, &str, &str); 3] = [("fr", "fr-FR", "FR"), ("en", "en-US", "US"), ("es", "es-ES", "ES")];

impl AppState {
    pub fn new(config: Value, config_file: PathBuf, data_dir: &Path, auth: Auth, trust: crate::net::Trust, static_dir: Option<PathBuf>) -> Arc<Self> {
        let dir = |name: &str, var: &str| std::env::var(var).map(PathBuf::from).unwrap_or_else(|_| data_dir.join(name));
        let state = Arc::new(AppState {
            config: RwLock::new(config),
            config_file,
            tmdb: Tmdb::new(),
            torznab: Torznab::new(),
            dl: &crate::downloader::SHARED,
            plex: Plex::new(),
            jellyfin: Jellyfin::new(),
            history: Arc::new(History::new(dir("history.json", "HISTORY_FILE"))),
            journal: crate::journal::Journal::new(dir("sessions.log", "SESSIONS_FILE")),
            seasons: crate::seasons::Seasons::new(dir("seasons.json", "SEASONS_FILE")),
            requests: Requests::new(dir("requests.json", "REQUESTS_FILE")),
            filed: Default::default(),
            mylist: MyList::new(dir("mylist.json", "MYLIST_FILE")),
            countries: Countries::new(dir("countries.json", "COUNTRIES_FILE")),
            plexlinks: PlexLinks::new(dir("plexlinks.json", "PLEXLINKS_FILE")),
            pushes: Arc::new(Pushes::new(dir("notify.json", "NOTIFY_FILE"))),
            auth,
            watcher: OnceLock::new(),
            alerts: OnceLock::new(),
            rangement: OnceLock::new(),
            cache: Mutex::new(IndexMap::new()),
            health: Mutex::new(None),
            port: Mutex::new(crate::port::Port::default()),
            trust,
            static_dir,
        });
        state.mylist.prune(&state.auth.guest_ids());
        state.countries.prune(&[state.auth.guest_ids(), vec![crate::pushes::OWNER.into()]].concat());
        state.plexlinks.prune(&state.auth.guest_ids());
        state.pushes.prune(&state.auth.guest_ids());
        if let Some(l) = state.cfg("lang").filter(|l| !l.is_empty()) {
            i18n::set_lang(&l);
        }
        state.apply_settings();
        let deps: Arc<dyn Deps> = Arc::new(LiveDeps { state: state.clone() });
        let watcher = Watcher::new(dir("watchlist.json", "WATCH_FILE"), deps.clone());
        let alerts = Alerts::new(watcher.clone(), deps, dir("alerts.json", "ALERTS_FILE"));
        let _ = state.watcher.set(watcher);
        let _ = state.alerts.set(alerts);
        state
    }

    pub fn watcher(&self) -> &Arc<Watcher> {
        self.watcher.get().expect("suivi")
    }
    pub fn alerts(&self) -> &Alerts {
        self.alerts.get().expect("alertes")
    }

    // ---- réglages

    /// Valeur d'un réglage (« indexer.url ») : texte, ou chaîne vide s'il n'est pas renseigné.
    /// Réglages du client de téléchargement choisi (les champs sont les mêmes pour tous : clés `qbittorrent.*`).
    pub fn dl_conf(&self) -> DlConf {
        let category = self.c("qbittorrent.category");
        DlConf {
            kind: DlKind::parse(&self.c("downloader")),
            url: self.c("qbittorrent.url").trim().trim_end_matches('/').to_string(),
            user: self.c("qbittorrent.user"),
            pass: self.c("qbittorrent.pass"),
            savepath: self.c("qbittorrent.savepath"),
            category: if category.is_empty() { "arr".into() } else { category },
            folder: self.c("downloadFolder"),
        }
    }

    /// Dossier où le client enregistre, tel que LE CLIENT le voit : celui des réglages, sinon son dossier par défaut (dernière détection,
    /// valable seulement pour le client et l'adresse où elle a été faite). Le booléen dit s'il vient de la détection.
    pub fn client_dir(&self) -> (String, bool) {
        let conf = self.dl_conf();
        if conf.kind == DlKind::Folder {
            return (String::new(), false);
        }
        let set = crate::paths::trim(conf.savepath.trim()).to_string();
        if !set.is_empty() {
            return (set, false);
        }
        if self.c("qbittorrent.detectedFor") == format!("{}|{}", conf.kind.id(), conf.url) {
            (self.c("qbittorrent.detectedDir"), true)
        } else {
            (String::new(), true)
        }
    }

    /// Demande au client son dossier par défaut (seulement si aucun dossier n'est imposé dans les réglages). Vrai si la valeur a changé.
    pub async fn detect_client_dir(&self) -> bool {
        let conf = self.dl_conf();
        if conf.kind == DlKind::Folder || conf.url.is_empty() || !conf.savepath.trim().is_empty() {
            return false;
        }
        let dir = match tokio::time::timeout(std::time::Duration::from_secs(6), self.dl.default_dir(&conf)).await {
            Ok(Ok(d)) if !d.is_empty() => d,
            _ => return false, // client injoignable : on garde la dernière valeur connue
        };
        let key = format!("{}|{}", conf.kind.id(), conf.url);
        if self.c("qbittorrent.detectedDir") == dir && self.c("qbittorrent.detectedFor") == key {
            return false;
        }
        {
            let mut cfg = self.config.write().unwrap();
            if !cfg["qbittorrent"].is_object() {
                cfg["qbittorrent"] = json!({});
            }
            cfg["qbittorrent"]["detectedDir"] = json!(dir);
            cfg["qbittorrent"]["detectedFor"] = json!(key);
        }
        let _ = self.save_config();
        true
    }

    pub fn c(&self, path: &str) -> String {
        self.cfg(path).unwrap_or_default()
    }

    pub fn cfg(&self, path: &str) -> Option<String> {
        let cfg = self.config.read().unwrap();
        let mut v = &*cfg;
        for part in path.split('.') {
            v = v.get(part)?;
        }
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(_) => Some(js_str(v)),
            _ => None,
        }
    }

    pub fn cfg_num(&self, key: &str, default: f64) -> f64 {
        self.config.read().unwrap().get(key).map(js_num).filter(|n| !n.is_nan() && *n != 0.0).unwrap_or(default)
    }

    /// Le propriétaire a-t-il demandé à garder un journal de ses sessions ?
    pub fn logs_sessions(&self) -> bool {
        self.config.read().unwrap()["sessionLog"] == true
    }

    pub fn save_config(&self) -> std::io::Result<()> {
        let v = self.config.read().unwrap().clone();
        write_json(&self.config_file, &v, true)
    }

    /// Serveur de médias : Plex ou Jellyfin, facultatif. Sans adresse ni identifiants, tout est simplement « pas dessus ».
    pub fn active_server(&self) -> Option<&'static str> {
        let p = !self.c("plex.url").is_empty() && !self.c("plex.token").is_empty();
        let j = !self.c("jellyfin.url").is_empty() && !self.c("jellyfin.key").is_empty();
        match self.c("mediaServer").as_str() {
            "jellyfin" => j.then_some("jellyfin"),
            "plex" => p.then_some("plex"),
            _ => {
                if p { Some("plex") } else if j { Some("jellyfin") } else { None } // pas de choix explicite : celui qui est configuré (Plex d'abord)
            }
        }
    }

    /// Langue des titres et pays des plateformes : ceux saisis, sinon ceux qui vont avec la langue de l'interface.
    pub fn apply_settings(&self) {
        i18n::set_srv(match self.active_server() { Some("jellyfin") => "Jellyfin", _ => "Plex" });
        let lang = i18n::get_lang();
        let (_, language, region) = TMDB_BY_LANG.iter().find(|(l, _, _)| *l == lang).copied().unwrap_or(TMDB_BY_LANG[1]);
        release::set_lang_pref(&self.c("releaseLang"));
        let name = self.c("indexer.name");
        self.torznab.configure(&if name.is_empty() { t("Indexeur") } else { name });
        let (tl, tr) = (self.c("tmdb.language"), self.c("tmdb.region"));
        self.tmdb.configure(if tl.is_empty() { language } else { &tl }, if tr.is_empty() { region } else { &tr });
    }

    /// Langue des titres TMDB réellement utilisée par l'appli (réglage explicite, sinon celle de l'interface). Le Rangement la reprend :
    /// une seule langue pour toute l'appli.
    pub fn tmdb_language(&self) -> String {
        let l = self.c("tmdb.language");
        if !l.is_empty() {
            return l;
        }
        let lang = i18n::get_lang();
        TMDB_BY_LANG.iter().find(|(k, _, _)| *k == lang).copied().unwrap_or(TMDB_BY_LANG[1]).1.to_string()
    }

    pub fn tmdb_key(&self) -> String {
        self.c("tmdb.key")
    }

    pub fn indexer(&self) -> (String, String) {
        (self.c("indexer.url"), self.c("indexer.key"))
    }

    // ---- indexeurs : le principal, puis ceux de secours
    //
    // Un indexeur de secours n'est interrogé que si le principal est en erreur (ou, si l'option est cochée, s'il ne trouve rien).
    // Le premier qui a des résultats l'emporte. Pour une recherche par numéro TMDB, on n'accepte d'un secours que les résultats qui
    // portent CE numéro : un site qui l'ignore renverrait n'importe quoi, et le suivi automatique le téléchargerait.

    /// Indexeurs de secours complets (nom, adresse, clé), dans l'ordre.
    pub fn backup_indexers(&self) -> Vec<(String, String, String)> {
        let cfg = self.config.read().unwrap();
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").trim().to_string();
        cfg["indexerBackups"]
            .as_array()
            .map(|a| a.iter().map(|b| (text(b, "name"), text(b, "url"), text(b, "key"))).filter(|(_, u, k)| !u.is_empty() && !k.is_empty()).take(MAX_BACKUPS).collect())
            .unwrap_or_default()
    }

    fn search_when_empty(&self) -> bool {
        self.config.read().unwrap()["indexerSearchEmpty"].as_bool() == Some(true)
    }

    async fn with_backups<F, Fut>(&self, tmdb_id: Option<&str>, ask: F) -> Res<Vec<Release>>
    where
        F: Fn(String, String) -> Fut,
        Fut: std::future::Future<Output = Res<Vec<Release>>>,
    {
        let (url, key) = self.indexer();
        let first = ask(url, key).await;
        if matches!(&first, Ok(r) if !r.is_empty() || !self.search_when_empty()) {
            return first;
        }
        let mut answered = false;
        for (i, (name, url, key)) in self.backup_indexers().into_iter().enumerate() {
            let Ok(mut found) = ask(url, key).await else { continue };
            answered = true;
            if let Some(id) = tmdb_id {
                found.retain(|r| r.tmdbid == id);
            }
            if !found.is_empty() {
                self.torznab.label(&found, &if name.is_empty() { tf("Indexeur de secours {n}", &[("n", &(i + 1))]) } else { name });
                return Ok(found);
            }
        }
        // Le principal est en panne mais un secours a répondu « rien » : ce n'est pas une erreur.
        if answered && first.is_err() {
            return Ok(vec![]);
        }
        first
    }

    pub async fn search_releases(&self, title: &str, opts: &Opts) -> Res<Vec<Release>> {
        let id = opts.tmdb_id.as_deref().filter(|i| !i.is_empty());
        self.with_backups(id, |u, k| async move { self.torznab.search_releases(&u, &k, title, opts).await }).await
    }

    /// Aucun indexeur n'est réglé, pas même un secours : rien ne peut être cherché ni téléchargé.
    pub fn no_indexer(&self) -> bool {
        let (url, key) = self.indexer();
        (url.is_empty() || key.is_empty()) && self.backup_indexers().is_empty()
    }

    /// Les versions d'un titre : par son numéro TMDB (exact, la plupart des indexeurs le gèrent), sinon par ses noms (français et original),
    /// en écartant les résultats d'un autre numéro. Le booléen dit s'il a fallu chercher par le nom.
    pub async fn releases_of(&self, titles: &[String], year: Option<&str>, opts: &Opts) -> Res<(Vec<Release>, bool)> {
        let mine = |r: &Release| opts.tmdb_id.as_ref().map(|id| r.tmdbid.is_empty() || r.tmdbid == *id).unwrap_or(true);
        if opts.tmdb_id.is_some() {
            let found: Vec<Release> = self.search_releases(titles.first().map(|t| t.as_str()).unwrap_or(""), opts).await?.into_iter().filter(mine).collect();
            if !found.is_empty() {
                return Ok((found, false));
            }
        }
        let queries: Vec<String> = titles.iter().map(|t| if opts.kind_tv { t.clone() } else { format!("{t} {}", year.unwrap_or("")).trim().to_string() }).collect();
        let by_name = Opts { tmdb_id: None, ..opts.clone() };
        let batches = futures::future::try_join_all(queries.iter().map(|q| self.search_releases(q, &by_name))).await?;
        let mut seen = std::collections::HashSet::new();
        Ok((batches.into_iter().flatten().filter(|r| seen.insert(r.id.clone())).filter(mine).collect(), true))
    }

    pub async fn list_series(&self, tmdb_id: &str) -> Res<Vec<Release>> {
        self.with_backups(Some(tmdb_id), |u, k| async move { self.torznab.list_series(&u, &k, tmdb_id).await }).await
    }

    /// Flux des derniers ajouts : celui du principal, sinon (en panne) celui du premier secours qui répond.
    pub async fn latest_releases(&self, since: i64) -> Res<Feed> {
        let (url, key) = self.indexer();
        let first = self.torznab.latest(&url, &key, since).await;
        if first.is_err() {
            for (_, url, key) in self.backup_indexers() {
                if let Ok(feed) = self.torznab.latest(&url, &key, since).await {
                    return Ok(feed);
                }
            }
        }
        first
    }

    // ---- serveur de médias (Plex ou Jellyfin)

    pub async fn media_presence(&self, items: &[Value]) -> Res<Vec<Value>> {
        match self.active_server() {
            None => Ok(items.iter().map(|_| json!({ "present": false })).collect()),
            Some("plex") => self.plex.presence(&self.c("plex.url"), &self.c("plex.token"), items).await,
            Some(_) => self.jellyfin.presence(&self.c("jellyfin.url"), &self.c("jellyfin.key"), items).await,
        }
    }

    /// Les demandes des invités dont le titre est maintenant sur le serveur de médias sont fermées toutes seules (elles n'ont plus de raison
    /// de rester « en attente »). Ne ferme que sur une réponse positive : serveur injoignable ou bibliothèque vide = on ne touche à rien.
    pub async fn sweep_requests(&self) -> usize {
        if self.active_server().is_none() {
            return 0;
        }
        let pending = self.requests.open_items(100);
        if pending.is_empty() {
            return 0;
        }
        let here = self.arrived(&pending).await;
        let ids: Vec<String> = pending.iter().zip(here).filter(|(_, h)| *h).map(|(r, _)| r.id.clone()).collect();
        let (closed, arrived) = self.requests.close_present(&ids);
        for r in arrived {
            self.tell_requesters(&r, t("C'est disponible !"), tf("{title} est maintenant sur {srv}.", &[("title", &r.label())]));
        }
        closed
    }

    /// Un titre vient d'être rangé (« movie438631 ») : l'invité qui l'attendait est prévenu sans attendre le balayage des 10 minutes.
    pub fn filed(self: &Arc<Self>, key: String) {
        if self.requests.expecting(&key).is_empty() {
            return;
        }
        let st = self.clone();
        tokio::spawn(async move { st.announce_filed(&key, &FILED_CHECKS.map(std::time::Duration::from_secs)).await });
    }

    /// Prévient dès que le serveur de médias montre le titre. Sans serveur, ou s'il ne le reconnaît toujours pas à la fin, le rangement
    /// suffit pour un titre entier ; des saisons précises, elles, doivent avoir été vues au complet.
    pub async fn announce_filed(&self, key: &str, waits: &[std::time::Duration]) {
        let turn = {
            let mut filed = self.filed.lock().unwrap();
            let n = filed.entry(key.to_string()).or_default();
            *n += 1;
            *n
        };
        if self.active_server().is_some() {
            for w in waits {
                tokio::time::sleep(*w).await;
                if self.filed.lock().unwrap().get(key) != Some(&turn) {
                    return; // un autre épisode du même titre vient d'être rangé : il prend la suite
                }
                self.plex.forget();
                self.jellyfin.forget();
                self.sweep_requests().await;
                if self.requests.expecting(key).is_empty() {
                    return;
                }
            }
        }
        let ids: Vec<String> = self.requests.expecting(key).into_iter().filter(|r| r.seasons.is_empty()).map(|r| r.id).collect();
        for r in self.requests.close_present(&ids).1 {
            self.tell_requesters(&r, t("C'est disponible !"), tf("« {title} » est arrivé dans la bibliothèque.", &[("title", &r.label())]));
        }
    }

    /// Pour chaque demande : ce qui est demandé est-il sur le serveur de médias ? Dans le doute (serveur ou TMDB injoignable) : non.
    pub async fn arrived(&self, list: &[crate::requests::Request]) -> Vec<bool> {
        let whole: Vec<Value> = list.iter().filter(|r| r.seasons.is_empty()).map(|r| r.item()).collect();
        let found = if whole.is_empty() { vec![] } else { self.media_presence(&whole).await.unwrap_or_default() };
        let mut found = found.iter().map(|f| f["present"].as_bool() == Some(true));
        let mut out = Vec::with_capacity(list.len());
        for r in list {
            out.push(if r.seasons.is_empty() {
                found.next().unwrap_or(false)
            } else {
                matches!(self.missing_seasons(&r.title, &r.tmdb_id).await, Ok((true, missing)) if !r.seasons.iter().any(|n| missing.contains(n)))
            });
        }
        out
    }

    /// Une série sur le serveur de médias : (présente, saisons déjà diffusées qui y manquent en tout ou partie).
    pub async fn missing_seasons(&self, title: &str, tmdb_id: &str) -> Res<(bool, Vec<i64>)> {
        let (key, titles) = (self.tmdb_key(), [title.to_string()]);
        let (details, there) = futures::join!(self.tmdb.tv_details(&key, tmdb_id), self.media_seasons(&titles, Some(tmdb_id)));
        let (details, there) = (details?, there?);
        let missing = details.seasons.iter().filter(|s| !s.upcoming && s.aired > 0 && there.seasons.get(&s.number).copied().unwrap_or(0) < s.aired).map(|s| s.number).collect();
        Ok((there.present, missing))
    }

    /// Prévient sur leurs appareils les invités qui ont fait cette demande.
    pub fn tell_requesters(&self, r: &crate::requests::Request, title: String, body: String) {
        for by in &r.by {
            self.pushes.guest(&by.id, Note { title: title.clone(), body: body.clone(), url: "/#search" });
        }
    }

    /// Numéros des épisodes d'une saison déjà sur le serveur de médias (vide dans le doute).
    pub async fn have_episodes(&self, titles: &[String], tmdb_id: &str, season: i64, aired: i64) -> Vec<i64> {
        let q = Query { titles: titles.to_vec(), tv: true, tmdb_id: Some(tmdb_id.to_string()), season: Some(season.to_string()), expected_episodes: Some(aired.to_string()), ..Default::default() };
        self.media_check(&q).await.ok().and_then(|m| m.get("haveEpisodes").and_then(|h| h.as_array().map(|a| a.iter().filter_map(as_i64).collect()))).unwrap_or_default()
    }

    /// Note un envoi au client de téléchargement ; ce qu'on savait des demandes du même titre est à revérifier.
    pub fn log_sent(&self, entry: Value) {
        let (key, name) = (js_str(&entry["key"]), js_str(&entry["name"]));
        self.history.add(entry);
        if key.is_empty() {
            return self.forget_checks(); // titre inconnu : dans le doute, toutes les demandes
        }
        let tag = format!(":{key}:");
        let offers = |v: &Value| v["items"].as_array().is_some_and(|l| l.iter().any(|x| x["title"] == name.as_str()));
        self.cache.lock().unwrap().retain(|k, (_, v)| !(k.starts_with("req:") && (k.contains(&tag) || offers(v))));
    }

    /// Les réponses gardées pour les demandes ne valent plus rien (réglages changés…).
    pub fn forget_checks(&self) {
        self.cache.lock().unwrap().retain(|k, _| !k.starts_with("req:"));
    }

    pub async fn media_check(&self, q: &Query) -> Res<Map<String, Value>> {
        match self.active_server() {
            None => {
                let mut m = Map::new();
                m.insert("available".into(), json!(false));
                m.insert("present".into(), Value::Null);
                m.insert("detail".into(), Value::Null);
                m.insert("haveEpisodes".into(), json!([]));
                Ok(m)
            }
            Some("plex") => self.plex.check(&self.c("plex.url"), &self.c("plex.token"), q).await,
            Some(_) => self.jellyfin.check(&self.c("jellyfin.url"), &self.c("jellyfin.key"), q).await,
        }
    }

    pub async fn media_versions(&self, q: &Query) -> Res<Vec<Owned>> {
        match self.active_server() {
            None => Ok(vec![]),
            Some("plex") => self.plex.versions(&self.c("plex.url"), &self.c("plex.token"), q).await,
            Some(_) => self.jellyfin.versions(&self.c("jellyfin.url"), &self.c("jellyfin.key"), q).await,
        }
    }

    pub async fn media_season_versions(&self, q: &Query, season: i64, episode: Option<i64>) -> Res<Vec<Owned>> {
        match self.active_server() {
            None => Ok(vec![]),
            Some("plex") => self.plex.season_versions(&self.c("plex.url"), &self.c("plex.token"), q, season, episode).await,
            Some(_) => self.jellyfin.season_versions(&self.c("jellyfin.url"), &self.c("jellyfin.key"), q, season, episode).await,
        }
    }

    /// Toutes les séries du serveur, et la plus haute saison présente de chacune (par identifiant du serveur).
    pub async fn media_series(&self) -> Res<(Vec<Entry>, std::collections::HashMap<String, i64>)> {
        match self.active_server() {
            None => Ok(Default::default()),
            Some("plex") => {
                let (url, token) = (self.c("plex.url"), self.c("plex.token"));
                futures::try_join!(self.plex.library(&url, &token, true), self.plex.tops(&url, &token))
            }
            Some(_) => {
                let (url, key) = (self.c("jellyfin.url"), self.c("jellyfin.key"));
                futures::try_join!(self.jellyfin.library(&url, &key, true), self.jellyfin.tops(&url, &key))
            }
        }
    }

    pub async fn media_seasons(&self, titles: &[String], id: Option<&str>) -> Res<SeasonsOnServer> {
        match self.active_server() {
            None => Ok(SeasonsOnServer::default()),
            Some("plex") => self.plex.seasons(&self.c("plex.url"), &self.c("plex.token"), titles, id).await,
            Some(_) => self.jellyfin.seasons(&self.c("jellyfin.url"), &self.c("jellyfin.key"), titles, id).await,
        }
    }

    // ---- petit cache mémoire (5 min par défaut) : évite de réinterroger l'indexeur / Plex à chaque recherche

    /// La réponse gardée, si elle a moins de `ttl_ms`.
    pub fn known(&self, key: &str, ttl_ms: u64) -> Option<Value> {
        self.cache.lock().unwrap().get(key).filter(|(at, _)| (at.elapsed().as_millis() as u64) < ttl_ms).map(|(_, v)| v.clone())
    }

    pub async fn cached<F>(&self, key: &str, ttl_ms: u64, f: F) -> Res<Value>
    where
        F: std::future::Future<Output = Res<Value>>,
    {
        if let Some(v) = self.known(key, ttl_ms) {
            return Ok(v);
        }
        let v = f.await?;
        let mut c = self.cache.lock().unwrap();
        c.insert(key.to_string(), (Instant::now(), v.clone()));
        if c.len() > 500 {
            c.shift_remove_index(0);
        }
        Ok(v)
    }
}

/// Ce que le suivi automatique voit du monde extérieur : les vrais services, avec les réglages du moment.
struct LiveDeps {
    state: Arc<AppState>,
}

#[async_trait]
impl Deps for LiveDeps {
    fn site(&self) -> String {
        let n = self.state.c("indexer.name");
        if n.is_empty() { t("Indexeur") } else { n }
    }
    async fn latest(&self, since: i64) -> Res<Feed> {
        self.state.latest_releases(since).await
    }
    async fn search_movie(&self, tmdb_id: &str, title: &str) -> Res<Vec<Release>> {
        self.state.search_releases(title, &Opts { kind_tv: false, tmdb_id: Some(tmdb_id.to_string()), ..Default::default() }).await
    }
    async fn list_series(&self, tmdb_id: &str) -> Res<Vec<Release>> {
        self.state.list_series(tmdb_id).await
    }
    async fn get_file(&self, id: &str) -> Res<Vec<u8>> {
        self.state.torznab.get_release_file(id).await
    }
    async fn qbit_add(&self, buf: &[u8], filename: &str) -> Res<Option<Added>> {
        let s = &self.state;
        s.dl.add(&s.dl_conf(), buf, filename).await
    }
    async fn media_presence(&self, items: &[Value]) -> Res<Vec<Value>> {
        self.state.media_presence(items).await
    }
    async fn media_check(&self, q: &Query) -> Res<Map<String, Value>> {
        self.state.media_check(q).await
    }
    async fn tv_details(&self, id: &str) -> Res<TvDetails> {
        self.state.tmdb.tv_details(&self.state.tmdb_key(), id).await
    }
    fn history_add(&self, entry: Value) {
        self.state.log_sent(entry);
    }
    fn grabbed(&self, label: &str, name: &str) {
        self.state.pushes.owner(Event::Download, Note { title: t("Téléchargement lancé"), body: format!("{label} : {name}"), url: "/#history" });
    }
    fn available(&self, title: &str, what: &str) {
        let body = if what.is_empty() { title.to_string() } else { format!("{title} : {what}") };
        self.state.pushes.owner(Event::Follow, Note { title: t("Disponible au téléchargement"), body, url: "/" });
    }
    async fn progress(&self) -> Option<std::collections::HashMap<String, f64>> {
        let c = self.state.dl_conf();
        if c.kind == crate::downloader::Kind::Folder {
            return None; // un simple dossier de dépôt : le client ne nous dit rien
        }
        let list = self.state.dl.torrents(&c).await.ok()?;
        Some(list.into_iter().map(|t| (t.hash.to_lowercase(), t.progress)).collect())
    }
    fn stuck(&self, text: &str) {
        self.state.pushes.owner(Event::Download, Note { title: t("Téléchargement bloqué"), body: text.to_string(), url: "/#calendar" });
    }
}
