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

fn corps_rangement(inputs: serde_json::Value) -> serde_json::Value {
    json!({ "inputs": inputs, "destinations": {}, "film_libraries": [], "rules": [], "ha_url": "", "naming": { "preset": "keep" }, "copy_method": "auto", "scan_interval_min": 0 })
}

// Le dossier où le client enregistre n'est saisi qu'une fois : le dossier d'arrivée qui lui correspond est LIÉ au client. Il donne la
// correspondance des chemins (plus de syntaxe à écrire), suit un changement du dossier de téléchargement, et n'est pas écrasé par une
// interface qui ne l'a pas modifié.
#[tokio::test]
async fn dossier_d_arrivee_lie_au_client_de_telechargement() {
    let tmp = tempfile::tempdir().unwrap();
    let arr = tmp.path().join("torrents");
    std::fs::create_dir_all(arr.join("complete")).unwrap();
    let (arr_s, complete_s) = (arr.display().to_string(), arr.join("complete").display().to_string());
    let cfg = json!({ "downloader": "transmission", "qbittorrent": { "url": "http://t.invalide:9091", "savepath": "/downloads" }, "downloadPaths": format!("/downloads = {arr_s}\n/autre = /mnt/autre") });
    let s = start(Opts { config: Some(cfg), rangement: true, ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    let set = || async { s.get_as("/api/rangement/settings", &owner).await.json };

    // Le dossier du client, vu par lui puis vu d'ici, est proposé au Rangement.
    assert_eq!(set().await["download_client_dir"], "/downloads");
    assert_eq!(set().await["download_local"], arr_s);

    // Un dossier d'arrivée qui EST le dossier du client (même enregistré sans le dire, par l'assistant IA par exemple) lui est lié.
    assert_eq!(s.post_as("/api/rangement/settings", corps_rangement(json!([{ "path": arr_s }, { "path": "/mnt/resilio" }])), &owner).await.status, 200);
    let v = set().await;
    assert_eq!(v["inputs"][0]["suit_client"], true);
    assert!(v["inputs"][1].get("suit_client").is_none(), "un autre dossier d'arrivée reste indépendant");

    // La ligne équivalente des correspondances avancées ferait doublon : elle disparaît de l'appli, pas les autres ; rien ne change pour le Rangement.
    assert_eq!(s.post_as("/api/config", json!({ "releaseLang": "fr" }), &owner).await.status, 200);
    assert_eq!(s.get_as("/api/config", &owner).await.json["downloadPaths"], "/autre = /mnt/autre");
    assert_eq!(set().await["download_local"], arr_s);

    // Le dossier de téléchargement change dans l'appli : le dossier d'arrivée lié suit (chemin traduit, qui existe ici).
    s.post_as("/api/config", json!({ "qbittorrent": { "savepath": "/downloads/complete" } }), &owner).await;
    let v = set().await;
    assert_eq!(v["download_client_dir"], "/downloads/complete");
    assert_eq!(v["inputs"][0]["path"], complete_s);
    assert_eq!(v["inputs"][0]["suit_client"], true);

    // L'interface enregistre sans avoir touché au dossier lié (chemin vide) : il garde celui que l'appli connaît.
    assert_eq!(s.post_as("/api/rangement/settings", corps_rangement(json!([{ "path": "", "suit_client": true, "action": "move" }, { "path": "" }])), &owner).await.status, 200);
    let v = set().await;
    assert_eq!(v["inputs"].as_array().unwrap().len(), 1, "un dossier sans chemin n'est pas gardé");
    assert_eq!(v["inputs"][0]["path"], complete_s);
    assert_eq!(v["inputs"][0]["action"], "move");

    // L'utilisateur dit où ce dossier se trouve ici : c'est ce chemin qui fait foi (et la correspondance en découle).
    s.post_as("/api/rangement/settings", corps_rangement(json!([{ "path": arr_s, "suit_client": true }])), &owner).await;
    let v = set().await;
    assert_eq!(v["inputs"][0]["path"], arr_s);
    assert_eq!(v["download_local"], arr_s);

    // Une liste renvoyée sans le lien (assistant IA) ne le défait pas : même chemin, même dossier.
    s.post_as("/api/config", json!({ "qbittorrent": { "savepath": "/downloads/complete" } }), &owner).await;
    let lie = set().await["inputs"][0]["path"].as_str().unwrap().to_string();
    s.post_as("/api/rangement/settings", corps_rangement(json!([{ "path": "/mnt/resilio" }, { "path": lie }])), &owner).await;
    let v = set().await;
    assert!(v["inputs"][0].get("suit_client").is_none());
    assert_eq!(v["inputs"][1]["suit_client"], true);
    s.post_as("/api/rangement/settings", corps_rangement(json!([{ "path": arr_s, "suit_client": true }])), &owner).await;

    // Client « Dossier surveillé » : plus de dossier de client, le dossier d'arrivée reste surveillé comme un dossier ordinaire.
    s.post_as("/api/config", json!({ "downloader": "folder", "downloadFolder": "/mnt/depot" }), &owner).await;
    let v = set().await;
    assert_eq!(v["download_client_dir"], "");
    assert_eq!(v["inputs"][0]["path"], arr_s);
    assert!(v["inputs"][0].get("suit_client").is_none());
}

// Dossier de téléchargement laissé vide : l'appli demande au client où il enregistre (rien à deviner), et propose les dossiers des
// bibliothèques du serveur de médias comme destinations.
#[tokio::test]
async fn dossier_par_defaut_du_client_detecte_et_bibliotheques_proposees() {
    let trans = fake_fn(|req| async move {
        if header_of(&req, "x-transmission-session-id") != "S1" {
            let mut r = status(409);
            r.headers_mut().insert("x-transmission-session-id", "S1".parse().unwrap());
            return r;
        }
        let body: serde_json::Value = serde_json::from_str(&body_of(req).await).unwrap();
        match body["method"].as_str().unwrap() {
            "session-get" => jres(json!({ "result": "success", "arguments": { "version": "4.0.6", "download-dir": "/downloads/complete/" } })),
            _ => jres(json!({ "result": "success", "arguments": { "torrents": [] } })),
        }
    })
    .await;
    let tmp = tempfile::tempdir().unwrap();
    let films = tmp.path().join("films");
    std::fs::create_dir_all(&films).unwrap();
    let films_s = films.display().to_string();
    let f2 = films_s.clone();
    let plex = fake_fn(move |_req| {
        let f = f2.clone();
        async move { jres(json!({ "MediaContainer": { "Directory": [
            { "key": "1", "title": "Films", "type": "movie", "Location": [{ "path": f }] },
            { "key": "2", "title": "Séries", "type": "show", "Location": [{ "path": "/chemin/vu/par/plex/seulement" }] } ] } })) }
    })
    .await;
    let s = start(Opts { rangement: true, ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;

    // Rien n'est réglé : pas de dossier, pas de proposition.
    let c = s.get_as("/api/config", &owner).await.json;
    assert_eq!(c["qbitSavepath"], "", "plus de « /downloads » imposé au premier lancement");
    assert_eq!(c["clientDir"], "");
    let libs = s.get_as("/api/rangement/media-libraries", &owner).await.json;
    assert_eq!(libs["bibliotheques"], json!([]));

    // On enregistre le client sans dossier : son dossier par défaut est détecté et passe au Rangement.
    let r = s.post_as("/api/config", json!({ "downloader": "transmission", "qbittorrent": { "url": trans.base }, "mediaServer": "plex", "plex": { "url": plex.base, "token": "jeton-plex" } }), &owner).await;
    assert_eq!(r.status, 200);
    let c = s.get_as("/api/config", &owner).await.json;
    assert_eq!(c["clientDir"], "/downloads/complete");
    assert_eq!(c["clientDirDetected"], true);
    let v = s.get_as("/api/rangement/settings", &owner).await.json;
    assert_eq!(v["download_client_dir"], "/downloads/complete");
    assert_eq!(v["download_local"], "/downloads/complete");

    // Un dossier saisi à la main l'emporte sur la détection ; vidé, la détection revient.
    s.post_as("/api/config", json!({ "qbittorrent": { "savepath": "/data/torrents/" } }), &owner).await;
    let c = s.get_as("/api/config", &owner).await.json;
    assert_eq!((c["clientDir"].as_str().unwrap(), c["clientDirDetected"].as_bool().unwrap()), ("/data/torrents", false));
    s.post_as("/api/config", json!({ "qbittorrent": { "savepath": "" } }), &owner).await;
    assert_eq!(s.get_as("/api/config", &owner).await.json["clientDir"], "/downloads/complete");

    // Les bibliothèques de Plex, avec leur genre, et si leur dossier existe ici (sinon il faudra le choisir avec « Parcourir »).
    let libs = s.get_as("/api/rangement/media-libraries", &owner).await.json;
    assert_eq!(libs["serveur"], "Plex");
    assert_eq!(libs["bibliotheques"][0], json!({ "titre": "Films", "type": "movie", "dossiers": [{ "chemin": films_s, "ici": true }] }));
    assert_eq!(libs["bibliotheques"][1]["dossiers"][0]["ici"], false);
    // réservé au propriétaire
    s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;
    assert_eq!(s.get_as("/api/rangement/media-libraries", &guest).await.status, 403);
}

// Même parcours avec Jellyfin et qBittorrent : les bibliothèques Films et Séries de Jellyfin (/Library/VirtualFolders, réponse telle que
// Jellyfin 10.9+ la donne) sont proposées comme destinations, et le dossier par défaut de qBittorrent est détecté.
#[tokio::test]
async fn bibliotheques_jellyfin_proposees_et_dossier_par_defaut_de_qbittorrent() {
    use axum::response::IntoResponse;
    let tmp = tempfile::tempdir().unwrap();
    let (films, series) = (tmp.path().join("films"), tmp.path().join("series"));
    std::fs::create_dir_all(&films).unwrap();
    std::fs::create_dir_all(&series).unwrap();
    let (films_s, series_s) = (films.display().to_string(), series.display().to_string());
    let (f2, s2) = (films_s.clone(), series_s.clone());
    let jf = fake_fn(move |req| {
        let (f, s) = (f2.clone(), s2.clone());
        async move {
            // Jellyfin 10.11+ n'accepte plus que cet en-tête (ni X-Emby-Token, ni ?api_key=)
            if header_of(&req, "authorization") != "MediaBrowser Token=\"CLE-JF\"" {
                return status(401);
            }
            match req.uri().path() {
                "/Library/VirtualFolders" => jres(json!([
                    { "Name": "Films", "Locations": [f], "CollectionType": "movies", "ItemId": "f137a2dd21bbc1b99aa5c0f6bf02a805", "RefreshStatus": "Idle",
                      "LibraryOptions": { "Enabled": true, "PathInfos": [{ "Path": f }] } },
                    // deux dossiers pour une bibliothèque, l'un écrit avec une barre finale, l'autre absent de cette machine
                    { "Name": "Séries", "Locations": [format!("{s}/"), "/vu/par/jellyfin/seulement"], "CollectionType": "tvshows", "ItemId": "a656b907eb3a73532e40e44b968d0225" },
                    { "Name": "Musique", "Locations": ["/media/musique"], "CollectionType": "music", "ItemId": "7e64e319657a9516ec78490da03edccb" },
                    // « Contenu mixte » : Jellyfin n'envoie pas de CollectionType ; bibliothèque sans dossier : Locations vide
                    { "Name": "Divers", "Locations": [], "ItemId": "0c41907140d802bb58430fed7e2cd79e" } ])),
                _ => jres(json!({ "ServerName": "Salon", "Version": "10.10.7", "Id": "x" })),
            }
        }
    })
    .await;
    let qb = fake_fn(|req| async move {
        let path = req.uri().path().to_string();
        if path == "/api/v2/auth/login" {
            return if body_of(req).await.contains("password=bon") { ([("set-cookie", "SID=QB-RG; HttpOnly; SameSite=Strict; path=/")], "Ok.").into_response() } else { "Fails.".into_response() };
        }
        if !header_of(&req, "cookie").contains("SID=QB-RG") {
            return status(403);
        }
        match path.as_str() {
            "/api/v2/app/version" => "v5.1.2".into_response(),
            "/api/v2/app/defaultSavePath" => "/data/torrents/".into_response(),
            "/api/v2/torrents/info" => jres(json!([])),
            _ => status(404),
        }
    })
    .await;
    let s = start(Opts { rangement: true, ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    let r = s.post_as("/api/config", json!({ "downloader": "qbittorrent", "qbittorrent": { "url": qb.base, "user": "admin", "pass": "bon" },
        "mediaServer": "jellyfin", "jellyfin": { "url": format!("{}/", jf.base), "key": "CLE-JF" } }), &owner).await;
    assert_eq!(r.status, 200);

    // qBittorrent : dossier laissé vide → son dossier par défaut, sans la barre finale, repris par le Rangement.
    let c = s.get_as("/api/config", &owner).await.json;
    assert_eq!((c["clientDir"].as_str().unwrap(), c["clientDirDetected"].as_bool().unwrap()), ("/data/torrents", true));
    assert_eq!(s.get_as("/api/rangement/settings", &owner).await.json["download_client_dir"], "/data/torrents");

    // Jellyfin : Films et Séries avec leur genre, chaque dossier dit s'il existe ici ; les autres bibliothèques gardent leur genre
    // (l'interface ne propose en un clic que celles dont elle reconnaît le genre et dont le dossier existe ici).
    let libs = s.get_as("/api/rangement/media-libraries", &owner).await.json;
    assert_eq!(libs["serveur"], "Jellyfin");
    assert_eq!(libs["erreur"], serde_json::Value::Null);
    let b = libs["bibliotheques"].as_array().unwrap();
    assert_eq!(b.len(), 4, "{b:?}");
    assert_eq!(b[0], json!({ "titre": "Films", "type": "movie", "dossiers": [{ "chemin": films_s, "ici": true }] }));
    assert_eq!(b[1], json!({ "titre": "Séries", "type": "show", "dossiers": [{ "chemin": series_s, "ici": true }, { "chemin": "/vu/par/jellyfin/seulement", "ici": false }] }));
    assert_eq!((b[2]["titre"].as_str().unwrap(), b[2]["type"].as_str().unwrap()), ("Musique", "music"));
    assert_eq!(b[3], json!({ "titre": "Divers", "type": "", "dossiers": [] }));

    // Plex aussi renseigné mais Jellyfin choisi : c'est Jellyfin qui est interrogé.
    s.post_as("/api/config", json!({ "plex": { "url": "http://plex.invalide:32400", "token": "jeton-plex" } }), &owner).await;
    assert_eq!(s.get_as("/api/rangement/media-libraries", &owner).await.json["serveur"], "Jellyfin");

    // Clé refusée : pas de proposition, et la raison est dite (rien ne plante).
    s.post_as("/api/config", json!({ "jellyfin": { "key": "MAUVAISE" } }), &owner).await;
    let libs = s.get_as("/api/rangement/media-libraries", &owner).await.json;
    assert_eq!(libs["bibliotheques"], json!([]));
    assert!(libs["erreur"].as_str().unwrap().contains("401"), "{libs}");
}

// « Remplacer ma version » : propriétaire seulement, jamais en simulation, et la demande est gardée une fois le téléchargement lancé.
#[tokio::test]
async fn remplacer_ma_version_depuis_la_fiche() {
    let site = fake_fn(|req| async move {
        let host = header_of(&req, "host");
        axum::response::IntoResponse::into_response(if req.uri().path() == "/dl" {
            "d4:infod6:lengthi5e4:name19:Film.2020.MULTi.mkvee".to_string()
        } else {
            format!(r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel><item><title>Film.2020.MULTi.1080p</title><enclosure url="http://{host}/dl" length="1000"/><torznab:attr name="tmdbid" value="7"/><torznab:attr name="seeders" value="5"/></item></channel></rss>"#)
        })
    })
    .await;
    let drop = tempfile::tempdir().unwrap();
    let cfg = json!({ "indexer": { "url": site.base, "key": "CLE" }, "downloader": "folder", "downloadFolder": drop.path() });
    let s = start(Opts { config: Some(cfg), rangement: true, ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026", "download": true }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;
    let id = s.get_as("/api/search?title=Film&type=movie&tmdbId=7", &owner).await.json["releases"][0]["id"].clone();
    let body = json!({ "releaseId": id, "replace": { "type": "movie", "id": 7, "title": "Film" } });
    let count = || std::fs::read_dir(drop.path()).unwrap().count();

    assert_eq!(s.post_as("/api/download", body.clone(), &guest).await.status, 403);
    assert_eq!(s.post_as("/api/download", body.clone(), &owner).await.status, 409, "en simulation, rien ne sera remplacé : refusé avant de télécharger");
    assert_eq!(count(), 0);
    let rg = s.state.rangement.get().unwrap().clone();
    {
        let mut c = rg.cfg.write().await;
        c.essai = false;
        c.inputs = vec![kesal_findarr::rangement::config::Input { path: "/arrivee".into(), mode: "auto".into(), action: "copy".into(), settle_minutes: 0, masquer_ranges: true, suit_client: false }];
    }
    let bad = json!({ "releaseId": id, "replace": { "type": "movie", "title": "Film" } });
    assert_eq!(s.post_as("/api/download", bad, &owner).await.status, 400);
    let r = s.post_as("/api/download", body, &owner).await;
    assert_eq!((r.status, count()), (200, 1), "{}", r.json);
    let st = s.get_as("/api/rangement/status", &owner).await.json;
    assert_eq!(st["remplacer"], true);
    let o = &st["remplacements"][0];
    assert_eq!((o["tmdb_id"].clone(), o["tv"].clone(), o["noms"].clone(), o["motif"].clone()), (json!(7), json!(false), json!(["Film.2020.MULTi.mkv"]), json!("")));
    assert_eq!(s.post_as("/api/rangement/replace/cancel", json!({ "id": o["id"] }), &guest).await.status, 403);
    let r = s.post_as("/api/rangement/replace/cancel", json!({ "id": o["id"] }), &owner).await;
    assert_eq!(r.json["remplacements"], json!([]));
}
