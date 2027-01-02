//! Mot de passe unique pour l'interface. Trois façons de l'obtenir :
//!  - APP_PASSWORD (variable d'environnement) ;
//!  - sinon, au premier lancement, on propose simplement de choisir son mot de passe. Depuis le réseau local (adresse
//!    privée, sans proxy devant), aucun code n'est demandé. Depuis Internet ou derrière un proxy, un code d'installation
//!    affiché dans les journaux du conteneur est exigé : le premier venu ne devient pas propriétaire de l'application ;
//!  - AUTH=off pour désactiver (si un proxy d'authentification est déjà devant l'application).
//! Comptes « invités », facultatifs : le propriétaire crée un compte par personne (nom d'utilisateur + mot de passe) dans les
//! réglages. Un invité peut chercher et voir ce qui est déjà sur le serveur de médias ; tout le reste est réservé au propriétaire,
//! sauf le téléchargement, que le propriétaire accorde compte par compte. Le propriétaire choisit son nom au premier lancement (ou
//! APP_USER) ; les installations d'avant la 2.4 n'en ont pas : il laisse alors le champ vide.
//!
//! Le format de /data/auth.json (scrypt, signature HMAC des sessions) est celui de l'ancienne version Node : les mots de passe
//! et les sessions déjà ouverts restent valables.
use crate::i18n::{t, tf};
use crate::store::*;
use crate::util::*;
use hmac::{Hmac, Mac};
use rand::RngCore;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use subtle::ConstantTimeEq;

const SESSION_MS: i64 = 30 * 24 * 3600 * 1000; // « Connexion automatique » cochée : le cookie reste 30 jours sur l'appareil
const SHORT_MS: i64 = 12 * 3600 * 1000; // décochée : cookie de session (effacé à la fermeture du navigateur) et 12 h au plus côté serveur
const MAX_FAILS: usize = 5;
/// Attente après un mauvais mot de passe, la place de calcul occupée : quatre ou cinq essais par seconde au plus, tous visiteurs compris.
const FAIL_PAUSE: std::time::Duration = std::time::Duration::from_millis(300);
const LOCK_MS: i64 = 15 * 60 * 1000;
pub const MIN_LENGTH: usize = 8;
pub const MCP_TOKEN_MIN: usize = 32;
const NAME_MIN: usize = 2;
const NAME_MAX: usize = 30;
const MAX_GUESTS: usize = 50;
const OWNER: &str = "propriétaire"; // compte visé par un essai (voir `Tries`) : aucun identifiant d'invité ne s'écrit ainsi
const SETUP: &str = "installation";
const OWNER_NAME: &str = "admin"; // nom réservé : quand le propriétaire n'a pas choisi de nom, « admin » vaut un champ laissé vide
const OPEN: [&str; 4] = ["/api/auth/status", "/api/auth/setup", "/api/auth/login", "/api/auth/logout"];

