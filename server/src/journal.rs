//! Journal des sessions du propriétaire : ce qu'il touche à l'écran et ce que l'appli répond, pour comprendre un bug après coup.
//! Désactivé par défaut, jamais pour les invités. Il reste sur ce serveur, et ne contient ni ce qui est saisi au clavier, ni les mots de
//! passe, ni les clés.
use crate::util::{iso_from_ms, now_ms};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// Au-delà, la moitié la plus ancienne est oubliée (plusieurs semaines d'utilisation).
const MAX_BYTES: u64 = 2_000_000;

pub struct Journal {
    file: PathBuf,
    max: u64,
    lock: Mutex<()>,
}

/// Une seule ligne, sans caractère de contrôle, et pas trop longue.
fn clean(s: &str, max: usize) -> String {
    let one: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    one.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// L'appareil, en un mot, d'après ce qu'annonce le navigateur.
pub fn device(agent: &str) -> &'static str {
    [("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", "Android"), ("Windows", "Windows"), ("Macintosh", "Mac"), ("Linux", "Linux")]
        .iter()
        .find(|(k, _)| agent.contains(k))
        .map_or("?", |(_, n)| n)
}

impl Journal {
    pub fn new(file: PathBuf) -> Self {
        Journal { file, max: MAX_BYTES, lock: Mutex::new(()) }
    }

    /// `events` : (il y a combien de ms, genre, détail).
    pub fn add(&self, device: &str, events: &[(i64, String, String)]) {
        let now = now_ms();
        let text: String = events.iter().map(|(ago, k, d)| format!("{}\t{device}\t{}\t{}\n", iso_from_ms(now - ago.clamp(&0, &3_600_000)), clean(k, 20), clean(d, 300))).collect();
        let _l = self.lock.lock().unwrap();
        if let Err(e) = self.write(&text) {
            eprintln!("journal : écriture impossible {e}");
        }
    }

    fn write(&self, text: &str) -> std::io::Result<()> {
        if std::fs::metadata(&self.file).map_or(0, |m| m.len()) > self.max {
            let old = std::fs::read(&self.file)?;
            let half = &old[old.len() / 2..];
            let from = half.iter().position(|b| *b == b'\n').map_or(half.len(), |i| i + 1);
            std::fs::write(&self.file, &half[from..])?;
        }
        let mut o = std::fs::OpenOptions::new();
        o.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        o.open(&self.file)?.write_all(text.as_bytes())
    }

    pub fn text(&self) -> String {
        let _l = self.lock.lock().unwrap();
        let all = String::from_utf8_lossy(&std::fs::read(&self.file).unwrap_or_default()).into_owned();
        // La page envoie ses lignes par paquets, avec un peu de retard : remises dans l'ordre (chacune commence par son heure).
        let mut lines: Vec<&str> = all.split_inclusive('\n').collect();
        lines.sort_by_key(|l| l.split('\t').next().unwrap_or(""));
        lines.concat()
    }

    pub fn clear(&self) {
        let _l = self.lock.lock().unwrap();
        let _ = std::fs::remove_file(&self.file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_ligne_par_geste_et_taille_limitee() {
        let dir = tempfile::tempdir().unwrap();
        let mut j = Journal::new(dir.path().join("sessions.log"));
        j.max = 2000;
        j.add(device("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)"), &[(0, "clic".into(), "« Ranger »\n2020\tfaux".into())]);
        let t = j.text();
        assert_eq!((t.lines().count(), t.split('\t').skip(1).collect::<Vec<_>>()), (1, vec!["iPhone", "clic", "« Ranger » 2020 faux\n"]));
        for i in 0..200 {
            j.add("Linux", &[(5, "clic".into(), format!("bouton {i} {}", "é".repeat(400)))]);
        }
        let t = j.text();
        assert!(t.len() < 3000 && t.contains("bouton 199 ") && !t.contains("iPhone"), "{}", t.len());
        assert!(t.lines().all(|l| l.split('\t').count() == 4), "aucune ligne coupée");
        j.clear();
        j.add("Mac", &[(0, "b".into(), String::new()), (900, "a".into(), String::new())]);
        assert!(j.text().find("\ta\t") < j.text().find("\tb\t"), "dans l'ordre des gestes");
        j.clear();
        assert_eq!(j.text(), "");
    }
}
