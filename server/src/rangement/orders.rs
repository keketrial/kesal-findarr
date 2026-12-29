//! « Remplacer ma version » demandé depuis la fiche d'un titre : le téléchargement est lancé tout de suite, et l'ancienne version
//! n'est échangée qu'à son arrivée (voir `api::run_orders`). Conservé dans `remplacements.json`.
use crate::store::{read_json, write_json};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Un téléchargement qui n'est pas arrivé au bout de ce délai : la demande est oubliée (rien n'a été touché).
const ATTENTE_MAX: u64 = 30 * 86400;
/// Une demande qui n'a pas pu aboutir reste affichée ce temps-là.
const BLOQUE_MAX: u64 = 7 * 86400;
/// Échecs de copie (à une heure d'intervalle) avant d'abandonner.
const ESSAIS: u32 = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Order {
    /// Empreinte du torrent.
    pub id: String,
    /// Noms possibles de l'élément dans le dossier d'arrivée.
    pub noms: Vec<String>,
    pub tv: bool,
    pub tmdb_id: u64,
    pub titre: String,
    pub t: u64,
    /// Pourquoi le remplacement n'a pas pu se faire tout seul (vide : en attente du téléchargement).
    #[serde(default)]
    pub motif: String,
    #[serde(default)]
    pub echecs: u32,
}

impl Order {
    pub fn concerne(&self, nom: &str) -> bool {
        // certains clients rangent un fichier seul dans un dossier du même nom, sans l'extension
        self.noms.iter().any(|n| n == nom || n.rsplit_once('.').is_some_and(|(s, e)| s == nom && crate::rangement::parser::is_video_ext(e)))
    }
}

pub struct Orders {
    path: PathBuf,
    liste: Mutex<Vec<Order>>,
    /// Celles dont l'échange est en train de se faire : trop tard pour les annuler. (Toujours verrouillé après `liste`.)
    en_cours: Mutex<Vec<String>>,
}

/// L'échange d'une demande est en cours, jusqu'à la destruction de cette valeur.
pub struct Started<'a>(&'a Orders, String);

impl Drop for Started<'_> {
    fn drop(&mut self) {
        self.0.en_cours.lock().unwrap().retain(|x| x != &self.1);
    }
}

impl Orders {
    pub fn load(data_dir: &Path) -> Orders {
        let path = data_dir.join("remplacements.json");
        let liste = read_json(&path).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        Orders { path, liste: Mutex::new(liste), en_cours: Mutex::new(Vec::new()) }
    }

    fn save(&self, v: &[Order]) {
        if let Err(e) = write_json(&self.path, &serde_json::to_value(v).unwrap_or_default(), false) {
            eprintln!("[erreur] remplacements.json non enregistré : {e}");
        }
    }

    pub fn all(&self) -> Vec<Order> {
        let now = crate::rangement::api::now();
        let mut v = self.liste.lock().unwrap();
        let avant = v.len();
        v.retain(|o| now.saturating_sub(o.t) < if o.motif.is_empty() { ATTENTE_MAX } else { BLOQUE_MAX });
        if v.len() != avant {
            self.save(&v);
        }
        v.clone()
    }

    pub fn waiting(&self) -> Vec<Order> {
        self.all().into_iter().filter(|o| o.motif.is_empty()).collect()
    }

    /// Une nouvelle demande pour le même téléchargement, ou pour le même film, prend la place de l'ancienne.
    pub fn add(&self, o: Order) {
        let mut v = self.liste.lock().unwrap();
        v.retain(|x| x.id != o.id && (o.tv || x.tv || x.tmdb_id != o.tmdb_id));
        v.push(o);
        self.save(&v);
    }

    /// Renvoie vrai si la demande existait encore.
    pub fn remove(&self, id: &str) -> bool {
        let mut v = self.liste.lock().unwrap();
        let avant = v.len();
        v.retain(|o| o.id != id);
        let trouve = v.len() != avant;
        if trouve {
            self.save(&v);
        }
        trouve
    }

