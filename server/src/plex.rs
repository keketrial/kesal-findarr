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

impl Plex {
    pub fn new() -> Self {
        Plex { cache: Mutex::new(HashMap::new()) }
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
