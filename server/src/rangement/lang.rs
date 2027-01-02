//! Langue du Rangement. Le moteur écrit ses messages en français (journal, raisons, erreurs) ; ils sont traduits au moment d'être
//! envoyés, dans la langue de l'appli. Les textes sont dans `locales/rangement.<langue>.json`, avec {0}, {1}… à la place des valeurs.
use axum::body::{to_bytes, Body};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

const EN: &str = include_str!("../../locales/rangement.en.json");
const ES: &str = include_str!("../../locales/rangement.es.json");

pub struct Dict {
    exact: HashMap<String, String>,
    /// Messages à valeurs, du plus précis au plus général.
    models: Vec<(Regex, String)>,
}

static HOLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{(\d)\}").unwrap());
static PAREN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()]+)\)").unwrap());

fn load(src: &str) -> Dict {
    let exact: HashMap<String, String> = serde_json::from_str(src).expect("dictionnaire du rangement illisible");
    let mut keys: Vec<&String> = exact.keys().filter(|k| HOLE.is_match(k)).collect();
    let weight = |k: &str| HOLE.replace_all(k, "").chars().count();
    keys.sort_by(|a, b| weight(b).cmp(&weight(a)).then(a.cmp(b)));
    let models = keys
        .into_iter()
        .map(|k| {
            let mut re = String::from("(?s)^");
            let mut last = 0;
            for m in HOLE.find_iter(k) {
                re += &regex::escape(&k[last..m.start()]);
                re += &format!("(?P<v{}>.+?)", &m.as_str()[1..2]);
                last = m.end();
            }
            re += &regex::escape(&k[last..]);
            (Regex::new(&(re + "$")).unwrap(), exact[k].clone())
        })
        .collect();
    Dict { exact, models }
}

static DICTS: LazyLock<[Dict; 2]> = LazyLock::new(|| [load(EN), load(ES)]);

fn dict(lang: &str) -> Option<&'static Dict> {
    match lang {
        "en" => Some(&DICTS[0]),
        "es" => Some(&DICTS[1]),
        _ => None,
    }
}

impl Dict {
    fn known(&self, s: &str) -> Option<String> {
        if let Some(v) = self.exact.get(s) {
            return Some(v.clone());
        }
        let (c, model) = self.models.iter().find_map(|(re, v)| re.captures(s).map(|c| (c, v)))?;
        // une valeur peut elle-même être un message (« Échec … : accès refusé »)
        Some(HOLE.replace_all(model, |h: &regex::Captures| self.say(c.name(&format!("v{}", &h[1])).map_or("", |m| m.as_str()))).into_owned())
    }

    fn say(&self, s: &str) -> String {
        if let Some(v) = self.known(s) {
            return v;
        }
        // « Plex : message » ou « /chemin : message »
        if let Some((a, b)) = s.split_once(" : ") {
            let (x, y) = (self.say(a), self.say(b));
            if x != a || y != b {
                return format!("{x}: {y}");
            }
        }
        // « S01E02 (raison), S01E03 (raison) »
        PAREN.replace_all(s, |c: &regex::Captures| format!("({})", self.exact.get(&c[1]).map_or(&c[1], |v| v.as_str()))).into_owned()
    }
}

pub fn phrase_in(lang: &str, s: &str) -> String {
    dict(lang).map_or_else(|| s.to_string(), |d| d.say(s))
}

/// Un message du Rangement dans la langue de l'appli.
pub fn phrase(s: &str) -> String {
    phrase_in(&crate::i18n::get_lang(), s)
}

/// Champs des réponses qui portent un message (et non un titre, un nom de fichier ou un code).
const MESSAGES: [&str; 7] = ["raison", "motif", "erreur", "error", "message", "msg", "methode"];

fn translate(v: &mut Value, d: &Dict) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| translate(x, d)),
        Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                match x {
                    Value::String(s) if MESSAGES.contains(&k.as_str()) => *s = d.say(s),
                    Value::String(s) if k == "arbre" => {
                        for w in ["(nouveau dossier)", "déplacé depuis", "s'appelait"] {
                            let w = w.trim_matches(['(', ')']);
                            *s = s.replace(w, d.exact.get(w).map_or(w, |t| t));
                        }
                    }
                    _ => translate(x, d),
                }
            }
        }
        _ => {}
    }
}

/// Traduit les réponses de l'API du Rangement (rien à faire en français).
pub async fn layer(r: Response) -> Response {
    let Some(d) = dict(&crate::i18n::get_lang()) else { return r };
    let kind = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let (json, text) = (kind.starts_with("application/json"), kind.starts_with("text/plain"));
    if !json && !(text && !r.status().is_success()) {
        return r;
    }
    let (mut parts, body) = r.into_parts();
    let Ok(raw) = to_bytes(body, usize::MAX).await else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    let out = if text {
        d.say(&String::from_utf8_lossy(&raw)).into_bytes()
    } else {
        match serde_json::from_slice::<Value>(&raw) {
            Ok(mut v) => {
                translate(&mut v, d);
                v.to_string().into_bytes()
            }
            Err(_) => raw.to_vec(),
        }
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(out))
}

/// Les traductions, pour l'écran du Rangement.
pub fn script() -> String {
    format!("const PHRASES = {{ en: {EN}, es: {ES} }};\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_simples_a_valeurs_et_imbriques() {
        let en = |s: &str| phrase_in("en", s);
        assert_eq!(en("accès refusé"), "access denied");
        assert_eq!(en("saison(s) [1, 2] déjà présente(s)"), "season(s) [1, 2] already there");
        assert_eq!(en("Échec du rangement de « Film (2020) » : copie de /a/b.mkv : accès refusé"), "Could not organize “Film (2020)”: copying /a/b.mkv: access denied");
        assert_eq!(en("remplacé automatiquement : S01E01 (720p → 1080p), S01E02 (ajoute le MULTi)"), "replaced automatically: S01E01 (720p → 1080p), S01E02 (adds MULTi)");
        assert_eq!(en("Plex : accès refusé"), "Plex: access denied");
        assert_eq!(en("remplacé à la demande : S01E01 (720p → 1080p), et 2 épisode(s) manquant(s) ajouté(s)"), "replaced on request: S01E01 (720p → 1080p), and 2 missing episode(s) added");
        assert_eq!(en("bibliothèque introuvable : D:\\Films (disque démonté ?)"), "library not found: D:\\Films (disk unmounted?)");
        assert_eq!(en("déjà présent (la nouvelle version est de meilleure qualité)"), "already there (the new version is of better quality)");
        assert_eq!(en("Un titre inconnu"), "Un titre inconnu");
        assert_eq!(phrase_in("es", "accès refusé"), "acceso denegado");
        assert_eq!(phrase_in("fr", "accès refusé"), "accès refusé");
    }

    #[test]
    fn seuls_les_messages_sont_traduits_pas_les_titres() {
        let mut v = serde_json::json!({ "items": [{ "nom": "copie", "titre": "Série", "decision": { "raison": "pas une vidéo" } }], "arbre": "/x/\n└── A/   (nouveau dossier)\n" });
        translate(&mut v, dict("en").unwrap());
        assert_eq!(v, serde_json::json!({ "items": [{ "nom": "copie", "titre": "Série", "decision": { "raison": "not a video" } }], "arbre": "/x/\n└── A/   (new folder)\n" }));
    }
}
