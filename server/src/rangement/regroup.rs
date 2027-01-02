//! Mise en ordre des séries : chaque série a UN dossier, nommé comme sur TMDB (« American Dad! (2005) »).
//!
//! Trois cas : des saisons posées seules à la racine (« Titre.S01.MULTi.1080p-GROUPE ») rejoignent le dossier de leur série,
//! plusieurs dossiers de la même série sont réunis, et un dossier de série mal nommé est renommé.
//! Rien n'est supprimé, rien n'est renommé à l'intérieur : des dossiers entiers changent de place ou de nom sur le même disque
//! (instantané), et le journal permet de tout remettre comme avant.

use crate::rangement::config::Category;
use crate::rangement::exec::unique_id;
use crate::rangement::library::{is_junk_name, LibEntry};
use crate::rangement::plan::Planner;
use crate::rangement::tmdb::{self, Candidate, Media};
use crate::rangement::{norm, parser, serveur};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize)]
pub struct Deplacement {
    pub de: PathBuf,
    pub vers: PathBuf,
    pub saisons: Vec<u16>,
    pub videos: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Genre {
    /// Plusieurs dossiers pour la même série.
    Double,
    /// Une saison posée seule à la racine.
    Saison,
    /// Un dossier de série à renommer.
    Nom,
    /// Proposition à vérifier (`raison`) : jamais comprise dans « Tout corriger ».
    Doute,
}

#[derive(Debug, Clone, Serialize)]
pub struct Groupe {
    /// Identifiant stable : le dossier de la série.
    pub id: String,
    pub categorie: Category,
    pub titre: String,
    pub annee: Option<u16>,
    pub tmdb_id: u64,
    pub dossier: PathBuf,
    /// Le dossier de la série existe déjà sous ce nom (on n'y ajoute que ce qui manque).
    pub existe: bool,
    pub genre: Genre,
    /// Ce qu'il faut regarder avant d'accepter (vide : rien).
    pub raison: String,
    /// Dans l'ordre : le dossier à renommer d'abord, puis ce qui y entre.
    pub deplacements: Vec<Deplacement>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Ecarte {
    pub chemin: PathBuf,
    pub raison: String,
    /// Titre lu dans le nom du dossier, quand choisir la fiche à la main débloque la situation.
    pub titre: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Rapport {
    pub groupes: Vec<Groupe>,
    pub ecartes: Vec<Ecarte>,
    pub dossiers_lus: usize,
    /// Séries dont le dossier est déjà bon.
    pub en_ordre: usize,
}

fn nom(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// Le même dossier, à la casse près : sur un partage Windows, « reacher (2022) » et « Reacher (2022) » ne font qu'un.
fn meme_nom(a: &Path, b: &Path) -> bool {
    a.parent() == b.parent() && nom(a).to_lowercase() == nom(b).to_lowercase()
}

/// La fiche TMDB d'un dossier de la bibliothèque, et ce qu'il faut vérifier (vide : sûr). `Err` : pas de proposition.
async fn identifier(p: &Planner, e: &LibEntry, connus: Option<&Vec<u64>>) -> Result<(Candidate, String), String> {
    let rel = parser::parse(&e.name);
    // Une fiche choisie à la main pour cette série passe avant la reconnaissance automatique.
    if let Some(ch) = p.series_choice(&rel).filter(|c| c.media == Media::Tv) {
        return p.tmdb.details(ch.media, ch.id).await.map(|c| (c, String::new())).map_err(|er| format!("TMDB : {er}"));
    }
    // Le serveur de médias connaît ce dossier : on le croit si le nom du dossier ressemble à l'un des titres de la fiche.
    let srv = serveur::nom(&p.cfg);
    let (mut bons, mut autres): (Vec<Candidate>, Vec<String>) = (vec![], vec![]);
    for id in connus.into_iter().flatten() {
        let c = p.tmdb.details(Media::Tv, *id).await.map_err(|er| format!("TMDB : {er}"))?;
        let mut titres = vec![c.title.clone(), c.original_title.clone()];
        if !serveur::plausible(&e.title, &titres) {
            titres = p.tmdb.other_titles(Media::Tv, *id).await;
        }
        if serveur::plausible(&e.title, &titres) { bons.push(c) } else { autres.push(c.title) }
    }
    let vu = autres.join(" / ");
    match (bons.len(), autres.is_empty()) {
        (0, _) => {}
        (1, true) => return Ok((bons.remove(0), String::new())),
        (1, false) => return Ok((bons.remove(0), format!("{srv} y voit aussi « {vu} » : vérifiez avant d'accepter"))),
        _ => return Err(format!("{srv} hésite entre « {} » : choisissez la bonne série", bons.iter().map(|c| c.title.as_str()).collect::<Vec<_>>().join(" / "))),
    }
    if e.title.is_empty() {
        return Err("titre illisible dans le nom du dossier".into());
    }
    // un dossier de série n'annonce pas toujours sa saison (« reacher ») : on cherche quand même une série, pas un film
    let mut rel = rel;
    rel.episodes.clear();
    rel.seasons = e.seasons.iter().copied().collect();
    rel.complete = true;
    let cands = p.tmdb.identify(&rel).await.map_err(|er| format!("TMDB : {er}"))?;
    // « Terminal (2024) » : le même titre et la même année, une seule fiche les a
    let t = norm::key(&e.title);
    let exactes: Vec<&Candidate> = cands.iter().filter(|c| rel.year.is_some() && c.year == rel.year && (norm::key(&c.title) == t || norm::key(&c.original_title) == t)).collect();
    let exacte = (exactes.len() == 1).then(|| exactes[0].clone());
    if exacte.is_none() && !tmdb::is_confident(&cands) {
        return Err(if autres.is_empty() { "TMDB hésite entre plusieurs séries, ou ne la trouve pas : choisissez la bonne".into() } else { format!("{srv} y voit « {vu} », mais le nom du dossier n'y ressemble pas : choisissez la bonne série") });
    }
    let c = exacte.unwrap_or_else(|| cands[0].clone());
    if !autres.is_empty() {
        return Ok((c, format!("{srv} l'a reconnue comme « {vu} » : vérifiez avant d'accepter")));
    }
    if let (Some(a), Some(b)) = (rel.year, c.year) {
        // le nom peut porter l'année d'une saison plus récente, jamais d'avant la série ; loin de là, c'est peut-être une autre
        let derniere = b + e.seasons.iter().max().copied().unwrap_or(1).max(1) + 1;
        if a + 1 < b || a > derniere {
            return Ok((c, format!("le nom du dossier dit {a}, mais cette série date de {b} sur TMDB : vérifiez avant d'accepter")));
        }
    }
    let manque: Vec<String> = match p.tmdb.tv_seasons(c.id).await {
        Ok(l) => e.seasons.iter().filter(|s| **s > 0 && !l.contains(s)).map(|s| s.to_string()).collect(),
        Err(_) => vec![],
    };
    if !manque.is_empty() {
        return Ok((c, format!("la fiche TMDB n'a pas la saison {} : vérifiez avant d'accepter", manque.join(", "))));
    }
    Ok((c, String::new()))
}

/// Prépare la mise en ordre (lecture seule). `filtre` : ne regarder que les séries dont le nom contient ce texte.
/// `progres` est appelé après chaque dossier traité (fait, total).
pub async fn plan(p: &Planner, filtre: Option<&str>, progres: &(dyn Fn(usize, usize) + Sync)) -> Rapport {
    let want = filtre.map(norm::key).filter(|f| !f.is_empty());
    let mut rap = Rapport::default();
    let mut todo: Vec<(Category, PathBuf, LibEntry)> = Vec::new();
    for (cat, list) in &p.series {
        let Some(root) = p.cfg.destinations.get(cat) else { continue };
        for e in list.iter().filter(|e| want.as_ref().map_or(true, |w| norm::key(&e.name).contains(w.as_str()))) {
            rap.dossiers_lus += 1;
            if e.videos == 0 {
                if e.bare {
                    rap.ecartes.push(Ecarte { chemin: e.path.clone(), raison: "dossier sans vidéo : laissé tel quel".into(), titre: None });
                }
                continue;
            }
            todo.push((*cat, root.clone(), e.clone()));
        }
    }
    progres(0, todo.len());
    let connus = serveur::par_dossier(&p.cfg).await.unwrap_or_default();
    // un film dans son dossier (dessin animé, spectacle…) n'est pas une série : ni saison, ni épisode, et le serveur ne dit pas le contraire
    todo.retain(|(_, _, e)| e.bare || !e.seasons.is_empty() || !e.episodes.is_empty() || connus.contains_key(&e.name));
    let total = todo.len();
    let fait = AtomicUsize::new(0);
    let fiches: Vec<_> = futures::stream::iter(todo)
        .map(|(cat, root, e)| {
            let (connus, fait) = (&connus, &fait);
            async move {
                let r = identifier(p, &e, connus.get(&e.name)).await;
                progres(fait.fetch_add(1, Ordering::Relaxed) + 1, total);
                (cat, root, e, r)
            }
        })
        .buffered(6)
        .collect()
        .await;

    // les dossiers d'une même série, ensemble
    let mut series: Vec<(Category, PathBuf, Candidate, Vec<(LibEntry, String)>)> = Vec::new();
    for (cat, root, e, r) in fiches {
        match r {
            Err(raison) => rap.ecartes.push(Ecarte { titre: (!raison.starts_with("TMDB : ")).then(|| if e.title.is_empty() { e.name.clone() } else { e.title.clone() }), chemin: e.path.clone(), raison }),
            Ok(_) if p.en_partage(&e.path) => rap.ecartes.push(Ecarte { chemin: e.path.clone(), raison: "un téléchargement est encore partagé depuis ce dossier : laissé tel quel".into(), titre: None }),
            Ok((c, doute)) => match series.iter_mut().find(|s| s.0 == cat && s.2.id == c.id) {
                Some(s) => s.3.push((e, doute)),
                None => series.push((cat, root, c, vec![(e, doute)])),
            },
        }
    }
    let mut memes: HashMap<PathBuf, usize> = HashMap::new();
    for (_, root, c, _) in &series {
        *memes.entry(p.show_folder(c, root)).or_default() += 1;
    }
    for (cat, root, c, dossiers) in series {
        let show = p.show_folder(&c, &root);
        // deux fiches du même titre et de la même année : on ne mélange pas deux séries
        if memes[&show] > 1 && !dossiers.iter().all(|(e, _)| e.path == show) {
            rap.ecartes.extend(dossiers.iter().map(|(e, _)| Ecarte { chemin: e.path.clone(), raison: format!("une autre série porte le nom « {} »", nom(&show)), titre: None }));
            continue;
        }
        match groupe(cat, &c, show, &dossiers) {
            Ok(Some(g)) => rap.groupes.push(g),
            Ok(None) => rap.en_ordre += 1,
            Err(mut l) => rap.ecartes.append(&mut l),
        }
    }
    rap.groupes.sort_by(|a, b| norm::key(&a.titre).cmp(&norm::key(&b.titre)));
    rap.ecartes.sort_by(|a, b| a.chemin.cmp(&b.chemin));
    rap
}

/// Ce qu'il faut faire pour qu'une série n'ait qu'un dossier, `show`. `None` : c'est déjà le cas.
fn groupe(cat: Category, c: &Candidate, show: PathBuf, dossiers: &[(LibEntry, String)]) -> Result<Option<Groupe>, Vec<Ecarte>> {
    let refus = |raison: String| Err(dossiers.iter().map(|(e, _)| Ecarte { chemin: e.path.clone(), raison: raison.clone(), titre: None }).collect::<Vec<_>>());
    let dep = |e: &LibEntry, de: PathBuf, vers: PathBuf| Deplacement { de, vers, saisons: e.seasons.iter().copied().collect(), videos: e.videos };
    let vrais: Vec<&LibEntry> = dossiers.iter().map(|(e, _)| e).filter(|e| !e.bare || e.path == show).collect();
    let seules: Vec<&LibEntry> = dossiers.iter().map(|(e, _)| e).filter(|e| e.bare && e.path != show).collect();
    // le dossier qui reste : celui qui porte déjà le bon nom, sinon le plus rempli
    let garde = vrais.iter().copied().find(|e| e.path == show).or_else(|| vrais.iter().copied().max_by_key(|e| e.videos));
    let mut deps = Vec::new();
    let existe = show.is_dir();
    if let Some(g) = garde.filter(|g| g.path != show) {
        if existe && !meme_nom(&g.path, &show) {
            return refus(format!("« {} » existe déjà : à réunir à la main", nom(&show)));
        }
        deps.push(dep(g, g.path.clone(), show.clone()));
    }
    // là où regarder ce qui existe déjà, avant que le dossier gardé ne change de nom
    let actuel = garde.map(|g| g.path.clone()).unwrap_or_else(|| show.clone());
    let mut arrivent: BTreeSet<String> = BTreeSet::new();
    for e in vrais.iter().filter(|e| garde.is_some_and(|g| g.path != e.path)) {
        let Ok(rd) = fs::read_dir(&e.path) else { return refus("dossier illisible".into()) };
        let mut enfants: Vec<String> = rd.filter_map(|x| x.ok()).map(|x| x.file_name().to_string_lossy().to_string()).collect();
        enfants.sort();
        for n in enfants {
            if actuel.join(&n).exists() || !arrivent.insert(n.to_lowercase()) {
                if is_junk_name(&n) {
                    continue; // « @eaDir »… : reste où il est
                }
                return refus(format!("« {n} » est dans plusieurs dossiers de cette série : à réunir à la main"));
            }
            deps.push(dep(e, e.path.join(&n), show.join(&n)));
        }
    }
    for e in &seules {
        if actuel.join(&e.name).exists() || !arrivent.insert(e.name.to_lowercase()) {
            return refus(format!("« {} » existe déjà dans le dossier de la série", e.name));
        }
        deps.push(dep(e, e.path.clone(), show.join(&e.name)));
    }
    if deps.is_empty() {
        return Ok(None);
    }
    // Les mêmes numéros d'épisodes dans deux dossiers : deux versions d'une saison, ou deux saisons mal numérotées (« Paris
    // Police 1905 », numérotée S01 comme « 1900 »). Une fois réunies, on ne les distinguerait plus : au propriétaire de voir.
    let mut vus = BTreeSet::new();
    let doublons = dossiers.iter().flat_map(|(e, _)| e.episodes.iter()).any(|x| !vus.insert(*x));
    let raison = match dossiers.iter().map(|(_, d)| d).find(|d| !d.is_empty()) {
        Some(d) => d.clone(),
        None if doublons => "les mêmes numéros d'épisodes sont dans plusieurs dossiers (deux versions, ou deux saisons différentes) : regardez avant d'accepter".into(),
        None => String::new(),
    };
    let genre = match (raison.is_empty(), dossiers.len() > 1, seules.is_empty()) {
        (false, _, _) => Genre::Doute,
        (_, true, _) => Genre::Double,
        (_, _, false) => Genre::Saison,
        _ => Genre::Nom,
    };
    Ok(Some(Groupe { id: show.to_string_lossy().to_string(), categorie: cat, titre: c.title.clone(), annee: c.year, tmdb_id: c.id, existe, dossier: show, genre, raison, deplacements: deps }))
}

/// Arbre « avant → après » d'un groupe (texte, noms exacts).
pub fn arbre(g: &Groupe) -> String {
    let racine = g.dossier.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let (renomme, entrent): (Vec<&Deplacement>, Vec<&Deplacement>) = g.deplacements.iter().partition(|d| d.vers == g.dossier);
    let note = match renomme.first() {
        Some(d) => format!("   ← s'appelait {}/", nom(&d.de)),
        None if g.existe => String::new(),
        None => "   (nouveau dossier)".into(),
    };
    let mut s = format!("{racine}/\n└── {}/{note}\n", nom(&g.dossier));
    for (i, d) in entrent.iter().enumerate() {
        let br = if i + 1 == entrent.len() { "└──" } else { "├──" };
        let (barre, dossier) = (if d.de.extension().and_then(|x| x.to_str()).map_or(false, parser::is_video_ext) { "" } else { "/" }, d.de.parent().map(nom).unwrap_or_default());
        s.push_str(&format!("    {br} {}{barre}   ← déplacé depuis {dossier}/\n", nom(&d.vers)));
    }
    s
}

// ---------- Exécution et journal ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paire {
    pub de: PathBuf,
    pub vers: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trace {
    pub id: String,
    pub t: u64,
    pub titre: String,
    pub dossier: PathBuf,
    /// Le dossier de la série a été créé par ce regroupement.
    pub cree: bool,
    pub paires: Vec<Paire>,
    /// « fait » ou « annule »
    pub statut: String,
}

/// Où se trouve maintenant `p`, après ces déplacements (dans l'ordre). `None` : il n'a pas bougé.
pub fn suivre(p: &Path, paires: &[Paire]) -> Option<PathBuf> {
    let mut ici = p.to_path_buf();
    for x in paires {
        if let Ok(reste) = ici.strip_prefix(&x.de) {
            ici = if reste.as_os_str().is_empty() { x.vers.clone() } else { x.vers.join(reste) };
        }
    }
    (ici != p).then_some(ici)
}

/// Les mêmes déplacements, à l'envers.
pub fn inverse(paires: &[Paire]) -> Vec<Paire> {
    paires.iter().rev().map(|p| Paire { de: p.vers.clone(), vers: p.de.clone() }).collect()
}

pub struct Journal {
    path: PathBuf,
}

impl Journal {
    pub fn new(data_dir: &Path) -> Journal {
        Journal { path: data_dir.join("regroupements.json") }
    }
    pub fn all(&self) -> Vec<Trace> {
        fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    fn save(&self, v: &[Trace]) {
        if let Ok(t) = serde_json::to_string_pretty(v) {
            let tmp = self.path.with_extension("tmp");
            if fs::write(&tmp, t).is_ok() {
                let _ = fs::rename(&tmp, &self.path);
            }
        }
    }
    fn add(&self, t: Trace) {
        let mut v = self.all();
        v.push(t);
        self.save(&v);
    }
    fn set(&self, id: &str, statut: &str) {
        let mut v = self.all();
        if let Some(t) = v.iter_mut().find(|t| t.id == id) {
            t.statut = statut.into();
        }
        self.save(&v);
    }
}

fn est_lien(p: &Path) -> bool {
    fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

/// Fait les déplacements dans l'ordre. Au premier échec, ce qui a été fait est remis en place.
fn deplacer(paires: &[Paire]) -> Result<(), String> {
    for (i, p) in paires.iter().enumerate() {
        let r = if p.vers.exists() && !meme_nom(&p.de, &p.vers) { Err(format!("« {} » existe déjà", p.vers.display())) } else { fs::rename(&p.de, &p.vers).map_err(|e| e.to_string()) };
        if let Err(e) = r {
            for p in paires[..i].iter().rev() {
                let _ = fs::rename(&p.vers, &p.de);
            }
            return Err(format!("déplacement de {} : {e} (tout a été remis comme avant)", p.de.display()));
        }
    }
    Ok(())
}

/// Met une série en ordre. Tout est vérifié avant le premier déplacement ; en cas d'échec en cours de route, ce qui a déjà
/// été déplacé est remis en place.
pub fn appliquer(g: &Groupe, journal: &Journal) -> Result<Trace, String> {
    let titre = match g.annee {
        Some(a) => format!("{} ({a})", g.titre),
        None => g.titre.clone(),
    };
    let paires: Vec<Paire> = g.deplacements.iter().map(|d| Paire { de: d.de.clone(), vers: d.vers.clone() }).collect();
    reunir(&titre, &g.dossier, &paires, journal)
}

/// Comme `appliquer`, à partir des seuls déplacements.
pub fn reunir(titre: &str, dossier: &Path, paires: &[Paire], journal: &Journal) -> Result<Trace, String> {
    if paires.is_empty() {
        return Err("rien à déplacer".into());
    }
    let racine = dossier.parent().ok_or("dossier de série sans parent")?;
    for p in paires {
        if !p.de.exists() || est_lien(&p.de) {
            return Err(format!("« {} » n'existe plus ou n'est pas un dossier", p.de.display()));
        }
        // à la racine de la bibliothèque, ou dans un autre dossier de la série posé à cette racine
        let parent = p.de.parent();
        if parent != Some(racine) && parent.and_then(|x| x.parent()) != Some(racine) {
            return Err(format!("« {} » n'est pas à la racine de la bibliothèque : refusé", p.de.display()));
        }
        if p.vers != dossier && p.vers.parent() != Some(dossier) {
            return Err("destination hors du dossier de la série : refusé".into());
        }
        if p.vers.exists() && !meme_nom(&p.de, &p.vers) {
            return Err(format!("« {} » existe déjà", p.vers.display()));
        }
    }
    if est_lien(dossier) {
        return Err("le dossier de la série est un lien : refusé".into());
    }
    let cree = !dossier.exists() && !paires.iter().any(|p| p.vers == dossier);
    if cree {
        fs::create_dir(dossier).map_err(|e| format!("création de {} : {e}", dossier.display()))?;
    }
    if let Err(e) = deplacer(paires) {
        if cree {
            let _ = fs::remove_dir(dossier);
        }
        return Err(e);
    }
    // un dossier de la même série, vidé dans l'autre : retiré (seulement s'il ne reste vraiment rien)
    for d in paires.iter().filter_map(|p| p.de.parent()).filter(|d| *d != racine).collect::<BTreeSet<_>>() {
        let _ = fs::remove_dir(d);
    }
    let t = Trace {
        id: format!("g-{}", unique_id()),
        t: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        titre: titre.into(),
        dossier: dossier.to_path_buf(),
        cree,
        paires: paires.to_vec(),
        statut: "fait".into(),
    };
    journal.add(t.clone());
    Ok(t)
}

/// Remet chaque dossier à sa place et à son nom d'origine ; retire le dossier de la série s'il est vide.
pub fn annuler(id: &str, journal: &Journal) -> Result<Trace, String> {
    let t = journal.all().into_iter().find(|t| t.id == id).ok_or("regroupement introuvable")?;
    if t.statut != "fait" {
        return Err("ce regroupement n'est pas actif".into());
    }
    for p in &t.paires {
        if !p.vers.exists() {
            return Err(format!("« {} » n'est plus là : annulation refusée", p.vers.display()));
        }
        if p.de.exists() && !meme_nom(&p.de, &p.vers) {
            return Err(format!("« {} » existe déjà : annulation refusée", p.de.display()));
        }
    }
    for d in t.paires.iter().filter_map(|p| p.de.parent()) {
        fs::create_dir_all(d).map_err(|e| format!("création de {} : {e}", d.display()))?;
    }
    deplacer(&inverse(&t.paires))?;
    if t.cree || !t.paires.iter().any(|p| p.vers == t.dossier) {
        let _ = fs::remove_dir(&t.dossier); // seulement s'il est vide
    }
    journal.set(id, "annule");
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groupe(root: &Path, noms: &[&str]) -> Groupe {
        let show = root.join("Vrais voisins, faux amis (2025)");
        Groupe {
            id: show.to_string_lossy().to_string(),
            categorie: Category::Serie,
            titre: "Vrais voisins, faux amis".into(),
            annee: Some(2025),
            tmdb_id: 1,
            existe: show.is_dir(),
            genre: Genre::Saison,
            raison: String::new(),
            deplacements: noms.iter().map(|n| Deplacement { de: root.join(n), vers: show.join(n), saisons: vec![1], videos: 1 }).collect(),
            dossier: show,
        }
    }

    #[test]
    fn regroupe_puis_annule() {
        let t = tempfile::tempdir().unwrap();
        let s1 = "Your.Friends.and.Neighbors.S01.MULTi.1080p.WEB.H265-FW";
        fs::create_dir_all(t.path().join(s1)).unwrap();
        fs::write(t.path().join(s1).join("e01.mkv"), "x").unwrap();
        let j = Journal::new(t.path());
        let g = groupe(t.path(), &[s1]);
        let tr = appliquer(&g, &j).unwrap();
        assert!(tr.cree);
        assert!(t.path().join("Vrais voisins, faux amis (2025)").join(s1).join("e01.mkv").exists());
        assert!(!t.path().join(s1).exists());
        annuler(&tr.id, &j).unwrap();
        assert!(t.path().join(s1).join("e01.mkv").exists());
        assert!(!t.path().join("Vrais voisins, faux amis (2025)").exists(), "dossier créé puis retiré");
        assert_eq!(j.all()[0].statut, "annule");
        // on ne peut pas annuler deux fois
        assert!(annuler(&tr.id, &j).is_err());
    }

    #[test]
    fn dossier_de_serie_existant_conserve_a_l_annulation() {
        let t = tempfile::tempdir().unwrap();
        let show = t.path().join("Vrais voisins, faux amis (2025)");
        fs::create_dir_all(show.join("S02")).unwrap();
        fs::write(show.join("S02/x.mkv"), "x").unwrap();
        let s1 = "Your.Friends.and.Neighbors.S01.MULTi.1080p.WEB.H265-FW";
        fs::create_dir_all(t.path().join(s1)).unwrap();
        let j = Journal::new(t.path());
        let tr = appliquer(&groupe(t.path(), &[s1]), &j).unwrap();
        assert!(!tr.cree);
        annuler(&tr.id, &j).unwrap();
        assert!(show.join("S02/x.mkv").exists(), "le dossier de la série n'est pas touché");
    }

    #[test]
    fn refuse_destination_existante_et_ne_touche_a_rien() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = ("Show.S01.1080p-A", "Show.S02.1080p-A");
        fs::create_dir_all(t.path().join(a)).unwrap();
        fs::create_dir_all(t.path().join(b)).unwrap();
        let show = t.path().join("Vrais voisins, faux amis (2025)");
        fs::create_dir_all(show.join(b)).unwrap(); // déjà là
        let j = Journal::new(t.path());
        let r = appliquer(&groupe(t.path(), &[a, b]), &j);
        assert!(r.is_err());
        assert!(t.path().join(a).is_dir() && t.path().join(b).is_dir(), "rien n'a bougé");
        assert!(j.all().is_empty());
    }

    #[test]
    fn refuse_un_dossier_qui_n_est_pas_a_la_racine() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("autre/encore/Show.S01-A")).unwrap();
        let mut g = groupe(t.path(), &["Show.S01-A"]);
        g.deplacements[0].de = t.path().join("autre/encore/Show.S01-A");
        assert!(appliquer(&g, &Journal::new(t.path())).is_err());
    }

    #[test]
    fn arbre_avec_noms_exacts() {
        let g = groupe(Path::new("/nonexistent-test-root/series"), &["Your.Friends.and.Neighbors.S01.MULTi.1080p.WEB.H265-FW"]);
        let a = arbre(&g);
        assert!(a.contains("Vrais voisins, faux amis (2025)/") && a.contains("(nouveau dossier)"));
        assert!(a.contains("Your.Friends.and.Neighbors.S01.MULTi.1080p.WEB.H265-FW/"));
    }

    fn put(root: &Path, p: &str) {
        fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
        fs::write(root.join(p), p).unwrap();
    }

    /// Tous les fichiers de la bibliothèque (chemins relatifs).
    fn photo(root: &Path) -> Vec<String> {
        let mut v: Vec<String> = walkdir::WalkDir::new(root).into_iter().filter_map(|e| e.ok()).map(|e| e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/")).filter(|p| !p.is_empty() && p != "regroupements.json").collect();
        v.sort();
        v
    }

    fn proposer(root: &Path, titre: &str, annee: u16) -> Result<Option<Groupe>, Vec<Ecarte>> {
        let c = Candidate { id: 7, media: Media::Tv, title: titre.into(), original_title: titre.into(), year: Some(annee), genres: vec![], countries: vec![], poster: None, overview: String::new(), popularity: 1.0, sim: 1.0, score: 1.0 };
        let l: Vec<(LibEntry, String)> = crate::rangement::library::scan_series(root).unwrap().into_iter().map(|e| (e, String::new())).collect();
        super::groupe(Category::Serie, &c, root.join(format!("{titre} ({annee})")), &l)
    }

    #[test]
    fn deux_dossiers_et_une_saison_seule_deviennent_un_seul_dossier() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        put(r, "special ops lioness/Special.Ops.Lioness.S01-FW/Lioness.S01E01.mkv");
        put(r, "special ops lioness/Special.Ops.Lioness.S02-TFA/Lioness.S02E01.mkv");
        put(r, "special ops lioness/notes.txt");
        put(r, "Lioness (2023)/Lioness.S03-GL0P/Lioness.S03E01.mkv");
        put(r, "Lioness.S04.MULTi.1080p-X/Lioness.S04E01.mkv");
        let avant = photo(r);
        let g = proposer(r, "Lioness", 2023).unwrap().unwrap();
        assert_eq!((g.genre, g.existe, g.deplacements.len()), (Genre::Double, true, 4));
        let j = Journal::new(r);
        let tr = appliquer(&g, &j).unwrap();
        assert_eq!(photo(r).iter().filter(|p| !p.contains('/')).collect::<Vec<_>>(), ["Lioness (2023)"], "un seul dossier à la racine");
        for s in ["Special.Ops.Lioness.S01-FW/Lioness.S01E01.mkv", "Special.Ops.Lioness.S02-TFA/Lioness.S02E01.mkv", "Lioness.S03-GL0P/Lioness.S03E01.mkv", "Lioness.S04.MULTi.1080p-X/Lioness.S04E01.mkv", "notes.txt"] {
            assert!(r.join("Lioness (2023)").join(s).exists(), "{s}");
        }
        assert_eq!(proposer(r, "Lioness", 2023).unwrap().map(|g| g.id), None, "plus rien à faire ensuite");
        annuler(&tr.id, &j).unwrap();
        assert_eq!(photo(r), avant, "tout est revenu");
    }

    #[test]
    fn dossier_mal_nomme_renomme_et_rejoint() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let vieux = "Old Dad.S01-S17.MULTI.1080p.WEB.x264-FTMVHD";
        put(r, &format!("{vieux}/Old Dad.S01.MULTI-FTMVHD/Old.Dad.S01E01.mkv"));
        put(r, &format!("{vieux}/Old.Dad.S18.MULTi-FW/Old.Dad.S18E01.mkv"));
        // seul : un simple changement de nom, l'intérieur ne bouge pas
        let g = proposer(r, "Old Dad!", 2005).unwrap().unwrap();
        assert_eq!((g.genre, g.deplacements.len(), g.deplacements[0].vers.clone()), (Genre::Nom, 1, r.join("Old Dad! (2005)")));
        assert!(arbre(&g).contains(&format!("└── Old Dad! (2005)/   ← s'appelait {vieux}/")), "{}", arbre(&g));
        // avec une saison posée à côté : renommé d'abord, puis elle y entre ; l'annulation défait dans l'autre sens
        put(r, "Old.Dad.S22.MULTI.WEBRip-KTH/Old.Dad.S22E01.mkv");
        let avant = photo(r);
        let g = proposer(r, "Old Dad!", 2005).unwrap().unwrap();
        assert_eq!((g.genre, g.deplacements.len()), (Genre::Double, 2));
        let j = Journal::new(r);
        let tr = appliquer(&g, &j).unwrap();
        assert!(!tr.cree && !r.join(vieux).exists());
        assert!(r.join("Old Dad! (2005)/Old.Dad.S22.MULTI.WEBRip-KTH/Old.Dad.S22E01.mkv").exists() && r.join("Old Dad! (2005)/Old.Dad.S18.MULTi-FW/Old.Dad.S18E01.mkv").exists());
        annuler(&tr.id, &j).unwrap();
        assert_eq!(photo(r), avant);
    }

    #[test]
    fn rien_n_est_propose_quand_deux_dossiers_ont_le_meme_contenu() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        put(r, "show a/S01/Show.S01E01.mkv");
        put(r, "show b/S01/Show.S01E02.mkv");
        let e = proposer(r, "Show", 2020).unwrap_err();
        assert!(e.len() == 2 && e[0].raison.contains("plusieurs dossiers"), "{e:?}");
        // la même saison en deux versions, dans des dossiers différents : réunies, et on prévient
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        put(r, "show a/Show.S01.720p-X/Show.S01E01.mkv");
        put(r, "show b/Show.S01.1080p-Y/Show.S01E01.mkv");
        let g = proposer(r, "Show", 2020).unwrap().unwrap();
        assert!(g.genre == Genre::Doute && g.raison.contains("mêmes numéros"), "jamais dans « Tout corriger »");
    }

