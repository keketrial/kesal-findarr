//! Réglages (fichier TOML).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Film,
    Serie,
    DessinAnime,
    Telerealite,
    Documentaire,
    Spectacle,
}

impl Category {
    pub fn label(&self) -> &'static str {
        match self {
            Category::Film => "film",
            Category::Serie => "série",
            Category::DessinAnime => "dessin animé",
            Category::Telerealite => "télé / téléréalité",
            Category::Documentaire => "documentaire",
            Category::Spectacle => "spectacle",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Input {
    pub path: PathBuf,
    /// « auto » (l'appli devine) ou une catégorie imposée (« film », « serie »…).
    #[serde(default = "d_auto")]
    pub mode: String,
    /// « copy » (reflink / lien physique, l'original reste) ou « move ».
    #[serde(default = "d_copy")]
    pub action: String,
    /// Minutes sans changement avant de ranger.
    #[serde(default = "d_settle")]
    pub settle_minutes: u64,
    /// Ne plus afficher ce que l'appli a déjà rangé (utile avec « Copier » : les fichiers restent dans ce dossier,
    /// par exemple pour continuer à les partager avec qBittorrent, sans revenir dans la liste à chaque analyse).
    #[serde(default = "d_true")]
    pub masquer_ranges: bool,
    /// Ce dossier est celui où le client de téléchargement dépose : `path` en est le chemin vu par cette appli. Il suit le dossier
    /// de téléchargement réglé dans l'appli, et donne la correspondance « chemin vu par le client → chemin ici ». Un seul au plus.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suit_client: bool,
}
fn d_auto() -> String {
    "auto".into()
}
fn d_copy() -> String {
    "copy".into()
}
fn d_settle() -> u64 {
    30
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    /// Titre (comparé sans accents ni casse) auquel la règle s'applique.
    pub title: String,
    pub category: Category,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Langue des titres TMDB : fr-FR, es-ES, en-US…
    #[serde(default = "d_lang")]
    pub language: String,
    /// Fichier contenant la clé API TMDB (v3) ou le jeton v4 (facultatif : la clé saisie dans les Réglages est
    /// rangée dans `secrets.json`, dans le dossier de données).
    #[serde(default)]
    pub tmdb_key_file: String,
    #[serde(default)]
    pub integrations: Integrations,
    /// Nommage des fichiers rangés (par défaut : noms d'origine conservés).
    #[serde(default)]
    pub naming: crate::rangement::naming::Naming,
    /// Mode essai à blanc : l'appli analyse et propose, mais n'écrit rien. ACTIVÉ PAR DÉFAUT.
    #[serde(default = "d_true")]
    pub essai: bool,
    /// Méthode de copie : auto (reflink → lien physique → copie), reflink, hardlink ou copy.
    #[serde(default)]
    pub copy_method: crate::rangement::exec::Method,
    /// Analyse automatique toutes les N minutes (défaut 2 ; 0 = seulement à la demande).
    #[serde(default = "default_scan_interval")]
    pub scan_interval_min: u64,
    /// Après chaque analyse, range seul ce qui est sûr (ignoré en mode essai).
    #[serde(default)]
    pub auto_range: bool,
    #[serde(default = "d_data")]
    pub data_dir: PathBuf,
    #[serde(default)]
    pub inputs: Vec<Input>,
    pub destinations: BTreeMap<Category, PathBuf>,
    /// Dossiers de films supplémentaires à lire pour repérer les doublons.
    #[serde(default)]
    pub film_libraries: Vec<PathBuf>,
    #[serde(default)]
    pub rules: Vec<Rule>,
}
/// Adresses des services à prévenir (les jetons sont dans `secrets.json`, jamais dans ce fichier).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Integrations {
    #[serde(default)]
    pub plex_url: String,
    #[serde(default)]
    pub jellyfin_url: String,
    #[serde(default)]
    pub ha_url: String,
    /// Service de notification Home Assistant, ex. « notify.mobile_app_mon_iphone » (vide = pas de notification).
    #[serde(default)]
    pub ha_service: String,
    /// Forcer la bibliothèque Plex d'une catégorie (numéro de section) si la détection par nom de dossier ne suffit pas.
    #[serde(default)]
    pub plex_sections: BTreeMap<Category, String>,
    /// qBittorrent (API Web) : sert à savoir qu'un téléchargement est terminé. Le mot de passe est dans `secrets.json`.
    #[serde(default)]
    pub qbittorrent_url: String,
    /// Serveur de médias actif dans les réglages de l'appli (plex | jellyfin) ; vide = prévenir ceux qui sont réglés.
    #[serde(default)]
    pub media_server: String,
    /// Client de téléchargement choisi dans les réglages de l'appli : qbittorrent (défaut), transmission, deluge, folder.
    #[serde(default)]
    pub downloader: String,
    #[serde(default)]
    pub qbittorrent_user: String,
    /// Dossier où le client de téléchargement dépose (chemin vu par le client, repris des réglages de l'appli). Vide pour « Dossier surveillé ».
    #[serde(default)]
    pub download_dir: String,
    /// Chemin vu par qBittorrent → chemin sur cette machine (ex. « /downloads » → « /run/media/kev/Sauvegarde/Torrents »).
    #[serde(default)]
    pub qbittorrent_paths: BTreeMap<String, String>,
}

/// Secrets saisis dans l'interface : fichier à part, lisible par le seul propriétaire.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Secrets {
    #[serde(default)]
    pub tmdb: String,
    #[serde(default)]
    pub plex: String,
    #[serde(default)]
    pub jellyfin: String,
    #[serde(default)]
    pub ha: String,
    #[serde(default)]
    pub qbittorrent: String,
}