type Allow = Vec<(&'static str, Regex)>;

fn allow(list: &[(&'static str, &str)]) -> Allow {
    list.iter().map(|(m, p)| (*m, Regex::new(p).unwrap())).collect()
}

// Ce qu'un invité peut appeler. Liste blanche : une route ajoutée plus tard reste fermée aux invités tant qu'on ne l'ouvre pas ici.
static GUEST_ALWAYS: LazyLock<Allow> = LazyLock::new(|| {
    allow(&[
        ("GET", r"^/api/notify$"), // ses propres appareils seulement
        ("POST", r"^/api/notify/(subscribe|unsubscribe|test)$"),
        ("GET", r"^/api/config$"), // version réduite
        ("GET", r"^/api/tmdb/"),
        ("POST", r"^/api/media/(presence|batch)$"),
        ("GET", r"^/api/media/(info|check)$"),
        ("GET", r"^/api/series/overview$"), // sans interroger l'indexeur si le téléchargement leur est fermé
        ("POST", r"^/api/requests$"),       // « faire une demande » (validée côté serveur)
        ("GET", r"^/api/requests/mine$"),   // leurs propres demandes
        ("POST", r"^/api/requests/mine/seen$"), // « vu » sur leurs propres demandes
        ("GET", r"^/api/countries$"), // les pays de LEUR calendrier
        ("POST", r"^/api/countries$"),
        ("GET", r"^/api/mylist$"),
        ("POST", r"^/api/mylist$"),
        ("DELETE", r"^/api/mylist/(movie|tv)/[0-9]{1,10}$"), // leur liste « à voir »
        ("GET", r"^/api/watchlist$"),       // LEUR watchlist Plex : la route n'emploie que leur propre jeton, jamais celui du propriétaire
        ("POST", r"^/api/watchlist$"),
        ("GET", r"^/api/plexlink$"),        // relier / délier leur compte Plex
        ("POST", r"^/api/plexlink(/check)?$"),
        ("DELETE", r"^/api/plexlink$"),
    ])
});
// Ce que le jeton MCP (assistant IA) peut appeler : le propriétaire, mais ni les réglages (clés, mots de passe), ni les comptes invités,
// ni la déconnexion. Liste blanche, comme pour les invités : une route ajoutée plus tard reste fermée tant qu'on ne l'ouvre pas ici.
static MCP_ALLOWED: LazyLock<Allow> = LazyLock::new(|| {
    allow(&[
        ("GET", r"^/api/(config|health|history|alerts|qbit/status|search|series/overview|watch|requests)$"),
        ("GET", r"^/api/tmdb/"),
        ("GET", r"^/api/media/(info|check)$"),
        ("POST", r"^/api/media/(presence|batch)$"),
        ("POST", r"^/api/download$"),
        ("POST", r"^/api/alerts/dismiss$"),
        ("POST", r"^/api/watch$"),
        ("DELETE", r"^/api/watch/[^/]{1,200}$"),
        ("POST", r"^/api/watch/(prefs|enabled|run)$"),
        ("GET", r"^/api/requests/[^/]{1,64}/check$"),
        ("POST", r"^/api/requests/[^/]{1,64}$"),
        ("DELETE", r"^/api/requests/[^/]{1,64}$"),
        ("GET", r"^/api/rangement/"),
        ("POST", r"^/api/rangement/"),
    ])
});
static GUEST_DOWNLOAD: LazyLock<Allow> = LazyLock::new(|| allow(&[("GET", r"^/api/search$"), ("POST", r"^/api/download$"), ("GET", r"^/api/qbit/status$")]));

fn allowed(list: &Allow, method: &str, path: &str) -> bool {
    list.iter().any(|(m, re)| *m == method && re.is_match(path))
}

/// Adresse du réseau local : boucle locale, réseaux privés (10/8, 172.16/12, 192.168/16), lien local, IPv6 privé.
pub fn is_private_ip(ip: &str) -> bool {
    let a = ip.trim_start_matches("::ffff:").trim_start_matches("::FFFF:").to_lowercase();
    if let Ok(v4) = a.parse::<std::net::Ipv4Addr>() {
        let o = v4.octets();
        return o[0] == 127 || o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168) || (o[0] == 169 && o[1] == 254);
    }
    if let Ok(v6) = a.parse::<std::net::Ipv6Addr>() {
        let seg = v6.segments()[0];
        return v6.is_loopback() || (seg & 0xfe00) == 0xfc00 || (seg & 0xffc0) == 0xfe80;
    }
    false
}

/// Une requête qui passe par un proxy ou un tunnel (Cloudflare, nginx, Traefik…) peut venir d'Internet même si elle arrive d'une adresse privée.
pub const PROXY_HEADERS: [&str; 7] = ["x-forwarded-for", "x-forwarded-host", "x-real-ip", "forwarded", "cf-connecting-ip", "cf-ray", "true-client-ip"];

/// Ce que l'on sait d'une requête pour les décisions d'accès.
#[derive(Clone, Debug, Default)]
pub struct Ctx {
    pub ip: String,
    pub local: bool,
    pub secure: bool,
}

fn same(a: &str, b: &str) -> bool {
    // compare des empreintes : longueur et durée constantes
    Sha256::digest(a.as_bytes()).ct_eq(&Sha256::digest(b.as_bytes())).into()
}

fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Guest {
    pub id: String,
    pub name: String,
    pub salt: String,
    pub hash: String,
    pub gen: i64,
    #[serde(default)]
    pub download: bool,
    #[serde(default)]
    pub created: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct State {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    salt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
    /// Nom du propriétaire. Absent : il se connecte sans nom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
    /// Empreinte (sel, hachage) de APP_PASSWORD au dernier démarrage : s'il a changé, les sessions ouvertes tombent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    env: Option<(String, String)>,
    #[serde(default)]
    secret: String,
    #[serde(default)]
    guests: Vec<Guest>,
    /// Sessions fermées par « Se déconnecter » (signature, échéance) : une copie du cookie ne sert plus. Effacées à leur échéance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    closed: Vec<(String, i64)>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Clone, Debug)]
pub struct Who {
    pub admin: bool,
    pub guest: Option<Guest>,
}

impl Who {
    pub fn can_download(&self) -> bool {
        self.admin || self.guest.as_ref().map(|g| g.download).unwrap_or(false)
    }
}

/// Réponse d'une route d'identification.
pub struct Reply {
    pub status: u16,
    pub body: Value,
    pub cookie: Option<String>,
}

impl Reply {
    fn ok(body: Value) -> Self {
        Reply { status: 200, body, cookie: None }
    }
    fn err(status: u16, msg: String) -> Self {
        Reply { status, body: json!({ "error": msg }), cookie: None }
    }
}

pub enum Verdict {
    Pass(Option<Who>),
    Deny(Reply),
}

pub struct Auth {
    file: PathBuf,
    env_password: Option<String>,
    /// APP_USER : nom du propriétaire imposé.
    env_user: Option<String>,
    pub disabled: bool,
    /// Jeton d'accès de l'assistant IA (variable MCP_TOKEN), 32 caractères au moins. Sans lui, le MCP est fermé.
    mcp_token: Option<String>,
    state: Mutex<State>,
    pub setup_code: String,
    fails: Mutex<HashMap<String, Tries>>, // par adresse (voir `net::attempt_key`)
    /// Deux calculs de mot de passe à la fois : chacun prend 16 Mo et un cœur.
    hashing: std::sync::Arc<tokio::sync::Semaphore>,
    /// ALLOWED_HOSTS : autres noms sous lesquels l'appli accepte d'être jointe quand elle n'a pas de mot de passe.
    hosts: Vec<String>,
}

/// Les essais d'une adresse : (compte visé, heure) de chacun, comptés AVANT de vérifier le mot de passe ; une réussite efface les siens.
#[derive(Default)]
struct Tries {
    list: Vec<(String, i64)>,
    until: i64,
}

fn hash_pw(password: &str, salt: &str) -> String {
    // scryptSync(password, salt, 64) : le sel est le texte tel quel (pas décodé), paramètres par défaut de Node (N=16384, r=8, p=1).
    let params = scrypt::Params::new(14, 8, 1, 64).expect("paramètres scrypt");
    let mut out = [0u8; 64];
    scrypt::scrypt(password.as_bytes(), salt.as_bytes(), &params, &mut out).expect("scrypt");
    hex::encode(out)
}

fn matches_hash(password: &str, salt: &str, hex_hash: &str) -> bool {
    let got = hash_pw(password, salt);
    got.as_bytes().ct_eq(hex_hash.to_lowercase().as_bytes()).into()
}

fn rand_hex(n: usize) -> String {
    let mut raw = vec![0u8; n];
    rand::thread_rng().fill_bytes(&mut raw);
    hex::encode(raw)
}

fn norm(v: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    v.nfc().collect::<String>().trim().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn name_key(v: &str) -> String {
    norm(v).to_lowercase()
}

fn new_secret(password: &str) -> (String, String) {
    let salt = rand_hex(16);
    let hash = hash_pw(password, &salt);
    (salt, hash)
}

impl Auth {
    /// Le fichier des comptes existe mais ne se lit pas (vide, tronqué, illisible) : il ne faut surtout pas démarrer. L'appli se croirait au
    /// premier lancement : le premier venu choisirait le mot de passe, et les listes des invités seraient effacées.
    pub fn check_file(file: &std::path::Path) -> Result<(), String> {
        let damaged = |why: String| tf("Le fichier des comptes {path} est abîmé ({why}). L'appli ne démarre pas, pour ne pas repartir sans mot de passe. Remettez une sauvegarde de ce fichier, ou supprimez-le pour créer un nouveau mot de passe.", &[("path", &file.display()), ("why", &why)]);
        match check_json(file) {
            Ok(None) => Ok(()),
            Ok(Some(v)) => serde_json::from_value::<State>(v).map(|_| ()).map_err(|e| damaged(e.to_string())),
            Err(e) => Err(damaged(e)),
        }
    }

    pub fn new(file: PathBuf, env_password: Option<String>, disabled: bool) -> Self {
        let mut state: State = read_json(&file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        if state.secret.is_empty() {
            state.secret = rand_hex(32);
            if !disabled {
                let _ = write_json(&file, &serde_json::to_value(&state).unwrap(), true); // lecture seule : tant pis
            }
        }
        let mcp_token = std::env::var("MCP_TOKEN").ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let mcp_token = match mcp_token {
            Some(t) if t.chars().count() < MCP_TOKEN_MIN => {
                eprintln!("{}", tf("MCP_TOKEN ignoré : {n} caractères minimum.", &[("n", &MCP_TOKEN_MIN)]));
                None
            }
            t => t,
        };
        let env_password = env_password.filter(|p| !p.is_empty());
        if !disabled {
            Self::follow_env_password(&file, &mut state, env_password.as_deref());
        }
        let hosts = std::env::var("ALLOWED_HOSTS").unwrap_or_default();
        Auth { file, env_password, env_user: std::env::var("APP_USER").ok().map(|u| norm(&u)).filter(|u| !u.is_empty()), disabled, mcp_token, state: Mutex::new(state), setup_code: rand_hex(4).to_uppercase(), fails: Mutex::new(HashMap::new()), hashing: std::sync::Arc::new(tokio::sync::Semaphore::new(2)), hosts: vec![] }.with_hosts(&hosts)
    }

    /// Le mot de passe du propriétaire a changé entre deux démarrages (APP_PASSWORD modifié, ajouté ou retiré) : tout le monde se
    /// reconnecte, comme quand on le change dans les réglages. Au premier démarrage de cette version, on note seulement le mot de passe.
    fn follow_env_password(file: &std::path::Path, state: &mut State, env: Option<&str>) {
        let changed = match (&state.env, env) {
            (Some((salt, hash)), Some(p)) if matches_hash(p, salt, hash) => return,
            (None, None) => return,
            (None, Some(_)) => state.hash.is_some(),
            _ => true,
        };
        state.env = env.map(new_secret);
        if changed {
            state.secret = rand_hex(32);
        }
        let _ = write_json(file, &serde_json::to_value(&*state).unwrap(), true); // lecture seule : tant pis
    }

    /// Noms acceptés en plus (séparés par des virgules) : pour les tests ; en service, ils viennent de ALLOWED_HOSTS.
    pub fn with_hosts(mut self, list: &str) -> Self {
        self.hosts = list.split(',').map(|h| h.trim().to_lowercase()).filter(|h| !h.is_empty()).collect();
        self
    }

    /// Sans mot de passe, l'appli ne répond que sous un nom du réseau local (voir `net::local_name`), un nom de ALLOWED_HOSTS, ou
    /// derrière un proxy déclaré (TRUST_PROXY) : sinon, une page piégée pourrait se faire passer pour elle.
    pub fn refuses_host(&self, host: &str, behind_proxy: bool) -> bool {
        self.disabled && !behind_proxy && !crate::net::local_name(host) && !self.hosts.iter().any(|h| h == host)
    }

    /// Réponse à une requête refusée pour cette raison.
    pub fn refused_host(host: &str) -> Reply {
        Reply::err(403, tf("Sans mot de passe (AUTH=off), l'appli ne répond pas sous le nom « {host} ». Ajoutez-le à la variable ALLOWED_HOSTS, ou TRUST_PROXY=1 si un proxy est devant.", &[("host", &host)]))
    }

    /// Une route qui calcule un mot de passe : deux à la fois, les autres attendent leur tour (10 s au plus). La tâche va au bout même si
    /// le visiteur raccroche : il ne gagne rien à ne pas attendre la réponse. `ip` : adresse déjà bloquée, réponse immédiate.
    pub async fn hashed(st: &std::sync::Arc<crate::state::AppState>, ip: Option<&str>, f: impl FnOnce(&Auth) -> Reply + Send + 'static) -> Reply {
        if ip.is_some_and(|ip| st.auth.locked(ip)) {
            return Self::too_many();
        }
        let Ok(Ok(place)) = tokio::time::timeout(std::time::Duration::from_secs(10), st.auth.hashing.clone().acquire_owned()).await else {
            return Reply::err(503, t("Trop de connexions en même temps : réessayez dans un instant."));
        };
        let st = st.clone();
        let work = tokio::spawn(async move {
            let r = tokio::task::spawn_blocking(move || f(&st.auth)).await.expect("tâche");
            if matches!(r.status, 401 | 403) {
                tokio::time::sleep(FAIL_PAUSE).await; // mot de passe ou code refusé
            }
            drop(place);
            r
        });
        work.await.expect("tâche")
    }

    /// Active (ou coupe) le jeton MCP : pour les tests ; en service, il vient de MCP_TOKEN.
    pub fn with_mcp_token(mut self, token: Option<&str>) -> Self {
        self.mcp_token = token.filter(|t| t.chars().count() >= MCP_TOKEN_MIN).map(String::from);
        self
    }

    pub fn mcp_enabled(&self) -> bool {
        self.mcp_token.is_some()
    }

    /// Nom imposé au propriétaire : pour les tests ; en service, il vient de APP_USER.
    pub fn with_user(mut self, name: Option<&str>) -> Self {
        self.env_user = name.map(norm).filter(|u| !u.is_empty());
        self
    }

    /// Nom du propriétaire, s'il en a un.
    pub fn owner(&self) -> Option<String> {
        self.env_user.clone().or_else(|| self.state.lock().unwrap().owner.clone())
    }

    fn is_owner(&self, name: &str) -> bool {
        match self.owner() {
            Some(o) => name_key(&o) == name_key(name),
            None => name.is_empty() || name_key(name) == OWNER_NAME,
        }
    }

    /// Nom demandé par le propriétaire (premier lancement ou réglages) : vide = sans nom.
    fn owner_name(&self, body: &Value) -> Result<Option<String>, Reply> {
        let name = body["user"].as_str().map(norm).unwrap_or_default();
        if name.is_empty() {
            return Ok(None);
        }
        if js_len(&name) < NAME_MIN || js_len(&name) > NAME_MAX {
            return Err(Reply::err(400, tf("Le nom doit faire entre {min} et {max} caractères.", &[("min", &NAME_MIN), ("max", &NAME_MAX)])));
        }
        if self.find_guest(&name).is_some() {
            return Err(Reply::err(400, t("Ce nom est déjà pris.")));
        }
        Ok(Some(name))
    }

    pub fn is_set_up(&self) -> bool {
        self.env_password.is_some() || self.state.lock().unwrap().hash.is_some()
    }

    pub fn fixed_password(&self) -> bool {
        self.env_password.is_some()
    }

    pub fn guest_ids(&self) -> Vec<String> {
        self.state.lock().unwrap().guests.iter().map(|g| g.id.clone()).collect()
    }

    fn save(&self, st: &State) -> std::io::Result<()> {
        write_json(&self.file, &serde_json::to_value(st).unwrap(), true)
    }

    fn password_ok(&self, password: &str) -> bool {
        if let Some(env) = &self.env_password {
            return same(password, env);
        }
        let (salt, hash) = {
            let st = self.state.lock().unwrap();
            (st.salt.clone(), st.hash.clone())
        };
        match (salt, hash) {
            (Some(s), Some(h)) => matches_hash(password, &s, &h),
            _ => false,
        }
    }

    // ---- sessions

    fn sign(&self, payload: &str) -> String {
        let secret = self.state.lock().unwrap().secret.clone();
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes()).expect("clé HMAC");
        mac.update(payload.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    fn mac_ok(&self, payload: &str, mac: &str) -> bool {
        let good = self.sign(payload);
        mac.len() == good.len() && bool::from(mac.as_bytes().ct_eq(good.as_bytes()))
    }

    /// Session propriétaire : « échéance.signature » ; session invité : « échéance.id.version.signature » (la version d'un compte
    /// change avec son mot de passe, et un compte supprimé n'existe plus : ses sessions tombent).
    fn token(&self, guest: Option<&Guest>, ms: i64) -> String {
        let exp = (now_ms() + ms).to_string();
        match guest {
            None => format!("{exp}.{}", self.sign(&exp)),
            Some(g) => {
                let p = format!("{exp}.{}.{}", g.id, g.gen);
                format!("{p}.{}", self.sign(&p))
            }
        }
    }

    fn who_of_token(&self, tok: &str) -> Option<Who> {
        let parts: Vec<&str> = tok.split('.').collect();
        let exp = js_number(parts[0]);
        if exp.is_nan() || exp < now_ms() as f64 {
            return None;
        }
        if self.state.lock().unwrap().closed.iter().any(|(mac, _)| Some(&mac.as_str()) == parts.last()) {
            return None;
        }
        if parts.len() == 2 {
            return (!parts[1].is_empty() && self.mac_ok(parts[0], parts[1])).then(|| Who { admin: true, guest: None });
        }
        if parts.len() == 4 && !parts[3].is_empty() {
            let g = self.state.lock().unwrap().guests.iter().find(|g| g.id == parts[1]).cloned()?;
            if g.gen.to_string() != parts[2] {
                return None;
            }
            return self.mac_ok(&parts[..3].join("."), parts[3]).then(|| Who { admin: false, guest: Some(g) });
        }
        None
    }

    /// Cookie « session » de la requête.
    pub fn who(&self, cookie_header: &str) -> Option<Who> {
        if self.disabled {
            return Some(Who { admin: true, guest: None });
        }
        if !self.is_set_up() {
            return None;
        }
        let tok = cookie_value(cookie_header)?;
        self.who_of_token(&tok)
    }

    fn cookie(&self, ctx: &Ctx, guest: Option<&Guest>, remember: bool) -> String {
        // remember = false : cookie sans date de fin (le navigateur l'oublie en se fermant) et valable 12 h seulement côté serveur.
        let age = if remember { format!("; Max-Age={}", SESSION_MS / 1000) } else { String::new() };
        format!("session={}; HttpOnly; SameSite=Lax; Path=/{age}{}", self.token(guest, if remember { SESSION_MS } else { SHORT_MS }), if ctx.secure { "; Secure" } else { "" })
    }

    fn locked(&self, ip: &str) -> bool {
        self.fails.lock().unwrap().get(&crate::net::attempt_key(ip)).is_some_and(|f| f.until > now_ms())
    }

    /// Un essai commence : compté tout de suite, pour que des essais envoyés ensemble ne passent pas tous avant le premier refus.
    /// Faux : cette adresse est bloquée.
    fn attempt(&self, ip: &str, account: &str) -> bool {
        let now = now_ms();
        let mut fails = self.fails.lock().unwrap();
        if fails.len() >= 1000 {
            fails.retain(|_, f| f.until > now || f.list.iter().any(|x| x.1 > now - LOCK_MS)); // adresses oubliées
        }
        let f = fails.entry(crate::net::attempt_key(ip)).or_default();
        if f.until > now {
            return false;
        }
        f.list.retain(|x| x.1 > now - LOCK_MS);
        f.list.push((account.to_string(), now));
        if f.list.len() >= MAX_FAILS {
            f.until = now + LOCK_MS;
        }
        true
    }

    /// Le mot de passe de ce compte était bon : ses essais ne comptent plus. Ceux qui visaient un autre compte restent (un invité qui
    /// se connecte entre deux ne remet pas à zéro ses essais sur le compte du propriétaire).
    fn passed(&self, ip: &str, account: &str) {
        let mut fails = self.fails.lock().unwrap();
        let key = crate::net::attempt_key(ip);
        let Some(f) = fails.get_mut(&key) else { return };
        f.list.retain(|x| x.0 != account);
        if f.list.len() < MAX_FAILS {
            f.until = 0;
        }
        if f.list.is_empty() {
            fails.remove(&key);
        }
    }

    fn too_many() -> Reply {
        Reply::err(429, t("Trop d'essais : réessayez dans 15 minutes."))
    }

    fn denied(msg: String) -> Reply {
        Reply { status: 403, body: json!({ "error": msg, "access": true }), cookie: None }
    }

    /// Bloque tout /api sauf l'identification elle-même ; un invité n'accède qu'à la liste blanche ci-dessus.
    /// `authorization` : en-tête Authorization de la requête (« Bearer <jeton> » pour l'assistant IA).
    pub fn guard(&self, method: &str, path: &str, cookie_header: &str, authorization: &str) -> Verdict {
        if self.disabled {
            return Verdict::Pass(Some(Who { admin: true, guest: None }));
        }
        if OPEN.contains(&path) || !path.starts_with("/api/") {
            return Verdict::Pass(None);
        }
        if let (Some(tok), Some(sent)) = (&self.mcp_token, authorization.strip_prefix("Bearer ")) {
            if same(sent.trim(), tok) {
                return if allowed(&MCP_ALLOWED, method, path) { Verdict::Pass(Some(Who { admin: true, guest: None })) } else { Verdict::Deny(Self::denied(t("Ce jeton n'ouvre pas cette route."))) };
            }
        }
        let Some(w) = self.who(cookie_header) else {
            return Verdict::Deny(Reply { status: 401, body: json!({ "error": t("Connexion requise"), "setup": !self.is_set_up() }), cookie: None });
        };
        if w.admin || allowed(&GUEST_ALWAYS, method, path) {
            return Verdict::Pass(Some(w));
        }
        if allowed(&GUEST_DOWNLOAD, method, path) {
            return if w.can_download() { Verdict::Pass(Some(w)) } else { Verdict::Deny(Self::denied(t("Le téléchargement n'est pas autorisé pour ce compte."))) };
        }
        Verdict::Deny(Self::denied(t("Réservé au propriétaire de l'application.")))
    }

    // ---- routes publiques

    pub fn status(&self, w: &Option<Who>, ctx: &Ctx) -> Value {
        json!({
            "disabled": self.disabled, "setup": !self.disabled && !self.is_set_up(), "needCode": !ctx.local,
            "authed": w.is_some(), "role": w.as_ref().map(|w| if w.admin { "admin" } else { "guest" }),
            "user": w.as_ref().and_then(|w| w.guest.as_ref()).map(|g| g.name.clone()),
            "canDownload": w.as_ref().map(|w| w.can_download()).unwrap_or(false),
            // « guests » : l'écran de connexion demande un nom (il y a des invités, ou le propriétaire a un nom)
            "guests": self.owner().is_some() || !self.state.lock().unwrap().guests.is_empty(), "named": self.owner().is_some(),
            "owner": if w.as_ref().map_or(false, |w| w.admin) { self.owner() } else { None },
            "fixedPassword": self.env_password.is_some(), "fixedUser": self.env_user.is_some()
        })
    }

    pub fn setup(&self, body: &Value, ctx: &Ctx) -> Reply {
        if self.disabled || self.is_set_up() {
            return Reply::err(409, t("Le mot de passe est déjà défini."));
        }
        let code = body["code"].as_str().unwrap_or("").trim().to_uppercase();
        if !ctx.local {
            if !self.attempt(&ctx.ip, SETUP) {
                return Self::too_many();
            }
            if !same(&code, &self.setup_code) {
                return Reply::err(403, t("Code d'installation incorrect (voir les journaux du conteneur)."));
            }
            self.passed(&ctx.ip, SETUP);
        }
        let Some(password) = body["password"].as_str().filter(|p| js_len(p) >= MIN_LENGTH) else {
            return Reply::err(400, tf("Mot de passe trop court ({n} caractères minimum).", &[("n", &MIN_LENGTH)]));
        };
        let owner = match self.owner_name(body) {
            Ok(o) => o,
            Err(r) => return r,
        };
        let (salt, hash) = new_secret(password);
        {
            let mut st = self.state.lock().unwrap();
            if st.hash.is_some() {
                return Reply::err(409, t("Le mot de passe est déjà défini.")); // deux installations en même temps : la première gagne
            }
            st.salt = Some(salt);
            st.hash = Some(hash);
            st.owner = owner;
            st.secret = rand_hex(32);
            if let Err(e) = self.save(&st) {
                return Reply::err(500, tf("Écriture impossible : {msg}", &[("msg", &e)]));
            }
        }
        Reply { status: 200, body: json!({ "ok": true }), cookie: Some(self.cookie(ctx, None, true)) }
    }

    /// Le nom du propriétaire (ou, s'il n'en a pas, champ vide ou « admin ») : propriétaire. Un autre nom : le compte invité de ce nom.
    pub fn login(&self, body: &Value, ctx: &Ctx) -> Reply {
        if self.disabled {
            return Reply::ok(json!({ "ok": true }));
        }
        if !self.is_set_up() {
            return Reply::err(409, t("Aucun mot de passe défini."));
        }
        let name = body["user"].as_str().map(norm).unwrap_or_default();
        let remember = body.get("remember").and_then(|v| v.as_bool()) != Some(false); // « Connexion automatique » : activée sauf demande contraire
        let owner = self.is_owner(&name);
        let guest = if owner { None } else { self.find_guest(&name) };
        let account = if owner { OWNER } else { guest.as_ref().map_or("?", |g| g.id.as_str()) };
        if !self.attempt(&ctx.ip, account) {
            return Self::too_many();
        }
        let ok = body["password"].as_str().is_some_and(|password| match &guest {
            _ if owner => self.password_ok(password),
            Some(g) => matches_hash(password, &g.salt, &g.hash),
            // nom inconnu : on calcule quand même un hachage, pour ne pas révéler quels noms existent par le temps de réponse
            None => {
                let _ = hash_pw(password, "0123456789abcdef0123456789abcdef");
                false
            }
        });
        if !ok {
            return Reply::err(401, if name.is_empty() && self.owner().is_none() { t("Mot de passe incorrect.") } else { t("Identifiant ou mot de passe incorrect.") });
        }
        self.passed(&ctx.ip, account);
        Reply { status: 200, body: json!({ "ok": true, "role": if guest.is_some() { "guest" } else { "admin" } }), cookie: Some(self.cookie(ctx, guest.as_ref(), remember)) }
    }

    /// Efface le cookie, et ferme cette session pour de bon (les autres appareils restent connectés).
    pub fn logout(&self, cookie_header: &str) -> Reply {
        if let Some(tok) = cookie_value(cookie_header).filter(|t| !self.disabled && self.who_of_token(t).is_some()) {
            let now = now_ms();
            let mut st = self.state.lock().unwrap();
            st.closed.retain(|(_, exp)| *exp > now);
            if let (Some((exp, _)), Some((_, mac))) = (tok.split_once('.'), tok.rsplit_once('.')) {
                st.closed.push((mac.to_string(), exp.parse().unwrap_or(now + SESSION_MS)));
            }
            let _ = self.save(&st); // disque plein ou lecture seule : fermée au moins jusqu'au redémarrage
        }
        Reply { status: 200, body: json!({ "ok": true }), cookie: Some("session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0".to_string()) }
    }

    fn find_guest(&self, name: &str) -> Option<Guest> {
        let key = name_key(name);
        self.state.lock().unwrap().guests.iter().find(|g| name_key(&g.name) == key).cloned()
    }

    // ---- routes réservées au propriétaire (le contrôle d'accès est fait par `guard`)

    /// Le mot de passe actuel, redemandé avant un changement.
    fn check_current(&self, body: &Value, ctx: &Ctx) -> Result<(), Reply> {
        if !self.attempt(&ctx.ip, OWNER) {
            return Err(Self::too_many());
        }
        if !body["current"].as_str().is_some_and(|c| self.password_ok(c)) {
            return Err(Reply::err(403, t("Mot de passe actuel incorrect.")));
        }
        self.passed(&ctx.ip, OWNER);
        Ok(())
    }

    pub fn change_password(&self, body: &Value, ctx: &Ctx) -> Reply {
        if self.env_password.is_some() {
            return Reply::err(400, t("Le mot de passe est fixé par APP_PASSWORD."));
        }
        if let Err(r) = self.check_current(body, ctx) {
            return r;
        }
        let Some(password) = body["password"].as_str().filter(|p| js_len(p) >= MIN_LENGTH) else {
            return Reply::err(400, tf("Mot de passe trop court ({n} caractères minimum).", &[("n", &MIN_LENGTH)]));
        };
        if self.any_guest_has(password) {
            return Reply::err(400, t("Ce mot de passe est déjà celui d'un invité : choisissez-en un autre."));
        }
        let (salt, hash) = new_secret(password);
        {
            let mut st = self.state.lock().unwrap();
            st.salt = Some(salt);
            st.hash = Some(hash);
            st.secret = rand_hex(32); // déconnecte les autres appareils (invités compris)
            if let Err(e) = self.save(&st) {
                return Reply::err(500, tf("Écriture impossible : {msg}", &[("msg", &e)]));
            }
        }
        Reply { status: 200, body: json!({ "ok": true }), cookie: Some(self.cookie(ctx, None, true)) }
    }

    /// Nouveau nom du propriétaire (son mot de passe actuel est demandé). Les sessions ouvertes restent valables.
    pub fn change_owner(&self, body: &Value, ctx: &Ctx) -> Reply {
        if self.env_user.is_some() {
            return Reply::err(400, t("Le nom est fixé par APP_USER."));
        }
        if let Err(r) = self.check_current(body, ctx) {
            return r;
        }
        let owner = match self.owner_name(body) {
            Ok(o) => o,
            Err(r) => return r,
        };
        let mut st = self.state.lock().unwrap();
        let before = std::mem::replace(&mut st.owner, owner.clone());
        if let Err(e) = self.save(&st) {
            st.owner = before;
            return Reply::err(500, tf("Écriture impossible : {msg}", &[("msg", &e)]));
        }
        Reply::ok(json!({ "ok": true, "owner": owner }))
    }

    fn any_guest_has(&self, password: &str) -> bool {
        let guests = self.state.lock().unwrap().guests.clone();
        guests.iter().any(|g| matches_hash(password, &g.salt, &g.hash))
    }

    fn guest_list(guests: &[Guest]) -> Value {
        Value::Array(guests.iter().map(|g| json!({ "id": g.id, "name": g.name, "download": g.download, "created": g.created })).collect())
    }

    pub fn guests(&self) -> Reply {
        Reply::ok(json!({ "guests": Self::guest_list(&self.state.lock().unwrap().guests) }))
    }

    fn check_password(&self, password: Option<&Value>) -> Result<String, Reply> {
        let Some(p) = password.and_then(|p| p.as_str()).filter(|p| js_len(p) >= MIN_LENGTH) else {
            return Err(Reply::err(400, tf("Mot de passe trop court ({n} caractères minimum).", &[("n", &MIN_LENGTH)])));
        };
        if self.password_ok(p) {
            return Err(Reply::err(400, t("Le mot de passe d'un invité doit être différent du vôtre.")));
        }
        Ok(p.to_string())
    }

    /// Enregistre ; en cas d'échec, remet la liste des invités comme elle était.
    fn persist(&self, st: &mut State, before: Vec<Guest>) -> Result<(), Reply> {
        match self.save(st) {
            Ok(()) => Ok(()),
            Err(e) => {
                st.guests = before;
                Err(Reply::err(500, tf("Écriture impossible : {msg}", &[("msg", &e)])))
            }
        }
    }

    pub fn guest_add(&self, body: &Value) -> Reply {
        if self.disabled {
            return Reply::err(400, t("Sans mot de passe (AUTH=off), il n'y a pas d'invités."));
        }
        let name = body["name"].as_str().map(norm).unwrap_or_default();
        if js_len(&name) < NAME_MIN || js_len(&name) > NAME_MAX {
            return Reply::err(400, tf("Le nom doit faire entre {min} et {max} caractères.", &[("min", &NAME_MIN), ("max", &NAME_MAX)]));
        }
        if name_key(&name) == OWNER_NAME || self.is_owner(&name) || self.find_guest(&name).is_some() {
            return Reply::err(400, t("Ce nom est déjà pris."));
        }
        if self.state.lock().unwrap().guests.len() >= MAX_GUESTS {
            return Reply::err(400, tf("Trop d'invités ({n} maximum).", &[("n", &MAX_GUESTS)]));
        }
        let password = match self.check_password(body.get("password")) {
            Ok(p) => p,
            Err(r) => return r,
        };
        let (salt, hash) = new_secret(&password);
        let mut st = self.state.lock().unwrap();
        let before = st.guests.clone();
        st.guests.push(Guest { id: rand_hex(6), name, salt, hash, gen: 1, download: body.get("download").and_then(|d| d.as_bool()) == Some(true), created: iso_now()[..10].to_string() });
        match self.persist(&mut st, before) {
            Ok(()) => Reply::ok(json!({ "ok": true, "guests": Self::guest_list(&st.guests) })),
            Err(r) => r,
        }
    }

    /// Droit de télécharger et/ou nouveau mot de passe (qui déconnecte cet invité).
    pub fn guest_patch(&self, id: &str, body: &Value) -> Reply {
        if !self.state.lock().unwrap().guests.iter().any(|g| g.id == id) {
            return Reply::err(404, t("Introuvable"));
        }
        let new_pw = match body.get("password") {
            Some(p) => match self.check_password(Some(p)) {
                Ok(p) => Some(new_secret(&p)),
                Err(r) => return r,
            },
            None => None,
        };
        let mut st = self.state.lock().unwrap();
        let before = st.guests.clone();
        let Some(g) = st.guests.iter_mut().find(|g| g.id == id) else { return Reply::err(404, t("Introuvable")) };
        if let Some(d) = body.get("download").and_then(|d| d.as_bool()) {
            g.download = d;
        }
        if let Some((salt, hash)) = new_pw {
            g.salt = salt;
            g.hash = hash;
            g.gen += 1;
        }
        match self.persist(&mut st, before) {
            Ok(()) => Reply::ok(json!({ "ok": true, "guests": Self::guest_list(&st.guests) })),
            Err(r) => r,
        }
    }

    /// (réponse, vrai si l'invité a bien été supprimé)
    pub fn guest_delete(&self, id: &str) -> (Reply, bool) {
        let mut st = self.state.lock().unwrap();
        if !st.guests.iter().any(|g| g.id == id) {
            return (Reply::err(404, t("Introuvable")), false);
        }
        let before = st.guests.clone();
        st.guests.retain(|g| g.id != id);
        match self.persist(&mut st, before) {
            Ok(()) => (Reply::ok(json!({ "ok": true, "guests": Self::guest_list(&st.guests) })), true),
            Err(r) => (r, false),
        }
    }
}

/// Valeur du cookie « session » (décodée), s'il y en a un.
pub fn cookie_value(header: &str) -> Option<String> {
    for part in header.split(';') {
        let part = part.trim_start();
        if let Some(v) = part.strip_prefix("session=") {
            if v.is_empty() {
                return None;
            }
            return percent_encoding::percent_decode_str(v).decode_utf8().ok().map(|s| s.into_owned());
        }
    }
    None
}
