//! Nouvelles saisons : une fois par jour, toutes les séries du serveur de médias sont comparées avec TMDB, sans qu'il faille les suivre.
//! Ce qui manque après la dernière saison possédée est proposé sur l'accueil ; l'indexeur dit ce qui est disponible. Rien n'est téléchargé
//! tout seul. Conservé dans /data/seasons.json.
use crate::demand;
use crate::http::Res;
use crate::i18n::{t, tf};
use crate::pushes::{Event, Note};
use crate::requests::Request;
use crate::state::AppState;
use crate::store::*;
use crate::tmdb::Season;
use crate::util::*;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const HOUR_MS: i64 = 3600 * 1000;
const DAY_MS: i64 = 24 * HOUR_MS;
/// Au-delà, une saison est « ancienne » : montrée à la demande, sans interroger l'indexeur.
const RECENT_DAYS: i64 = 365;
/// Titres cherchés chez l'indexeur par passage : certains sites limitent le nombre de demandes par jour.
const MAX_ASKED: usize = 40;
/// Quand la dernière saison sortie a été vue disponible, on ne redemande qu'au bout d'une semaine.
const READY_MS: i64 = 7 * DAY_MS;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Part {
    pub n: i64,
    pub aired: i64,
    pub episodes: i64,
    pub date: String,
}

impl Part {
    fn season(&self) -> Season {
        Season { number: self.n, name: Value::Null, episodes: self.episodes, year: String::new(), air_date: self.date.clone(), upcoming: false, aired: self.aired }
    }
}

/// Une série de la bibliothèque et ses saisons plus récentes que celles qu'on a.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub title: String,
    pub original_title: String,
    pub year: String,
    pub poster: String,
    pub parts: Vec<Part>,
    /// Manquait déjà quand on a découvert la série : si c'est disponible dès la première recherche, ce n'est pas une nouvelle à annoncer.
    pub silent: bool,
    /// Dernière réponse de l'indexeur (voir `routes::availability`), avec les saisons sur lesquelles elle porte.
    pub check: Value,
}

