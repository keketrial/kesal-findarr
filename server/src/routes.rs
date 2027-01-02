//! Les routes /api (l'interface web les appelle telles quelles : mêmes adresses, mêmes réponses que l'ancienne version Node).
use crate::pushes::{self, Event, Note};
use crate::auth::{Auth, Reply, Verdict, Who};
use crate::http::{AppError, Res};
use crate::i18n::{self, t, tf};
use crate::matching::Query;
use crate::mylist::{self, Saved};
use crate::plexlink::Link;
use crate::release::*;
use crate::requests::{self, NewRequest};
use crate::state::{merge_defined, AppState, MAX_BACKUPS};
use crate::tmdb::{platform_name, PLATFORM_KEYS};
use crate::torznab::{Opts, Release};
use crate::util::*;
use crate::watchlist;
use crate::{bundle, demand, plex};
use axum::body::Bytes;
use axum::extract::{ConnectInfo, FromRequest, Path, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Router};
use futures::future::join_all;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::net::SocketAddr;
use std::sync::{Arc, LazyLock};

type S = State<Arc<AppState>>;
type Me = Extension<Option<Who>>;

// ------------------------------------------------------------------ requête / réponse

/// Corps JSON : absent ou vide = `{}` (comme Express) ; illisible = 400.
pub struct Body(pub Value);

#[axum::async_trait]
impl<St: Send + Sync> FromRequest<St> for Body {
    type Rejection = Response;
    async fn from_request(req: Request, state: &St) -> Result<Self, Self::Rejection> {
        let bytes = Bytes::from_request(req, state).await.map_err(|_| err(StatusCode::PAYLOAD_TOO_LARGE, "Corps trop gros".into()))?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(Body(json!({})));
        }
        serde_json::from_slice(&bytes).map(Body).map_err(|_| err(StatusCode::BAD_REQUEST, "JSON invalide".into()))
    }
}

/// Paramètres d'adresse (?a=1&b=2) : la première valeur de chacun.
pub struct Q(pub HashMap<String, String>);

#[axum::async_trait]
impl<St: Send + Sync> axum::extract::FromRequestParts<St> for Q {
    type Rejection = Response;
    async fn from_request_parts(parts: &mut axum::http::request::Parts, _: &St) -> Result<Self, Self::Rejection> {
        let mut m = HashMap::new();
        for (k, v) in url::form_urlencoded::parse(parts.uri.query().unwrap_or("").as_bytes()) {
            m.entry(k.into_owned()).or_insert_with(|| v.into_owned());
        }
        Ok(Q(m))
    }
}

impl Q {
    fn get(&self, k: &str) -> Option<&str> {
        self.0.get(k).map(|s| s.as_str()).filter(|s| !s.is_empty())
    }
    fn s(&self, k: &str) -> String {
        self.get(k).unwrap_or("").to_string()
    }
}

fn json_res(v: Value) -> Response {
    (StatusCode::OK, [(header::CONTENT_TYPE, "application/json; charset=utf-8")], serde_json::to_string(&v).unwrap_or_else(|_| "null".into())).into_response()
}

fn status_res(code: u16, v: Value) -> Response {
    (StatusCode::from_u16(code).unwrap_or(StatusCode::OK), [(header::CONTENT_TYPE, "application/json; charset=utf-8")], serde_json::to_string(&v).unwrap_or_else(|_| "null".into())).into_response()
}

fn err(code: StatusCode, msg: String) -> Response {
    status_res(code.as_u16(), json!({ "error": msg }))
}

fn e500(e: AppError) -> Response {
    err(StatusCode::INTERNAL_SERVER_ERROR, e.msg)
}

fn res<T: serde::Serialize>(r: Res<T>) -> Response {
    match r {
        Ok(v) => json_res(serde_json::to_value(v).unwrap_or(Value::Null)),
        Err(e) => e500(e),
    }
}

fn reply(r: Reply) -> Response {
    let mut resp = status_res(r.status, r.body);
    if let Some(c) = r.cookie {
        if let Ok(v) = HeaderValue::from_str(&c) {
            resp.headers_mut().insert(header::SET_COOKIE, v);
        }
    }
    resp
}

fn is_guest(me: &Option<Who>) -> bool {
    me.as_ref().map(|w| w.guest.is_some()).unwrap_or(false)
}

// ------------------------------------------------------------------ garde d'accès + en-têtes

pub async fn gate(State(st): S, ConnectInfo(peer): ConnectInfo<SocketAddr>, mut req: Request, next: Next) -> Response {
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let cookie = req.headers().get(header::COOKIE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let authorization = req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let agent = req.headers().get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(crate::journal::device).unwrap_or("?");
    let ctx = crate::net::context(&st.trust, req.headers(), &peer);
    let host = crate::net::host_of(req.headers());
    let api = path == "/api" || path.starts_with("/api/");
    let verdict = if api && st.auth.refuses_host(&host, !matches!(st.trust, crate::net::Trust::None)) {
        Verdict::Deny(Auth::refused_host(&host))
    } else if api && !matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS") && !crate::net::own_page(req.headers()) {
        Verdict::Deny(Reply { status: 403, body: json!({ "error": t("Refusé : cette demande ne vient pas de la page de l'appli.") }), cookie: None })
    } else {
        st.auth.guard(&method, &path, &cookie, &authorization)
    };
    let mut resp = match verdict {
        Verdict::Deny(r) => reply(r),
        Verdict::Pass(who) => {
            // Journal des sessions : les actions du propriétaire et ce qui échoue (ni les invités, ni l'assistant par MCP, ni le contenu envoyé).
            let noted = path.starts_with("/api/") && path != "/api/journal" && authorization.is_empty() && !is_guest(&who) && st.logs_sessions();
            let guest = api && is_guest(&who);
            req.extensions_mut().insert(who);
            req.extensions_mut().insert(ctx);
            let begin = std::time::Instant::now();
            let mut resp = next.run(req).await;
            if guest {
                resp = without_addresses(resp).await;
            }
            let code = resp.status().as_u16();
            if noted && (method != "GET" || code >= 400) {
                st.journal.add(agent, &[(0, "serveur".into(), format!("{method} {path} → {code} ({} ms)", begin.elapsed().as_millis()))]);
            }
            resp
        }
    };
    let h = resp.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    if !api {
        h.insert("content-security-policy", PAGE_POLICY.clone());
    }
    resp
}

/// Ce que la page a le droit de charger : ses propres fichiers, et les affiches de TMDB. Un script glissé dans un titre ne s'exécuterait
/// pas. Une autre page ne peut pas afficher l'appli dans un cadre (elle ferait cliquer sans le savoir), sauf celles de FRAME_ANCESTORS.
static PAGE_POLICY: LazyLock<HeaderValue> = LazyLock::new(|| page_policy(&std::env::var("FRAME_ANCESTORS").unwrap_or_default()));

pub fn page_policy(frames: &str) -> HeaderValue {
    let with = |frames: &str| format!("default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https://image.tmdb.org; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'self'{frames}");
    // adresses séparées par des espaces ou des virgules ; un point-virgule ouvrirait une autre règle
    let frames: String = frames.split([' ', ',', ';']).filter(|f| !f.is_empty()).map(|f| format!(" {f}")).collect();
    HeaderValue::from_str(&with(&frames)).unwrap_or_else(|_| HeaderValue::from_str(&with("")).expect("règle fixe"))
}

/// Les messages d'erreur vus par un invité ne disent pas où sont les services de la maison (« connect ECONNREFUSED 10.0.0.5:32400 »).
async fn without_addresses(resp: Response) -> Response {
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)https?://[^\s\x22<>]+|(ECONNREFUSED|ENOTFOUND|EHOSTUNREACH|ETIMEDOUT) [^\s,;)]+|\b\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?\b").unwrap());
    fn clean(v: &mut Value) {
        match v {
            Value::Object(o) => o.iter_mut().for_each(|(k, x)| match x {
                Value::String(s) if matches!(k.as_str(), "error" | "message" | "warning") => *s = ADDRESS.replace_all(s, |c: &regex::Captures| c.get(1).map_or("…", |m| m.as_str()).to_string()).into_owned(),
                _ => clean(x),
            }),
            Value::Array(l) => l.iter_mut().for_each(clean),
            _ => {}
        }
    }
    if !resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|c| c.starts_with("application/json")) {
        return resp;
    }
    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    let suspect = std::str::from_utf8(&bytes).is_ok_and(|t| (t.contains("\"error\"") || t.contains("\"message\"") || t.contains("\"warning\"")) && ADDRESS.is_match(t));
    let bytes = match suspect.then(|| serde_json::from_slice::<Value>(&bytes)) {
        Some(Ok(mut v)) => {
            clean(&mut v);
            parts.headers.remove(header::CONTENT_LENGTH);
            Bytes::from(v.to_string())
        }
        _ => bytes,
    };
    Response::from_parts(parts, axum::body::Body::from(bytes))
}

// ------------------------------------------------------------------ routes

pub fn router(st: Arc<AppState>) -> Router {
    let app = Router::new()
        // identification
        .route("/api/auth/status", get(auth_status))
        .route("/api/auth/setup", post(auth_setup))
        .route("/api/auth/login", post(auth_login))
        .route("/api/auth/logout", post(auth_logout))
        .route("/api/password", post(auth_password))
        .route("/api/owner", post(auth_owner))
        .route("/api/port", post(set_port))
        .route("/api/auth/guests", get(guests_list).post(guests_add))
        .route("/api/auth/guests/:id", axum::routing::patch(guests_patch).delete(guests_delete))
        // réglages
        .route("/api/lang", post(set_lang))
        .route("/api/config", get(get_config).post(post_config))
        .route("/api/health", get(health))
        // TMDB
        .route("/api/tmdb/search", get(tmdb_search))
        .route("/api/tmdb/suggest", get(tmdb_suggest))
        .route("/api/tmdb/streaming", get(tmdb_streaming))
        .route("/api/tmdb/credits", get(tmdb_credits))
        .route("/api/tmdb/person/:id", get(tmdb_person))
        .route("/api/tmdb/tv/:id", get(tmdb_tv))
        .route("/api/tmdb/tv/:id/season/:n", get(tmdb_season))
        // serveur de médias
        .route("/api/media/presence", post(media_presence))
        .route("/api/media/batch", post(media_batch))
        .route("/api/media/info", get(media_info))
        .route("/api/media/check", get(media_check))
        .route("/api/watchlist", get(wl_get).post(wl_set))
        .route("/api/plexlink", get(plexlink_state).post(plexlink_start).delete(plexlink_remove))
        .route("/api/plexlink/check", post(plexlink_check))
        // séries, recherche, téléchargement
        .route("/api/series/overview", get(series_overview))
        .route("/api/search", get(search))
        .route("/api/download", post(download))
        .route("/api/qbit/status", get(qbit_status))
        .route("/api/history", get(history))
        // suivi automatique + alertes
        .route("/api/alerts", get(alerts))
        .route("/api/alerts/dismiss", post(alerts_dismiss))
        .route("/api/watch", get(watch_list).post(watch_add))
        .route("/api/watch/:key", delete(watch_remove).post(watch_item))
        .route("/api/watch/:key/get", post(watch_fetch))
        .route("/api/watch/prefs", post(watch_prefs))
        .route("/api/watch/enabled", post(watch_enabled))
        .route("/api/watch/run", post(watch_run))
        // demandes et « Ma liste »
        .route("/api/requests", get(requests_list).post(requests_add))
        .route("/api/requests/mine", get(requests_mine))
        .route("/api/journal", get(journal_read).post(journal_write).delete(journal_clear))
        .route("/api/requests/mine/seen", post(requests_seen))
        .route("/api/requests/:id", post(requests_set).delete(requests_remove))
        .route("/api/requests/:id/check", get(requests_check))
        // nouvelles saisons des séries de la bibliothèque
        .route("/api/seasons", get(seasons_list))
        .route("/api/seasons/run", post(seasons_run))
        .route("/api/seasons/:id", post(seasons_set))
        .route("/api/seasons/:id/check", get(seasons_check))
        // notifications
        .route("/api/notify", get(notify_get))
        .route("/api/notify/settings", post(notify_settings))
        .route("/api/notify/subscribe", post(notify_subscribe))
        .route("/api/notify/unsubscribe", post(notify_unsubscribe))
        .route("/api/notify/test", post(notify_test))
        .route("/api/countries", get(countries_get).post(countries_set))
        .route("/api/mylist", get(mylist_list).post(mylist_add))
        .route("/api/mylist/:type/:id", delete(mylist_remove))
        .route("/api", axum::routing::any(not_found))
        .route("/api/*rest", axum::routing::any(not_found))
        .fallback(crate::web::serve);
    // Rangement : propriétaire seulement (la garde refuse tout /api non listé pour les invités).
    let app = match st.rangement.get() {
        Some(rg) => app.nest_service("/api/rangement", crate::rangement::api::router(rg.clone())).nest_service("/rangement", crate::rangement::api::static_router()),
        None => app,
    };
    app
        .layer(axum::middleware::from_fn_with_state(st.clone(), gate))
        .layer(axum::extract::DefaultBodyLimit::max(1024 * 1024))
        .with_state(st)
}

