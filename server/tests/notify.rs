//! Notifications : ce que reçoivent réellement un faux service de notification, ntfy, Discord et Home Assistant.
mod common;
use common::*;

use aes_gcm::aead::Aead;
use aes_gcm::{Aes128Gcm, KeyInit, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use hkdf::Hkdf;
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use serde_json::{json, Value};
use sha2::Sha256;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
struct Got {
    path: String,
    auth: String,
    encoding: String,
    body: Vec<u8>,
}

/// Faux services : tout est noté ; « /parti » répond 410 (appareil désinscrit) ; « /media » joue Jellyfin avec un film.
async fn services() -> (Fake, Arc<Mutex<Vec<Got>>>) {
    let log: Arc<Mutex<Vec<Got>>> = Default::default();
    let seen = log.clone();
    let f = fake_fn(move |req| {
        let seen = seen.clone();
        async move {
            let path = req.uri().path().to_string();
            if path.starts_with("/Items") || path.starts_with("/Users") {
                return jres(json!({ "Items": [{ "Name": "Dune", "ProductionYear": 2021, "Type": "Movie", "Id": "1", "ProviderIds": { "Tmdb": "438631" } }] }));
            }
            let (auth, encoding) = (header_of(&req, "authorization"), header_of(&req, "content-encoding"));
            let body = axum::body::to_bytes(req.into_body(), 1 << 20).await.unwrap().to_vec();
            let gone = path == "/push/parti";
            seen.lock().unwrap().push(Got { path, auth, encoding, body });
            status(if gone { 410 } else { 201 })
        }
    })
    .await;
    (f, log)
}

/// Un faux appareil : ses clés, comme un navigateur les crée.
struct Phone {
    key: SecretKey,
    auth: [u8; 16],
    endpoint: String,
}

impl Phone {
    fn new(endpoint: String) -> Phone {
        Phone { key: SecretKey::random(&mut rand::thread_rng()), auth: rand::random(), endpoint }
    }
    fn public(&self) -> Vec<u8> {
        self.key.public_key().to_encoded_point(false).as_bytes().to_vec()
    }
    fn sub(&self) -> Value {
        json!({ "subscription": { "endpoint": self.endpoint, "keys": { "p256dh": B64.encode(self.public()), "auth": B64.encode(self.auth) } } })
    }
    /// Déchiffre comme le ferait le navigateur (RFC 8291, côté receveur).
    fn open(&self, body: &[u8]) -> Value {
        let (salt, rest) = body.split_at(16);
        let len = rest[4] as usize;
        let (sender, sealed) = rest[5..].split_at(len);
        let shared = p256::ecdh::diffie_hellman(self.key.to_nonzero_scalar(), PublicKey::from_sec1_bytes(sender).unwrap().as_affine());
        let mut info = b"WebPush: info\0".to_vec();
        info.extend(self.public());
        info.extend_from_slice(sender);
        let expand = |salt: &[u8], ikm: &[u8], info: &[u8], n: usize| {
            let mut out = vec![0u8; n];
            Hkdf::<Sha256>::new(Some(salt), ikm).expand(info, &mut out).unwrap();
            out
        };
        let ikm = expand(&self.auth, shared.raw_secret_bytes(), &info, 32);
        let key = expand(salt, &ikm, b"Content-Encoding: aes128gcm\0", 16);
        let nonce = expand(salt, &ikm, b"Content-Encoding: nonce\0", 12);
        let mut plain = Aes128Gcm::new_from_slice(&key).unwrap().decrypt(Nonce::from_slice(&nonce), sealed).expect("déchiffrement");
        assert_eq!(plain.pop(), Some(2));
        serde_json::from_slice(&plain).unwrap()
    }
}

/// Attend que `path` ait reçu `n` messages (les envois partent en arrière-plan).
async fn wait(log: &Arc<Mutex<Vec<Got>>>, path: &str, n: usize) -> Vec<Got> {
    for _ in 0..200 {
        let found: Vec<Got> = log.lock().unwrap().iter().filter(|g| g.path == path).cloned().collect();
        if found.len() >= n {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("rien reçu sur {path}");
}

#[tokio::test]
async fn demande_puis_reponse_le_proprietaire_et_linvite_sont_prevenus() {
    let (f, log) = services().await;
    let s = start(Opts::default()).await;
    s.state.pushes.allow_origin(&f.base);
    let owner = s.owner().await;
    s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;

    let mine = Phone::new(format!("{}/push/proprio", f.base));
    let hers = Phone::new(format!("{}/push/sophie", f.base));
    let key = s.get_as("/api/notify", &owner).await.json["key"].as_str().unwrap().to_string();
    assert_eq!(s.post_as("/api/notify/subscribe", mine.sub(), &owner).await.status, 200);
    let r = s.post_as("/api/notify/subscribe", hers.sub(), &guest).await;
    assert_eq!(r.json["endpoints"], json!([hers.endpoint]), "chacun ne voit que ses appareils");
    assert!(r.json.get("settings").is_none(), "les canaux du propriétaire ne concernent pas un invité");

    let settings = json!({ "haUrl": f.base, "haToken": "jeton-ha-secret", "haService": "mobile_app_moi", "ntfyUrl": format!("{}/films", f.base), "discordUrl": format!("{}/webhook/secret", f.base) });
    let saved = s.post_as("/api/notify/settings", settings, &owner).await;
    assert_eq!(saved.status, 200);
    assert_eq!(saved.json["settings"]["haService"], "notify.mobile_app_moi");
    let text = saved.json.to_string();
    assert!(!text.contains("jeton-ha-secret") && !text.contains("webhook/secret"), "secrets jamais renvoyés");
    assert_eq!(s.post_as("/api/notify/settings", json!({ "onRequest": false }), &guest).await.status, 403);

    let asked = s.post_as("/api/requests", json!({ "type": "movie", "id": "1", "title": "Hancock", "year": "2008", "note": "@everyone svp" }), &guest).await;
    assert_eq!(asked.status, 200);
    let got = wait(&log, "/push/proprio", 1).await.remove(0);
    assert_eq!(got.encoding, "aes128gcm");
    let note = mine.open(&got.body);
    assert_eq!(note["title"], "Nouvelle demande");
    assert_eq!(note["body"], "Sophie demande Hancock (2008). « @everyone svp »");
    assert_eq!(note["url"], "/#requests");

    // Signature VAPID : vérifiable avec la clé publique donnée au navigateur.
    let token = got.auth.strip_prefix("vapid t=").unwrap().split(", k=").next().unwrap();
    assert!(got.auth.ends_with(&format!(", k={key}")));
    let (signed, sig) = token.rsplit_once('.').unwrap();
    let public = VerifyingKey::from_sec1_bytes(&B64.decode(&key).unwrap()).unwrap();
    public.verify(signed.as_bytes(), &Signature::from_slice(&B64.decode(sig).unwrap()).unwrap()).expect("signature");
    let claims: Value = serde_json::from_slice(&B64.decode(signed.split('.').nth(1).unwrap()).unwrap()).unwrap();
    assert_eq!(claims["aud"], f.base.as_str());

    let json_of = |g: &Got| serde_json::from_slice::<Value>(&g.body).unwrap();
    let ha = wait(&log, "/api/services/notify/mobile_app_moi", 1).await.remove(0);
    assert_eq!(ha.auth, "Bearer jeton-ha-secret");
    assert_eq!(json_of(&ha)["title"], "Nouvelle demande");
    assert_eq!(json_of(&wait(&log, "/", 1).await[0])["topic"], "films");
    let discord = json_of(&wait(&log, "/webhook/secret", 1).await[0]);
    assert_eq!(discord["allowed_mentions"], json!({ "parse": [] }));

    // Refus : l'invitée est prévenue sur son appareil, une seule fois.
    let id = s.state.requests.list()[0].id.clone();
    s.post_as(&format!("/api/requests/{id}"), json!({ "status": "declined" }), &owner).await;
    let note = hers.open(&wait(&log, "/push/sophie", 1).await[0].body);
    assert_eq!(note["body"], "Votre demande « Hancock » a été refusée.");
    s.post_as(&format!("/api/requests/{id}"), json!({ "status": "done" }), &owner).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(wait(&log, "/push/sophie", 1).await.len(), 1);

    // Essai : dit ce qui a marché, canal par canal.
    let t = s.post_as("/api/notify/test", json!({}), &owner).await.json;
    assert_eq!(t["devices"], 1);
    assert_eq!(t["channels"].as_array().unwrap().iter().filter(|c| c["ok"] == true).count(), 3);
    let t = s.post_as("/api/notify/test", json!({}), &guest).await.json;
    assert_eq!((t["devices"].clone(), t["channels"].clone()), (json!(1), json!([])), "un invité n'essaie que ses appareils");

    // Changer l'adresse de Home Assistant efface le jeton : il ne part pas ailleurs.
    let r = s.post_as("/api/notify/settings", json!({ "haUrl": "http://autre.invalide:8123" }), &owner).await;
    assert_eq!(r.json["settings"]["haTokenSet"], false);

    // Événement décoché : plus rien.
    s.post_as("/api/notify/settings", json!({ "onRequest": false }), &owner).await;
    let before = log.lock().unwrap().len();
    s.post_as("/api/requests", json!({ "type": "movie", "id": "2", "title": "Autre", "year": "2009" }), &guest).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(log.lock().unwrap().len(), before);
}

#[tokio::test]
async fn demande_traitee_avant_larrivee_linvite_est_prevenu_a_larrivee() {
    let (f, log) = services().await;
    let s = start(Opts { disabled: true, ..Default::default() }).await;
    s.state.pushes.allow_origin(&f.base);
    let phone = Phone::new(format!("{}/push/g1", f.base));
    assert!(s.state.pushes.subscribe("g1", &phone.sub()["subscription"]));
    let r = |id: &str, title: &str| kesal_findarr::requests::NewRequest { kind: "movie".into(), tmdb_id: id.into(), title: title.into(), year: "2021".into(), poster: String::new(), note: String::new(), seasons: vec![] };
    s.state.requests.add(r("438631", "Dune"), "g1", "Sophie");
    let id = s.state.requests.list()[0].id.clone();

    s.state.log_sent(json!({ "key": "movie438631", "name": "Dune.2021.MULTi.1080p" }));
    // Pas encore de serveur de médias réglé : « acceptée », et on attend l'arrivée.
    s.post(&format!("/api/requests/{id}"), json!({ "status": "done" })).await;
    let first = phone.open(&wait(&log, "/push/g1", 1).await[0].body);
    assert_eq!(first["title"], "Demande acceptée");
    assert!(first["body"].as_str().unwrap().contains("en cours de téléchargement"), "{first}");
    for _ in 0..100 {
        if s.state.requests.list()[0].waiting {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(s.state.requests.list()[0].waiting);

    // Le titre arrive : un balayage prévient, une seule fois.
    s.state.config.write().unwrap()["jellyfin"] = json!({ "url": f.base, "key": "K" });
    assert_eq!(s.state.sweep_requests().await, 0, "déjà fermée : rien à fermer");
    let second = phone.open(&wait(&log, "/push/g1", 2).await[1].body);
    assert_eq!(second["title"], "C'est disponible !");
    assert!(!s.state.requests.list()[0].waiting);
    s.state.sweep_requests().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(wait(&log, "/push/g1", 2).await.len(), 2);
}

// Le titre demandé vient d'être rangé : l'invité l'apprend dès que le serveur de médias le montre, sans attendre le balayage.
#[tokio::test]
async fn titre_demande_range_linvite_est_prevenu_aussitot() {
    let (f, log) = services().await;
    let s = start(Opts { disabled: true, ..Default::default() }).await;
    s.state.pushes.allow_origin(&f.base);
    let phone = Phone::new(format!("{}/push/g1", f.base));
    assert!(s.state.pushes.subscribe("g1", &phone.sub()["subscription"]));
    let ask = |kind: &str, id: &str, title: &str, seasons: Vec<i64>| {
        s.state.requests.add(kesal_findarr::requests::NewRequest { kind: kind.into(), tmdb_id: id.into(), title: title.into(), year: "2021".into(), poster: String::new(), note: String::new(), seasons }, "g1", "Sophie");
    };
    ask("movie", "438631", "Dune", vec![]);
    ask("movie", "77", "Inconnu du serveur", vec![]);
    ask("movie", "78", "Sans serveur", vec![]);
    ask("tv", "9", "Une série", vec![2]);
    let waits = [Duration::from_millis(30); 3];
    let open = || s.state.requests.list().iter().filter(|r| r.open()).map(|r| r.title.clone()).collect::<Vec<_>>();
    let note = |got: &[Got]| phone.open(&got.last().unwrap().body);

    // Sans Plex ni Jellyfin : le rangement suffit pour un film, pas pour des saisons précises (elles ne sont peut-être pas complètes).
    s.state.announce_filed("movie78", &waits).await;
    s.state.announce_filed("tv9", &waits).await;
    s.state.announce_filed("movie9", &waits).await; // même numéro que la série, mais un film : rien à voir
    assert_eq!(note(&wait(&log, "/push/g1", 1).await)["body"], "« Sans serveur » est arrivé dans la bibliothèque.");
    assert_eq!(open(), ["Une série", "Inconnu du serveur", "Dune"]);

    // Avec un serveur : dès qu'il montre le film. Deux rangements de suite du même titre ne font qu'une annonce.
    s.state.config.write().unwrap()["jellyfin"] = json!({ "url": f.base, "key": "K" });
    tokio::join!(s.state.announce_filed("movie438631", &waits), s.state.announce_filed("movie438631", &waits));
    let told = note(&wait(&log, "/push/g1", 2).await);
    assert_eq!(told["title"], "C'est disponible !");
    assert!(told["body"].as_str().unwrap().starts_with("Dune est maintenant sur"), "{told}");

    // Le serveur ne le reconnaît toujours pas après tous les essais : il est quand même rangé.
    s.state.announce_filed("movie77", &waits).await;
    assert_eq!(note(&wait(&log, "/push/g1", 3).await)["body"], "« Inconnu du serveur » est arrivé dans la bibliothèque.");
    assert_eq!(open(), ["Une série"]);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(wait(&log, "/push/g1", 3).await.len(), 3);
}

// « Télécharger dès que possible » : l'invité l'apprend tout de suite, puis quand le film (suivi sous son vrai numéro) est arrivé.
#[tokio::test]
async fn demande_confiee_au_telechargement_automatique_linvite_est_prevenu_deux_fois() {
    let (f, log) = services().await;
    let s = start(Opts { disabled: true, ..Default::default() }).await;
    s.state.pushes.allow_origin(&f.base);
    let phone = Phone::new(format!("{}/push/g1", f.base));
    assert!(s.state.pushes.subscribe("g1", &phone.sub()["subscription"]));
    s.state.requests.add(kesal_findarr::requests::NewRequest { kind: "movie".into(), tmdb_id: "438631".into(), title: "Dune".into(), year: "2021".into(), poster: String::new(), note: String::new(), seasons: vec![] }, "g1", "Sophie");
    let id = s.state.requests.list()[0].id.clone();

    s.post(&format!("/api/requests/{id}"), json!({ "status": "follow" })).await;
    let first = phone.open(&wait(&log, "/push/g1", 1).await[0].body);
    assert_eq!(first["title"], "Demande acceptée");
    assert!(first["body"].as_str().unwrap().contains("dès que possible"), "{first}");
    assert_eq!(s.state.watcher().list()["items"][0]["id"], 438631);

    s.state.config.write().unwrap()["jellyfin"] = json!({ "url": f.base, "key": "K" });
    assert_eq!(s.state.sweep_requests().await, 1);
    let second = phone.open(&wait(&log, "/push/g1", 2).await[1].body);
    assert_eq!(second["title"], "C'est disponible !");
    assert_eq!(s.state.requests.list()[0].status, "done");
}

#[tokio::test]
async fn appareils_refuses_oublies_et_retires_avec_le_compte() {
    let (f, log) = services().await;
    let s = start(Opts::default()).await;
    let owner = s.owner().await;
    let created = s.post_as("/api/auth/guests", json!({ "name": "Marc", "password": "marc-mdp-2026" }), &owner).await;
    let marc_id = created.json["guests"][0]["id"].as_str().unwrap().to_string();
    let marc = s.login("Marc", "marc-mdp-2026").await.cookie;

    // Une adresse qui n'est pas un service de notification connu est refusée (sinon le serveur contacterait n'importe quoi).
    let intrus = Phone::new(format!("{}/push/intrus", f.base));
    assert_eq!(s.post_as("/api/notify/subscribe", intrus.sub(), &marc).await.status, 400);

    s.state.pushes.allow_origin(&f.base);
    let gone = Phone::new(format!("{}/push/parti", f.base));
    s.post_as("/api/notify/subscribe", gone.sub(), &marc).await;
    s.post_as("/api/notify/test", json!({}), &marc).await;
    wait(&log, "/push/parti", 1).await;
    assert!(s.state.pushes.endpoints(&marc_id).is_empty(), "410 : oublié");

    let phone = Phone::new(format!("{}/push/marc", f.base));
    s.post_as("/api/notify/subscribe", phone.sub(), &marc).await;
    // Le même appareil, repris par le propriétaire, n'est plus à Marc.
    s.post_as("/api/notify/subscribe", phone.sub(), &owner).await;
    assert!(s.state.pushes.endpoints(&marc_id).is_empty());
    s.post_as("/api/notify/subscribe", phone.sub(), &marc).await;
    s.post_as("/api/notify/unsubscribe", json!({ "endpoint": phone.endpoint }), &owner).await;
    assert_eq!(s.state.pushes.endpoints(&marc_id).len(), 1, "on ne retire que les siens");

    let patched = s.send("PATCH", &format!("/api/auth/guests/{marc_id}"), Some(json!({ "password": "nouveau-mdp-2026" })), Some(&owner), &[]).await;
    assert_eq!(patched.status, 200);
    assert!(s.state.pushes.endpoints(&marc_id).is_empty(), "mot de passe changé : appareils oubliés");

    let marc = s.login("Marc", "nouveau-mdp-2026").await.cookie;
    s.post_as("/api/notify/subscribe", phone.sub(), &marc).await;
    assert_eq!(s.send("DELETE", &format!("/api/auth/guests/{marc_id}"), None, Some(&owner), &[]).await.status, 200);
    assert!(s.state.pushes.endpoints(&marc_id).is_empty());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(s.dir.join("notify.json")).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