/// Écrit un fichier de façon atomique (fichier temporaire puis renommage) ; `private` : droits 600 dès la création.
pub fn write_atomic(path: &Path, data: &[u8], private: bool) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp-ecriture");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let _ = private;
    let mut f = opts.open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

impl Secrets {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("secrets.json")
    }
    pub fn load(data_dir: &Path) -> Secrets {
        let p = Self::path(data_dir);
        match std::fs::read_to_string(&p) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_else(|e| {
                // fichier abîmé : mis de côté (jamais écrasé par un fichier vide)
                let bak = p.with_extension(format!("json.corrompu-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)));
                let _ = std::fs::rename(&p, &bak);
                eprintln!("[erreur] secrets.json illisible ({e}) : conservé dans {}", bak.display());
                Secrets::default()
            }),
            Err(_) => Secrets::default(),
        }
    }
    pub fn save(&self, data_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(data_dir)?;
        write_atomic(&Self::path(data_dir), serde_json::to_string_pretty(self).unwrap_or_default().as_bytes(), true)
    }
}

fn d_true() -> bool {
    true
}
fn d_lang() -> String {
    "fr-FR".into()
}
fn d_data() -> PathBuf {
    "data".into()
}

pub fn expand_home(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Ok(h) = std::env::var("HOME") {
            return Path::new(&h).join(rest);
        }
    }
    PathBuf::from(p)
}

fn sans_barre(p: &str) -> &str {
    if p.len() > 1 { p.trim_end_matches('/') } else { p }
}

impl Config {
    /// Le dossier d'arrivée lié au client de téléchargement, s'il y en a un.
    pub fn client_input(&self) -> Option<&Input> {
        self.inputs.iter().find(|i| i.suit_client)
    }

    /// Où le client dépose, tel que cette appli le voit, d'après ce qu'on sait SANS le dossier lié : le chemin du client traduit par les
    /// correspondances avancées (identique s'il n'y en a pas). Vide si le dossier du client est inconnu.
    pub fn client_dir_here(&self) -> String {
        let c = sans_barre(self.integrations.download_dir.trim());
        if c.is_empty() {
            return String::new();
        }
        sans_barre(&crate::rangement::qbit::to_local(c, &self.integrations.qbittorrent_paths).to_string_lossy()).to_string()
    }

