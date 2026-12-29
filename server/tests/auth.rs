mod common;
use common::*;
use kesal_findarr::auth::is_private_ip;
use kesal_findarr::net::Trust;
use serde_json::json;

#[tokio::test]
async fn premier_lancement_depuis_le_reseau_local_sans_code() {
    let s = start(Opts::default()).await;
    assert_eq!(s.get("/api/history").await.status, 401);
    let st = s.get("/api/auth/status").await.json;
    assert_eq!(st["setup"], true);
    assert_eq!(st["needCode"], false);
    assert_eq!(s.post("/api/auth/setup", json!({ "password": "court" })).await.status, 400);
    let ok = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await;
    assert_eq!(ok.status, 200);
    assert_eq!(s.get_as("/api/history", &ok.cookie).await.status, 200);
    assert_eq!(s.post("/api/auth/setup", json!({ "password": "autre-mot-de-passe" })).await.status, 409);
}

#[tokio::test]
async fn premier_lancement_depuis_internet_le_code_est_exige() {
    let s = start(Opts::default()).await;
    let net = |b: serde_json::Value| s.send("POST", "/api/auth/setup", Some(b), None, &[FROM_INTERNET]);
    let st = s.send("GET", "/api/auth/status", None, None, &[FROM_INTERNET]).await.json;
    assert_eq!(st["needCode"], true);
    assert_eq!(net(json!({ "password": "motdepasse1" })).await.status, 403);
    assert_eq!(net(json!({ "code": "FAUX", "password": "motdepasse1" })).await.status, 403);
    assert_eq!(net(json!({ "code": s.code(), "password": "court" })).await.status, 400);
    let ok = net(json!({ "code": s.code().to_lowercase(), "password": "motdepasse1" })).await;
    assert_eq!(ok.status, 200);
    assert_eq!(s.get_as("/api/history", &ok.cookie).await.status, 200);
}

#[test]
fn adresses_du_reseau_local_reconnues_publiques_refusees() {
    for ip in ["127.0.0.1", "::1", "::ffff:192.168.0.40", "10.0.0.5", "172.17.0.1", "172.31.255.1", "192.168.0.2", "169.254.1.1", "fd12:3456::1", "fe80::1"] {
        assert!(is_private_ip(ip), "{ip}");
    }
    for ip in ["8.8.8.8", "172.32.0.1", "172.15.0.1", "203.0.113.7", "2001:db8::1", ""] {
        assert!(!is_private_ip(ip), "{ip}");
    }
}

#[tokio::test]
async fn connexion_bon_et_mauvais_mot_de_passe_session_falsifiee_refusee() {
    let s = start(Opts::default()).await;
    s.owner().await;
    assert_eq!(s.post("/api/auth/login", json!({ "password": "mauvais" })).await.status, 401);
    let ok = s.post("/api/auth/login", json!({ "password": "motdepasse1" })).await;
    assert_eq!(ok.status, 200);
    assert_eq!(s.get_as("/api/history", &ok.cookie).await.status, 200);
    let forged = format!("{}aa", &ok.cookie[..ok.cookie.len() - 2]);
    assert_eq!(s.get_as("/api/history", &forged).await.status, 401);
    assert_eq!(s.get_as("/api/history", "session=9999999999999.abc").await.status, 401);
}

#[tokio::test]
async fn cinq_echecs_de_suite_verrouillent_les_essais() {
    let s = start(Opts::default()).await;
    s.owner().await;
    for _ in 0..5 {
        s.post("/api/auth/login", json!({ "password": "non" })).await;
    }
    assert_eq!(s.post("/api/auth/login", json!({ "password": "motdepasse1" })).await.status, 429);
}

