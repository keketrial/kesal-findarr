//! Outils communs aux tests : le vrai serveur sur un port libre, avec des fichiers jetables, et de faux services (TMDB, Plex, indexeur, qBittorrent).
#![allow(dead_code)]
use axum::Router;
use kesal_findarr::{auth::Auth, net::Trust, state::AppState};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

pub const FROM_INTERNET: (&str, &str) = ("X-Forwarded-For", "203.0.113.7");

#[derive(Default)]
pub struct Opts {
    pub env_password: Option<String>,
    pub disabled: bool,
    pub trust: Option<Trust>,
    pub dir: Option<PathBuf>,
    pub config: Option<Value>,
    /// Monte aussi le rangement (réglages dans `<dossier>/rangement`).
    pub rangement: bool,
    /// Jeton d'accès de l'assistant IA (MCP), 32 caractères au moins.
    pub mcp_token: Option<String>,
}

pub struct Server {
    pub base: String,
    pub state: Arc<AppState>,
    pub dir: PathBuf,
    _tmp: Option<tempfile::TempDir>,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

pub struct R {
    pub status: u16,
    pub json: Value,
    pub cookie: String,
    pub raw_cookie: String,
}

pub async fn serve(app: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await.ok();
    });
    (format!("http://{addr}"), handle)
}

/// Un faux service HTTP : à garder en vie pendant le test.
pub struct Fake {
    pub base: String,
    handle: tokio::task::JoinHandle<()>,
}
impl Drop for Fake {
    fn drop(&mut self) {
        self.handle.abort();
    }
}
pub async fn fake(app: Router) -> Fake {
    let (base, handle) = serve(app).await;
    Fake { base, handle }
}

pub async fn start(o: Opts) -> Server {
    let (dir, tmp) = match o.dir {
        Some(d) => (d, None),
        None => {
            let t = tempfile::tempdir().unwrap();
            (t.path().to_path_buf(), Some(t))
        }
    };
    let mut config = o.config.unwrap_or_else(|| json!({}));
    if config.get("lang").is_none() {
        config["lang"] = json!("fr"); // les messages attendus par les tests sont en français (le programme démarre en anglais sans réglage)
    }
    let auth = Auth::new(dir.join("auth.json"), o.env_password, o.disabled).with_mcp_token(o.mcp_token.as_deref());
    std::fs::write(dir.join("index.html"), "<html>ok</html>").ok();
    let state = AppState::new(config, dir.join("config.json"), &dir, auth, o.trust.unwrap_or(Trust::None), Some(dir.clone()));
    if o.rangement {
        let rdir = dir.join("rangement");
        let rg = kesal_findarr::rangement::api::build(rdir.join("config.toml"), rdir).await.unwrap();
        kesal_findarr::rangement::reprendre(&state, &rg).await;
        let _ = state.rangement.set(rg);
    }
    let app = kesal_findarr::routes::router(state.clone());
    let (base, handle) = serve(app).await;
    Server { base, state, dir, _tmp: tmp, handle }
}

impl Server {
    pub fn code(&self) -> String {
        self.state.auth.setup_code.clone()
    }

    pub async fn send(&self, method: &str, path: &str, body: Option<Value>, cookie: Option<&str>, headers: &[(&str, &str)]) -> R {
        let client = reqwest::Client::new();
        let mut rb = client.request(method.parse().unwrap(), format!("{}{}", self.base, path)).header("Content-Type", "application/json");
        if let Some(c) = cookie.filter(|c| !c.is_empty()) {
            rb = rb.header("Cookie", c);
        }
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        if let Some(b) = body {
            rb = rb.body(b.to_string());
        }
        let r = rb.send().await.unwrap();
        let status = r.status().as_u16();
        let raw_cookie = r.headers().get("set-cookie").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let cookie = raw_cookie.split(';').next().unwrap_or("").to_string();
        let text = r.text().await.unwrap_or_default();
        R { status, json: serde_json::from_str(&text).unwrap_or(json!({})), cookie, raw_cookie }
    }

    pub async fn get(&self, path: &str) -> R {
        self.send("GET", path, None, None, &[]).await
    }
    pub async fn get_as(&self, path: &str, cookie: &str) -> R {
        self.send("GET", path, None, Some(cookie), &[]).await
    }
    pub async fn post(&self, path: &str, body: Value) -> R {
        self.send("POST", path, Some(body), None, &[]).await
    }
    pub async fn post_as(&self, path: &str, body: Value, cookie: &str) -> R {
        self.send("POST", path, Some(body), Some(cookie), &[]).await
    }
    pub async fn call(&self, method: &str, path: &str, body: Option<Value>, cookie: &str) -> R {
        self.send(method, path, body, Some(cookie), &[]).await
    }
    pub async fn login(&self, user: &str, password: &str) -> R {
        self.post("/api/auth/login", json!({ "user": user, "password": password })).await
    }
    /// Installe le propriétaire (mot de passe `motdepasse1`) et renvoie son cookie.
    pub async fn owner(&self) -> String {
        let r = self.send("POST", "/api/auth/setup", Some(json!({ "code": self.code(), "password": "motdepasse1" })), None, &[FROM_INTERNET]).await;
        assert_eq!(r.status, 200, "installation du propriétaire");
        r.cookie
    }
}

// ── Doublures du monde extérieur pour le suivi et les alertes ───────────────────────────────────────────────
use async_trait::async_trait;
use kesal_findarr::http::{AppError, Res};
use kesal_findarr::matching::Query;
use kesal_findarr::qbit::Added;
use kesal_findarr::tmdb::{Season, TvDetails};
use kesal_findarr::torznab::{Feed, FeedItem, Release};
use kesal_findarr::watch::Deps;
use serde_json::Map;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