async fn not_found() -> Response {
    err(StatusCode::NOT_FOUND, t("Introuvable"))
}

// ------------------------------------------------------------------ identification

async fn auth_status(State(st): S, Extension(who): Me, Extension(ctx): Extension<crate::auth::Ctx>, headers: axum::http::HeaderMap) -> Response {
    // La route est ouverte : le garde n'a pas lu la session, on la lit ici.
    let cookie = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()).unwrap_or("");
    let w = who.or_else(|| st.auth.who(cookie));
    let mut v = st.auth.status(&w, &ctx);
    // Port modifiable dans l'interface : installation sans Docker et sans variable PORT. Dit seulement au premier lancement et au propriétaire.
    if v["setup"] == json!(true) || v["role"] == json!("admin") {
        let p = st.port.lock().unwrap();
        v["port"] = json!(p.editable.then_some(p.current));
    }
    json_res(v)
}

async fn auth_setup(State(st): S, Extension(ctx): Extension<crate::auth::Ctx>, Body(b): Body) -> Response {
    let lang = js_str(&b["lang"]);
    let known = i18n::SUPPORTED.contains(&lang.as_str());
    if known && !st.auth.is_set_up() {
        i18n::set_lang(&lang); // les messages d'erreur de cet écran aussi
    }
    let ip = ctx.ip.clone();
    let r = Auth::hashed(&st, (!ctx.local).then_some(ip.as_str()), move |a| a.setup(&b, &ctx)).await;
    if r.status == 200 && known {
        {
            let mut cfg = st.config.write().unwrap();
            cfg["lang"] = json!(lang);
            // Ailleurs qu'en français, pas de préférence pour les versions françaises (modifiable dans les réglages).
            if lang != "fr" && cfg.get("releaseLang").is_none() {
                cfg["releaseLang"] = json!("any");
            }
        }
        if lang != "fr" {
            st.watcher().set_prefs(&json!({ "lang": "any" })); // ni exigée par le suivi automatique
        }
        st.apply_settings();
        let _ = st.save_config(); // non bloquant
    }
    reply(r)
}

async fn auth_owner(State(st): S, Extension(ctx): Extension<crate::auth::Ctx>, Body(b): Body) -> Response {
    let ip = ctx.ip.clone();
    reply(Auth::hashed(&st, Some(&ip), move |a| a.change_owner(&b, &ctx)).await)
}

/// Change le port de l'appli (hors Docker) : elle répond tout de suite sur le nouveau, et encore sur l'ancien jusqu'au redémarrage.
async fn set_port(State(st): S, Body(b): Body) -> Response {
    let Some(port) = b["port"].as_u64().or_else(|| b["port"].as_str().and_then(|p| p.trim().parse().ok())).filter(|p| (1..=65535).contains(p)) else {
        return err(StatusCode::BAD_REQUEST, t("Le port doit être un nombre entre 1 et 65535."));
    };
    match st.change_port(port as u16).await {
        Ok(()) => json_res(json!({ "port": port })),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

async fn auth_login(State(st): S, Extension(ctx): Extension<crate::auth::Ctx>, Body(b): Body) -> Response {
    let ip = ctx.ip.clone();
    reply(Auth::hashed(&st, Some(&ip), move |a| a.login(&b, &ctx)).await)
}

async fn auth_logout(State(st): S, headers: axum::http::HeaderMap) -> Response {
    reply(st.auth.logout(headers.get(header::COOKIE).and_then(|v| v.to_str().ok()).unwrap_or("")))
}

async fn auth_password(State(st): S, Extension(ctx): Extension<crate::auth::Ctx>, Body(b): Body) -> Response {
    let ip = ctx.ip.clone();
    reply(Auth::hashed(&st, Some(&ip), move |a| a.change_password(&b, &ctx)).await)
}

async fn guests_list(State(st): S) -> Response {
    reply(st.auth.guests())
}

async fn guests_add(State(st): S, Body(b): Body) -> Response {
    reply(Auth::hashed(&st, None, move |a| a.guest_add(&b)).await)
}

async fn guests_patch(State(st): S, Path(id): Path<String>, Body(b): Body) -> Response {
    let new_password = b.get("password").is_some();
    let who = id.clone();
    let r = Auth::hashed(&st, None, move |a| a.guest_patch(&who, &b)).await;
    // Nouveau mot de passe = accès repris : les anciens appareils ne reçoivent plus rien.
    if new_password && r.status == 200 {
        st.pushes.forget(&id);
    }
    reply(r)
}

async fn guests_delete(State(st): S, Path(id): Path<String>) -> Response {
    let (r, removed) = st.auth.guest_delete(&id);
    if removed {
        st.mylist.forget(&id);
        st.countries.forget(&id);
        st.plexlinks.forget(&id);
        st.pushes.forget(&id);
    }
    reply(r)
}

// ------------------------------------------------------------------ réglages

async fn set_lang(State(st): S, Body(b): Body) -> Response {
    let lang = js_str(&b["lang"]);
    if !i18n::SUPPORTED.contains(&lang.as_str()) {
        return err(StatusCode::BAD_REQUEST, "lang".into());
    }
    if st.cfg("lang").as_deref() != Some(lang.as_str()) {
        st.config.write().unwrap()["lang"] = json!(lang);
        i18n::set_lang(&lang);
        st.apply_settings();
        let _ = st.save_config(); // non bloquant
    }
    json_res(json!({ "lang": lang }))
}

/// Adresse publique : http(s) seulement, sans « / » final.
fn clean_url(v: &str) -> Option<String> {
    let u = url::Url::parse(v).ok()?;
    if u.scheme() != "http" && u.scheme() != "https" {
        return None;
    }
    Some(format!("{}{}", u.origin().ascii_serialization(), u.path()).trim_end_matches('/').to_string())
}

/// Adresse d'un service telle qu'on la colle : « 192.168.1.20:8080 » reçoit son http://, l'adresse copiée du navigateur perd sa page
/// (« /web/index.html#!/ » de Plex et Jellyfin), et celle copiée de Prowlarr ou Jackett son « /api » (ajouté à chaque demande).
/// Renvoie aussi la clé si l'adresse la contenait (« ?apikey=… »).
pub fn tidy_url(svc: &str, v: &str) -> (String, Option<String>) {
    let v = v.trim();
    if v.is_empty() {
        return (String::new(), None);
    }
    let full = if v.contains("://") { v.to_string() } else { format!("http://{v}") };
    let Ok(u) = url::Url::parse(&full) else { return (v.to_string(), None) };
    let key = u.query_pairs().find(|(k, _)| k == "apikey").map(|(_, k)| k.to_string()).filter(|k| !k.is_empty());
    let mut base = full.split(['?', '#']).next().unwrap_or(&full).to_string();
    let cut = match svc {
        "indexer" => base.trim_end_matches('/').strip_suffix("/api").map(|b| format!("{b}/")),
        "plex" | "jellyfin" => base.find("/web/").or_else(|| base.ends_with("/web").then(|| base.len() - 4)).map(|i| base[..i].to_string()),
        _ => None,
    };
    if let Some(b) = cut {
        base = b;
    }
    (base, key)
}

async fn post_config(State(st): S, Body(mut body): Body) -> Response {
    for (svc, secret) in [("indexer", "key"), ("qbittorrent", ""), ("plex", ""), ("jellyfin", "")] {
        if let Some(u) = body[svc]["url"].as_str().map(String::from) {
            let (url, key) = tidy_url(svc, &u);
            body[svc]["url"] = json!(url);
            if let Some(k) = key.filter(|_| !secret.is_empty() && body[svc][secret].as_str().unwrap_or("").trim().is_empty()) {
                body[svc][secret] = json!(k);
            }
        }
    }
    for b in body.get_mut("indexerBackups").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(u) = b["url"].as_str().map(String::from) {
            let (url, key) = tidy_url("indexer", &u);
            b["url"] = json!(url);
            if let Some(k) = key.filter(|_| b["key"].as_str().unwrap_or("").trim().is_empty()) {
                b["key"] = json!(k);
            }
        }
    }
    if let Some(p) = body["publicUrl"].as_str().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()) {
        match clean_url(&p) {
            Some(u) => body["publicUrl"] = json!(u),
            None => return err(StatusCode::BAD_REQUEST, t("Adresse du site invalide (elle doit commencer par http:// ou https://).")),
        }
    }
    if let Some(p) = body["downloadPaths"].as_str() {
        if let Err(e) = crate::rangement::api::parse_paths(p) {
            return err(StatusCode::BAD_REQUEST, tf("Correspondance des dossiers invalide : {msg}", &[("msg", &e)]));
        }
    }
    let mut cleared: Vec<&str> = vec![];
    let mut body = body;
    // Indexeurs de secours : la liste envoyée remplace l'ancienne. Une clé laissée vide est reprise, mais seulement pour la même adresse.
    let backups = body.as_object_mut().and_then(|o| o.remove("indexerBackups"));
    if let Some(list) = backups.as_ref().and_then(|b| b.as_array()) {
        if list.iter().any(|b| b["url"].as_str().map(str::trim).map_or(false, |u| !u.is_empty() && !u.starts_with("http://") && !u.starts_with("https://"))) {
            return err(StatusCode::BAD_REQUEST, t("Adresse d'indexeur de secours invalide (elle commence par http:// ou https://)."));
        }
    }
    {
        let mut cfg = st.config.write().unwrap();
        if let Some(list) = backups.as_ref().and_then(|b| b.as_array()) {
            let norm = |u: &Value| u.as_str().unwrap_or("").trim().trim_end_matches('/').to_string();
            let text = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
            let old = cfg["indexerBackups"].as_array().cloned().unwrap_or_default();
            let next: Vec<Value> = list
                .iter()
                .filter(|b| !norm(&b["url"]).is_empty())
                .take(MAX_BACKUPS)
                .map(|b| {
                    let mut key = text(&b["key"]);
                    if key.is_empty() {
                        key = old.iter().find(|o| norm(&o["url"]) == norm(&b["url"])).map(|o| text(&o["key"])).unwrap_or_default();
                        if key.is_empty() && !old.is_empty() && !cleared.contains(&"indexerBackups") {
                            cleared.push("indexerBackups");
                        }
                    }
                    json!({ "name": text(&b["name"]), "url": text(&b["url"]), "key": key })
                })
                .collect();
            cfg["indexerBackups"] = json!(next);
        }
        // Un secret n'est valable que pour l'adresse à laquelle il a été saisi : si l'adresse change sans nouveau secret, l'ancien est
        // effacé (sinon changer l'adresse suffirait à envoyer le mot de passe ou la clé ailleurs).
        let norm = |u: &str| u.trim().trim_end_matches('/').to_string();
        for (svc, name, secret) in [("qbittorrent", "qbittorrent", "pass"), ("plex", "plex", "token"), ("jellyfin", "jellyfin", "key"), ("indexer", "indexer", "key")] {
            let new_url = body[svc]["url"].as_str().map(norm).unwrap_or_default();
            let old_url = cfg[svc]["url"].as_str().map(norm).unwrap_or_default();
            let new_secret = body[svc][secret].as_str().unwrap_or("").trim();
            if !new_url.is_empty() && !old_url.is_empty() && new_url != old_url && new_secret.is_empty() && cfg[svc][secret].as_str().map_or(false, |s| !s.is_empty()) {
                cfg[svc][secret] = json!("");
                cleared.push(name);
            }
        }
        merge_defined(&mut cfg, &body);
        // Du texte libre qu'on peut vouloir vider : le formulaire envoie « vide » pour l'effacer.
        for k in ["downloadPaths", "downloadFolder"] {
            if let Some(v) = body[k].as_str() {
                cfg[k] = json!(v.trim());
            }
        }
        for k in ["savepath", "user", "category"] {
            if let Some(v) = body["qbittorrent"][k].as_str() {
                cfg["qbittorrent"][k] = json!(v.trim());
            }
        }
    }
    *st.health.lock().unwrap() = None;
    st.forget_checks(); // autre indexeur, autre serveur… : on regardera de nouveau
    st.apply_settings();
    match st.save_config() {
        Ok(()) => {
            // Dossier laissé vide : on demande au client où il enregistre (le Rangement surveille ce dossier-là).
            st.detect_client_dir().await;
            if let Some(rg) = st.rangement.get() {
                crate::rangement::reprendre(&st, rg).await;
            }
            json_res(json!({ "status": "ok", "cleared": cleared }))
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, tf("Écriture de la configuration impossible : {msg}", &[("msg", &e)])),
    }
}

