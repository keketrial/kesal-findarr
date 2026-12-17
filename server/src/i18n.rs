//! Langue des messages du serveur (erreurs, notes du suivi automatique).
//! Le texte français sert de clé ; sans traduction, c'est lui qui s'affiche.
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::{LazyLock, RwLock};

pub const SUPPORTED: [&str; 3] = ["fr", "en", "es"];

struct Dicts {
    en: HashMap<String, String>,
    es: HashMap<String, String>,
}

fn load(src: &str) -> HashMap<String, String> {
    let v: Value = serde_json::from_str(src).expect("dictionnaire illisible");
    v.as_object()
        .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default()
}

static DICTS: LazyLock<Dicts> = LazyLock::new(|| Dicts {
    en: load(include_str!("../locales/en.json")),
    es: load(include_str!("../locales/es.json")),
});

struct State {
    lang: String,
    vars: HashMap<String, String>,
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| {
    let env = std::env::var("APP_LANG").unwrap_or_default();
    let lang = if SUPPORTED.contains(&env.as_str()) { env } else { "en".to_string() };
    let mut vars = HashMap::new();
    vars.insert("srv".to_string(), "Plex".to_string());
    RwLock::new(State { lang, vars })
});

static VAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{([A-Za-z0-9_]+)\}").unwrap());

pub fn dict(lang: &str) -> Option<&'static HashMap<String, String>> {
    match lang {
        "en" => Some(&DICTS.en),
        "es" => Some(&DICTS.es),
        _ => None,
    }
}

pub fn get_lang() -> String {
    STATE.read().unwrap().lang.clone()
}

pub fn set_lang(l: &str) -> String {
    if SUPPORTED.contains(&l) {
        STATE.write().unwrap().lang = l.to_string();
    }
    get_lang()
}

/// Valeur par défaut de `{srv}` (Plex ou Jellyfin), valable pour tous les messages.
pub fn set_srv(name: &str) {
    STATE.write().unwrap().vars.insert("srv".to_string(), name.to_string());
}

pub fn t(key: &str) -> String {
    tf(key, &[])
}

/// Traduit puis remplace les `{variables}` (celles données, sinon `{srv}`).
pub fn tf(key: &str, params: &[(&str, &dyn Display)]) -> String {
    let st = STATE.read().unwrap();
    let s = dict(&st.lang).and_then(|d| d.get(key)).map(|s| s.as_str()).unwrap_or(key);
    VAR.replace_all(s, |c: &regex::Captures| {
        let k = &c[1];
        if let Some((_, v)) = params.iter().find(|(n, _)| *n == k) {
            v.to_string()
        } else if let Some(v) = st.vars.get(k) {
            v.clone()
        } else {
            c[0].to_string()
        }
    })
    .into_owned()
}
