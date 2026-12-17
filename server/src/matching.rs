//! Rapprochement d'un titre TMDB avec les fiches d'un serveur de médias (Plex, Jellyfin).
use crate::i18n::tf;
use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

/// Une fiche du serveur de médias.
#[derive(Debug, Clone)]
pub struct Entry {
    pub rating_key: Option<String>,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i64>,
    pub tmdb: Option<String>,
}

/// Ce que l'on cherche.
#[derive(Debug, Clone, Default)]
pub struct Query {
    pub tmdb_id: Option<String>,
    pub titles: Vec<String>,
    pub year: Option<String>,
    pub tv: bool,
    pub season: Option<String>,
    pub episode: Option<String>,
    pub expected_episodes: Option<String>,
}

/// Compare sans accents, sans casse, sans ponctuation.
pub fn norm(t: &str) -> String {
    let low: String = t.nfd().filter(|c| !('\u{0300}'..='\u{036f}').contains(c)).collect::<String>().to_lowercase();
    low.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit())).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// D'abord par identifiant TMDB (exact), sinon par titre pour les fiches sans identifiant.
pub fn find_in<'a>(items: &'a [Entry], tmdb_id: Option<&str>, titles: &[String], year: Option<&str>, tv: bool) -> Option<&'a Entry> {
    let tmdb_id = tmdb_id.filter(|s| !s.is_empty());
    if let Some(id) = tmdb_id {
        if let Some(hit) = items.iter().find(|i| i.tmdb.as_deref() == Some(id)) {
            return Some(hit);
        }
    }
    let wanted: Vec<String> = titles.iter().map(|t| norm(t)).filter(|t| !t.is_empty()).collect();
    items.iter().find(|m| {
        if m.tmdb.is_some() && tmdb_id.is_some() {
            return false; // identifiée comme autre chose : pas un homonyme
        }
        let mt = norm(&m.title);
        let mo = norm(m.original_title.as_deref().unwrap_or(""));
        if !(wanted.contains(&mt) || wanted.contains(&mo)) {
            return false;
        }
        // Films : l'année (à ±1) évite les faux positifs (remakes).
        if !tv {
            if let (Some(y), Some(my)) = (year.filter(|y| !y.is_empty()), m.year.filter(|y| *y != 0)) {
                if (my as f64 - js_number(y)).abs() > 1.0 {
                    return false;
                }
            }
        }
        true
    })
}

/// Présence simple (oui / non + clé) d'une longue liste de films et séries.
pub fn presence_in(movies: &[Entry], shows: &[Entry], items: &[Value]) -> Vec<Value> {
    items
        .iter()
        .map(|it| {
            let tv = it["type"].as_str() == Some("tv");
            let titles = uniq([s(it, "title").map(String::from), s(it, "originalTitle").map(String::from)]);
            let id = if truthy(it.get("id")) { Some(js_str(&it["id"])) } else { None };
            let year = if truthy(it.get("year")) { Some(js_str(&it["year"])) } else { None };
            let hit = find_in(if tv { shows } else { movies }, id.as_deref(), &titles, year.as_deref(), tv);
            match hit {
                Some(h) => json!({ "present": true, "ratingKey": h.rating_key }),
                None => json!({ "present": false }),
            }
        })
        .collect()
}

/// Analyse d'une série à partir des épisodes présents { saison (texte) → [numéros] } : même réponse pour tous les serveurs.
pub fn check_series(found: &Entry, eps: &HashMap<String, Vec<i64>>, q: &Query) -> Map<String, Value> {
    let mut out = Map::new();
    let base_key = |m: &mut Map<String, Value>| {
        m.insert("ratingKey".into(), found.rating_key.clone().map(Value::String).unwrap_or(Value::Null));
    };
    let season = q.season.as_deref().filter(|s| !s.is_empty());
    let Some(season) = season else {
        base_key(&mut out);
        out.insert("available".into(), json!(true));
        out.insert("detail".into(), json!(tf("Série présente sur {srv}", &[])));
        return out;
    };
    let Some(list) = eps.get(season) else {
        base_key(&mut out);
        out.insert("available".into(), json!(false));
        out.insert("detail".into(), json!(tf("Série présente sur {srv}, mais pas la saison {s}", &[("s", &season)])));
        return out;
    };
    let mut have: Vec<i64> = list.clone();
    have.sort();
    have.dedup();
    if let Some(ep) = q.episode.as_deref().filter(|e| !e.is_empty()) {
        let n = js_number(ep);
        if have.iter().any(|h| *h as f64 == n) {
            out.insert("available".into(), json!(true));
            out.insert("detail".into(), json!(tf("S{s}E{e} présent sur {srv}", &[("s", &season), ("e", &ep)])));
        } else {
            out.insert("available".into(), json!(false));
            out.insert("detail".into(), json!(tf("Saison {s} partiellement sur {srv} ({n} épisodes), sans l'épisode {e}", &[("s", &season), ("n", &have.len()), ("e", &ep)])));
        }
        return out;
    }
    let total = q.expected_episodes.as_deref().map(js_number).filter(|n| !n.is_nan()).unwrap_or(0.0) as i64;
    if total > 0 && have.len() as i64 >= total {
        base_key(&mut out);
        out.insert("available".into(), json!(true));
        out.insert("haveEpisodes".into(), json!(have));
        out.insert("detail".into(), json!(tf("Saison {s} complète sur {srv} ({have}/{total})", &[("s", &season), ("have", &have.len()), ("total", &total)])));
        return out;
    }
    let missing: Vec<i64> = if total > 0 { (1..=total).filter(|n| !have.contains(n)).collect() } else { vec![] };
    let detail = if !missing.is_empty() {
        let got = have.iter().map(|n| format!("E{n}")).collect::<Vec<_>>().join(", ");
        let miss = missing.iter().map(|n| format!("E{n}")).collect::<Vec<_>>().join(", ");
        tf("Saison {s} : {have}/{total} sur {srv} (déjà là : {got}) — manque {miss}", &[("s", &season), ("have", &have.len()), ("total", &total), ("got", &got), ("miss", &miss)])
    } else {
        let n = if total > 0 { format!("{}/{}", have.len(), total) } else { have.len().to_string() };
        tf("Saison {s} : {n} épisodes sur {srv}", &[("s", &season), ("n", &n)])
    };
    base_key(&mut out);
    out.insert("available".into(), json!(false));
    out.insert("haveEpisodes".into(), json!(have));
    out.insert("missingEpisodes".into(), json!(missing));
    out.insert("detail".into(), json!(detail));
    out
}
