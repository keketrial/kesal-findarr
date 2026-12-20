mod common;
use common::*;
use serde_json::json;

// Le rangement est réservé au propriétaire, reprend les connexions de findarr et reste en essai à blanc.
#[tokio::test]
async fn rangement_proprietaire_seulement_et_essai_a_blanc() {
    let cfg = json!({ "tmdb": { "key": "cle-tmdb-test" }, "plex": { "url": "http://plex.invalide:32400", "token": "jeton-plex" }, "qbittorrent": { "url": "http://qbit.invalide:8080", "user": "admin", "pass": "mdp-qbit" } });
    let s = start(Opts { config: Some(cfg), rangement: true, ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;

    // Fermé sans connexion et aux invités.
    assert_eq!(s.get("/api/rangement/status").await.status, 401);
    assert_eq!(s.get_as("/api/rangement/status", &guest).await.status, 403);
    assert_eq!(s.call("POST", "/api/rangement/run", Some(json!({})), &guest).await.status, 403);
    assert_eq!(s.call("GET", "/api/rangement/settings", None, &guest).await.status, 403);

    // Le propriétaire le voit, en essai à blanc, et l'écriture est refusée.
    let st = s.get_as("/api/rangement/status", &owner).await;
    assert_eq!(st.status, 200);
    let run = s.post_as("/api/rangement/run", json!({}), &owner).await;
    assert_eq!(run.status, 403, "rien ne s'écrit en essai à blanc");
    // Supprimer (retirer du dossier d'arrivée) : fermé aux invités et refusé en simulation.
    assert_eq!(s.call("POST", "/api/rangement/delete", Some(json!({ "noms": ["x"] })), &guest).await.status, 403);
    let del = s.post_as("/api/rangement/delete", json!({ "noms": ["x"] }), &owner).await;
    assert_eq!(del.status, 403, "rien ne se supprime en simulation");

    // Connexions reprises de findarr, sans rien exposer : le jeton n'est jamais renvoyé.
    let set = s.get_as("/api/rangement/settings", &owner).await;
    assert_eq!(set.status, 200);
    assert_eq!(set.json["essai"], true);
    assert_eq!(set.json["plex_url"], "http://plex.invalide:32400");
    assert_eq!(set.json["qbittorrent_user"], "admin");
    assert_eq!(set.json["secrets"]["tmdb"]["ok"], true);
    assert_eq!(set.json["secrets"]["plex"]["ok"], true);
    assert_eq!(set.json["secrets"]["qbittorrent"]["ok"], true);
    let texte = set.json.to_string();
    for secret in ["cle-tmdb-test", "jeton-plex", "mdp-qbit"] {
        assert!(!texte.contains(secret), "{secret} ne doit pas sortir");
    }

    // Les fichiers de l'interface sont servis, et les appels de l'interface visent /api/rangement.
    let page = reqwest::get(format!("{}/rangement/", s.base)).await.unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.text().await.unwrap().contains("id=\"tabs\""));
    let js = reqwest::get(format!("{}/rangement/app.js", s.base)).await.unwrap().text().await.unwrap();
    assert!(js.contains("/api/rangement/status") && !js.contains("\"/api/status"));

    // Le drapeau de l'interface principale.
    assert_eq!(s.get_as("/api/config", &owner).await.json["rangement"], true);
    // La version du serveur s'affiche en bas de l'interface : propriétaire comme invité.
    assert_eq!(s.get_as("/api/config", &owner).await.json["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(s.get_as("/api/config", &guest).await.json["version"], env!("CARGO_PKG_VERSION"));
}

// Sans rangement monté (RANGEMENT=off), l'onglet n'apparaît pas et les routes n'existent pas.
#[tokio::test]
async fn sans_rangement_rien_n_est_expose() {
    let s = start(Opts::default()).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    assert_eq!(s.get_as("/api/rangement/status", &owner).await.status, 404);
    assert_eq!(s.get_as("/api/config", &owner).await.json["rangement"], false);
}

// Les connexions se règlent à un seul endroit (les réglages de l'appli) : le Rangement n'en garde pas de copie à part.
#[tokio::test]
async fn reglages_uniques_connexions_et_correspondance_des_dossiers() {
    let cfg = json!({ "plex": { "url": "http://plex.invalide:32400", "token": "jeton-plex" }, "qbittorrent": { "url": "http://qbit.invalide:8080", "user": "admin", "pass": "mdp-qbit" }, "downloader": "transmission" });
    let s = start(Opts { config: Some(cfg), rangement: true, ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;

    // Le client choisi est connu de l'interface (propriétaire) ; un invité ne reçoit son nom que s'il peut télécharger.
    assert_eq!(s.get_as("/api/config", &owner).await.json["downloader"], "transmission");
    assert_eq!(s.get_as("/api/config", &guest).await.json["client"], "");

    // Enregistrer les réglages du Rangement SANS champs de connexion les laisse tels quels (le cadre n'envoie plus que le sien).
    let r = s.post_as("/api/rangement/settings", json!({ "language": "fr-FR", "inputs": [], "destinations": {}, "film_libraries": [], "rules": [], "ha_url": "", "naming": { "preset": "keep" }, "essai": true, "copy_method": "auto", "scan_interval_min": 2, "auto_range": false }), &owner).await;
    assert_eq!(r.status, 200, "{:?}", r.json);
    let set = s.get_as("/api/rangement/settings", &owner).await;
    assert_eq!(set.json["plex_url"], "http://plex.invalide:32400");
    assert_eq!(set.json["qbittorrent_url"], "http://qbit.invalide:8080");
    assert_eq!(set.json["secrets"]["plex"]["ok"], true);
    assert_eq!(set.json["secrets"]["qbittorrent"]["ok"], true, "le mot de passe n'est pas effacé");

    // La correspondance des dossiers se règle dans l'appli, passe au Rangement, et peut être vidée.
    assert_eq!(s.post_as("/api/config", json!({ "downloadPaths": "/downloads = /mnt/torrents" }), &owner).await.status, 200);
    assert_eq!(s.get_as("/api/rangement/settings", &owner).await.json["qbittorrent_paths"], "/downloads = /mnt/torrents");
    assert_eq!(s.get_as("/api/rangement/settings", &owner).await.json["downloader"], serde_json::Value::Null);
    assert_eq!(s.post_as("/api/config", json!({ "downloadPaths": "pas une correspondance" }), &owner).await.status, 400);
    assert_eq!(s.post_as("/api/config", json!({ "downloadPaths": "" }), &owner).await.status, 200);
    assert_eq!(s.get_as("/api/rangement/settings", &owner).await.json["qbittorrent_paths"], "", "une correspondance vidée reste vidée");
    assert_eq!(s.get_as("/api/config", &owner).await.json["downloadPaths"], "");
}