/// Valeurs non secrètes + indicateurs « renseigné ou non » pour les secrets.
async fn get_config(State(st): S, Extension(me): Me) -> Response {
    // Un invité ne reçoit que de quoi afficher l'interface : ni adresses, ni indicateurs de clés.
    if let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) {
        let can = g.download;
        return json_res(json!({ "version": env!("CARGO_PKG_VERSION"), "guest": true, "canDownload": can, "client": if can { st.dl_conf().kind.label() } else { "" }, "server": st.active_server(), "mediaServer": st.c("mediaServer"), "lang": i18n::get_lang(), "indexerName": if can { st.c("indexer.name") } else { String::new() } }));
    }
    let set = |p: &str| !st.c(p).is_empty();
    let (backups, search_empty) = {
        let cfg = st.config.read().unwrap();
        let list: Vec<Value> = cfg["indexerBackups"].as_array().map(|a| a.iter().map(|b| json!({ "name": b["name"], "url": b["url"], "keySet": b["key"].as_str().map_or(false, |k| !k.is_empty()) })).collect()).unwrap_or_default();
        (list, cfg["indexerSearchEmpty"].as_bool() == Some(true))
    };
    let category = { let c = st.c("qbittorrent.category"); if c.is_empty() { "arr".to_string() } else { c } };
    let release_lang = { let l = st.c("releaseLang").to_lowercase(); if l == "vostfr" || l == "any" { l } else { "fr".to_string() } };
    let (speed, processing) = {
        let cfg = st.config.read().unwrap();
        (cfg.get("downloadSpeedMbps").cloned().unwrap_or(Value::Null), cfg.get("processingTimeSeconds").cloned().unwrap_or(Value::Null))
    };
    json_res(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "publicUrl": st.c("publicUrl"),
        "indexerName": st.c("indexer.name"), "indexerUrl": st.c("indexer.url"), "indexerKeySet": set("indexer.key"),
        "indexerBackups": backups, "indexerSearchEmpty": search_empty,
        "tmdbLanguage": st.c("tmdb.language"), "tmdbRegion": st.c("tmdb.region"),
        "downloader": st.dl_conf().kind.id(), "downloadFolder": st.c("downloadFolder"), "downloadPaths": st.c("downloadPaths"),
        "qbitUrl": st.c("qbittorrent.url"), "qbitUser": st.c("qbittorrent.user"),
        "qbitPassSet": set("qbittorrent.pass"), "qbitSavepath": st.c("qbittorrent.savepath"), "qbitCategory": category,
        // Dossier où le client enregistre (vu par lui) : celui du champ, sinon son dossier par défaut détecté.
        "clientDir": st.client_dir().0, "clientDirDetected": st.client_dir().1,
        "plexUrl": st.c("plex.url"), "plexTokenSet": set("plex.token"),
        "jellyfinUrl": st.c("jellyfin.url"), "jellyfinKeySet": set("jellyfin.key"), "mediaServer": st.c("mediaServer"), "server": st.active_server(),
        "releaseLang": release_lang,
        "rangement": st.rangement.get().is_some(),
        "docker": crate::port::in_docker(), "port": Some(st.port.lock().unwrap()).filter(|p| p.editable).map(|p| p.current),
        "tmdbKeySet": set("tmdb.key"), "lang": i18n::get_lang(),
        "speed": speed, "processingTime": processing, "sessionLog": st.logs_sessions(), "newSeasons": st.wants_seasons()
    }))
}

// --- Test des connexions (⚙️ Réglages et pastilles de l'en-tête) ---
// Pour chaque service : ok = true (répond), false (erreur, avec la raison) ou null (pas renseigné).
async fn one(url: &str, configured: bool, f: impl std::future::Future<Output = Res<String>>) -> Value {
    if !configured {
        return json!({ "ok": null, "msg": t("Non renseigné") });
    }
    match f.await {
        Ok(msg) => json!({ "ok": true, "msg": msg }),
        Err(e) => json!({ "ok": false, "msg": localhost_hint(crate::port::in_docker(), url).await.unwrap_or(e.msg) }),
    }
}

/// Sous Docker, « localhost » est le conteneur lui-même : l'erreur la plus courante à l'installation. On le dit, sauf si quelque chose y
/// répond vraiment (réseau « host »).
pub async fn localhost_hint(docker: bool, url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?.to_string();
    if !docker || !matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]") {
        return None;
    }
    let addr = (host.trim_matches(['[', ']']).to_string(), u.port_or_known_default()?);
    if matches!(tokio::time::timeout(std::time::Duration::from_secs(2), tokio::net::TcpStream::connect(addr)).await, Ok(Ok(_))) {
        return None;
    }
    Some(tf("Avec Docker, « {host} » désigne le conteneur de l'appli, pas votre machine : mettez host.docker.internal à la place, ou l'adresse IP de la machine.", &[("host", &host)]))
}

async fn check_connections(st: &AppState) -> Value {
    let srv = st.active_server();
    let (idx_url, idx_key) = st.indexer();
    let tm = one("", !st.tmdb_key().is_empty(), async { st.tmdb.ping(&st.tmdb_key()).await.map(|_| t("Clé TMDB valide")) });
    let ix = one(&idx_url, !idx_url.is_empty() && !idx_key.is_empty(), async {
        st.torznab.ping(&idx_url, &idx_key).await?;
        let n = st.c("indexer.name");
        Ok(tf("{site} répond.", &[("site", &if n.is_empty() { t("Indexeur") } else { n })]))
    });
    let dlc = st.dl_conf();
    let qb = one(&dlc.url, dlc.configured(), async { st.dl.ping(&dlc).await });
    let md_url = srv.map(|s| st.c(&format!("{s}.url"))).unwrap_or_default();
    let md = one(&md_url, srv.is_some(), async {
        let detail = if srv == Some("plex") { st.plex.ping(&st.c("plex.url"), &st.c("plex.token")).await? } else { st.jellyfin.ping(&st.c("jellyfin.url"), &st.c("jellyfin.key")).await? };
        Ok(tf("{srv} connecté : {detail}", &[("detail", &detail)]))
    });
    let (tm, ix, qb, md) = futures::join!(tm, ix, qb, md);
    let secours = join_all(st.backup_indexers().into_iter().map(|(name, url, key)| async move {
        let label = if name.is_empty() { t("Indexeur") } else { name };
        let r = st.torznab.ping(&url, &key).await;
        match r {
            Ok(()) => json!({ "name": label, "url": url, "ok": true, "msg": tf("{site} répond.", &[("site", &label)]) }),
            Err(e) => {
                let msg = localhost_hint(crate::port::in_docker(), &url).await.unwrap_or_else(|| e.msg.replace(&st.torznab.name(), &label));
                json!({ "name": label, "url": url, "ok": false, "msg": msg })
            }
        }
    }))
    .await;
    json!({ "indexerBackups": secours, "tmdb": tm, "indexer": ix, "qbit": qb, "media": md, "server": srv, "client": dlc.kind.label(), "clientId": dlc.kind.id() })
}

/// Gardé 60 s : l'en-tête interroge à chaque ouverture de la page ; ?fresh=1 (bouton « Tester ») force une vraie vérification.
async fn health(State(st): S, q: Q) -> Response {
    let cached = st.health.lock().unwrap().clone();
    if let Some((at, v)) = cached {
        if q.get("fresh").is_none() && now_ms() - at <= 60_000 {
            return json_res(v);
        }
    }
    let v = check_connections(&st).await;
    *st.health.lock().unwrap() = Some((now_ms(), v.clone()));
    json_res(v)
}

// ------------------------------------------------------------------ TMDB

async fn tmdb_search(State(st): S, q: Q) -> Response {
    let Some(query) = q.get("q") else { return err(StatusCode::BAD_REQUEST, t("Recherche vide")) };
    let key = st.tmdb_key();
    // Les acteurs proposés pendant la frappe doivent aussi l'être après « Chercher » : un échec de leur recherche n'empêche pas les titres.
    let (found, people) = futures::join!(st.tmdb.search(&key, query, q.get("year")), async { st.tmdb.people(&key, query.trim()).await.unwrap_or((vec![], false)) });
    match found {
        Ok((results, corrected)) => json_res(json!({ "results": results, "corrected": corrected, "people": people.0, "peopleFirst": people.1 })),
        Err(e) => e500(e),
    }
}

async fn tmdb_season(State(st): S, Path((id, n)): Path<(String, String)>) -> Response {
    res(st.tmdb.season_info(&st.tmdb_key(), &id, &n).await)
}