    /// L'échange commence, si la demande existe encore et n'est pas abandonnée. À appeler juste avant de toucher aux fichiers :
    /// elle a pu être annulée pendant qu'elle attendait derrière une autre copie.
    pub fn start(&self, id: &str) -> Option<Started<'_>> {
        let v = self.liste.lock().unwrap();
        v.iter().any(|o| o.id == id && o.motif.is_empty()).then(|| {
            self.en_cours.lock().unwrap().push(id.to_string());
            Started(self, id.to_string())
        })
    }

    /// Annulée par le propriétaire. Faux si l'échange a déjà commencé (la demande est alors gardée).
    pub fn cancel(&self, id: &str) -> bool {
        let mut v = self.liste.lock().unwrap();
        if self.en_cours.lock().unwrap().iter().any(|x| x == id) {
            return false;
        }
        v.retain(|o| o.id != id);
        self.save(&v);
        true
    }

    /// Abandonne le remplacement automatique : l'élément reste dans le Rangement, au propriétaire de décider.
    pub fn block(&self, id: &str, motif: &str) {
        let mut v = self.liste.lock().unwrap();
        if let Some(o) = v.iter_mut().find(|o| o.id == id) {
            o.motif = motif.to_string();
            o.t = crate::rangement::api::now();
            self.save(&v);
        }
    }

    /// Une copie a échoué. Vrai s'il ne faut plus réessayer.
    pub fn failed(&self, id: &str) -> bool {
        let mut v = self.liste.lock().unwrap();
        let Some(o) = v.iter_mut().find(|o| o.id == id) else { return false };
        o.echecs += 1;
        let fini = o.echecs >= ESSAIS;
        self.save(&v);
        fini
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(id: &str, tv: bool, tmdb_id: u64) -> Order {
        Order { id: id.into(), noms: vec!["Film.2020.MULTi.mkv".into()], tv, tmdb_id, titre: "Film".into(), t: crate::rangement::api::now(), motif: String::new(), echecs: 0 }
    }

    #[test]
    fn la_derniere_demande_d_un_film_l_emporte_et_tout_survit_au_redemarrage() {
        let t = tempfile::tempdir().unwrap();
        let o = Orders::load(t.path());
        o.add(order("a", false, 1));
        o.add(order("b", false, 1));
        o.add(order("s1", true, 9));
        o.add(order("s2", true, 9));
        let ids = |o: &Orders| o.waiting().iter().map(|x| x.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&o), ["b", "s1", "s2"], "un film : la dernière version choisie ; une série : chaque saison compte");
        o.block("s1", "raison");
        let o = Orders::load(t.path());
        assert_eq!(ids(&o), ["b", "s2"]);
        assert_eq!(o.all().len(), 3, "bloquée : encore affichée");
        assert!(o.remove("b") && !o.remove("b"));
        assert!(!o.failed("s2") && !o.failed("s2") && o.failed("s2"), "trois échecs et on arrête");
        o.add(Order { t: 0, ..order("vieux", false, 5) });
        assert!(!ids(&o).contains(&"vieux".to_string()), "jamais arrivé : oublié");
    }

    #[test]
    fn annuler_marche_jusqu_au_debut_de_l_echange() {
        let t = tempfile::tempdir().unwrap();
        let o = Orders::load(t.path());
        o.add(order("a", false, 1));
        o.add(order("b", false, 2));
        assert!(o.cancel("a") && o.start("a").is_none(), "annulée : l'échange ne démarre pas");
        let encours = o.start("b").unwrap();
        assert!(!o.cancel("b") && o.waiting().len() == 1, "trop tard, et on ne prétend pas le contraire");
        drop(encours); // copie ratée : la demande attend de nouveau
        assert!(o.cancel("b") && o.all().is_empty());
    }

    #[test]
    fn nom_du_telechargement() {
        let o = order("a", false, 1);
        assert!(o.concerne("Film.2020.MULTi.mkv") && o.concerne("Film.2020.MULTi"));
        assert!(!o.concerne("Film.2020") && !o.concerne("Film.2020.MULTi.srt"));
    }
}
