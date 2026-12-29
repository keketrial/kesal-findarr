mod common;
use common::*;
use kesal_findarr::downloader::{transmission_url, Conf, Downloader, Kind};
use kesal_findarr::qbit::Added;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

fn conf(kind: Kind, url: &str) -> Conf {
    Conf { kind, url: url.into(), user: "u".into(), pass: "p".into(), savepath: "/downloads".into(), category: "arr".into(), folder: String::new() }
}

#[test]
fn le_client_se_choisit_par_son_nom_et_par_defaut_c_est_qbittorrent() {
    assert_eq!(Kind::parse(""), Kind::Qbittorrent);
    assert_eq!(Kind::parse("qbittorrent"), Kind::Qbittorrent);
    assert_eq!(Kind::parse("Transmission"), Kind::Transmission);
    assert_eq!(Kind::parse("deluge"), Kind::Deluge);
    assert_eq!(Kind::parse("folder"), Kind::Folder);
    assert_eq!(Kind::parse("n'importe quoi"), Kind::Qbittorrent);
    assert_eq!(transmission_url("http://h:9091"), "http://h:9091/transmission/rpc");
    assert_eq!(transmission_url("http://h:9091/"), "http://h:9091/transmission/rpc");
    assert_eq!(transmission_url("http://h:9091/transmission/"), "http://h:9091/transmission/rpc");
    assert_eq!(transmission_url("http://h/rpc"), "http://h/rpc");
    // l'hôte s'appelle « transmission » (service docker-compose) : ce n'est pas un chemin
    assert_eq!(transmission_url("http://transmission:9091"), "http://transmission:9091/transmission/rpc");
    assert_eq!(transmission_url("http://transmission:9091/"), "http://transmission:9091/transmission/rpc");
    assert_eq!(transmission_url("https://nas.local/proxy/transmission"), "https://nas.local/proxy/transmission/rpc");
}

