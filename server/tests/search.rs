mod common;
use common::*;
use serde_json::json;
use std::sync::{Arc, Mutex};

// La recherche après « Chercher » : les titres ET les acteurs (ceux que les suggestions proposent déjà pendant la frappe).
#[tokio::test]
async fn tmdb_search_renvoie_aussi_les_personnes_et_survit_a_un_echec_de_leur_recherche() {
    let person_fails = Arc::new(Mutex::new(false));
    let calls: Arc<Mutex<Vec<String>>> = Arc::default();
    let (pf, c2) = (person_fails.clone(), calls.clone());
    let tmdb = fake_fn(move |req| {
        let (pf, c2) = (pf.clone(), c2.clone());
        async move {
            let path = req.uri().path().to_string();
            c2.lock().unwrap().push(path.clone());
            match path.as_str() {
                "/search/multi" => jres(json!({ "results": [{ "id": 5, "media_type": "movie", "title": "Tom Hanks : le documentaire", "release_date": "2020-01-01", "poster_path": "/a.jpg" }] })),
                "/search/person" if *pf.lock().unwrap() => status(500),
                "/search/person" => jres(json!({ "results": [
                    { "id": 31, "name": "Tom Hanks", "popularity": 10, "profile_path": "/h.jpg", "known_for": [{ "title": "Forrest Gump" }, { "title": "Big" }] },
                    { "id": 32, "name": "Sans photo", "popularity": 9, "profile_path": null, "known_for": [{ "title": "X" }] }] })),
                _ => status(404),
            }
        }
    })
    .await;
    let s = start(Opts { disabled: true, config: Some(json!({ "tmdb": { "key": "cle-test" } })), ..Default::default() }).await;
    s.state.tmdb.set_base(&tmdb.base);
    let r = s.get("/api/tmdb/search?q=Tom%20Hanks").await.json;
    let titles: Vec<_> = r["results"].as_array().unwrap().iter().map(|x| x["title"].clone()).collect();
    assert_eq!(titles, vec![json!("Tom Hanks : le documentaire")]);
    let people: Vec<_> = r["people"].as_array().unwrap().iter().map(|x| (x["id"].clone(), x["name"].clone(), x["known"].clone())).collect();
    assert_eq!(people, vec![(json!(31), json!("Tom Hanks"), json!("Forrest Gump, Big"))]);
    assert_eq!(r["peopleFirst"], true);
    assert!(calls.lock().unwrap().iter().any(|p| p == "/search/person"));
    *person_fails.lock().unwrap() = true;
    let r2 = s.get("/api/tmdb/search?q=Tom%20Hanks").await.json;
    assert_eq!(r2["results"].as_array().unwrap().len(), 1, "les titres restent même si la recherche de personnes échoue");
    assert_eq!((r2["people"].clone(), r2["peopleFirst"].clone()), (json!([]), json!(false)));
    assert_eq!(s.get("/api/tmdb/search").await.status, 400);
}
