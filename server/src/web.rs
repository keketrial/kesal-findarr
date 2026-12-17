//! Interface web : servie par ce même programme (un seul fichier, un seul port). Les fichiers sont dans le programme ;
//! STATIC_DIR permet d'en servir d'autres depuis le disque (développement).
use crate::state::AppState;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;
use std::sync::Arc;

#[derive(RustEmbed)]
#[folder = "ui/"]
struct Ui;

fn load(st: &AppState, path: &str) -> Option<(Vec<u8>, Option<String>)> {
    if let Some(dir) = &st.static_dir {
        if path.split('/').any(|p| p == ".." || p.is_empty() && !path.is_empty()) {
            return None;
        }
        let file = dir.join(path);
        return std::fs::read(&file).ok().map(|d| (d, None));
    }
    Ui::get(path).map(|f| (f.data.into_owned(), Some(hex::encode(f.metadata.sha256_hash()))))
}

pub async fn serve(State(st): State<Arc<AppState>>, method: Method, uri: Uri, headers: HeaderMap) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "application/json; charset=utf-8")], format!("{{\"error\":{}}}", serde_json::to_string(&crate::i18n::t("Introuvable")).unwrap())).into_response();
    }
    let raw = uri.path().trim_start_matches('/');
    let path = percent_encoding::percent_decode_str(raw).decode_utf8_lossy().into_owned();
    let path = if path.is_empty() { "index.html".to_string() } else { path };
    // Fichier demandé, sinon la page d'accueil (l'interface gère ses propres adresses).
    let (name, found) = match load(&st, &path) {
        Some(f) => (path.clone(), f),
        None => match load(&st, "index.html") {
            Some(f) => ("index.html".to_string(), f),
            None => return (StatusCode::NOT_FOUND, "Interface non installée").into_response(),
        },
    };
    let (data, etag) = found;
    let mut resp_headers = HeaderMap::new();
    let mime = mime_guess::from_path(&name).first_or_octet_stream();
    resp_headers.insert(header::CONTENT_TYPE, HeaderValue::from_str(mime.as_ref()).unwrap_or(HeaderValue::from_static("application/octet-stream")));
    if name.ends_with("index.html") {
        resp_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    } else {
        resp_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=0"));
    }
    if let Some(tag) = etag {
        let quoted = format!("\"{tag}\"");
        if headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(quoted.as_str()) {
            return (StatusCode::NOT_MODIFIED, resp_headers).into_response();
        }
        if let Ok(v) = HeaderValue::from_str(&quoted) {
            resp_headers.insert(header::ETAG, v);
        }
    }
    if method == Method::HEAD {
        return (StatusCode::OK, resp_headers).into_response();
    }
    (StatusCode::OK, resp_headers, data).into_response()
}
