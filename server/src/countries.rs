//! Les pays du calendrier : chacun (propriétaire et invités) choisit ceux dont il veut voir les sorties. Sans choix, c'est le pays des
//! réglages. Conservé dans /data/countries.json, rangé par personne ; le choix d'un invité supprimé est effacé avec lui.
use crate::store::*;
use crate::util::js_str;
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

/// Pays par personne : chacun demande une recherche par plateforme.
pub const MAX: usize = 5;

/// Pays proposés (ceux dont on connaît le fuseau, voir `tmdb::timezone_of`), les plus demandés d'abord.
pub const KNOWN: [&str; 29] = [
    "FR", "US", "GB", "BE", "CH", "CA", "ES", "DE", "IT", "JP", "KR", "AR", "AT", "AU", "BR", "CL", "CO", "DK", "FI", "IE", "IN", "LU", "MC", "MX", "NL", "NO", "NZ", "PL", "PT",
];

/// Garde les pays connus, sans doublon, dans l'ordre choisi. `None` si la demande est invalide.
pub fn clean(v: &Value) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for c in v.as_array()? {
        let c = c.as_str().filter(|c| KNOWN.contains(c))?;
        if !out.iter().any(|x| x == c) {
            out.push(c.to_string());
        }
    }
    (out.len() <= MAX).then_some(out)
}

pub struct Countries {
    file: PathBuf,
    data: Mutex<IndexMap<String, Vec<String>>>,
}

impl Countries {
    pub fn new(file: PathBuf) -> Self {
        let data = read_json(&file).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        Countries { file, data: Mutex::new(data) }
    }

    /// Le choix de cette personne (vide : aucun).
    pub fn get(&self, who: &str) -> Vec<String> {
        self.data.lock().unwrap().get(who).cloned().unwrap_or_default()
    }

    /// Liste vide : retour au pays des réglages.
    pub fn set(&self, who: &str, list: Vec<String>) {
        self.change(|d| {
            if list.is_empty() {
                d.shift_remove(who);
            } else {
                d.insert(who.to_string(), list);
            }
        });
    }

    /// Invité supprimé : son choix part avec lui.
    pub fn forget(&self, who: &str) {
        self.change(|d| {
            d.shift_remove(who);
        });
    }

    /// Au démarrage : invités qui n'existent plus.
    pub fn prune(&self, valid: &[String]) {
        self.change(|d| d.retain(|id, _| valid.contains(id)));
    }

    fn change(&self, f: impl FnOnce(&mut IndexMap<String, Vec<String>>)) {
        let mut data = self.data.lock().unwrap();
        let before = data.clone();
        f(&mut data);
        if *data != before {
            if let Err(e) = write_json(&self.file, &serde_json::to_value(&*data).unwrap_or(Value::Null), false) {
                eprintln!("pays du calendrier : écriture impossible {e}");
            }
        }
    }
}

/// Réunit les sorties de plusieurs pays et plateformes sans doublon. Chaque liste vient d'un pays et d'une plateforme (`None` : inconnue).
/// La date retenue est la première des pays choisis pour les annonces (`soon`), la dernière pour les sorties récentes ; la date mondiale
/// ne sert que si aucun de ces pays n'a la sienne.
pub fn merge(lists: Vec<(Option<&'static str>, Vec<Value>)>, soon: bool) -> Vec<Value> {
    let mut all: IndexMap<String, Value> = IndexMap::new();
    for (platform, items) in lists {
        for mut i in items {
            let m = all.entry(format!("{}{}", js_str(&i["type"]), js_str(&i["id"]))).or_insert_with(|| {
                i["platforms"] = json!([]);
                i.clone()
            });
            let p = json!(platform);
            if let Some(a) = m["platforms"].as_array_mut().filter(|a| !a.contains(&p)) {
                a.push(p);
            }
            if let (Some(to), Some(from)) = (m["dates"].as_object_mut(), i["dates"].as_object()) {
                from.iter().for_each(|(k, v)| {
                    to.insert(k.clone(), v.clone());
                });
            }
        }
    }
    let mut out: Vec<Value> = all.into_values().collect();
    for i in &mut out {
        let dates = i["dates"].as_object().map(|d| d.values().filter_map(|v| v.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
        if let Some(d) = if soon { dates.iter().min() } else { dates.iter().max() } {
            i["date"] = json!(d);
        }
    }
    if soon {
        out.sort_by_key(|i| js_str(&i["date"]));
    } else {
        out.sort_by(|a, b| b["popularity"].as_f64().partial_cmp(&a["popularity"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choix_invalide_refuse() {
        assert_eq!(clean(&json!(["US", "FR", "US"])).unwrap(), ["US", "FR"]);
        assert_eq!(clean(&json!([])).unwrap().len(), 0);
        for bad in [json!("FR"), json!(["ZZ"]), json!([1]), json!(["fr"]), json!(["FR", "US", "GB", "BE", "CH", "CA"])] {
            assert!(clean(&bad).is_none(), "{bad}");
        }
        assert!(KNOWN.iter().filter(|c| crate::tmdb::timezone_of(c) == "America/New_York").eq(["US"].iter()), "chaque pays proposé a son fuseau");
    }

    #[test]
    fn deux_pays_un_seul_titre_et_la_date_de_chacun() {
        let film = |id: i64, date: &str, dates: Value, pop: i64| json!({ "id": id, "type": "movie", "date": date, "dates": dates, "popularity": pop });
        let lists = || {
            vec![
                (Some("Netflix"), vec![film(1, "2026-05-06", json!({ "FR": "2026-05-06" }), 5), film(2, "2026-05-01", json!({}), 1)]),
                (Some("Disney+"), vec![film(1, "2026-05-06", json!({ "FR": "2026-05-06" }), 5)]),
                (Some("Netflix"), vec![film(1, "2026-03-01", json!({ "US": "2026-03-01" }), 5), film(2, "2026-04-02", json!({ "US": "2026-04-02" }), 1), film(3, "2026-04-20", json!({ "US": "2026-04-20" }), 9)]),
            ]
        };
        let ids = |v: &[Value]| v.iter().map(|i| i["id"].as_i64().unwrap()).collect::<Vec<_>>();
        let soon = merge(lists(), true);
        assert_eq!(ids(&soon), [1, 2, 3]);
        assert_eq!((&soon[0]["date"], &soon[0]["platforms"]), (&json!("2026-03-01"), &json!(["Netflix", "Disney+"])));
        assert_eq!(soon[0]["dates"], json!({ "FR": "2026-05-06", "US": "2026-03-01" }));
        assert_eq!(soon[1]["date"], "2026-04-02", "la date d'un pays choisi passe avant la date mondiale");
        let new = merge(lists(), false);
        assert_eq!(ids(&new), [3, 1, 2], "les plus populaires d'abord, tous pays confondus");
        assert_eq!(new[1]["date"], "2026-05-06");
    }
}
