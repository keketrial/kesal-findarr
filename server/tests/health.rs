mod common;
use common::*;
use serde_json::json;

// Faux indexeur Torznab, faux qBittorrent, faux Jellyfin : seule la bonne clé ou le bon mot de passe est accepté.
#[tokio::test]
async fn test_des_connexions_indexeur_qbittorrent_serveur_de_medias() {
    let indexer = fake_fn(|req| async move {
        let ok = query_of(&req).get("apikey").map(|k| k == "BONNE-CLE").unwrap_or(false);
        let body = if ok { "<caps><server title=\"faux\"/></caps>" } else { "<error code=\"100\" description=\"Incorrect user credentials\"/>" };
        ([("content-type", "text/xml")], body).into_response_()
    })
    .await;
    let qb = fake_fn(|req| async move {
        match req.uri().path() {
            "/api/v2/auth/login" => {
                let body = body_of(req).await;
                if body.contains("password=bon") {
                    return ([("set-cookie", "SID=abc; path=/")], "Ok.").into_response_();
                }
                "Fails.".into_response_()
            }
            "/api/v2/app/version" => "v5.0.1".into_response_(),
            _ => status(404),
        }
    })
    .await;
    let jf = fake_fn(|req| async move {
        if header_of(&req, "authorization") != "MediaBrowser Token=\"CLE\"" {
            return status(401);
        }
        jres(json!({ "ServerName": "Salon", "Version": "10.9.0" }))
    })
    .await;
    let s = start(Opts {
        disabled: true,
        config: Some(json!({
            "indexer": { "name": "MonTracker", "url": indexer.base, "key": "BONNE-CLE" },
            "qbittorrent": { "url": qb.base, "user": "admin", "pass": "bon" },
            "jellyfin": { "url": jf.base, "key": "CLE" }, "mediaServer": "jellyfin"
        })),
        ..Default::default()
    })
    .await;
    let msg = |h: &serde_json::Value, k: &str| h[k]["msg"].as_str().unwrap().to_string();
    let mut h = s.get("/api/health?fresh=1").await.json;
    assert_eq!(h["tmdb"]["ok"], serde_json::Value::Null, "TMDB non renseigné");
    assert_eq!(h["indexer"]["ok"], true);
    assert!(msg(&h, "indexer").contains("MonTracker"));
    assert_eq!(h["qbit"]["ok"], true);
    assert!(msg(&h, "qbit").contains("v5.0.1"));
    assert_eq!(h["media"]["ok"], true);
    assert!(msg(&h, "media").contains("Jellyfin connecté : Salon 10.9.0"), "{}", msg(&h, "media"));

    s.post("/api/config", json!({ "indexer": { "key": "MAUVAISE" }, "qbittorrent": { "pass": "faux" }, "jellyfin": { "key": "AUTRE" } })).await;
    h = s.get("/api/health?fresh=1").await.json;
    assert_eq!(h["indexer"]["ok"], false);
    assert!(msg(&h, "indexer").contains("invalide"), "{}", msg(&h, "indexer"));
    assert_eq!(h["qbit"]["ok"], false);
    assert!(msg(&h, "qbit").contains("qBittorrent"));
    assert_eq!(h["media"]["ok"], false);
    assert!(msg(&h, "media").contains("Jellyfin refuse cette clé"), "{}", msg(&h, "media"));

    // injoignable : message clair, pas d'erreur technique
    s.post("/api/config", json!({ "indexer": { "url": "http://127.0.0.1:1", "key": "x" } })).await;
    h = s.get("/api/health?fresh=1").await.json;
    assert_eq!(h["indexer"]["ok"], false);
    assert!(msg(&h, "indexer").contains("injoignable"), "{}", msg(&h, "indexer"));
}

/// Raccourci : toute valeur convertible en réponse HTTP.
trait IntoResp {
    fn into_response_(self) -> axum::response::Response;
}
impl<T: axum::response::IntoResponse> IntoResp for T {
    fn into_response_(self) -> axum::response::Response {
        axum::response::IntoResponse::into_response(self)
    }
}