#[derive(Default)]
pub struct World {
    pub movie: Vec<Release>,
    pub series: Vec<Release>,
    pub feed: Vec<FeedItem>,
    pub aired: i64,
    pub upcoming: bool,
    pub on_plex: Vec<i64>,
    pub present: bool,
    pub tv: HashMap<String, TvDetails>,
    pub fail: HashSet<String>,
    pub calls: Vec<String>,
    pub taken: Vec<String>,
    pub history: Vec<Value>,
    /// Avancement des torrents chez le client (None : injoignable).
    pub progress: Option<HashMap<String, f64>>,
    pub stuck: Vec<String>,
    pub offered: Vec<String>,
    /// Lenteur de l'indexeur et du client (ms) : laisse le temps d'agir pendant une vérification.
    pub slow: u64,
}

pub struct Mock(pub Mutex<World>);

impl Mock {
    pub fn new() -> std::sync::Arc<Mock> {
        std::env::set_var("ASK_PAUSE_MS", "0");
        kesal_findarr::i18n::set_lang("fr");
        std::sync::Arc::new(Mock(Mutex::new(World { upcoming: true, ..Default::default() })))
    }
    pub fn w(&self) -> std::sync::MutexGuard<'_, World> {
        self.0.lock().unwrap()
    }
    async fn drag(&self) {
        let ms = self.w().slow;
        if ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        }
    }
}

pub fn rel(name: &str) -> Release {
    Release { id: name.to_string(), name: name.to_string(), size: 0.0, seeders: 1.0, tmdbid: String::new() }
}

#[async_trait]
impl Deps for Mock {
    fn site(&self) -> String {
        "Test".into()
    }
    async fn latest(&self, _since: i64) -> Res<Feed> {
        let mut w = self.w();
        w.calls.push("flux".into());
        Ok(Feed { items: std::mem::take(&mut w.feed), complete: true })
    }
    async fn search_movie(&self, _id: &str, _title: &str) -> Res<Vec<Release>> {
        let mut w = self.w();
        w.calls.push("film".into());
        Ok(w.movie.clone())
    }
    async fn list_series(&self, _id: &str) -> Res<Vec<Release>> {
        self.drag().await;
        let mut w = self.w();
        w.calls.push("série".into());
        Ok(w.series.clone())
    }
    async fn get_file(&self, id: &str) -> Res<Vec<u8>> {
        Ok(id.as_bytes().to_vec())
    }
    async fn qbit_add(&self, buf: &[u8], _filename: &str) -> Res<Option<Added>> {
        self.drag().await;
        self.w().taken.push(String::from_utf8_lossy(buf).to_string());
        Ok(Some(Added::Added))
    }
    async fn media_presence(&self, items: &[Value]) -> Res<Vec<Value>> {
        let p = self.w().present;
        Ok(items.iter().map(|_| json!({ "present": p })).collect())
    }
    async fn media_check(&self, q: &Query) -> Res<Map<String, Value>> {
        if self.w().fail.contains(&format!("plex-S{}", q.season.as_deref().unwrap_or(""))) {
            return Err(AppError::new("Plex injoignable".to_string()));
        }
        let have = self.w().on_plex.clone();
        let mut m = Map::new();
        m.insert("haveEpisodes".into(), json!(have));
        Ok(m)
    }
    async fn tv_details(&self, id: &str) -> Res<TvDetails> {
        let w = self.w();
        if w.fail.contains(id) {
            return Err(AppError::new("TMDB en panne".to_string()));
        }
        if let Some(d) = w.tv.get(id) {
            return Ok(d.clone());
        }
        Ok(TvDetails { id: json!(id), last: None, seasons: vec![Season { number: 1, name: json!("Saison 1"), episodes: 8, year: String::new(), air_date: String::new(), upcoming: w.upcoming, aired: w.aired }] })
    }
    fn history_add(&self, entry: Value) {
        self.w().history.push(entry);
    }
    async fn progress(&self) -> Option<HashMap<String, f64>> {
        self.w().progress.clone()
    }
    fn available(&self, title: &str, what: &str) {
        self.w().offered.push(format!("{title} {what}"));
    }
    fn stuck(&self, text: &str) {
        self.w().stuck.push(text.to_string());
    }
}

pub fn day(n: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::days(n)).format("%Y-%m-%d").to_string()
}
pub fn feed_item(kind: &'static str, tmdbid: &str) -> FeedItem {
    FeedItem { date: chrono::Utc::now().timestamp_millis(), tmdbid: tmdbid.to_string(), kind }
}

// ── Aides pour les faux services HTTP ────────────────────────────────────────────────────────────────────
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

pub fn jres(v: Value) -> Response {
    ([("content-type", "application/json")], v.to_string()).into_response()
}
pub fn jcode(v: Value, code: u16) -> Response {
    (StatusCode::from_u16(code).unwrap(), [("content-type", "application/json")], v.to_string()).into_response()
}
pub fn status(code: u16) -> Response {
    StatusCode::from_u16(code).unwrap().into_response()
}
pub fn header_of(req: &Request, k: &str) -> String {
    req.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string()
}
pub fn query_of(req: &Request) -> HashMap<String, String> {
    url::form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes()).map(|(k, v)| (k.into_owned(), v.into_owned())).collect()
}
pub async fn body_of(req: Request) -> String {
    let b = axum::body::to_bytes(req.into_body(), 1 << 20).await.unwrap();
    String::from_utf8_lossy(&b).to_string()
}
/// Un faux service dont toutes les routes passent par `f`.
pub async fn fake_fn<F, Fut>(f: F) -> Fake
where
    F: Fn(Request) -> Fut + Clone + Send + Sync + 'static,
    Fut: std::future::Future<Output = Response> + Send + 'static,
{
    fake(Router::new().fallback(move |req: Request| f(req))).await
}
