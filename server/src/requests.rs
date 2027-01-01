//! Demandes des invités : « j'aimerais voir ce titre ». Un invité qui ne peut pas télécharger envoie une demande ; le propriétaire
//! la voit dans l'onglet Demandes et la traite. Une demande en attente par titre (et saisons voulues) : si un deuxième invité demande la même chose,
//! il s'ajoute à la demande au lieu d'en créer une autre. Conservé dans /data/requests.json.
use crate::store::*;
use crate::util::{iso_now, js_str};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

const MAX: usize = 500; // demandes gardées (les plus récentes)
pub const MAX_PENDING: usize = 20; // demandes en attente par invité
/// « follow » : pas encore disponible, confié au téléchargement automatique ; fermée quand le titre arrive sur le serveur de médias.
const STATUS: [&str; 4] = ["pending", "follow", "done", "declined"];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct By {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub at: String,
    /// La dernière réponse que l'invité a vue (voir `Request::answer`) : une autre lui est annoncée à sa prochaine visite.
    #[serde(default)]
    pub seen: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Request {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "tmdbId")]
    pub tmdb_id: String,
    pub title: String,
    #[serde(default)]
    pub year: String,
    #[serde(default)]
    pub poster: String,
    pub status: String,
    pub at: String,
    pub updated: String,
    pub by: Vec<By>,
    /// Fermée toute seule parce que le titre est arrivé sur le serveur de médias.
    #[serde(default)]
    pub auto: bool,
    /// Marquée « traitée » à la main avant que le titre soit sur le serveur de médias : on préviendra à son arrivée.
    #[serde(default)]
    pub waiting: bool,
    /// Série dont une partie est déjà sur le serveur : les saisons attendues (la demande n'est satisfaite que quand elles y sont en entier).
    /// Vide : le titre entier, sa présence suffit.
    #[serde(default)]
    pub seasons: Vec<i64>,
    /// Le titre a été ajouté au téléchargement automatique par cette demande (et pas par le propriétaire lui-même) : à retirer si elle est refusée.
    #[serde(default)]
    pub followed: bool,
}

impl Request {
    /// Pas encore satisfaite : en attente du propriétaire, ou du téléchargement automatique.
    pub fn open(&self) -> bool {
        self.status == "pending" || self.status == "follow"
    }
    /// La réponse à annoncer aux invités : acceptée (« follow », téléchargé à sa sortie ; « coming », traitée mais pas encore arrivée),
    /// disponible (« ready ») ou refusée. Vide tant que le propriétaire n'a rien décidé.
    pub fn answer(&self) -> &'static str {
        match self.status.as_str() {
            "follow" => "follow",
            "declined" => "declined",
            "done" if self.waiting => "coming",
            "done" => "ready",
            _ => "",
        }
    }
    /// Le nom du titre dans le téléchargement automatique (« tv1399 »).
    pub fn key(&self) -> String {
        format!("{}{}", self.kind, self.tmdb_id)
    }
    /// « Titre » ou « Titre · S02, S03 ».
    pub fn label(&self) -> String {
        with_seasons(&self.title, &self.seasons)
    }
    /// Le titre au format attendu par la recherche de présence.
    pub fn item(&self) -> Value {
        json!({ "id": self.tmdb_id, "type": self.kind, "title": self.title, "originalTitle": self.title, "year": self.year })
    }
}

pub fn with_seasons(title: &str, seasons: &[i64]) -> String {
    if seasons.is_empty() {
        return title.to_string();
    }
    format!("{title} · {}", seasons.iter().map(|n| format!("S{n:02}")).collect::<Vec<_>>().join(", "))
}

/// Ce qu'un invité a demandé : déjà validé par l'appelant.
pub struct NewRequest {
    pub kind: String,
    pub tmdb_id: String,
    pub title: String,
    pub year: String,
    pub poster: String,
    pub note: String,
    pub seasons: Vec<i64>,
}

pub enum Added {
    Done { duplicate: bool },
    Full,
}

pub struct Requests {
    file: PathBuf,
    items: Mutex<Vec<Request>>,
    last_sweep: Mutex<Option<std::time::Instant>>,
}