async fn tmdb_suggest(State(st): S, q: Q) -> Response {
    let query = q.s("q");
    let query = query.trim();
    if query.chars().count() < 2 {
        return json_res(json!({ "suggestions": [] }));
    }
    match st.tmdb.suggest(&st.tmdb_key(), query).await {
        Ok(s) => json_res(json!({ "suggestions": s })),
        Err(e) => e500(e),
    }
}

/// Les pays dont la personne connectée voit les sorties : les siens, sinon celui des réglages.
fn countries_of(st: &AppState, me: &Me) -> Vec<String> {
    let own = st.countries.get(&device_owner(&me.0));
    if own.is_empty() { vec![st.tmdb.region()] } else { own }
}

fn countries_state(st: &AppState, me: &Me) -> Value {
    json!({ "countries": countries_of(st, me), "chosen": !st.countries.get(&device_owner(&me.0)).is_empty(), "known": crate::countries::KNOWN, "max": crate::countries::MAX })
}

async fn countries_get(State(st): S, me: Me) -> Response {
    json_res(countries_state(&st, &me))
}

async fn countries_set(State(st): S, me: Me, Body(b): Body) -> Response {
    let Some(list) = crate::countries::clean(&b["countries"]) else {
        return err(StatusCode::BAD_REQUEST, tf("Choix de pays invalide ({n} au maximum).", &[("n", &crate::countries::MAX)]));
    };
    st.countries.set(&device_owner(&me.0), list);
    json_res(countries_state(&st, &me))
}

async fn tmdb_streaming(State(st): S, me: Me, q: Q) -> Response {
    let platform = q.s("platform");
    let w = if q.get("when") == Some("soon") { "soon" } else { "new" };
    let kind = match q.get("type") { Some("movie") => "movie", Some("tv") => "tv", _ => "all" };
    let lang = i18n::get_lang();
    let countries = countries_of(&st, &me);
    let tmdb_key = st.tmdb_key();
    let platforms: Vec<&str> = if platform == "all" { PLATFORM_KEYS.to_vec() } else { vec![platform.as_str()] };
    // Les plateformes ensemble ; pour chacune, un pays après l'autre : les fiches lues pour le premier servent aux suivants.
    let all = join_all(platforms.iter().map(|pf| {
        let (st, lang, countries, tmdb_key) = (&st, &lang, &countries, &tmdb_key);
        async move {
            let mut lists = Vec::new();
            for c in countries {
                let get = st.tmdb.streaming(tmdb_key, pf, w, kind, c);
                lists.push(st.cached(&format!("st:{pf}:{c}:{w}:{kind}:{lang}"), 30 * 60 * 1000, async move { get.await.map(Value::from) }).await);
            }
            lists
        }
    }))
    .await;
    // Une plateforme en panne n'emporte pas les autres : ses titres manquent, et l'écran le dit.
    let (mut lists, mut failed, mut error) = (Vec::new(), Vec::new(), None);
    for (pf, by_country) in platforms.iter().zip(all) {
        let name = platform_name(pf);
        for r in by_country {
            match r {
                Ok(v) => lists.push((Some(name).filter(|n| !n.is_empty()), v.as_array().cloned().unwrap_or_default())),
                Err(e) => {
                    if !failed.contains(&name) {
                        failed.push(name);
                    }
                    error = Some(e);
                }
            }
        }
    }
    if let Some(e) = error.filter(|_| lists.is_empty()) {
        return e500(e);
    }
    json_res(json!({ "items": crate::countries::merge(lists, w == "soon"), "failed": failed, "countries": countries }))
}

async fn tmdb_credits(State(st): S, q: Q) -> Response {
    let Some(id) = q.get("id").map(String::from) else { return err(StatusCode::BAD_REQUEST, t("id requis")) };
    let kind = if q.get("type") == Some("tv") { "tv" } else { "movie" };
    let key = format!("cr:{}:{}:{}", i18n::get_lang(), q.s("type"), id);
    let st2 = st.clone();
    match st.cached(&key, 3600 * 1000, async move { st2.tmdb.credits(&st2.tmdb_key(), kind, &id).await.map(Value::from) }).await {
        Ok(cast) => json_res(json!({ "cast": cast })),
        Err(e) => e500(e),
    }
}

async fn tmdb_person(State(st): S, Path(id): Path<String>) -> Response {
    let key = format!("pe:{}:{}", i18n::get_lang(), id);
    let st2 = st.clone();
    res(st.cached(&key, 3600 * 1000, async move { st2.tmdb.person(&st2.tmdb_key(), &id).await }).await)
}

async fn tmdb_tv(State(st): S, Path(id): Path<String>) -> Response {
    res(st.tmdb.tv_details(&st.tmdb_key(), &id).await)
}

// ------------------------------------------------------------------ serveur de médias

fn items_of(b: &Value, max: usize) -> Vec<Value> {
    b["items"].as_array().map(|a| a.iter().take(max).cloned().collect()).unwrap_or_default()
}

/// Présence sur Plex d'une longue liste (filmographie) : oui / non + lien, sans le détail des épisodes.
async fn media_presence(State(st): S, Body(b): Body) -> Response {
    match st.media_presence(&items_of(&b, 300)).await {
        Ok(p) => json_res(json!({ "present": p })),
        Err(e) => e500(e),
    }
}

fn titles_of(it: &Value) -> Vec<String> {
    uniq([s(it, "title").map(String::from), s(it, "originalTitle").map(String::from)])
}

fn id_of(it: &Value) -> Option<String> {
    truthy(it.get("id")).then(|| js_str(&it["id"]))
}

/// Présence sur Plex de plusieurs résultats TMDB d'un coup (badges sur les affiches).
async fn media_batch(State(st): S, Body(b): Body) -> Response {
    let items = items_of(&b, 20);
    let out = join_all(items.iter().map(|it| {
        let st = st.clone();
        async move { batch_one(&st, it).await.unwrap_or(Value::Null) }
    }))
    .await;
    json_res(json!({ "present": out }))
}

async fn batch_one(st: &AppState, it: &Value) -> Res<Value> {
    let titles = titles_of(it);
    if it["type"].as_str() != Some("tv") {
        let q = Query { titles, year: truthy(it.get("year")).then(|| js_str(&it["year"])), tv: false, tmdb_id: id_of(it), ..Default::default() };
        let r = st.media_check(&q).await?;
        let available = truthy(r.get("available"));
        let mut out = json!({ "state": if available { "complete" } else { "absent" } });
        if let Some(k) = r.get("ratingKey").filter(|k| !k.is_null()) {
            out["ratingKey"] = k.clone();
        }
        return Ok(out);
    }
    // Série : on compare les épisodes présents sur Plex à ceux déjà diffusés (TMDB).
    let id = id_of(it);
    let on = st.media_seasons(&titles, id.as_deref()).await?;
    if !on.present {
        return Ok(json!({ "state": "absent" }));
    }
    let d = st.tmdb.tv_details(&st.tmdb_key(), &id.clone().unwrap_or_default()).await?;
    let (mut have, mut total) = (0i64, 0i64);
    for sn in &d.seasons {
        if sn.upcoming {
            continue;
        }
        total += sn.aired;
        have += on.seasons.get(&sn.number).copied().unwrap_or(0).min(sn.aired);
    }
    Ok(json!({ "state": if total > 0 && have >= total { "complete" } else { "partial" }, "have": have, "total": total, "ratingKey": on.rating_key }))
}

/// Serveur de médias actif + de quoi construire les liens « Ouvrir dans Plex / Jellyfin » (l'hôte est celui du navigateur).
async fn media_info(State(st): S) -> Response {
    let Some(server) = st.active_server() else { return json_res(json!({ "server": null })) };
    let default = if server == "plex" { "32400" } else { "8096" };
    let port = url::Url::parse(&st.c(&format!("{server}.url"))).ok().and_then(|u| u.port()).map(|p| p.to_string()).unwrap_or_else(|| default.to_string());
    if server == "jellyfin" {
        return json_res(json!({ "server": server, "name": "Jellyfin", "port": port }));
    }
    let st2 = st.clone();
    match st.cached("plex:identity", 3600 * 1000, async move { st2.plex.identity(&st2.c("plex.url"), &st2.c("plex.token")).await.map(Value::from) }).await {
        Ok(machine_id) => json_res(json!({ "server": server, "name": "Plex", "machineId": machine_id, "port": port })),
        Err(e) => e500(e),
    }
}

async fn media_check(State(st): S, q: Q) -> Response {
    let Some(title) = q.get("title") else { return err(StatusCode::BAD_REQUEST, t("Titre requis")) };
    let query = Query {
        titles: uniq([Some(title.to_string()), q.get("originalTitle").map(String::from)]),
        year: q.get("year").map(String::from),
        tv: q.get("type") == Some("tv"),
        tmdb_id: q.get("tmdbId").map(String::from),
        season: q.get("season").map(String::from),
        episode: q.get("episode").map(String::from),
        expected_episodes: q.get("episodes").map(String::from),
    };
    match st.media_check(&query).await {
        Ok(mut m) => {
            // Déjà là (film, ou épisodes de la saison) : sous quelle forme, pour savoir si une autre version vaut le coup.
            // Facultatif : une erreur ne bloque rien.
            let season: Option<i64> = query.season.as_deref().and_then(|s| s.parse().ok()).filter(|_| query.tv);
            let have = m.get("haveEpisodes").and_then(|h| h.as_array()).is_some_and(|h| !h.is_empty()) || m.get("available") == Some(&Value::Bool(true));
            let found = match season {
                Some(s) if have => Some(st.media_season_versions(&query, s, query.episode.as_deref().and_then(|e| e.parse().ok())).await),
                None if !query.tv && m.get("available") == Some(&Value::Bool(true)) => Some(st.media_versions(&query).await),
                _ => None,
            };
            if let Some(found) = found {
                match found {
                    Ok(v) => {
                        m.insert("versions".into(), json!(v));
                    }
                    Err(e) => eprintln!("fiche : détails de la version illisibles : {}", e.msg),
                }
            }
            json_res(Value::Object(m))
        }
        Err(e) => e500(e),
    }
}

// Watchlist Plex : disponible seulement avec Plex (Jellyfin n'a pas d'équivalent).
fn wl_item(kind: &Value, tmdb_id: &Value, title: &Value, year: &Value) -> watchlist::Item {
    watchlist::Item {
        tv: kind.as_str() == Some("tv"),
        tmdb_id: if truthy(Some(tmdb_id)) { js_str(tmdb_id) } else { String::new() },
        title: truthy(Some(title)).then(|| js_str(title)),
        year: truthy(Some(year)).then(|| js_str(year)),
    }
}

/// Le jeton à employer : le sien pour un invité (None tant qu'il n'a pas relié son compte), celui des réglages pour le propriétaire.
/// Un invité ne doit JAMAIS retomber sur le jeton du propriétaire.
fn wl_token(st: &AppState, me: &Option<Who>) -> Option<String> {
    match me.as_ref().and_then(|w| w.guest.as_ref()) {
        Some(g) => st.plexlinks.get(&g.id).map(|l| l.token),
        None => Some(st.c("plex.token")),
    }
}

/// Jeton d'invité refusé par Plex (accès retiré depuis son compte) : on délie, il pourra relier à nouveau.
fn wl_revoked(st: &AppState, me: &Option<Who>, e: &AppError) -> bool {
    let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) else { return false };
    if e.status != Some(401) {
        return false;
    }
    st.plexlinks.forget(&g.id);
    true
}

