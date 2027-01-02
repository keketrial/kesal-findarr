//! Serveur web : API JSON + interface intégrée au binaire.

use crate::rangement::config::{Category, Config, Input, Rule, Secrets};
use crate::rangement::exec::{self, Action, Entry, History};
use crate::rangement::naming::{self, Naming};
use crate::rangement::notify;
use crate::rangement::orders::Order;
use crate::rangement::library::LibEntry;
use crate::rangement::plan::{self, Choice, Decision, Item, Planner};
use crate::rangement::tmdb::{Candidate, Media, Tmdb};
use crate::rangement::regroup::{self, Paire};
use crate::rangement::{norm, parser};
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;

use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub t: u64,
    pub niveau: &'static str,
    pub msg: String,
}

#[derive(Default)]
pub struct ScanState {
    pub running: bool,
    pub last: Option<u64>,
    pub error: Option<String>,
}

pub struct AppState {
    pub cfg_path: PathBuf,
    pub cfg: RwLock<Config>,
    pub tmdb: RwLock<Option<Arc<Tmdb>>>,
    pub planner: RwLock<Option<Arc<Planner>>>,
    pub items: RwLock<Vec<Item>>,
    pub scan: StdMutex<ScanState>,
    pub log: StdMutex<VecDeque<LogLine>>,
    pub history: History,
    /// Éléments mis de côté (« ne plus proposer »).
    pub ignores: crate::rangement::ignores::Ignores,
    /// « Remplacer ma version » demandés depuis une fiche, en attente du téléchargement.
    pub orders: crate::rangement::orders::Orders,
    /// Éléments en cours de rangement (évite les doubles clics) et file d'attente : une copie à la fois.
    pub busy: StdMutex<HashSet<String>>,
    /// Rangements lancés qui attendent leur tour (« Tout ranger ») : ils n'attendent plus rien de personne.
    pub queue: StdMutex<HashSet<String>>,
    pub gate: tokio::sync::Semaphore,
    /// Regroupement des dossiers de saison à la racine (essai à blanc puis validation).
    pub regroup: StdMutex<RegroupState>,
    pub regroup_journal: regroup::Journal,
    /// Dossiers de série déplacés depuis le démarrage : une analyse commencée avant a lu leurs anciens chemins.
    pub deplaces: StdMutex<Vec<Vec<Paire>>>,
    /// Pris pendant une mise en ordre : une analyse des séries lancée au même moment attend la fin pour lire la bibliothèque.
    ordre: tokio::sync::Mutex<()>,
    /// Une relecture de la bibliothèque attend déjà son tour : inutile d'en empiler une par série corrigée.
    relecture: std::sync::atomic::AtomicBool,
    /// Lien avec le suivi de findarr, posé au démarrage (absent dans les essais du moteur seul).
    pub follow: std::sync::OnceLock<Follow>,
}

pub struct Follow {
    /// Titres suivis en mode Auto : (série ?, numéro TMDB).
    pub automatic: Box<dyn Fn() -> Vec<(bool, u64)> + Send + Sync>,
    /// Un de ces titres vient d'être copié dans la bibliothèque.
    pub ranged: Box<dyn Fn(&str) + Send + Sync>,
    /// N'importe quel titre reconnu vient d'être rangé (série ?, numéro TMDB) : un invité l'attendait peut-être.
    pub filed: Box<dyn Fn(bool, u64) + Send + Sync>,
    /// « Remplacer ma version » : fait (nombre de films ou d'épisodes), ou laissé au propriétaire (la raison).
    pub replaced: Box<dyn Fn(&str, Result<usize, &str>) + Send + Sync>,
}

#[derive(Default)]
pub struct RegroupState {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub at: u64,
    pub filtre: String,
    pub rapport: Option<regroup::Rapport>,
}

impl AppState {
    pub fn log(&self, niveau: &'static str, msg: impl Into<String>) {
        let msg = msg.into();
        eprintln!("[{niveau}] {msg}");
        let mut l = self.log.lock().unwrap();
        l.push_back(LogLine { t: now(), niveau, msg });
        while l.len() > 500 {
            l.pop_front();
        }
    }
}

type S = Arc<AppState>;
type R<T> = Result<Json<T>, (StatusCode, String)>;

fn err500<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}
fn bad<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, e.to_string())
}

pub async fn build_tmdb(cfg: &Config) -> Option<Arc<Tmdb>> {
    let secret = cfg.tmdb_secret().ok()?;
    Tmdb::new(secret, cfg.language.clone(), &cfg.data_dir).ok().map(Arc::new)
}

/// Prépare le rangement : réglages, TMDB, historique. Rien n'est lancé ici.
pub async fn build(cfg_path: PathBuf, data_dir: PathBuf) -> anyhow::Result<S> {
    let mut cfg = if cfg_path.exists() { Config::load(&cfg_path)? } else { default_config() };
    cfg.data_dir = data_dir;
    let tmdb = build_tmdb(&cfg).await;
    let data_dir = cfg.data_dir.clone();
    let _ = std::fs::create_dir_all(&data_dir);
    let st: S = Arc::new(AppState {
        cfg_path,
        cfg: RwLock::new(cfg),
        tmdb: RwLock::new(tmdb),
        planner: RwLock::new(None),
        items: RwLock::new(vec![]),
        scan: StdMutex::new(ScanState::default()),
        log: StdMutex::new(VecDeque::new()),
        history: History::load(&data_dir),
        ignores: crate::rangement::ignores::Ignores::load(&data_dir),
        orders: crate::rangement::orders::Orders::load(&data_dir),
        busy: StdMutex::new(HashSet::new()),
        queue: StdMutex::new(HashSet::new()),
        gate: tokio::sync::Semaphore::new(1),
        regroup: StdMutex::new(RegroupState::default()),
        regroup_journal: regroup::Journal::new(&data_dir),
        deplaces: Default::default(),
        ordre: Default::default(),
        relecture: Default::default(),
        follow: Default::default(),
    });
    st.log("info", format!("Rangement démarré (kesal-findarr {})", env!("CARGO_PKG_VERSION")));
    Ok(st)
}

/// Tâches de fond : nettoyage des dossiers provisoires, analyse périodique (si réglée).
/// Rien n'est écrit tant que l'essai à blanc est actif.
pub fn start_background(st: &S) {
    tokio::spawn(sweep_loop(st.clone()));
    tokio::spawn(scheduler(st.clone()));
}

/// Les routes du rangement (à monter sous /api/rangement ; l'accès est géré par findarr : propriétaire seulement).
pub fn router(st: S) -> Router {
    Router::new()
        .route("/status", get(api_status))
        .route("/scan", post(api_scan))
        .route("/plan", get(api_plan))
        .route("/report", get(api_report))
        .route("/mode", post(api_mode))
        .route("/choice", post(api_choice))
        .route("/tmdb/search", get(api_search))
        .route("/tmdb/test", post(api_tmdb_test))
        .route("/settings", get(api_settings_get).post(api_settings_set))
        .route("/fs", get(api_fs))
        .route("/library", get(api_library))
        .route("/log", get(api_log))
        .route("/help", get(api_help))
        .route("/run", post(api_run))
        .route("/replace", post(api_replace))
        .route("/replace/cancel", post(api_replace_cancel))
        .route("/history", get(api_history))
        .route("/ignores", get(api_ignores))
        .route("/ignore", post(api_ignore))
        .route("/delete", post(api_delete))
        .route("/unignore", post(api_unignore))
        .route("/undo", post(api_undo))
        .route("/regroup", get(api_regroup))
        .route("/regroup/scan", post(api_regroup_scan))
        .route("/regroup/apply", post(api_regroup_apply))
        .route("/regroup/choice", post(api_regroup_choice))
        .route("/regroup/undo", post(api_regroup_undo))
        .route("/services/test", post(api_services_test))
        .route("/media-libraries", get(api_media_libraries))
        .route("/naming/preview", post(api_naming_preview))
        .layer(axum::middleware::map_response(crate::rangement::lang::layer))
        .with_state(st)
}

pub fn default_config() -> Config {
    Config {
        language: "fr-FR".into(),
        tmdb_key_file: String::new(),
        integrations: Default::default(),
        naming: Default::default(),
        essai: true,
        copy_method: Default::default(),
        scan_interval_min: 2,
        auto_range: false,
        data_dir: "data".into(),
        inputs: vec![],
        destinations: BTreeMap::new(),
        film_libraries: vec![],
        rules: vec![],
    }
}

// ---------- état ----------

/// Noms en cours de rangement, ou qui attendent leur tour.
fn launched(st: &S) -> HashSet<String> {
    let queue = st.queue.lock().unwrap().clone();
    &queue | &st.busy.lock().unwrap()
}

async fn api_status(State(st): State<S>) -> R<Value> {
    let cfg = st.cfg.read().await;
    let items = st.items.read().await;
    let busy = launched(&st);
    let mut counts = json!({"ranger":0,"doublon":0,"a_trier":0,"attendre":0,"ignorer":0,"fait":0});
    // Ce qui est en train d'être rangé n'attend plus rien de personne : il ne compte plus (ni dans les pastilles), sans attendre la fin de la copie.
    for it in items.iter().filter(|i| !busy.contains(&i.nom)) {
        let k = match it.decision {
            Decision::Ranger { .. } => "ranger",
            Decision::Doublon { .. } => "doublon",
            Decision::ATrier { .. } => "a_trier",
            Decision::Attendre { .. } => "attendre",
            Decision::Ignorer { .. } => "ignorer",
            Decision::Fait { .. } => "fait",
        };
        counts[k] = json!(counts[k].as_u64().unwrap_or(0) + 1);
    }
    let (scanning, dernier, erreur) = {
        let sc = st.scan.lock().unwrap();
        (sc.running, sc.last, sc.error.clone())
    };
    let secrets = Secrets::load(&cfg.data_dir);
    let planner = st.planner.read().await;
    let tmdb_ok = st.tmdb.read().await.is_some();
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "essai": cfg.essai,
        "auto_range": cfg.auto_range,
        "intervalle_min": cfg.scan_interval_min,
        "en_cours": busy.len(),
        "scanning": scanning,
        "dernier_scan": dernier,
        "erreur": erreur,
        "tmdb_ok": tmdb_ok,
        "entrees": cfg.inputs.len(),
        "destinations": cfg.destinations.len(),
        "plex": !cfg.integrations.plex_url.is_empty() && !secrets.plex.is_empty(),
        "jellyfin": !cfg.integrations.jellyfin_url.is_empty() && !secrets.jellyfin.is_empty(),
        "compteurs": counts,
        "total": items.len(),
        "films_connus": planner.as_ref().map(|p| p.movie_count()),
        "choix_retenus": planner.as_ref().map(|p| p.choices_count()),
        "langue": cfg.language,
        "remplacer": can_replace(&cfg),
        "remplacements": st.orders.all(),
    })))
}

async fn api_scan(State(st): State<S>) -> R<Value> {
    {
        let mut sc = st.scan.lock().unwrap();
        if sc.running {
            return Ok(Json(json!({"deja": true})));
        }
        sc.running = true;
        sc.error = None;
    }
    let st2 = st.clone();
    tokio::spawn(async move { run_scan_guarded(st2).await });
    Ok(Json(json!({"demarre": true})))
}

async fn run_scan(st: S) {
    st.log("info", "Analyse des dossiers d'arrivée…");
    let cfg = Arc::new(st.cfg.read().await.clone());
    let deja_deplaces = st.deplaces.lock().unwrap().len();
    let demandes = st.orders.all();
    let orders: Vec<Order> = demandes.iter().filter(|o| o.motif.is_empty()).cloned().collect();
    let result: Result<(Arc<Planner>, Vec<Item>), String> = async {
        let tmdb = st.tmdb.read().await.clone().ok_or("clé TMDB manquante ou invalide : voir Réglages")?;
        if cfg.inputs.is_empty() {
            return Err("aucun dossier d'arrivée : voir Réglages".to_string());
        }
        let (c2, t2) = (cfg.clone(), tmdb.clone());
        let planner = Arc::new(tokio::task::spawn_blocking(move || Planner::new(c2, t2)).await.map_err(|e| e.to_string())?);
        planner.set_known(orders.iter().flat_map(|o| names_of(o).into_iter().map(|n| (n, (if o.tv { Media::Tv } else { Media::Movie }, o.tmdb_id)))).collect());
        let mut all = Vec::new();
        for input in &cfg.inputs {
            match planner.plan_input(input).await {
                Ok(mut v) => all.append(&mut v),
                Err(e) => st.log("erreur", format!("{} : {e}", input.path.display())),
            }
        }
        tmdb.save_cache();
        Ok((planner, all))
    }
    .await;
    match result {
        Ok((planner, items)) => {
            let cfg_now = st.cfg.read().await.clone();
            // un remplacement demandé passe avant « déjà rangé » et « mis de côté » ; laissé au propriétaire, il reste affiché tant qu'il est possible
            let (mut wanted, items): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|i| demandes.iter().any(|o| o.concerne(&i.nom) && (o.motif.is_empty() || i.remplacement.is_some())));
            let items = hide_ranged(&cfg_now, &st.history.all(), items);
            let mut items = hide_ignored(&st.ignores, items);
            items.append(&mut wanted);
            let n = items.len();
            *st.planner.write().await = Some(planner);
            {
                let mut liste = st.items.write().await;
                for paires in &st.deplaces.lock().unwrap()[deja_deplaces..] {
                    items.iter_mut().for_each(|it| suivre_item(it, paires));
                }
                *liste = items;
            }
            let c = cfg_now.clone();
            let _ = tokio::task::spawn_blocking(move || c.destinations.values().for_each(|root| { let _ = library_ready(&c.data_dir, root); })).await;
            {
                let mut sc = st.scan.lock().unwrap();
                sc.running = false;
                sc.last = Some(now());
            }
            st.log("info", format!("Analyse terminée : {n} élément(s)"));
            let (essai, auto) = {
                let c = st.cfg.read().await;
                (c.essai, c.auto_range)
            };
            if !essai {
                run_orders(st.clone(), orders).await;
                run_followed(st.clone()).await;
                if auto {
                    run_ready(st.clone(), None, false, true).await;
                    run_replacements(st.clone()).await;
                }
            }
        }
        Err(e) => {
            {
                let mut sc = st.scan.lock().unwrap();
                sc.running = false;
                sc.error = Some(e.clone());
            }
            st.log("erreur", e);
        }
    }
}

/// Retire de la liste ce que l'appli a déjà rangé (si le dossier d'arrivée le demande) : l'original reste en place
/// (copie, partage qBittorrent…), mais il n'est plus proposé à chaque analyse. Si la copie rangée a disparu de la
/// bibliothèque, ou si le rangement a été annulé, l'élément revient.
pub fn hide_ranged(cfg: &Config, hist: &[Entry], items: Vec<Item>) -> Vec<Item> {
    items
        .into_iter()
        .filter(|it| {
            let masque = cfg.inputs.iter().find(|i| i.path == it.entree).map_or(false, |i| i.masquer_ranges);
            let fait = |vers: Option<&PathBuf>| hist.iter().any(|e| e.statut == "fait" && e.nom == it.nom && e.vers.exists() && vers.map_or(true, |v| e.vers.starts_with(v)));
            // Doublon / Fait : l'appli sait que c'est déjà en bibliothèque. Ranger : un film posé à plat dans une destination
            // (ex. dessin animé) n'est pas toujours reconnu comme doublon ; on regarde alors si CE rangement est déjà fait.
            let range = match &it.decision {
                Decision::Doublon { .. } | Decision::Fait { .. } => fait(None),
                Decision::Ranger { vers, .. } => fait(Some(vers)),
                _ => false,
            };
            !(masque && range)
        })
        .collect()
}

/// Retire de la liste ce que l'utilisateur a mis de côté.
pub fn hide_ignored(ig: &crate::rangement::ignores::Ignores, items: Vec<Item>) -> Vec<Item> {
    items.into_iter().filter(|it| !ig.contient(&it.nom, &it.entree)).collect()
}

