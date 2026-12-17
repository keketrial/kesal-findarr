mod common;
use common::*;
use kesal_findarr::watchlist::{self as wl, Item};
use serde_json::json;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

fn item(tv: bool, id: &str, title: &str, year: Option<&str>) -> Item {
    Item { tv, tmdb_id: id.into(), title: Some(title.into()), year: year.map(String::from) }
}

// Faux plex.tv : le catalogue (metadata) et les actions de la watchlist (discover).
#[tokio::test]
async fn watchlist_plex_retrouver_le_titre_savoir_sil_y_est_ajouter_et_retirer() {
    let mine: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(["KEYDUNE2".to_string()].into()));
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let metadata = fake_fn(|req| async move {
        if header_of(&req, "x-plex-token") != "TOK" {
            return jcode(json!({}), 401);
        }
        if req.uri().path() != "/library/metadata/matches" {
            return jcode(json!({}), 404);
        }
        let q = query_of(&req);
        let (guid, title, kind) = (q.get("guid").cloned().unwrap_or_default(), q.get("title").cloned().unwrap_or_default(), q.get("type").cloned().unwrap_or_default());
        let mc = |m: serde_json::Value| jres(json!({ "MediaContainer": { "Metadata": m } }));
        if guid == "tmdb://693134" && kind == "1" {
            return mc(json!([{ "title": "Dune: Part Two", "guid": "plex://movie/KEYDUNE2" }]));
        }
        if guid == "tmdb://95396" && kind == "2" {
            return mc(json!([{ "title": "Severance", "guid": "plex://show/KEYSEV" }]));
        }
        if title == "Sans identifiant" && kind == "1" {
            return mc(json!([{ "title": "Sans identifiant", "year": 2020, "guid": "plex://movie/KEYSANS", "Guid": [] }]));
        }
        mc(json!([]))
    })
    .await;
    let (m2, s2) = (mine.clone(), seen.clone());
    let discover = fake_fn(move |req| {
        let (mine, seen) = (m2.clone(), s2.clone());
        async move {
            if header_of(&req, "x-plex-token") != "TOK" {
                return jcode(json!({}), 401);
            }
            let path = req.uri().path().to_string();
            let method = req.method().as_str().to_string();
            if let Some(key) = path.strip_prefix("/library/metadata/").and_then(|p| p.strip_suffix("/userState")) {
                if method == "GET" {
                    return jres(json!({ "MediaContainer": { "UserState": [if mine.lock().unwrap().contains(key) { json!({ "ratingKey": key, "watchlistedAt": 1762200291 }) } else { json!({ "ratingKey": key }) }] } }));
                }
            }
            if method == "PUT" && (path == "/actions/addToWatchlist" || path == "/actions/removeFromWatchlist") {
                let add = path == "/actions/addToWatchlist";
                let k = query_of(&req).get("ratingKey").cloned().unwrap_or_default();
                seen.lock().unwrap().push(format!("{}:{k}", if add { "add" } else { "remove" }));
                if add { mine.lock().unwrap().insert(k); } else { mine.lock().unwrap().remove(&k); }
                return jres(json!({}));
            }
            jcode(json!({}), 404)
        }
    })
    .await;
    std::env::set_var("PLEX_METADATA_URL", &metadata.base);
    std::env::set_var("PLEX_DISCOVER_URL", &discover.base);
    kesal_findarr::i18n::set_lang("fr");
    // par identifiant TMDB (film et série) ; déjà dans la liste / pas encore
    assert_eq!(wl::state("TOK", &item(false, "693134", "Dune : Deuxième partie", Some("2024"))).await.unwrap(), (true, true));
    assert_eq!(wl::state("TOK", &item(true, "95396", "Severance", None)).await.unwrap(), (true, false));
    // repli par titre et année quand l'identifiant TMDB est inconnu de Plex
    assert_eq!(wl::state("TOK", &item(false, "", "Sans identifiant", Some("2021"))).await.unwrap(), (true, false));
    // titre que Plex ne connaît pas
    assert_eq!(wl::state("TOK", &item(false, "1", "Inconnu total", Some("2000"))).await.unwrap(), (false, false));
    let e = wl::set("TOK", &item(false, "1", "Inconnu total", None), true).await.unwrap_err();
    assert!(e.msg.contains("introuvable"), "{}", e.msg);
    // ajouter puis retirer
    assert_eq!(wl::set("TOK", &item(true, "95396", "Severance", None), true).await.unwrap(), (true, true));
    assert!(wl::state("TOK", &item(true, "95396", "Severance", None)).await.unwrap().1);
    wl::set("TOK", &item(true, "95396", "Severance", None), false).await.unwrap();
    assert!(!wl::state("TOK", &item(true, "95396", "Severance", None)).await.unwrap().1);
    assert_eq!(*seen.lock().unwrap(), vec!["add:KEYSEV", "remove:KEYSEV"]);
    // mauvais token : message clair
    let e = wl::state("MAUVAIS", &item(true, "95396", "Severance", None)).await.unwrap_err();
    assert!(e.msg.contains("votre compte Plex"), "{}", e.msg);
}

#[tokio::test]
async fn routes_watchlist_plex_seulement() {
    let s = start(Opts { disabled: true, ..Default::default() }).await;
    // sans Plex : pas de watchlist, sans erreur
    assert_eq!(s.get("/api/watchlist?type=movie&tmdbId=1&title=X").await.json, json!({ "available": false }));
    assert_eq!(s.post("/api/watchlist", json!({ "type": "movie", "tmdbId": 1, "title": "X", "on": true })).await.status, 400);
    // avec Jellyfin : pareil
    s.post("/api/config", json!({ "mediaServer": "jellyfin", "jellyfin": { "url": "http://127.0.0.1:1", "key": "k" } })).await;
    assert_eq!(s.get("/api/watchlist?type=movie&tmdbId=1&title=X").await.json, json!({ "available": false }));
}
