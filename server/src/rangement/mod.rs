//! Rangement des téléchargements dans la bibliothèque (ex-« kesal-rangeur », intégré à findarr).
//!
//! Le moteur reconnaît chaque téléchargement (TMDB), choisit le dossier d'arrivée, renomme et copie.
//! Il est en **essai à blanc par défaut** : tant que ce mode est actif, rien n'est écrit.
pub mod api;
pub mod config;
pub mod exec;
pub mod ignores;
pub mod library;
pub mod naming;
pub mod norm;
pub mod notify;
pub mod parser;
pub mod plan;
pub mod qbit;
pub mod regroup;
pub mod replace;
pub mod tmdb;

use std::path::PathBuf;
use std::sync::Arc;

/// Démarre le rangement : dossier `RANGEMENT_DIR` (par défaut `<DATA_DIR>/rangement`), réglages dans `config.toml`.
/// Désactivable avec `RANGEMENT=off`.
pub async fn init(app: &Arc<crate::state::AppState>) {
    if std::env::var("RANGEMENT").map(|v| v == "off").unwrap_or(false) {
        return;
    }
    let base = PathBuf::from(std::env::var("DATA_DIR").unwrap_or_else(|_| "/data".into()));
    let dir = std::env::var("RANGEMENT_DIR").map(PathBuf::from).unwrap_or_else(|_| base.join("rangement"));
    match api::build(dir.join("config.toml"), dir).await {
        Ok(st) => {
            reprendre(app, &st).await;
            api::start_background(&st);
            let _ = app.rangement.set(st);
        }
        Err(e) => eprintln!("[rangement] démarrage impossible : {e}"),
    }
}

/// Reprend (sans rien écraser) les connexions de findarr : à appeler au démarrage et après chaque enregistrement des réglages.
pub async fn reprendre(app: &Arc<crate::state::AppState>, st: &Arc<api::AppState>) {
    // Migration : la correspondance des dossiers du client de téléchargement était réglée dans le Rangement ; elle passe dans les
    // réglages de l'appli (un seul endroit). On la remonte une fois, si l'appli n'en a pas encore.
    // Fait une seule fois : la clé existe ensuite (même vide), ce qui permet de la vider plus tard sans que l'ancienne revienne.
    if app.cfg("downloadPaths").is_none() {
        let old = st.cfg.read().await.integrations.qbittorrent_paths.iter().map(|(a, b)| format!("{a} = {b}")).collect::<Vec<_>>().join("\n");
        app.config.write().unwrap()["downloadPaths"] = serde_json::json!(old);
        let _ = app.save_config();
    }
    let a = app.clone();
    api::inherit(st, &move |k| a.c(k)).await;
}
