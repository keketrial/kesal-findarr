//! Notifications. Deux voies :
//! - sur les appareils (propriétaire et invités) : « Web Push », le système de notification du navigateur. Rien à installer, mais la page
//!   doit être servie en https (et, sur iPhone, être ajoutée à l'écran d'accueil). Le message est chiffré de bout en bout (RFC 8291) : le
//!   service de Google, Mozilla ou Apple qui le transporte ne peut pas le lire ;
//! - pour le propriétaire seulement : Home Assistant, ntfy et Discord.
//! Tout est conservé dans /data/notify.json (lisible par le seul propriétaire du fichier : clé de signature et jetons).
use crate::store::*;
use crate::util::iso_now;
use aes_gcm::aead::Aead;
use aes_gcm::{Aes128Gcm, KeyInit, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use hkdf::Hkdf;
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Identité du propriétaire dans la liste des appareils (les invités ont leur identifiant).
pub const OWNER: &str = "owner";
/// Appareils gardés par personne (les plus récents).
const MAX_DEVICES: usize = 10;
/// Contact annoncé aux services de notification (exigé par la norme) : l'adresse publique du projet, aucune donnée personnelle.
const CONTACT: &str = "https://github.com/keketrial/kesal-findarr";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Device {
    pub who: String,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    pub at: String,
}

/// Canaux du propriétaire, en plus de ses appareils.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub on_request: bool,
    pub on_download: bool,
    pub on_follow: bool,
    pub on_season: bool,
    pub ha_url: String,
    pub ha_token: String,
    pub ha_service: String,
    pub ntfy_url: String,
    pub discord_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { on_request: true, on_download: true, on_follow: true, on_season: true, ha_url: String::new(), ha_token: String::new(), ha_service: String::new(), ntfy_url: String::new(), discord_url: String::new() }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Data {
    vapid: String,
    devices: Vec<Device>,
    settings: Settings,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Event {
    Request,
    Download,
    /// Nouveautés des titres suivis : disponible (mode Manuel) ou copié dans la bibliothèque (mode Auto).
    Follow,
    /// Une saison plus récente d'une série de la bibliothèque est disponible (voir `seasons.rs`).
    Season,
}

/// Une notification : titre, texte et écran de l'appli à ouvrir quand on la touche (« /#requests »).
#[derive(Clone, Debug)]
pub struct Note {
    pub title: String,
    pub body: String,
    pub url: &'static str,
}

pub struct Pushes {
    file: PathBuf,
    data: Mutex<Data>,
    /// Origine acceptée en plus des services connus (essais : un faux service sur cette machine).
    extra_origin: Mutex<Option<String>>,
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build().expect("client http")
}

fn unb64(s: &str) -> Option<Vec<u8>> {
    B64.decode(s.trim().trim_end_matches('=')).ok()
}

fn expand(salt: &[u8], ikm: &[u8], info: &[u8], out: &mut [u8]) {
    Hkdf::<Sha256>::new(Some(salt), ikm).expand(info, out).expect("longueur valide");
}

/// Corps chiffré « aes128gcm » d'un message pour un appareil (RFC 8291). `sender` et `salt` sont tirés au hasard à chaque envoi ; ils sont
/// en paramètres pour que l'exemple officiel de la norme puisse être vérifié.
pub fn encrypt(p256dh: &[u8], auth: &[u8], sender: &SecretKey, salt: &[u8; 16], plain: &[u8]) -> Option<Vec<u8>> {
    let receiver = PublicKey::from_sec1_bytes(p256dh).ok()?;
    let sender_public = sender.public_key().to_encoded_point(false);
    let shared = p256::ecdh::diffie_hellman(sender.to_nonzero_scalar(), receiver.as_affine());
    let mut info = b"WebPush: info\0".to_vec();
    info.extend_from_slice(receiver.to_encoded_point(false).as_bytes());
    info.extend_from_slice(sender_public.as_bytes());
    let mut ikm = [0u8; 32];
    expand(auth, shared.raw_secret_bytes(), &info, &mut ikm);
    let (mut key, mut nonce) = ([0u8; 16], [0u8; 12]);
    expand(salt, &ikm, b"Content-Encoding: aes128gcm\0", &mut key);
    expand(salt, &ikm, b"Content-Encoding: nonce\0", &mut nonce);
    let mut record = plain.to_vec();
    record.push(2); // fin du dernier (et seul) bloc
    let sealed = Aes128Gcm::new_from_slice(&key).ok()?.encrypt(Nonce::from_slice(&nonce), record.as_slice()).ok()?;
    let mut body = salt.to_vec();
    body.extend_from_slice(&4096u32.to_be_bytes());
    body.push(sender_public.as_bytes().len() as u8);
    body.extend_from_slice(sender_public.as_bytes());
    body.extend_from_slice(&sealed);
    Some(body)
}

/// Origine d'une adresse d'un service de notification connu. Les appareils donnent cette adresse : sans ce contrôle, un invité pourrait faire
/// envoyer des requêtes par le serveur à n'importe quelle machine du réseau.
fn push_origin(endpoint: &str, extra: Option<&str>) -> Option<String> {
    let u = url::Url::parse(endpoint).ok()?;
    let origin = u.origin().ascii_serialization();
    if extra == Some(origin.as_str()) {
        return Some(origin);
    }
    let host = u.host_str()?;
    let known = host == "fcm.googleapis.com"
        || host == "android.googleapis.com"
        || [".push.services.mozilla.com", ".push.apple.com", ".notify.windows.com"].iter().any(|s| host.ends_with(s));
    (u.scheme() == "https" && u.port().is_none() && u.username().is_empty() && known).then_some(origin)
}

/// « https://ntfy.sh/mon-sujet » → (« https://ntfy.sh/ », « mon-sujet »).
fn ntfy_parts(url: &str) -> Option<(String, String)> {
    let mut u = url::Url::parse(url.trim()).ok()?;
    if u.scheme() != "http" && u.scheme() != "https" {
        return None;
    }
    let mut parts: Vec<String> = u.path_segments()?.filter(|s| !s.is_empty()).map(String::from).collect();
    let topic = parts.pop()?;
    u.set_path(&if parts.is_empty() { "/".to_string() } else { format!("/{}/", parts.join("/")) });
    u.set_query(None);
    Some((u.to_string(), topic))
}

async fn expect_ok(r: Result<reqwest::Response, reqwest::Error>) -> Result<(), String> {
    match r {
        Ok(r) if r.status().is_success() => Ok(()),
        Ok(r) => Err(format!("HTTP {}", r.status().as_u16())),
        // sans l'adresse : elle peut contenir un secret (webhook, sujet ntfy)
        Err(e) => Err(e.without_url().to_string()),
    }
}

impl Pushes {
    pub fn new(file: PathBuf) -> Self {
        let data: Data = read_json(&file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        Pushes { file, data: Mutex::new(data), extra_origin: Mutex::new(std::env::var("PUSH_TEST_ORIGIN").ok().filter(|v| !v.is_empty())) }
    }

    pub fn allow_origin(&self, origin: &str) {
        *self.extra_origin.lock().unwrap() = Some(origin.trim_end_matches('/').to_string());
    }

    fn save(&self, data: &Data) {
        if let Err(e) = write_json(&self.file, &serde_json::to_value(data).unwrap_or(Value::Null), true) {
            eprintln!("notifications : écriture impossible {e}");
        }
    }

    /// Clé de signature de cette installation (créée et enregistrée au premier besoin : la changer casserait les appareils inscrits).
    fn key(&self) -> SecretKey {
        let mut data = self.data.lock().unwrap();
        if let Some(k) = unb64(&data.vapid).and_then(|b| SecretKey::from_slice(&b).ok()) {
            return k;
        }
        let k = SecretKey::random(&mut rand::thread_rng());
        data.vapid = B64.encode(k.to_bytes());
        data.devices.clear(); // inscrits avec une autre clé : inutilisables
        self.save(&data);
        k
    }

    /// Clé publique que le navigateur demande pour s'inscrire.
    pub fn public_key(&self) -> String {
        B64.encode(self.key().public_key().to_encoded_point(false).as_bytes())
    }

    // ---- appareils

    /// Inscrit un appareil ({ endpoint, keys: { p256dh, auth } }, tel que le navigateur le donne). Un appareil n'appartient qu'au dernier
    /// compte qui l'a inscrit. Faux : inscription refusée.
    pub fn subscribe(&self, who: &str, sub: &Value) -> bool {
        let text = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
        let (endpoint, p256dh, auth) = (text(&sub["endpoint"]), text(&sub["keys"]["p256dh"]), text(&sub["keys"]["auth"]));
        let extra = self.extra_origin.lock().unwrap().clone();
        let valid = endpoint.len() <= 1000
            && push_origin(&endpoint, extra.as_deref()).is_some()
            && unb64(&p256dh).map_or(false, |b| PublicKey::from_sec1_bytes(&b).is_ok())
            && unb64(&auth).map_or(false, |b| b.len() == 16);
        if !valid {
            return false;
        }
        self.key();
        let mut data = self.data.lock().unwrap();
        data.devices.retain(|d| d.endpoint != endpoint);
        data.devices.push(Device { who: who.to_string(), endpoint, p256dh, auth, at: iso_now() });
        while data.devices.iter().filter(|d| d.who == who).count() > MAX_DEVICES {
            let i = data.devices.iter().position(|d| d.who == who).expect("au moins un");
            data.devices.remove(i);
        }
        self.save(&data);
        true
    }

    fn drop_where(&self, gone: impl Fn(&Device) -> bool) {
        let mut data = self.data.lock().unwrap();
        let n = data.devices.len();
        data.devices.retain(|d| !gone(d));
        if data.devices.len() != n {
            self.save(&data);
        }
    }

    pub fn unsubscribe(&self, who: &str, endpoint: &str) {
        self.drop_where(|d| d.who == who && d.endpoint == endpoint);
    }

    /// Compte supprimé ou mot de passe changé : ses appareils ne reçoivent plus rien.
    pub fn forget(&self, who: &str) {
        self.drop_where(|d| d.who == who);
    }

    pub fn prune(&self, guest_ids: &[String]) {
        self.drop_where(|d| d.who != OWNER && !guest_ids.contains(&d.who));
    }

    pub fn endpoints(&self, who: &str) -> Vec<String> {
        self.data.lock().unwrap().devices.iter().filter(|d| d.who == who).map(|d| d.endpoint.clone()).collect()
    }

    // ---- réglages du propriétaire

    pub fn settings(&self) -> Settings {
        self.data.lock().unwrap().settings.clone()
    }

    /// Réglages tels que la page les affiche : le jeton et le lien Discord (qui permet d'écrire dans le salon) ne sont jamais renvoyés.
    pub fn public_settings(&self) -> Value {
        let s = self.settings();
        json!({ "onRequest": s.on_request, "onDownload": s.on_download, "onFollow": s.on_follow, "onSeason": s.on_season, "haUrl": s.ha_url, "haService": s.ha_service, "haTokenSet": !s.ha_token.is_empty(), "ntfyUrl": s.ntfy_url, "discordSet": !s.discord_url.is_empty() })
    }

    /// Enregistre les champs envoyés. Jeton et lien Discord vides = gardés (« discordRemove » efface le lien) ; un jeton n'est valable que
    /// pour l'adresse à laquelle il a été saisi. Erreur : le nom du champ refusé.
    pub fn set_settings(&self, b: &Value) -> Result<(), &'static str> {
        let mut s = self.settings();
        let text = |k: &str| b[k].as_str().map(|v| v.trim().to_string());
        let web = |v: &str| v.is_empty() || url::Url::parse(v).map_or(false, |u| u.scheme() == "http" || u.scheme() == "https");
        if let Some(v) = b["onRequest"].as_bool() {
            s.on_request = v;
        }
        if let Some(v) = b["onFollow"].as_bool() {
            s.on_follow = v;
        }
        if let Some(v) = b["onSeason"].as_bool() {
            s.on_season = v;
        }
        if let Some(v) = b["onDownload"].as_bool() {
            s.on_download = v;
        }
        if let Some(v) = text("haUrl").map(|v| v.trim_end_matches('/').to_string()) {
            if !web(&v) {
                return Err("haUrl");
            }
            if v != s.ha_url {
                s.ha_token.clear();
            }
            s.ha_url = v;
        }
        if let Some(v) = text("haToken").filter(|v| !v.is_empty()) {
            s.ha_token = v;
        }
        if let Some(v) = text("haService") {
            let v = if v.is_empty() || v.contains('.') { v } else { format!("notify.{v}") };
            if !v.is_empty() && !v.split_once('.').map_or(false, |(d, n)| [d, n].iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))) {
                return Err("haService");
            }
            s.ha_service = v;
        }
        if let Some(v) = text("ntfyUrl") {
            if !v.is_empty() && ntfy_parts(&v).is_none() {
                return Err("ntfyUrl");
            }
            s.ntfy_url = v;
        }
        if let Some(v) = text("discordUrl").filter(|v| !v.is_empty()) {
            if !web(&v) {
                return Err("discordUrl");
            }
            s.discord_url = v;
        }
        if b["discordRemove"].as_bool() == Some(true) {
            s.discord_url.clear();
        }
        let mut data = self.data.lock().unwrap();
        data.settings = s;
        self.save(&data);
        Ok(())
    }

    // ---- envoi

    async fn send_device(&self, d: &Device, note: &Note) -> Result<(), String> {
        let extra = self.extra_origin.lock().unwrap().clone();
        let origin = push_origin(&d.endpoint, extra.as_deref()).ok_or("adresse refusée")?;
        let key = self.key();
        let part = |v: Value| B64.encode(v.to_string());
        let claims = json!({ "aud": origin, "exp": chrono::Utc::now().timestamp() + 12 * 3600, "sub": CONTACT });
        let signed = format!("{}.{}", part(json!({ "typ": "JWT", "alg": "ES256" })), part(claims));
        let signature: Signature = SigningKey::from(&key).sign(signed.as_bytes());
        let public = B64.encode(key.public_key().to_encoded_point(false).as_bytes());
        let mut salt = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut salt);
        let cut = |s: &str| s.chars().take(400).collect::<String>();
        let message = json!({ "title": cut(&note.title), "body": cut(&note.body), "url": note.url }).to_string();
        let body = unb64(&d.p256dh)
            .zip(unb64(&d.auth))
            .and_then(|(p, a)| encrypt(&p, &a, &SecretKey::random(&mut rand::thread_rng()), &salt, message.as_bytes()))
            .ok_or("clés de l'appareil illisibles")?;
        let r = client()
            .post(&d.endpoint)
            .header("TTL", "86400")
            .header("Urgency", "normal")
            .header("Content-Encoding", "aes128gcm")
            .header("Content-Type", "application/octet-stream")
            .header("Authorization", format!("vapid t={signed}.{}, k={public}", B64.encode(signature.to_bytes())))
            .body(body)
            .send()
            .await;
        // 404 / 410 : l'appareil s'est désinscrit (appli supprimée, autorisation retirée) → on l'oublie.
        if matches!(&r, Ok(r) if r.status().as_u16() == 404 || r.status().as_u16() == 410) {
            self.drop_where(|x| x.endpoint == d.endpoint);
        }
        expect_ok(r).await
    }

    /// Envoie aux appareils d'une personne : (réussis, raisons des échecs).
    pub async fn send_devices(&self, who: &str, note: &Note) -> (usize, Vec<String>) {
        let devices: Vec<Device> = self.data.lock().unwrap().devices.iter().filter(|d| d.who == who).cloned().collect();
        let results = futures::future::join_all(devices.iter().map(|d| self.send_device(d, note))).await;
        let ok = results.iter().filter(|r| r.is_ok()).count();
        (ok, results.into_iter().filter_map(Result::err).collect())
    }

    /// Envoie par les canaux réglés du propriétaire : (nom du canal, résultat).
    pub async fn send_channels(&self, note: &Note) -> Vec<(&'static str, Result<(), String>)> {
        let s = self.settings();
        let mut out = Vec::new();
        if !s.ha_url.is_empty() && !s.ha_token.is_empty() {
            if let Some((domain, service)) = s.ha_service.split_once('.') {
                let r = client().post(format!("{}/api/services/{domain}/{service}", s.ha_url)).bearer_auth(&s.ha_token).json(&json!({ "title": note.title, "message": note.body })).send().await;
                out.push(("Home Assistant", expect_ok(r).await));
            }
        }
        if let Some((base, topic)) = ntfy_parts(&s.ntfy_url) {
            let r = client().post(base).json(&json!({ "topic": topic, "title": note.title, "message": note.body })).send().await;
            out.push(("ntfy", expect_ok(r).await));
        }
        if !s.discord_url.is_empty() {
            // allowed_mentions vide : un titre ou un mot d'invité ne peut pas mentionner tout le salon
            let content: String = format!("**{}**\n{}", note.title, note.body).chars().take(1900).collect();
            let r = client().post(&s.discord_url).json(&json!({ "content": content, "allowed_mentions": { "parse": [] } })).send().await;
            out.push(("Discord", expect_ok(r).await));
        }
        out
    }

    /// Prévient le propriétaire (appareils + canaux), en arrière-plan, si ce genre d'événement est coché.
    pub fn owner(self: &Arc<Self>, event: Event, note: Note) {
        let s = self.settings();
        if !(match event {
            Event::Request => s.on_request,
            Event::Download => s.on_download,
            Event::Follow => s.on_follow,
            Event::Season => s.on_season,
        }) {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            let (_, errors) = me.send_devices(OWNER, &note).await;
            for e in errors {
                eprintln!("notifications : appareil du propriétaire : {e}");
            }
            for (name, r) in me.send_channels(&note).await {
                if let Err(e) = r {
                    eprintln!("notifications : {name} : {e}");
                }
            }
        });
    }

    /// Prévient un invité sur ses appareils, en arrière-plan.
    pub fn guest(self: &Arc<Self>, guest_id: &str, note: Note) {
        let (me, id) = (self.clone(), guest_id.to_string());
        tokio::spawn(async move {
            for e in me.send_devices(&id, &note).await.1 {
                eprintln!("notifications : appareil d'un invité : {e}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Exemple officiel de la RFC 8291 (section 5 et annexe A) : mêmes clés et même sel, le message chiffré doit être identique à l'octet près.
    #[test]
    fn chiffrement_identique_a_l_exemple_de_la_norme() {
        let d = |s: &str| unb64(s).unwrap();
        let sender = SecretKey::from_slice(&d("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw")).unwrap();
        let salt: [u8; 16] = d("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap();
        let body = encrypt(
            &d("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"),
            &d("BTBZMqHH6r4Tts7J_aSIgg"),
            &sender,
            &salt,
            b"When I grow up, I want to be a watermelon",
        )
        .unwrap();
        assert_eq!(
            B64.encode(body),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn seuls_les_services_de_notification_connus_sont_contactes() {
        for ok in ["https://fcm.googleapis.com/fcm/send/abc", "https://updates.push.services.mozilla.com/wpush/v2/x", "https://web.push.apple.com/QG", "https://wns2-par02p.notify.windows.com/w/?token=1"] {
            assert!(push_origin(ok, None).is_some(), "{ok}");
        }
        for no in [
            "http://fcm.googleapis.com/x", "https://10.0.0.1/x", "https://localhost/x", "https://fcm.googleapis.com.evil.example/x", "https://evil.example/fcm.googleapis.com",
            "https://fcm.googleapis.com:8443/x", "https://moi@fcm.googleapis.com/x", "https://push.apple.com.evil.example/x", "file:///etc/passwd",
        ] {
            assert!(push_origin(no, None).is_none(), "{no}");
        }
        assert!(push_origin("http://127.0.0.1:4000/a", Some("http://127.0.0.1:4000")).is_some());
    }

    #[test]
    fn adresse_ntfy() {
        assert_eq!(ntfy_parts("https://ntfy.sh/mon-sujet"), Some(("https://ntfy.sh/".into(), "mon-sujet".into())));
        assert_eq!(ntfy_parts("http://nas:8080/ntfy/films/"), Some(("http://nas:8080/ntfy/".into(), "films".into())));
        assert_eq!(ntfy_parts("https://ntfy.sh/"), None);
        assert_eq!(ntfy_parts("pas une adresse"), None);
    }
}
