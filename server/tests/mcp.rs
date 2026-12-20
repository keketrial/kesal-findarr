mod common;
use common::*;
use kesal_findarr::mcp::{handle_line, Api};
use serde_json::{json, Value};

const TOKEN: &str = "jeton-mcp-de-test-0123456789abcdef-xyz";

async fn call(api: &Api, tool: &str, args: Value) -> (bool, String) {
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}}).to_string();
    let out: Value = serde_json::from_str(&handle_line(api, &line).await.unwrap()).unwrap();
    (out["result"]["isError"].as_bool().unwrap(), out["result"]["content"][0]["text"].as_str().unwrap().to_string())
}

fn bearer(t: &str) -> String {
    format!("Bearer {t}")
}

// Le jeton ouvre la liste blanche du MCP, rien d'autre : ni réglages, ni mots de passe, ni comptes.
#[tokio::test]
async fn le_jeton_mcp_ouvre_une_liste_blanche_et_rien_d_autre() {
    let s = start(Opts { env_password: Some("motdepasse1".into()), mcp_token: Some(TOKEN.into()), ..Default::default() }).await;
    let h = |t: &str| vec![("Authorization", Box::leak(bearer(t).into_boxed_str()) as &str)];
    // sans jeton : fermé
    assert_eq!(s.get("/api/watch").await.status, 401);
    // faux jeton : fermé
    assert_eq!(s.send("GET", "/api/watch", None, None, &h("faux-jeton-faux-jeton-faux-jeton-faux")).await.status, 401);
    // bon jeton : les routes du MCP
    assert_eq!(s.send("GET", "/api/watch", None, None, &h(TOKEN)).await.status, 200);
    assert_eq!(s.send("GET", "/api/requests", None, None, &h(TOKEN)).await.status, 200);
    assert_eq!(s.send("GET", "/api/config", None, None, &h(TOKEN)).await.status, 200);
    // … mais pas les réglages, le mot de passe, les invités, la langue
    for (m, p) in [("POST", "/api/config"), ("POST", "/api/password"), ("GET", "/api/auth/guests"), ("POST", "/api/auth/guests"), ("POST", "/api/lang"), ("POST", "/api/requests"), ("GET", "/api/mylist")] {
        let r = s.send(m, p, Some(json!({})), None, &h(TOKEN)).await;
        assert_eq!(r.status, 403, "{m} {p}");
    }
    // un jeton trop court est ignoré (le MCP reste fermé)
    let s2 = start(Opts { env_password: Some("motdepasse1".into()), mcp_token: Some("trop-court".into()), ..Default::default() }).await;
    assert_eq!(s2.send("GET", "/api/watch", None, None, &h("trop-court")).await.status, 401);
    // sans jeton configuré : l'en-tête ne sert à rien
    let s3 = start(Opts { env_password: Some("motdepasse1".into()), ..Default::default() }).await;
    assert_eq!(s3.send("GET", "/api/watch", None, None, &h(TOKEN)).await.status, 401);
}