    /// Correspondance « chemin vu par le client → chemin ici » réellement utilisée : les lignes avancées, plus celle que donne le
    /// dossier d'arrivée lié au client (prioritaire : c'est elle que l'utilisateur voit et règle).
    pub fn client_paths(&self) -> BTreeMap<String, String> {
        let mut m = self.integrations.qbittorrent_paths.clone();
        let c = sans_barre(self.integrations.download_dir.trim());
        if let (false, Some(i)) = (c.is_empty(), self.client_input()) {
            let l = i.path.to_string_lossy();
            let l = sans_barre(l.trim());
            m.retain(|k, _| sans_barre(k) != c);
            if !l.is_empty() && l != c {
                m.insert(c.to_string(), l.to_string());
            }
        }
        m
    }

    /// Garde le lien entre le client de téléchargement et son dossier d'arrivée cohérent : un seul dossier lié, aucun si le dossier
    /// du client est inconnu, et un dossier d'arrivée qui EST le dossier du client (vu d'ici) est lié d'office.
    pub fn relink(&mut self) {
        let mut seen = false;
        let known = !self.integrations.download_dir.trim().is_empty();
        for i in self.inputs.iter_mut() {
            i.suit_client = i.suit_client && known && !seen;
            seen |= i.suit_client;
        }
        if known && !seen {
            let here = self.client_dir_here();
            if let Some(i) = self.inputs.iter_mut().find(|i| sans_barre(&i.path.to_string_lossy()) == here) {
                i.suit_client = true;
            }
        }
    }

    /// Le client enregistre désormais dans `dir` (chemin vu par lui) : le dossier d'arrivée lié suit quand on sait où ce dossier se
    /// trouve ici (même chemin qu'avant de part et d'autre, ou chemin traduit qui existe) ; sinon il reste où il est, à vérifier.
    pub fn set_client_dir(&mut self, dir: &str) -> bool {
        let dir = sans_barre(dir.trim()).to_string();
        let old = sans_barre(self.integrations.download_dir.trim()).to_string();
        if old == dir {
            return false;
        }
        let map = self.client_paths();
        self.integrations.download_dir = dir.clone();
        if dir.is_empty() {
            return true; // client « Dossier surveillé » ou dossier inconnu : le dossier d'arrivée reste surveillé tel quel
        }
        if let Some(i) = self.inputs.iter_mut().find(|i| i.suit_client) {
            let cur = sans_barre(&i.path.to_string_lossy()).to_string();
            let there = crate::rangement::qbit::to_local(&dir, &map);
            // le client remonte d'un cran (« /downloads/complete » → « /downloads ») : le dossier d'ici remonte d'autant
            let up = old.strip_prefix(&dir).filter(|r| r.starts_with('/')).and_then(|rest| cur.strip_suffix(rest)).filter(|p| !p.is_empty());
            if let Some(parent) = up.filter(|_| cur != old) {
                i.path = PathBuf::from(parent);
            } else if cur == old || cur.is_empty() || there.is_dir() {
                i.path = PathBuf::from(sans_barre(&there.to_string_lossy()));
            }
        }
        true
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        write_atomic(path, toml::to_string_pretty(self)?.as_bytes(), false)?;
        Ok(())
    }
    pub fn load(path: &Path) -> anyhow::Result<Config> {
        let txt = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("lecture de {} : {e}", path.display()))?;
        Ok(toml::from_str(&txt)?)
    }
    pub fn tmdb_secret(&self) -> anyhow::Result<String> {
        let saved = Secrets::load(&self.data_dir).tmdb;
        if !saved.trim().is_empty() {
            return Ok(saved.trim().to_string());
        }
        if self.tmdb_key_file.is_empty() {
            return Err(anyhow::anyhow!("clé TMDB non renseignée (Réglages)"));
        }
        let p = expand_home(&self.tmdb_key_file);
        let s = std::fs::read_to_string(&p)
            .map_err(|e| anyhow::anyhow!("clé TMDB introuvable ({}) : {e}", p.display()))?;
        Ok(s.trim().to_string())
    }
}