#[tokio::test]
async fn app_password_fixe_pas_de_creation() {
    let s = start(Opts { env_password: Some("depuis-lenv".into()), ..Default::default() }).await;
    assert_eq!(s.get("/api/auth/status").await.json["setup"], false);
    assert_eq!(s.post("/api/auth/login", json!({ "password": "non" })).await.status, 401);
    let ok = s.post("/api/auth/login", json!({ "password": "depuis-lenv" })).await;
    assert_eq!(ok.status, 200);
    assert_eq!(s.get_as("/api/history", &ok.cookie).await.status, 200);
}

#[tokio::test]
async fn auth_off_tout_est_ouvert() {
    let s = start(Opts { disabled: true, ..Default::default() }).await;
    assert_eq!(s.get("/api/history").await.status, 200);
}

#[tokio::test]
async fn changement_de_mot_de_passe_les_anciennes_sessions_tombent() {
    let s = start(Opts::default()).await;
    let old = s.owner().await;
    let changed = s.post_as("/api/password", json!({ "current": "motdepasse1", "password": "nouveaumdp99" }), &old).await;
    assert_eq!(changed.status, 200);
    assert_eq!(s.get_as("/api/history", &old).await.status, 401);
    assert_eq!(s.post("/api/auth/login", json!({ "password": "nouveaumdp99" })).await.status, 200);
}

// ── Comptes invités ───────────────────────────────────────────────────────────

#[tokio::test]
async fn invites_sans_compte_le_champ_nom_nexiste_pas() {
    let s = start(Opts::default()).await;
    s.owner().await;
    assert_eq!(s.get("/api/auth/status").await.json["guests"], false);
    assert_eq!(s.login("sophie", "invites-2026").await.status, 401);
    assert_eq!(s.login("", "motdepasse1").await.json["role"], "admin", "le propriétaire entre sans nom");
    assert_eq!(s.login("Admin", "motdepasse1").await.json["role"], "admin", "« admin » aussi");
}

#[tokio::test]
async fn invites_le_proprietaire_cree_un_compte_acces_limite() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await;
    let add = |b: serde_json::Value| s.post_as("/api/auth/guests", b, &owner);
    assert_eq!(add(json!({ "name": "S", "password": "invites-2026" })).await.status, 400, "nom trop court");
    assert_eq!(add(json!({ "name": "Sophie", "password": "court" })).await.status, 400, "mot de passe trop court");
    assert_eq!(add(json!({ "name": "Sophie", "password": "motdepasse1" })).await.status, 400, "même mot de passe que le propriétaire");
    assert_eq!(add(json!({ "name": "admin", "password": "invites-2026" })).await.status, 400, "nom réservé");
    let made = add(json!({ "name": "  Sophie  ", "password": "invites-2026" })).await;
    assert_eq!(made.status, 200);
    let list: Vec<_> = made.json["guests"].as_array().unwrap().iter().map(|g| (g["name"].as_str().unwrap().to_string(), g["download"].as_bool().unwrap())).collect();
    assert_eq!(list, vec![("Sophie".to_string(), false)]);
    let text = made.json.to_string();
    assert!(!text.contains("hash") && !text.contains("salt") && !text.contains("invites-2026"), "rien de secret dans la liste");
    assert_eq!(add(json!({ "name": "SOPHIE", "password": "autre-mdp-2026" })).await.status, 400, "nom déjà pris (casse ignorée)");
    assert_eq!(s.get("/api/auth/status").await.json["guests"], true);

    assert_eq!(s.login("sophie", "mauvais-mdp-12").await.status, 401);
    assert_eq!(s.login("sophie", "motdepasse1").await.status, 401, "le mot de passe du propriétaire n'ouvre pas un compte invité");
    assert_eq!(s.login("inconnu", "invites-2026").await.status, 401);
    let g = s.login("sophie", "invites-2026").await;
    assert_eq!(g.status, 200);
    assert_eq!(g.json["role"], "guest");
    let st = s.get_as("/api/auth/status", &g.cookie).await.json;
    assert_eq!((st["authed"].clone(), st["role"].clone(), st["user"].clone(), st["canDownload"].clone()), (json!(true), json!("guest"), json!("Sophie"), json!(false)));
    // Liste blanche : fermé, même pour une route qui existe.
    let denied = s.get_as("/api/history", &g.cookie).await;
    assert_eq!(denied.status, 403);
    assert_eq!(denied.json["access"], true);
    let id = made.json["guests"][0]["id"].as_str().unwrap();
    assert_eq!(s.call("GET", "/api/auth/guests", None, &g.cookie).await.status, 403);
    assert_eq!(s.call("POST", "/api/auth/guests", Some(json!({ "name": "Intrus", "password": "invites-2026" })), &g.cookie).await.status, 403);
    assert_eq!(s.call("PATCH", &format!("/api/auth/guests/{id}"), Some(json!({ "download": true })), &g.cookie).await.status, 403);
    assert_eq!(s.call("DELETE", &format!("/api/auth/guests/{id}"), None, &g.cookie).await.status, 403);
    assert_eq!(s.post_as("/api/password", json!({ "current": "invites-2026", "password": "pirate-2026" }), &g.cookie).await.status, 403);
    // Le propriétaire garde tout.
    let o2 = s.login("", "motdepasse1").await.cookie;
    assert_eq!(s.get_as("/api/history", &o2).await.status, 200);
    assert_eq!(s.get_as("/api/auth/guests", &owner).await.status, 200);
}