async fn wl_get(State(st): S, Extension(me): Me, q: Q) -> Response {
    let off = || json_res(json!({ "available": false }));
    if st.active_server() != Some("plex") {
        return off();
    }
    let Some(token) = wl_token(&st, &me) else { return off() };
    let it = wl_item(&json!(q.s("type")), &json!(q.s("tmdbId")), &json!(q.s("title")), &json!(q.s("year")));
    match watchlist::state(&token, &it).await {
        Ok((found, in_list)) => json_res(json!({ "available": true, "found": found, "inList": in_list })),
        Err(e) if wl_revoked(&st, &me, &e) => json_res(json!({ "available": false, "relink": true })),
        Err(e) => err(StatusCode::BAD_GATEWAY, e.msg),
    }
}

async fn wl_set(State(st): S, Extension(me): Me, Body(b): Body) -> Response {
    if st.active_server() != Some("plex") {
        return err(StatusCode::BAD_REQUEST, t("La watchlist n'existe qu'avec Plex."));
    }
    let Some(token) = wl_token(&st, &me) else { return err(StatusCode::BAD_REQUEST, t("Reliez d'abord votre compte Plex.")) };
    let it = wl_item(&b["type"], &b["tmdbId"], &b["title"], &b["year"]);
    if it.tmdb_id.is_empty() && it.title.is_none() {
        return err(StatusCode::BAD_REQUEST, t("Titre requis"));
    }
    match watchlist::set(&token, &it, truthy(b.get("on"))).await {
        Ok((found, in_list)) => json_res(json!({ "found": found, "inList": in_list })),
        Err(e) if wl_revoked(&st, &me, &e) => err(StatusCode::BAD_REQUEST, t("Reliez d'abord votre compte Plex.")),
        Err(e) => err(StatusCode::BAD_GATEWAY, e.msg),
    }
}

// Liaison du compte Plex d'un invité (le propriétaire, lui, a son jeton dans les réglages).
fn link_state(st: &AppState, link: Option<Link>) -> Value {
    json!({ "available": st.active_server() == Some("plex"), "linked": link.is_some(), "name": link.map(|l| l.name).unwrap_or_default() })
}

async fn plexlink_state(State(st): S, Extension(me): Me) -> Response {
    let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) else { return json_res(json!({ "available": false, "linked": false, "name": "" })) };
    json_res(link_state(&st, st.plexlinks.get(&g.id)))
}

async fn plexlink_start(State(st): S, Extension(me): Me) -> Response {
    let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) else { return err(StatusCode::BAD_REQUEST, t("Réservé aux invités.")) };
    if st.active_server() != Some("plex") {
        return err(StatusCode::BAD_REQUEST, t("La watchlist n'existe qu'avec Plex."));
    }
    match st.plexlinks.start(&g.id).await {
        Ok(url) => json_res(json!({ "url": url })),
        Err(e) => err(StatusCode::BAD_GATEWAY, tf("Erreur watchlist Plex : {msg}", &[("msg", &e.msg)])),
    }
}

async fn plexlink_check(State(st): S, Extension(me): Me) -> Response {
    let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) else { return err(StatusCode::BAD_REQUEST, t("Réservé aux invités.")) };
    match st.plexlinks.check(&g.id).await {
        Ok(Some(link)) => {
            copy_my_list(st.clone(), g.id.clone(), link.token.clone());
            json_res(link_state(&st, Some(link)))
        }
        Ok(None) => json_res(link_state(&st, st.plexlinks.get(&g.id))),
        Err(e) => err(StatusCode::BAD_GATEWAY, tf("Erreur watchlist Plex : {msg}", &[("msg", &e.msg)])),
    }
}

async fn plexlink_remove(State(st): S, Extension(me): Me) -> Response {
    let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) else { return err(StatusCode::BAD_REQUEST, t("Réservé aux invités.")) };
    st.plexlinks.forget(&g.id);
    json_res(link_state(&st, None))
}

/// À la liaison, « Ma liste » est recopiée dans la watchlist Plex, en arrière-plan. Rien n'est effacé : un titre que Plex ne
/// connaît pas reste affiché dans « Ma liste ».
fn copy_my_list(st: Arc<AppState>, guest_id: String, token: String) {
    tokio::spawn(async move {
        // du plus ancien au plus récent : la watchlist garde le même ordre
        for x in st.mylist.list(&guest_id).into_iter().rev().filter(|x| !x.copied) {
            if st.plexlinks.get(&guest_id).map(|l| l.token) != Some(token.clone()) {
                return; // délié entre-temps
            }
            let it = wl_item(&json!(x.kind), &json!(x.tmdb_id), &json!(x.title), &json!(x.year));
            if watchlist::set(&token, &it, true).await.is_ok() {
                st.mylist.mark_copied(&guest_id, &x.kind, &x.tmdb_id);
            }
        }
    });
}

// ------------------------------------------------------------------ releases

/// Une release telle qu'affichée dans l'interface.
fn describe(st: &AppState, r: &Release) -> Value {
    let total = estimate(st, r.size);
    let kind = if RE_S_E_RANGE.is_match(&r.name) { "partial" } else if RE_S_E.is_match(&r.name) { "episode" } else { "pack" };
    json!({
        "id": r.id, "title": r.name, "sizeGB": format!("{:.2}", r.size / 1024f64.powi(3)), "seeders": num(r.seeders),
        "quality": detect_quality(&r.name), "codec": detect_codec(&r.name), "lang": detect_lang(&r.name), "kind": kind,
        "estimatedSeconds": num(total.round()), "estimatedLabel": format_duration(total)
    })
}

fn estimate(st: &AppState, bytes: f64) -> f64 {
    (bytes / 1024f64.powi(3) * 8.0 * 1024.0) / st.cfg_num("downloadSpeedMbps", 100.0) + st.cfg_num("processingTimeSeconds", 120.0)
}

fn season_re(season: &str, episode: Option<&str>) -> Regex {
    let s = regex::escape(&pad2(season));
    match episode {
        Some(e) => Regex::new(&format!(r"(?i)s{s}e{}(?:[^0-9]|$)", regex::escape(&pad2(e)))).unwrap(),
        None => Regex::new(&format!(r"(?i)s{s}(?:[^0-9]|$)")).unwrap(),
    }
}

async fn series_overview(State(st): S, Extension(me): Me, q: Q) -> Response {
    let Some(tmdb_id) = q.get("tmdbId").map(String::from) else { return err(StatusCode::BAD_REQUEST, t("tmdbId requis")) };
    let lite = st.no_indexer() || me.as_ref().and_then(|w| w.guest.as_ref()).map(|g| !g.download).unwrap_or(false);
    let titles = uniq([q.get("title").map(String::from), q.get("originalTitle").map(String::from)]);
    let key = format!("tv:{}{}:{}", if lite { "lite:" } else { "" }, i18n::get_lang(), tmdb_id);
    let st2 = st.clone();
    res(st.cached(&key, 5 * 60 * 1000, async move { overview(&st2, &tmdb_id, &titles, lite).await }).await)
}

/// Ce que le bouton « Récupérer » prendrait pour cette saison.
fn plan_for(st: &AppState, releases: &[Release], s: &crate::tmdb::Season, plex_count: i64, plex_episodes: &[i64]) -> Value {
    if s.upcoming || (plex_count > 0 && plex_count >= s.aired) {
        return Value::Null;
    }
    let p = bundle::season_plan(releases, s.number, s.aired, s.episodes, plex_episodes);
    let items: Vec<Value> = p.releases.iter().map(|r| describe(st, r)).collect();
    let bytes: f64 = p.releases.iter().map(|r| r.size).sum();
    json!({ "kind": p.kind, "items": items, "missing": p.missing, "upcoming": p.upcoming, "bytes": num(bytes) })
}

/// Vue d'ensemble d'une série : pour chaque saison, l'indexeur (pack complet / épisodes / rien) et Plex.
/// lite = sans interroger l'indexeur (aucun n'est réglé, ou invité qui ne peut pas télécharger : seule la présence sur le serveur de médias compte).
async fn overview(st: &AppState, tmdb_id: &str, titles: &[String], lite: bool) -> Res<Value> {
    let tmdb_key = st.tmdb_key();
    let (details, releases, on_plex) = futures::join!(
        st.tmdb.tv_details(&tmdb_key, tmdb_id),
        async { if lite { Ok(vec![]) } else { st.list_series(tmdb_id).await } },
        async { st.media_seasons(titles, Some(tmdb_id)).await.ok() }
    );
    let (details, releases) = (details?, releases?);
    let mut packs: HashMap<i64, i64> = HashMap::new();
    let mut eps: HashMap<i64, BTreeSet<i64>> = HashMap::new();
    for r in &releases {
        let n = &r.name;
        // Intégrale « S01-S05 » : compte comme pack pour chaque saison couverte.
        if let Some(span) = RE_SPAN.captures(n) {
            let (a, z): (i64, i64) = (span[1].parse().unwrap_or(0), span[2].parse().unwrap_or(0));
            for k in a..=z {
                *packs.entry(k).or_default() += 1;
            }
            continue;
        }
        if let Some(ep) = RE_EP.captures(n) {
            if RE_S_E_RANGE.is_match(n) {
                continue; // plusieurs épisodes d'un coup : ignoré pour le décompte
            }
            eps.entry(ep[1].parse().unwrap_or(0)).or_default().insert(ep[2].parse().unwrap_or(0));
            continue;
        }
        if let Some(se) = RE_SEASON_ONLY.captures(n) {
            *packs.entry(se[1].parse().unwrap_or(0)).or_default() += 1;
        }
    }
    let plex_of = |n: i64| on_plex.as_ref().and_then(|o| o.seasons.get(&n).copied()).unwrap_or(0);
    // Saisons à moitié sur Plex : il faut les numéros des épisodes présents.
    let mut have_: HashMap<i64, Vec<i64>> = HashMap::new();
    for s in &details.seasons {
        let n = plex_of(s.number);
        if !lite && n > 0 && n < s.aired {
            have_.insert(s.number, st.have_episodes(titles, tmdb_id, s.number, s.aired).await);
        }
    }
    let seasons: Vec<Value> = details
        .seasons
        .iter()
        .map(|s| {
            let n_packs = packs.get(&s.number).copied().unwrap_or(0);
            let n_eps = eps.get(&s.number).map(|e| e.len() as i64).unwrap_or(0);
            let status = if n_packs > 0 { "complete" } else if s.episodes > 0 && n_eps >= s.aired && n_eps > 0 { "episodes" } else if n_eps > 0 { "partial" } else if s.upcoming { "upcoming" } else { "none" };
            let have = plex_of(s.number);
            json!({
                "number": s.number, "year": s.year, "episodes": s.episodes, "aired": s.aired, "ongoing": s.aired < s.episodes && !s.upcoming,
                "status": status, "packs": n_packs, "episodesFound": n_eps, "plexHave": have, "plexComplete": have > 0 && have >= s.aired,
                "plan": if lite { Value::Null } else { plan_for(st, &releases, s, have, have_.get(&s.number).map(|v| v.as_slice()).unwrap_or(&[])) }
            })
        })
        .collect();
    Ok(json!({ "seasons": seasons, "seriesOnPlex": on_plex.as_ref().map(|o| o.present).unwrap_or(false), "lite": lite }))
}

async fn search(State(st): S, q: Q) -> Response {
    let Some(title) = q.get("title").map(String::from) else { return err(StatusCode::BAD_REQUEST, t("Titre requis")) };
    match search_inner(&st, &q, &title).await {
        Ok(v) => json_res(v),
        Err(e) => e500(e),
    }
}

