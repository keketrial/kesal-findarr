//! Les failles trouvées à l'audit du 02/01/2027 : chacune a son essai, écrit comme l'attaque.
mod common;
use common::*;
use kesal_findarr::auth::Auth;
use kesal_findarr::net::{attempt_key, local_name, Trust};
use serde_json::json;

/// Une requête telle qu'un navigateur l'envoie : seulement les en-têtes donnés.
async fn raw(s: &Server, method: &str, path: &str, body: &str, headers: &[(&str, &str)]) -> (u16, serde_json::Value) {
    let mut rb = reqwest::Client::new().request(method.parse().unwrap(), format!("{}{path}", s.base)).body(body.to_string());
    for (k, v) in headers {
        rb = rb.header(*k, *v);
    }
    let r = rb.send().await.unwrap();
    let status = r.status().as_u16();
    (status, r.json().await.unwrap_or(json!({})))
}

// ── 1. Essais de mots de passe

#[tokio::test(flavor = "multi_thread")]
async fn des_essais_envoyes_tous_ensemble_ne_depassent_pas_la_limite() {
    let s = start(Opts::default()).await;
    s.owner().await;
    let codes = futures::future::join_all((0..40).map(|i| {
        let s = &s;
        async move { s.post("/api/auth/login", json!({ "password": format!("faux-{i}") })).await.status }
    }))
    .await;
    assert_eq!(codes.iter().filter(|c| **c == 401).count(), 5, "{codes:?}");
    assert_eq!(codes.iter().filter(|c| **c == 429).count(), 35);
    assert_eq!(s.login("", "motdepasse1").await.status, 429);
}

#[tokio::test]
async fn un_invite_ne_remet_pas_a_zero_ses_essais_sur_le_proprietaire() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await;
    assert_eq!(s.post_as("/api/auth/guests", json!({ "name": "Lea", "password": "lea-invitee-1" }), &owner).await.status, 200);
    for _ in 0..4 {
        assert_eq!(s.login("", "au-hasard").await.status, 401);
        assert_eq!(s.login("Lea", "lea-invitee-1").await.status, 200);
    }
    assert_eq!(s.login("", "au-hasard").await.status, 401);
    assert_eq!(s.login("", "motdepasse1").await.status, 429, "cinq essais ratés sur ce compte");

    // une vraie connexion, elle, efface les fautes de frappe du même compte
    let s = start(Opts::default()).await;
    s.owner().await;
    for _ in 0..3 {
        for _ in 0..4 {
            assert_eq!(s.login("", "faute").await.status, 401);
        }
        assert_eq!(s.login("", "motdepasse1").await.status, 200);
    }
}

#[test]
fn en_ipv6_c_est_le_reseau_qui_est_compte() {
    assert_eq!(attempt_key("2001:db8:1:2:aaaa::1"), attempt_key("2001:db8:1:2:bbbb::9"));
    assert_ne!(attempt_key("2001:db8:1:2::1"), attempt_key("2001:db8:1:3::1"));
    assert_eq!(attempt_key("::ffff:192.168.1.5"), "192.168.1.5");
    assert_eq!(attempt_key("n'importe quoi"), attempt_key("autre chose"));
}

// ── 2. Une autre page agit avec le cookie du propriétaire

#[tokio::test]
async fn une_autre_page_ne_peut_pas_agir_avec_ma_session() {
    let s = start(Opts { rangement: true, ..Default::default() }).await;
    let me = s.owner().await;
    let host = s.base.trim_start_matches("http://").to_string();
    let guest = |n: u32| json!({ "name": format!("Pirate{n}"), "password": "pirate-2027", "download": true }).to_string();
    let c = ("Cookie", me.as_str());
    let (text, js) = (("Content-Type", "text/plain"), ("Content-Type", "application/json"));
    let other = ("Origin", "http://127.0.0.1:9999");
    for (i, h) in [
        vec![c, text, other],                                              // autre port de la même machine, en http
        vec![c, text, other, ("Sec-Fetch-Site", "same-site")],             // … ou sous-domaine voisin, en https
        vec![c, js, other, ("Sec-Fetch-Site", "cross-site")],
        vec![c, text, ("Origin", "null")],                                 // cadre isolé, page sans référent
        vec![c, text, ("Origin", &*format!("http://{host}.pirate.example"))],
    ]
    .iter()
    .enumerate()
    {
        for path in ["/api/auth/guests", "/api/watch/run", "/api/rangement/scan", "/api/auth/login", "/api/auth/logout"] {
            assert_eq!(raw(&s, "POST", path, &guest(i as u32), h).await.0, 403, "cas {i} {path}");
        }
        assert_eq!(raw(&s, "DELETE", "/api/journal", "", h).await.0, 403);
    }
    assert_eq!(s.get_as("/api/auth/guests", &me).await.json["guests"], json!([]), "aucun invité créé");

    // la vraie page, selon le navigateur et le proxy ; et un programme (ni Origin ni Sec-Fetch-Site)
    let same = format!("http://{host}");
    for (i, h) in [
        vec![c, js, ("Origin", &*same), ("Sec-Fetch-Site", "same-origin")],
        vec![c, text, ("Origin", &*same)],
        vec![c, js, ("Origin", "http://films.maison")],                    // http, proxy qui réécrit Host
        vec![c, ("X-Findarr", "1"), ("Origin", "http://films.maison")],    // … et requête sans corps
        vec![c, text, ("Origin", "http://films.maison"), ("X-Forwarded-Host", "films.maison")],
        vec![c, js],
    ]
    .iter()
    .enumerate()
    {
        let (code, v) = raw(&s, "POST", "/api/auth/guests", &guest(10 + i as u32), h).await;
        assert_eq!(code, 200, "cas {i} : {v}");
    }
}

