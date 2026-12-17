//! Jellyfin : films, séries, épisodes présents.
use crate::http::{client, is_unreachable, send, AppError, Res};
use crate::i18n::{t, tf};
use crate::matching::*;
use crate::plex::SeasonsOnServer;
use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Instant;

pub struct Jellyfin {
    cache: Mutex<HashMap<String, (Instant, Vec<Entry>)>>,
}

// Jellyfin 12 n'accepte plus X-Emby-Token : l'en-tête Authorization marche sur toutes les versions.
async fn get(base: &str, key: &str, path: &str, params: &[(&str, &str)]) -> Res<Value> {
    let base = base.trim_end_matches('/');
    send(client().get(format!("{base}{path}")).query(params).header("Authorization", format!("MediaBrowser Token=\"{key}\"")).header("Accept", "application/json"), 15_000).await?.json()
}

impl Jellyfin {
    pub fn new() -> Self {
        Jellyfin { cache: Mutex::new(HashMap::new()) }
    }

    /// Tous les films ou toutes les séries, avec l'identifiant TMDB connu de Jellyfin. Gardé 60 s en mémoire.
    pub async fn library(&self, base: &str, key: &str, tv: bool) -> Res<Vec<Entry>> {
        let k = format!("{base}|{}", if tv { "tv" } else { "movie" });
        if let Some((at, items)) = self.cache.lock().unwrap().get(&k) {
            if at.elapsed().as_secs() < 60 {
                return Ok(items.clone());
            }
        }
        let r = get(base, key, "/Items", &[("IncludeItemTypes", if tv { "Series" } else { "Movie" }), ("Recursive", "true"), ("Fields", "ProviderIds,OriginalTitle,ProductionYear"), ("EnableTotalRecordCount", "false")]).await?;
        let items: Vec<Entry> = r["Items"]
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or(&[])
            .iter()
            .map(|m| Entry {
                rating_key: s(m, "Id").map(String::from),
                title: m["Name"].as_str().unwrap_or("").to_string(),
                original_title: s(m, "OriginalTitle").map(String::from),
                year: as_i64(&m["ProductionYear"]),
                tmdb: m["ProviderIds"].get("Tmdb").filter(|v| truthy(Some(v))).map(js_str),
            })
            .collect();
        self.cache.lock().unwrap().insert(k, (Instant::now(), items.clone()));
        Ok(items)
    }

    async fn find(&self, base: &str, key: &str, q: &Query) -> Res<Option<Entry>> {
        let lib = self.library(base, key, q.tv).await?;
        Ok(find_in(&lib, q.tmdb_id.as_deref(), &q.titles, q.year.as_deref(), q.tv).cloned())
    }

    /// Épisodes réellement présents { saison → [numéros] } : on écarte les épisodes « manquants » que Jellyfin peut afficher,
    /// et un fichier double (S01E01-E02) compte pour ses deux épisodes.
    async fn episodes(&self, base: &str, key: &str, series_id: &str) -> Res<HashMap<String, Vec<i64>>> {
        let r = get(base, key, &format!("/Shows/{series_id}/Episodes"), &[("IsMissing", "false")]).await?;
        let mut out: HashMap<String, Vec<i64>> = HashMap::new();
        for e in r["Items"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let Some(season) = as_i64(&e["ParentIndexNumber"]) else { continue };
            if e["LocationType"].as_str() == Some("Virtual") {
                continue;
            }
            let list = out.entry(season.to_string()).or_default();
            if let Some(n) = as_i64(&e["IndexNumber"]) {
                let end = n.max(as_i64(&e["IndexNumberEnd"]).unwrap_or(0));
                for k in n..=end {
                    list.push(k);
                }
            }
        }
        Ok(out)
    }

    pub async fn check(&self, base: &str, key: &str, q: &Query) -> Res<Map<String, Value>> {
        let run = async {
            let Some(found) = self.find(base, key, q).await? else {
                let mut m = Map::new();
                m.insert("present".into(), json!(false));
                m.insert("available".into(), json!(false));
                m.insert("detail".into(), json!(if q.tv { t("Série absente de {srv}") } else { t("Pas sur {srv}") }));
                return Ok(m);
            };
            if !q.tv {
                let mut m = Map::new();
                m.insert("present".into(), json!(true));
                m.insert("ratingKey".into(), json!(found.rating_key));
                m.insert("available".into(), json!(true));
                m.insert("detail".into(), json!(t("Film présent sur {srv}")));
                return Ok(m);
            }
            let eps = if q.season.as_deref().map(|s| !s.is_empty()).unwrap_or(false) { self.episodes(base, key, found.rating_key.as_deref().unwrap_or("")).await? } else { HashMap::new() };
            let mut m = Map::new();
            m.insert("present".into(), json!(true));
            m.extend(check_series(&found, &eps, q));
            Ok::<_, AppError>(m)
        };
        run.await.map_err(|e: AppError| AppError::new(tf("Erreur {srv} : {msg}", &[("msg", &e.msg)])))
    }

    /// Épisodes présents pour chaque saison d'une série : { present, seasons: { 1: 8, 2: 3 } }
    pub async fn seasons(&self, base: &str, key: &str, titles: &[String], tmdb_id: Option<&str>) -> Res<SeasonsOnServer> {
        let q = Query { tmdb_id: tmdb_id.map(String::from), titles: titles.to_vec(), tv: true, ..Default::default() };
        let Some(found) = self.find(base, key, &q).await? else { return Ok(SeasonsOnServer::default()) };
        let eps = self.episodes(base, key, found.rating_key.as_deref().unwrap_or("")).await?;
        let mut seasons = HashMap::new();
        for (n, list) in eps {
            if let Ok(k) = n.parse::<i64>() {
                if k > 0 {
                    seasons.insert(k, list.iter().collect::<HashSet<_>>().len() as i64);
                }
            }
        }
        Ok(SeasonsOnServer { present: true, rating_key: found.rating_key, seasons })
    }

    pub async fn presence(&self, base: &str, key: &str, items: &[Value]) -> Res<Vec<Value>> {
        let (movies, shows) = futures::try_join!(self.library(base, key, false), self.library(base, key, true))?;
        Ok(presence_in(&movies, &shows, items))
    }

    /// Test de connexion : /System/Info exige une clé valide et donne le nom et la version du serveur.
    pub async fn ping(&self, base: &str, key: &str) -> Res<String> {
        match get(base, key, "/System/Info", &[]).await {
            Ok(r) => Ok(format!("{} {}", s(&r, "ServerName").unwrap_or("Jellyfin"), s(&r, "Version").unwrap_or("")).trim().to_string()),
            Err(e) => {
                if e.is_auth() {
                    return Err(AppError::new(t("Jellyfin refuse cette clé API (⚙️ Réglages).")));
                }
                if is_unreachable(&e) {
                    return Err(AppError::new(tf("Jellyfin injoignable ({url}) : vérifiez l'adresse.", &[("url", &base)])));
                }
                Err(AppError::new(tf("Erreur Jellyfin : {msg}", &[("msg", &e.msg)])))
            }
        }
    }
}
