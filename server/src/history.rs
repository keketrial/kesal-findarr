//! Historique des envois à qBittorrent (manuels et automatiques), conservé dans /data.
use crate::store::*;
use crate::util::iso_now;
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;

const MAX: usize = 500;

pub struct History {
    file: PathBuf,
    items: Mutex<Vec<Value>>,
}

impl History {
    pub fn new(file: PathBuf) -> Self {
        let items = read_json(&file).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        History { file, items: Mutex::new(items) }
    }

    /// { name, source: 'manuel' | 'auto' | 'invité', status: 'added' | 'duplicate', size, label, by }
    pub fn add(&self, entry: Value) {
        let mut m = Map::new();
        m.insert("t".into(), Value::String(iso_now()));
        if let Value::Object(o) = entry {
            m.extend(o);
        }
        let mut items = self.items.lock().unwrap();
        items.insert(0, Value::Object(m));
        items.truncate(MAX);
        if let Err(e) = write_json(&self.file, &Value::Array(items.clone()), false) {
            eprintln!("historique : écriture impossible {e}");
        }
    }

    pub fn list(&self) -> Vec<Value> {
        self.items.lock().unwrap().clone()
    }
}
