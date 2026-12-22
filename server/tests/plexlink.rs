mod common;
use common::*;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

// Faux plex.tv complet : code de liaison, compte, catalogue et une watchlist PAR jeton.
type Lists = Arc<Mutex<HashSet<(String, String)>>>; // (jeton, titre)

#[tokio::test]
async fn un_invite_relie_son_compte_plex_et_n_ecrit_que_dans_sa_watchlist() {
    let approved = Arc::new(Mutex::new(false));
    let revoked = Arc::new(Mutex::new(false));
    let lists: Lists = Arc::default();
    let (a, r, l) = (approved.clone(), revoked.clone(), lists.clone());
    let plex = fake_fn(move |req| {
        let (approved, revoked, lists) = (a.clone(), r.clone(), l.clone());
        async move {
            let path = req.uri().path().to_string();
            let token = header_of(&req, "x-plex-token").to_string();
            if path == "/api/v2/pins" {
                return jres(json!({ "id": 42, "code": "CODE42" }));
            }
            if path == "/api/v2/pins/42" {
                return jres(json!({ "id": 42, "authToken": if *approved.lock().unwrap() { Some("TOK-SOPHIE") } else { None } }));
            }
            if path == "/api/v2/user" {
                return jres(json!({ "username": "sophie.plex" }));
            }
            if token == "TOK-SOPHIE" && *revoked.lock().unwrap() {
                return jcode(json!({}), 401);
            }
            let q = query_of(&req);
            if path == "/library/metadata/matches" {
                // Plex ne connaît pas le titre 999
                let id = q.get("guid").and_then(|g| g.strip_prefix("tmdb://")).unwrap_or("999").to_string();
                let found = if id == "999" { json!([]) } else { json!([{ "guid": format!("plex://movie/K{id}") }]) };
                return jres(json!({ "MediaContainer": { "Metadata": found } }));
            }
            if let Some(key) = path.strip_prefix("/library/metadata/").and_then(|p| p.strip_suffix("/userState")) {
                let there = lists.lock().unwrap().contains(&(token, key.to_string()));
                return jres(json!({ "MediaContainer": { "UserState": [if there { json!({ "watchlistedAt": 1 }) } else { json!({}) }] } }));
            }
            if path == "/actions/addToWatchlist" {
                lists.lock().unwrap().insert((token, q.get("ratingKey").cloned().unwrap_or_default()));
                return jres(json!({}));
            }
            jcode(json!({}), 404)
        }
    })
    .await;
    for k in ["PLEX_TV_URL", "PLEX_METADATA_URL", "PLEX_DISCOVER_URL"] {
        std::env::set_var(k, &plex.base);
    }
    let s = start(Opts { config: Some(json!({ "mediaServer": "plex", "plex": { "url": "http://127.0.0.1:1", "token": "TOK-PROPRIO" } })), ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    let id = s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await.json["guests"][0]["id"].as_str().unwrap().to_string();
    let guest = s.login("Sophie", "invites-2026").await.cookie;
    let film = |n: u32| json!({ "type": "movie", "id": n, "title": format!("Film {n}") });
    let dune = json!({ "type": "movie", "tmdbId": 1, "title": "Dune", "on": true });
    let ask = "/api/watchlist?type=movie&tmdbId=1&title=Dune";

    // Pas encore relié : ni lecture ni écriture, et surtout rien avec le jeton du propriétaire.
    assert_eq!(s.get_as("/api/plexlink", &guest).await.json, json!({ "available": true, "linked": false, "name": "" }));
    assert_eq!(s.get_as(ask, &guest).await.json, json!({ "available": false }));
    assert_eq!(s.post_as("/api/watchlist", dune.clone(), &guest).await.status, 400);
    assert!(lists.lock().unwrap().is_empty());
    assert_eq!(s.post_as("/api/plexlink", json!({}), &owner).await.status, 400, "réservé aux invités");
    s.post_as("/api/mylist", film(5), &guest).await;
    s.post_as("/api/mylist", film(999), &guest).await;

    // Liaison : code, puis accord chez Plex.
    let url = s.post_as("/api/plexlink", json!({}), &guest).await.json["url"].as_str().unwrap().to_string();
    assert!(url.starts_with("https://app.plex.tv/auth#?") && url.contains("code=CODE42"), "{url}");
    assert_eq!(s.post_as("/api/plexlink/check", json!({}), &guest).await.json["linked"], false);
    *approved.lock().unwrap() = true;
    let done = s.post_as("/api/plexlink/check", json!({}), &guest).await.json;
    assert_eq!(done, json!({ "available": true, "linked": true, "name": "sophie.plex" }), "le jeton n'est jamais renvoyé");

    // « Ma liste » est recopiée dans SA watchlist ; le titre inconnu de Plex reste non recopié ; rien n'est effacé.
    let mut saved = Value::Null;
    for _ in 0..100 {
        saved = s.get_as("/api/mylist", &guest).await.json["items"].clone();
        if saved.as_array().unwrap().iter().any(|x| x["copied"] == true) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let state: Vec<_> = saved.as_array().unwrap().iter().map(|x| (x["tmdbId"].clone(), x["copied"].clone())).collect();
    assert_eq!(state, vec![(json!("999"), json!(false)), (json!("5"), json!(true))]);
    assert_eq!(*lists.lock().unwrap(), HashSet::from([("TOK-SOPHIE".to_string(), "K5".to_string())]));

    // Ajouter : dans la sienne seulement ; le propriétaire garde la sienne.
    assert_eq!(s.post_as("/api/watchlist", dune.clone(), &guest).await.status, 200);
    assert_eq!(s.get_as(ask, &guest).await.json["inList"], true);
    assert_eq!(s.get_as(ask, &owner).await.json["inList"], false);
    assert!(lists.lock().unwrap().iter().all(|(t, _)| t == "TOK-SOPHIE"));

    // Accès retiré depuis Plex : on délie, sans retomber sur le jeton du propriétaire.
    *revoked.lock().unwrap() = true;
    assert_eq!(s.get_as(ask, &guest).await.json, json!({ "available": false, "relink": true }));
    assert_eq!(s.get_as("/api/plexlink", &guest).await.json["linked"], false);
    *revoked.lock().unwrap() = false;

    // Relier à nouveau puis délier ; puis relier et supprimer l'invité : son jeton part avec lui.
    let file = s.dir.join("plexlinks.json");
    let relink = || async {
        s.post_as("/api/plexlink", json!({}), &guest).await;
        assert_eq!(s.post_as("/api/plexlink/check", json!({}), &guest).await.json["linked"], true);
    };
    relink().await;
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(s.call("DELETE", "/api/plexlink", None, &guest).await.json["linked"], false);
    assert!(!std::fs::read_to_string(&file).unwrap().contains("TOK-SOPHIE"));
    relink().await;
    assert_eq!(s.call("DELETE", &format!("/api/auth/guests/{id}"), None, &owner).await.status, 200);
    assert!(!std::fs::read_to_string(&file).unwrap().contains("TOK-SOPHIE"));
}