#[tokio::test]
async fn invites_droit_de_telecharger_applique_a_chaque_requete() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await;
    let a = s.post_as("/api/auth/guests", json!({ "name": "Alice", "password": "alice-mdp-2026", "download": true }), &owner).await.json["guests"][0].clone();
    s.post_as("/api/auth/guests", json!({ "name": "Bob", "password": "bob-mdp-2026" }), &owner).await;
    let ca = s.login("alice", "alice-mdp-2026").await.cookie;
    let cb = s.login("bob", "bob-mdp-2026").await.cookie;
    assert_eq!(s.get_as("/api/auth/status", &ca).await.json["canDownload"], true);
    assert_eq!(s.get_as("/api/auth/status", &cb).await.json["canDownload"], false);
    s.call("PATCH", &format!("/api/auth/guests/{}", a["id"].as_str().unwrap()), Some(json!({ "download": false })), &owner).await;
    assert_eq!(s.get_as("/api/auth/status", &ca).await.json["canDownload"], false, "retiré tout de suite, sans reconnexion");
}

#[tokio::test]
async fn invites_mot_de_passe_change_ou_compte_supprime() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await;
    let list = s.post_as("/api/auth/guests", json!({ "name": "Alice", "password": "alice-mdp-2026" }), &owner).await.json["guests"].clone();
    let bobs = s.post_as("/api/auth/guests", json!({ "name": "Bob", "password": "bob-mdp-2026" }), &owner).await.json["guests"].clone();
    let alice = list[0]["id"].as_str().unwrap().to_string();
    let bob = bobs.as_array().unwrap().iter().find(|g| g["name"] == "Bob").unwrap()["id"].as_str().unwrap().to_string();
    let ca = s.login("alice", "alice-mdp-2026").await.cookie;
    let cb = s.login("bob", "bob-mdp-2026").await.cookie;
    assert_eq!(s.call("PATCH", &format!("/api/auth/guests/{alice}"), Some(json!({ "password": "court" })), &owner).await.status, 400);
    assert_eq!(s.call("PATCH", &format!("/api/auth/guests/{alice}"), Some(json!({ "password": "alice-nouveau-2027" })), &owner).await.status, 200);
    assert_eq!(s.get_as("/api/auth/status", &ca).await.json["authed"], false, "ancienne session d'Alice tombée");
    assert_eq!(s.get_as("/api/auth/status", &cb).await.json["authed"], true, "Bob inchangé");
    assert_eq!(s.login("alice", "alice-mdp-2026").await.status, 401);
    let ca2 = s.login("alice", "alice-nouveau-2027").await.cookie;
    assert_eq!(s.get_as("/api/auth/status", &ca2).await.json["role"], "guest");
    assert_eq!(s.call("DELETE", &format!("/api/auth/guests/{bob}"), None, &owner).await.status, 200);
    assert_eq!(s.get_as("/api/auth/status", &cb).await.json["authed"], false, "compte supprimé : session invalide");
    assert_eq!(s.login("bob", "bob-mdp-2026").await.status, 401);
    assert_eq!(s.call("DELETE", &format!("/api/auth/guests/{bob}"), None, &owner).await.status, 404);
    assert_eq!(s.get_as("/api/auth/status", &ca2).await.json["authed"], true);
}

