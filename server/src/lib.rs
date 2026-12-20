//! kesal-findarr : le serveur (API + interface web) en un seul programme.
pub mod alerts;
pub mod auth;
pub mod bundle;
pub mod history;
pub mod http;
pub mod i18n;
pub mod jellyfin;
pub mod matching;
pub mod mylist;
pub mod net;
pub mod plex;
pub mod downloader;
pub mod qbit;
pub mod mcp;
pub mod rangement;
pub mod release;
pub mod requests;
pub mod routes;
pub mod state;
pub mod store;
pub mod tmdb;
pub mod torznab;
pub mod util;
pub mod watch;
pub mod watchlist;
pub mod web;

use std::path::PathBuf;
use std::sync::Arc;

/// Prépare l'application d'après les variables d'environnement (comme l'ancienne version Node).
pub fn from_env() -> Arc<state::AppState> {
    let data_dir = PathBuf::from(std::env::var("DATA_DIR").unwrap_or_else(|_| "/data".into()));
    let config_file = std::env::var("CONFIG_FILE").map(PathBuf::from).unwrap_or_else(|_| data_dir.join("config.json"));
    let mut config = state::config_from_env();
    // Réglages saisis dans l'interface : conservés dans /data (volume) et prioritaires sur le .env.
    if let Some(saved) = store::read_json(&config_file) {
        state::merge_defined(&mut config, &saved);
    }
    let auth_file = std::env::var("AUTH_FILE").map(PathBuf::from).unwrap_or_else(|_| data_dir.join("auth.json"));
    let auth = auth::Auth::new(auth_file, std::env::var("APP_PASSWORD").ok(), std::env::var("AUTH").map(|v| v == "off").unwrap_or(false));
    let trust = net::Trust::from_env(std::env::var("TRUST_PROXY").ok());
    let static_dir = std::env::var("STATIC_DIR").ok().map(PathBuf::from).filter(|p| p.exists());
    state::AppState::new(config, config_file, &data_dir, auth, trust, static_dir)
}