impl Requests {
    pub fn new(file: PathBuf) -> Self {
        let raw = read_json(&file).unwrap_or(Value::Null);
        let mut items: Vec<Request> = serde_json::from_value(raw.clone()).unwrap_or_default();
        // Fichier d'avant l'annonce des réponses (pas de champ « seen ») : les anciennes réponses ne sont pas des nouvelles.
        for (r, old) in items.iter_mut().zip(raw.as_array().into_iter().flatten()) {
            let answer = r.answer();
            for (b, was) in r.by.iter_mut().zip(old["by"].as_array().into_iter().flatten()) {
                if was.get("seen").is_none() {
                    b.seen = answer.into();
                }
            }
        }
        Requests { file, items: Mutex::new(items), last_sweep: Mutex::new(None) }
    }

    fn save(&self, items: &[Request]) {
        if let Err(e) = write_json(&self.file, &serde_json::to_value(items).unwrap_or(Value::Null), false) {
            eprintln!("demandes : écriture impossible {e}");
        }
    }

    pub fn list(&self) -> Vec<Request> {
        self.items.lock().unwrap().clone()
    }

    /// Vrai si le dernier balayage date de plus de `secs` secondes (et le compte comme fait maintenant).
    pub fn sweep_due(&self, secs: u64) -> bool {
        let mut last = self.last_sweep.lock().unwrap();
        let due = last.map_or(true, |t| t.elapsed().as_secs() >= secs);
        if due {
            *last = Some(std::time::Instant::now());
        }
        due
    }

    /// Les demandes en attente, et celles traitées dont on attend encore l'arrivée, les plus récentes d'abord.
    pub fn open_items(&self, max: usize) -> Vec<Request> {
        self.items.lock().unwrap().iter().filter(|r| r.open() || r.waiting).take(max).cloned().collect()
    }

    /// Les demandes qui attendent encore ce titre (« movie438631 »).
    pub fn expecting(&self, key: &str) -> Vec<Request> {
        self.items.lock().unwrap().iter().filter(|r| (r.open() || r.waiting) && r.key() == key).cloned().collect()
    }

    /// Les demandes dont le titre est arrivé sur le serveur de médias : celles en attente sont fermées (« traitée », marquée automatique).
    /// Renvoie (nombre de demandes fermées, demandes dont les invités sont à prévenir).
    pub fn close_present(&self, ids: &[String]) -> (usize, Vec<Request>) {
        let mut items = self.items.lock().unwrap();
        let now = iso_now();
        let mut n = 0;
        let mut arrived = vec![];
        for r in items.iter_mut().filter(|r| (r.open() || r.waiting) && ids.contains(&r.id)) {
            if r.open() {
                r.status = "done".into();
                r.auto = true;
                r.followed = false;
                r.updated = now.clone();
                n += 1;
            }
            r.waiting = false;
            arrived.push(r.clone());
        }
        if !arrived.is_empty() {
            self.save(&items);
        }
        (n, arrived)
    }

    pub fn pending_count(&self) -> usize {
        self.items.lock().unwrap().iter().filter(|r| r.status == "pending").count()
    }

    /// Les demandes d'un invité, avec ce qu'il a écrit et l'état actuel.
    pub fn mine(&self, guest_id: &str) -> Vec<Value> {
        self.items
            .lock()
            .unwrap()
            .iter()
            .filter_map(|r| {
                let b = r.by.iter().find(|b| b.id == guest_id)?;
                let answer = r.answer();
                Some(json!({ "answer": answer, "news": !answer.is_empty() && b.seen != answer, "id": r.id, "type": r.kind, "tmdbId": r.tmdb_id, "title": r.title, "year": r.year, "poster": r.poster, "status": r.status, "note": b.note, "at": b.at, "seasons": r.seasons }))
            })
            .collect()
    }

    /// L'invité a vu ces réponses (`[{ id, answer }]`). Une réponse qui a changé entre-temps reste à annoncer.
    pub fn seen(&self, guest_id: &str, list: &Value) {
        let mut items = self.items.lock().unwrap();
        let mut n = 0;
        for x in list.as_array().into_iter().flatten().take(MAX) {
            let (id, answer) = (js_str(&x["id"]), js_str(&x["answer"]));
            let Some(r) = items.iter_mut().find(|r| r.id == id && r.answer() == answer) else { continue };
            if let Some(b) = r.by.iter_mut().find(|b| b.id == guest_id) {
                b.seen = answer;
                n += 1;
            }
        }
        if n > 0 {
            self.save(&items);
        }
    }

