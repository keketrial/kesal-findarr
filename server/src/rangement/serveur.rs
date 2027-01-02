//! Ce que le serveur de médias (Plex ou Jellyfin) sait déjà de chaque série : sa fiche TMDB et le dossier où elle vit.
//! Lecture seule. Sert à retrouver une série dont le dossier porte un tout autre nom (« la servante ecarlate » pour
//! « The Handmaid's Tale »), et à reconnaître les dossiers pendant la mise en ordre.

use crate::rangement::config::{Config, Secrets};
use crate::rangement::norm;
use futures::StreamExt;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Gardé ce temps en mémoire : l'analyse repasse toutes les quelques minutes.
const GARDE: Duration = Duration::from_secs(600);

#[derive(Debug, Clone)]
struct Serie {
    /// Numéro de la fiche chez le serveur.
    cle: String,
    tmdb: u64,
    /// Noms des dossiers de la série (None : pas encore demandés).
    dossiers: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
enum Quel {
    Plex { base: String, jeton: String },
    Jellyfin { base: String, jeton: String },
}

/// (serveur, lu le, séries)
static MEMOIRE: Mutex<Option<(String, Instant, Vec<Serie>)>> = Mutex::new(None);

/// Oublie ce qui est en mémoire : des dossiers viennent de changer de nom.
pub fn oublier() {
    *MEMOIRE.lock().unwrap() = None;
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build().unwrap()
}

fn quel(cfg: &Config) -> Option<Quel> {
    let (i, sec) = (&cfg.integrations, Secrets::load(&cfg.data_dir));
    let propre = |u: &str| u.trim().trim_end_matches('/').to_string();
    let plex = !i.plex_url.trim().is_empty() && !sec.plex.is_empty();
    let jellyfin = !i.jellyfin_url.trim().is_empty() && !sec.jellyfin.is_empty();
    if plex && (i.media_server != "jellyfin" || !jellyfin) {
        return Some(Quel::Plex { base: propre(&i.plex_url), jeton: sec.plex });
    }
    jellyfin.then(|| Quel::Jellyfin { base: propre(&i.jellyfin_url), jeton: sec.jellyfin })
}

/// Nom du serveur utilisé (« Plex », « Jellyfin »), pour les messages.
pub fn nom(cfg: &Config) -> &'static str {
    match quel(cfg) {
        Some(Quel::Jellyfin { .. }) => "Jellyfin",
        _ => "Plex",
    }
}

impl Quel {
    fn id(&self) -> String {
        match self {
            Quel::Plex { base, .. } => format!("plex|{base}"),
            Quel::Jellyfin { base, .. } => format!("jellyfin|{base}"),
        }
    }

    async fn get(&self, chemin: &str) -> Option<Value> {
        let r = match self {
            Quel::Plex { base, jeton } => client().get(format!("{base}{chemin}")).header("X-Plex-Token", jeton.trim()),
            Quel::Jellyfin { base, jeton } => client().get(format!("{base}{chemin}")).header("Authorization", format!("MediaBrowser Token=\"{}\"", jeton.trim())),
        };
        let r = r.header("Accept", "application/json").send().await.ok()?;
        if !r.status().is_success() {
            return None;
        }
        r.json().await.ok()
    }

    async fn lire(&self) -> Option<Vec<Serie>> {
        let texte = |v: &Value| v.as_str().map(String::from).or_else(|| v.as_u64().map(|n| n.to_string())).unwrap_or_default();
        let mut out = Vec::new();
        match self {
            Quel::Plex { .. } => {
                let sections = self.get("/library/sections").await?;
                for s in sections["MediaContainer"]["Directory"].as_array().into_iter().flatten().filter(|s| s["type"].as_str() == Some("show")) {
                    let v = self.get(&format!("/library/sections/{}/all?type=2&includeGuids=1", texte(&s["key"]))).await?;
                    for m in v["MediaContainer"]["Metadata"].as_array().into_iter().flatten() {
                        let tmdb = m["Guid"].as_array().into_iter().flatten().filter_map(|g| g["id"].as_str()).find_map(|g| g.strip_prefix("tmdb://")?.parse().ok());
                        if let Some(tmdb) = tmdb {
                            out.push(Serie { cle: texte(&m["ratingKey"]), tmdb, dossiers: None });
                        }
                    }
                }
            }
            Quel::Jellyfin { .. } => {
                let v = self.get("/Items?IncludeItemTypes=Series&Recursive=true&Fields=ProviderIds,Path&EnableTotalRecordCount=false").await?;
                for m in v["Items"].as_array().into_iter().flatten() {
                    if let Some(tmdb) = texte(&m["ProviderIds"]["Tmdb"]).parse().ok() {
                        let d = m["Path"].as_str().map(|p| crate::paths::last(p).to_string());
                        out.push(Serie { cle: texte(&m["Id"]), tmdb, dossiers: Some(d.into_iter().collect()) });
                    }
                }
            }
        }
        Some(out)
    }