async fn api_plan(State(st): State<S>) -> R<Value> {
    let busy = launched(&st);
    let mut items = json!(&*st.items.read().await);
    for it in items.as_array_mut().into_iter().flatten() {
        if it["nom"].as_str().is_some_and(|n| busy.contains(n)) {
            it["en_cours"] = json!(true); // copie lancée : plus de bouton
        }
    }
    Ok(Json(json!({ "items": items })))
}

// ---------- Simulation complète : tout ce qui se passerait, sans rien écrire ----------

async fn api_report(State(st): State<S>) -> R<Value> {
    let items = st.items.read().await.clone();
    let cfg = st.cfg.read().await;
    let (essai, auto, interval, methode) = (cfg.essai, cfg.auto_range, cfg.scan_interval_min, format!("{:?}", cfg.copy_method));
    drop(cfg);
    let dernier = st.scan.lock().unwrap().last;
    const MAX_LIGNES: usize = 400;
    let (mut fichiers, mut octets, mut renommes, mut nouveaux, mut existants) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut lignes = Vec::new();
    let mut compte = std::collections::BTreeMap::<&str, u64>::new();
    for it in &items {
        let titre = it.reconnu.as_ref().map(|r| match r.annee { Some(a) => format!("{} ({a})", r.titre), None => r.titre.clone() });
        let (kind, vers, raison, nb, taille, changes) = match &it.decision {
            Decision::Ranger { vers, renommages, fichiers: places, nouveau_dossier, .. } => {
                // Série : c'est le dossier de la SÉRIE qui est nouveau ou non, pas celui de la saison qui arrive. Film : le sien.
                let serie = it.reconnu.as_ref().map_or(it.release.is_series_like(), |r| r.media == Media::Tv);
                let nouveau_dossier = &if serie { *nouveau_dossier } else { !vers.exists() };
                let lf = crate::rangement::plan::list_files(&it.source);
                let nb = lf.len() as u64;
                let taille: u64 = lf.iter().map(|(_, n)| *n).sum();
                fichiers += nb;
                octets += taille;
                if *nouveau_dossier { nouveaux += 1 } else { existants += 1 }
                let mut ch: Vec<(String, String)> = if !places.is_empty() {
                    places.iter().map(|p| (p.src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), p.dst.to_string_lossy().to_string())).collect()
                } else {
                    renommages.iter().map(|r| (r.ancien.clone(), r.nouveau.clone())).collect()
                };
                ch.retain(|(a, b)| a != b);
                renommes += ch.len() as u64;
                ch.truncate(60);
                ("ranger", Some(vers.to_string_lossy().to_string()), if *nouveau_dossier { "nouveau dossier".to_string() } else { "dossier existant".to_string() }, nb, taille, ch)
            }
            Decision::Doublon { existant, raison } => ("doublon", Some(existant.to_string_lossy().to_string()), raison.clone(), 0, 0, vec![]),
            Decision::ATrier { raison, .. } => ("a_trier", None, raison.clone(), 0, 0, vec![]),
            Decision::Attendre { raison } => ("attendre", None, raison.clone(), 0, 0, vec![]),
            Decision::Ignorer { raison } => ("ignorer", None, raison.clone(), 0, 0, vec![]),
            Decision::Fait { vers } => ("fait", Some(vers.to_string_lossy().to_string()), String::new(), 0, 0, vec![]),
        };
        *compte.entry(kind).or_default() += 1;
        let pairs = it.remplacement.as_ref().map(|r| r.paires.as_slice()).unwrap_or(&[]);
        if lignes.len() < MAX_LIGNES * 4 {
            lignes.push(json!({
                "nom": it.nom, "decision": kind, "titre": titre, "vers": vers, "raison": raison,
                "remplacables": pairs.len(), "remplaces_auto": pairs.iter().filter(|p| p.auto).count(),
                "fichiers": nb, "octets": taille, "changements": changes.iter().map(|(a, b)| json!({"de": a, "vers": b})).collect::<Vec<_>>(),
            }));
        }
    }
    Ok(Json(json!({
        "dernier_scan": dernier, "essai": essai, "auto_range": auto, "intervalle_min": interval, "methode": methode,
        "totaux": { "elements": items.len(), "compte": compte, "fichiers": fichiers, "octets": octets, "renommes": renommes,
                    "nouveaux_dossiers": nouveaux, "dossiers_existants": existants },
        "lignes": lignes,
    })))
}

#[derive(Deserialize)]
struct ModeReq {
    /// "simulation" | "manuel" | "auto"
    mode: String,
    interval_min: Option<u64>,
    confirm: Option<bool>,
}

/// Choisit le mode de fonctionnement. Passer en réel exige : une analyse déjà faite (donc une simulation vue) + une confirmation explicite.
async fn api_mode(State(st): State<S>, Json(req): Json<ModeReq>) -> R<Value> {
    let mut cfg = st.cfg.write().await;
    match req.mode.as_str() {
        "simulation" => {
            cfg.essai = true;
            cfg.auto_range = false;
        }
        "manuel" | "auto" => {
            if req.confirm != Some(true) {
                return Err(bad("confirmation requise pour passer en mode réel"));
            }
            if st.scan.lock().unwrap().last.is_none() {
                return Err(bad("lancez d'abord une analyse et relisez la simulation avant de passer en mode réel"));
            }
            cfg.essai = false;
            cfg.auto_range = req.mode == "auto";
            if req.mode == "auto" {
                let n = req.interval_min.unwrap_or(if cfg.scan_interval_min > 0 { cfg.scan_interval_min } else { 2 });
                cfg.scan_interval_min = n.clamp(1, 1440);
            }
        }
        _ => return Err(bad("mode inconnu")),
    }
    cfg.save(&st.cfg_path).map_err(err500)?;
    let (essai, auto, n) = (cfg.essai, cfg.auto_range, cfg.scan_interval_min);
    drop(cfg);
    st.log("info", format!("Mode choisi : {} (essai à blanc : {}, rangement automatique : {}, analyse toutes les {} min)", req.mode, essai, auto, n));
    Ok(Json(json!({ "ok": true, "essai": essai, "auto_range": auto, "intervalle_min": n })))
}

// ---------- À trier ----------

#[derive(Deserialize)]
struct ChoiceReq {
    nom: String,
    tmdb_id: u64,
    media: Media,
    category: Option<Category>,
}

async fn api_choice(State(st): State<S>, Json(req): Json<ChoiceReq>) -> R<Value> {
    let planner = st.planner.read().await.clone().ok_or_else(|| bad("lancez d'abord une analyse"))?;
    let (source, entree, release) = {
        let items = st.items.read().await;
        let it = items.iter().find(|i| i.nom == req.nom).ok_or_else(|| bad("élément introuvable"))?;
        (it.source.clone(), it.entree.clone(), it.release.clone())
    };
    planner.set_choice(&release, Choice { media: req.media, id: req.id_or(), category: req.category });
    let cfg = st.cfg.read().await;
    let input = cfg.inputs.iter().find(|i| i.path == entree).cloned().ok_or_else(|| bad("dossier d'arrivée inconnu"))?;
    drop(cfg);
    let item = planner.plan_one(&input, &source).await;
    st.log("info", format!("Choix retenu pour « {} » : fiche TMDB {}", req.nom, req.tmdb_id));
    // Les autres saisons de la même série, déjà en attente, prennent tout de suite le même choix.
    let key = plan::series_key(&release);
    let siblings: Vec<(String, PathBuf, PathBuf)> = if req.media == Media::Tv && release.is_series_like() {
        st.items.read().await.iter().filter(|i| i.nom != req.nom && plan::series_key(&i.release) == key).map(|i| (i.nom.clone(), i.source.clone(), i.entree.clone())).collect()
    } else {
        vec![]
    };
    let mut replanned = Vec::new();
    for (nom, source, entree) in siblings {
        let cfg = st.cfg.read().await;
        let Some(input) = cfg.inputs.iter().find(|i| i.path == entree).cloned() else { continue };
        drop(cfg);
        replanned.push((nom, planner.plan_one(&input, &source).await));
    }
    let mut items = st.items.write().await;
    if let Some(slot) = items.iter_mut().find(|i| i.nom == req.nom) {
        *slot = item.clone();
    }
    let n = replanned.len();
    for (nom, it) in replanned {
        if let Some(slot) = items.iter_mut().find(|i| i.nom == nom) {
            *slot = it;
        }
    }
    drop(items);
    if n > 0 {
        st.log("info", format!("Même choix appliqué aux {n} autre(s) saison(s) de cette série en attente"));
    }
    Ok(Json(json!({ "item": item })))
}

impl ChoiceReq {
    fn id_or(&self) -> u64 {
        self.tmdb_id
    }
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    kind: Option<String>,
}

async fn api_search(State(st): State<S>, Query(q): Query<SearchQ>) -> R<Vec<Candidate>> {
    let tmdb = st.tmdb.read().await.clone().ok_or_else(|| bad("clé TMDB manquante"))?;
    let kind = q.kind.unwrap_or_else(|| "all".into());
    let mut out = Vec::new();
    if kind != "tv" {
        out.extend(tmdb.search_kind(Media::Movie, &q.q).await.map_err(err500)?);
    }
    if kind != "movie" {
        out.extend(tmdb.search_kind(Media::Tv, &q.q).await.map_err(err500)?);
    }
    for c in &mut out {
        c.sim = norm::similarity(&q.q, &c.title).max(norm::similarity(&q.q, &c.original_title));
    }
    out.sort_by(|a, b| (b.sim + b.popularity.min(100.0) / 500.0).partial_cmp(&(a.sim + a.popularity.min(100.0) / 500.0)).unwrap());
    out.truncate(12);
    Ok(Json(out))
}

async fn api_tmdb_test(State(st): State<S>) -> R<Value> {
    let tmdb = st.tmdb.read().await.clone();
    match tmdb {
        None => Ok(Json(json!({"ok": false, "message": "Aucune clé enregistrée."}))),
        Some(t) => match t.test().await {
            Ok(()) => Ok(Json(json!({"ok": true, "message": "La clé fonctionne."}))),
            Err(e) => Ok(Json(json!({"ok": false, "message": e.to_string()}))),
        },
    }
}

// ---------- réglages ----------

#[derive(Serialize, Deserialize)]
struct SettingsIn {
    #[serde(default)]
    language: String,
    inputs: Vec<Input>,
    destinations: BTreeMap<Category, PathBuf>,
    film_libraries: Vec<PathBuf>,
    rules: Vec<Rule>,
    #[serde(default)]
    plex_url: Option<String>,
    #[serde(default)]
    jellyfin_url: Option<String>,
    ha_url: String,
    #[serde(default)]
    ha_service: String,
    /// Absents = inchangés : dans les réglages de l'appli, le mode se choisit en haut de l'onglet Rangement (un seul endroit).
    #[serde(default)]
    essai: Option<bool>,
    copy_method: exec::Method,
    scan_interval_min: u64,
    #[serde(default)]
    auto_range: Option<bool>,
    #[serde(default)]
    naming: Naming,
    /// Secrets : vides = inchangés.
    #[serde(default)]
    tmdb_key: String,
    #[serde(default)]
    plex_token: String,
    #[serde(default)]
    jellyfin_key: String,
    #[serde(default)]
    ha_token: String,
    #[serde(default)]
    qbittorrent_url: Option<String>,
    #[serde(default)]
    qbittorrent_user: Option<String>,
    /// Une correspondance par ligne : « chemin vu par le client = chemin sur cette machine ».
    #[serde(default)]
    qbittorrent_paths: Option<String>,
    #[serde(default)]
    qbittorrent_password: String,
}

pub(crate) fn parse_paths(t: &str) -> Result<BTreeMap<String, String>, String> {
    let mut m = BTreeMap::new();
    for (n, l) in t.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() {
            continue;
        }
        let Some((a, b)) = l.split_once('=') else { return Err(format!("ligne {} : écrivez « chemin vu par le client = chemin sur ce PC »", n + 1)) };
        let (a, b) = (a.trim(), b.trim());
        if !crate::paths::absolute(a) || !crate::paths::absolute(b) {
            return Err(format!("ligne {} : les deux chemins doivent être complets (/dossier ou C:\\dossier)", n + 1));
        }
        m.insert(a.to_string(), b.to_string());
    }
    Ok(m)
}

fn hint(s: &str) -> Value {
    json!({"ok": !s.is_empty()})
}

async fn api_settings_get(State(st): State<S>) -> R<Value> {
    let cfg = st.cfg.read().await;
    let mut sec = Secrets::load(&cfg.data_dir);
    if sec.tmdb.is_empty() {
        sec.tmdb = cfg.tmdb_secret().unwrap_or_default();
    }
    let missing: Vec<String> = cfg.destinations.values().chain(cfg.inputs.iter().map(|i| &i.path)).chain(cfg.film_libraries.iter()).filter(|p| !p.is_dir()).map(|p| p.display().to_string()).collect();
    Ok(Json(json!({
        "language": cfg.language,
        "inputs": cfg.inputs,
        "destinations": cfg.destinations,
        "film_libraries": cfg.film_libraries,
        "rules": cfg.rules,
        "plex_url": cfg.integrations.plex_url,
        "jellyfin_url": cfg.integrations.jellyfin_url,
        "ha_url": cfg.integrations.ha_url,
        "ha_service": cfg.integrations.ha_service,
        "qbittorrent_url": cfg.integrations.qbittorrent_url,
        "qbittorrent_user": cfg.integrations.qbittorrent_user,
        "qbittorrent_paths": cfg.integrations.qbittorrent_paths.iter().map(|(a, b)| format!("{a} = {b}")).collect::<Vec<_>>().join("\n"),
        // Où le client dépose : tel que LUI le voit, puis tel que cette appli le voit (c'est le dossier d'arrivée naturel ; le dossier
        // d'arrivée lié au client, s'il existe, fait foi).
        "download_client_dir": cfg.integrations.download_dir,
        "download_local": if cfg.integrations.download_dir.is_empty() { Value::Null } else { json!(cfg.client_input().map(|i| i.path.to_string_lossy().trim_end_matches('/').to_string()).unwrap_or_else(|| cfg.client_dir_here())) },
        "download_client": cfg.integrations.downloader,
        "naming": cfg.naming,
        "essai": cfg.essai,
        "copy_method": cfg.copy_method,
        "scan_interval_min": cfg.scan_interval_min,
        "auto_range": cfg.auto_range,
        "secrets": {"tmdb": hint(&sec.tmdb), "plex": hint(&sec.plex), "jellyfin": hint(&sec.jellyfin), "ha": hint(&sec.ha), "qbittorrent": hint(&sec.qbittorrent)},
        "dossiers_introuvables": missing,
        "categories": ["film","serie","dessin_anime","telerealite","documentaire","spectacle"],
    })))
}

