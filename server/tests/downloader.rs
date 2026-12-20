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
    assert!(d.active(&c).await.unwrap().is_empty());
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
    let l = d.active(&c).await.unwrap();
    assert_eq!(l.len(), 1, "{l:?}");
    assert_eq!(l[0]["name"], "En cours");
    assert_eq!(l[0]["completed"], false);
    // mauvais identifiants (pas d'en-tête d'identification) : message clair
    let mut sans = conf(Kind::Transmission, &srv.base);
    sans.user = String::new();
    assert!(d.ping(&sans).await.unwrap_err().msg.contains("Transmission refuses"));
}
