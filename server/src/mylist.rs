//! « Ma liste » des invités : les titres qu'ils veulent garder pour plus tard. Un invité n'a pas de compte Plex dans l'appli
//! (la watchlist Plex est celle du propriétaire) : chacun a donc sa liste ici, qu'il est seul à voir. Conservé dans /data/mylist.json,
//! rangé par identifiant d'invité ; la liste d'un invité supprimé est effacée avec lui.
use crate::store::*;
use crate::util::iso_now;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;

pub const MAX: usize = 200; // titres par invité

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Saved {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "tmdbId")]
    pub tmdb_id: String,
    pub title: String,
    #[serde(default)]
    pub year: String,
    #[serde(default)]
    pub poster: String,
    #[serde(default)]
    pub at: String,
}

pub enum Added {
    Ok,
    Duplicate,
    Full,
}

pub struct MyList {
    file: PathBuf,
    data: Mutex<IndexMap<String, Vec<Saved>>>,
}

impl MyList {
    pub fn new(file: PathBuf) -> Self {
        let data = read_json(&file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        MyList { file, data: Mutex::new(data) }
    }

    fn save(&self, data: &IndexMap<String, Vec<Saved>>) {
        if let Err(e) = write_json(&self.file, &serde_json::to_value(data).unwrap_or(Value::Null), false) {
            eprintln!("ma liste : écriture impossible {e}");
        }
    }

    pub fn list(&self, guest_id: &str) -> Vec<Saved> {
        self.data.lock().unwrap().get(guest_id).cloned().unwrap_or_default()
    }

    /// it : { type, tmdbId, title, year, poster } déjà validés.
    pub fn add(&self, guest_id: &str, it: Saved) -> Added {
        let mut data = self.data.lock().unwrap();
        let list = data.get(guest_id).cloned().unwrap_or_default();
        if list.iter().any(|x| x.kind == it.kind && x.tmdb_id == it.tmdb_id) {
            return Added::Duplicate;
        }
        if list.len() >= MAX {
            return Added::Full;
        }
        let mut next = vec![Saved { at: iso_now(), ..it }];
        next.extend(list);
        data.insert(guest_id.to_string(), next);
        self.save(&data);
        Added::Ok
    }

    pub fn remove(&self, guest_id: &str, kind: &str, tmdb_id: &str) -> bool {
        let mut data = self.data.lock().unwrap();
        let list = data.get(guest_id).cloned().unwrap_or_default();
        let next: Vec<Saved> = list.iter().filter(|x| !(x.kind == kind && x.tmdb_id == tmdb_id)).cloned().collect();
        if next.len() == list.len() {
            return false;
        }
        data.insert(guest_id.to_string(), next);
        self.save(&data);
        true
    }

    /// Invité supprimé : sa liste part avec lui.
    pub fn forget(&self, guest_id: &str) {
        let mut data = self.data.lock().unwrap();
        if data.shift_remove(guest_id).is_some() {
            self.save(&data);
        }
    }

    /// Au démarrage : listes d'invités qui n'existent plus (fichier d'accès recréé…).
    pub fn prune(&self, valid_ids: &[String]) {
        let mut data = self.data.lock().unwrap();
        let before = data.len();
        data.retain(|id, _| valid_ids.contains(id));
        if data.len() != before {
            self.save(&data);
        }
    }
}