async fn search_inner(st: &AppState, q: &Q, title: &str) -> Res<Value> {
    let is_tv = q.get("type") == Some("tv");
    let tmdb_id = q.get("tmdbId").map(String::from);
    let season = q.get("season").map(String::from);
    let episode = q.get("episode").map(String::from);
    let titles = uniq([Some(title.to_string()), q.get("originalTitle").map(String::from)]);
    let opts = Opts { kind_tv: is_tv, season: season.clone(), episode: episode.clone(), tmdb_id: tmdb_id.clone() };
    let (mut releases, _) = st.releases_of(&titles, q.get("year"), &opts).await?;
    if is_tv {
        if let Some(sn) = &season {
            let se = season_re(sn, None);
            releases.retain(|r| se.is_match(&r.name));
            if let Some(ep) = &episode {
                let re = season_re(sn, Some(ep));
                releases.retain(|r| re.is_match(&r.name));
            }
        }
    }
    // Résumé de la saison (avant filtre de résolution) : packs, épisodes isolés, épisodes diffusés.
    let whole_season = is_tv && season.is_some() && episode.is_none();
    let mut summary: Option<Map<String, Value>> = None;
    if whole_season {
        let packs = releases.iter().filter(|r| !RE_S_E.is_match(&r.name)).count();
        let mut eps: Vec<i64> = releases.iter().filter(|r| RE_S_E.is_match(&r.name) && !RE_S_E_RANGE.is_match(&r.name)).filter_map(|r| RE_S_E_NUM.captures(&r.name).and_then(|m| m[1].parse().ok())).collect::<BTreeSet<i64>>().into_iter().collect();
        eps.sort();
        let info = match &tmdb_id {
            Some(id) => st.tmdb.season_info(&st.tmdb_key(), id, season.as_deref().unwrap()).await.ok(), // facultatif
            None => None,
        };
        let get = |k: &str| info.as_ref().map(|i| as_i64(&i[k]).unwrap_or(0)).unwrap_or(0);
        let mut m = Map::new();
        m.insert("packs".into(), json!(packs));
        m.insert("episodes".into(), json!(eps));
        m.insert("total".into(), json!(get("total")));
        m.insert("aired".into(), json!(get("aired")));
        summary = Some(m);
    }
    let season_releases = releases.clone(); // toute la saison, avant les filtres Plex et résolution

    // Saison partiellement sur Plex : on écarte les épisodes déjà présents (par NUMÉRO, pas par nombre).
    if whole_season {
        let sm = summary.as_ref().unwrap();
        let expected = { let a = as_i64(&sm["aired"]).unwrap_or(0); if a != 0 { a } else { as_i64(&sm["total"]).unwrap_or(0) } };
        let q2 = Query { titles: titles.clone(), tv: true, tmdb_id: tmdb_id.clone(), season: season.clone(), expected_episodes: Some(expected.to_string()), ..Default::default() };
        let have: Vec<i64> = st.media_check(&q2).await.ok().and_then(|m| m.get("haveEpisodes").and_then(|h| h.as_array().map(|a| a.iter().filter_map(as_i64).collect()))).unwrap_or_default(); // Plex facultatif ici
        if !have.is_empty() && q.get("owned").is_some() {
            // pour remplacer : on montre tout, épisodes déjà présents compris
            summary.as_mut().unwrap().insert("onPlex".into(), json!(have));
            summary.as_mut().unwrap().insert("all".into(), json!(true));
        } else if !have.is_empty() {
            let covered = |n: &str| -> bool {
                if let Some(r) = RE_RANGE.captures(n) {
                    let (a, z): (i64, i64) = (r[1].parse().unwrap_or(0), r[2].parse().unwrap_or(0));
                    return (a..=z).all(|k| have.contains(&k));
                }
                RE_S_E_NUM.captures(n).and_then(|m| m[1].parse::<i64>().ok()).map(|e| have.contains(&e)).unwrap_or(false)
            };
            let before = releases.len();
            releases.retain(|r| !covered(&r.name));
            let sm = summary.as_mut().unwrap();
            sm.insert("onPlex".into(), json!(have));
            sm.insert("hidden".into(), json!(before - releases.len()));
        }
    }

    // Résolution : 1080p en priorité absolue ; sinon, seulement les 4K ; sinon tout ce qui reste.
    // Une version sans aucune source ne compte pas s'il en existe une vivante.
    let alive = crate::release::alive_in(&releases);
    if releases.iter().any(|r| has(&r.name, &RE_1080) && alive(r)) {
        releases.retain(|r| has(&r.name, &RE_1080));
    } else if releases.iter().any(|r| has(&r.name, &RE_4K) && alive(r)) {
        releases.retain(|r| has(&r.name, &RE_4K));
    }
    let is_pack = |r: &Release| whole_season && !RE_S_E.is_match(&r.name);
    // Saison demandée : les packs complets d'abord. Puis la langue (français avant VOSTFR),
    // puis les versions qui ont des sources, puis AV1 > H265 > H264, puis le nombre de sources.
    releases.sort_by(|a, b| {
        (is_pack(b) as i32).cmp(&(is_pack(a) as i32)).then_with(|| lang_rank(&a.name).cmp(&lang_rank(&b.name))).then_with(|| alive(b).cmp(&alive(a))).then_with(|| codec_rank(&b.name).cmp(&codec_rank(&a.name))).then_with(|| b.seeders.partial_cmp(&a.seeders).unwrap_or(std::cmp::Ordering::Equal))
    });
    let results: Vec<Value> = releases
        .iter()
        .take(if is_tv { 60 } else { 15 })
        .map(|r| {
            let mut d = describe(st, r);
            if !is_tv {
                d["kind"] = json!("film");
            }
            d
        })
        .collect();

    // Aucun pack pour la saison : on propose tous les épisodes en un clic.
    let mut bundle_out = Value::Null;
    if whole_season && !releases.iter().any(|r| is_pack(r)) {
        let sm = summary.as_ref().unwrap();
        let on_plex: Vec<i64> = sm.get("onPlex").filter(|_| !sm.contains_key("all")).and_then(|o| o.as_array()).map(|a| a.iter().filter_map(as_i64).collect()).unwrap_or_default();
        let b = bundle::season_bundle(&season_releases, as_i64(&sm["aired"]).unwrap_or(0), as_i64(&sm["total"]).unwrap_or(0), &on_plex);
        if !b.items.is_empty() && b.wanted.len() > 1 {
            let bytes: f64 = b.items.iter().map(|x| x.0.size).sum();
            bundle_out = json!({
                "items": b.items.iter().map(|x| { let mut d = describe(st, &x.0); d["episodes"] = json!(x.1); d }).collect::<Vec<_>>(),
                "episodes": b.wanted.len() - b.missing.len(), "missing": b.missing, "upcoming": b.upcoming,
                "sizeGB": format!("{:.2}", bytes / 1024f64.powi(3)), "estimatedLabel": format_duration(estimate(st, bytes))
            });
        }
    }
    Ok(json!({ "releases": results, "summary": summary.map(Value::Object), "bundle": bundle_out }))
}

async fn download(State(st): S, Extension(me): Me, Body(b): Body) -> Response {
    if !truthy(b.get("releaseId")) {
        return err(StatusCode::BAD_REQUEST, t("releaseId requis"));
    }
    let id = js_str(&b["releaseId"]);
    // « Remplacer ma version » (propriétaire) : l'ancienne sera échangée par le Rangement quand ce téléchargement sera arrivé.
    let replace = match b.get("replace").filter(|r| r.is_object()) {
        None => None,
        Some(_) if is_guest(&me) => return err(StatusCode::FORBIDDEN, t("Réservé au propriétaire de l'application.")),
        Some(r) => {
            let (kind, tmdb) = (js_str(&r["type"]), js_str(&r["id"]).parse::<u64>().unwrap_or(0));
            if !matches!(kind.as_str(), "movie" | "tv") || tmdb == 0 {
                return err(StatusCode::BAD_REQUEST, t("id, type et title requis"));
            }
            let Some(rg) = st.rangement.get().cloned() else { return err(StatusCode::CONFLICT, t("Remplacement impossible : le Rangement est désactivé.")) };
            if !crate::rangement::api::can_replace(&*rg.cfg.read().await) {
                return err(StatusCode::CONFLICT, t("Remplacement impossible : le Rangement est en Simulation, sans dossier d'arrivée, ou renomme les fichiers."));
            }
            Some((rg, kind == "tv", tmdb, js_str(&r["title"])))
        }
    };
    let r: Res<Value> = async {
        let buf = st.torznab.get_release_file(&id).await?;
        let order = match &replace {
            None => None,
            Some((_, tv, tmdb_id, titre)) => {
                let (hash, noms) = (crate::qbit::info_hash(&buf)?, crate::qbit::torrent_names(&buf));
                let Some(hash) = hash.filter(|_| !noms.is_empty()) else { return Err(AppError::new(t("fichier .torrent illisible"))) };
                Some(crate::rangement::orders::Order { id: hash, noms, tv: *tv, tmdb_id: *tmdb_id, titre: titre.clone(), t: crate::rangement::api::now(), motif: String::new(), echecs: 0 })
            }
        };
        let ok = st.dl.add(&st.dl_conf(), &buf, &format!("release-{id}.torrent")).await?;
        let Some(ok) = ok else { return Err(AppError::new(tf("{client} a refusé le fichier", &[("client", &st.dl_conf().kind.label())]))) };
        if let (Some((rg, ..)), Some(o)) = (&replace, order) {
            rg.orders.add(o);
        }
        let (name, size) = st.torznab.release_info(&id);
        // Le titre concerné, si la page le dit : une demande d'invité sait alors qu'il est en route.
        let title = b.get("item").filter(|_| replace.is_none()).and_then(|i| {
            let (kind, id) = (js_str(&i["type"]), js_str(&i["id"]));
            (matches!(kind.as_str(), "movie" | "tv") && DIGITS.is_match(&id)).then(|| format!("{kind}{id}"))
        });
        let mut entry = json!({ "key": title, "name": name, "size": num(size), "source": if is_guest(&me) { "invité" } else { "manuel" }, "status": if ok == crate::qbit::Added::Duplicate { "duplicate" } else { "added" } });
        if let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) {
            entry["by"] = json!(g.name);
        }
        // `by` vient avant `status` dans l'ancienne version : l'ordre des champs n'a pas d'importance pour l'interface.
        if let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) {
            if ok != crate::qbit::Added::Duplicate {
                let body = format!("{} : {}", g.name, entry["name"].as_str().unwrap_or(""));
                st.pushes.owner(Event::Download, Note { title: t("Téléchargement lancé"), body, url: "/#history" });
            }
        }
        st.log_sent(entry);
        if let Some(key) = title {
            if key.starts_with("movie") {
                st.watcher().mark_sent(&key, &name, &[]);
            }
            if !is_guest(&me) {
                let (st, but) = (st.clone(), js_str(&b["request"]));
                tokio::spawn(async move { close_sent(&st, &key, &but).await });
            }
        }
        Ok(json!({ "ok": true, "duplicate": ok == crate::qbit::Added::Duplicate }))
    }
    .await;
    res(r)
}

async fn qbit_status(State(st): S, Extension(me): Me) -> Response {
    match st.dl.active(&st.dl_conf(), is_guest(&me)).await {
        Ok(items) => json_res(json!({ "torrents": items })),
        Err(e) => e500(e),
    }
}

