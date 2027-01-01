//! Journal des sessions : désactivé par défaut, réservé au propriétaire, sans rien de ce qui est saisi.
mod common;
use common::*;
use serde_json::json;

#[tokio::test]
async fn journal_des_sessions_du_proprietaire() {
    let s = start(Opts::default()).await;
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;
    let text = || s.state.journal.text();
    let click = json!({ "events": [{ "ago": 1500, "k": "clic", "d": "« Ranger »" }] });

    // Coupé par défaut : rien n'est gardé.
    assert_eq!(s.get_as("/api/config", &owner).await.json["sessionLog"], false);
    assert_eq!(s.post_as("/api/journal", click.clone(), &owner).await.json["on"], false);
    assert_eq!(text(), "");

    // Un invité ne peut ni l'activer, ni l'écrire, ni le lire ; un inconnu non plus.
    for who in [guest.as_str(), ""] {
        assert!([401, 403].contains(&s.post_as("/api/journal", json!({ "on": true }), who).await.status));
        assert!([401, 403].contains(&s.get_as("/api/journal", who).await.status));
    }

    assert_eq!(s.post_as("/api/journal", json!({ "on": true }), &owner).await.json["on"], true);
    assert_eq!(s.get_as("/api/config", &owner).await.json["sessionLog"], true);
    s.post_as("/api/journal", click, &owner).await;
    s.post_as("/api/password", json!({ "current": "secret-faux", "password": "secret-nouveau" }), &owner).await;
    s.get_as("/api/watch", &owner).await;
    s.post_as("/api/requests", json!({ "id": 603, "type": "movie", "title": "Matrix" }), &guest).await;
    let t = text();
    assert!(t.contains("\tclic\t« Ranger »\n") && t.contains("\tserveur\tPOST /api/password → 4"), "{t}");
    assert!(!t.contains("secret-") && !t.contains("/api/watch") && !t.contains("/api/requests") && !t.contains("/api/journal"), "{t}");
    assert!(s.get_as("/api/config", &guest).await.json["sessionLog"].is_null());

    // Effacé, puis coupé.
    assert_eq!(s.call("DELETE", "/api/journal", None, &owner).await.status, 200);
    s.post_as("/api/journal", json!({ "on": false }), &owner).await;
    s.post_as("/api/journal", json!({ "events": [{ "k": "clic", "d": "x" }] }), &owner).await;
    assert_eq!(text(), "");
}
