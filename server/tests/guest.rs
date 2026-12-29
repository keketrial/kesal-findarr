mod common;
use common::*;
use serde_json::{json, Value};

fn ids(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

// Le vrai serveur : ce qu'un invité voit, et ce qui lui reste fermé tant que le propriétaire ne l'autorise pas.
#[tokio::test]
async fn droits_dun_invite_avec_et_sans_le_droit_de_telecharger() {
    let s = start(Opts { config: Some(json!({ "indexer": { "url": "http://indexeur.invalide/", "key": "secret-indexeur" }, "qbittorrent": { "url": "http://qbit.invalide:8080" } })), ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    let created = s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await;
    assert_eq!(created.status, 200);
    let sophie = created.json["guests"][0]["id"].as_str().unwrap().to_string();
    s.post_as("/api/auth/guests", json!({ "name": "Marc", "password": "marc-mdp-2026" }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;
    let marc = s.login("Marc", "marc-mdp-2026").await.cookie;
    let c = |m: &'static str, p: String, b: Option<Value>, ck: String| {
        let s = &s;
        async move { s.call(m, &p, b, &ck).await }
    };

    // Le propriétaire voit ses réglages ; l'invité n'en reçoit qu'une version réduite, sans adresse ni clé.
    let full = s.get_as("/api/config", &owner).await.json;
    assert_eq!(full["indexerKeySet"], true);
    let lite = s.get_as("/api/config", &guest).await.json;
    assert_eq!(lite["guest"], true);
    assert_eq!(lite["canDownload"], false);
    for k in ["indexerUrl", "qbitUrl", "indexerKeySet", "plexUrl"] {
        assert!(lite.get(k).is_none(), "{k}");
    }
    let text = lite.to_string();
    assert!(!text.contains("indexeur") && !text.contains("qbit"));

    // Fermé aux invités : réglages, comptes, historique, suivi, alertes, état des connexions, langue, téléchargement.
    let closed: Vec<(&str, String, Option<Value>)> = vec![
        ("POST", "/api/config".into(), Some(json!({ "tmdb": { "key": "x" } }))), ("POST", "/api/lang".into(), Some(json!({ "lang": "en" }))), ("GET", "/api/health".into(), None), ("GET", "/api/history".into(), None),
        ("GET", "/api/watch".into(), None), ("POST", "/api/watch".into(), Some(json!({}))), ("DELETE", "/api/watch/movie1".into(), None), ("POST", "/api/watch/run".into(), None), ("POST", "/api/watch/prefs".into(), Some(json!({}))), ("POST", "/api/watch/enabled".into(), Some(json!({}))),
        ("GET", "/api/alerts".into(), None), ("POST", "/api/alerts/dismiss".into(), Some(json!({ "all": true }))),
        ("GET", "/api/search?title=x".into(), None), ("POST", "/api/download".into(), Some(json!({ "releaseId": "1" }))), ("GET", "/api/qbit/status".into(), None),
        ("POST", "/api/password".into(), Some(json!({ "current": "a", "password": "b" }))),
        ("GET", "/api/auth/guests".into(), None), ("POST", "/api/auth/guests".into(), Some(json!({ "name": "Intrus", "password": "pirate-2026" }))), ("PATCH", format!("/api/auth/guests/{sophie}"), Some(json!({ "download": true }))), ("DELETE", format!("/api/auth/guests/{sophie}"), None),
    ];
    for (m, p, b) in closed {
        let r = c(m, p.clone(), b, guest.clone()).await;
        assert_eq!(r.status, 403, "{m} {p}");
    }
    assert_eq!(s.get_as("/api/search?title=x", &guest).await.json["access"], true);
    // La watchlist est la leur : sans compte Plex relié, rien (voir tests/plexlink.rs).
    assert_eq!(s.get_as("/api/watchlist", &guest).await.json, json!({ "available": false }));
    // Ouvert aux invités : on arrive jusqu'à la route (400 = « paramètre manquant »), pas au 403.
    assert_eq!(s.get_as("/api/tmdb/search", &guest).await.status, 400);
    assert_eq!(s.get_as("/api/media/check", &guest).await.status, 400);
    assert_eq!(s.get_as("/api/series/overview", &guest).await.status, 400);
    assert_eq!(s.post_as("/api/media/presence", json!({ "items": [] }), &guest).await.status, 200);
    assert_eq!(s.post_as("/api/media/batch", json!({ "items": [] }), &guest).await.status, 200);
    assert_eq!(s.get_as("/api/media/info", &guest).await.status, 200);

    // Le propriétaire autorise Sophie à télécharger : la recherche et l'envoi s'ouvrent pour elle, tout de suite ; pas pour Marc.
    assert_eq!(c("PATCH", format!("/api/auth/guests/{sophie}"), Some(json!({ "download": true })), owner.clone()).await.status, 200);
    assert_eq!(s.get_as("/api/config", &guest).await.json["canDownload"], true);
    assert_eq!(s.get_as("/api/search", &guest).await.status, 400); // « titre requis »
    assert_eq!(s.post_as("/api/download", json!({}), &guest).await.status, 400); // « releaseId requis »
    assert_eq!(s.get_as("/api/search", &marc).await.status, 403);
    assert_eq!(s.get_as("/api/config", &marc).await.json["canDownload"], false);
    for p in ["/api/history", "/api/watch", "/api/alerts", "/api/health", "/api/auth/guests"] {
        assert_eq!(s.get_as(p, &guest).await.status, 403, "{p}");
    }
    assert_eq!(s.post_as("/api/config", json!({ "tmdb": { "key": "x" } }), &guest).await.status, 403);

    // Une valeur qui n'est pas un booléen ne change rien ; retirer le droit ferme la route aussitôt.
    let r = c("PATCH", format!("/api/auth/guests/{sophie}"), Some(json!({ "download": "non" })), owner.clone()).await;
    assert_eq!(r.json["guests"].as_array().unwrap().iter().find(|g| g["name"] == "Sophie").unwrap()["download"], true);
    assert_eq!(c("PATCH", format!("/api/auth/guests/{sophie}"), Some(json!({ "download": false })), owner.clone()).await.status, 200);
    assert_eq!(s.get_as("/api/search", &guest).await.status, 403);

    // ── Demandes ──
    let ask = json!({ "type": "movie", "id": 438631, "title": "Dune", "year": 2021, "poster": "https://image.tmdb.org/t/p/w185/abc.jpg", "note": "en VF si possible" });
    let with = |k: &str, v: Value| { let mut a = ask.clone(); a[k] = v; a };
    assert_eq!(s.post_as("/api/requests", ask.clone(), &owner).await.status, 400, "le propriétaire ne fait pas de demande");
    assert_eq!(s.post_as("/api/requests", with("type", json!("musique")), &guest).await.status, 400);
    assert_eq!(s.post_as("/api/requests", with("id", json!("abc")), &guest).await.status, 400);
    assert_eq!(s.post_as("/api/requests", with("title", json!("   ")), &guest).await.status, 400);
    assert_eq!(s.post_as("/api/requests", ask.clone(), &guest).await.status, 200);
    assert_eq!(s.post_as("/api/requests", ask.clone(), &guest).await.json["duplicate"], true);
    // Une adresse d'image qui n'est pas celle de TMDB n'est pas gardée ; texte limité.
    let odd_req = json!({ "type": "movie", "id": 7, "title": "x".repeat(500), "year": 2021, "poster": "https://pirate.example/pixel.gif", "note": "y".repeat(500) });
    assert_eq!(s.post_as("/api/requests", odd_req, &marc).await.status, 200);
    let all = s.get_as("/api/requests", &owner).await.json["items"].clone();
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), 2);
    let odd = all.iter().find(|r| r["tmdbId"] == "7").unwrap();
    assert_eq!((odd["poster"].clone(), odd["title"].as_str().unwrap().chars().count(), odd["by"][0]["note"].as_str().unwrap().chars().count(), odd["by"][0]["name"].clone()), (json!(""), 200, 200, json!("Marc")));
    assert_eq!(all.iter().find(|r| r["tmdbId"] == "438631").unwrap()["poster"], ask["poster"]);
    // Chaque invité ne voit que ses demandes.
    let mine = s.get_as("/api/requests/mine", &guest).await.json["items"].clone();
    let mine_t: Vec<_> = mine.as_array().unwrap().iter().map(|r| (r["title"].clone(), r["status"].clone(), r["note"].clone())).collect();
    assert_eq!(mine_t, vec![(json!("Dune"), json!("pending"), json!("en VF si possible"))]);
    assert!(!mine.to_string().contains("Marc"));
    assert_eq!(s.get_as("/api/requests/mine", &owner).await.json["items"], json!([]));
    // Fermé aux invités : la liste complète et le traitement des demandes.
    let id = all[0]["id"].as_str().unwrap().to_string();
    for (m, p, b) in [("GET", "/api/requests".to_string(), None), ("POST", format!("/api/requests/{id}"), Some(json!({ "status": "done" }))), ("DELETE", format!("/api/requests/{id}"), None)] {
        assert_eq!(c(m, p.clone(), b, guest.clone()).await.status, 403, "{m} {p}");
    }
    // Le propriétaire traite.
    assert_eq!(s.post_as(&format!("/api/requests/{id}"), json!({ "status": "inconnu" }), &owner).await.status, 404);
    let done = s.post_as(&format!("/api/requests/{id}"), json!({ "status": "done" }), &owner).await.json["items"].clone();
    assert_eq!(done.as_array().unwrap().iter().find(|r| r["id"] == id.as_str()).unwrap()["status"], "done");
    assert_eq!(s.get_as("/api/requests/mine", &marc).await.json["items"][0]["status"], "done", "l'invité voit l'état de sa demande");
    // La réponse lui est annoncée jusqu'à ce qu'il dise « vu », et seulement à lui.
    let my = s.get_as("/api/requests/mine", &marc).await.json["items"][0].clone();
    assert_eq!(my["news"], true);
    let seen = json!({ "items": [{ "id": id, "answer": my["answer"] }] });
    assert_eq!(s.post_as("/api/requests/mine/seen", seen.clone(), &guest).await.status, 200);
    assert_eq!(s.get_as("/api/requests/mine", &marc).await.json["items"][0]["news"], true, "un autre invité ne peut pas la marquer vue");
    let old = json!({ "items": [{ "id": id, "answer": "declined" }] });
    assert_eq!(s.post_as("/api/requests/mine/seen", old, &marc).await.json["items"][0]["news"], true, "réponse changée entre-temps : encore à annoncer");
    assert_eq!(s.post_as("/api/requests/mine/seen", seen, &marc).await.json["items"][0]["news"], false);
    s.post_as(&format!("/api/requests/{id}"), json!({ "status": "declined" }), &owner).await;
    let my = s.get_as("/api/requests/mine", &marc).await.json["items"][0].clone();
    assert_eq!((my["news"].clone(), my["answer"].clone()), (json!(true), json!("declined")), "nouvelle réponse : annoncée à nouveau");
    s.post_as(&format!("/api/requests/{id}"), json!({ "status": "pending" }), &owner).await;
    assert_eq!(s.get_as("/api/requests/mine", &marc).await.json["items"][0]["news"], false, "en attente : rien à annoncer");
    assert_eq!(c("DELETE", format!("/api/requests/{id}"), None, owner.clone()).await.status, 200);
    assert_eq!(c("DELETE", format!("/api/requests/{id}"), None, owner.clone()).await.status, 404);

    // Adresse publique (message d'invitation) : http(s) seulement, sans « / » final.
    assert_eq!(s.post_as("/api/config", json!({ "publicUrl": "javascript:alert(1)" }), &owner).await.status, 400);
    assert_eq!(s.post_as("/api/config", json!({ "publicUrl": "films.example.org" }), &owner).await.status, 400);
    assert_eq!(s.post_as("/api/config", json!({ "publicUrl": " https://films.example.org/ " }), &owner).await.status, 200);
    assert_eq!(s.get_as("/api/config", &owner).await.json["publicUrl"], "https://films.example.org");
    assert!(s.get_as("/api/config", &guest).await.json.get("publicUrl").is_none(), "l'invité n'a pas besoin de cette valeur");

    // ── Ma liste (invités) ──
    let film = json!({ "type": "movie", "id": 438631, "title": "Dune", "year": 2021, "poster": "https://image.tmdb.org/t/p/w185/abc.jpg" });
    let fw = |k: &str, v: Value| { let mut a = film.clone(); a[k] = v; a };
    assert_eq!(s.post_as("/api/mylist", film.clone(), &owner).await.status, 400, "le propriétaire a la watchlist Plex");
    assert_eq!(s.get_as("/api/mylist", &owner).await.json["items"], json!([]));
    assert_eq!(c("DELETE", "/api/mylist/movie/438631".into(), None, owner.clone()).await.status, 400);
    for bad in [fw("type", json!("musique")), fw("id", json!("abc")), fw("title", json!("  "))] {
        assert_eq!(s.post_as("/api/mylist", bad, &guest).await.status, 400);
    }
    assert_eq!(s.post_as("/api/mylist", film.clone(), &guest).await.status, 200);
    assert_eq!(s.post_as("/api/mylist", film.clone(), &guest).await.json["duplicate"], true);
    let odd_film = json!({ "type": "movie", "id": 7, "title": "x".repeat(500), "poster": "https://pirate.example/p.gif", "year": "abc" });
    assert_eq!(s.post_as("/api/mylist", odd_film, &guest).await.status, 200);
    let saved = s.get_as("/api/mylist", &guest).await.json["items"].clone();
    let saved_t: Vec<_> = saved.as_array().unwrap().iter().map(|x| (x["tmdbId"].clone(), x["title"].as_str().unwrap().chars().count(), if x["poster"].as_str().unwrap_or("").is_empty() { "" } else { "p" }, x["year"].clone())).collect();
    assert_eq!(saved_t, vec![(json!("7"), 200, "", json!("")), (json!("438631"), 4, "p", json!("2021"))]);
    assert_eq!(s.get_as("/api/mylist", &marc).await.json["items"], json!([]), "Marc ne voit pas la liste de Sophie");
    assert_eq!(c("DELETE", "/api/mylist/movie/438631".into(), None, marc.clone()).await.json["removed"], false, "Marc ne retire pas chez Sophie");
    assert_eq!(s.get_as("/api/mylist", &guest).await.json["items"].as_array().unwrap().len(), 2);
    assert_eq!(c("DELETE", "/api/mylist/film/438631".into(), None, guest.clone()).await.status, 403, "adresse hors liste blanche");
    assert_eq!(c("DELETE", "/api/mylist/movie/438631".into(), None, guest.clone()).await.json["removed"], true);
    assert_eq!(s.get_as("/api/mylist", &guest).await.json["items"].as_array().unwrap().len(), 1);
    assert_eq!(s.post_as("/api/mylist", film.clone(), &guest).await.status, 200);

    // Supprimé : la session tombe.
    assert_eq!(c("DELETE", format!("/api/auth/guests/{sophie}"), None, owner.clone()).await.status, 200);
    assert_eq!(s.get_as("/api/tmdb/search", &guest).await.status, 401);
    let lists: Value = serde_json::from_str(&std::fs::read_to_string(s.dir.join("mylist.json")).unwrap()).unwrap();
    assert!(lists.get(&sophie).is_none(), "sa liste est effacée avec lui");
    let _ = ids;
}