#[tokio::test]
async fn invites_session_falsifiee() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await;
    s.post_as("/api/auth/guests", json!({ "name": "Alice", "password": "alice-mdp-2026" }), &owner).await;
    let bob = s.post_as("/api/auth/guests", json!({ "name": "Bob", "password": "bob-mdp-2026" }), &owner).await.json["guests"][1]["id"].as_str().unwrap().to_string();
    let g = s.login("alice", "alice-mdp-2026").await.cookie; // session=<exp>.<id>.<version>.<signature>
    let value = percent_encoding::percent_decode_str(&g["session=".len()..]).decode_utf8_lossy().into_owned();
    let p: Vec<&str> = value.split('.').collect();
    let (exp, id, gen, mac) = (p[0], p[1], p[2], p[3]);
    let enc = |v: String| format!("session={}", percent_encoding::utf8_percent_encode(&v, percent_encoding::NON_ALPHANUMERIC));
    for forged in [format!("{exp}.{mac}"), format!("{exp}.{id}.{gen}.{}", "0".repeat(64)), format!("{exp}.{id}.9.{mac}"), format!("{exp}.{bob}.{gen}.{mac}"), format!("{exp}.{id}.{gen}")] {
        assert_eq!(s.get_as("/api/history", &enc(forged.clone())).await.status, 401, "{forged}");
    }
}

#[tokio::test]
async fn invites_mot_de_passe_proprietaire_pas_celui_dun_invite() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await;
    s.post_as("/api/auth/guests", json!({ "name": "Alice", "password": "alice-mdp-2026" }), &owner).await;
    assert_eq!(s.post_as("/api/password", json!({ "current": "motdepasse1", "password": "alice-mdp-2026" }), &owner).await.status, 400);
}

#[tokio::test]
async fn invites_les_comptes_survivent_a_un_redemarrage() {
    let tmp = tempfile::tempdir().unwrap();
    let first = start(Opts { dir: Some(tmp.path().to_path_buf()), ..Default::default() }).await;
    let owner = first.owner().await;
    first.post_as("/api/auth/guests", json!({ "name": "Alice", "password": "alice-mdp-2026", "download": true }), &owner).await;
    let cookie = first.login("alice", "alice-mdp-2026").await.cookie;
    drop(first);
    let second = start(Opts { dir: Some(tmp.path().to_path_buf()), ..Default::default() }).await;
    let st = second.get_as("/api/auth/status", &cookie).await.json;
    assert_eq!((st["role"].clone(), st["user"].clone(), st["canDownload"].clone()), (json!("guest"), json!("Alice"), json!(true)));
}

#[tokio::test]
async fn invites_nom_inconnu_et_mauvais_mot_de_passe_meme_reponse() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await;
    s.post_as("/api/auth/guests", json!({ "name": "Alice", "password": "alice-mdp-2026" }), &owner).await;
    let a = s.login("alice", "mauvais-mdp-12").await;
    let b = s.login("inconnu", "mauvais-mdp-12").await;
    assert_eq!((a.status, b.status), (401, 401));
    assert_eq!(a.json["error"], b.json["error"]);
}