// Le MCP de bout en bout : recherche, suivi, demandes d'invités, rangement en essai à blanc.
#[tokio::test]
async fn mcp_de_bout_en_bout() {
    let tmdb = fake_fn(|req| async move {
        match req.uri().path() {
            "/search/multi" => jres(json!({ "results": [{ "id": 603, "media_type": "movie", "title": "Matrix", "original_title": "The Matrix", "release_date": "1999-03-31", "overview": "Un hacker découvre la vérité." }] })),
            "/search/person" => jres(json!({ "results": [] })),
            _ => status(404),
        }
    })
    .await;
    let cfg = json!({ "tmdb": { "key": "cle-tmdb-test" } });
    let s = start(Opts { env_password: Some("motdepasse1".into()), mcp_token: Some(TOKEN.into()), config: Some(cfg), rangement: true, ..Default::default() }).await;
    s.state.tmdb.set_base(&tmdb.base);
    let api = Api::with_token(&s.base, Some(TOKEN.into()));

    // mauvais jeton : message clair
    let bad = Api::with_token(&s.base, Some("faux-jeton-faux-jeton-faux-jeton-faux".into()));
    let (err, txt) = call(&bad, "findarr_watch_list", json!({})).await;
    assert!(err && txt.contains("MCP_TOKEN"), "{txt}");

    // recherche TMDB
    let (err, txt) = call(&api, "findarr_search_title", json!({"q": "matrix"})).await;
    assert!(!err, "{txt}");
    let r: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(r["results"][0]["tmdb_id"], 603);
    assert_eq!(r["results"][0]["title"], "Matrix");

    // arguments invalides : erreur claire, sans appel réseau
    assert!(call(&api, "findarr_search_title", json!({})).await.0);
    assert!(call(&api, "findarr_watch_remove", json!({"key": "../config"})).await.0);
    assert!(call(&api, "findarr_request_set", json!({"id": "../x", "status": "done"})).await.0);
    assert!(call(&api, "findarr_request_set", json!({"id": "abc", "status": "bof"})).await.0);
    assert!(call(&api, "findarr_watch_configure", json!({})).await.0);
    assert!(call(&api, "findarr_download", json!({})).await.0);

    // suivi automatique : liste vide, réglage de l'interrupteur
    let (err, txt) = call(&api, "findarr_watch_list", json!({})).await;
    assert!(!err, "{txt}");
    assert_eq!(serde_json::from_str::<Value>(&txt).unwrap()["followed"], json!([]));
    let (err, txt) = call(&api, "findarr_watch_configure", json!({"enabled": false, "lang": "multi"})).await;
    assert!(!err, "{txt}");
    let w: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(w["enabled"], false);
    assert_eq!(w["preferences"]["lang"], "multi");

    // alertes
    assert!(!call(&api, "findarr_alerts", json!({})).await.0);

    // demandes d'un invité : le MCP les voit, les termine et les supprime
    let owner = s.login("", "motdepasse1").await.cookie;
    s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;
    let add = s.post_as("/api/requests", json!({"id": 603, "type": "movie", "title": "Matrix", "year": "1999"}), &guest).await;
    assert_eq!(add.status, 200, "{:?}", add.json);
    let (_, txt) = call(&api, "findarr_requests", json!({"status": "pending"})).await;
    let reqs: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(reqs["count"], 1);
    let id = reqs["items"][0]["id"].as_str().unwrap().to_string();
    let (err, txt) = call(&api, "findarr_request_set", json!({"id": id, "status": "done"})).await;
    assert!(!err, "{txt}");
    let (_, txt) = call(&api, "findarr_requests", json!({"status": "pending"})).await;
    assert_eq!(serde_json::from_str::<Value>(&txt).unwrap()["count"], 0);
    assert!(!call(&api, "findarr_request_remove", json!({"id": id})).await.0);
    let (_, txt) = call(&api, "findarr_requests", json!({})).await;
    assert_eq!(serde_json::from_str::<Value>(&txt).unwrap()["count"], 0);

    // rangement : visible, en essai à blanc ; l'écriture est refusée et le MCP exige la phrase de confirmation
    let (err, txt) = call(&api, "rangement_status", json!({})).await;
    assert!(!err, "{txt}");
    assert_eq!(serde_json::from_str::<Value>(&txt).unwrap()["dry_run"], true);
    let (err, txt) = call(&api, "rangement_run", json!({})).await;
    assert!(err && txt.contains("Dry-run"), "{txt}");
    let (err, txt) = call(&api, "rangement_set_dry_run", json!({"enabled": false})).await;
    assert!(err && txt.contains("Refused"), "{txt}");
    let st = s.get_as("/api/rangement/settings", &owner).await;
    assert_eq!(st.json["essai"], true, "toujours en essai à blanc");

    // findarr_status : connexions et compteurs
    let (err, txt) = call(&api, "findarr_status", json!({})).await;
    assert!(!err, "{txt}");
    let st: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(st["rangement_enabled"], true);
    assert_eq!(st["guest_requests_pending"], 0);
}