impl Item {
    fn key(&self) -> String {
        format!("tv{}", self.id)
    }
    /// La même question que pour une demande d'invité : ces saisons sont-elles disponibles, et que faut-il prendre ?
    fn request(&self, seasons: &[i64]) -> Request {
        Request {
            id: String::new(), kind: "tv".into(), tmdb_id: self.id.clone(), title: self.title.clone(), year: self.year.clone(), poster: self.poster.clone(), status: "pending".into(),
            at: String::new(), updated: String::new(), by: vec![], auto: false, waiting: false, seasons: seasons.to_vec(), followed: false,
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Data {
    /// Dernier passage réussi, et moment du prochain (ms).
    at: i64,
    next: i64,
    /// Série → plus haute saison jamais vue sur le serveur : une saison effacée après l'avoir regardée n'est pas « manquante ».
    top: BTreeMap<String, i64>,
    /// Série → dernière saison annoncée (ou déjà disponible quand on a découvert la série).
    told: BTreeMap<String, i64>,
    /// « Ça ne m'intéresse pas » : série → titre.
    hidden: BTreeMap<String, String>,
    items: Vec<Item>,
    /// Séries que le serveur de médias n'a pas reconnues : impossibles à comparer.
    unknown: Vec<String>,
}

pub struct Seasons {
    file: PathBuf,
    data: Mutex<Data>,
    running: AtomicBool,
}

/// Même si un passage plante, le drapeau retombe.
struct Running<'a>(&'a AtomicBool);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Seasons {
    pub fn new(file: PathBuf) -> Self {
        let data = read_json(&file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        Seasons { file, data: Mutex::new(data), running: AtomicBool::new(false) }
    }

    fn save(&self) {
        let v = serde_json::to_value(&*self.data.lock().unwrap()).unwrap_or(Value::Null);
        if let Err(e) = write_json(&self.file, &v, false) {
            eprintln!("nouvelles saisons : écriture impossible {e}");
        }
    }

    pub fn due(&self) -> bool {
        now_ms() >= self.data.lock().unwrap().next
    }

    pub fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn get(&self, id: &str) -> Option<Item> {
        self.data.lock().unwrap().items.iter().find(|i| i.id == id).cloned()
    }

    /// « Ça ne m'intéresse pas » (ou « Remettre »). Faux si la série est inconnue.
    pub fn hide(&self, id: &str, on: bool) -> bool {
        {
            let mut d = self.data.lock().unwrap();
            if on {
                let Some(title) = d.items.iter().find(|i| i.id == id).map(|i| i.title.clone()) else { return false };
                d.hidden.insert(id.to_string(), title);
            } else if d.hidden.remove(id).is_none() {
                return false;
            }
        }
        self.save();
        true
    }

    /// Garde la réponse de l'indexeur. `there` : elle contient la dernière saison sortie, comme on la veut. Vrai si c'est une nouvelle à annoncer.
    fn set_check(&self, id: &str, check: &Value, last: i64, there: bool) -> bool {
        let news = {
            let mut guard = self.data.lock().unwrap();
            let d = &mut *guard;
            let Some(i) = d.items.iter_mut().find(|i| i.id == id) else { return false };
            i.check = check.clone();
            let silent = std::mem::take(&mut i.silent);
            let told = d.told.entry(id.to_string()).or_default();
            let first = there && *told < last;
            if first {
                *told = last;
            }
            first && !silent && !d.hidden.contains_key(id)
        };
        self.save();
        news
    }

    /// Ces saisons sont déjà sur le serveur de médias : plus rien à proposer.
    fn owned(&self, id: &str, season: i64) {
        {
            let mut d = self.data.lock().unwrap();
            d.items.retain(|i| i.id != id);
            let top = d.top.entry(id.to_string()).or_default();
            *top = (*top).max(season);
        }
        self.save();
    }

    fn again_in(&self, ms: i64) {
        self.data.lock().unwrap().next = now_ms() + ms;
        self.save();
    }
}

impl AppState {
    /// Le propriétaire veut-il être tenu au courant ? (oui par défaut)
    pub fn wants_seasons(&self) -> bool {
        self.config.read().unwrap()["newSeasons"] != false
    }

    /// Les saisons encore à proposer : ni suivies par le téléchargement automatique, ni déjà parties au téléchargement.
    fn open_parts(&self, it: &Item) -> Vec<Part> {
        let since = self.watcher().since(&it.key());
        let seasons: Vec<Season> = it.parts.iter().map(Part::season).collect();
        let gone = demand::sent_seasons(self, &it.key(), &seasons);
        it.parts.iter().filter(|p| since.map_or(true, |s| p.n < s) && !gone.contains(&p.n)).cloned().collect()
    }

    /// La réponse gardée, si elle répond encore à la question (mêmes saisons, mêmes préférences de version).
    fn kept_check(&self, it: &Item, seasons: &[i64]) -> Value {
        if it.check["seasons"] == json!(seasons) && it.check["want"] == json!(self.watcher().asks(&it.key())) { it.check.clone() } else { Value::Null }
    }

    /// Ce que l'accueil affiche : d'abord ce qui est disponible, puis le plus récent.
    pub fn seasons_view(&self) -> Value {
        let on = self.wants_seasons() && self.active_server().is_some();
        let (at, all, hidden, unknown) = {
            let d = self.seasons.data.lock().unwrap();
            (d.at, d.items.clone(), d.hidden.clone(), d.unknown.clone())
        };
        let limit = iso_day(-RECENT_DAYS);
        let mut items: Vec<(i32, String, Value)> = vec![];
        for it in all.iter().filter(|i| on && !hidden.contains_key(&i.id)) {
            let parts = self.open_parts(it);
            let Some(last) = parts.last().cloned() else { continue };
            let seasons: Vec<i64> = parts.iter().map(|p| p.n).collect();
            let check = self.kept_check(it, &seasons);
            let rank = match check["state"].as_str() { Some("ready") => 0, Some("other") => 1, Some("none") => 3, _ => 2 };
            let v = json!({
                "type": "tv", "id": it.id, "title": it.title, "originalTitle": it.original_title, "year": it.year, "poster": it.poster, "seasons": seasons,
                "aired": last.aired, "episodes": last.episodes, "date": last.date, "recent": last.date >= limit, "followed": self.watcher().since(&it.key()).is_some(), "check": check
            });
            items.push((rank, last.date, v));
        }
        items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        json!({
            "on": on, "at": at, "running": self.seasons.running(), "items": items.into_iter().map(|x| x.2).collect::<Vec<_>>(), "unknown": unknown,
            "hidden": hidden.iter().map(|(id, title)| json!({ "id": id, "title": title })).collect::<Vec<_>>()
        })
    }

    /// Cherche chez l'indexeur les saisons qui manquent à une série : (réponse, à annoncer ?). None : série inconnue, ou plus rien à proposer.
    pub async fn check_seasons(self: &Arc<Self>, id: &str, max_age: u64) -> Res<Option<(Value, bool)>> {
        let Some(it) = self.seasons.get(id) else { return Ok(None) };
        let parts = self.open_parts(&it);
        let Some(last) = parts.last() else { return Ok(None) };
        let seasons: Vec<i64> = parts.iter().map(|p| p.n).collect();
        let mut v = crate::routes::availability(self, &it.request(&seasons), max_age).await?;
        v["seasons"] = json!(seasons);
        if v["state"] == "here" {
            self.seasons.owned(id, last.n);
            return Ok(None);
        }
        // La dernière saison sortie est-elle dans ce qu'on a trouvé ? (les autres manquaient peut-être depuis longtemps)
        let season = [last.season()];
        let there = v["state"] == "ready" && v["items"].as_array().into_iter().flatten().any(|x| !demand::covers(x["title"].as_str().unwrap_or(""), &season).is_empty());
        v["last"] = json!(there);
        let news = self.seasons.set_check(id, &v, last.n, there);
        Ok(Some((v, news)))
    }

    /// « Suivre » : la série passe dans le téléchargement automatique à partir de sa dernière saison sortie, sans reprendre ce qui est déjà parti.
    pub async fn follow_seasons(&self, id: &str) -> Res<bool> {
        let Some(it) = self.seasons.get(id) else { return Ok(false) };
        let Some(last) = it.parts.last() else { return Ok(false) };
        let scope = demand::scope(self, &it.request(&[last.n])).await?;
        let item = json!({
            "id": it.id.parse::<i64>().map(|n| json!(n)).unwrap_or(json!(it.id)), "type": "tv", "title": it.title, "originalTitle": it.original_title, "year": it.year,
            "poster": it.poster, "season": last.n, "grabbed": scope.sent_tags()
        });
        self.watcher().follow(&item).await?;
        Ok(true)
    }

    /// Le passage quotidien. Faux s'il n'a pas pu se faire (éteint, pas de serveur de médias, déjà en cours…).
    pub async fn look_for_seasons(self: &Arc<Self>) -> bool {
        if !self.wants_seasons() || self.active_server().is_none() || self.tmdb_key().is_empty() || self.seasons.running.swap(true, Ordering::SeqCst) {
            return false;
        }
        let _running = Running(&self.seasons.running);
        let ok = self.compare_library().await && self.ask_indexer().await;
        self.seasons.again_in(if ok { DAY_MS } else { HOUR_MS }); // quelque chose ne répondait pas : on réessaie dans une heure
        ok
    }

    /// Bibliothèque contre TMDB. Une série que TMDB n'a pas pu donner garde ce qu'on savait d'elle.
    async fn compare_library(&self) -> bool {
        let (library, tops) = match self.media_series().await {
            Ok(r) => r,
            Err(e) => {
                eprintln!("nouvelles saisons : bibliothèque illisible : {}", e.msg);
                return false;
            }
        };
        // La même série peut être dans deux bibliothèques : on garde sa saison la plus haute.
        let (mut owned, mut unknown): (BTreeMap<String, i64>, BTreeSet<String>) = Default::default();
        for e in &library {
            let Some(top) = e.rating_key.as_ref().and_then(|k| tops.get(k)).copied().filter(|n| *n > 0) else { continue };
            match &e.tmdb {
                Some(id) => {
                    let n = owned.entry(id.clone()).or_default();
                    *n = (*n).max(top);
                }
                None => {
                    unknown.insert(e.title.clone());
                }
            }
        }
        let (new, before): (BTreeSet<String>, HashMap<String, Item>) = {
            let mut d = self.seasons.data.lock().unwrap();
            let new = owned.keys().filter(|id| !d.top.contains_key(*id)).cloned().collect();
            for (id, n) in owned.iter_mut() {
                let top = d.top.entry(id.clone()).or_default();
                *top = (*top).max(*n);
                *n = *top;
            }
            (new, d.items.iter().map(|i| (i.id.clone(), i.clone())).collect())
        };
        let key = self.tmdb_key();
        let cards: Vec<_> = futures::stream::iter(owned.keys().cloned().collect::<Vec<_>>())
            .map(|id| {
                let key = &key;
                async move { (self.tmdb.tv_card(key, &id).await, id) }
            })
            .buffer_unordered(6)
            .collect()
            .await;
        let (total, mut failed, mut items) = (cards.len(), 0, Vec::new());
        for (card, id) in cards {
            let old = before.get(&id);
            let Ok((details, card)) = card else {
                failed += 1;
                items.extend(old.cloned().map(|mut i| {
                    i.parts.retain(|p| p.n > owned[&id]);
                    i
                }));
                continue;
            };
            let mut parts: Vec<Part> = details.seasons.iter().filter(|s| s.number > owned[&id] && !s.upcoming && s.aired > 0).map(|s| Part { n: s.number, aired: s.aired, episodes: s.episodes, date: s.air_date.clone() }).collect();
            if parts.is_empty() {
                continue;
            }
            parts.sort_by_key(|p| p.n);
            let title = js_str(&card["title"]);
            // Saisons découpées autrement sur le serveur : tous les épisodes diffusés y sont déjà, rien ne manque. Mais si la dernière saison
            // possédée a le même nombre d'épisodes des deux côtés, la numérotation est la même (les épisodes en trop sont ailleurs).
            let there = self.media_seasons(std::slice::from_ref(&title), Some(&id)).await.unwrap_or_default().seasons;
            let aired = |n: i64| details.seasons.iter().find(|s| s.number == n).map(|s| s.aired);
            let all: i64 = details.seasons.iter().filter(|s| !s.upcoming).map(|s| s.aired).sum();
            if there.values().sum::<i64>() >= all && there.iter().max().is_some_and(|(n, have)| aired(*n) != Some(*have)) {
                continue;
            }
            items.push(Item {
                title, original_title: js_str(&card["originalTitle"]), year: js_str(&card["year"]), poster: card["poster"].as_str().unwrap_or("").into(), parts,
                silent: old.map_or(new.contains(&id), |o| o.silent), check: old.map(|o| o.check.clone()).unwrap_or(Value::Null), id,
            });
        }
        items.sort_by(|a, b| b.parts.last().map(|p| &p.date).cmp(&a.parts.last().map(|p| &p.date)));
        {
            let mut d = self.seasons.data.lock().unwrap();
            d.items = items;
            d.unknown = unknown.into_iter().collect();
            d.at = now_ms();
        }
        self.seasons.save();
        failed * 10 <= total
    }

    /// Ce qui est disponible chez l'indexeur, pour les saisons récentes. Prévient de ce qui vient de le devenir.
    async fn ask_indexer(self: &Arc<Self>) -> bool {
        if self.no_indexer() {
            return true;
        }
        let limit = iso_day(-RECENT_DAYS);
        let list: Vec<Item> = {
            let d = self.seasons.data.lock().unwrap();
            d.items.iter().filter(|i| !d.hidden.contains_key(&i.id)).cloned().collect()
        };
        let (mut asked, mut news, mut ok) = (0, Vec::<String>::new(), true);
        for it in list {
            let parts = self.open_parts(&it);
            let Some(last) = parts.last().filter(|p| p.date >= limit) else { continue };
            let seasons: Vec<i64> = parts.iter().map(|p| p.n).collect();
            let kept = self.kept_check(&it, &seasons);
            if kept["last"] == true && now_ms() - as_i64(&kept["at"]).unwrap_or(0) < READY_MS {
                continue;
            }
            if asked >= MAX_ASKED {
                break;
            }
            asked += 1;
            match self.check_seasons(&it.id, 0).await {
                Ok(Some((_, true))) => news.push(tf("{title} : saison {n}", &[("title", &it.title), ("n", &last.n)])),
                Ok(_) => {}
                Err(e) => {
                    eprintln!("nouvelles saisons : {} : {}", it.title, e.msg);
                    ok = false; // inutile d'insister sur les suivantes
                    break;
                }
            }
        }
        if !news.is_empty() {
            let title = if news.len() > 1 { t("Nouvelles saisons disponibles") } else { t("Nouvelle saison disponible") };
            self.pushes.owner(Event::Season, Note { title, body: news.join(", "), url: "/" });
        }
        ok
    }
}
