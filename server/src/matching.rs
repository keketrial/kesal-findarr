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

/// Une version d'un film déjà sur le serveur de médias. Jamais de chemin ni de nom de fichier : les invités la voient aussi.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Owned {
    /// « 1080p », « 4K », « 720p », « SD » ou « ? »
    pub quality: String,
    /// « AV1 », « H265 », « H264 »… ou « ? »
    pub codec: String,
    #[serde(rename = "sizeGB")]
    pub size_gb: String,
    /// Langues des pistes audio, telles que le serveur les note.
    pub audio: Vec<String>,
    pub hdr: bool,
    /// Série : nombre d'épisodes de la saison sous cette forme (0 pour un film).
    #[serde(skip_serializing_if = "is_zero")]
    pub episodes: i64,
    #[serde(skip)]
    pub bytes: f64,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// Les épisodes d'une saison, regroupés par qualité et codec (le groupe le plus fourni d'abord).
pub fn group_episodes(list: Vec<Owned>) -> Vec<Owned> {
    let mut out: Vec<Owned> = Vec::new();
    for e in list {
        match out.iter_mut().find(|g| g.quality == e.quality && g.codec == e.codec && g.hdr == e.hdr) {
            Some(g) => {
                g.episodes += 1;
                g.bytes += e.bytes;
                g.size_gb = format!("{:.2}", g.bytes / 1024f64.powi(3));
                for a in e.audio {
                    if !g.audio.contains(&a) {
                        g.audio.push(a);
                    }
                }
            }
            None => out.push(Owned { episodes: 1, ..e }),
        }
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.episodes));
    out
}

impl Owned {
    pub fn new(width: i64, height: i64, codec: &str, bytes: f64, audio: Vec<String>, hdr: bool) -> Self {
        // la largeur d'abord : un film en 2,39 fait 1920 × 800, c'est bien du 1080p
        let quality = if width >= 3200 || height >= 1800 { "4K" } else if width >= 1800 || height >= 1000 { "1080p" } else if width >= 1200 || height >= 700 { "720p" } else if width > 0 || height > 0 { "SD" } else { "?" };
        let codec = match codec.to_lowercase().as_str() {
            "av1" => "AV1".to_string(),
            "hevc" | "h265" => "H265".to_string(),
            "h264" | "avc" => "H264".to_string(),
            "" => "?".to_string(),
            other => other.to_uppercase(),
        };
        let mut seen: Vec<String> = Vec::new();
        for a in audio {
            let a = a.to_uppercase();
            if !a.is_empty() && !seen.contains(&a) {
                seen.push(a);
            }
        }
        Owned { quality: quality.into(), codec, size_gb: format!("{:.2}", bytes / 1024f64.powi(3)), audio: seen, hdr, episodes: 0, bytes }
    }

    /// Fichier déjà compté pour un autre épisode : il n'ajoute pas de poids.
    pub fn weightless(&mut self) {
        self.bytes = 0.0;
        self.size_gb = "0.00".into();
    }
}

/// Toutes les fiches d'un même titre (un film peut être dans deux bibliothèques) ; à défaut de numéro TMDB, celle que donne `find_in`.
pub fn all_matching<'a>(items: &'a [Entry], tmdb_id: Option<&str>, titles: &[String], year: Option<&str>, tv: bool) -> Vec<&'a Entry> {
    let same: Vec<&Entry> = items.iter().filter(|e| tmdb_id.is_some() && e.tmdb.as_deref() == tmdb_id).collect();
    if same.is_empty() {
        find_in(items, tmdb_id, titles, year, tv).into_iter().collect()
    } else {
        same
    }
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
