//! qBittorrent : un téléchargement est « terminé » quand qBittorrent le dit (100 %, ni en vérification ni en
//! déplacement), au lieu de deviner avec un délai sans modification.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Deserialize)]
pub struct Torrent {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub content_path: String,
    #[serde(default)]
    pub progress: f64,
    #[serde(default)]
    pub state: String,
    /// Empreinte du torrent (infohash), en minuscules.
    #[serde(default)]
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// qBittorrent confirme : tout est téléchargé.
    Termine,
    /// Pas fini (ou en vérification / déplacement) : motif lisible.
    EnCours(String),
    /// qBittorrent ne connaît pas cet élément (ou n'est pas joignable) : on garde l'ancien délai.
    Inconnu,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// (chemin sur cette machine, torrent)
    pub torrents: Vec<(PathBuf, Torrent)>,
}

/// Fini = 100 % et qBittorrent est passé en partage (ou en pause après partage).
fn state_verdict(t: &Torrent) -> Verdict {
    let s = t.state.as_str();
    if s.starts_with("checking") {
        return Verdict::EnCours("vérification des fichiers".into());
    }
    if s == "moving" {
        return Verdict::EnCours("déplacement en cours".into());
    }
    if t.progress >= 1.0 && matches!(s, "uploading" | "stalledUP" | "pausedUP" | "stoppedUP" | "queuedUP" | "forcedUP") {
        return Verdict::Termine;
    }
    if t.progress >= 1.0 && matches!(s, "error" | "missingFiles") {
        return Verdict::EnCours(format!("le client signale une erreur ({s})"));
    }
    Verdict::EnCours(format!("téléchargement en cours ({} %)", (t.progress * 100.0).floor() as u32))
}

/// Chemin vu par qBittorrent → chemin local (préfixe le plus long).
pub fn to_local(p: &str, map: &BTreeMap<String, String>) -> PathBuf {
    let best = map.iter().filter_map(|(k, v)| crate::paths::inside(p, k).map(|rest| (k.len(), v, rest))).max_by_key(|x| x.0);
    match best {
        Some((_, v, "")) => PathBuf::from(crate::paths::trim(v)),
        // client sous Windows, appli sous Linux/Docker : « Film\a.mkv » devient « Film/a.mkv »
        Some((_, v, rest)) => Path::new(crate::paths::trim(v)).join(if crate::paths::windows(p) && !crate::paths::windows(v) { rest.replace('\\', "/") } else { rest.to_string() }),
        None => PathBuf::from(p),
    }
}

impl Snapshot {
    pub fn from_torrents(list: Vec<Torrent>, map: &BTreeMap<String, String>) -> Snapshot {
        Snapshot { torrents: list.into_iter().filter(|t| !t.content_path.is_empty()).map(|t| (to_local(&t.content_path, map), t)).collect() }
    }

    /// Verdict pour un élément du dossier d'arrivée : les torrents dont le contenu est cet élément ou est dedans.
    pub fn verdict(&self, item: &Path) -> Verdict {
        let mine: Vec<&Torrent> = self.torrents.iter().filter(|(p, _)| p == item || p.starts_with(item)).map(|(_, t)| t).collect();
        if mine.is_empty() {
            return Verdict::Inconnu;
        }
        for t in &mine {
            if let Verdict::EnCours(m) = state_verdict(t) {
                return Verdict::EnCours(format!("Client de téléchargement : {m}"));
            }
        }
        Verdict::Termine
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build().unwrap()
}

fn plain(e: reqwest::Error) -> String {
    e.without_url().to_string()
}

/// Session déjà ouverte (adresse + identifiant → cookie). qBittorrent ne garde qu'un nombre limité de sessions : en ouvrir
/// une nouvelle à chaque analyse éjectait celle du navigateur de l'utilisateur, qui devait se reconnecter sans cesse.
static SESSION: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

fn session_connue(cle: &str) -> Option<String> {
    SESSION.lock().unwrap().as_ref().filter(|(k, _)| k == cle).map(|(_, sid)| sid.clone())
}

fn oublier_session() {
    *SESSION.lock().unwrap() = None;
}

async fn ouvrir_session(c: &reqwest::Client, base: &str, user: &str, pass: &str) -> Result<String, String> {
    let body = format!("username={}&password={}", enc(user), enc(pass));
    let r = c
        .post(format!("{base}/api/v2/auth/login"))
        .header("Referer", base)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("qBittorrent injoignable : {}", plain(e)))?;
    if r.status().as_u16() == 403 {
        return Err("qBittorrent refuse la connexion (trop d'essais ratés ? réessayez dans quelques minutes)".into());
    }
    let sid = r
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|v| v.split(';').next().filter(|c| is_session_cookie(c)).map(String::from));
    let text = r.text().await.unwrap_or_default();
    sid.ok_or_else(|| if text.trim() == "Fails." { "identifiant ou mot de passe qBittorrent refusé".into() } else { "qBittorrent n'a pas ouvert de session".into() })
}

