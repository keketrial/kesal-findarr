//! Alertes de l'accueil : un nouvel épisode, une nouvelle saison ou la sortie d'un film parmi les titres suivis
//! (liste de suivi du calendrier). Une alerte reste 14 jours, ou jusqu'à ce qu'on la masque.
use crate::http::Res;
use crate::matching::Query;
use crate::store::*;
use crate::util::*;
use crate::watch::{Deps, Watcher};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const DAYS: i64 = 14;
const CACHE_MS: i64 = 10 * 60 * 1000; // TMDB et le serveur de médias ne sont pas interrogés à chaque ouverture de la page
const KEEP: usize = 300; // alertes masquées gardées en mémoire
const MAX: usize = 12;

fn gap_days(a: &str, b: &str) -> i64 {
    let p = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis());
    match (p(a), p(b)) {
        (Some(x), Some(y)) => ((y - x) as f64 / 86_400_000.0).round() as i64,
        _ => i64::MAX,
    }
}

pub struct Alerts {
    watcher: Arc<Watcher>,
    deps: Arc<dyn Deps>,
    file: PathBuf,
    dismissed: Mutex<Vec<String>>,
    cache: tokio::sync::Mutex<Option<(i64, Vec<Value>)>>,
}

impl Alerts {
    pub fn new(watcher: Arc<Watcher>, deps: Arc<dyn Deps>, file: PathBuf) -> Self {
        let dismissed = read_json(&file).and_then(|v| v["dismissed"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())).unwrap_or_default();
        Alerts { watcher, deps, file, dismissed: Mutex::new(dismissed), cache: tokio::sync::Mutex::new(None) }
    }

    fn save(&self) {
        let d = self.dismissed.lock().unwrap().clone();
        if let Err(e) = write_json(&self.file, &json!({ "dismissed": d }), false) {
            eprintln!("alertes : écriture impossible {e}");
        }
    }