async fn history(State(st): S) -> Response {
    json_res(json!({ "items": st.history.list() }))
}

// ------------------------------------------------------------------ suivi automatique + alertes

async fn alerts(State(st): S) -> Response {
    json_res(json!({ "items": st.alerts().list().await }))
}

async fn alerts_dismiss(State(st): S, Body(b): Body) -> Response {
    if truthy(b.get("all")) {
        st.alerts().dismiss_all().await;
    } else if let Some(k) = b["key"].as_str().filter(|k| !k.is_empty()) {
        st.alerts().dismiss(k);
    } else {
        return err(StatusCode::BAD_REQUEST, "key".into());
    }
    json_res(json!({ "items": st.alerts().list().await }))
}

async fn watch_list(State(st): S) -> Response {
    json_res(st.watcher().list())
}

async fn watch_add(State(st): S, Body(b): Body) -> Response {
    if !truthy(b.get("id")) || !matches!(b["type"].as_str(), Some("movie") | Some("tv")) || !truthy(b.get("title")) {
        return err(StatusCode::BAD_REQUEST, t("id, type et title requis"));
    }
    match st.watcher().add(&b).await {
        Ok(()) => {
            st.alerts().invalidate();
            json_res(st.watcher().list())
        }
        Err(e) => e500(e),
    }
}

async fn watch_item(State(st): S, Path(key): Path<String>, Body(b): Body) -> Response {
    if !st.watcher().set_item(&key, &b) {
        return err(StatusCode::NOT_FOUND, t("Introuvable"));
    }
    st.alerts().invalidate();
    json_res(st.watcher().list())
}

async fn watch_fetch(State(st): S, Path(key): Path<String>) -> Response {
    let Some(got) = st.watcher().fetch(&key).await else {
        return err(StatusCode::CONFLICT, t("Une vérification est en cours, réessayez dans un instant."));
    };
    st.alerts().invalidate();
    let mut v = st.watcher().list();
    v["downloaded"] = json!(got);
    if got == 0 {
        v["problem"] = json!(st.watcher().note(&key)); // rien n'est parti : l'écran dit pourquoi
    }
    json_res(v)
}

async fn watch_remove(State(st): S, Path(key): Path<String>) -> Response {
    st.watcher().remove(&key);
    st.requests.unfollowed(&key);
    st.alerts().invalidate();
    json_res(st.watcher().list())
}

async fn watch_prefs(State(st): S, Body(b): Body) -> Response {
    st.watcher().set_prefs(&b);
    st.forget_checks();
    json_res(st.watcher().list())
}

async fn watch_enabled(State(st): S, Body(b): Body) -> Response {
    st.watcher().set_enabled(truthy(b.get("enabled")));
    json_res(st.watcher().list())
}

async fn watch_run(State(st): S) -> Response {
    st.watcher().run_once(true).await;
    json_res(st.watcher().list())
}

// ------------------------------------------------------------------ journal des sessions du propriétaire

/// { on } : l'activer ou non. { events: [{ ago, k, d }] } : ce que la page a vu (ignoré s'il est coupé).
async fn journal_write(State(st): S, headers: axum::http::HeaderMap, Body(b): Body) -> Response {
    if let Some(on) = b["on"].as_bool() {
        st.config.write().unwrap()["sessionLog"] = json!(on);
        if let Err(e) = st.save_config() {
            return err(StatusCode::INTERNAL_SERVER_ERROR, tf("Écriture de la configuration impossible : {msg}", &[("msg", &e)]));
        }
    }
    let on = st.logs_sessions();
    if let Some(l) = b["events"].as_array().filter(|_| on) {
        let agent = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
        let events: Vec<_> = l.iter().take(200).map(|e| (e["ago"].as_i64().unwrap_or(0), js_str(&e["k"]), js_str(&e["d"]))).collect();
        st.journal.add(crate::journal::device(agent), &events);
    }
    json_res(json!({ "on": on }))
}

async fn journal_read(State(st): S) -> Response {
    let h = [(header::CONTENT_TYPE, "text/plain; charset=utf-8"), (header::CONTENT_DISPOSITION, "attachment; filename=\"findarr-sessions.txt\""), (header::CACHE_CONTROL, "no-store")];
    (h, st.journal.text()).into_response()
}

async fn journal_clear(State(st): S) -> Response {
    st.journal.clear();
    json_res(json!({ "on": st.logs_sessions() }))
}

// ------------------------------------------------------------------ demandes des invités + « Ma liste »

static TMDB_IMG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^https://image\.tmdb\.org/[A-Za-z0-9_./-]{1,200}$").unwrap());
static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]{1,10}$").unwrap());
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]{4}$").unwrap());

/// Titre demandé / gardé : { type, tmdbId, title, year, poster } vérifiés, ou None s'il manque l'essentiel.
fn checked(b: &Value) -> Option<(String, String, String, String, String)> {
    let kind = match b["type"].as_str() { Some("tv") => "tv", Some("movie") => "movie", _ => return None };
    let id = js_str(&b["id"]);
    let id = DIGITS.is_match(&id).then_some(id)?;
    let title: String = js_str(&b["title"]).trim().chars().take(200).collect();
    if title.is_empty() {
        return None;
    }
    let year = { let y = js_str(&b["year"]); if YEAR.is_match(&y) { y } else { String::new() } };
    let poster = { let p = js_str(&b["poster"]); if TMDB_IMG.is_match(&p) { p } else { String::new() } };
    Some((kind.into(), id, title, year, poster))
}

async fn requests_add(State(st): S, Extension(me): Me, Body(b): Body) -> Response {
    let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) else { return err(StatusCode::BAD_REQUEST, t("Seuls les invités font des demandes.")) };
    let Some((kind, tmdb_id, title, year, poster)) = checked(&b) else { return err(StatusCode::BAD_REQUEST, t("id, type et title requis")) };
    let note: String = js_str(&b["note"]).trim().chars().take(200).collect();
    // Une saison choisie par l'invité ; sinon, si la série est déjà en partie sur le serveur, les saisons qui y manquent aujourd'hui.
    let mut seasons: Vec<i64> = if kind == "tv" { b["seasons"].as_array().map(|a| a.iter().filter_map(as_i64).filter(|n| (1..=999).contains(n)).take(50).collect()).unwrap_or_default() } else { vec![] };
    seasons.sort();
    seasons.dedup();
    if kind == "tv" && st.active_server().is_some() {
        if let Ok(Ok((present, missing))) = tokio::time::timeout(std::time::Duration::from_secs(6), st.missing_seasons(&title, &tmdb_id)).await {
            seasons.retain(|n| missing.contains(n));
            if seasons.is_empty() && present {
                seasons = missing;
            }
        }
    }
    let label = requests::with_seasons(&if year.is_empty() { title.clone() } else { format!("{title} ({year})") }, &seasons);
    let mut text = tf("{name} demande {title}.", &[("name", &g.name), ("title", &label)]);
    if !note.is_empty() {
        text = format!("{text} « {note} »");
    }
    match st.requests.add(NewRequest { kind, tmdb_id, title, year, poster, note, seasons }, &g.id, &g.name) {
        requests::Added::Full => err(StatusCode::TOO_MANY_REQUESTS, tf("Trop de demandes en attente ({n} maximum).", &[("n", &requests::MAX_PENDING)])),
        requests::Added::Done { duplicate } => {
            if !duplicate {
                st.pushes.owner(Event::Request, Note { title: t("Nouvelle demande"), body: text, url: "/#requests" });
            }
            json_res(json!({ "ok": true, "duplicate": duplicate }))
        }
    }
}

async fn requests_mine(State(st): S, Extension(me): Me) -> Response {
    json_res(json!({ "items": me.as_ref().and_then(|w| w.guest.as_ref()).map(|g| st.requests.mine(&g.id)).unwrap_or_default() }))
}

/// L'invité a vu les réponses à ses demandes : elles ne lui sont plus annoncées.
async fn requests_seen(State(st): S, Extension(me): Me, Body(b): Body) -> Response {
    let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) else { return json_res(json!({ "items": [] })) };
    st.requests.seen(&g.id, &b["items"]);
    json_res(json!({ "items": st.requests.mine(&g.id) }))
}

async fn requests_list(State(st): S) -> Response {
    // Les titres arrivés sur le serveur de médias sortent de la liste (au plus une vérification par minute, et sans bloquer longtemps).
    if st.requests.sweep_due(60) {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(4), st.sweep_requests()).await;
    }
    requests_view(&st)
}

/// Une demande n'est pas recherchée deux fois chez l'indexeur en moins de 30 minutes (sauf « Vérifier maintenant »).
const CHECK_MS: u64 = 30 * 60 * 1000;

fn check_key(st: &AppState, r: &crate::requests::Request) -> String {
    format!("req:{}:{}:{:?}:{}", i18n::get_lang(), r.key(), r.seasons, st.watcher().asks(&r.key()))
}

/// Les demandes, avec ce que le suivi automatique dit des titres qui lui sont confiés, et la dernière vérification si elle est récente.
fn requests_view(st: &AppState) -> Response {
    let items: Vec<Value> = st
        .requests
        .list()
        .iter()
        .map(|r| {
            let mut v = json!(r);
            if r.status == "follow" {
                v["note"] = json!(st.watcher().note(&r.key()));
            }
            if let Some(mut c) = Some(r).filter(|r| r.open()).and_then(|r| st.known(&check_key(st, r), CHECK_MS)) {
                c["paused"] = json!(!st.watcher().enabled());
                v["check"] = c;
            }
            v
        })
        .collect();
    json_res(json!({ "items": items }))
}

/// Ce titre est-il disponible maintenant ? Avec la version à prendre, pour répondre à la demande sans ouvrir la fiche.
/// ?fresh=1 : redemander à l'indexeur même si la réponse est récente.
async fn requests_check(State(st): S, Path(id): Path<String>, q: Q) -> Response {
    let Some(r) = st.requests.get(&id) else { return err(StatusCode::NOT_FOUND, t("Introuvable")) };
    res(availability(&st, &r, if q.get("fresh").is_some() { 0 } else { CHECK_MS }).await)
}

/// Ce qui est demandé est-il disponible, et que faut-il prendre ? Une réponse de moins de `ttl` ms est reprise telle quelle.
pub(crate) async fn availability(st: &Arc<AppState>, r: &requests::Request, ttl: u64) -> Res<Value> {
    let (want, key) = (st.watcher().asks(&r.key()), check_key(st, r));
    let (st2, r) = (st.clone(), r.clone());
    let mut v = st
        .cached(&key, ttl, async move {
            let f = demand::check(&st2, &r).await?;
            let bytes: f64 = f.items.iter().map(|x| x.size).sum();
            Ok(json!({
                "state": f.state, "items": f.items.iter().map(|x| describe(&st2, x)).collect::<Vec<_>>(), "sizeGB": format!("{:.2}", bytes / 1024f64.powi(3)),
                "episodes": f.episodes, "missing": f.missing, "more": f.more, "low": f.low, "cam": f.cam,
                "date": f.date, "originalTitle": f.original, "want": want, "at": now_ms()
            }))
        })
        .await?;
    v["paused"] = json!(!st.watcher().enabled());
    if v["state"] == "noindexer" {
        st.cache.lock().unwrap().shift_remove(&key); // dès qu'un indexeur est réglé, on regarde pour de vrai
    }
    Ok(v)
}

// ------------------------------------------------------------------ nouvelles saisons des séries de la bibliothèque