async fn api_settings_set(State(st): State<S>, Json(s): Json<SettingsIn>) -> R<Value> {
    if let Some(f) = s.naming.formats() {
        naming::preview(&f).map_err(|e| bad(format!("format de nom invalide : {e}")))?;
    }
    for (nom, u) in [("Plex", s.plex_url.as_deref()), ("Jellyfin", s.jellyfin_url.as_deref()), ("Home Assistant", Some(s.ha_url.as_str())), ("client de téléchargement", s.qbittorrent_url.as_deref())] {
        let u = u.unwrap_or("").trim();
        if !u.is_empty() && !(u.starts_with("http://") || u.starts_with("https://")) {
            return Err(bad(format!("adresse de {nom} invalide : elle doit commencer par http:// ou https://")));
        }
    }
    let mut cfg = st.cfg.write().await;
    let old_urls = cfg.integrations.clone();
    cfg.naming = s.naming.clone();
    // La langue des titres est celle de l'appli (réglages de l'appli, reprise à chaque enregistrement) : plus de second réglage ici.
    let _ = s.language;
    // Dossier lié au client envoyé sans chemin : l'interface ne l'a pas modifié, il garde celui que l'appli connaît (il vient peut-être
    // de suivre un changement du dossier de téléchargement, enregistré juste avant).
    let was_linked = cfg.client_input().is_some();
    let known = cfg.client_input().map(|i| i.path.clone()).filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| PathBuf::from(cfg.client_dir_here()));
    cfg.inputs = s
        .inputs
        .into_iter()
        .map(|mut i| {
            if i.suit_client && i.path.as_os_str().is_empty() {
                i.path = known.clone();
            }
            i
        })
        .filter(|i| !i.path.as_os_str().is_empty())
        .collect();
    // Le dossier d'arrivée qui est celui du client de téléchargement reste lié à lui (un seul, et seulement si ce dossier est connu),
    // même quand la liste revient sans le dire (assistant IA, ancien client de l'API) : même chemin = même dossier.
    if !cfg.inputs.iter().any(|i| i.suit_client) {
        if let Some(i) = cfg.inputs.iter_mut().find(|i| i.path == known && !known.as_os_str().is_empty() && was_linked) {
            i.suit_client = true;
        }
    }
    cfg.relink();
    cfg.destinations = s.destinations;
    cfg.film_libraries = s.film_libraries;
    cfg.rules = s.rules;
    // Les connexions viennent des réglages de l'appli : un champ absent (cas de l'interface) laisse la valeur telle quelle.
    if let Some(u) = &s.plex_url {
        cfg.integrations.plex_url = u.trim().to_string();
    }
    if let Some(u) = &s.jellyfin_url {
        cfg.integrations.jellyfin_url = u.trim().to_string();
    }
    cfg.integrations.ha_url = s.ha_url.trim().to_string();
    cfg.integrations.ha_service = s.ha_service.trim().to_string();
    if let Some(u) = &s.qbittorrent_url {
        cfg.integrations.qbittorrent_url = u.trim().to_string();
    }
    if let Some(u) = &s.qbittorrent_user {
        cfg.integrations.qbittorrent_user = u.trim().to_string();
    }
    if let Some(p) = &s.qbittorrent_paths {
        cfg.integrations.qbittorrent_paths = parse_paths(p).map_err(bad)?;
    }
    let essai = s.essai.unwrap_or(cfg.essai);
    let auto_range = s.auto_range.unwrap_or(cfg.auto_range);
    if cfg.essai != essai {
        let msg = if essai { "Mode essai à blanc ACTIVÉ" } else { "Mode essai à blanc DÉSACTIVÉ : les rangements seront réels" };
        drop(cfg);
        st.log("info", msg);
        cfg = st.cfg.write().await;
    }
    // Mêmes garde-fous que le sélecteur de mode : pas de passage en réel sans avoir vu une simulation.
    if cfg.essai && !essai && st.scan.lock().unwrap().last.is_none() {
        return Err(bad("lancez d'abord une analyse et relisez la simulation avant de désactiver l'essai à blanc"));
    }
    cfg.essai = essai;
    cfg.copy_method = s.copy_method;
    cfg.scan_interval_min = s.scan_interval_min.min(1440);
    cfg.auto_range = auto_range && !essai;
    let mut sec = Secrets::load(&cfg.data_dir);
    for (dst, src) in [(&mut sec.tmdb, &s.tmdb_key), (&mut sec.plex, &s.plex_token), (&mut sec.jellyfin, &s.jellyfin_key), (&mut sec.ha, &s.ha_token), (&mut sec.qbittorrent, &s.qbittorrent_password)] {
        if !src.trim().is_empty() {
            *dst = src.trim().to_string();
        }
    }
    // Un jeton n'est valable que pour l'adresse à laquelle il a été saisi : si l'adresse change sans nouveau jeton, l'ancien est effacé
    // (sinon, changer l'adresse suffirait à envoyer le jeton ailleurs).
    let mut effaces = Vec::new();
    if cfg.integrations.plex_url.trim_end_matches('/') != old_urls.plex_url.trim_end_matches('/') && s.plex_token.trim().is_empty() && !sec.plex.is_empty() {
        sec.plex.clear();
        effaces.push("Plex");
    }
    if cfg.integrations.jellyfin_url.trim_end_matches('/') != old_urls.jellyfin_url.trim_end_matches('/') && s.jellyfin_key.trim().is_empty() && !sec.jellyfin.is_empty() {
        sec.jellyfin.clear();
        effaces.push("Jellyfin");
    }
    if cfg.integrations.ha_url.trim_end_matches('/') != old_urls.ha_url.trim_end_matches('/') && s.ha_token.trim().is_empty() && !sec.ha.is_empty() {
        sec.ha.clear();
        effaces.push("Home Assistant");
    }
    if cfg.integrations.qbittorrent_url.trim_end_matches('/') != old_urls.qbittorrent_url.trim_end_matches('/') && s.qbittorrent_password.trim().is_empty() && !sec.qbittorrent.is_empty() {
        sec.qbittorrent.clear();
        effaces.push("qBittorrent");
    }
    sec.save(&cfg.data_dir).map_err(err500)?;
    cfg.save(&st.cfg_path).map_err(err500)?;
    let new_tmdb = build_tmdb(&cfg).await;
    let ok = new_tmdb.is_some();
    drop(cfg);
    *st.tmdb.write().await = new_tmdb;
    st.log("info", "Réglages enregistrés");
    if !effaces.is_empty() {
        st.log("info", format!("Adresse modifiée : le jeton de {} a été effacé, saisissez-le à nouveau.", effaces.join(", ")));
    }
    Ok(Json(json!({"ok": true, "tmdb": ok, "jetons_effaces": effaces})))
}

// ---------- explorateur de dossiers ----------

#[derive(Deserialize)]
struct FsQ {
    path: Option<String>,
}

async fn api_fs(Query(q): Query<FsQ>) -> R<Value> {
    let path = PathBuf::from(q.path.unwrap_or_default());
    // Windows n'a pas de racine unique : tout en haut, on montre les lecteurs.
    #[cfg(windows)]
    let path = {
        if path.as_os_str().is_empty() || path == Path::new("/") || !path.is_dir() {
            return Ok(Json(json!({ "path": "", "parent": null, "dirs": crate::win::drives(), "videos": 0 })));
        }
        path
    };
    #[cfg(not(windows))]
    let path = if path.is_dir() { path } else { PathBuf::from("/") };
    let mut dirs: Vec<String> = tokio::task::block_in_place(|| std::fs::read_dir(&path))
        .map_err(err500)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with(['.', '@', '#']) && !(cfg!(windows) && (n.starts_with('$') || n == "System Volume Information")))
        .collect();
    dirs.sort_by_key(|d| d.to_lowercase());
    dirs.truncate(1000);
    let videos = std::fs::read_dir(&path).map(|r| r.filter_map(|e| e.ok()).filter(|e| e.path().extension().and_then(|x| x.to_str()).map_or(false, parser::is_video_ext)).count()).unwrap_or(0);
    Ok(Json(json!({
        "path": path,
        "parent": path.parent().map(|p| p.to_path_buf()).or_else(|| cfg!(windows).then(PathBuf::new)),
        "dirs": dirs,
        "videos": videos,
    })))
}

// ---------- bibliothèque ----------

#[derive(Serialize)]
struct LibRow<'a> {
    nom: &'a str,
    titre: &'a str,
    annee: Option<u16>,
    saisons: Vec<u16>,
    videos: usize,
    integrale: bool,
    chemin: &'a Path,
    suspect: bool,
}

async fn api_library(State(st): State<S>) -> R<Value> {
    let planner = st.planner.read().await.clone();
    let Some(p) = planner else {
        return Ok(Json(json!({"pret": false})));
    };
    let mut cats = BTreeMap::new();
    for (cat, list) in &p.series {
        let rows: Vec<LibRow> = list
            .iter()
            .map(|e: &LibEntry| LibRow {
                nom: &e.name,
                titre: &e.title,
                annee: e.year,
                saisons: e.seasons.iter().copied().collect(),
                videos: e.videos,
                integrale: e.complete,
                chemin: &e.path,
                suspect: e.seasons.is_empty() && e.videos > 0,
            })
            .collect();
        cats.insert(cat.label().to_string(), rows);
    }
    let liste_films: Vec<Value> = p
        .movie_list()
        .into_iter()
        .map(|(titre, annee, chemin)| {
            let nom = chemin.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let dossier = chemin.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            json!({"titre": titre, "annee": annee, "nom": nom, "dossier": dossier})
        })
        .collect();
    Ok(Json(json!({"pret": true, "categories": cats, "films": p.movie_count(), "liste_films": liste_films})))
}

async fn api_log(State(st): State<S>) -> R<Value> {
    let l: Vec<LogLine> = st.log.lock().unwrap().iter().rev().cloned().collect();
    Ok(Json(json!({ "lignes": l })))
}

#[derive(Deserialize)]
struct HelpQ {
    lang: Option<String>,
}

async fn api_help(Query(q): Query<HelpQ>) -> impl IntoResponse {
    let html = match q.lang.as_deref() {
        Some("en") => include_str!("web/help.en.html"),
        Some("es") => include_str!("web/help.es.html"),
        _ => include_str!("web/help.fr.html"),
    };
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html)
}

// ---------- rangement réel (refusé tant que l'essai à blanc est actif) ----------

async fn scheduler(st: S) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        let (every, last, running) = {
            let c = st.cfg.read().await;
            let sc = st.scan.lock().unwrap();
            // sans analyse périodique, un remplacement demandé doit quand même être vu à son arrivée
            let every = if c.scan_interval_min == 0 && !c.essai && !st.orders.waiting().is_empty() { 5 } else { c.scan_interval_min };
            (every, sc.last.unwrap_or(0), sc.running)
        };
        if every > 0 && !running && now().saturating_sub(last) >= every * 60 {
            st.scan.lock().unwrap().running = true;
            run_scan_guarded(st.clone()).await;
        }
    }
}

#[derive(Deserialize)]
struct RunReq {
    nom: Option<String>,
    /// Essai sur UN seul élément, permis même en simulation : copie forcée (l'original reste), annulable.
    test: Option<bool>,
}

async fn api_run(State(st): State<S>, Json(req): Json<RunReq>) -> R<Value> {
    let test = req.test == Some(true);
    if st.cfg.read().await.essai && !(test && req.nom.is_some()) {
        return Err((StatusCode::FORBIDDEN, "Mode simulation actif : rien n'est écrit. Passez en mode Manuel ou Auto (en haut) quand vous êtes prêt, ou utilisez « Essayer sur cet élément ».".into()));
    }
    let st2 = st.clone();
    tokio::spawn(async move { run_ready(st2, req.nom, test, false).await });
    Ok(Json(json!({"demarre": true})))
}

#[derive(Deserialize)]
struct ReplaceReq {
    nom: String,
}

/// Remplacement demandé à la main, après comparaison à l'écran : toutes les versions proposées.
async fn api_replace(State(st): State<S>, Json(req): Json<ReplaceReq>) -> R<Value> {
    if st.cfg.read().await.essai {
        return Err((StatusCode::FORBIDDEN, "Mode simulation actif : rien n'est écrit. Passez en mode Manuel ou Auto pour remplacer.".into()));
    }
    if !st.items.read().await.iter().any(|i| i.nom == req.nom && i.remplacement.is_some()) {
        return Err(bad("rien à remplacer pour cet élément : relancez une analyse"));
    }
    tokio::spawn(async move { replace_one(&st, &req.nom, By::Owner).await });
    Ok(Json(json!({"demarre": true})))
}

/// Mode Auto : remplace seul les versions sûrement meilleures.
async fn run_replacements(st: S) {
    let todo: Vec<String> = st
        .items
        .read()
        .await
        .iter()
        .filter(|i| i.remplacement.as_ref().map_or(false, |r| r.paires.iter().any(|p| p.auto)))
        .map(|i| i.nom.clone())
        .collect();
    for nom in todo {
        if st.history.replacement_undone(&nom) || st.history.last_error_age(&nom).map_or(false, |age| age < 3600) {
            continue;
        }
        replace_one(&st, &nom, By::Auto).await;
    }
}

/// Le remplacement automatique au retour d'un téléchargement n'est possible que hors simulation, avec les noms d'origine gardés.
pub fn can_replace(cfg: &Config) -> bool {
    !cfg.essai && !cfg.inputs.is_empty() && cfg.naming.formats().is_none()
}

fn names_of(o: &Order) -> Vec<String> {
    let bare = o.noms.iter().filter_map(|n| n.rsplit_once('.').filter(|(_, e)| parser::is_video_ext(e)).map(|(s, _)| s.to_string()));
    o.noms.iter().cloned().chain(bare).collect()
}

#[derive(Deserialize)]
struct CancelReq {
    id: String,
}

/// Oublie un « Remplacer ma version » : le téléchargement continue, l'ancienne version reste en place.
async fn api_replace_cancel(State(st): State<S>, Json(req): Json<CancelReq>) -> R<Value> {
    let annule = st.orders.cancel(&req.id);
    Ok(Json(json!({ "remplacements": st.orders.all(), "trop_tard": !annule })))
}

/// « Remplacer ma version » : le téléchargement est arrivé, l'ancienne version est échangée. Le propriétaire a choisi la version, la
/// qualité n'est donc pas rejugée ; mais au moindre doute sur le TITRE, rien n'est touché et on le lui dit.
/// `orders` : les demandes connues au début de cette analyse (une plus récente attend la suivante, ses éléments n'ont pas été relus).
async fn run_orders(st: S, orders: Vec<Order>) {
    for o in orders {
        let Some(it) = st.items.read().await.iter().find(|i| o.concerne(&i.nom)).cloned() else { continue };
        let titre = o.titre.as_str();
        let why: String = match &it.decision {
            Decision::Attendre { .. } | Decision::Ignorer { .. } | Decision::Fait { .. } => continue,
            Decision::ATrier { raison, .. } if raison.starts_with("TMDB") => continue, // panne passagère
            Decision::ATrier { raison, .. } => raison.clone(),
            _ if !it.reconnu.as_ref().is_some_and(|r| r.tmdb_id == o.tmdb_id && (r.media == Media::Tv) == o.tv) => "le téléchargement est reconnu comme un autre titre".into(),
            Decision::Ranger { .. } | Decision::Doublon { .. } => match &it.remplacement {
                None if matches!(it.decision, Decision::Ranger { .. }) => "l'ancienne version n'est pas dans les dossiers du Rangement, ou n'a aucun de ces épisodes".into(),
                None => "l'ancienne version est déjà la même, ou ne peut pas être isolée sans risque".into(),
                Some(rep) if !rep.paires.iter().any(|p| p.sur) => rep.paires.first().map(|p| p.motif.clone()).unwrap_or_default(),
                Some(_) => String::new(),
            },
        };
        let why = if why.is_empty() {
            if st.history.last_error_age(&it.nom).map_or(false, |age| age < 3600) || !st.orders.waiting().iter().any(|x| x.id == o.id) {
                continue; // une heure de pause après un échec ; annulé entre-temps
            }
            match replace_one(&st, &it.nom, By::Order(&o.id)).await {
                None => continue,
                Some(Ok(n)) => {
                    st.orders.remove(&o.id);
                    if let Some(f) = st.follow.get() {
                        (f.replaced)(titre, Ok(n));
                    }
                    continue;
                }
                Some(Err(motif)) => {
                    if !st.orders.failed(&o.id) {
                        continue;
                    }
                    motif
                }
            }
        } else {
            why
        };
        st.log("info", format!("« {} » : remplacement laissé au propriétaire ({why})", it.nom));
        st.orders.block(&o.id, &why);
        if let Some(f) = st.follow.get() {
            (f.replaced)(titre, Err(&why));
        }
    }
}

/// Qui demande le remplacement : le propriétaire devant la comparaison (tout), le mode Auto (seulement mieux), ou « Remplacer ma
/// version » depuis la fiche (le numéro de la demande : seulement ce qui est sûrement le même titre).
#[derive(Clone, Copy, PartialEq)]
enum By<'a> {
    Owner,
    Auto,
    Order(&'a str),
}