// ── 3. Avant le choix du mot de passe, ou sans mot de passe

#[tokio::test]
async fn un_autre_site_ne_choisit_pas_le_mot_de_passe() {
    let s = start(Opts::default()).await;
    let body = r#"{"password":"pirate-2027"}"#;
    assert_eq!(raw(&s, "POST", "/api/auth/setup", body, &[("Origin", "https://site-piege.example"), ("Content-Type", "text/plain")]).await.0, 403);
    // nom public dirigé vers la maison : même origine pour le navigateur, mais le code d'installation est demandé
    let h = [("Host", "site-piege.example:3085"), ("Origin", "http://site-piege.example:3085"), ("Content-Type", "application/json")];
    assert_eq!(raw(&s, "GET", "/api/auth/status", "", &h).await.1["needCode"], true);
    assert_eq!(raw(&s, "POST", "/api/auth/setup", body, &h).await.0, 403);
    assert_eq!(s.get("/api/auth/status").await.json["setup"], true, "toujours à faire");
    // depuis la maison, toujours sans code
    for host in ["192.168.0.40:3085", "findarr:3085", "nas.local", "[::1]:3085", "localhost"] {
        assert_eq!(raw(&s, "GET", "/api/auth/status", "", &[("Host", host)]).await.1["needCode"], false, "{host}");
    }
}

