//! kesal-findarr : le serveur (API + interface web) en un seul programme.
pub mod alerts;
pub mod auth;
pub mod bundle;
pub mod history;
pub mod http;
pub mod i18n;
pub mod jellyfin;
pub mod journal;
pub mod matching;
pub mod countries;
pub mod mylist;
pub mod net;
pub mod paths;
pub mod plex;
pub mod port;
pub mod plexlink;
pub mod pushes;
pub mod demand;
pub mod downloader;
pub mod qbit;
pub mod mcp;
pub mod rangement;
pub mod release;
pub mod requests;
pub mod routes;
pub mod seasons;
pub mod state;
pub mod store;
pub mod tmdb;
pub mod torznab;
pub mod util;
pub mod watch;
pub mod watchlist;
pub mod web;
#[cfg(windows)]
pub mod win;

use std::path::PathBuf;
use std::sync::Arc;

/// Prépare l'application d'après les variables d'environnement (comme l'ancienne version Node).
/// Erreur : le fichier des comptes est abîmé (voir `Auth::check_file`).
pub fn from_env() -> Result<Arc<state::AppState>, String> {
    let data_dir = PathBuf::from(std::env::var("DATA_DIR").unwrap_or_else(|_| "/data".into()));
    let config_file = std::env::var("CONFIG_FILE").map(PathBuf::from).unwrap_or_else(|_| data_dir.join("config.json"));
    let mut config = state::config_from_env();
    // Réglages saisis dans l'interface : conservés dans /data (volume) et prioritaires sur le .env.
    let mut saved = store::read_json(&config_file);
    let auth_file = std::env::var("AUTH_FILE").map(PathBuf::from).unwrap_or_else(|_| data_dir.join("auth.json"));
    if let Some(l) = saved.as_ref().and_then(|s| s["lang"].as_str()).filter(|l| !l.is_empty()) {
        i18n::set_lang(l); // le message ci-dessous s'affiche avant la lecture des réglages
    }
    auth::Auth::check_file(&auth_file)?;
    // Une seule fois (marqueur écrit dans le fichier) : voir `legacy_savepath`.
    if saved.as_ref().map_or(true, |s| s.get("savepathChecked").is_none()) {
        let env_set = std::env::var("QBIT_SAVEPATH").map_or(false, |v| !v.is_empty());
        let file = legacy_savepath(&config, saved.take(), auth_file.exists(), env_set);
        let _ = store::write_json(&config_file, &file, true);
        saved = Some(file);
    }
    if let Some(saved) = &saved {
        state::merge_defined(&mut config, saved);
    }
    let auth = auth::Auth::new(auth_file, std::env::var("APP_PASSWORD").ok(), std::env::var("AUTH").map(|v| v == "off").unwrap_or(false));
    let trust = net::Trust::from_env(std::env::var("TRUST_PROXY").ok());
    let static_dir = std::env::var("STATIC_DIR").ok().map(PathBuf::from).filter(|p| p.exists());
    Ok(state::AppState::new(config, config_file, &data_dir, auth, trust, static_dir))
}

/// Jusqu'à la 2.3.1, le dossier de téléchargement valait « /downloads » quand il n'était écrit nulle part. Au premier démarrage d'une
/// version qui ne l'impose plus, une installation existante (déjà configurée) qui comptait dessus le reçoit par écrit ; une nouvelle
/// installation part du dossier par défaut du client (champ vide), et un dossier vidé exprès (clé présente, vide) reste vide.
/// Renvoie le contenu du fichier de réglages à écrire, marqué `savepathChecked` : la question n'est posée qu'une fois, sinon un dossier
/// vidé plus tard (les valeurs vides ne survivent pas à la fusion avec les variables d'environnement) redeviendrait « /downloads ».
pub fn legacy_savepath(env_config: &serde_json::Value, saved: Option<serde_json::Value>, has_account: bool, env_set: bool) -> serde_json::Value {
    let existing = saved.is_some() || has_account;
    let mut file = saved.unwrap_or_else(|| serde_json::json!({}));
    let url = |v: &serde_json::Value| v["qbittorrent"]["url"].as_str().map_or(false, |u| !u.trim().is_empty());
    let written = file["qbittorrent"].get("savepath").is_some();
    if existing && (url(&file) || url(env_config)) && !env_set && !written {
        file["qbittorrent"]["savepath"] = serde_json::json!("/downloads");
    }
    file["savepathChecked"] = serde_json::json!(true);
    file
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn dossier_de_telechargement_par_defaut_selon_l_installation() {
        let env = json!({ "qbittorrent": { "url": "http://qbit:8080" } });
        let run = |saved: Option<serde_json::Value>, has_account: bool, env_set: bool| {
            let f = super::legacy_savepath(&env, saved, has_account, env_set);
            assert_eq!(f["savepathChecked"], true);
            f["qbittorrent"].get("savepath").and_then(|v| v.as_str()).map(String::from)
        };
        assert_eq!(run(None, false, false), None, "nouvelle installation : le dossier par défaut du client");
        assert_eq!(run(None, true, false).as_deref(), Some("/downloads"), "installation existante réglée par variables : comme avant");
        assert_eq!(run(Some(json!({ "lang": "fr" })), true, false).as_deref(), Some("/downloads"), "réglages enregistrés sans dossier : comme avant");
        assert_eq!(run(Some(json!({ "qbittorrent": { "savepath": "/data/dl" } })), true, false).as_deref(), Some("/data/dl"));
        assert_eq!(run(Some(json!({ "qbittorrent": { "savepath": "" } })), true, false).as_deref(), Some(""), "vidé exprès : reste vide");
        assert_eq!(run(None, true, true), None, "la variable QBIT_SAVEPATH décide");
        // sans client de téléchargement réglé, rien à préserver
        assert_eq!(super::legacy_savepath(&json!({}), Some(json!({ "lang": "fr" })), true, false)["qbittorrent"].get("savepath"), None);
    }

    // La question n'est posée qu'une fois : un fichier déjà marqué n'est plus jamais complété (voir `from_env`), même si le dossier,
    // vidé depuis, n'y figure plus.
    #[test]
    fn un_dossier_vide_apres_coup_ne_redevient_pas_downloads() {
        let env = json!({ "qbittorrent": { "url": "http://qbit:8080" } });
        let premier = super::legacy_savepath(&env, None, false, false);
        assert!(premier.get("savepathChecked").is_some());
        // redémarrages suivants : `from_env` ne rappelle pas la fonction pour un fichier marqué
        let mut config = env.clone();
        crate::state::merge_defined(&mut config, &premier);
        assert_eq!(config["qbittorrent"].get("savepath"), None);
    }
}