#[tokio::test]
async fn auth_off_pas_dinvites() {
    let s = start(Opts { disabled: true, ..Default::default() }).await;
    assert_eq!(s.post("/api/auth/guests", json!({ "name": "Alice", "password": "alice-mdp-2026" })).await.status, 400);
    assert_eq!(s.get("/api/auth/status").await.json["role"], "admin");
}

// Derrière un tunnel ou un proxy, toutes les requêtes arrivent de la même adresse : sans TRUST_PROXY, cinq échecs d'un visiteur bloquent tout le monde.
#[tokio::test]
async fn proxy_sans_trust_proxy_blocage_global_avec_seulement_le_fautif() {
    for trust in [None, Some(Trust::Hops(1))] {
        let trusted = trust.is_some();
        let s = start(Opts { trust, ..Default::default() }).await;
        let login = |ip: &'static str, pw: &'static str| {
            let s = &s;
            async move { s.send("POST", "/api/auth/login", Some(json!({ "password": pw })), None, &[("X-Forwarded-For", ip)]).await }
        };
        s.send("POST", "/api/auth/setup", Some(json!({ "code": s.code(), "password": "motdepasse1" })), None, &[("X-Forwarded-For", "203.0.113.1")]).await;
        for _ in 0..5 {
            login("198.51.100.1", "non").await;
        }
        assert_eq!(login("198.51.100.1", "motdepasse1").await.status, 429, "le visiteur qui a échoué est bloqué");
        let other = login("198.51.100.2", "motdepasse1").await;
        assert_eq!(other.status, if trusted { 200 } else { 429 });
    }
}

#[tokio::test]
async fn connexion_automatique_cookie_30_jours_ou_session() {
    let s = start(Opts::default()).await;
    s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await;
    let now = chrono::Utc::now().timestamp_millis();
    let login = |body: serde_json::Value| async {
        let r = s.post("/api/auth/login", body).await;
        let value = percent_encoding::percent_decode_str(r.cookie.trim_start_matches("session=")).decode_utf8_lossy().into_owned();
        let left = value.split('.').next().unwrap().parse::<i64>().unwrap() - now;
        (r, left)
    };
    const DAY: i64 = 24 * 3600 * 1000;
    let (auto, left) = login(json!({ "password": "motdepasse1" })).await; // champ absent : comme avant, 30 jours
    assert!(auto.raw_cookie.contains("Max-Age=2592000"));
    assert!(left > 29 * DAY && left <= 30 * DAY + 5000);
    let (on, _) = login(json!({ "password": "motdepasse1", "remember": true })).await;
    assert!(on.raw_cookie.contains("Max-Age=2592000"));
    let (off, left) = login(json!({ "password": "motdepasse1", "remember": false })).await;
    assert_eq!(off.status, 200);
    assert!(!off.raw_cookie.contains("Max-Age") && !off.raw_cookie.to_lowercase().contains("expires"), "cookie de session");
    assert!(off.raw_cookie.contains("HttpOnly"));
    assert!(left > 11 * 3600 * 1000 && left <= 12 * 3600 * 1000 + 5000);
    assert_eq!(s.get_as("/api/history", &off.cookie).await.status, 200);
}