    /// Plex ne donne les dossiers que fiche par fiche.
    async fn dossiers(&self, s: &Serie) -> Option<Vec<String>> {
        if let Some(d) = &s.dossiers {
            return Some(d.clone());
        }
        let v = self.get(&format!("/library/metadata/{}", s.cle)).await?;
        let m = &v["MediaContainer"]["Metadata"][0];
        Some(m["Location"].as_array().into_iter().flatten().filter_map(|l| l["path"].as_str()).map(|p| crate::paths::last(p).to_string()).collect())
    }
}

/// Les séries du serveur (`None` : pas de serveur réglé, ou il ne répond pas).
async fn series(q: &Quel) -> Option<Vec<Serie>> {
    if let Some((id, at, l)) = MEMOIRE.lock().unwrap().as_ref() {
        if *id == q.id() && at.elapsed() < GARDE {
            return Some(l.clone());
        }
    }
    let l = q.lire().await?;
    *MEMOIRE.lock().unwrap() = Some((q.id(), Instant::now(), l.clone()));
    Some(l)
}

fn retenir(q: &Quel, cle: &str, d: &[String]) {
    if let Some((id, _, l)) = MEMOIRE.lock().unwrap().as_mut() {
        if *id == q.id() {
            l.iter_mut().filter(|s| s.cle == cle).for_each(|s| s.dossiers = Some(d.to_vec()));
        }
    }
}

/// Noms des dossiers où le serveur a la série TMDB `tmdb`. `None` : pas de serveur, ou il ne répond pas.
pub async fn dossiers_de(cfg: &Config, tmdb: u64) -> Option<Vec<String>> {
    let q = quel(cfg)?;
    let mut out = Vec::new();
    for s in series(&q).await?.iter().filter(|s| s.tmdb == tmdb) {
        let d = q.dossiers(s).await?;
        retenir(&q, &s.cle, &d);
        out.extend(d);
    }
    Some(out)
}

/// Toutes les séries du serveur : nom du dossier → numéros TMDB (plusieurs si le serveur y voit plusieurs séries).
pub async fn par_dossier(cfg: &Config) -> Option<HashMap<String, Vec<u64>>> {
    let q = quel(cfg)?;
    let l = series(&q).await?;
    let lus: Vec<(u64, String, Option<Vec<String>>)> = futures::stream::iter(l).map(|s| { let q = &q; async move { (s.tmdb, s.cle.clone(), q.dossiers(&s).await) } }).buffer_unordered(8).collect().await;
    let mut out: HashMap<String, Vec<u64>> = HashMap::new();
    for (tmdb, cle, d) in lus {
        let Some(d) = d else { continue };
        retenir(&q, &cle, &d);
        for n in d {
            let ids = out.entry(n).or_default();
            if !ids.contains(&tmdb) {
                ids.push(tmdb);
            }
        }
    }
    Some(out)
}

/// Le titre lu dans un nom de dossier peut-il désigner cette fiche ? Un serveur de médias se trompe parfois de série : on ne
/// le croit que si le nom ressemble à l'un de ses titres, en est une partie (« hpi » pour « HPI : Haut Potentiel Intellectuel »),
/// ou commence par lui (« Gunther, le chien… Mini-série »).
pub fn plausible<T: AsRef<str>>(dossier: &str, titres: &[T]) -> bool {
    let d = norm::key(dossier);
    if d.is_empty() {
        return false;
    }
    titres.iter().map(|t| t.as_ref()).filter(|t| !t.trim().is_empty()).any(|t| {
        let k = norm::key(t);
        // « wayward » n'est que le début de « Wayward Pines » : ce peut être une autre série
        (norm::similarity(dossier, t) >= 0.72 && !k.starts_with(&format!("{d} ")))
            || t.split([':', ',', '–', '|', '(', ')']).chain(t.split(" - ")).any(|p| norm::key(p) == d)
            || (k.contains(' ') && d.starts_with(&format!("{k} ")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_serveur_qui_se_trompe_n_est_pas_cru() {
        assert!(plausible("la servante ecarlate", &["The Handmaid's Tale : La Servante écarlate"]));
        assert!(plausible("hpi", &["HPI : Haut Potentiel Intellectuel"]));
        assert!(plausible("machos alpha", &["Machos alfa"]));
        assert!(plausible("windows bay", &["Widow's Bay"]));
        assert!(plausible("woman of dead", &["Vengeances", "Totenfrau", "Woman of the Dead"]));
        assert!(plausible("Gunther, le chien qui valait des millions Mini-série", &["Gunther, le chien qui valait des millions"]));
        // erreurs vues pour de vrai
        assert!(!plausible("Une Nounou D'Enfer", &["Rookie Blue"]));
        assert!(!plausible("el embarcadero", &["The Jetty"]));
        assert!(!plausible("wayward", &["Wayward Pines"]), "« Wayward » est une autre série");
        assert!(!plausible("Show 2", &["Show 3"]));
        assert!(!plausible("", &["Show"]));
    }
}
