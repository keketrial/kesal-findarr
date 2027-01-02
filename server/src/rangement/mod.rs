//! Rangement des téléchargements dans la bibliothèque (ex-« kesal-rangeur », intégré à findarr).
//!
//! Le moteur reconnaît chaque téléchargement (TMDB), choisit le dossier d'arrivée, renomme et copie.
//! Il est en **essai à blanc par défaut** : tant que ce mode est actif, rien n'est écrit.
pub mod api;
pub mod config;
pub mod exec;
pub mod ignores;
pub mod lang;
pub mod library;
pub mod naming;
pub mod norm;
pub mod notify;
pub mod orders;
pub mod parser;
pub mod plan;
pub mod qbit;
pub mod regroup;
pub mod replace;
pub mod serveur;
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
            let (a, b, c, d) = (app.clone(), app.clone(), app.clone(), app.clone());
            let _ = st.follow.set(api::Follow {
                automatic: Box::new(move || a.watcher().automatic()),
                ranged: Box::new(move |title| {
                    use crate::pushes::{Event, Note};
                    b.pushes.owner(Event::Follow, Note { title: crate::i18n::t("Disponible dans la bibliothèque"), body: title.to_string(), url: "/" });
                }),
                filed: Box::new(move |tv, id| d.filed(format!("{}{id}", if tv { "tv" } else { "movie" }))),
                replaced: Box::new(move |title, r| {
                    use crate::i18n::{t, tf};
                    use crate::pushes::{Event, Note};
                    let (head, body) = match r {
                        Ok(n) if n > 1 => (t("Version remplacée"), tf("{title} : {n} épisodes", &[("title", &title), ("n", &n)])),
                        Ok(_) => (t("Version remplacée"), title.to_string()),
                        Err(why) => (t("Remplacement à finir vous-même"), format!("{title} : {why}")),
                    };
                    c.pushes.owner(Event::Follow, Note { title: head, body, url: "/#library" });
                }),
            });
            api::start_background(&st);
            let _ = app.rangement.set(st.clone());
            // Sans dossier imposé dans les réglages, on demande au client où il enregistre (sans retarder le démarrage s'il ne répond pas).
            let app = app.clone();
            tokio::spawn(async move {
                if app.detect_client_dir().await {
                    reprendre(&app, &st).await;
                }
            });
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
    // Remontée : une connexion réglée seulement dans le Rangement (avant 2.3.0) passe dans les réglages de l'appli, où elle est
    // maintenant gérée ; sinon elle resterait active sans apparaître nulle part.
    {
        let cfg = st.cfg.read().await;
        let sec = config::Secrets::load(&cfg.data_dir);
        let i = &cfg.integrations;
        let mut up = false;
        for (svc, url, secret_key, secret) in [("plex", &i.plex_url, "token", &sec.plex), ("jellyfin", &i.jellyfin_url, "key", &sec.jellyfin), ("qbittorrent", &i.qbittorrent_url, "pass", &sec.qbittorrent)] {
            if app.c(&format!("{svc}.url")).trim().is_empty() && !url.trim().is_empty() && !secret.is_empty() {
                let mut c = app.config.write().unwrap();
                if !c[svc].is_object() {
                    c[svc] = serde_json::json!({});
                }
                c[svc]["url"] = serde_json::json!(url.trim());
                c[svc][secret_key] = serde_json::json!(secret);
                if svc == "qbittorrent" {
                    c[svc]["user"] = serde_json::json!(i.qbittorrent_user);
                }
                up = true;
            }
        }
        if up {
            let _ = app.save_config();
        }
    }
    let a = app.clone();
    api::inherit(st, &move |k| match k {
        "tmdb.effectiveLanguage" => a.tmdb_language(),
        "download.dir" => a.client_dir().0,
        _ => a.c(k),
    })
    .await;
    // Le dossier d'arrivée lié au client donne maintenant la correspondance de son dossier : la ligne équivalente des
    // correspondances avancées ferait doublon (deux endroits pour le même réglage), on la retire.
    let cfg = st.cfg.read().await;
    let dir = crate::paths::trim(&cfg.integrations.download_dir).to_string();
    if cfg.client_input().is_some() && !dir.is_empty() {
        let cur = app.c("downloadPaths");
        let kept: Vec<&str> = cur.lines().filter(|l| l.split_once('=').map_or(true, |(k, _)| crate::paths::trim(k.trim()) != dir)).collect();
        if kept.len() != cur.lines().count() {
            app.config.write().unwrap()["downloadPaths"] = serde_json::json!(kept.join("\n"));
            let _ = app.save_config();
        }
    }
}
