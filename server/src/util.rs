//! Petits outils communs : dates, nombres et chaînes « à la JavaScript » (l'appli d'origine était en Node).
use serde_json::{Number, Value};
use std::collections::HashSet;

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// `new Date().toISOString()`
pub fn iso_now() -> String {
    iso_from_ms(now_ms())
}

pub fn iso_from_ms(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// Jour (AAAA-MM-JJ, UTC) décalé de `offset` jours par rapport à maintenant.
pub fn iso_day(offset: i64) -> String {
    day_of(now_ms() + offset * 86_400_000)
}

pub fn day_of(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default().format("%Y-%m-%d").to_string()
}

pub fn today() -> String {
    iso_day(0)
}

/// `Date.parse` d'une date d'indexeur (RFC 2822) ou ISO ; 0 si illisible.
pub fn parse_date_ms(s: &str) -> i64 {
    let s = s.trim();
    chrono::DateTime::parse_from_rfc2822(s)
        .or_else(|_| chrono::DateTime::parse_from_rfc3339(s))
        .map(|d| d.timestamp_millis())
        .unwrap_or(0)
}

/// `String(n).padStart(2, '0')`
pub fn pad2(s: &str) -> String {
    format!("{:0>2}", s)
}

/// Garde les valeurs non vides, sans doublon, dans l'ordre (`[...new Set(arr.filter(Boolean))]`).
pub fn uniq<I: IntoIterator<Item = Option<String>>>(items: I) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .filter(|s| seen.insert(s.clone()))
        .collect()
}

/// Un nombre JS : entier affiché sans « .0 ».
pub fn num(f: f64) -> Value {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15 {
        Value::Number(Number::from(f as i64))
    } else {
        Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null)
    }
}

/// Chaîne non vide d'un champ JSON (comme `obj.k` utilisé comme valeur « truthy »).
pub fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    match v.get(k) {
        Some(Value::String(x)) if !x.is_empty() => Some(x.as_str()),
        _ => None,
    }
}

/// Première chaîne non vide parmi plusieurs champs (`a.x || a.y`), sinon null.
pub fn first_str(v: &Value, keys: &[&str]) -> Value {
    for k in keys {
        if let Some(x) = s(v, k) {
            return Value::String(x.to_string());
        }
    }
    Value::Null
}

pub fn first_string(v: &Value, keys: &[&str]) -> Option<String> {
    first_str(v, keys).as_str().map(|x| x.to_string())
}

/// `Number(text)` : vide = 0, illisible = NaN.
pub fn js_number(t: &str) -> f64 {
    let t = t.trim();
    if t.is_empty() {
        return 0.0;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `Number(valeur)` pour une valeur JSON.
pub fn js_num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(t) => js_number(t),
        Value::Null => 0.0,
        Value::Bool(b) => *b as i64 as f64,
        _ => f64::NAN,
    }
}

/// `String(valeur)` pour un nombre, une chaîne ou un booléen (le reste : chaîne vide).
pub fn js_str(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else {
                n.as_f64().map(|f| if f.fract() == 0.0 { format!("{}", f as i64) } else { f.to_string() }).unwrap_or_default()
            }
        }
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// Vrai pour une valeur « truthy » côté JS (champ présent et utile).
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(t)) => !t.is_empty(),
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        Some(_) => true,
    }
}

pub fn as_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)),
        _ => None,
    }
}

pub fn year_of(d: &Value) -> String {
    match d.as_str() {
        Some(x) if !x.is_empty() => x.chars().take(4).collect(),
        _ => String::new(),
    }
}