    pub fn add(&self, it: NewRequest, guest_id: &str, guest_name: &str) -> Added {
        let at = iso_now();
        let mine = By { id: guest_id.to_string(), name: guest_name.to_string(), note: it.note.clone(), at: at.clone(), seen: String::new() };
        let mut items = self.items.lock().unwrap();
        let open_idx = items.iter().position(|r| r.open() && r.kind == it.kind && r.tmdb_id == it.tmdb_id && r.seasons == it.seasons);
        if let Some(i) = open_idx {
            if items[i].by.iter().any(|b| b.id == guest_id) {
                return Added::Done { duplicate: true };
            }
        }
        let pending = items.iter().filter(|r| r.status == "pending" && r.by.iter().any(|b| b.id == guest_id)).count();
        if pending >= MAX_PENDING {
            return Added::Full;
        }
        match open_idx {
            Some(i) => {
                items[i].by.push(mine);
                items[i].updated = at;
            }
            None => {
                let mut raw = [0u8; 6];
                rand::thread_rng().fill_bytes(&mut raw);
                items.insert(
                    0,
                    Request { id: hex::encode(raw), kind: it.kind, tmdb_id: it.tmdb_id, title: it.title, year: it.year, poster: it.poster, status: "pending".into(), auto: false, waiting: false, seasons: it.seasons, followed: false, at: at.clone(), updated: at, by: vec![mine] },
                );
                items.truncate(MAX);
            }
        }
        self.save(&items);
        Added::Done { duplicate: false }
    }

    /// Change l'état d'une demande et la renvoie telle qu'elle était AVANT (None : introuvable ou état inconnu).
    pub fn set_status(&self, id: &str, status: &str) -> Option<Request> {
        let mut items = self.items.lock().unwrap();
        let r = items.iter_mut().find(|x| x.id == id)?;
        if !STATUS.contains(&status) {
            return None;
        }
        let before = r.clone();
        r.waiting = false;
        r.status = status.to_string();
        if status == "pending" {
            r.by.iter_mut().for_each(|b| b.seen.clear()); // remise en attente : la prochaine réponse sera annoncée, même identique
        }
        r.auto = false;
        r.followed = false;
        r.updated = iso_now();
        self.save(&items);
        Some(before)
    }

    pub fn get(&self, id: &str) -> Option<Request> {
        self.items.lock().unwrap().iter().find(|r| r.id == id).cloned()
    }

    /// Note que c'est cette demande qui a ajouté le titre au téléchargement automatique.
    pub fn set_followed(&self, id: &str) {
        let mut items = self.items.lock().unwrap();
        if let Some(r) = items.iter_mut().find(|r| r.id == id && r.status == "follow") {
            r.followed = true;
            self.save(&items);
        }
    }

    /// Une autre demande compte-t-elle sur le même titre (d'autres saisons, par exemple) ? Elle prend alors le relais.
    pub fn hand_over(&self, key: &str) -> bool {
        let mut items = self.items.lock().unwrap();
        let Some(r) = items.iter_mut().find(|r| r.status == "follow" && r.key() == key) else { return false };
        r.followed = true;
        self.save(&items);
        true
    }

    /// Le titre n'est plus suivi : les demandes qui comptaient dessus reviennent en attente du propriétaire.
    pub fn unfollowed(&self, key: &str) {
        let mut items = self.items.lock().unwrap();
        let mut n = 0;
        for r in items.iter_mut().filter(|r| r.status == "follow" && r.key() == key) {
            r.status = "pending".into();
            r.by.iter_mut().for_each(|b| b.seen.clear()); // la prochaine réponse sera annoncée, même identique
            r.followed = false;
            r.updated = iso_now();
            n += 1;
        }
        if n > 0 {
            self.save(&items);
        }
    }

    pub fn wait_arrival(&self, id: &str) {
        let mut items = self.items.lock().unwrap();
        if let Some(r) = items.iter_mut().find(|x| x.id == id && x.status == "done") {
            r.waiting = true;
            self.save(&items);
        }
    }

    pub fn remove(&self, id: &str) -> bool {
        let mut items = self.items.lock().unwrap();
        let n = items.len();
        items.retain(|x| x.id != id);
        let removed = items.len() != n;
        if removed {
            self.save(&items);
        }
        removed
    }
}