// Dossier surveillé : le .torrent y est déposé (jamais à moitié écrit), un doublon est reconnu, un dossier absent est expliqué.
#[tokio::test]
async fn dossier_surveille() {
    let t = tempfile::tempdir().unwrap();
    let d = Downloader::new();
    let mut c = conf(Kind::Folder, "");
    c.folder = t.path().display().to_string();
    assert!(c.configured());
    assert!(d.ping(&c).await.unwrap().contains(&c.folder));
    assert_eq!(d.add(&c, b"d4:infod4:name1:aee", "release-42.torrent").await.unwrap(), Some(Added::Added));
    assert_eq!(std::fs::read(t.path().join("release-42.torrent")).unwrap(), b"d4:infod4:name1:aee");
    assert_eq!(d.add(&c, b"x", "release-42.torrent").await.unwrap(), Some(Added::Duplicate));
    // aucun fichier provisoire ne traîne, et un nom douteux ne sort pas du dossier
    assert_eq!(d.add(&c, b"y", "../../etc/passwd").await.unwrap(), Some(Added::Added));
    let noms: Vec<String> = std::fs::read_dir(t.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(noms.iter().all(|n| !n.ends_with(".tmp") && !n.starts_with(".kesal")), "{noms:?}");
    assert!(noms.iter().any(|n| n.ends_with("passwd.torrent")) && noms.len() == 2, "{noms:?}");
    assert!(d.active(&c, false).await.unwrap().is_empty());
    c.folder = t.path().join("absent").display().to_string();
    assert!(d.ping(&c).await.unwrap_err().msg.contains("not found") || d.ping(&c).await.unwrap_err().msg.contains("introuvable"));
    c.folder = String::new();
    assert!(!c.configured());
}

// Transmission (faux serveur RPC) : poignée de main 409 + identifiant de session, ajout, doublon, liste filtrée par étiquette.
#[tokio::test]
async fn transmission_simule() {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let added: Arc<Mutex<Vec<String>>> = Arc::default();
    let (s2, a2) = (seen.clone(), added.clone());
    let srv = fake_fn(move |req| {
        let (seen, added) = (s2.clone(), a2.clone());
        async move {
            let sid = header_of(&req, "x-transmission-session-id");
            let auth = header_of(&req, "authorization");
            if auth.is_empty() { return status(401); }
            if sid != "SESSION-1" {
                let mut r = status(409);
                r.headers_mut().insert("x-transmission-session-id", "SESSION-1".parse().unwrap());
                return r;
            }
            let body: Value = serde_json::from_str(&body_of(req).await).unwrap();
            let m = body["method"].as_str().unwrap().to_string();
            seen.lock().unwrap().push(m.clone());
            match m.as_str() {
                "session-get" => jres(json!({ "result": "success", "arguments": { "version": "4.0.6 (38c164933e)" } })),
                "torrent-add" => {
                    let meta = body["arguments"]["metainfo"].as_str().unwrap().to_string();
                    assert_eq!(body["arguments"]["download-dir"], "/downloads");
                    assert_eq!(body["arguments"]["labels"], json!(["arr"]));
                    let mut a = added.lock().unwrap();
                    if a.contains(&meta) { jres(json!({ "result": "success", "arguments": { "torrent-duplicate": { "id": 1, "name": "x" } } })) } else { a.push(meta); jres(json!({ "result": "success", "arguments": { "torrent-added": { "id": 1, "name": "x" } } })) }
                }
                "torrent-get" => jres(json!({ "result": "success", "arguments": { "torrents": [
                    { "name": "En cours", "hashString": "h1", "percentDone": 0.4, "rateDownload": 1000, "totalSize": 5000, "eta": 30, "doneDate": 0, "labels": ["arr"] },
                    { "name": "Autre catégorie", "hashString": "h2", "percentDone": 0.1, "rateDownload": 1, "totalSize": 5, "eta": -1, "doneDate": 0, "labels": ["tv"] },
                    { "name": "Fini il y a longtemps", "hashString": "h3", "percentDone": 1.0, "rateDownload": 0, "totalSize": 5, "eta": -1, "doneDate": 1000, "labels": ["arr"] } ] } })),
                _ => jres(json!({ "result": "method not recognized" })),
            }
        }
    })
    .await;
    let d = Downloader::new();
    let c = conf(Kind::Transmission, &srv.base);
    assert_eq!(d.ping(&c).await.unwrap(), "Transmission 4.0.6 connected");
    assert_eq!(d.add(&c, b"torrent-1", "r.torrent").await.unwrap(), Some(Added::Added));
    assert_eq!(d.add(&c, b"torrent-1", "r.torrent").await.unwrap(), Some(Added::Duplicate));
    let l = d.active(&c, false).await.unwrap();
    assert_eq!(l.len(), 1, "{l:?}");
    // un invité (strict) voit aussi ce qui porte notre étiquette
    assert_eq!(d.active(&c, true).await.unwrap().len(), 1);
    assert_eq!(l[0]["name"], "En cours");
    assert_eq!(l[0]["completed"], false);
    // mauvais identifiants (pas d'en-tête d'identification) : message clair
    let mut sans = conf(Kind::Transmission, &srv.base);
    sans.user = String::new();
    assert!(d.ping(&sans).await.unwrap_err().msg.contains("Transmission refuses"));
}

// Sans étiquettes nulle part (Transmission 3), le propriétaire voit tout ; un invité ne voit rien (pas les torrents des autres).
// Et l'état « fini » pour le Rangement : une erreur de tracker (1, 2) n'est pas une panne, seule l'erreur locale (3) en est une.
#[tokio::test]
async fn transmission_sans_etiquettes_et_etats_pour_le_rangement() {
    let srv = fake_fn(move |req| async move {
        if header_of(&req, "x-transmission-session-id") != "S" {
            let mut r = status(409);
            r.headers_mut().insert("x-transmission-session-id", "S".parse().unwrap());
            return r;
        }
        let body: Value = serde_json::from_str(&body_of(req).await).unwrap();
        assert_eq!(body["method"], "torrent-get");
        let fields = body["arguments"]["fields"].as_array().unwrap();
        if fields.iter().any(|f| f == "downloadDir") {
            let t = |name: &str, status: i64, pct: f64, err: i64| json!({ "name": name, "downloadDir": "/downloads/", "percentDone": pct, "status": status, "error": err });
            return jres(json!({ "result": "success", "arguments": { "torrents": [
                t("seed-ok", 6, 1.0, 0), t("tracker-hs", 6, 1.0, 2), t("panne-locale", 0, 1.0, 3), t("pause-fini", 0, 1.0, 0), t("verif", 2, 1.0, 0), t("en-cours", 4, 0.4, 0) ] } }));
        }
        jres(json!({ "result": "success", "arguments": { "torrents": [
            { "name": "a", "hashString": "h", "percentDone": 0.5, "rateDownload": 1, "totalSize": 5, "eta": 9, "doneDate": 0, "labels": [] } ] } }))
    })
    .await;
    let d = Downloader::new();
    let c = conf(Kind::Transmission, &srv.base);
    assert_eq!(d.active(&c, false).await.unwrap().len(), 1, "le propriétaire voit tout sans étiquettes");
    assert!(d.active(&c, true).await.unwrap().is_empty(), "un invité ne voit pas les torrents des autres");
    let l = d.torrents(&c).await.unwrap();
    let st = |n: &str| l.iter().find(|t| t.name == n).unwrap().state.clone();
    assert_eq!(st("seed-ok"), "uploading");
    assert_eq!(st("tracker-hs"), "uploading", "avertissement de tracker : le fichier est bien là");
    assert_eq!(st("panne-locale"), "error");
    assert_eq!(st("pause-fini"), "pausedUP");
    assert_eq!(st("verif"), "checkingUP");
    assert_eq!(st("en-cours"), "downloading");
    assert_eq!(l[0].content_path, "/downloads/seed-ok", "chemin = dossier + nom, sans double barre");
}

// Un .torrent hostile (imbrication sans fin, longueur énorme) est refusé sans faire déborder la pile.
#[test]
fn info_hash_refuse_un_fichier_hostile() {
    let profond = format!("d4:info{}", "l".repeat(200_000));
    assert!(kesal_findarr::qbit::info_hash(profond.as_bytes()).is_err());
    assert!(kesal_findarr::qbit::info_hash(b"d4:infod4:name18446744073709551615:xee").is_err());
    assert!(kesal_findarr::qbit::info_hash(b"d4:infod4:name1:aee").unwrap().is_some());
}

// Dossier par défaut de qBittorrent (champ « Dossier de téléchargement » laissé vide) : faux qBittorrent qui, comme le vrai, refuse
// (403) toute requête sans le cookie de session.
#[tokio::test]
async fn qbittorrent_dossier_par_defaut() {
    use axum::response::IntoResponse;
    let dir: Arc<Mutex<String>> = Arc::new(Mutex::new("/downloads/".into()));
    let d2 = dir.clone();
    let srv = fake_fn(move |req| {
        let dir = d2.clone();
        async move {
            let path = req.uri().path().to_string();
            if path == "/api/v2/auth/login" {
                let body = body_of(req).await;
                return if body.contains("username=u") && body.contains("password=p") { ([("set-cookie", "SID=QB-DIR; HttpOnly; SameSite=Strict; path=/")], "Ok.").into_response() } else { "Fails.".into_response() };
            }
            if !header_of(&req, "cookie").contains("SID=QB-DIR") {
                return status(403);
            }
            let dir = dir.lock().unwrap().clone();
            match path.as_str() {
                "/api/v2/app/defaultSavePath" => dir.into_response(),
                "/api/v2/app/preferences" => jres(json!({ "save_path": dir, "temp_path": "/downloads/incomplete/", "temp_path_enabled": true })),
                _ => status(404),
            }
        }
    })
    .await;
    let d = Downloader::new();
    let mut c = conf(Kind::Qbittorrent, &srv.base);
    c.savepath = String::new();
    assert_eq!(d.default_dir(&c).await.unwrap(), "/downloads", "sans la barre finale");
    *dir.lock().unwrap() = "/data/Mes téléchargements".into();
    assert_eq!(d.default_dir(&c).await.unwrap(), "/data/Mes téléchargements");
    // qBittorrent sous Windows
    *dir.lock().unwrap() = "D:\\Downloads\\".into();
    assert_eq!(d.default_dir(&c).await.unwrap(), "D:\\Downloads");
    *dir.lock().unwrap() = "downloads".into();
    assert_eq!(d.default_dir(&c).await.unwrap(), "", "chemin incomplet : rien n'est proposé");
    *dir.lock().unwrap() = "/".into();
    assert_eq!(d.default_dir(&c).await.unwrap(), "/");
    // mauvais mot de passe : une erreur, pas un dossier vide pris pour une réponse
    let mut faux = conf(Kind::Qbittorrent, &srv.base);
    faux.pass = "autre".into();
    assert!(Downloader::new().default_dir(&faux).await.is_err());
}

/// Faux Deluge (interface web, JSON-RPC sur /json) : mot de passe « p », cookie de session exigé, démon à connecter la première fois.
async fn faux_deluge(config: Arc<Mutex<Value>>, seen: Arc<Mutex<Vec<String>>>) -> Fake {
    use axum::response::IntoResponse;
    let connected = Arc::new(Mutex::new(false));
    fake_fn(move |req| {
        let (config, seen, connected) = (config.clone(), seen.clone(), connected.clone());
        async move {
            if req.uri().path() != "/json" {
                return status(404);
            }
            let cookie = header_of(&req, "cookie");
            let body: Value = serde_json::from_str(&body_of(req).await).unwrap();
            let m = body["method"].as_str().unwrap().to_string();
            seen.lock().unwrap().push(m.clone());
            let ok = |v: Value| jres(json!({ "result": v, "error": null, "id": body["id"] }));
            if m == "auth.login" {
                return if body["params"][0] == "p" { ([("set-cookie", "_session_id=DELUGE-1; Expires=Fri, 01 Jan 2100 00:00:00 GMT; Path=/json")], ok(json!(true))).into_response() } else { ok(json!(false)) };
            }
            if !cookie.contains("_session_id=DELUGE-1") {
                return jres(json!({ "result": null, "error": { "message": "Not authenticated", "code": 1 }, "id": body["id"] }));
            }
            match m.as_str() {
                "web.connected" => ok(json!(*connected.lock().unwrap())),
                "web.get_hosts" => ok(json!([["0c26e8a0a0b54a4cbc3c0f8e2d8a2a55", "127.0.0.1", 58846, "localclient"]])),
                "web.connect" => {
                    assert_eq!(body["params"][0], "0c26e8a0a0b54a4cbc3c0f8e2d8a2a55");
                    *connected.lock().unwrap() = true;
                    ok(Value::Null)
                }
                // comme le vrai : une méthode du démon appelée avant web.connect est inconnue
                _ if !*connected.lock().unwrap() => jres(json!({ "result": null, "error": { "message": "Unknown method", "code": 2 }, "id": body["id"] })),
                "core.get_config_value" => ok(config.lock().unwrap()[body["params"][0].as_str().unwrap()].clone()),
                "core.get_config_values" => {
                    let c = config.lock().unwrap();
                    ok(Value::Object(body["params"][0].as_array().unwrap().iter().map(|k| (k.as_str().unwrap().to_string(), c[k.as_str().unwrap()].clone())).collect()))
                }
                _ => jres(json!({ "result": null, "error": { "message": "Unknown method", "code": 2 }, "id": body["id"] })),
            }
        }
    })
    .await
}

// Dossier par défaut de Deluge : identification, connexion au démon, puis lecture du réglage `download_location`.
#[tokio::test]
async fn deluge_dossier_par_defaut() {
    let config = Arc::new(Mutex::new(json!({ "download_location": "/downloads/", "move_completed": false, "move_completed_path": "/downloads/termines" })));
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let srv = faux_deluge(config.clone(), seen.clone()).await;
    let d = Downloader::new();
    let mut c = conf(Kind::Deluge, &format!("{}/", srv.base));
    c.savepath = String::new();
    assert_eq!(d.default_dir(&c).await.unwrap(), "/downloads", "sans la barre finale");
    {
        let s = seen.lock().unwrap();
        assert_eq!(&s[..4], ["auth.login", "web.connected", "web.get_hosts", "web.connect"], "{s:?}");
        assert_eq!(s.iter().filter(|m| *m == "auth.login").count(), 1, "une seule identification : {s:?}");
    }
    // Deluge déplace les téléchargements terminés ailleurs : c'est LÀ que les fichiers finis arrivent, donc ce dossier qu'il faut surveiller.
    config.lock().unwrap()["move_completed"] = json!(true);
    assert_eq!(d.default_dir(&c).await.unwrap(), "/downloads/termines");
    // … sauf si ce second dossier n'est pas renseigné
    config.lock().unwrap()["move_completed_path"] = json!("");
    assert_eq!(d.default_dir(&c).await.unwrap(), "/downloads");
    // Deluge sous Windows
    *config.lock().unwrap() = json!({ "download_location": "D:\\Downloads", "move_completed": false, "move_completed_path": "" });
    assert_eq!(d.default_dir(&c).await.unwrap(), "D:\\Downloads");
    // mauvais mot de passe : une erreur claire
    let mut faux = conf(Kind::Deluge, &srv.base);
    faux.pass = "autre".into();
    assert!(Downloader::new().default_dir(&faux).await.unwrap_err().msg.contains("Deluge"));
}