/// Rien tenté : `None`. Sinon le nombre de versions remplacées, ou la raison de l'échec.
async fn replace_one(st: &S, nom: &str, by: By<'_>) -> Option<Result<usize, String>> {
    if !st.busy.lock().unwrap().insert(nom.to_string()) {
        return None;
    }
    let r = {
        let _permit = st.gate.acquire().await;
        replace_locked(st, nom, by).await
    };
    st.busy.lock().unwrap().remove(nom);
    r
}

async fn replace_locked(st: &S, nom: &str, by: By<'_>) -> Option<Result<usize, String>> {
    let cfg = st.cfg.read().await.clone();
    if cfg.essai || (by == By::Auto && !cfg.auto_range) {
        return None;
    }
    let it = st.items.read().await.iter().find(|i| i.nom == nom).cloned()?;
    let rep = it.remplacement.as_ref()?;
    let input = cfg.inputs.iter().find(|i| i.path == it.entree).cloned()?;
    let pairs: Vec<_> = rep.paires.iter().filter(|p| match by { By::Owner => true, By::Auto => p.auto, By::Order(_) => p.sur }).cloned().collect();
    if pairs.is_empty() {
        return None;
    }
    // Un autre élément a pu remplacer le même fichier entre-temps : la prochaine analyse fera le point.
    if pairs.iter().flat_map(|p| &p.retraits).any(|x| !x.chemin.exists()) {
        st.log("info", format!("« {nom} » : la version à remplacer a changé, on réanalysera"));
        return None;
    }
    // Annulée pendant qu'elle attendait derrière une autre copie : on n'y touche plus. À partir d'ici, il est trop tard pour l'annuler.
    let _started = match by {
        By::Order(id) => Some(st.orders.start(id)?),
        _ => None,
    };
    let mut placements: Vec<_> = pairs.iter().flat_map(|p| p.placements.clone()).collect();
    // Saison incomplète : les épisodes qui manquaient arrivent en même temps que les autres sont échangés.
    let ajoutes = match &it.decision {
        Decision::Ranger { fichiers, .. } => {
            placements.extend(fichiers.iter().cloned());
            fichiers.iter().filter(|p| p.dst.extension().and_then(|x| x.to_str()).is_some_and(parser::is_video_ext)).count()
        }
        _ => 0,
    };
    let retraits: Vec<_> = pairs.iter().flat_map(|p| p.retraits.clone()).collect();
    let mut detail = pairs.iter().map(|p| format!("{} ({})", p.libelle, p.motif)).collect::<Vec<_>>().join(", ");
    if ajoutes > 0 {
        detail += &format!(", et {ajoutes} épisode(s) manquant(s) ajouté(s)");
    }
    let titre = it.reconnu.as_ref().map(|r| r.titre.clone()).unwrap_or_else(|| it.release.title.clone());
    let cat = rep.categorie;
    let action = Action::from_str(&input.action);
    let (src, ancre, vers, nom2, titre2, method, settle) = (it.source.clone(), rep.ancre.clone(), rep.vers.clone(), it.nom.clone(), titre.clone(), cfg.copy_method, if it.termine { 0 } else { input.settle_minutes });
    let cfg2 = cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        library_present(&cfg2, &vers)?;
        exec::execute_replace(&exec::ReplaceRequest { nom: &nom2, titre: &titre2, categorie: Some(cat), source: &src, ancre: &ancre, vers: &vers, placements: &placements, retraits: &retraits, action, method, settle_minutes: settle })
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));
    match res {
        Ok(mut entry) => {
            entry.motif = format!("{} : {detail}", if by == By::Auto { "remplacé automatiquement" } else { "remplacé à la demande" });
            st.log("info", format!("Remplacé : « {nom} » → {} ({detail}). Ancienne version gardée {} jours.", entry.vers.display(), exec::CORBEILLE_JOURS));
            st.history.add(entry);
            if let Some(slot) = st.items.write().await.iter_mut().find(|x| x.nom == it.nom) {
                slot.decision = Decision::Fait { vers: rep.vers.clone() };
                slot.remplacement = None;
            }
            if !matches!(by, By::Order(_)) {
                // remplacé d'une autre façon : la demande faite depuis la fiche (même laissée au propriétaire) n'a plus d'objet
                st.orders.all().iter().filter(|o| o.concerne(nom)).for_each(|o| { st.orders.remove(&o.id); });
            }
            let sec = Secrets::load(&cfg.data_dir);
            // le dossier d'arrivée de la nouvelle version, et ceux où l'ancienne a disparu
            let mut roots: Vec<PathBuf> = pairs.iter().flat_map(|p| p.retraits.iter().map(|x| x.racine.clone())).collect();
            roots.extend(cfg.destinations.get(&cat).cloned());
            roots.sort();
            roots.dedup();
            for root in roots {
                for (ok, msg) in notify::refresh(&cfg, &sec, cat, &root).await {
                    st.log(if ok { "info" } else { "erreur" }, msg);
                }
            }
            if let Err(e) = notify::home_assistant(&cfg, &sec, &crate::rangement::lang::phrase("Média remplacé par une meilleure version"), &titre).await {
                st.log("erreur", format!("Home Assistant : {e}"));
            }
            Some(Ok(pairs.len()))
        }
        Err(motif) => {
            st.log("erreur", format!("Remplacement de « {nom} » impossible : {motif}"));
            st.history.add(Entry { id: format!("e-{}", exec::unique_id()), t: now(), nom: it.nom.clone(), titre, categorie: Some(cat), action, vers: rep.vers.clone(), fichiers: vec![], dossiers_crees: vec![], taille_totale: 0, plan: false, remplaces: vec![], statut: "erreur".into(), motif: motif.clone() });
            Some(Err(motif))
        }
    }
}

/// Même quand le Rangement est en Manuel : range les titres que le suivi télécharge en mode Auto (seulement ce qui est « À ranger », donc sûr).
async fn run_followed(st: S) {
    let Some(follow) = st.follow.get() else { return };
    let wanted = (follow.automatic)();
    if wanted.is_empty() {
        return;
    }
    let todo: Vec<Item> = st
        .items
        .read()
        .await
        .iter()
        .filter(|i| matches!(i.decision, Decision::Ranger { .. }))
        .filter(|i| i.reconnu.as_ref().is_some_and(|r| wanted.contains(&(matches!(r.media, Media::Tv), r.tmdb_id))))
        .cloned()
        .collect();
    for it in todo {
        // après un échec, une heure de pause ; un rangement annulé n'est pas refait tout seul
        if st.history.undone(&it.nom) || st.history.last_error_age(&it.nom).map_or(false, |age| age < 3600) {
            continue;
        }
        if !st.busy.lock().unwrap().insert(it.nom.clone()) {
            continue;
        }
        let _permit = st.gate.acquire().await;
        let ok = match still_listed(&st, &it).await {
            Some(it) => run_one(&st, &it, false).await,
            None => false,
        };
        st.busy.lock().unwrap().remove(&it.nom);
        if ok {
            (follow.ranged)(it.reconnu.as_ref().map_or(it.nom.as_str(), |r| r.titre.as_str()));
        }
    }
}

/// L'élément attendait peut-être derrière une longue copie : supprimé ou mis de côté entre-temps, on n'y touche plus ; et si le
/// dossier de sa série a bougé, c'est au nouvel endroit qu'il va.
async fn still_listed(st: &S, it: &Item) -> Option<Item> {
    st.items.read().await.iter().find(|x| x.nom == it.nom && x.entree == it.entree).cloned()
}

/// Range les éléments « À ranger » (un seul si `only` est donné). Une copie à la fois.
/// `alone` : l'appli range d'elle-même (mode Auto) ; elle ne refait pas ce que le propriétaire a annulé.
async fn run_ready(st: S, only: Option<String>, test: bool, alone: bool) {
    let todo: Vec<Item> = st
        .items
        .read()
        .await
        .iter()
        .filter(|i| matches!(i.decision, Decision::Ranger { .. }) && only.as_ref().map_or(true, |n| &i.nom == n))
        // Un élément qui vient d'échouer n'est pas relancé à chaque analyse (rangement automatique) : une heure de pause.
        // Un clic de l'utilisateur (« Réessayer ») passe toujours.
        .filter(|i| only.is_some() || st.history.last_error_age(&i.nom).map_or(true, |age| age >= 3600))
        .filter(|i| !(alone && st.history.undone(&i.nom)))
        .cloned()
        .collect();
    st.queue.lock().unwrap().extend(todo.iter().map(|i| i.nom.clone()));
    for it in todo {
        let free = st.busy.lock().unwrap().insert(it.nom.clone());
        st.queue.lock().unwrap().remove(&it.nom);
        if !free {
            continue;
        }
        let _permit = st.gate.acquire().await;
        if let Some(it) = still_listed(&st, &it).await {
            run_one(&st, &it, test).await;
        }
        st.busy.lock().unwrap().remove(&it.nom);
    }
}

/// Vrai si l'élément est bien arrivé dans la bibliothèque.
async fn run_one(st: &S, it: &Item, test: bool) -> bool {
    let cfg = st.cfg.read().await.clone();
    if cfg.essai && !test {
        return false; // double sécurité : en simulation, seul l'essai sur un élément est permis
    }
    let Decision::Ranger { vers, renommages, fichiers: placements, .. } = &it.decision else { return false };
    let plan: Vec<(PathBuf, PathBuf)> = placements.iter().map(|p| (p.src.clone(), p.dst.clone())).collect();
    let Some(mut input) = cfg.inputs.iter().find(|i| i.path == it.entree).cloned() else { return false };
    if test {
        // Essai : toujours une COPIE (l'original reste en place), quoi qu'indique le réglage du dossier d'arrivée.
        input.action = "copy".into();
        st.log("info", format!("Essai sur un seul élément : « {} » (copie, annulable depuis l'Historique)", it.nom));
    }
    let (titre, cat) = it.reconnu.as_ref().map(|r| (r.titre.clone(), Some(r.categorie))).unwrap_or((it.nom.clone(), None));
    // Délais entre les essais (secondes). KESAL_RETRY_DELAYS="0,1,1" sert aux tests.
    let delays: Vec<u64> = std::env::var("KESAL_RETRY_DELAYS").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect()).filter(|v: &Vec<u64>| !v.is_empty()).unwrap_or_else(|| vec![0, 20, 120]);
    let mut last_err = String::new();
    for (n, d) in delays.iter().enumerate() {
        if *d > 0 {
            st.log("info", format!("Nouvel essai dans {d} s pour « {} »…", it.nom));
            tokio::time::sleep(std::time::Duration::from_secs(*d)).await;
        }
        let plan2 = plan.clone();
        let (src, dst, ren, nom, titre2, action, method, settle) = (it.source.clone(), vers.clone(), renommages.clone(), it.nom.clone(), titre.clone(), Action::from_str(&input.action), cfg.copy_method, if it.termine { 0 } else { input.settle_minutes });
        let cfg2 = cfg.clone();
        let res = tokio::task::spawn_blocking(move || {
            library_present(&cfg2, &dst)?;
            exec::execute(&exec::Request { nom: &nom, titre: &titre2, categorie: cat, source: &src, vers: &dst, renommages: &ren, action, method, settle_minutes: settle, plan: &plan2 })
        })
        .await;
        match res {
            Ok(Ok(entry)) => {
                st.log("info", format!("Rangé : « {} » → {} ({} fichier(s), {})", it.nom, entry.vers.display(), entry.fichiers.len(), entry.fichiers.first().map(|f| f.methode.as_str()).unwrap_or("")));
                st.history.add(entry);
                if !test {
                    reunir(st, it, &titre).await;
                }
                let mut items = st.items.write().await;
                if input.masquer_ranges && !test {
                    // L'élément rangé disparaît tout de suite de la liste (il reste dans l'Historique).
                    items.retain(|x| !(x.nom == it.nom && x.entree == it.entree));
                } else if let Some(slot) = items.iter_mut().find(|x| x.nom == it.nom) {
                    slot.decision = Decision::Fait { vers: vers.clone() };
                }
                drop(items);
                after_success(st, &cfg, it, cat).await;
                return true;
            }
            Ok(Err(e)) => {
                last_err = e.to_string();
                // Inutile de réessayer si ce n'est pas un souci passager.
                if !matches!(e, exec::ExecError::Io(_)) || n + 1 == delays.len() {
                    break;
                }
            }
            Err(e) => {
                last_err = e.to_string();
                break;
            }
        }
    }
    st.log("erreur", format!("Échec du rangement de « {} » : {last_err}", it.nom));
    st.history.add(Entry { id: format!("e-{}", exec::unique_id()), t: now(), nom: it.nom.clone(), titre, categorie: cat, action: Action::from_str(&input.action), vers: vers.clone(), fichiers: vec![], dossiers_crees: vec![], taille_totale: 0, plan: false, remplaces: vec![], statut: "erreur".into(), motif: last_err });
    false
}

/// La série n'avait que des saisons posées seules à la racine : elles rejoignent son dossier, où la nouvelle vient d'arriver.
/// Un échec ici n'enlève rien au rangement : il est noté, et l'onglet « Mise en ordre » propose la même chose.
async fn reunir(st: &S, it: &Item, titre: &str) {
    // la saison d'avant peut déjà avoir été déplacée (deux saisons rangées à la suite)
    let paires: Vec<Paire> = it.reunir.iter().filter(|p| p.de.is_dir() && !p.vers.exists()).cloned().collect();
    let Some(show) = paires.first().and_then(|p| p.vers.parent()).map(Path::to_path_buf) else { return };
    let (st2, p2, titre2) = (st.clone(), paires.clone(), titre.to_string());
    match tokio::task::spawn_blocking(move || regroup::reunir(&titre2, &show, &p2, &st2.regroup_journal)).await {
        Ok(Ok(t)) => {
            suivre(st, &paires).await;
            st.log("info", format!("Regroupé : « {} » ({} dossier(s) déplacé(s))", t.titre, t.paires.len()));
            relire(st);
        }
        Ok(Err(e)) => st.log("erreur", format!("« {titre} » est rangé, mais ses autres saisons n'ont pas pu le rejoindre : {e}")),
        Err(e) => st.log("erreur", e.to_string()),
    }
}

/// Des dossiers de la bibliothèque viennent de changer de place ou de nom : l'historique et la liste affichée les suivent.
async fn suivre(st: &S, paires: &[Paire]) {
    crate::rangement::serveur::oublier();
    st.history.suivre(paires);
    // noté avant de toucher à la liste : une analyse qui finit entre les deux corrige la sienne
    st.deplaces.lock().unwrap().push(paires.to_vec());
    st.items.write().await.iter_mut().for_each(|it| suivre_item(it, paires));
}

fn suivre_item(it: &mut Item, paires: &[Paire]) {
    let bouge = |p: &mut PathBuf| {
        if let Some(n) = regroup::suivre(p, paires) {
            *p = n;
        }
    };
    match &mut it.decision {
        Decision::Ranger { vers, fichiers, .. } => {
            bouge(vers);
            fichiers.iter_mut().for_each(|f| bouge(&mut f.dst));
        }
        Decision::Doublon { existant, .. } => bouge(existant),
        Decision::Fait { vers } => bouge(vers),
        _ => {}
    }
    for r in it.remplacement.iter_mut() {
        bouge(&mut r.ancre);
        bouge(&mut r.vers);
        for p in &mut r.paires {
            p.placements.iter_mut().for_each(|x| bouge(&mut x.dst));
            p.retraits.iter_mut().for_each(|x| bouge(&mut x.chemin));
        }
    }
}