async fn seasons_list(State(st): S) -> Response {
    json_res(st.seasons_view())
}

/// « Vérifier maintenant » : le passage continue en arrière-plan, la page regarde où il en est.
async fn seasons_run(State(st): S) -> Response {
    let s = st.clone();
    tokio::spawn(async move { s.look_for_seasons().await });
    let mut v = st.seasons_view();
    v["running"] = v["on"].clone(); // il vient de partir
    json_res(v)
}

/// { hide: true | false } : « Ça ne m'intéresse pas » et son contraire. { follow: true } : suivre la série à partir de sa dernière saison.
async fn seasons_set(State(st): S, Path(id): Path<String>, Body(b): Body) -> Response {
    let done = if b["follow"] == true {
        if !st.watcher().enabled() {
            return err(StatusCode::CONFLICT, t("Le téléchargement automatique est en pause : réactivez-le dans l'onglet Calendrier."));
        }
        match st.follow_seasons(&id).await {
            Ok(done) => done,
            Err(e) => return e500(e),
        }
    } else {
        st.seasons.hide(&id, b["hide"] == true)
    };
    if !done {
        return err(StatusCode::NOT_FOUND, t("Introuvable"));
    }
    st.alerts().invalidate();
    json_res(st.seasons_view())
}

/// Ce qui est disponible maintenant pour une série (null : plus rien à proposer, elle est déjà sur le serveur ou en route).
async fn seasons_check(State(st): S, Path(id): Path<String>) -> Response {
    match st.check_seasons(&id, CHECK_MS).await {
        Ok(v) => json_res(v.map_or(Value::Null, |x| x.0)),
        Err(e) => e500(e),
    }
}

/// Le propriétaire vient de lancer un téléchargement depuis la fiche d'un titre : les demandes qui n'attendaient que lui sont traitées,
/// sans qu'il ait à revenir le dire. `but` : la demande dont l'écran s'occupe lui-même.
async fn close_sent(st: &Arc<AppState>, key: &str, but: &str) {
    for r in st.requests.list().into_iter().filter(|r| r.open() && r.key() == key && r.id != but) {
        let done = r.kind == "movie" || matches!(demand::scope(st, &r).await, Ok(s) if s.all_sent() && !(r.status == "follow" && s.ongoing()));
        if done {
            answer(st, &r.id, "done", false);
        }
    }
}

async fn requests_set(State(st): S, Path(id): Path<String>, Body(b): Body) -> Response {
    let status = js_str(&b["status"]);
    let mut added = false;
    if status == "follow" {
        let Some(r) = st.requests.get(&id) else { return err(StatusCode::NOT_FOUND, t("Introuvable")) };
        if !st.watcher().enabled() {
            if r.status == "follow" {
                return requests_view(&st);
            }
            return err(StatusCode::CONFLICT, t("Le téléchargement automatique est en pause : réactivez-le dans l'onglet Calendrier."));
        }
        // Série : à partir de la première saison à compléter, sans reprendre les épisodes qui viennent de partir au téléchargement.
        let (mut season, mut grabbed) = (r.seasons.iter().min().copied(), vec![]);
        if r.kind == "tv" {
            match demand::scope(&st, &r).await {
                Ok(s) => (season, grabbed) = (s.since().or(season), s.sent_tags()),
                Err(e) => return e500(e),
            }
        }
        // (un nombre, comme pour un titre suivi depuis le calendrier)
        let item = json!({ "id": r.tmdb_id.parse::<i64>().map(|n| json!(n)).unwrap_or(json!(r.tmdb_id)), "type": r.kind, "title": r.title, "year": r.year, "poster": r.poster, "season": season, "grabbed": grabbed });
        match st.watcher().follow(&item).await {
            Ok(new) => added = new,
            Err(e) => return e500(e),
        }
        st.alerts().invalidate();
        if r.status == "follow" {
            return requests_view(&st);
        }
    }
    if !answer(&st, &id, &status, added) {
        return err(StatusCode::NOT_FOUND, t("Introuvable"));
    }
    requests_view(&st)
}

/// Change l'état d'une demande, avec tout ce que ça entraîne : suivi automatique, message aux invités. Faux si elle n'existe pas.
/// `added` : le titre vient d'être ajouté au suivi pour elle.
fn answer(st: &Arc<AppState>, id: &str, status: &str, added: bool) -> bool {
    let Some(before) = st.requests.set_status(id, status) else { return false };
    if added {
        st.requests.set_followed(id);
    }
    if before.status == "follow" && status != "done" {
        unfollow(st, &before);
    }
    // Les invités ne sont prévenus que pour une demande encore ouverte (pas quand on rouvre puis referme une demande déjà traitée).
    if before.open() && status != "pending" {
        let (st, status) = (st.clone(), status.to_string());
        tokio::spawn(async move {
            // Une série suivie ne reprend pas ce qui vient d'être envoyé à la main.
            if status == "done" && before.kind == "tv" && demand::under_way(&st, &before) {
                if let Ok(s) = demand::scope(&st, &before).await {
                    st.watcher().mark_sent(&before.key(), "", &s.sent_tags());
                }
            }
            tell_outcome(&st, before, &status).await
        });
    }
    true
}

/// Une demande suivie est refusée, supprimée ou remise en attente : le titre ne doit plus se télécharger tout seul, sauf si le propriétaire
/// le suivait déjà lui-même ou si une autre demande compte dessus.
fn unfollow(st: &AppState, r: &requests::Request) {
    if r.followed && !st.requests.hand_over(&r.key()) {
        st.watcher().remove(&r.key());
        st.alerts().invalidate();
    }
}

/// Ce qu'on dit aux invités quand le propriétaire répond à leur demande.
async fn tell_outcome(st: &AppState, r: requests::Request, status: &str) {
    let name = r.label();
    if status == "declined" {
        return st.tell_requesters(&r, t("Demande refusée"), tf("Votre demande « {title} » a été refusée.", &[("title", &name)]));
    }
    let under_way = demand::under_way(st, &r);
    if status == "follow" {
        let text = if under_way {
            tf("« {title} » : ce qui est déjà sorti arrive, la suite sera téléchargée automatiquement.", &[("title", &name)])
        } else {
            tf("« {title} » sera téléchargé automatiquement dès que possible.", &[("title", &name)])
        };
        return st.tell_requesters(&r, t("Demande acceptée"), text);
    }
    if st.arrived(std::slice::from_ref(&r)).await == [true] {
        st.tell_requesters(&r, t("C'est disponible !"), tf("{title} est maintenant sur {srv}.", &[("title", &name)]));
    } else {
        st.requests.wait_arrival(&r.id);
        let text = if under_way {
            tf("« {title} » est en cours de téléchargement.", &[("title", &name)])
        } else {
            tf("Votre demande « {title} » a été traitée.", &[("title", &name)])
        };
        st.tell_requesters(&r, t("Demande acceptée"), text);
    }
}

async fn requests_remove(State(st): S, Path(id): Path<String>) -> Response {
    let before = st.requests.get(&id);
    if !st.requests.remove(&id) {
        return err(StatusCode::NOT_FOUND, t("Introuvable"));
    }
    if let Some(r) = before.filter(|r| r.status == "follow") {
        unfollow(&st, &r);
    }
    requests_view(&st)
}

// ------------------------------------------------------------------ notifications

/// Sous quel nom les appareils de la personne connectée sont rangés.
fn device_owner(me: &Option<crate::auth::Who>) -> String {
    me.as_ref().and_then(|w| w.guest.as_ref()).map(|g| g.id.clone()).unwrap_or_else(|| pushes::OWNER.to_string())
}

fn notify_state(st: &AppState, me: &Option<crate::auth::Who>) -> Value {
    let mut v = json!({ "key": st.pushes.public_key(), "endpoints": st.pushes.endpoints(&device_owner(me)) });
    // Les réglages (Home Assistant, ntfy, Discord) ne concernent que le propriétaire.
    if !is_guest(me) {
        v["settings"] = st.pushes.public_settings();
    }
    v
}

async fn notify_get(State(st): S, Extension(me): Me) -> Response {
    json_res(notify_state(&st, &me))
}

async fn notify_settings(State(st): S, Extension(me): Me, Body(b): Body) -> Response {
    if let Err(field) = st.pushes.set_settings(&b) {
        return err(StatusCode::BAD_REQUEST, tf("Valeur invalide : {field}", &[("field", &field)]));
    }
    json_res(notify_state(&st, &me))
}

async fn notify_subscribe(State(st): S, Extension(me): Me, Body(b): Body) -> Response {
    if !st.pushes.subscribe(&device_owner(&me), &b["subscription"]) {
        return err(StatusCode::BAD_REQUEST, t("Cet appareil ne peut pas être inscrit aux notifications."));
    }
    json_res(notify_state(&st, &me))
}

async fn notify_unsubscribe(State(st): S, Extension(me): Me, Body(b): Body) -> Response {
    st.pushes.unsubscribe(&device_owner(&me), &js_str(&b["endpoint"]));
    json_res(notify_state(&st, &me))
}

/// Essai : aux appareils de la personne connectée et, pour le propriétaire, à ses canaux. Dit ce qui a marché.
async fn notify_test(State(st): S, Extension(me): Me) -> Response {
    let note = Note { title: t("Essai"), body: t("Les notifications fonctionnent."), url: "/" };
    let (sent, errors) = st.pushes.send_devices(&device_owner(&me), &note).await;
    let mut channels = vec![];
    if !is_guest(&me) {
        for (name, r) in st.pushes.send_channels(&note).await {
            channels.push(json!({ "name": name, "ok": r.is_ok(), "error": r.err() }));
        }
    }
    json_res(json!({ "devices": sent, "failed": errors.len(), "channels": channels }))
}

// « Ma liste » : un invité sans compte Plex relié garde des titres pour plus tard. Chacun ne voit que la sienne.
async fn mylist_list(State(st): S, Extension(me): Me) -> Response {
    json_res(json!({ "items": me.as_ref().and_then(|w| w.guest.as_ref()).map(|g| st.mylist.list(&g.id)).unwrap_or_default() }))
}

async fn mylist_add(State(st): S, Extension(me): Me, Body(b): Body) -> Response {
    let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) else { return err(StatusCode::BAD_REQUEST, t("Seuls les invités ont une liste.")) };
    let Some((kind, tmdb_id, title, year, poster)) = checked(&b) else { return err(StatusCode::BAD_REQUEST, t("id, type et title requis")) };
    match st.mylist.add(&g.id, Saved { kind, tmdb_id, title, year, poster, at: String::new(), copied: false }) {
        mylist::Added::Full => err(StatusCode::TOO_MANY_REQUESTS, tf("Votre liste est pleine ({n} titres maximum).", &[("n", &mylist::MAX)])),
        mylist::Added::Duplicate => json_res(json!({ "ok": true, "duplicate": true })),
        mylist::Added::Ok => json_res(json!({ "ok": true, "duplicate": false })),
    }
}

async fn mylist_remove(State(st): S, Extension(me): Me, Path((kind, id)): Path<(String, String)>) -> Response {
    let Some(g) = me.as_ref().and_then(|w| w.guest.as_ref()) else { return err(StatusCode::BAD_REQUEST, t("Seuls les invités ont une liste.")) };
    json_res(json!({ "ok": true, "removed": st.mylist.remove(&g.id, &kind, &id) }))
}

#[allow(dead_code)]
fn _unused(_: plex::SeasonsOnServer) {}
