mod common;
use common::*;
use serde_json::json;

#[tokio::test]
async fn api_protegee_etat_de_connexion_public_route_inconnue_en_json() {
    let s = start(Opts::default()).await;
    assert_eq!(s.get("/api/config").await.status, 401);
    assert_eq!(s.get("/api/history").await.status, 401);
    assert_eq!(s.get("/api/alerts").await.status, 401);
    assert_eq!(s.post("/api/alerts/dismiss", json!({})).await.status, 401);
    assert_eq!(s.post("/api/download", json!({})).await.status, 401);
    let st = s.get("/api/auth/status").await.json;
    assert_eq!(st["setup"], true);
    assert_eq!(st["authed"], false);
    let page = reqwest::get(format!("{}/", s.base)).await.unwrap();
    assert!(page.headers().get("x-content-type-options").is_some());
    assert!(page.text().await.unwrap().contains("ok"));
    // Une adresse de l'interface inconnue du serveur renvoie la page d'accueil ; une route /api inconnue, du JSON.
    let spa = reqwest::get(format!("{}/une/page", s.base)).await.unwrap().text().await.unwrap();
    assert!(spa.contains("ok"));
}

// Installation vierge, sans Plex, sans indexeur, sans qBittorrent : l'application répond proprement.
#[tokio::test]
async fn sans_plex_ni_indexeur_ni_qbittorrent_messages_clairs() {
    let s = start(Opts { disabled: true, ..Default::default() }).await;
    let plex = s.get("/api/media/check?tmdbId=1&title=X&type=movie").await.json;
    assert_eq!(plex["available"], false);
    assert!(plex.get("error").is_none());
    let search = s.get("/api/search?tmdbId=1&title=X&type=movie").await.json;
    assert!(search["error"].as_str().unwrap().contains("n'est pas configuré"), "{search}");
    let qbit = s.get("/api/qbit/status").await.json;
    assert!(qbit["error"].as_str().unwrap().contains("n'est pas configuré"), "{qbit}");
    let cfg = s.get("/api/config").await.json;
    assert_eq!(cfg["indexerKeySet"], false);
    assert_eq!(cfg["tmdbLanguage"], "", "vide = suit la langue de l'interface");
    let unknown = s.get("/api/inconnue").await;
    assert_eq!(unknown.status, 404);
    assert!(unknown.json["error"].is_string());
}