#[tokio::test]
async fn le_proprietaire_choisit_son_nom_et_sa_langue_au_premier_lancement() {
    let s = start(Opts::default()).await;
    assert_eq!(s.post("/api/auth/setup", json!({ "user": "K", "password": "motdepasse1" })).await.status, 400, "nom trop court");
    let ok = s.post("/api/auth/setup", json!({ "user": " Alex  Martin ", "password": "motdepasse1", "lang": "fr" })).await;
    assert_eq!(ok.status, 200);
    let st = s.get("/api/auth/status").await.json;
    assert_eq!((&st["named"], &st["guests"], &st["owner"]), (&json!(true), &json!(true), &json!(null)), "l'écran de connexion demande un nom, sans dire lequel");
    assert_eq!(s.send("GET", "/api/auth/status", None, Some(&ok.cookie), &[]).await.json["owner"], "Alex Martin");
    for faux in ["", "admin", "inconnu"] {
        assert_eq!(s.login(faux, "motdepasse1").await.status, 401, "« {faux} »");
    }
    assert_eq!(s.login("alex martin", "motdepasse1").await.json["role"], "admin");
    // un invité ne peut pas prendre ce nom, ni « admin »
    for nom in ["Alex martin", "Admin"] {
        assert_eq!(s.send("POST", "/api/auth/guests", Some(json!({ "name": nom, "password": "invites-2026" })), Some(&ok.cookie), &[]).await.status, 400);
    }
    assert_eq!(s.send("POST", "/api/auth/guests", Some(json!({ "name": "sophie", "password": "invites-2026" })), Some(&ok.cookie), &[]).await.status, 200);
    // changement : mot de passe actuel exigé, pas le nom d'un invité ; la session ouverte continue
    let change = |b: serde_json::Value| s.send("POST", "/api/owner", Some(b), Some(&ok.cookie), &[]);
    assert_eq!(change(json!({ "user": "Sam", "current": "faux" })).await.status, 403);
    assert_eq!(change(json!({ "user": "Sophie", "current": "motdepasse1" })).await.status, 400);
    assert_eq!(change(json!({ "user": "Sam", "current": "motdepasse1" })).await.json["owner"], "Sam");
    assert_eq!(s.login("Alex Martin", "motdepasse1").await.status, 401);
    assert_eq!(s.login("sam", "motdepasse1").await.status, 200);
    assert_eq!(change(json!({ "user": "", "current": "motdepasse1" })).await.status, 200, "nom retiré");
    assert_eq!(s.login("", "motdepasse1").await.status, 200);
    let guest = s.login("sophie", "invites-2026").await.cookie;
    for (route, b) in [("/api/owner", json!({ "user": "x2", "current": "motdepasse1" })), ("/api/port", json!({ "port": 4000 }))] {
        assert_eq!(s.send("POST", route, Some(b), Some(&guest), &[]).await.status, 403, "{route} : réservé au propriétaire");
    }
}

#[tokio::test]
async fn le_port_se_change_hors_docker_seulement() {
    let s = start(Opts::default()).await;
    let c = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    let set = |p: serde_json::Value| s.send("POST", "/api/port", Some(json!({ "port": p })), Some(&c), &[]);
    assert_eq!(set(json!(4000)).await.status, 400, "imposé par l'installation");
    s.state.port.lock().unwrap().editable = true;
    for bad in [json!(0), json!(70000), json!("abc"), json!(null)] {
        assert_eq!(set(bad.clone()).await.status, 400, "{bad}");
    }
    let taken = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    assert_eq!(set(json!(taken.local_addr().unwrap().port())).await.status, 400, "déjà pris par un autre programme");
    let free = { let l = std::net::TcpListener::bind("0.0.0.0:0").unwrap(); l.local_addr().unwrap().port() };
    assert_eq!(set(json!(free.to_string())).await.status, 200);
    let r = reqwest::Client::builder().no_proxy().build().unwrap().get(format!("http://127.0.0.1:{free}/api/auth/status")).header("Cookie", &c).send().await.unwrap();
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!((&v["role"], &v["port"]), (&json!("admin"), &json!(free)), "répond sur le nouveau port, session gardée");
    assert_eq!(s.get("/api/auth/status").await.status, 200, "et encore sur l'ancien");
    assert_eq!(s.get("/api/auth/status").await.json["port"], json!(null), "le port n'est pas dit aux visiteurs");
    assert_eq!(set(json!(free)).await.status, 200, "le même port deux fois");
    assert_eq!(s.state.config.read().unwrap()["port"], free);
}