    #[test]
    fn echec_en_route_tout_revient() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        put(r, "show/S01/Show.S01E01.mkv");
        put(r, "Show.S02.1080p-A/Show.S02E01.mkv");
        put(r, "Show.S03.1080p-A/Show.S03E01.mkv");
        let mut g = proposer(r, "Show", 2020).unwrap().unwrap();
        // entre-temps, quelqu'un a posé un dossier du même nom dans la série
        put(r, "show/Show.S03.1080p-A/autre.mkv");
        let avant = photo(r);
        let j = Journal::new(r);
        assert!(appliquer(&g, &j).unwrap_err().contains("remis comme avant"));
        assert_eq!(photo(r), avant);
        assert!(j.all().is_empty());
        // un dossier d'une autre bibliothèque est refusé
        g.deplacements[1].de = r.join("show/S01/Show.S01E01.mkv");
        assert!(appliquer(&g, &j).is_err());
        assert_eq!(photo(r), avant);
    }

    #[test]
    fn un_chemin_suit_les_deplacements_dans_les_deux_sens() {
        let p = |de: &str, vers: &str| Paire { de: de.into(), vers: vers.into() };
        let l = [p("/s/vieux", "/s/Show (2020)"), p("/s/Show.S02-A", "/s/Show (2020)/Show.S02-A")];
        assert_eq!(suivre(Path::new("/s/vieux/S01/e.mkv"), &l), Some("/s/Show (2020)/S01/e.mkv".into()));
        assert_eq!(suivre(Path::new("/s/vieux"), &l), Some("/s/Show (2020)".into()));
        assert_eq!(suivre(Path::new("/s/Show.S02-A/e.mkv"), &l), Some("/s/Show (2020)/Show.S02-A/e.mkv".into()));
        assert_eq!(suivre(Path::new("/s/vieux 2/e.mkv"), &l), None, "un nom qui commence pareil est un autre dossier");
        assert_eq!(suivre(Path::new("/s/Show (2020)/Show.S02-A/e.mkv"), &inverse(&l)), Some("/s/Show.S02-A/e.mkv".into()));
        assert_eq!(suivre(Path::new("/s/Show (2020)/S01/e.mkv"), &inverse(&l)), Some("/s/vieux/S01/e.mkv".into()));
    }
}