/// Relit la bibliothèque (après l'analyse en cours, s'il y en a une).
fn relire(st: &S) {
    use std::sync::atomic::Ordering::SeqCst;
    if st.relecture.swap(true, SeqCst) {
        return;
    }
    let st = st.clone();
    tokio::spawn(async move {
        loop {
            {
                let mut sc = st.scan.lock().unwrap();
                if !sc.running {
                    sc.running = true;
                    sc.error = None;
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        st.relecture.store(false, SeqCst);
        run_scan_guarded(st).await;
    });
}

/// Les bibliothèques déjà vues avec du contenu (`bibliotheques.json`) : l'une d'elles soudain vide est un disque démonté,
/// dont il ne reste que le point de montage.
static LIBRARIES: StdMutex<()> = StdMutex::new(());

fn libraries_file(data_dir: &Path) -> PathBuf {
    data_dir.join("bibliotheques.json")
}

fn libraries_seen(data_dir: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(libraries_file(data_dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn libraries_save(data_dir: &Path, seen: &[PathBuf]) {
    let file = libraries_file(data_dir);
    let tmp = file.with_extension("json.tmp");
    if let Err(e) = serde_json::to_string(seen).map_err(std::io::Error::other).and_then(|t| std::fs::write(&tmp, t)).and_then(|_| std::fs::rename(&tmp, &file)) {
        eprintln!("[erreur] bibliotheques.json non enregistré : {e}");
    }
}

/// La bibliothèque est-elle vraiment là ? Retient au passage celles qui ont du contenu.
fn library_ready(data_dir: &Path, root: &Path) -> Result<(), exec::ExecError> {
    let absente = |quoi: &str| exec::ExecError::Io(format!("bibliothèque {quoi} : {} (disque démonté ?)", root.display()));
    if !root.is_dir() {
        return Err(absente("introuvable"));
    }
    let vide = std::fs::read_dir(root).map_err(|_| absente("illisible"))?.next().is_none();
    let _un_seul = LIBRARIES.lock().unwrap_or_else(|e| e.into_inner());
    let mut seen = libraries_seen(data_dir);
    match (vide, seen.iter().any(|p| p == root)) {
        (true, true) => Err(exec::ExecError::Io(format!("bibliothèque vide alors qu'elle ne l'était pas : {} (disque démonté ? si elle est vraiment vide, créez-y un dossier)", root.display()))),
        (false, false) => {
            seen.push(root.to_path_buf());
            libraries_save(data_dir, &seen);
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Après une annulation : une bibliothèque qui n'avait que cet élément est vide pour de bon.
fn library_emptied(data_dir: &Path, root: &Path) {
    if std::fs::read_dir(root).is_ok_and(|mut d| d.next().is_none()) {
        let _un_seul = LIBRARIES.lock().unwrap_or_else(|e| e.into_inner());
        let mut seen = libraries_seen(data_dir);
        seen.retain(|p| p != root);
        libraries_save(data_dir, &seen);
    }
}

/// La bibliothèque d'arrivée doit déjà exister : si elle manque (disque démonté), recréer le dossier ferait copier sur un autre disque.
fn library_present(cfg: &Config, vers: &Path) -> Result<(), exec::ExecError> {
    match destination_of(cfg, vers) {
        Some((_, root)) => library_ready(&cfg.data_dir, &root),
        None => Ok(()),
    }
}

/// Dossier de destination configuré (et sa catégorie) qui contient `path`.
fn destination_of(cfg: &Config, path: &Path) -> Option<(Category, PathBuf)> {
    cfg.destinations.iter().filter(|(_, root)| path.starts_with(root)).max_by_key(|(_, root)| root.components().count()).map(|(c, r)| (*c, r.clone()))
}

async fn after_success(st: &S, cfg: &Config, it: &Item, cat: Option<Category>) {
    let sec = Secrets::load(&cfg.data_dir);
    // La bibliothèque à actualiser est celle du dossier où le fichier est vraiment arrivé (une série déjà rangée dans
    // « series » alors que TMDB la classe en téléréalité y reste), pas forcément celle de la catégorie reconnue.
    let arrivee = match &it.decision {
        Decision::Ranger { vers, .. } => destination_of(cfg, vers),
        _ => None,
    };
    if let Some((cat, root)) = arrivee.or_else(|| cat.and_then(|c| cfg.destinations.get(&c).map(|r| (c, r.clone())))) {
        for (ok, msg) in notify::refresh(cfg, &sec, cat, &root).await {
            st.log(if ok { "info" } else { "erreur" }, msg);
        }
    }
    if let (Some(f), Some(r)) = (st.follow.get(), &it.reconnu) {
        (f.filed)(r.media == crate::rangement::tmdb::Media::Tv, r.tmdb_id);
    }
    let titre = it.reconnu.as_ref().map(|r| r.titre.as_str()).unwrap_or(&it.nom);
    if let Err(e) = notify::home_assistant(cfg, &sec, &crate::rangement::lang::phrase("Nouveau média rangé"), titre).await {
        st.log("erreur", format!("Home Assistant : {e}"));
    }
}

async fn api_history(State(st): State<S>) -> R<Value> {
    let mut v = st.history.all();
    v.reverse();
    Ok(Json(json!({ "entrees": v })))
}

async fn api_ignores(State(st): State<S>) -> R<Value> {
    let mut v = st.ignores.all();
    v.reverse();
    Ok(Json(json!({ "ignores": v })))
}

#[derive(Deserialize)]
struct IgnoreReq {
    /// Noms des éléments à mettre de côté.
    #[serde(default)]
    noms: Vec<String>,
    /// Met de côté tous les doublons actuellement affichés.
    #[serde(default)]
    tous_les_doublons: bool,
}

/// « Ne plus me proposer ça » : l'élément disparaît de la liste et n'y revient pas aux analyses suivantes.
/// Rien n'est déplacé, copié ni supprimé.
async fn api_ignore(State(st): State<S>, Json(req): Json<IgnoreReq>) -> R<Value> {
    let mut items = st.items.write().await;
    let cibles: Vec<(String, PathBuf)> = items
        .iter()
        .filter(|i| req.noms.contains(&i.nom) || (req.tous_les_doublons && matches!(i.decision, Decision::Doublon { .. })))
        .map(|i| (i.nom.clone(), i.entree.clone()))
        .collect();
    if cibles.is_empty() {
        return Err(bad("aucun élément à mettre de côté"));
    }
    for (nom, entree) in &cibles {
        st.ignores.ajouter(nom, entree, now());
    }
    items.retain(|i| !cibles.iter().any(|(n, e)| *n == i.nom && *e == i.entree));
    drop(items);
    st.log("info", format!("{} élément(s) mis de côté (plus proposés)", cibles.len()));
    Ok(Json(json!({"ok": true, "n": cibles.len()})))
}

#[derive(Deserialize)]
struct DeleteReq {
    noms: Vec<String>,
}

/// « Supprimer » : ce qui ne doit pas être rangé (« À ranger » ou « À trier ») quitte la liste ET le dossier d'arrivée.
/// Rien n'est effacé tout de suite : l'élément va dans `.kesal-corbeille` du dossier d'arrivée, vidée après 7 jours. Refusé en simulation.
async fn api_delete(State(st): State<S>, Json(req): Json<DeleteReq>) -> R<Value> {
    if st.cfg.read().await.essai {
        return Err((StatusCode::FORBIDDEN, "Mode simulation actif : rien n'est supprimé. Passez en mode Manuel ou Auto (en haut) quand vous êtes prêt.".into()));
    }
    if req.noms.is_empty() || req.noms.len() > 200 {
        return Err(bad("aucun élément à supprimer (200 au plus à la fois)"));
    }
    let entrees: Vec<PathBuf> = st.cfg.read().await.inputs.iter().map(|i| i.path.clone()).collect();
    let cibles: Vec<(String, PathBuf, PathBuf)> = {
        let items = st.items.read().await;
        items
            .iter()
            .filter(|i| req.noms.contains(&i.nom) && matches!(i.decision, Decision::Ranger { .. } | Decision::ATrier { .. }) && entrees.contains(&i.entree))
            .map(|i| (i.nom.clone(), i.entree.clone(), i.source.clone()))
            .collect()
    };
    if cibles.is_empty() {
        return Err(bad("rien à supprimer : seuls les éléments « À ranger » et « À trier » le peuvent (relancez une analyse si la liste a changé)"));
    }
    let base = now();
    let a_faire = cibles.clone();
    let resultats = tokio::task::spawn_blocking(move || {
        a_faire
            .iter()
            .enumerate()
            .map(|(n, (nom, entree, source))| (nom.clone(), entree.clone(), exec::corbeille_arrivee(entree, source, &format!("{base}-supp-{n}")).map_err(|e| e.to_string())))
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|e| bad(e))?;
    let mut faits = Vec::new();
    let mut echecs = Vec::new();
    for (nom, entree, r) in resultats {
        match r {
            Ok(_) => faits.push((nom, entree)),
            Err(e) => echecs.push(json!({"nom": nom, "erreur": e})),
        }
    }
    if !faits.is_empty() {
        let mut items = st.items.write().await;
        items.retain(|i| !faits.iter().any(|(n, e)| *n == i.nom && *e == i.entree));
    }
    for (nom, _) in &faits {
        st.log("info", format!("« {nom} » supprimé du dossier d'arrivée (corbeille {} jours)", exec::CORBEILLE_JOURS));
    }
    for e in &echecs {
        st.log("erreur", format!("Suppression de « {} » impossible : {}", e["nom"].as_str().unwrap_or("?"), e["erreur"].as_str().unwrap_or("?")));
    }
    if faits.is_empty() {
        return Err(bad(format!("suppression impossible : {}", echecs.first().and_then(|e| e["erreur"].as_str()).unwrap_or("erreur inconnue"))));
    }
    Ok(Json(json!({"ok": true, "n": faits.len(), "echecs": echecs, "corbeille_jours": exec::CORBEILLE_JOURS})))
}

#[derive(Deserialize)]
struct UnignoreReq {
    nom: String,
    entree: PathBuf,
}

/// Annule la mise de côté ; l'élément revient à la prochaine analyse.
async fn api_unignore(State(st): State<S>, Json(req): Json<UnignoreReq>) -> R<Value> {
    if !st.ignores.retirer(&req.nom, &req.entree) {
        return Err(bad("cet élément n'était pas mis de côté"));
    }
    st.log("info", format!("« {} » n'est plus mis de côté : il reviendra à la prochaine analyse", req.nom));
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct UndoReq {
    id: String,
    /// L'original n'existe plus : mettre la copie à la corbeille de la bibliothèque (sans ce champ, l'annulation est refusée).
    #[serde(default)]
    corbeille: bool,
}

async fn api_undo(State(st): State<S>, Json(req): Json<UndoReq>) -> R<Value> {
    let e = st.history.get(&req.id).ok_or_else(|| bad("rangement introuvable"))?;
    let e2 = e.clone();
    let cfg = st.cfg.read().await.clone();
    let garde = tokio::task::spawn_blocking(move || {
        let root = destination_of(&cfg, &e2.vers).map(|(_, r)| r);
        let garde = match &root {
            Some(r) if req.corbeille => exec::undo_keeping(&e2, r)?,
            _ => exec::undo(&e2).map(|_| None)?,
        };
        if let Some(root) = root {
            library_emptied(&cfg.data_dir, &root);
        }
        Ok::<_, exec::ExecError>(garde)
    })
    .await
    .map_err(err500)?
    .map_err(|er| if matches!(er, exec::ExecError::SansOriginal(_)) { (StatusCode::CONFLICT, er.to_string()) } else { bad(er) })?;
    let motif = match garde {
        Some(d) => format!("annulé à la demande ; l'original n'existait plus, la copie est gardée {} jours dans {}", exec::CORBEILLE_JOURS, d.display()),
        None => "annulé à la demande".into(),
    };
    st.history.set_status(&req.id, "annule", &motif);
    st.log("info", format!("« {} » : {motif}", e.nom));
    Ok(Json(json!({"ok": true})))
}

// ---------- Regroupement des dossiers de saison à la racine ----------

async fn api_regroup(State(st): State<S>) -> R<Value> {
    let (running, done, total, at, filtre, rapport) = {
        let g = st.regroup.lock().unwrap();
        (g.running, g.done, g.total, g.at, g.filtre.clone(), g.rapport.clone())
    };
    let essai = st.cfg.read().await.essai;
    let groupes: Vec<Value> = rapport
        .as_ref()
        .map(|r| r.groupes.iter().map(|g| json!({ "groupe": g, "arbre": regroup::arbre(g) })).collect())
        .unwrap_or_default();
    let ecartes = rapport.as_ref().map(|r| r.ecartes.clone()).unwrap_or_default();
    let (en_ordre, lus) = rapport.as_ref().map(|r| (r.en_ordre, r.dossiers_lus)).unwrap_or_default();
    let mut journal = st.regroup_journal.all();
    journal.reverse();
    Ok(Json(json!({
        "en_cours": running, "fait": done, "total": total, "date": at, "filtre": filtre, "essai": essai,
        "pret": rapport.is_some(), "groupes": groupes, "ecartes": ecartes, "en_ordre": en_ordre, "lus": lus, "journal": journal,
    })))
}

#[derive(Deserialize)]
struct RegroupScanReq {
    #[serde(default)]
    filtre: String,
}

async fn api_regroup_scan(State(st): State<S>, Json(req): Json<RegroupScanReq>) -> R<Value> {
    let tmdb = st.tmdb.read().await.clone().ok_or_else(|| bad("clé TMDB manquante"))?;
    {
        let mut g = st.regroup.lock().unwrap();
        if g.running {
            return Err(bad("une préparation est déjà en cours"));
        }
        *g = RegroupState { running: true, filtre: req.filtre.clone(), ..Default::default() };
    }
    let st2 = st.clone();
    tokio::spawn(async move {
        let filtre = Some(req.filtre.as_str()).filter(|f| !f.trim().is_empty());
        // la bibliothèque est relue : des dossiers ont pu changer de nom depuis la dernière analyse, ici ou à la main
        let planner = {
            let _ordre = st2.ordre.lock().await;
            let cfg = Arc::new(st2.cfg.read().await.clone());
            match tokio::task::spawn_blocking(move || Planner::new(cfg, tmdb)).await {
                Ok(p) => p,
                Err(e) => {
                    st2.regroup.lock().unwrap().running = false;
                    return st2.log("erreur", e.to_string());
                }
            }
        };
        let st3 = st2.clone();
        let rap = regroup::plan(&planner, filtre, &move |n, t| {
            let mut g = st3.regroup.lock().unwrap();
            g.done = n;
            g.total = t;
        })
        .await;
        planner.tmdb.save_cache();
        let (g, e) = (rap.groupes.len(), rap.ecartes.len());
        let mut s = st2.regroup.lock().unwrap();
        s.running = false;
        s.at = now();
        s.rapport = Some(rap);
        drop(s);
        st2.log("info", format!("Séries analysées : {g} à mettre en ordre, {e} à vérifier à la main (rien n'a été modifié)"));
    });
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct RegroupChoiceReq {
    /// Nom du dossier de la série.
    nom: String,
    tmdb_id: u64,
}

/// « Choisir la série » : la fiche d'un dossier que l'analyse n'a pas su reconnaître. Puis l'analyse est refaite.
async fn api_regroup_choice(State(st): State<S>, Json(req): Json<RegroupChoiceReq>) -> R<Value> {
    let planner = st.planner.read().await.clone().ok_or_else(|| bad("lancez d'abord une analyse"))?;
    let propose = st.regroup.lock().unwrap().rapport.as_ref().is_some_and(|r| r.ecartes.iter().any(|e| e.titre.is_some() && e.chemin.file_name().is_some_and(|n| n.to_string_lossy() == req.nom)));
    if !propose {
        return Err(bad("élément introuvable"));
    }
    planner.set_series_choice(&parser::parse(&req.nom), req.tmdb_id);
    st.log("info", format!("Choix retenu pour « {} » : fiche TMDB {}", req.nom, req.tmdb_id));
    let filtre = st.regroup.lock().unwrap().filtre.clone();
    api_regroup_scan(State(st), Json(RegroupScanReq { filtre })).await
}

#[derive(Deserialize)]
struct RegroupApplyReq {
    #[serde(default)]
    id: String,
    /// Plusieurs séries d'un coup (« Tout corriger »).
    #[serde(default)]
    ids: Vec<String>,
}

/// Aucune copie ne doit être en route pendant qu'un dossier change de nom : son fichier n'aurait plus où aller.
fn aucune_copie(st: &S) -> Result<tokio::sync::SemaphorePermit<'_>, (StatusCode, String)> {
    st.gate.try_acquire().map_err(|_| bad("une copie est en cours : réessayez quand elle sera finie"))
}

async fn api_regroup_apply(State(st): State<S>, Json(req): Json<RegroupApplyReq>) -> R<Value> {
    let cfg = st.cfg.read().await.clone();
    if cfg.essai {
        return Err(bad("en simulation, rien n'est déplacé : passez en mode Manuel"));
    }
    let ids: Vec<String> = req.ids.into_iter().chain([req.id]).filter(|i| !i.is_empty()).collect();
    let groupes: Vec<regroup::Groupe> = {
        let g = st.regroup.lock().unwrap();
        let tous = g.rapport.as_ref().map(|r| r.groupes.as_slice()).unwrap_or(&[]);
        ids.iter().filter_map(|i| tous.iter().find(|x| x.id == *i).cloned()).collect()
    };
    if groupes.is_empty() {
        return Err(bad("série introuvable dans la préparation : relancez-la"));
    }
    let planner = st.planner.read().await.clone();
    let _seul = aucune_copie(&st)?;
    let _ordre = st.ordre.lock().await;
    let (mut faits, mut erreurs, mut roots) = (vec![], vec![], BTreeMap::new());
    for g in groupes {
        let (g2, st2) = (g.clone(), st.clone());
        match tokio::task::spawn_blocking(move || regroup::appliquer(&g2, &st2.regroup_journal)).await.map_err(err500)? {
            Ok(trace) => {
                suivre(&st, &trace.paires).await;
                // le dossier porte maintenant le nom de cette fiche : on la retient, TMDB a parfois des homonymes de la même année
                if let Some(pl) = &planner {
                    pl.set_series_choice(&parser::parse(&trace.dossier.file_name().unwrap_or_default().to_string_lossy()), g.tmdb_id);
                }
                if let Some(r) = st.regroup.lock().unwrap().rapport.as_mut() {
                    r.groupes.retain(|x| x.id != g.id);
                    r.en_ordre += 1;
                }
                st.log("info", format!("Regroupé : « {} » ({} dossier(s) déplacé(s))", trace.titre, trace.paires.len()));
                if let Some(root) = g.dossier.parent() {
                    roots.insert(root.to_path_buf(), g.categorie);
                }
                faits.push(trace.titre);
            }
            Err(e) if ids.len() == 1 => return Err(bad(e)),
            Err(e) => {
                st.log("erreur", format!("« {} » n'a pas pu être mis en ordre : {e}", g.titre));
                erreurs.push(json!({ "titre": g.titre, "raison": e }));
            }
        }
    }
    let sec = Secrets::load(&cfg.data_dir);
    for (root, cat) in roots {
        for (ok, msg) in notify::refresh(&cfg, &sec, cat, &root).await {
            st.log(if ok { "info" } else { "erreur" }, msg);
        }
    }
    relire(&st);
    Ok(Json(json!({"ok": true, "faits": faits.len(), "erreurs": erreurs})))
}

async fn api_regroup_undo(State(st): State<S>, Json(req): Json<RegroupApplyReq>) -> R<Value> {
    let ids: Vec<String> = req.ids.into_iter().chain([req.id]).filter(|i| !i.is_empty()).collect();
    let _seul = aucune_copie(&st)?;
    let _ordre = st.ordre.lock().await;
    // du plus récent au plus ancien : une série a pu être corrigée deux fois
    let faits: Vec<regroup::Trace> = st.regroup_journal.all().into_iter().rev().filter(|t| ids.contains(&t.id)).collect();
    if faits.is_empty() {
        return Err(bad("regroupement introuvable"));
    }
    let cfg = st.cfg.read().await.clone();
    let (mut n, mut erreurs, mut roots) = (0, vec![], BTreeMap::new());
    for f in faits {
        let (st2, id) = (st.clone(), f.id.clone());
        match tokio::task::spawn_blocking(move || regroup::annuler(&id, &st2.regroup_journal)).await.map_err(err500)? {
            Ok(t) => {
                suivre(&st, &regroup::inverse(&t.paires)).await;
                n += 1;
                if let Some((cat, root)) = destination_of(&cfg, &t.dossier) {
                    roots.insert(root, cat);
                }
            }
            Err(e) if ids.len() == 1 => return Err(bad(e)),
            Err(e) => {
                st.log("erreur", format!("« {} » n'a pas pu être remis comme avant : {e}", f.titre));
                erreurs.push(json!({ "titre": f.titre, "raison": e }));
            }
        }
    }
    st.log("info", "Regroupement annulé : les dossiers sont revenus à leur place");
    let sec = Secrets::load(&cfg.data_dir);
    for (root, cat) in roots {
        for (ok, msg) in notify::refresh(&cfg, &sec, cat, &root).await {
            st.log(if ok { "info" } else { "erreur" }, msg);
        }
    }
    relire(&st);
    Ok(Json(json!({"ok": true, "faits": n, "erreurs": erreurs})))
}

async fn api_services_test(State(st): State<S>) -> R<Value> {
    let cfg = st.cfg.read().await.clone();
    let sec = Secrets::load(&cfg.data_dir);
    Ok(Json(notify::test_all(&cfg, &sec).await))
}

/// Bibliothèques du serveur de médias (Plex ou Jellyfin) avec leurs dossiers : sert à PROPOSER les dossiers de destination au lieu de
/// les faire retaper. `ici` dit si le dossier existe à la même adresse dans cette appli (sinon il faut le choisir avec « Parcourir »).
async fn api_media_libraries(State(st): State<S>) -> R<Value> {
    let cfg = st.cfg.read().await.clone();
    let sec = Secrets::load(&cfg.data_dir);
    let (serveur, res) = notify::libraries(&cfg, &sec).await;
    let (libs, erreur) = match res {
        Ok(l) => (l, Value::Null),
        Err(e) => (vec![], json!(e)),
    };
    let libs: Vec<Value> = libs
        .into_iter()
        .map(|l| json!({"titre": l.titre, "type": l.kind, "dossiers": l.dossiers.iter().map(|d| json!({"chemin": crate::paths::trim(d), "ici": Path::new(d).is_dir()})).collect::<Vec<_>>()}))
        .collect();
    Ok(Json(json!({"serveur": serveur, "bibliotheques": libs, "erreur": erreur})))
}

#[derive(Deserialize)]
struct PreviewReq {
    naming: Naming,
}

/// Aperçu en direct des formats de nom (Réglages).
async fn api_naming_preview(Json(r): Json<PreviewReq>) -> R<Value> {
    match r.naming.formats() {
        None => Ok(Json(json!({"ok": true, "garde": true}))),
        Some(f) => match naming::preview(&f) {
            Ok((film, serie)) => Ok(Json(json!({"ok": true, "garde": false, "film": film, "serie": serie}))),
            Err(e) => Ok(Json(json!({"ok": false, "erreur": e}))),
        },
    }
}

/// Lance une analyse en la protégeant d'un plantage : l'état « en cours » ne reste jamais bloqué.
async fn run_scan_guarded(st: S) {
    let st2 = st.clone();
    if let Err(e) = tokio::spawn(run_scan(st2)).await {
        {
            let mut sc = st.scan.lock().unwrap();
            sc.running = false;
            sc.error = Some("l'analyse s'est interrompue de façon inattendue".into());
        }
        st.log("erreur", format!("Analyse interrompue : {e}"));
    }
}

/// Retire de temps en temps les dossiers provisoires abandonnés (arrêt brutal pendant une copie).
async fn sweep_loop(st: S) {
    loop {
        let (roots, entrees, essai) = {
            let c = st.cfg.read().await;
            let mut r: Vec<PathBuf> = c.destinations.values().cloned().collect();
            r.extend(c.film_libraries.iter().cloned());
            (r, c.inputs.iter().map(|i| i.path.clone()).collect::<Vec<_>>(), c.essai)
        };
        if !essai {
            let mut trash_roots = roots.clone();
            trash_roots.extend(entrees);
            if let Ok(n) = tokio::task::spawn_blocking(move || exec::purge_trash(&trash_roots, exec::CORBEILLE_JOURS * 86400)).await {
                if n > 0 {
                    st.log("info", format!("Corbeille : {n} ancienne(s) version(s) supprimée(s) après {} jours", exec::CORBEILLE_JOURS));
                }
            }
            if let Ok(n) = tokio::task::spawn_blocking(move || exec::sweep_staging(&roots, 1800)).await {
                if n > 0 {
                    st.log("info", format!("{n} dossier(s) provisoire(s) abandonné(s) nettoyé(s)"));
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn en_manuel_seuls_les_titres_suivis_en_auto_sont_ranges() {
        let t = tempfile::tempdir().unwrap();
        let (arrivee, films) = (t.path().join("in"), t.path().join("films"));
        std::fs::create_dir_all(&arrivee).unwrap();
        std::fs::create_dir_all(&films).unwrap();
        let st = build(t.path().join("config.toml"), t.path().join("data")).await.unwrap();
        {
            let mut c = st.cfg.write().await;
            c.essai = false;
            c.auto_range = false;
            c.destinations.insert(Category::Film, films.clone());
            c.inputs = vec![Input { path: arrivee.clone(), mode: "auto".into(), action: "copy".into(), settle_minutes: 0, masquer_ranges: true, suit_client: false }];
        }
        let film = |nom: &str, id: u64| {
            std::fs::write(arrivee.join(nom), b"video").unwrap();
            Item {
                source: arrivee.join(nom),
                entree: arrivee.clone(),
                nom: nom.into(),
                release: parser::parse(nom),
                reconnu: Some(plan::Reconnu { tmdb_id: id, media: Media::Movie, titre: nom.into(), titre_original: nom.into(), annee: None, categorie: Category::Film, affiche: None }),
                candidats: vec![],
                decision: Decision::Ranger { vers: films.join(nom), nouveau_dossier: false, renumerotation: None, renommages: vec![], fichiers: vec![] },
                remplacement: None,
                termine: true,
                reunir: vec![],
            }
        };
        *st.items.write().await = vec![film("Suivi.2020.mkv", 1), film("Autre.2020.mkv", 2)];
        // Pendant la copie, l'élément ne compte plus « à ranger » et n'a plus de bouton.
        let a_ranger = || async { api_status(State(st.clone())).await.unwrap().0["compteurs"]["ranger"].as_u64().unwrap() };
        assert_eq!(a_ranger().await, 2);
        st.busy.lock().unwrap().insert("Suivi.2020.mkv".into());
        assert_eq!(a_ranger().await, 1);
        // « Tout ranger » : ceux qui attendent leur tour derrière une copie non plus.
        st.queue.lock().unwrap().insert("Autre.2020.mkv".into());
        let s = api_status(State(st.clone())).await.unwrap().0;
        assert_eq!((s["compteurs"]["ranger"].as_u64(), s["en_cours"].as_u64()), (Some(0), Some(2)));
        st.queue.lock().unwrap().clear();
        let plan = api_plan(State(st.clone())).await.unwrap().0;
        assert_eq!((&plan["items"][0]["en_cours"], &plan["items"][1]["en_cours"]), (&json!(true), &Value::Null));
        st.busy.lock().unwrap().clear();
        let told = Arc::new(StdMutex::new(Vec::<String>::new()));
        let told2 = told.clone();
        let filed = Arc::new(StdMutex::new(Vec::<(bool, u64)>::new()));
        let filed2 = filed.clone();
        let _ = st.follow.set(Follow { automatic: Box::new(|| vec![(false, 1), (true, 2)]), ranged: Box::new(move |t| told2.lock().unwrap().push(t.into())), filed: Box::new(move |tv, id| filed2.lock().unwrap().push((tv, id))), replaced: Box::new(|_, _| {}) });
        run_followed(st.clone()).await;
        assert!(films.join("Suivi.2020.mkv").exists(), "le titre suivi est rangé");
        assert!(!films.join("Autre.2020.mkv").exists(), "le reste attend (une série n'est pas un film du même numéro)");
        assert_eq!(*told.lock().unwrap(), vec!["Suivi.2020.mkv".to_string()]);

        // annulé par le propriétaire : l'analyse suivante le propose encore, mais rien ne le recopie tout seul
        let id = st.history.all().last().unwrap().id.clone();
        assert!(api_undo(State(st.clone()), Json(UndoReq { id, corbeille: false })).await.is_ok());
        *st.items.write().await = vec![film("Suivi.2020.mkv", 1)];
        run_followed(st.clone()).await;
        run_ready(st.clone(), None, false, true).await;
        assert!(!films.join("Suivi.2020.mkv").exists(), "un rangement annulé n'est pas refait");
        run_ready(st.clone(), Some("Suivi.2020.mkv".into()), false, false).await;
        assert!(films.join("Suivi.2020.mkv").exists(), "un clic du propriétaire passe toujours");

        // supprimé de la liste pendant qu'il attendait derrière une autre copie : ni copié, ni annoncé
        let parti = film("Parti.2020.mkv", 1);
        assert!(still_listed(&st, &parti).await.is_none());
        // copie impossible : pas d'annonce
        let mut perdu = film("Perdu.2020.mkv", 1);
        perdu.source = arrivee.join("n-existe-pas.mkv");
        *st.items.write().await = vec![perdu];
        run_followed(st.clone()).await;
        assert_eq!(told.lock().unwrap().len(), 1, "seule une vraie copie est annoncée");
        // l'invité qui attendait le titre le sait pour chaque rangement réussi : tout seul ou sur un clic, jamais après un échec
        assert_eq!(*filed.lock().unwrap(), vec![(false, 1), (false, 1)]);
    }

    /// « Remplacer ma version » : de la demande à la fin, avec les fiches TMDB déjà en cache (aucun appel réseau).
    #[tokio::test(flavor = "multi_thread")]
    async fn remplacer_ma_version_attend_l_arrivee_puis_echange() {
        let t = tempfile::tempdir().unwrap();
        let p = |s: &str| t.path().join(s);
        let put = |s: &str, c: &str| {
            std::fs::create_dir_all(p(s).parent().unwrap()).unwrap();
            std::fs::write(p(s), c).unwrap();
        };
        put("all/Le.Film.2020.MULTi.1080p.BluRay.x264.mkv", "ancien film, plus gros que le nouveau");
        put("all/Autre.Titre.2019.MULTi.1080p.mkv", "autre");
        put("recent/Temoin.2001.mkv", "temoin");
        put("anime/Le.Dessin.2015.FRENCH.720p.WEB.mkv", "ancien dessin");
        for e in 1..=3 {
            put(&format!("series/Show (2020)/Season 1/Show.S01E0{e}.MULTi.1080p.WEB.x264.mkv"), "ancien episode");
        }
        std::fs::create_dir_all(p("in")).unwrap();
        let fiche = |titre: &str, vo: &str, date: &str, genre: u32| json!([now(), { "title": titre, "original_title": vo, "name": titre, "original_name": vo, "release_date": date, "first_air_date": date, "genres": [{ "id": genre }], "seasons": [{ "season_number": 1 }, { "season_number": 2 }] }]);
        let cache = json!({ "entries": {
            "/movie/1&language=fr-FR": fiche("Le Film", "The Movie", "2020-05-01", 18),
            "/movie/2&language=fr-FR": fiche("Le Dessin", "The Cartoon", "2015-05-01", 16),
            "/tv/3&language=fr-FR": fiche("Show", "Show", "2020-05-01", 18),
            "/movie/4&language=fr-FR": fiche("Pas Chez Nous", "Not Here", "2018-05-01", 18),
        } });
        put("data/tmdb-cache.json", &cache.to_string());
        let st = build(p("config.toml"), p("data")).await.unwrap();
        *st.tmdb.write().await = Some(Arc::new(Tmdb::new("x".into(), "fr-FR".into(), &p("data")).unwrap()));
        {
            let mut c = st.cfg.write().await;
            c.essai = false;
            c.auto_range = false;
            c.language = "fr-FR".into();
            c.film_libraries = vec![p("all")];
            for (cat, d) in [(Category::Film, "recent"), (Category::DessinAnime, "anime"), (Category::Serie, "series")] {
                c.destinations.insert(cat, p(d));
            }
            c.inputs = vec![Input { path: p("in"), mode: "auto".into(), action: "copy".into(), settle_minutes: 0, masquer_ranges: true, suit_client: false }];
        }
        let told = Arc::new(StdMutex::new(Vec::<String>::new()));
        let told2 = told.clone();
        let _ = st.follow.set(Follow { automatic: Box::new(Vec::new), ranged: Box::new(|_| {}), filed: Box::new(|_, _| {}), replaced: Box::new(move |t, r| told2.lock().unwrap().push(format!("{t} {}", r.map(|n| n.to_string()).unwrap_or_else(|_| "non".into())))) });
        let order = |id: u64, tv: bool, nom: &str| st.orders.add(Order { id: format!("h{id}"), noms: vec![nom.into()], tv, tmdb_id: id, titre: format!("T{id}"), t: now(), motif: String::new(), echecs: 0 });
        let scan = || run_scan(st.clone());

        // pas encore arrivé : rien ne bouge
        order(1, false, "The.Movie.2020.MULTi.1080p.WEB.AV1-X.mkv");
        scan().await;
        assert!(p("all/Le.Film.2020.MULTi.1080p.BluRay.x264.mkv").exists());
        assert_eq!(st.orders.waiting().len(), 1);

        // film : le nom anglais du fichier ne gêne pas (la fiche est connue), et une version plus légère est acceptée, elle est choisie
        put("in/The.Movie.2020.MULTi.1080p.WEB.AV1-X.mkv", "av1");
        scan().await;
        assert!(p("recent/The.Movie.2020.MULTi.1080p.WEB.AV1-X.mkv").exists() && !p("all/Le.Film.2020.MULTi.1080p.BluRay.x264.mkv").exists());
        assert!(p("in/The.Movie.2020.MULTi.1080p.WEB.AV1-X.mkv").exists(), "l'original reste en partage");
        assert!(st.orders.all().is_empty());
        let e = st.history.all().last().unwrap().clone();
        assert!(e.remplaces.len() == 1 && e.remplaces[0].corbeille.exists(), "l'ancien est à la corbeille");

        // annulé : l'ancien revient, et ce n'est pas refait tout seul
        assert!(api_undo(State(st.clone()), Json(UndoReq { id: e.id, corbeille: false })).await.is_ok());
        scan().await;
        assert!(p("all/Le.Film.2020.MULTi.1080p.BluRay.x264.mkv").exists() && !p("recent/The.Movie.2020.MULTi.1080p.WEB.AV1-X.mkv").exists());

        // dessin animé (dossier de sa catégorie) et saison entière
        order(2, false, "Le.Dessin.2015.MULTi.1080p.WEB-X.mkv");
        put("in/Le.Dessin.2015.MULTi.1080p.WEB-X.mkv", "nouveau dessin");
        order(3, true, "Show.S01.MULTi.1080p.WEB.AV1-X");
        for e in 1..=3 {
            put(&format!("in/Show.S01.MULTi.1080p.WEB.AV1-X/Show.S01E0{e}.MULTi.1080p.WEB.AV1-X.mkv"), "neuf");
        }
        scan().await;
        assert!(p("anime/Le.Dessin.2015.MULTi.1080p.WEB-X.mkv").exists() && !p("anime/Le.Dessin.2015.FRENCH.720p.WEB.mkv").exists());
        for e in 1..=3 {
            assert!(p(&format!("series/Show (2020)/Season 1/Show.S01E0{e}.MULTi.1080p.WEB.AV1-X.mkv")).exists() && !p(&format!("series/Show (2020)/Season 1/Show.S01E0{e}.MULTi.1080p.WEB.x264.mkv")).exists());
        }

        // doutes : l'ancienne version est introuvable, ou le fichier arrivé est un autre titre. Rien n'est touché, et on le dit une fois.
        order(4, false, "Not.Here.2018.MULTi.1080p-X.mkv");
        put("in/Not.Here.2018.MULTi.1080p-X.mkv", "x");
        order(1, false, "Autre.Titre.2019.MULTi.2160p-X.mkv");
        put("in/Autre.Titre.2019.MULTi.2160p-X.mkv", "x");
        scan().await;
        scan().await;
        assert!(!p("recent/Not.Here.2018.MULTi.1080p-X.mkv").exists());
        assert!(p("all/Autre.Titre.2019.MULTi.1080p.mkv").exists() && p("all/Le.Film.2020.MULTi.1080p.BluRay.x264.mkv").exists());
        assert!(st.orders.waiting().is_empty() && st.orders.all().len() == 2);
        assert_eq!(*told.lock().unwrap(), ["T1 1", "T2 1", "T3 3", "T4 non", "T1 non"]);

        // saison incomplète : les épisodes présents sont échangés et ceux qui manquaient ajoutés, d'un seul coup
        put("series/Show (2020)/Season 2/Show.S02E01.MULTi.1080p.WEB.x264.mkv", "ancien episode");
        order(3, true, "Show.S02.MULTi.1080p.WEB.AV1-X");
        for e in 1..=3 {
            put(&format!("in/Show.S02.MULTi.1080p.WEB.AV1-X/Show.S02E0{e}.MULTi.1080p.WEB.AV1-X.mkv"), "neuf");
        }
        scan().await;
        let s2 = |n: &str| p(&format!("series/Show (2020)/Season 2/{n}")).exists();
        assert!((1..=3).all(|e| s2(&format!("Show.S02E0{e}.MULTi.1080p.WEB.AV1-X.mkv"))) && !s2("Show.S02E01.MULTi.1080p.WEB.x264.mkv"));
        assert!(st.orders.waiting().is_empty());
        assert_eq!(told.lock().unwrap().last().unwrap(), "T3 1", "un échangé (les deux autres sont ajoutés)");
        let e = st.history.all().last().unwrap().clone();
        assert!(e.motif.contains("2 épisode(s) manquant(s)"), "{}", e.motif);
        assert!(api_undo(State(st.clone()), Json(UndoReq { id: e.id, corbeille: false })).await.is_ok());
        assert!(s2("Show.S02E01.MULTi.1080p.WEB.x264.mkv") && (1..=3).all(|e| !s2(&format!("Show.S02E0{e}.MULTi.1080p.WEB.AV1-X.mkv"))), "tout s'annule ensemble");

        // annulée pendant qu'elle attend derrière une autre copie : rien n'est échangé
        order(3, true, "Show.S02.MULTi.1080p.WEB.AV1-X");
        let copie = st.gate.acquire().await.unwrap();
        let en_file = tokio::spawn(run_scan(st.clone()));
        for _ in 0..200 {
            if st.busy.lock().unwrap().contains("Show.S02.MULTi.1080p.WEB.AV1-X") {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        assert!(st.busy.lock().unwrap().contains("Show.S02.MULTi.1080p.WEB.AV1-X"), "elle attend son tour");
        let r = api_replace_cancel(State(st.clone()), Json(CancelReq { id: "h3".into() })).await.unwrap().0;
        assert_eq!(r["trop_tard"], false);
        drop(copie);
        en_file.await.unwrap();
        assert!(s2("Show.S02E01.MULTi.1080p.WEB.x264.mkv") && !s2("Show.S02E02.MULTi.1080p.WEB.AV1-X.mkv"));

        // simulation : même une demande déjà faite n'écrit rien
        st.cfg.write().await.essai = true;
        order(1, false, "The.Movie.2020.MULTi.1080p.WEB.AV1-X.mkv");
        scan().await;
        assert!(p("all/Le.Film.2020.MULTi.1080p.BluRay.x264.mkv").exists());
    }

    #[test]
    fn un_point_de_montage_vide_est_refuse() {
        let t = tempfile::tempdir().unwrap();
        let (data, series) = (t.path().join("data"), t.path().join("series"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(series.join("Show")).unwrap();
        assert!(library_ready(&data, &series).is_ok());
        std::fs::remove_dir(series.join("Show")).unwrap();
        assert!(library_ready(&data, &series).is_err(), "pleine hier, vide aujourd'hui : disque démonté");
        library_emptied(&data, &series);
        assert!(library_ready(&data, &series).is_ok(), "vidée par une annulation : on peut y ranger");
    }

    #[test]
    fn une_bibliotheque_demontee_n_est_pas_recreee() {
        let t = tempfile::tempdir().unwrap();
        let mut cfg = default_config();
        cfg.data_dir = t.path().to_path_buf();
        let series = t.path().join("series");
        cfg.destinations.insert(Category::Serie, series.clone());
        let vers = series.join("Show/S01/e01.mkv");
        assert!(library_present(&cfg, &vers).is_err());
        assert!(!series.exists());
        std::fs::create_dir(&series).unwrap();
        assert!(library_present(&cfg, &vers).is_ok());
    }

    #[test]
    fn bibliotheque_actualisee_est_celle_du_dossier_d_arrivee() {
        let mut cfg = default_config();
        cfg.destinations.insert(Category::Serie, PathBuf::from("/vod/series"));
        cfg.destinations.insert(Category::Telerealite, PathBuf::from("/vod/telerealite"));
        // une série de téléréalité déjà rangée dans « series » : on actualise « series », pas « telerealite »
        let (cat, root) = destination_of(&cfg, Path::new("/vod/series/frenchie shore/S03/Frenchie.Shore.S03E03.mkv")).unwrap();
        assert_eq!((cat, root), (Category::Serie, PathBuf::from("/vod/series")));
        let (cat, _) = destination_of(&cfg, Path::new("/vod/telerealite/Autre/x.mkv")).unwrap();
        assert_eq!(cat, Category::Telerealite);
        assert!(destination_of(&cfg, Path::new("/ailleurs/x.mkv")).is_none());
    }
}

/// Une série, un dossier : du rangement à la mise en ordre, avec de vrais fichiers et les fiches TMDB en cache.
#[cfg(test)]
mod tests_dossier_de_serie {
    use super::*;
    use crate::rangement::tmdb::fiches;

    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, p.to_string_lossy().as_bytes()).unwrap();
    }

    async fn labo(t: &Path) -> S {
        let (arrivee, series, data) = (t.join("in"), t.join("series"), t.join("data"));
        std::fs::create_dir_all(&arrivee).unwrap();
        std::fs::create_dir_all(&series).unwrap();
        fiches(&data, &[(2, "Traverse", "Traverse", 2024, 3, &[]), (8, "Le Bleu", "Blue", 2020, 2, &[]), (9, "Blue", "Blue", 1999, 2, &[])], &[("Traverse", &[2]), ("traverse", &[2]), ("Blue Show", &[]), ("Blue", &[9, 8])]);
        let st = build(t.join("config.toml"), data.clone()).await.unwrap();
        {
            let mut c = st.cfg.write().await;
            c.essai = false;
            c.auto_range = false;
            c.language = "fr-FR".into();
            c.destinations.insert(Category::Serie, series);
            c.inputs = vec![Input { path: arrivee, mode: "auto".into(), action: "copy".into(), settle_minutes: 0, masquer_ranges: true, suit_client: false }];
        }
        *st.tmdb.write().await = Some(Arc::new(Tmdb::new("x".into(), "fr-FR".into(), &data).unwrap()));
        st
    }

    async fn calme(st: &S) {
        for _ in 0..200 {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            if !st.scan.lock().unwrap().running && !st.regroup.lock().unwrap().running {
                return;
            }
        }
        panic!("analyse sans fin");
    }

    async fn vers(st: &S, nom: &str) -> Option<PathBuf> {
        st.items.read().await.iter().find(|i| i.nom == nom).and_then(|i| match &i.decision { Decision::Ranger { vers, .. } => Some(vers.clone()), _ => None })
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn la_saison_d_avant_rejoint_la_nouvelle_et_tout_s_annule() {
        let d = tempfile::tempdir().unwrap();
        let t = d.path();
        let st = labo(t).await;
        let (s1, s2, ep) = ("Traverse.S01.MULTi.1080p.WEB.H265-FW", "Traverse.S02.MULTi.1080p.WEB.AV1-BYOR", "Traverse.S01E02.MULTi.1080p-X.mkv");
        let series = t.join("series");
        touch(&series.join(s1).join("Traverse.S01E01.mkv"));
        touch(&t.join("in").join(s2).join("Traverse.S02E01.mkv"));
        touch(&t.join("in").join(ep));
        run_scan(st.clone()).await;
        let show = series.join("Traverse (2024)");
        assert_eq!(vers(&st, s2).await, Some(show.join(s2)));
        assert_eq!(vers(&st, ep).await, Some(series.join(s1).join(ep)), "l'épisode va avec sa saison");

        // les deux d'un coup : la saison 2 déplace la saison 1, et l'épisode la suit au lieu de recréer l'ancien dossier
        run_ready(st.clone(), None, false, false).await;
        calme(&st).await;
        for f in [show.join(s1).join("Traverse.S01E01.mkv"), show.join(s1).join(ep), show.join(s2).join("Traverse.S02E01.mkv")] {
            assert!(f.exists(), "{}", f.display());
        }
        assert_eq!(std::fs::read_dir(&series).unwrap().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count(), 1, "un seul dossier pour la série");
        run_scan(st.clone()).await;
        assert!(st.items.read().await.is_empty(), "rien n'est proposé à nouveau");

        // l'historique défait le rangement là où les fichiers sont maintenant
        let e = st.history.all().into_iter().find(|e| e.nom == ep).unwrap();
        assert_eq!(e.fichiers[0].dst, show.join(s1).join(ep));
        // puis le déplacement lui-même s'annule : la saison 1 revient à la racine, l'historique la suit
        let j = st.regroup_journal.all();
        assert_eq!(j.len(), 1);
        let _ = api_regroup_undo(State(st.clone()), Json(serde_json::from_value(json!({ "id": j[0].id })).unwrap())).await.unwrap();
        calme(&st).await;
        assert!(series.join(s1).join("Traverse.S01E01.mkv").exists() && show.join(s2).exists() && !show.join(s1).exists());
        assert_eq!(st.history.get(&e.id).unwrap().fichiers[0].dst, series.join(s1).join(ep));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn une_analyse_commencee_avant_un_deplacement_suit_les_dossiers() {
        let d = tempfile::tempdir().unwrap();
        let t = d.path();
        let st = labo(t).await;
        let (s1, ep) = ("Traverse.S01.MULTi.1080p.WEB.H265-FW", "Traverse.S01E02.MULTi.1080p-X.mkv");
        touch(&t.join("series").join(s1).join("Traverse.S01E01.mkv"));
        touch(&t.join("in").join(ep));
        // la liste reste prise le temps du déplacement : l'analyse, déjà finie de lire, attend pour la remplacer
        let bloque = st.items.write().await;
        let scan = tokio::spawn(run_scan(st.clone()));
        for _ in 0..200 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            if st.planner.read().await.is_some() { break }
        }
        let p = Paire { de: t.join("series").join(s1), vers: t.join("series/Traverse (2024)").join(s1) };
        st.deplaces.lock().unwrap().push(vec![p.clone()]);
        drop(bloque);
        scan.await.unwrap();
        assert_eq!(vers(&st, ep).await, Some(p.vers.join(ep)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn mise_en_ordre_par_lot_refusee_en_simulation_et_pendant_une_copie() {
        let d = tempfile::tempdir().unwrap();
        let t = d.path();
        let st = labo(t).await;
        let series = t.join("series");
        touch(&series.join("traverse/S01/Traverse.S01E01.mkv"));
        touch(&series.join("Blue Show/S01/Blue.S01E01.mkv"));
        run_scan(st.clone()).await;
        let analyse = |st: S| async move { let _ = api_regroup_scan(State(st.clone()), Json(serde_json::from_value(json!({ "filtre": "" })).unwrap())).await.unwrap(); calme(&st).await; api_regroup(State(st)).await.unwrap().0 };
        let r = analyse(st.clone()).await;
        assert_eq!((r["groupes"].as_array().unwrap().len(), r["ecartes"][0]["titre"].as_str()), (1, Some("Blue Show")), "{r}");

        // série non reconnue : la fiche choisie à la main, et l'analyse repart
        let _ = api_regroup_choice(State(st.clone()), Json(RegroupChoiceReq { nom: "Blue Show".into(), tmdb_id: 8 })).await.unwrap();
        calme(&st).await;
        assert!(api_regroup_choice(State(st.clone()), Json(RegroupChoiceReq { nom: "../ailleurs".into(), tmdb_id: 8 })).await.is_err());
        let r = api_regroup(State(st.clone())).await.unwrap().0;
        let ids: Vec<String> = r["groupes"].as_array().unwrap().iter().map(|g| g["groupe"]["id"].as_str().unwrap().into()).collect();
        assert_eq!(ids.len(), 2, "{r}");

        let applique = |ids: Vec<String>| api_regroup_apply(State(st.clone()), Json(RegroupApplyReq { id: String::new(), ids }));
        st.cfg.write().await.essai = true;
        assert!(applique(ids.clone()).await.unwrap_err().1.contains("simulation"));
        st.cfg.write().await.essai = false;
        let copie = st.gate.acquire().await.unwrap();
        assert!(applique(ids.clone()).await.unwrap_err().1.contains("copie"));
        drop(copie);
        assert!(series.join("traverse").exists());

        // un dossier disparu entre-temps n'empêche pas les autres
        std::fs::rename(series.join("traverse"), t.join("ailleurs")).unwrap();
        let x = applique(ids).await.unwrap().0;
        assert_eq!((x["faits"].as_u64(), x["erreurs"][0]["titre"].as_str()), (Some(1), Some("Traverse")), "{x}");
        assert!(series.join("Le Bleu (2020)/S01/Blue.S01E01.mkv").exists());
        calme(&st).await;
        let r = analyse(st.clone()).await;
        assert_eq!((r["groupes"].as_array().unwrap().len(), r["en_ordre"].as_u64()), (0, Some(1)), "{r}");

        // tout remettre comme avant, d'un coup ; ce qui ne peut pas l'être est signalé sans bloquer le reste
        std::fs::rename(t.join("ailleurs"), series.join("traverse")).unwrap();
        let r = analyse(st.clone()).await;
        let _ = applique(vec![r["groupes"][0]["groupe"]["id"].as_str().unwrap().into()]).await.unwrap();
        calme(&st).await;
        assert!(series.join("Traverse (2024)/S01/Traverse.S01E01.mkv").exists());
        std::fs::create_dir(series.join("Blue Show")).unwrap();
        let ids: Vec<String> = st.regroup_journal.all().into_iter().map(|t| t.id).collect();
        let annule = |ids: Vec<String>| api_regroup_undo(State(st.clone()), Json(RegroupApplyReq { id: String::new(), ids }));
        let x = annule(ids.clone()).await.unwrap().0;
        assert_eq!((x["faits"].as_u64(), x["erreurs"][0]["titre"].as_str()), (Some(1), Some("Le Bleu (2020)")), "{x}");
        assert!(series.join("traverse/S01/Traverse.S01E01.mkv").exists() && series.join("Le Bleu (2020)").exists());
        std::fs::remove_dir(series.join("Blue Show")).unwrap();
        assert!(annule(vec!["inconnu".into()]).await.is_err());
        calme(&st).await;

        // une analyse demandée pendant une mise en ordre attend la fin : elle voit les nouveaux noms
        let ordre = st.ordre.lock().await;
        let _ = api_regroup_scan(State(st.clone()), Json(RegroupScanReq { filtre: String::new() })).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        std::fs::rename(series.join("Le Bleu (2020)"), series.join("Blue Show")).unwrap();
        drop(ordre);
        calme(&st).await;
        let r = api_regroup(State(st.clone())).await.unwrap().0;
        assert_eq!(r["groupes"][0]["groupe"]["deplacements"][0]["de"], json!(series.join("Blue Show")), "{r}");
    }
}

#[cfg(test)]
mod tests_masquer {
    use super::*;

    fn item(nom: &str, entree: &Path, d: Decision) -> Item {
        Item { source: entree.join(nom), entree: entree.to_path_buf(), nom: nom.into(), release: crate::rangement::parser::parse(nom), reconnu: None, candidats: vec![], decision: d, remplacement: None, termine: false, reunir: vec![] }
    }
    fn entree(nom: &str, vers: &Path, statut: &str) -> Entry {
        Entry { id: "e".into(), t: 0, nom: nom.into(), titre: nom.into(), categorie: None, action: exec::Action::Copy, vers: vers.to_path_buf(), fichiers: vec![], dossiers_crees: vec![], taille_totale: 0, plan: false, remplaces: vec![], statut: statut.into(), motif: String::new() }
    }

    #[test]
    fn ce_qui_est_mis_de_cote_n_est_plus_propose() {
        let t = tempfile::tempdir().unwrap();
        let arr = t.path().join("Torrents");
        let ig = crate::rangement::ignores::Ignores::load(t.path());
        ig.ajouter("Show.S01", &arr, 1);
        let dbl = || Decision::Doublon { existant: t.path().to_path_buf(), raison: "déjà présent".into() };
        let items = vec![item("Show.S01", &arr, dbl()), item("Autre.S01", &arr, dbl()), item("Show.S01", &t.path().join("ailleurs"), dbl())];
        let reste: Vec<String> = hide_ignored(&ig, items).iter().map(|i| format!("{}@{}", i.nom, i.entree.file_name().unwrap().to_string_lossy())).collect();
        assert_eq!(reste, vec!["Autre.S01@Torrents".to_string(), "Show.S01@ailleurs".to_string()], "seul le nom + dossier d'arrivée mis de côté disparaît");
        // une fois remis, il revient
        ig.retirer("Show.S01", &arr);
        assert_eq!(hide_ignored(&ig, vec![item("Show.S01", &arr, dbl())]).len(), 1);
    }

    #[test]
    fn ce_qui_est_deja_range_n_est_plus_affiche() {
        let t = tempfile::tempdir().unwrap();
        let arr = t.path().join("Torrents");
        let range = t.path().join("series/Show (2020)/Show.S01");
        std::fs::create_dir_all(&range).unwrap();
        let mut cfg = default_config();
        cfg.inputs = vec![crate::rangement::config::Input { path: arr.clone(), mode: "auto".into(), action: "copy".into(), settle_minutes: 5, masquer_ranges: true, suit_client: false }];
        let dbl = || Decision::Doublon { existant: range.clone(), raison: "déjà présent".into() };
        let hist = vec![entree("Show.S01", &range, "fait"), entree("Annule.S01", &range, "annule"), entree("Perdu.S01", &t.path().join("n-existe-plus"), "fait")];
        let items = vec![item("Show.S01", &arr, dbl()), item("Annule.S01", &arr, dbl()), item("Perdu.S01", &arr, dbl()), item("Autre.S01", &arr, dbl()), item("Show.S01", &arr, Decision::Attendre { raison: "x".into() })];
        let reste: Vec<(String, bool)> = hide_ranged(&cfg, &hist, items).iter().map(|i| (i.nom.clone(), matches!(i.decision, Decision::Doublon { .. }))).collect();
        assert_eq!(reste.len(), 4, "seul le doublon déjà rangé par l'appli disparaît : {reste:?}");
        assert!(!reste.iter().any(|(n, d)| n == "Show.S01" && *d));
        // option décochée : tout reste affiché
        cfg.inputs[0].masquer_ranges = false;
        let items = vec![item("Show.S01", &arr, dbl())];
        assert_eq!(hide_ranged(&cfg, &hist, items).len(), 1);
    }

    #[test]
    fn un_film_a_plat_deja_range_n_est_plus_propose() {
        let t = tempfile::tempdir().unwrap();
        let arr = t.path().join("Torrents");
        let vers = t.path().join("dessin_anime/Jumpers.mkv");
        std::fs::create_dir_all(vers.parent().unwrap()).unwrap();
        std::fs::write(&vers, b"x").unwrap();
        let mut cfg = default_config();
        cfg.inputs = vec![crate::rangement::config::Input { path: arr.clone(), mode: "auto".into(), action: "copy".into(), settle_minutes: 5, masquer_ranges: true, suit_client: false }];
        let ranger = |v: &Path| Decision::Ranger { vers: v.to_path_buf(), nouveau_dossier: false, renumerotation: None, renommages: vec![], fichiers: vec![] };
        let hist = vec![entree("Jumpers.mkv", &vers, "fait")];
        assert!(hide_ranged(&cfg, &hist, vec![item("Jumpers.mkv", &arr, ranger(&vers))]).is_empty());
        // même nom mais autre destination (autre bibliothèque) : reste proposé
        let ailleurs = t.path().join("film_recent/Jumpers.mkv");
        assert_eq!(hide_ranged(&cfg, &hist, vec![item("Jumpers.mkv", &arr, ranger(&ailleurs))]).len(), 1);
    }

    #[test]
    fn une_serie_deja_rangee_n_est_plus_proposee_meme_si_l_analyse_a_croise_la_copie() {
        let t = tempfile::tempdir().unwrap();
        let arr = t.path().join("Torrents");
        let show = t.path().join("series/Trinity (2026)");
        let dossier = show.join("Trinity.S01");
        std::fs::create_dir_all(&dossier).unwrap();
        let mut cfg = default_config();
        cfg.inputs = vec![crate::rangement::config::Input { path: arr.clone(), mode: "auto".into(), action: "copy".into(), settle_minutes: 5, masquer_ranges: true, suit_client: false }];
        // l'analyse a vu la copie à moitié faite : elle propose encore « ranger » vers le dossier de la série
        let d = Decision::Ranger { vers: show.clone(), nouveau_dossier: false, renumerotation: None, renommages: vec![], fichiers: vec![] };
        let hist = vec![entree("Trinity.S01", &dossier, "fait")];
        assert!(hide_ranged(&cfg, &hist, vec![item("Trinity.S01", &arr, d)]).is_empty());
    }
}

/// Reprend adresse et secret d'un service si findarr les a tous les deux ; renvoie vrai si quelque chose a changé.
fn sync_service(url_dst: &mut String, secret_dst: &mut String, url: &str, secret: &str, needs_secret: bool) -> bool {
    let (url, secret) = (url.trim(), secret.trim());
    if url.is_empty() || (needs_secret && secret.is_empty()) {
        return false;
    }
    let mut changed = false;
    if url_dst.trim_end_matches('/') != url.trim_end_matches('/') {
        *url_dst = url.to_string();
        changed = true;
    }
    if *secret_dst != secret && (needs_secret || !secret.is_empty()) {
        *secret_dst = secret.to_string();
        changed = true;
    }
    changed
}

/// Les connexions (TMDB, Plex, Jellyfin, client de téléchargement) se règlent à UN seul endroit : les réglages de findarr.
/// Le Rangement les recopie à chaque enregistrement ; une valeur vide chez findarr n'efface rien chez lui.
pub async fn inherit(st: &S, get: &(dyn Fn(&str) -> String + Sync)) {
    let mut cfg = st.cfg.write().await;
    let mut sec = Secrets::load(&cfg.data_dir);
    let mut changed = false;
    let mut fill = |dst: &mut String, v: String| {
        let v = v.trim().to_string();
        if *dst != v && !v.is_empty() {
            *dst = v;
            changed = true;
        }
    };
    fill(&mut sec.tmdb, get("tmdb.key"));
    // Un service (adresse + secret) se reprend EN ENTIER ou pas du tout : une adresse reprise sans son secret enverrait l'ancien secret
    // du Rangement vers un autre hôte, ou le ferait effacer. Incomplet chez findarr : on ne touche à rien.
    let kind = crate::downloader::Kind::parse(&get("downloader"));
    let needs_pass = !matches!(kind, crate::downloader::Kind::Transmission | crate::downloader::Kind::Folder);
    changed |= sync_service(&mut cfg.integrations.plex_url, &mut sec.plex, &get("plex.url"), &get("plex.token"), true);
    changed |= sync_service(&mut cfg.integrations.jellyfin_url, &mut sec.jellyfin, &get("jellyfin.url"), &get("jellyfin.key"), true);
    if sync_service(&mut cfg.integrations.qbittorrent_url, &mut sec.qbittorrent, &get("qbittorrent.url"), &get("qbittorrent.pass"), needs_pass) {
        changed = true;
    }
    if !get("qbittorrent.url").trim().is_empty() && (!needs_pass || !get("qbittorrent.pass").trim().is_empty()) {
        let u = get("qbittorrent.user").trim().to_string();
        if cfg.integrations.qbittorrent_user != u {
            cfg.integrations.qbittorrent_user = u;
            changed = true;
        }
    }
    // Le serveur de médias actif : le Rangement ne prévient que celui-là (sinon il appellerait encore l'ancien après un changement).
    let media = get("mediaServer").trim().to_lowercase();
    if matches!(media.as_str(), "plex" | "jellyfin") && cfg.integrations.media_server != media {
        cfg.integrations.media_server = media;
        changed = true;
    }
    if cfg.integrations.downloader != kind.id() {
        cfg.integrations.downloader = kind.id().to_string();
        changed = true;
    }
    let lang = get("tmdb.effectiveLanguage");
    if !lang.is_empty() && cfg.language != lang {
        cfg.language = lang;
        changed = true;
    }
    if let Ok(map) = parse_paths(&get("downloadPaths")) {
        // une table vide est une vraie valeur : l'utilisateur l'a vidée dans les réglages de l'appli (la migration, elle, est faite avant)
        if cfg.integrations.qbittorrent_paths != map {
            cfg.integrations.qbittorrent_paths = map;
            changed = true;
        }
    }
    // Le dossier où le client enregistre (réglé dans l'appli, sinon son dossier par défaut détecté) : le dossier d'arrivée lié le suit.
    let dir = if matches!(kind, crate::downloader::Kind::Folder) { String::new() } else { get("download.dir") };
    let before: Vec<(PathBuf, bool)> = cfg.inputs.iter().map(|i| (i.path.clone(), i.suit_client)).collect();
    changed |= cfg.set_client_dir(&dir);
    cfg.relink();
    changed |= before != cfg.inputs.iter().map(|i| (i.path.clone(), i.suit_client)).collect::<Vec<_>>();
    if !changed {
        return;
    }
    let _ = sec.save(&cfg.data_dir);
    let _ = cfg.save(&st.cfg_path);
    let new_tmdb = build_tmdb(&cfg).await;
    drop(cfg);
    *st.tmdb.write().await = new_tmdb;
    st.log("info", "Connexions reprises depuis les réglages de findarr");
}

/// L'interface (page + scripts), montée sous /rangement/ : fichiers statiques, sans donnée ; les données passent par /api/rangement (propriétaire seulement).
pub fn static_router() -> Router {
    use axum::http::header::CONTENT_TYPE;
    let js = |s: &'static str| get(move || async move { ([(CONTENT_TYPE, "text/javascript; charset=utf-8")], s) });
    Router::new()
        .route("/", get(|| async { ([(header::CACHE_CONTROL, "no-cache")], axum::response::Html(include_str!("web/index.html"))) }))
        .route("/app.js", js(include_str!("web/app.js")))
        .route("/embed.js", js(include_str!("web/embed.js")))
        .route("/phrases.js", get(|| async { ([(CONTENT_TYPE, "text/javascript; charset=utf-8")], crate::rangement::lang::script()) }))
        .route("/i18n.js", js(include_str!("web/i18n.js")))
        .route("/style.css", get(|| async { ([(CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("web/style.css")) }))
        .route("/tmdb-logo.svg", get(|| async { ([(CONTENT_TYPE, "image/svg+xml"), (header::CACHE_CONTROL, "public, max-age=86400")], include_str!("web/tmdb-logo.svg")) }))
}
