//! Comptes Plex reliés par les invités, pour que « Ajouter à ma watchlist Plex » écrive dans LEUR watchlist et jamais dans celle du
//! propriétaire. La liaison passe par le code (« PIN ») officiel de Plex : l'invité s'identifie chez plex.tv, l'appli ne voit pas son
//! mot de passe et reçoit un jeton, gardé dans /data/plexlinks.json (lisible par l'appli seule), jamais renvoyé au navigateur.
//!   demander un code : POST plex.tv/api/v2/pins?strong=true
//!   l'utilisateur    : https://app.plex.tv/auth#?clientID=…&code=…
//!   lire le jeton    : GET plex.tv/api/v2/pins/{id}
use crate::http::{client, send, AppError, Res};
use crate::store::*;
use crate::util::*;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

const CLIENT_ID: &str = "kesal-findarr"; // le même que pour la watchlist : le jeton est lié à cet identifiant
const PIN_MS: i64 = 15 * 60 * 1000;

#[derive(Serialize, Deserialize, Clone)]
pub struct Link {
    pub token: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub at: String,
}

pub struct PlexLinks {
    file: PathBuf,
    data: Mutex<IndexMap<String, Link>>,
    pins: Mutex<HashMap<String, (String, i64)>>, // invité → (numéro du code demandé, péremption) ; en mémoire seulement
}

// Adresses surchargeables : uniquement pour les tests.
fn base() -> String {
    std::env::var("PLEX_TV_URL").unwrap_or_else(|_| "https://plex.tv".into()).trim_end_matches('/').to_string()
}

async fn call(method: reqwest::Method, url: &str, token: Option<&str>) -> Res<Value> {
    let mut rb = client()
        .request(method, url)
        .header("Accept", "application/json")
        .header("X-Plex-Client-Identifier", CLIENT_ID)
        .header("X-Plex-Product", "kesal-findarr");
    if let Some(t) = token {
        rb = rb.header("X-Plex-Token", t);
    }
    send(rb, 15_000).await?.json()
}

impl PlexLinks {
    pub fn new(file: PathBuf) -> Self {
        let data = read_json(&file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        PlexLinks { file, data: Mutex::new(data), pins: Mutex::default() }
    }

    fn save(&self, data: &IndexMap<String, Link>) {
        if let Err(e) = write_json(&self.file, &serde_json::to_value(data).unwrap_or(Value::Null), true) {
            eprintln!("comptes Plex reliés : écriture impossible {e}");
        }
    }

    pub fn get(&self, guest_id: &str) -> Option<Link> {
        self.data.lock().unwrap().get(guest_id).cloned()
    }

    /// Demande un code à Plex et renvoie l'adresse de la page Plex où l'invité l'approuve.
    pub async fn start(&self, guest_id: &str) -> Res<String> {
        let r = call(reqwest::Method::POST, &format!("{}/api/v2/pins?strong=true", base()), None).await?;
        let (id, code) = (js_str(&r["id"]), r["code"].as_str().unwrap_or("").to_string());
        if !truthy(r.get("id")) || code.is_empty() {
            return Err(AppError::new("réponse illisible"));
        }
        self.pins.lock().unwrap().insert(guest_id.to_string(), (id, now_ms() + PIN_MS));
        let q = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("clientID", CLIENT_ID)
            .append_pair("code", &code)
            .append_pair("context[device][product]", "kesal-findarr")
            .finish();
        Ok(format!("https://app.plex.tv/auth#?{q}"))
    }

    /// Le code demandé par cet invité a-t-il été approuvé ? Some(liaison) une seule fois, au moment où le jeton arrive.
    pub async fn check(&self, guest_id: &str) -> Res<Option<Link>> {
        let pin = self.pins.lock().unwrap().get(guest_id).cloned();
        let Some((id, until)) = pin else { return Ok(None) };
        if now_ms() > until {
            self.pins.lock().unwrap().remove(guest_id);
            return Ok(None);
        }
        let r = call(reqwest::Method::GET, &format!("{}/api/v2/pins/{id}", base()), None).await?;
        let Some(token) = r["authToken"].as_str().filter(|t| !t.is_empty()) else { return Ok(None) };
        // Le nom du compte n'est qu'un repère affiché : s'il ne vient pas, la liaison se fait quand même.
        let user = call(reqwest::Method::GET, &format!("{}/api/v2/user", base()), Some(token)).await.unwrap_or(Value::Null);
        let name = user["username"].as_str().or_else(|| user["title"].as_str()).unwrap_or("").to_string();
        // Deux vérifications en même temps : une seule enregistre (et recopie la liste).
        if self.pins.lock().unwrap().remove(guest_id).is_none() {
            return Ok(None);
        }
        let link = Link { token: token.to_string(), name, at: iso_now() };
        let mut data = self.data.lock().unwrap();
        data.insert(guest_id.to_string(), link.clone());
        self.save(&data);
        Ok(Some(link))
    }

    /// Délié par l'invité, jeton refusé par Plex, ou invité supprimé.
    pub fn forget(&self, guest_id: &str) {
        self.pins.lock().unwrap().remove(guest_id);
        let mut data = self.data.lock().unwrap();
        if data.shift_remove(guest_id).is_some() {
            self.save(&data);
        }
    }

    /// Au démarrage : liaisons d'invités qui n'existent plus.
    pub fn prune(&self, valid_ids: &[String]) {
        let mut data = self.data.lock().unwrap();
        let before = data.len();
        data.retain(|id, _| valid_ids.contains(id));
        if data.len() != before {
            self.save(&data);
        }
    }
}