/// Lit la liste des torrents. La session ouverte est réutilisée ; on ne se reconnecte que si qBittorrent l'a perdue
/// (redémarrage, expiration).
pub async fn fetch(url: &str, user: &str, pass: &str) -> Result<Vec<Torrent>, String> {
    let base = url.trim().trim_end_matches('/').to_string();
    let c = client();
    let cle = format!("{base}|{user}");
    for essai in 0..2 {
        let (sid, reutilisee) = match (essai, session_connue(&cle)) {
            (0, Some(sid)) => (sid, true),
            _ => {
                let sid = ouvrir_session(&c, &base, user, pass).await?;
                *SESSION.lock().unwrap() = Some((cle.clone(), sid.clone()));
                (sid, false)
            }
        };
        let r = c.get(format!("{base}/api/v2/torrents/info")).header("Cookie", &sid).header("Referer", &base).send().await.map_err(|e| format!("qBittorrent : {}", plain(e)))?;
        if reutilisee && matches!(r.status().as_u16(), 401 | 403) {
            oublier_session();
            continue;
        }
        if !r.status().is_success() {
            oublier_session();
            return Err(format!("qBittorrent a répondu {}", r.status()));
        }
        return r.json::<Vec<Torrent>>().await.map_err(|e| format!("réponse de qBittorrent illisible : {}", plain(e)));
    }
    Err("qBittorrent n'a pas ouvert de session".into())
}

/// Cookie de session : « SID=… » (qBittorrent 4) ou « QBT_SID_8085=… » (qBittorrent 5).
fn is_session_cookie(c: &str) -> bool {
    let name = c.split('=').next().unwrap_or("");
    name == "SID" || name.starts_with("QBT_SID")
}

/// Encodage « formulaire » d'une valeur (le mot de passe peut contenir des caractères spéciaux).
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(name: &str, path: &str, progress: f64, state: &str) -> Torrent {
        Torrent { name: name.into(), content_path: path.into(), progress, state: state.into(), hash: String::new() }
    }
    fn map() -> BTreeMap<String, String> {
        [("/downloads".to_string(), "/run/media/kev/Sauvegarde/Torrents".to_string()), ("/X".to_string(), "/run/media/kev/Sauvegarde/X".to_string())].into()
    }

    #[test]
    fn chemins_vus_par_qbittorrent() {
        let m = map();
        assert_eq!(to_local("/downloads/Film.2020", &m), PathBuf::from("/run/media/kev/Sauvegarde/Torrents/Film.2020"));
        assert_eq!(to_local("/X/a/b.mkv", &m), PathBuf::from("/run/media/kev/Sauvegarde/X/a/b.mkv"));
        let w: BTreeMap<String, String> = [("D:\\DL".to_string(), "/media/dl".to_string()), ("/data".into(), "E:\\Data\\".into())].into();
        assert_eq!(to_local("D:\\DL\\Film\\a.mkv", &w), PathBuf::from("/media/dl/Film/a.mkv"), "client sous Windows");
        assert_eq!(to_local("D:\\DL2\\a", &w), PathBuf::from("D:\\DL2\\a"));
        assert_eq!(to_local("/data", &w), PathBuf::from("E:\\Data"));
        assert_eq!(to_local("/downloads2/x", &m), PathBuf::from("/downloads2/x"), "« /downloads2 » n'est pas « /downloads »");
        assert_eq!(to_local("/downloads", &m), PathBuf::from("/run/media/kev/Sauvegarde/Torrents"));
    }

    #[test]
    fn verdicts() {
        let s = Snapshot::from_torrents(
            vec![
                t("fini", "/downloads/Fini.S01", 1.0, "stalledUP"),
                t("partage", "/downloads/Partage", 1.0, "uploading"),
                t("encours", "/downloads/EnCours", 0.42, "downloading"),
                t("verif", "/downloads/Verif", 1.0, "checkingUP"),
                t("deplace", "/downloads/Deplace", 1.0, "moving"),
                t("pause", "/downloads/Pause", 0.5, "pausedDL"),
                t("seul", "/downloads/Seul.mkv", 1.0, "pausedUP"),
            ],
            &map(),
        );
        let r = |n: &str| PathBuf::from("/run/media/kev/Sauvegarde/Torrents").join(n);
        assert_eq!(s.verdict(&r("Fini.S01")), Verdict::Termine);
        assert_eq!(s.verdict(&r("Partage")), Verdict::Termine);
        assert_eq!(s.verdict(&r("Seul.mkv")), Verdict::Termine);
        assert!(matches!(s.verdict(&r("EnCours")), Verdict::EnCours(m) if m.contains("42 %")));
        assert!(matches!(s.verdict(&r("Verif")), Verdict::EnCours(m) if m.contains("vérification")));
        assert!(matches!(s.verdict(&r("Deplace")), Verdict::EnCours(_)));
        assert!(matches!(s.verdict(&r("Pause")), Verdict::EnCours(m) if m.contains("50 %")), "en pause à 50 % : pas fini");
        assert_eq!(s.verdict(&r("Inconnu")), Verdict::Inconnu);
    }

    #[test]
    fn un_dossier_avec_plusieurs_torrents_attend_le_dernier() {
        let s = Snapshot::from_torrents(vec![t("a", "/downloads/Lot/a.mkv", 1.0, "pausedUP"), t("b", "/downloads/Lot/b.mkv", 0.9, "downloading")], &map());
        assert!(matches!(s.verdict(Path::new("/run/media/kev/Sauvegarde/Torrents/Lot")), Verdict::EnCours(_)));
    }

    #[test]
    fn cookies_de_session_des_deux_versions() {
        assert!(is_session_cookie("SID=abc"));
        assert!(is_session_cookie("QBT_SID_8085=q+PG/abc"));
        assert!(!is_session_cookie("autre=1"));
        assert!(!is_session_cookie("SIDE=1"));
    }

    #[test]
    fn encodage_du_mot_de_passe() {
        assert_eq!(enc("a b&c=d%é"), "a%20b%26c%3Dd%25%C3%A9");
        assert_eq!(enc("Az09-_.~"), "Az09-_.~");
    }
}
