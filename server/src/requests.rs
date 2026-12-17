//! Demandes des invités : « j'aimerais voir ce titre ». Un invité qui ne peut pas télécharger envoie une demande ; le propriétaire
//! la voit dans l'onglet Demandes et la traite. Une demande en attente par titre : si un deuxième invité demande le même titre,
//! il s'ajoute à la demande au lieu d'en créer une autre. Conservé dans /data/requests.json.
use crate::store::*;
use crate::util::iso_now;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

const MAX: usize = 500; // demandes gardées (les plus récentes)
pub const MAX_PENDING: usize = 20; // demandes en attente par invité
const STATUS: [&str; 3] = ["pending", "done", "declined"];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct By {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub at: String,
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
}

/// Ce qu'un invité a demandé : déjà validé par l'appelant.
pub struct NewRequest {
    pub kind: String,
    pub tmdb_id: String,
    pub title: String,
    pub year: String,
    pub poster: String,
    pub note: String,
}

pub enum Added {
    Done { duplicate: bool },
    Full,
}

pub struct Requests {
    file: PathBuf,
    items: Mutex<Vec<Request>>,
}

impl Requests {
    pub fn new(file: PathBuf) -> Self {
        let items = read_json(&file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        Requests { file, items: Mutex::new(items) }
    }

    fn save(&self, items: &[Request]) {
        if let Err(e) = write_json(&self.file, &serde_json::to_value(items).unwrap_or(Value::Null), false) {
            eprintln!("demandes : écriture impossible {e}");
        }
    }

    pub fn list(&self) -> Vec<Request> {
        self.items.lock().unwrap().clone()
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
                Some(json!({ "id": r.id, "type": r.kind, "tmdbId": r.tmdb_id, "title": r.title, "year": r.year, "poster": r.poster, "status": r.status, "note": b.note, "at": b.at }))
            })
            .collect()
    }

    pub fn add(&self, it: NewRequest, guest_id: &str, guest_name: &str) -> Added {
        let at = iso_now();
        let mine = By { id: guest_id.to_string(), name: guest_name.to_string(), note: it.note.clone(), at: at.clone() };
        let mut items = self.items.lock().unwrap();
        let open_idx = items.iter().position(|r| r.status == "pending" && r.kind == it.kind && r.tmdb_id == it.tmdb_id);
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
                    Request { id: hex::encode(raw), kind: it.kind, tmdb_id: it.tmdb_id, title: it.title, year: it.year, poster: it.poster, status: "pending".into(), at: at.clone(), updated: at, by: vec![mine] },
                );
                items.truncate(MAX);
            }
        }
        self.save(&items);
        Added::Done { duplicate: false }
    }

    pub fn set_status(&self, id: &str, status: &str) -> bool {
        let mut items = self.items.lock().unwrap();
        let Some(r) = items.iter_mut().find(|x| x.id == id) else { return false };
        if !STATUS.contains(&status) {
            return false;
        }
        r.status = status.to_string();
        r.updated = iso_now();
        self.save(&items);
        true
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
