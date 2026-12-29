mod common;
use common::*;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

// Faux indexeur Torznab : note la clé reçue ; renvoie les résultats demandés, ou une erreur.
#[derive(Default)]
struct Site {
    down: bool,
    items: Vec<(&'static str, &'static str)>, // (nom, numéro TMDB ou vide)
    keys: Vec<String>,
}

async fn indexer(site: Arc<Mutex<Site>>) -> Fake {
    fake_fn(move |req| {
        let site = site.clone();
        async move {
            let mut s = site.lock().unwrap();
            let q = query_of(&req);
            let auth = header_of(&req, "authorization");
            s.keys.push(format!("{}|{auth}", q.get("apikey").cloned().unwrap_or_default()));
            if s.down {
                return status(500);
            }
            if req.uri().path() == "/dl" {
                return axum::response::IntoResponse::into_response("d4:spamle");
            }
            let host = header_of(&req, "host");
            let items: String = s.items.iter().map(|(n, id)| format!(r#"<item><title>{n}</title><enclosure url="http://{host}/dl?n={n}" length="1000"/><torznab:attr name="tmdbid" value="{id}"/><torznab:attr name="seeders" value="5"/></item>"#)).collect();
            axum::response::IntoResponse::into_response(format!(r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>{items}</channel></rss>"#))
        }
    })
    .await
}

fn names(r: &[kesal_findarr::torznab::Release]) -> Vec<String> {
    r.iter().map(|x| x.name.clone()).collect()
}

#[tokio::test]
async fn les_indexeurs_de_secours_prennent_le_relais_sans_jamais_recevoir_la_cle_d_un_autre() {
    let (main, spare) = (Arc::new(Mutex::new(Site::default())), Arc::new(Mutex::new(Site::default())));
    main.lock().unwrap().items = vec![("Principal", "1")];
    spare.lock().unwrap().items = vec![("Secours", "1"), ("Autre.film", "999"), ("Sans.numero", "")];
    let (a, b) = (indexer(main.clone()).await, indexer(spare.clone()).await);
    let config = json!({ "indexer": { "url": a.base, "key": "CLE-PRINCIPALE" } });
    let s = start(Opts { config: Some(config), ..Default::default() }).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    let backups = json!([{ "name": "Deux", "url": b.base, "key": "CLE-SECOURS" }]);
    assert_eq!(s.post_as("/api/config", json!({ "indexerBackups": backups }), &owner).await.status, 200);

    // La clé n'est jamais relue ; laissée vide elle est gardée, sauf si l'adresse change.
    let shown = s.get_as("/api/config", &owner).await.json;
    assert_eq!(shown["indexerBackups"], json!([{ "name": "Deux", "url": b.base, "keySet": true }]));
    assert!(!shown.to_string().contains("CLE-"));
    s.post_as("/api/config", json!({ "indexerBackups": [{ "name": "Deux", "url": b.base, "key": "" }] }), &owner).await;
    assert_eq!(s.state.backup_indexers().len(), 1);
    let moved = s.post_as("/api/config", json!({ "indexerBackups": [{ "name": "Deux", "url": "http://ailleurs.invalid", "key": "" }] }), &owner).await.json;
    assert_eq!(moved["cleared"], json!(["indexerBackups"]));
    assert!(s.state.backup_indexers().is_empty());
    assert_eq!(s.post_as("/api/config", json!({ "indexerBackups": [{ "url": "ftp://x", "key": "k" }] }), &owner).await.status, 400);
    s.post_as("/api/config", json!({ "indexerBackups": backups }), &owner).await;

    // Principal en état : le secours n'est pas appelé. Même vide, tant que l'option n'est pas cochée.
    assert_eq!(names(&s.state.list_series("1").await.unwrap()), ["Principal"]);
    main.lock().unwrap().items = vec![];
    assert!(s.state.list_series("1").await.unwrap().is_empty());
    assert!(spare.lock().unwrap().keys.is_empty());

    // Option cochée : un principal qui ne trouve rien passe la main ; seuls les résultats au bon numéro TMDB sont gardés.
    s.post_as("/api/config", json!({ "indexerSearchEmpty": true }), &owner).await;
    assert_eq!(names(&s.state.list_series("1").await.unwrap()), ["Secours"]);

    // Principal en panne : le secours répond, et le fichier est pris chez lui avec SA clé.
    s.post_as("/api/config", json!({ "indexerSearchEmpty": false }), &owner).await;
    main.lock().unwrap().down = true;
    let found = s.state.list_series("1").await.unwrap();
    assert_eq!(names(&found), ["Secours"]);
    assert_eq!(s.state.torznab.get_release_file(&found[0].id).await.unwrap(), b"d4:spamle");
    assert!(spare.lock().unwrap().keys.iter().all(|k| k.contains("CLE-SECOURS") && !k.contains("CLE-PRINCIPALE")));
    assert!(main.lock().unwrap().keys.iter().all(|k| !k.contains("CLE-SECOURS")));
    // Secours qui répond « rien » : pas d'erreur. Secours en panne aussi : l'erreur du principal.
    assert!(s.state.list_series("2").await.unwrap().is_empty());
    spare.lock().unwrap().down = true;
    assert!(s.state.list_series("1").await.is_err());

    // Le test de connexion dit l'état de chaque secours.
    let h: Value = s.get_as("/api/health?fresh=1", &owner).await.json;
    assert_eq!((h["indexerBackups"][0]["name"].clone(), h["indexerBackups"][0]["ok"].clone()), (json!("Deux"), json!(false)));
}

/// Un film pas encore disponible : la recherche par titre de l'indexeur renvoie sa musique et son livre. Ce n'est pas le film.
#[tokio::test]
async fn la_musique_et_les_livres_du_meme_nom_ne_sont_jamais_proposes() {
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let a2 = asked.clone();
    let site = fake_fn(move |req| {
        let asked = a2.clone();
        async move {
            let q = query_of(&req);
            let get = |k: &str| q.get(k).cloned().unwrap_or_default();
            asked.lock().unwrap().push(format!("{}|{}|{}", get("tmdbid"), get("q"), get("cat")));
            let item = |n: &str, cat: &str| format!(r#"<item><title>{n}</title><enclosure url="http://x/{n}" length="1000"/><torznab:attr name="category" value="{cat}"/></item>"#);
            let items = match (get("q").as_str(), get("t").as_str()) {
                // cet indexeur ne tient pas compte des catégories demandées
                ("Le Film 2026", _) => item("Le.Film.2026.Soundtrack.FLAC", "3010") + &item("Le.Film.2026.FR.EPUB", "7020"),
                ("Autre 2026", _) => item("Autre.2026.Soundtrack.FLAC", "3010") + &item("Autre.2026.MULTi.1080p.WEB.H265", "2030"),
                _ => String::new(),
            };
            axum::response::IntoResponse::into_response(format!(r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>{items}</channel></rss>"#))
        }
    })
    .await;
    let s = start(Opts { disabled: true, config: Some(json!({ "indexer": { "url": site.base, "key": "cle" } })), ..Default::default() }).await;
    let found = |r: R| r.json["releases"].as_array().unwrap().iter().map(|x| x["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let r = s.get("/api/search?type=movie&title=Le%20Film&tmdbId=1&year=2026").await;
    assert_eq!(r.status, 200);
    assert!(found(r).is_empty());
    assert_eq!(*asked.lock().unwrap(), ["1||", "|Le Film 2026|2000,5000"], "la recherche par titre ne demande que des vidéos");
    assert_eq!(found(s.get("/api/search?type=movie&title=Autre&tmdbId=2&year=2026").await), ["Autre.2026.MULTi.1080p.WEB.H265"]);
}