#[tokio::test]
async fn sans_mot_de_passe_seuls_la_maison_et_les_noms_permis_entrent() {
    let s = start(Opts { disabled: true, ..Default::default() }).await;
    let evil = [("Host", "site-piege.example")];
    let (code, v) = raw(&s, "GET", "/api/config", "", &evil).await;
    assert!(code == 403 && v["error"].as_str().unwrap().contains("ALLOWED_HOSTS"), "{code} {v}");
    assert_eq!(raw(&s, "POST", "/api/config", r#"{"lang":"en"}"#, &[("Origin", "https://site-piege.example"), ("Content-Type", "text/plain")]).await.0, 403);
    assert_eq!(s.get("/api/config").await.status, 200);
    // derrière un proxy déclaré, n'importe quel nom ; sinon, ceux de ALLOWED_HOSTS
    let s = start(Opts { disabled: true, trust: Some(Trust::Hops(1)), ..Default::default() }).await;
    assert_eq!(raw(&s, "GET", "/api/config", "", &[("Host", "films.exemple.fr")]).await.0, 200);
    let a = Auth::new(s.dir.join("autre.json"), None, true).with_hosts(" Films.exemple.fr, nas.exemple.fr");
    assert!(!a.refuses_host("films.exemple.fr", false) && a.refuses_host("exemple.fr", false) && a.refuses_host("site-piege.example", false));
}

#[test]
fn noms_du_reseau_local() {
    for h in ["", "localhost", "127.0.0.1", "::1", "192.168.0.2", "8.8.8.8", "findarr", "nas.local", "pc.lan", "films.home.arpa"] {
        assert!(local_name(h), "{h}");
    }
    for h in ["exemple.fr", "local.exemple.fr", "nas.local.exemple.com", "127.0.0.1.nip.io"] {
        assert!(!local_name(h), "{h}");
    }
}

// ── 4. Adresse écrite par le visiteur

#[tokio::test]
async fn trust_proxy_true_ne_croit_pas_l_adresse_ecrite_par_le_visiteur() {
    let s = start(Opts { trust: Some(Trust::from_env(Some("true".into()))), ..Default::default() }).await;
    s.owner().await;
    let mut codes = vec![];
    for i in 0..7 {
        let xff = format!("9.9.{i}.1, 5.5.5.5"); // le proxy ajoute la vraie adresse à la fin
        codes.push(s.send("POST", "/api/auth/login", Some(json!({ "password": "au-hasard" })), None, &[("X-Forwarded-For", &xff)]).await.status);
    }
    assert_eq!(codes, [401, 401, 401, 401, 401, 429, 429]);
}

// ── 5. APP_PASSWORD changé

#[tokio::test]
async fn app_password_change_les_sessions_ouvertes_tombent() {
    let t = tempfile::tempdir().unwrap();
    let run = |pw: Option<&str>| start(Opts { env_password: pw.map(String::from), dir: Some(t.path().into()), ..Default::default() });
    let s = run(Some("ancien-mot-1")).await;
    let c = s.login("", "ancien-mot-1").await.cookie;
    drop(s);
    let s = run(Some("ancien-mot-1")).await;
    assert_eq!(s.get_as("/api/history", &c).await.status, 200, "même mot de passe : on reste connecté");
    drop(s);
    let s = run(Some("nouveau-mot-2")).await;
    assert_eq!(s.get_as("/api/history", &c).await.status, 401);
    let c = s.login("", "nouveau-mot-2").await.cookie;
    drop(s);
    let s = run(Some("nouveau-mot-2")).await;
    assert_eq!(s.get_as("/api/history", &c).await.status, 200);
    drop(s);

    // première version qui note l'empreinte : personne n'est déconnecté par la mise à jour
    let f = t.path().join("auth.json");
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert!(!v.to_string().contains("nouveau-mot-2"), "jamais en clair");
    v.as_object_mut().unwrap().remove("env").unwrap();
    std::fs::write(&f, v.to_string()).unwrap();
    let s = run(Some("nouveau-mot-2")).await;
    assert_eq!(s.get_as("/api/history", &c).await.status, 200);
}

// ── Le reste

#[tokio::test]
async fn se_deconnecter_ferme_la_session_pour_de_bon() {
    let t = tempfile::tempdir().unwrap();
    let s = start(Opts { dir: Some(t.path().into()), ..Default::default() }).await;
    let pc = s.owner().await;
    s.post_as("/api/auth/guests", json!({ "name": "Lea", "password": "lea-invitee-1" }), &pc).await;
    let (phone, lea) = (s.login("", "motdepasse1").await.cookie, s.login("Lea", "lea-invitee-1").await.cookie);
    for c in [&phone, &lea] {
        assert_eq!(s.get_as("/api/config", c).await.status, 200);
        assert_eq!(s.post_as("/api/auth/logout", json!({}), c).await.status, 200);
        assert_eq!(s.get_as("/api/config", c).await.status, 401, "copie du cookie gardée");
    }
    assert_eq!(s.post_as("/api/auth/logout", json!({}), "session=9999999999999.abc").await.status, 200);
    assert_eq!(s.get_as("/api/config", &pc).await.status, 200, "les autres appareils restent connectés");
    drop(s);
    let s = start(Opts { dir: Some(t.path().into()), ..Default::default() }).await;
    assert_eq!(s.get_as("/api/config", &phone).await.status, 401, "après un redémarrage aussi");
    assert_eq!(s.get_as("/api/config", &pc).await.status, 200);
    let v = std::fs::read_to_string(t.path().join("auth.json")).unwrap();
    assert!(!v.contains("9999999999999"), "une fausse session ne s'enregistre pas");
}

#[test]
fn cadres_permis() {
    let p = |f: &str| kesal_findarr::routes::page_policy(f).to_str().unwrap().rsplit("; ").next().unwrap().to_string();
    assert_eq!(p(""), "frame-ancestors 'self'");
    assert_eq!(p("http://192.168.1.5:7575, https://accueil.exemple.fr"), "frame-ancestors 'self' http://192.168.1.5:7575 https://accueil.exemple.fr");
    assert_eq!(p("x; script-src *"), "frame-ancestors 'self' x script-src *");
    assert_eq!(p("é\n"), "frame-ancestors 'self'");
}

#[tokio::test]
async fn un_invite_ne_voit_pas_les_adresses_de_la_maison() {
    let s = start(Opts { config: Some(json!({ "tmdb": { "key": "x" }, "plex": { "url": "http://127.0.0.1:9", "token": "x" }, "mediaServer": "plex" })), ..Default::default() }).await;
    let me = s.owner().await;
    s.post_as("/api/auth/guests", json!({ "name": "Lea", "password": "lea-invitee-1" }), &me).await;
    let lea = s.login("Lea", "lea-invitee-1").await.cookie;
    let q = "/api/media/check?type=movie&title=Essai&tmdbId=1";
    let (a, b) = (s.get_as(q, &me).await, s.get_as(q, &lea).await);
    assert!(a.json.to_string().contains("127.0.0.1"), "le propriétaire, lui, en a besoin : {}", a.json);
    assert!(b.json.to_string().len() > 10 && !b.json.to_string().contains("127.0.0.1"), "{}", b.json);
    assert_eq!(a.status, b.status);
}

#[tokio::test]
async fn les_pages_n_executent_que_les_scripts_de_l_appli() {
    let s = start(Opts { rangement: true, ..Default::default() }).await;
    for p in ["/", "/rangement/"] {
        let r = reqwest::get(format!("{}{p}", s.base)).await.unwrap();
        let csp = r.headers()["content-security-policy"].to_str().unwrap().to_string();
        assert!(csp.contains("script-src 'self';") && csp.contains("https://image.tmdb.org"), "{csp}");
        let html = r.text().await.unwrap();
        assert!(!html.contains("<script>") && !html.contains(" onclick="), "script écrit dans la page {p} : il serait bloqué");
    }
}