fn default_scan_interval() -> u64 {
    2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(dir: &str, lignes: &[(&str, &str)], entrees: &[(&str, bool)]) -> Config {
        let mut c = crate::rangement::api::default_config();
        c.integrations.download_dir = dir.into();
        c.integrations.qbittorrent_paths = lignes.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        c.inputs = entrees.iter().map(|(p, lie)| Input { path: p.into(), mode: "auto".into(), action: "copy".into(), settle_minutes: 30, masquer_ranges: true, suit_client: *lie }).collect();
        c
    }

    #[test]
    fn le_dossier_lie_donne_la_correspondance_et_l_emporte_sur_une_ligne_avancee() {
        // chemins identiques des deux côtés : aucune correspondance à ajouter
        assert!(cfg("/downloads", &[], &[("/downloads", true)]).client_paths().is_empty());
        // chemins différents : la correspondance vient du dossier lié, sans rien écrire
        let m = cfg("/downloads/", &[("/films-4k", "/mnt/d2/4k")], &[("/mnt/torrents/", true), ("/mnt/resilio", false)]).client_paths();
        assert_eq!(m.get("/downloads").map(String::as_str), Some("/mnt/torrents"));
        assert_eq!(m.len(), 2, "les autres lignes restent");
        // une ancienne ligne pour le même dossier ne contredit pas ce que l'utilisateur voit et règle
        let m = cfg("/downloads", &[("/downloads/", "/ancien")], &[("/mnt/nouveau", true)]).client_paths();
        assert_eq!(m.len(), 1);
        assert_eq!(m["/downloads"], "/mnt/nouveau");
        // sans dossier lié, seules les lignes avancées comptent
        assert_eq!(cfg("/downloads", &[("/downloads", "/ici")], &[("/ailleurs", false)]).client_paths()["/downloads"], "/ici");
    }

    #[test]
    fn un_seul_dossier_lie_et_seulement_si_le_dossier_du_client_est_connu() {
        let mut c = cfg("/downloads", &[("/downloads", "/mnt/t")], &[("/mnt/a", true), ("/mnt/b", true)]);
        c.relink();
        assert_eq!(c.inputs.iter().map(|i| i.suit_client).collect::<Vec<_>>(), [true, false]);
        // aucun lié : celui qui est le dossier du client (vu d'ici) le devient
        let mut c = cfg("/downloads", &[("/downloads", "/mnt/t")], &[("/mnt/a", false), ("/mnt/t/", false)]);
        c.relink();
        assert_eq!(c.inputs.iter().map(|i| i.suit_client).collect::<Vec<_>>(), [false, true]);
        // dossier du client inconnu (client « Dossier surveillé ») : plus de lien
        let mut c = cfg("", &[], &[("/mnt/a", true)]);
        c.relink();
        assert!(!c.inputs[0].suit_client);
    }

    #[test]
    fn le_dossier_lie_suit_le_dossier_du_client_quand_on_sait_ou_il_est() {
        // mêmes chemins des deux côtés : il suit tel quel
        let mut c = cfg("/downloads", &[], &[("/downloads", true)]);
        assert!(c.set_client_dir("/data/torrents/"));
        assert_eq!(c.inputs[0].path, PathBuf::from("/data/torrents"));
        assert!(!c.set_client_dir("/data/torrents"), "rien ne change");
        // chemins différents, nouveau dossier couvert par la correspondance et présent ici : il suit, sans barre finale
        let tmp = std::env::temp_dir();
        let ici = tmp.to_string_lossy().trim_end_matches('/').to_string();
        let mut c = cfg("/downloads/complete", &[("/downloads", &ici)], &[(&format!("{ici}/complete"), true)]);
        c.set_client_dir("/downloads");
        assert_eq!(c.inputs[0].path, PathBuf::from(&ici));
        // le client remonte au dossier parent, sans aucune correspondance écrite : le dossier d'ici remonte d'autant
        let mut c = cfg("/downloads/complete", &[], &[("/mnt/torrents/complete", true)]);
        c.set_client_dir("/downloads");
        assert_eq!(c.inputs[0].path, PathBuf::from("/mnt/torrents"));
        assert_eq!(c.client_paths()["/downloads"], "/mnt/torrents");
        // chemins différents et nouveau dossier introuvable ici : il ne bouge pas (à vérifier par l'utilisateur)
        let mut c = cfg("/downloads", &[], &[("/mnt/torrents", true)]);
        c.set_client_dir("/nouveau/inconnu");
        assert_eq!(c.inputs[0].path, PathBuf::from("/mnt/torrents"));
    }
}
