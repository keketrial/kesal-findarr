//! Première configuration : ce que les débutants collent dans les réglages doit marcher tel quel.
mod common;
use common::*;
use kesal_findarr::routes::tidy_url;
use serde_json::json;
use std::sync::{Arc, Mutex};

#[test]
fn les_adresses_collees_telles_quelles_sont_remises_au_propre() {
    let t = |svc: &str, u: &str| tidy_url(svc, u).0;
    // Prowlarr et Jackett : l'adresse copiée finit par /api, parfois avec la clé
    assert_eq!(t("indexer", "http://192.168.0.5:9696/1/api"), "http://192.168.0.5:9696/1/");
    assert_eq!(tidy_url("indexer", "http://h:9696/1/api?apikey=abc&t=caps"), ("http://h:9696/1/".into(), Some("abc".into())));
    assert_eq!(t("indexer", "http://h:9117/api/v2.0/indexers/all/results/torznab/"), "http://h:9117/api/v2.0/indexers/all/results/torznab/");
    assert_eq!(t("indexer", "http://h:9117/api/v2.0/indexers/all/results/torznab/api"), "http://h:9117/api/v2.0/indexers/all/results/torznab/");
    assert_eq!(t("indexer", "https://tracker.example"), "https://tracker.example");
    // Sans http://
    assert_eq!(t("qbittorrent", " 192.168.0.5:8080 "), "http://192.168.0.5:8080");
    assert_eq!(t("qbittorrent", "localhost:8080"), "http://localhost:8080");
    assert_eq!(t("qbittorrent", "https://qb.example/qbit/"), "https://qb.example/qbit/");
    // Adresse copiée du navigateur
    assert_eq!(t("plex", "http://192.168.0.5:32400/web/index.html#!/settings"), "http://192.168.0.5:32400");
    assert_eq!(t("jellyfin", "http://192.168.0.5:8096/web/#/home"), "http://192.168.0.5:8096");
    assert_eq!(t("jellyfin", "https://web.example/jellyfin/web"), "https://web.example/jellyfin");
    assert_eq!(t("plex", ""), "");
}

#[tokio::test]
async fn la_cle_contenue_dans_l_adresse_collee_est_reprise_et_la_longue_cle_tmdb_marche() {
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let log = seen.clone();
    let site = fake_fn(move |req| {
        let log = log.clone();
        async move {
            log.lock().unwrap().push(format!("{} {} {}", req.uri().path(), query_of(&req).get("api_key").cloned().unwrap_or_default(), header_of(&req, "authorization")));
            axum::response::IntoResponse::into_response(r#"{"images":{},"results":[]}"#)
        }
    })
    .await;
    let s = start(Opts::default()).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    let body = json!({ "indexer": { "url": format!("{}/1/api?apikey=CLE", site.base), "key": "" }, "tmdb": { "key": "eyJhbGciOiJIUzI1NiJ9.x.y" } });
    assert_eq!(s.post_as("/api/config", body, &owner).await.status, 200);
    assert_eq!(s.state.indexer(), (format!("{}/1/", site.base), "CLE".to_string()));

    let tmdb = kesal_findarr::tmdb::Tmdb::new();
    tmdb.set_base(&site.base);
    let _ = tmdb.ping(&s.state.tmdb_key()).await;
    let _ = tmdb.ping("courte").await;
    let seen = seen.lock().unwrap();
    assert!(seen.iter().any(|l| l.ends_with("  Bearer eyJhbGciOiJIUzI1NiJ9.x.y")), "longue clé en en-tête : {seen:?}");
    assert!(seen.iter().any(|l| l.ends_with(" courte ")), "clé courte dans l'adresse : {seen:?}");
}

#[tokio::test]
async fn localhost_sous_docker_est_explique() {
    use kesal_findarr::routes::localhost_hint;
    assert!(localhost_hint(true, "http://localhost:1").await.unwrap().contains("host.docker.internal"));
    assert!(localhost_hint(false, "http://localhost:1").await.is_none(), "hors de Docker, localhost est juste");
    assert!(localhost_hint(true, "http://192.0.2.1:1").await.is_none());
    let up = fake_fn(|_| async { status(401) }).await;
    assert!(localhost_hint(true, &up.base.replace("localhost", "127.0.0.1")).await.is_none(), "quelque chose répond : ce n'est pas l'adresse");
}

#[tokio::test]
async fn une_page_web_a_la_place_de_l_indexeur_est_signalee() {
    let s = start(Opts::default()).await;
    for page in ["<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"/></head><body>Prowlarr</body></html>", "{\"current\":\"v1\"}"] {
        let site = fake_fn(move |_| async move { axum::response::IntoResponse::into_response(page) }).await;
        let e = s.state.torznab.ping(&site.base, "CLE").await.unwrap_err();
        assert!(e.msg.contains("numéro de l'indexeur"), "{}", e.msg);
    }
}

#[tokio::test]
async fn sans_indexeur_la_fiche_d_une_serie_s_ouvre_quand_meme() {
    let tmdb = fake_fn(|_| async { axum::response::IntoResponse::into_response(r#"{"id":7,"name":"Essai","seasons":[{"season_number":1,"episode_count":2,"air_date":"2020-01-01"}]}"#) }).await;
    let s = start(Opts { config: Some(json!({ "tmdb": { "key": "k" } })), ..Default::default() }).await;
    s.state.tmdb.set_base(&tmdb.base);
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    let r = s.get_as("/api/series/overview?tmdbId=7&title=Essai", &owner).await;
    assert_eq!((r.status, r.json["seasons"].as_array().map(|a| a.len())), (200, Some(1)), "{:?}", r.json);
    // Réglé mais en panne : là, l'erreur est dite.
    let set = json!({ "indexer": { "url": "http://127.0.0.1:9/", "key": "k" } });
    assert_eq!(s.post_as("/api/config", set, &owner).await.status, 200);
    assert_ne!(s.get_as("/api/series/overview?tmdbId=7&title=Essai", &owner).await.status, 200);
}
