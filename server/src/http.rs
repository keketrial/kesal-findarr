//! Client HTTP commun. Les erreurs imitent celles d'axios (code `ECONNREFUSED`…, statut, message) :
//! les messages affichés dans l'interface et la détection « injoignable » s'appuient dessus.
use reqwest::header::HeaderMap;
use serde_json::Value;
use std::error::Error as StdError;
use std::fmt;
use std::sync::LazyLock;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct AppError {
    pub msg: String,
    pub status: Option<u16>,
    /// ECONNREFUSED, ENOTFOUND, ETIMEDOUT, ECONNABORTED, EHOSTUNREACH
    pub code: Option<&'static str>,
    pub retry_after: Option<f64>,
    /// Code d'erreur renvoyé par un indexeur Torznab (<error code="…"/>).
    pub torznab: Option<i64>,
}

impl AppError {
    pub fn new(msg: impl Into<String>) -> Self {
        AppError { msg: msg.into(), ..Default::default() }
    }
    pub fn is_auth(&self) -> bool {
        matches!(self.status, Some(401) | Some(403))
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}
impl StdError for AppError {}

pub type Res<T> = Result<T, AppError>;

pub struct Resp {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> Res<Value> {
        serde_json::from_slice(&self.body).map_err(|e| AppError::new(format!("réponse illisible : {e}")))
    }
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers.get(name).and_then(|v| v.to_str().ok()).map(|s| s.to_string())
    }
}

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent(concat!("kesal-findarr/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("client HTTP")
});

pub fn client() -> &'static reqwest::Client {
    &CLIENT
}

fn chain_text(e: &reqwest::Error) -> String {
    let mut out = e.to_string();
    let mut cur: Option<&(dyn StdError + 'static)> = e.source();
    while let Some(c) = cur {
        out.push_str(" | ");
        out.push_str(&c.to_string());
        cur = c.source();
    }
    out
}

fn io_kind(e: &reqwest::Error) -> Option<std::io::ErrorKind> {
    let mut cur: Option<&(dyn StdError + 'static)> = e.source();
    while let Some(c) = cur {
        if let Some(io) = c.downcast_ref::<std::io::Error>() {
            return Some(io.kind());
        }
        cur = c.source();
    }
    None
}

fn net_error(e: reqwest::Error, timeout_ms: u64) -> AppError {
    let host = e.url().and_then(|u| u.host_str().map(|h| h.to_string())).unwrap_or_default();
    let port = e.url().and_then(|u| u.port_or_known_default()).map(|p| p.to_string()).unwrap_or_default();
    let target = if port.is_empty() { host.clone() } else { format!("{host}:{port}") };
    if e.is_timeout() {
        return AppError { msg: format!("timeout of {timeout_ms}ms exceeded"), code: Some("ECONNABORTED"), ..Default::default() };
    }
    let text = chain_text(&e).to_lowercase();
    let kind = io_kind(&e);
    if kind == Some(std::io::ErrorKind::ConnectionRefused) || text.contains("connection refused") {
        return AppError { msg: format!("connect ECONNREFUSED {target}"), code: Some("ECONNREFUSED"), ..Default::default() };
    }
    if text.contains("dns error") || text.contains("failed to lookup") || text.contains("name or service not known") || text.contains("no address associated") {
        return AppError { msg: format!("getaddrinfo ENOTFOUND {host}"), code: Some("ENOTFOUND"), ..Default::default() };
    }
    if text.contains("no route to host") || text.contains("network is unreachable") || text.contains("host is unreachable") {
        return AppError { msg: format!("connect EHOSTUNREACH {target}"), code: Some("EHOSTUNREACH"), ..Default::default() };
    }
    if kind == Some(std::io::ErrorKind::TimedOut) {
        return AppError { msg: format!("connect ETIMEDOUT {target}"), code: Some("ETIMEDOUT"), ..Default::default() };
    }
    // sans l'adresse : elle contient la clé de l'indexeur ou de TMDB, et ce message s'affiche à l'écran
    AppError::new(e.without_url().to_string())
}

/// Envoie la requête. Comme axios : un statut hors 2xx est une erreur (« Request failed with status code N »).
pub async fn send(rb: reqwest::RequestBuilder, timeout_ms: u64) -> Res<Resp> {
    let resp = rb.timeout(Duration::from_millis(timeout_ms)).send().await.map_err(|e| net_error(e, timeout_ms))?;
    let status = resp.status().as_u16();
    let headers = resp.headers().clone();
    let body = resp.bytes().await.map_err(|e| net_error(e, timeout_ms))?.to_vec();
    if !(200..300).contains(&status) {
        let retry_after = headers.get("retry-after").and_then(|v| v.to_str().ok()).and_then(|s| s.trim().parse::<f64>().ok());
        return Err(AppError { msg: format!("Request failed with status code {status}"), status: Some(status), retry_after, ..Default::default() });
    }
    Ok(Resp { status, headers, body })
}

/// Comme `send`, mais sans transformer un statut hors 2xx en erreur (le client veut lire la réponse : 409 de Transmission, 401…).
/// Seules les pannes réseau sont des erreurs.
pub async fn send_any(rb: reqwest::RequestBuilder, timeout_ms: u64) -> Res<Resp> {
    let resp = rb.timeout(Duration::from_millis(timeout_ms)).send().await.map_err(|e| net_error(e, timeout_ms))?;
    let status = resp.status().as_u16();
    let headers = resp.headers().clone();
    let body = resp.bytes().await.map_err(|e| net_error(e, timeout_ms))?.to_vec();
    Ok(Resp { status, headers, body })
}

/// Adresses injoignables : refus de connexion, nom inconnu, délai, hôte inaccessible.
pub fn is_unreachable(e: &AppError) -> bool {
    matches!(e.code, Some("ECONNREFUSED") | Some("ENOTFOUND") | Some("ETIMEDOUT") | Some("ECONNABORTED") | Some("EHOSTUNREACH"))
        || e.msg.contains("ECONNREFUSED")
        || e.msg.contains("ENOTFOUND")
}