    /// État de ce qui vient de sortir : déjà sur le serveur de médias, envoyé à qBittorrent, ou pas encore récupéré.
    fn state_of(need: &[i64], have: &[i64], grabbed: &[String], season: i64) -> &'static str {
        if need.iter().all(|e| have.contains(e)) {
            "plex"
        } else if need.iter().all(|e| have.contains(e) || grabbed.contains(&format!("S{season}E{e}"))) {
            "sent"
        } else {
            "wait"
        }
    }

    async fn tv_alert(&self, it: &crate::watch::It) -> Res<Option<Value>> {
        let id = js_str(&it["id"]);
        let d = self.deps.tv_details(&id).await?;
        let Some(last) = d.last.clone() else { return Ok(None) };
        let since = it.get("sinceSeason").map(js_num).filter(|v| *v != 0.0 && !v.is_nan()).unwrap_or(1.0) as i64;
        if last.season < since || last.date < iso_day(-DAYS) {
            return Ok(None);
        }
        let season = d.seasons.iter().find(|s| s.number == last.season);
        // Saison mise en ligne d'un coup (ou premier épisode) : « nouvelle saison » plutôt que « nouvel épisode ».
        let dropped = season.map(|s| !s.air_date.is_empty() && gap_days(&s.air_date, &last.date) <= 1).unwrap_or(false);
        let kind = if last.episode == 1 || dropped { "season" } else { "episode" };
        let need: Vec<i64> = if kind == "season" { (1..=last.episode).collect() } else { vec![last.episode] };
        let titles = uniq([s(&Value::Object(it.clone()), "title").map(String::from), s(&Value::Object(it.clone()), "originalTitle").map(String::from)]);
        let q = Query { titles, tv: true, tmdb_id: Some(id.clone()), season: Some(last.season.to_string()), expected_episodes: Some(last.episode.to_string()), ..Default::default() };
        // serveur injoignable : « pas encore récupéré »
        let have: Vec<i64> = self.deps.media_check(&q).await.ok().and_then(|m| m.get("haveEpisodes").and_then(|h| h.as_array().map(|a| a.iter().filter_map(as_i64).collect()))).unwrap_or_default();
        let grabbed: Vec<String> = it.get("grabbed").and_then(|g| g.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let state = Self::state_of(&need, &have, &grabbed, last.season);
        // Une série terminée n'était plus surveillée : on la réveille pour que le prochain passage cherche cet épisode.
        if state == "wait" && truthy(it.get("done")) {
            self.watcher.wake(&format!("{}{}", js_str(&it["type"]), id), &format!("S{}E{}", last.season, last.episode));
        }
        Ok(Some(json!({
            "key": format!("tv{id}:S{}E{}", last.season, last.episode), "type": "tv", "id": it["id"], "title": it["title"],
            "originalTitle": if truthy(it.get("originalTitle")) { it["originalTitle"].clone() } else { it["title"].clone() },
            "year": if truthy(it.get("year")) { it["year"].clone() } else { json!("") }, "poster": if truthy(it.get("poster")) { it["poster"].clone() } else { Value::Null },
            "kind": kind, "season": last.season, "episode": last.episode, "count": need.len(), "date": last.date, "state": state
        })))
    }

    /// Séries suivies « à jour » : celles qui ont un nouvel épisode sont remises en recherche (voir `tv_alert`). Appelé régulièrement, pour
    /// ne pas dépendre de l'ouverture de la page d'accueil.
    pub async fn wake_finished(&self) {
        if !self.watcher.enabled() {
            return;
        }
        for it in self.watcher.items().iter().filter(|i| js_str(&i["type"]) == "tv" && truthy(i.get("done"))) {
            if let Err(e) = self.tv_alert(it).await {
                eprintln!("suivi : {} {}", js_str(&it["title"]), e.msg);
            }
        }
    }

    async fn movie_alert(&self, it: &crate::watch::It) -> Res<Option<Value>> {
        let date = it.get("date").map(js_str).unwrap_or_default();
        if date.is_empty() || date > iso_day(0) || date < iso_day(-DAYS) {
            return Ok(None);
        }
        let present = self.deps.media_presence(&[Value::Object(it.clone())]).await.ok().and_then(|p| p.first().map(|x| truthy(x.get("present")))).unwrap_or(false);
        let sent = truthy(it.get("sent"));
        Ok(Some(json!({
            "key": format!("movie{}", js_str(&it["id"])), "type": "movie", "id": it["id"], "title": it["title"],
            "originalTitle": if truthy(it.get("originalTitle")) { it["originalTitle"].clone() } else { it["title"].clone() },
            "year": if truthy(it.get("year")) { it["year"].clone() } else { json!("") }, "poster": if truthy(it.get("poster")) { it["poster"].clone() } else { Value::Null },
            "kind": "movie", "date": date, "state": if present { "plex" } else if sent { "sent" } else { "wait" }
        })))
    }

    async fn compute(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for it in self.watcher.items() {
            let r = if js_str(&it["type"]) == "tv" { self.tv_alert(&it).await } else { self.movie_alert(&it).await };
            match r {
                Ok(Some(a)) => out.push(a),
                Ok(None) => {}
                Err(e) => eprintln!("alertes : {} {}", js_str(&it["title"]), e.msg), // un titre en échec n'empêche pas les autres
            }
        }
        out.sort_by(|a, b| {
            let (da, db) = (a["date"].as_str().unwrap_or(""), b["date"].as_str().unwrap_or(""));
            db.cmp(da).then_with(|| a["title"].as_str().unwrap_or("").to_lowercase().cmp(&b["title"].as_str().unwrap_or("").to_lowercase()))
        });
        out.truncate(MAX);
        out
    }

    async fn all(&self) -> Vec<Value> {
        let mut cache = self.cache.lock().await;
        if let Some((at, items)) = cache.as_ref() {
            if now_ms() - at < CACHE_MS {
                return items.clone();
            }
        }
        let items = self.compute().await;
        *cache = Some((now_ms(), items.clone()));
        items
    }

    pub async fn list(&self) -> Vec<Value> {
        let mut all = self.all().await;
        // Mode Manuel : ce qui est en ligne et attend votre clic passe devant (sans cache : la liste change au fil des vérifications).
        let mut ready: Vec<Value> = Vec::new();
        for it in self.watcher.items() {
            let tags: Vec<String> = it.get("ready").and_then(|g| g.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            if tags.is_empty() {
                continue;
            }
            let (kind, id) = (js_str(&it["type"]), js_str(&it["id"]));
            all.retain(|a| !(a["type"] == it["type"] && a["id"] == it["id"]));
            ready.push(json!({
                "key": format!("ready:{kind}{id}:{}", tags.join(",")), "watch": format!("{kind}{id}"), "type": it["type"], "id": it["id"], "title": it["title"],
                "originalTitle": it.get("originalTitle"), "year": it.get("year"), "poster": it.get("poster"),
                "kind": "ready", "what": crate::watch::ready_label(&tags), "state": "ready"
            }));
        }
        ready.append(&mut all);
        let all = ready;
        let dismissed = self.dismissed.lock().unwrap().clone();
        all.into_iter().filter(|a| !dismissed.iter().any(|d| Some(d.as_str()) == a["key"].as_str())).collect()
    }

    pub fn invalidate(&self) {
        if let Ok(mut c) = self.cache.try_lock() {
            *c = None;
        }
    }

    pub fn dismiss(&self, key: &str) {
        {
            let mut d = self.dismissed.lock().unwrap();
            if d.iter().any(|k| k == key) {
                return;
            }
            d.push(key.to_string());
            let n = d.len();
            if n > KEEP {
                d.drain(0..n - KEEP);
            }
        }
        self.save();
    }

    pub async fn dismiss_all(&self) {
        // `list` ajoute les titres « disponibles » (mode Manuel) et cache alors leur alerte ordinaire : on masque les deux
        let mut shown = self.list().await;
        shown.extend(self.all().await);
        let keys: Vec<String> = shown.iter().filter_map(|a| a["key"].as_str().map(String::from)).collect();
        {
            let mut d = self.dismissed.lock().unwrap();
            for k in keys {
                if !d.contains(&k) {
                    d.push(k);
                }
            }
            let n = d.len();
            if n > KEEP {
                d.drain(0..n - KEEP);
            }
        }
        self.save();
    }
}
