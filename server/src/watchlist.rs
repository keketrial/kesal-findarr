//! Watchlist Plex (« À voir ») : elle vit chez plex.tv, pas sur votre serveur. On y accède avec le token du compte Plex.
//!   retrouver le titre : metadata.provider.plex.tv/library/metadata/matches?type=1|2&guid=tmdb://ID
//!   est-il dans la liste : discover.provider.plex.tv/library/metadata/{clé}/userState  (watchlistedAt)
//!   ajouter / retirer    : PUT discover.provider.plex.tv/actions/addToWatchlist | removeFromWatchlist?ratingKey={clé}
use crate::http::{client, send, AppError, Res};
use crate::i18n::{t, tf};
use crate::matching::norm;
use crate::util::*;
use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct Item {
    pub tv: bool,
    pub tmdb_id: String,
    pub title: Option<String>,
    pub year: Option<String>,
}

// Adresses surchargeables : uniquement pour les tests.
fn bases() -> (String, String) {
    let g = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string()).trim_end_matches('/').to_string();
    (g("PLEX_DISCOVER_URL", "https://discover.provider.plex.tv"), g("PLEX_METADATA_URL", "https://metadata.provider.plex.tv"))
}

async fn call(token: &str, method: reqwest::Method, url: &str, params: &[(&str, String)]) -> Res<Value> {
    let rb = client()
        .request(method, url)
        .query(params)
        .header("Accept", "application/json")
        .header("X-Plex-Token", token.trim())
        .header("X-Plex-Client-Identifier", "kesal-findarr")
        .header("X-Plex-Product", "kesal-findarr");
    let r = send(rb, 15_000).await?;
    Ok(r.json().unwrap_or(Value::Null))
}

fn explain(e: AppError) -> AppError {
    if e.is_auth() {
        let msg = t("La watchlist Plex n'est pas accessible avec ce token (il faut celui de votre compte Plex).");
        return AppError { msg, status: e.status, ..Default::default() };
    }
    AppError::new(tf("Erreur watchlist Plex : {msg}", &[("msg", &e.msg)]))
}

fn meta(v: &Value) -> Vec<Value> {
    v["MediaContainer"]["Metadata"].as_array().cloned().unwrap_or_default()
}

/// Clé Plex (fin du « guid ») du titre, ou None si le catalogue Plex ne le connaît pas.
async fn find(token: &str, it: &Item) -> Res<Option<String>> {
    let kind = if it.tv { "2" } else { "1" };
    let url = format!("{}/library/metadata/matches", bases().1);
    let tail = |m: &Value| -> String { s(m, "guid").and_then(|g| g.split('/').last().map(String::from)).filter(|x| !x.is_empty()).unwrap_or_else(|| js_str(&m["ratingKey"])) };
    if !it.tmdb_id.is_empty() {
        let r = call(token, reqwest::Method::GET, &url, &[("type", kind.into()), ("guid", format!("tmdb://{}", it.tmdb_id))]).await.map_err(explain)?;
        if let Some(m) = meta(&r).first() {
            return Ok(Some(tail(m)));
        }
    }
    let Some(title) = it.title.as_deref().filter(|t| !t.is_empty()) else { return Ok(None) };
    let mut p: Vec<(&str, String)> = vec![("type", kind.into()), ("title", title.to_string())];
    if let Some(y) = it.year.as_deref().filter(|y| !y.is_empty()) {
        p.push(("year", y.to_string()));
    }
    p.push(("includeGuids", "1".into()));
    let r = call(token, reqwest::Method::GET, &url, &p).await.map_err(explain)?;
    let list = meta(&r);
    let want = format!("tmdb://{}", it.tmdb_id);
    let same = list
        .iter()
        .find(|m| m["Guid"].as_array().map(|g| g.iter().any(|x| x["id"].as_str() == Some(want.as_str()))).unwrap_or(false))
        .or_else(|| {
            if !it.tmdb_id.is_empty() {
                return None;
            }
            list.iter().find(|m| {
                norm(m["title"].as_str().unwrap_or("")) == norm(title)
                    && it.year.as_deref().filter(|y| !y.is_empty()).map(|y| (js_num(&m["year"]) - js_number(y)).abs() <= 1.0).unwrap_or(true)
            })
        });
    Ok(same.map(tail))
}

async fn in_list(token: &str, key: &str) -> Res<bool> {
    let r = call(token, reqwest::Method::GET, &format!("{}/library/metadata/{key}/userState", bases().0), &[]).await.map_err(explain)?;
    Ok(truthy(r["MediaContainer"]["UserState"].as_array().and_then(|a| a.first()).and_then(|s| s.get("watchlistedAt"))))
}

/// (found, in_list) : found = false quand Plex ne connaît pas ce titre.
pub async fn state(token: &str, it: &Item) -> Res<(bool, bool)> {
    match find(token, it).await? {
        None => Ok((false, false)),
        Some(key) => Ok((true, in_list(token, &key).await?)),
    }
}

pub async fn set(token: &str, it: &Item, on: bool) -> Res<(bool, bool)> {
    let Some(key) = find(token, it).await? else { return Err(AppError::new(t("Titre introuvable dans le catalogue Plex."))) };
    call(token, reqwest::Method::PUT, &format!("{}/actions/{}", bases().0, if on { "addToWatchlist" } else { "removeFromWatchlist" }), &[("ratingKey", key)]).await.map_err(explain)?;
    Ok((true, on))
}
