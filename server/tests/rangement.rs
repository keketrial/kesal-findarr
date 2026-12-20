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

// Un secret ne suit pas une adresse qui change ; le Rangement ne reprend un service que complet ; pas de mode réel sans simulation vue.
#[tokio::test]
async fn adresse_modifiee_secret_efface_et_garde_fous_du_mode_reel() {
    let cfg = json!({ "plex": { "url": "http://plex.invalide:32400", "token": "jeton-plex" }, "qbittorrent": { "url": "http://qbit.invalide:8080", "user": "admin", "pass": "mdp-qbit" } });
    let s = start(Opts { config: Some(cfg), rangement: true, ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;

    // Même adresse (écrite avec une barre finale) : rien n'est effacé.
    let r = s.post_as("/api/config", json!({ "plex": { "url": "http://plex.invalide:32400/" } }), &owner).await;
    assert_eq!(r.json["cleared"], json!([]));
    // Adresse changée sans nouveau jeton : le jeton de l'appli est effacé (il ne part pas vers un autre hôte) et on le dit.
    let r = s.post_as("/api/config", json!({ "plex": { "url": "http://autre-hote:32400" } }), &owner).await;
    assert_eq!(r.json["cleared"], json!(["plex"]));
    assert_eq!(s.get_as("/api/config", &owner).await.json["plexTokenSet"], false);
    // Le Rangement n'a rien repris d'incomplet : il garde son adresse ET son jeton d'avant, intacts.
    let set = s.get_as("/api/rangement/settings", &owner).await;
    assert_eq!(set.json["plex_url"], "http://plex.invalide:32400");
    assert_eq!(set.json["secrets"]["plex"]["ok"], true);
    // Adresse changée AVEC son jeton : tout est repris ensemble.
    s.post_as("/api/config", json!({ "plex": { "url": "http://nouveau:32400", "token": "nouveau-jeton" } }), &owner).await;
    assert_eq!(s.get_as("/api/rangement/settings", &owner).await.json["plex_url"], "http://nouveau:32400");

    // Les réglages du Rangement ne sortent pas de l'essai à blanc tant qu'aucune simulation n'a été vue.
    let corps = |essai: bool| json!({ "language": "fr-FR", "inputs": [], "destinations": {}, "film_libraries": [], "rules": [], "ha_url": "", "naming": { "preset": "keep" }, "essai": essai, "copy_method": "auto", "scan_interval_min": 5000, "auto_range": true });
    assert_eq!(s.post_as("/api/rangement/settings", corps(false), &owner).await.status, 400);
    let ok = s.post_as("/api/rangement/settings", corps(true), &owner).await;
    assert_eq!(ok.status, 200);
    let set = s.get_as("/api/rangement/settings", &owner).await;
    assert_eq!(set.json["essai"], true);
    assert_eq!(set.json["auto_range"], false, "pas de rangement automatique en essai à blanc");
    assert_eq!(set.json["scan_interval_min"], 1440, "intervalle borné");
}

// Un seul endroit pour chaque réglage : la langue des titres et le dossier de téléchargement viennent de l'appli, le mode ne bouge pas
// quand l'interface des réglages ne l'envoie pas.
#[tokio::test]
async fn langue_dossier_de_telechargement_et_mode_viennent_de_l_appli() {
    let cfg = json!({ "tmdb": { "language": "es-ES" }, "downloader": "transmission", "qbittorrent": { "url": "http://t.invalide:9091", "savepath": "/downloads/" }, "downloadPaths": "/downloads = /mnt/arrivee" });
    let s = start(Opts { config: Some(cfg), rangement: true, ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    // le premier enregistrement de l'appli propage tout au Rangement
    s.post_as("/api/config", json!({ "tmdb": { "language": "es-ES" } }), &owner).await;
    let set = s.get_as("/api/rangement/settings", &owner).await.json;
    assert_eq!(set["language"], "es-ES", "langue = celle de l'appli");
    assert_eq!(set["download_local"], "/mnt/arrivee", "dossier du client traduit par la correspondance des dossiers");
    assert_eq!(set["download_client"], "transmission");
    // l'interface des réglages n'envoie ni langue utile ni mode : la langue ne change pas, le mode reste en essai à blanc
    let corps = json!({ "language": "en-US", "inputs": [], "destinations": {}, "film_libraries": [], "rules": [], "ha_url": "", "naming": { "preset": "keep" }, "copy_method": "auto", "scan_interval_min": 0 });
    assert_eq!(s.post_as("/api/rangement/settings", corps, &owner).await.status, 200);
    let set = s.get_as("/api/rangement/settings", &owner).await.json;
    assert_eq!(set["language"], "es-ES");
    assert_eq!(set["essai"], true);
    assert_eq!(set["auto_range"], false);
    // un client « Dossier surveillé » n'a pas de dossier de téléchargement à surveiller
    s.post_as("/api/config", json!({ "downloader": "folder", "downloadFolder": "/mnt/torrents" }), &owner).await;
    assert!(s.get_as("/api/rangement/settings", &owner).await.json["download_local"].is_null());
}
