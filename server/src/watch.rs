//! Liste de suivi : les films / séries cochés dans le calendrier sont téléchargés tout seuls dès qu'ils sont
//! disponibles chez l'indexeur et pas encore sur Plex. Rien d'autre (pas de renommage, pas de rangement).
use crate::http::{AppError, Res};
use crate::i18n::{t, tf};
use crate::matching::Query;
use crate::qbit::Added;
use crate::release::*;
use crate::store::*;
use crate::tmdb::TvDetails;
use crate::torznab::{Feed, Release};
use crate::util::*;
use async_trait::async_trait;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

const EVERY_MIN: i64 = 15; // lecture du flux des derniers ajouts, en minutes (réglable)
const EVERY_MIN_FLOOR: i64 = 10; // jamais plus souvent : les indexeurs peuvent bloquer un compte trop insistant
const SAFETY_MS: i64 = 24 * 3600 * 1000; // même sans rien dans le flux, une vraie recherche par jour et par titre
const MAX_PER_RUN: i64 = 6; // plafond de téléchargements par passage (garde-fou)
const DAY_MS: i64 = 24 * 3600 * 1000;
const STUCK_MS: i64 = DAY_MS; // pas fini un jour après l'envoi : on le signale
const SENT_KEEP_MS: i64 = 60 * DAY_MS;
const LOW_QUALITY_WAIT_MS: i64 = 48 * 3600 * 1000; // pas de 1080p/4K ? on patiente 48 h avant d'accepter du 720p/SD

/// Copies filmées au cinéma ou de travail : jamais prises toutes seules.
pub static BAD_MOVIE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(cam|camrip|hdcam|ts|hdts|telesync|tc|hdtc|telecine|scr|screener|workprint)\b").unwrap());
static EP_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)E([0-9]{1,3})").unwrap());

fn re(p: &str) -> Regex {
    Regex::new(&format!("(?i){p}")).unwrap()
}

/// Version exigée avant de télécharger un titre suivi (réglable dans le calendrier). Rien d'autre n'est pris.
struct Pref {
    label: &'static str,
    test: fn(&str) -> bool,
}

static MULTI: LazyLock<Regex> = LazyLock::new(|| re(r"\bmulti\b"));
static VFF: LazyLock<Regex> = LazyLock::new(|| re(r"\b(vff|vf2|truefrench)\b"));
static VF_ANY: LazyLock<Regex> = LazyLock::new(|| re(r"\b(multi|vff|vf2|vfi|vfq|vof|truefrench|french)\b"));
static VOSTFR: LazyLock<Regex> = LazyLock::new(|| re(r"\b(vostfr|subfrench)\b"));
static H265: LazyLock<Regex> = LazyLock::new(|| re(r"[hx][ .]?265|hevc"));
static H265_AV1: LazyLock<Regex> = LazyLock::new(|| re(r"[hx][ .]?265|hevc|\bav1\b"));
static AV1: LazyLock<Regex> = LazyLock::new(|| re(r"\bav1\b"));

fn lang_pref(k: &str) -> Option<Pref> {
    Some(match k {
        "multivff" => Pref { label: "MULTI VFF", test: |n| MULTI.is_match(n) && VFF.is_match(n) }, // VF2 = VFF + VFQ
        "multi" => Pref { label: "MULTI", test: |n| MULTI.is_match(n) },
        "vf" => Pref { label: "en français", test: |n| VF_ANY.is_match(n) },
        "any" => Pref { label: "", test: |_| true },
        _ => return None,
    })
}

fn codec_pref(k: &str) -> Option<Pref> {
    Some(match k {
        "h265" => Pref { label: "H265", test: |n| H265.is_match(n) },
        "h265av1" => Pref { label: "AV1 ou H265", test: |n| H265_AV1.is_match(n) },
        "av1" => Pref { label: "AV1", test: |n| AV1.is_match(n) },
        "any" => Pref { label: "", test: |_| true },
        _ => return None,
    })
}

pub type It = Map<String, Value>;

fn b(it: &It, k: &str) -> bool {
    truthy(it.get(k))
}
fn n(it: &It, k: &str) -> i64 {
    it.get(k).map(js_num).filter(|v| !v.is_nan()).unwrap_or(0.0) as i64
}
fn st(it: &It, k: &str) -> String {
    it.get(k).map(js_str).unwrap_or_default()
}
fn key_of(it: &It) -> String {
    format!("{}{}", st(it, "type"), st(it, "id"))
}
fn since_season(it: &It) -> i64 {
    let v = n(it, "sinceSeason");
    if v == 0 { 1 } else { v }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}
fn grabbed_of(it: &It) -> Vec<String> {
    it.get("grabbed").map(strings).unwrap_or_default()
}
fn add_grabbed(it: &mut It, tags: &[String]) {
    let mut all = grabbed_of(it);
    let new: Vec<String> = tags.iter().filter(|t| !all.contains(t)).cloned().collect();
    if !new.is_empty() {
        all.extend(new);
        it.insert("grabbed".into(), json!(all));
    }
}

/// Mode Manuel (et pas de téléchargement demandé à l'instant) : on propose, on ne prend pas.
fn manual(it: &It) -> bool {
    st(it, "mode") == "manual" && !b(it, "go")
}

/// « S3E8 », « S3E9 » → « S03 E8, E9 » (ou « le film »).
pub fn ready_label(tags: &[String]) -> String {
    let mut seasons: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for tag in tags {
        if let Some((s, e)) = tag.strip_prefix('S').and_then(|r| r.split_once('E')) {
            seasons.entry(s.parse().unwrap_or(0)).or_default().push(e.parse().unwrap_or(0));
        }
    }
    if seasons.is_empty() {
        return String::new(); // un film : son titre suffit
    }
    // trois épisodes qui se suivent ou plus s'écrivent en une plage : « E1-E21 »
    let ranges = |l: &[i64]| {
        let mut l = l.to_vec();
        l.sort_unstable();
        l.dedup();
        let mut out: Vec<String> = Vec::new();
        let mut i = 0;
        while i < l.len() {
            let mut j = i;
            while j + 1 < l.len() && l[j + 1] == l[j] + 1 {
                j += 1;
            }
            if j - i >= 2 {
                out.push(format!("E{}-E{}", l[i], l[j]));
            } else {
                out.extend(l[i..=j].iter().map(|e| format!("E{e}")));
            }
            i = j + 1;
        }
        out.join(", ")
    };
    seasons.iter().map(|(s, l)| format!("S{} {}", pad2(&s.to_string()), ranges(l))).collect::<Vec<_>>().join(" · ")
}

fn ready_note(tags: &[String]) -> String {
    tf("🟢 Disponible : {name}", &[("name", &ready_label(tags))])
}

/// Tout ce dont le suivi a besoin du monde extérieur (indexeur, qBittorrent, serveur de médias, TMDB). Des doublures s'y substituent dans les tests.
#[async_trait]
pub trait Deps: Send + Sync {
    fn site(&self) -> String;
    async fn latest(&self, since: i64) -> Res<Feed>;
    async fn search_movie(&self, tmdb_id: &str, title: &str) -> Res<Vec<Release>>;
    async fn list_series(&self, tmdb_id: &str) -> Res<Vec<Release>>;
    async fn get_file(&self, id: &str) -> Res<Vec<u8>>;
    async fn qbit_add(&self, buf: &[u8], filename: &str) -> Res<Option<Added>>;
    async fn media_presence(&self, items: &[Value]) -> Res<Vec<Value>>;
    async fn media_check(&self, q: &Query) -> Res<Map<String, Value>>;
    async fn tv_details(&self, id: &str) -> Res<TvDetails>;
    fn history_add(&self, entry: Value);
    /// Titre en mode Manuel : une version qui convient est en ligne, au propriétaire de la prendre.
    fn available(&self, _title: &str, _what: &str) {}
    /// Le suivi automatique vient d'envoyer une version au client de téléchargement.
    fn grabbed(&self, _label: &str, _name: &str) {}
    /// Avancement (0 à 1) des torrents du client, par empreinte. None : client injoignable ou qui ne le dit pas.
    async fn progress(&self) -> Option<HashMap<String, f64>> {
        None
    }
    /// Une version envoyée par le suivi n'est toujours pas téléchargée un jour après.
    fn stuck(&self, _text: &str) {}
}

/// Le rythme demandé, ramené entre 10 minutes et une journée. Absent ou illisible : None.
fn every_min(v: &Value) -> Option<i64> {
    let n = js_num(v);
    (n > 0.0).then(|| (n as i64).clamp(EVERY_MIN_FLOOR, 24 * 60))
}

struct WState {
    enabled: bool,
    items: Vec<It>,
    log: Vec<Value>,
    prefs: (String, String), // (lang, codec)
    /// Jours à attendre la version française avant d'accepter une VOSTFR (0 = jamais : on n'en prend pas).
    vostfr_days: i64,
    /// Jours à attendre un AV1 quand seul du H265 est sorti (0 = on prend le H265 tout de suite). Sans effet hors du choix « AV1 de préférence, sinon H265 ».
    av1_days: i64,
    /// Minutes entre deux lectures du flux des derniers ajouts.
    every_min: i64,
    rss: i64,
    /// Versions envoyées par le suivi, à surveiller jusqu'à la fin du téléchargement : { key, hash, label, name, at, warned }.
    sent: Vec<Value>,
}

/// Réponse de `vf_fallback` : quoi faire quand aucune version française n'est encore sortie.
enum Fb {
    /// Le délai est passé : ces VOSTFR conviennent maintenant.
    Use(Vec<Release>),
    /// Il y a une VOSTFR mais on attend encore la VF (jusqu'à cet instant en ms).
    Wait(i64),
    /// Rien à faire de plus (option coupée ou pas de VOSTFR) : l'attente habituelle.
    No,
}

/// Même si une vérification plante, le drapeau retombe : sinon le suivi resterait bloqué jusqu'au redémarrage.
struct Running<'a>(&'a AtomicBool);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub struct Watcher {
    file: PathBuf,
    state: Mutex<WState>,
    running: AtomicBool,
    last_run: Mutex<Option<String>>,
    deps: Arc<dyn Deps>,
    ask_pause: Duration,
    last_ask: tokio::sync::Mutex<i64>,
}

#[derive(Default)]
struct Asked {
    again: bool,
    retry_at: i64,
    aired: Option<i64>,
}

type SeriesIndex = (HashMap<i64, Vec<Release>>, HashMap<i64, BTreeMap<i64, Vec<Release>>>);

impl Watcher {
    pub fn new(file: PathBuf, deps: Arc<dyn Deps>) -> Arc<Self> {
        let raw = read_json(&file).unwrap_or(Value::Null);
        let items = raw["items"].as_array().map(|a| a.iter().filter_map(|i| i.as_object().cloned()).collect()).unwrap_or_default();
        let lang = raw["prefs"]["lang"].as_str().filter(|k| lang_pref(k).is_some()).unwrap_or("multivff").to_string();
        let codec = raw["prefs"]["codec"].as_str().filter(|k| codec_pref(k).is_some()).unwrap_or("h265").to_string();
        let state = WState {
            enabled: raw.get("enabled").map(|v| truthy(Some(v))).unwrap_or(true),
            items,
            log: raw["log"].as_array().cloned().unwrap_or_default(),
            prefs: (lang, codec),
            vostfr_days: (js_num(&raw["prefs"]["vostfrDays"]) as i64).clamp(0, 60),
            av1_days: (js_num(&raw["prefs"]["av1Days"]) as i64).clamp(0, 30),
            every_min: every_min(&raw["prefs"]["everyMin"]).unwrap_or(EVERY_MIN),
            rss: js_num(&raw["rss"]).max(0.0) as i64,
            sent: raw["sent"].as_array().cloned().unwrap_or_default(),
        };
        let pause = std::env::var("ASK_PAUSE_MS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(2000);
        Arc::new(Watcher { file, state: Mutex::new(state), running: AtomicBool::new(false), last_run: Mutex::new(None), deps, ask_pause: Duration::from_millis(pause), last_ask: tokio::sync::Mutex::new(0) })
    }

    fn save(&self) {
        let s = self.state.lock().unwrap();
        let v = json!({ "enabled": s.enabled, "items": s.items, "log": s.log, "prefs": { "lang": s.prefs.0, "codec": s.prefs.1, "vostfrDays": s.vostfr_days, "av1Days": s.av1_days, "everyMin": s.every_min }, "rss": s.rss, "sent": s.sent });
        drop(s);
        if let Err(e) = write_json(&self.file, &v, false) {
            eprintln!("watchlist : écriture impossible {e}");
        }
    }

    /// Langue et codec voulus pour ce titre : sa langue à lui, sinon le réglage général.
    fn prefs_of(&self, it: &It) -> (String, String) {
        let (l, c) = self.state.lock().unwrap().prefs.clone();
        let own = st(it, "lang");
        (if lang_pref(&own).is_some() { own } else { l }, c)
    }

    fn wanted(&self, it: &It, list: &[Release]) -> Vec<Release> {
        let (l, c) = self.prefs_of(it);
        let (lp, cp) = (lang_pref(&l).unwrap(), codec_pref(&c).unwrap());
        list.iter().filter(|r| (lp.test)(&r.name) && (cp.test)(&r.name)).cloned().collect()
    }

    fn item(&self, key: &str) -> It {
        self.state.lock().unwrap().items.iter().find(|i| key_of(i) == key).cloned().unwrap_or_default()
    }

    /// Parmi ces versions, celles qui ont la langue et le codec exigés pour ce titre (suivi ou non).
    pub fn accepts(&self, key: &str, list: &[Release]) -> Vec<Release> {
        self.wanted(&self.item(key), list)
    }

    /// Ce qui est exigé pour ce titre : « MULTI VFF AV1 ou H265 » (vide : tout convient).
    pub fn asks(&self, key: &str) -> String {
        self.wanted_label(&self.item(key))
    }

    fn wanted_label(&self, it: &It) -> String {
        let (l, c) = self.prefs_of(it);
        [lang_pref(&l).unwrap().label, codec_pref(&c).unwrap().label].iter().filter(|x| !x.is_empty()).map(|x| t(x)).collect::<Vec<_>>().join(" ")
    }

    /// Aucune version française ne convient (encore). Si l'option est activée (réglage « VOSTFR après N jours », coupée par défaut) et qu'une
    /// VOSTFR existe, on laisse N jours à la VF pour sortir (compté depuis la première fois où l'on voit autre chose), puis on prend la VOSTFR.
    /// `key` distingue ce qu'on suit (« film » ou « S01E02 »).
    fn vf_fallback(&self, it: &mut It, key: &str, all: &[Release]) -> Fb {
        let (lang, codec) = self.prefs_of(it);
        let days = self.state.lock().unwrap().vostfr_days;
        if days <= 0 || lang == "any" {
            return Fb::No;
        }
        let cp = codec_pref(&codec).unwrap();
        let vost: Vec<Release> = all.iter().filter(|r| VOSTFR.is_match(&r.name) && (cp.test)(&r.name)).cloned().collect();
        if vost.is_empty() {
            return Fb::No;
        }
        let mut since = it.get("vfSince").and_then(|v| v.as_object().cloned()).unwrap_or_default();
        if !truthy(since.get(key)) {
            since.insert(key.to_string(), json!(now_ms()));
        }
        let first = js_num(&since[key]) as i64;
        it.insert("vfSince".into(), Value::Object(since));
        let until = first + days * DAY_MS;
        if now_ms() >= until {
            Fb::Use(vost)
        } else {
            Fb::Wait(until)
        }
    }

    /// Choix « AV1 de préférence, sinon H265 » avec un délai : si les versions trouvées n'ont pas d'AV1, on laisse N jours à l'AV1 pour sortir
    /// (compté depuis la première fois où l'on voit du H265), puis on prend le H265. Renvoie l'instant (ms) jusqu'auquel on attend, ou None
    /// s'il faut télécharger maintenant (AV1 présent, délai écoulé, ou réglage non concerné). `key` : « film » ou « S01E02 ».
    fn av1_wait(&self, it: &mut It, key: &str, list: &[Release]) -> Option<i64> {
        let (codec, days) = { let s = self.state.lock().unwrap(); (s.prefs.1.clone(), s.av1_days) };
        if codec != "h265av1" || days <= 0 || list.is_empty() || list.iter().any(|r| AV1.is_match(&r.name)) {
            return None;
        }
        let mut since = it.get("av1Since").and_then(|v| v.as_object().cloned()).unwrap_or_default();
        if !truthy(since.get(key)) {
            since.insert(key.to_string(), json!(now_ms()));
        }
        let first = js_num(&since[key]) as i64;
        it.insert("av1Since".into(), Value::Object(since));
        let until = first + days * DAY_MS;
        (now_ms() < until).then_some(until)
    }

    /// Au moins 2 s entre deux demandes à l'indexeur (pas de rafale).
    pub async fn gently(&self) {
        let mut last = self.last_ask.lock().await;
        let wait = *last + self.ask_pause.as_millis() as i64 - now_ms();
        if wait > 0 {
            tokio::time::sleep(Duration::from_millis(wait as u64)).await;
        }
        *last = now_ms();
    }

    fn log(&self, text: String) {
        let mut s = self.state.lock().unwrap();
        s.log.insert(0, json!({ "t": iso_now(), "text": text }));
        s.log.truncate(60);
    }

    fn site(&self) -> String {
        self.deps.site()
    }

    // Le flux des derniers ajouts (une demande, quel que soit le nombre de titres) dit lesquels ont du nouveau.
    // Une recherche sur un titre n'est faite que dans ces cas :
    fn due(it: &It, aired: Option<i64>) -> bool {
        b(it, "hit") // vu dans le flux, réglage changé, échec…
            || !b(it, "asked") || now_ms() - n(it, "asked") > SAFETY_MS // jamais cherché, ou filet de sécurité
            || (b(it, "retryAt") && now_ms() >= n(it, "retryAt")) // fin de l'attente d'un 1080p
            || aired.map(|a| a > n(it, "airedSeen")).unwrap_or(false) // nouvel épisode diffusé
    }

    // Avant la date annoncée, on ne cherche que sur un signal : le flux, ou la toute première fois.
    fn signal(it: &It) -> bool {
        b(it, "hit") || !b(it, "asked") || (b(it, "retryAt") && now_ms() >= n(it, "retryAt"))
    }

    fn asked(it: &mut It, a: Asked) {
        it.insert("asked".into(), json!(now_ms()));
        it.insert("hit".into(), json!(a.again));
        it.insert("retryAt".into(), json!(a.retry_at));
        if let Some(aired) = a.aired {
            it.insert("airedSeen".into(), json!(aired));
        }
    }

    async fn read_feed(&self) {
        let waiting: Vec<String> = self.state.lock().unwrap().items.iter().filter(|i| !b(i, "done")).map(key_of).collect();
        // Le flux est lu tant qu'un titre est suivi, sorti ou non. Liste vide : aucune demande.
        if waiting.is_empty() {
            self.state.lock().unwrap().rss = now_ms() - 3600 * 1000;
            return;
        }
        self.gently().await;
        let since = {
            let r = self.state.lock().unwrap().rss;
            if r != 0 { r } else { now_ms() - 3600 * 1000 }
        };
        match self.deps.latest(since).await {
            Ok(feed) => {
                let mut s = self.state.lock().unwrap();
                // Trop d'ajouts depuis la dernière lecture (PC éteint…) : on cherche chaque titre.
                if !feed.complete {
                    for i in s.items.iter_mut().filter(|i| !b(i, "done")) {
                        i.insert("hit".into(), json!(true));
                    }
                }
                for r in &feed.items {
                    for i in s.items.iter_mut() {
                        if !b(i, "done") && st(i, "type") == r.kind && st(i, "id") == r.tmdbid {
                            i.insert("hit".into(), json!(true));
                        }
                    }
                    s.rss = s.rss.max(r.date);
                }
            }
            Err(e) => eprintln!("watch : flux illisible {}", e.msg),
        }
    }

    async fn grab(&self, key: &str, rel: &Release, label: &str) -> Res<()> {
        let buf = self.deps.get_file(&rel.id).await?;
        let ok = self.deps.qbit_add(&buf, &format!("release-{}.torrent", rel.id)).await?;
        let Some(ok) = ok else { return Err(AppError::new(t("Le client de téléchargement a refusé le fichier"))) };
        self.deps.history_add(json!({ "key": key, "name": rel.name, "size": rel.size, "source": "auto", "status": if ok == Added::Duplicate { "duplicate" } else { "added" }, "label": label }));
        if ok != Added::Duplicate {
            self.deps.grabbed(label, &rel.name);
        }
        if let Ok(Some(hash)) = crate::qbit::info_hash(&buf) {
            self.state.lock().unwrap().sent.push(json!({ "key": key, "hash": hash, "label": label, "name": rel.name, "at": now_ms() }));
        }
        self.log(if ok == Added::Duplicate { tf("ℹ️ {label} : déjà dans le client de téléchargement ({name})", &[("label", &label), ("name", &rel.name)]) } else { format!("📥 {label} : {}", rel.name) });
        Ok(())
    }

    /// Enregistre ce qui est proposé au propriétaire (mode Manuel) et le prévient une seule fois de chaque nouveauté.
    fn offer(&self, it: &mut It, ready: Vec<String>) {
        if ready.is_empty() {
            it.remove("ready");
            return;
        }
        let mut told: Vec<String> = it.get("told").and_then(|g| g.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let new: Vec<String> = ready.iter().filter(|r| !told.contains(r)).cloned().collect();
        if !new.is_empty() {
            let what = ready_label(&new);
            self.deps.available(&st(it, "title"), &what);
            self.log(format!("🟢 {} {what}", st(it, "title")));
            told.extend(new);
        }
        it.insert("told".into(), json!(told));
        it.insert("ready".into(), json!(ready));
    }

    fn early_note(&self, it: &It) -> String {
        tf("⏳ Sort le {date} · flux {site} surveillé", &[("date", &fr(&st(it, "date"))), ("site", &self.site())])
    }

    async fn check_movie(&self, it: &mut It, budget: i64) -> Res<i64> {
        it.insert("onIndexer".into(), json!(false));
        let date = st(it, "date");
        let early = !date.is_empty() && date > today();
        // (un film déjà proposé en Manuel garde sa note, et on regarde quand même s'il est arrivé autrement)
        if early && !Self::signal(it) && it.get("ready").is_none() {
            it.insert("note".into(), json!(self.early_note(it)));
            return Ok(0);
        }
        let pres = self.deps.media_presence(&[Value::Object(it.clone())]).await?;
        if pres.first().map(|p| truthy(p.get("present"))).unwrap_or(false) {
            it.insert("done".into(), json!(true));
            it.remove("ready");
            it.insert("note".into(), json!(t("✅ Déjà sur {srv}")));
            return Ok(0);
        }
        it.insert("onIndexer".into(), json!(true));
        if !Self::due(it, None) {
            return Ok(0); // rien de nouveau : la note précédente reste vraie
        }
        self.gently().await;
        let id = st(it, "id");
        let rels: Vec<Release> = self.deps.search_movie(&id, &st(it, "title")).await?.into_iter().filter(|r| (r.tmdbid.is_empty() || r.tmdbid == id) && !BAD_MOVIE.is_match(&r.name)).collect();
        Self::asked(it, Asked::default());
        it.remove("ready"); // recalculé à chaque vraie recherche
        if rels.is_empty() {
            it.insert("note".into(), json!(if early { self.early_note(it) } else { tf("🔎 Pas encore sur {site}", &[("site", &self.site())]) }));
            return Ok(0);
        }
        let mut good = self.wanted(it, &rels);
        if good.is_empty() {
            match self.vf_fallback(it, "film", &rels) {
                Fb::Use(v) => good = v,
                Fb::Wait(at) => {
                    it.insert("retryAt".into(), json!(at));
                    it.insert("note".into(), json!(tf("🔎 Seulement en VOSTFR : j'attends la version française jusqu'au {date}", &[("date", &fr(&crate::util::day_of(at)))])));
                    return Ok(0);
                }
                Fb::No => {
                    it.insert("note".into(), json!(tf("🔎 Sur {site}, mais pas encore en {want}", &[("site", &self.site()), ("want", &self.wanted_label(it))])));
                    return Ok(0);
                }
            }
        }
        if let Some(at) = self.av1_wait(it, "film", &good) {
            it.insert("retryAt".into(), json!(at));
            it.insert("note".into(), json!(tf("🔎 Seulement en H265 : j'attends l'AV1 jusqu'au {date}", &[("date", &fr(&crate::util::day_of(at)))])));
            return Ok(0);
        }
        let best = pick(&good).expect("liste non vide");
        if !has(&best.name, &RE_1080) && !has(&best.name, &RE_4K) {
            if !b(it, "lowSince") {
                it.insert("lowSince".into(), json!(now_ms()));
            }
            let low = n(it, "lowSince");
            if now_ms() - low < LOW_QUALITY_WAIT_MS {
                it.insert("retryAt".into(), json!(low + LOW_QUALITY_WAIT_MS));
                it.insert("note".into(), json!(t("🔎 Seulement en 720p/SD : j'attends un 1080p (48 h max)")));
                return Ok(0);
            }
        }
        if manual(it) {
            self.offer(it, vec!["film".into()]);
            it.insert("note".into(), json!(tf("🟢 Disponible : {name}", &[("name", &best.name)])));
            return Ok(0);
        }
        if budget < 1 {
            it.insert("hit".into(), json!(true));
            it.insert("note".into(), json!(t("⏳ File d'attente (plafond de téléchargements atteint)")));
            return Ok(0);
        }
        self.grab(&key_of(it), &best, &st(it, "title")).await?;
        it.insert("done".into(), json!(true));
        it.insert("sent".into(), json!(true));
        it.insert("note".into(), json!(tf("📥 Téléchargé : {name}", &[("name", &best.name)])));
        Ok(1)
    }

    /// Classement des releases d'une série par saison : packs / épisodes isolés (les « E01-E03 » sont ignorés).
    async fn index_series(&self, id: &str) -> Res<SeriesIndex> {
        self.gently().await;
        let rels = self.deps.list_series(id).await?;
        let mut packs: HashMap<i64, Vec<Release>> = HashMap::new();
        let mut eps: HashMap<i64, BTreeMap<i64, Vec<Release>>> = HashMap::new();
        for r in rels {
            let name = r.name.clone();
            if let Some(span) = RE_SPAN.captures(&name) {
                let (a, z): (i64, i64) = (span[1].parse().unwrap_or(0), span[2].parse().unwrap_or(0));
                for k in a..=z {
                    packs.entry(k).or_default().push(r.clone());
                }
                continue;
            }
            if let Some(ep) = RE_EP.captures(&name) {
                if RE_S_E_RANGE.is_match(&name) {
                    continue;
                }
                let (s, e): (i64, i64) = (ep[1].parse().unwrap_or(0), ep[2].parse().unwrap_or(0));
                eps.entry(s).or_default().entry(e).or_default().push(r);
                continue;
            }
            if let Some(se) = RE_SEASON_ONLY.captures(&name) {
                packs.entry(se[1].parse().unwrap_or(0)).or_default().push(r);
            }
        }
        Ok((packs, eps))
    }

    /// Une intégrale (S01-S05) ne sert à suivre une saison que si elle ne ramène rien d'autre : toutes ses saisons sont suivies
    /// (`since`), et aucune n'est déjà prise ni sur le serveur.
    #[allow(clippy::too_many_arguments)]
    async fn span_wanted(&self, details: &TvDetails, since: i64, current: i64, name: &str, grabbed: &[String], q: &Query) -> Res<bool> {
        let Some(c) = RE_SPAN.captures(name) else { return Ok(false) };
        let (a, z): (i64, i64) = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0));
        if a < since.max(1) {
            return Ok(false);
        }
        for k in details.seasons.iter().filter(|k| k.number >= a && k.number <= z && k.number != current) {
            let prefix = format!("S{}E", k.number);
            if grabbed.iter().any(|g| g.starts_with(&prefix)) {
                return Ok(false);
            }
            let q = Query { season: Some(k.number.to_string()), expected_episodes: Some(k.episodes.to_string()), ..q.clone() };
            if self.deps.media_check(&q).await?.get("haveEpisodes").and_then(|h| h.as_array()).is_some_and(|h| !h.is_empty()) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn check_tv(&self, it: &mut It, budget: i64) -> Res<i64> {
        let id = st(it, "id");
        let details = self.deps.tv_details(&id).await?;
        let mut found: Option<SeriesIndex> = None;
        let mut grabbed: Vec<String> = it.get("grabbed").and_then(|g| g.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let mut notes: Vec<String> = Vec::new();
        let (mut done, mut waiting, mut queued, mut retry_at) = (0i64, false, false, 0i64);
        let since = since_season(it);
        let aired: i64 = details.seasons.iter().filter(|s| s.number >= since && !s.upcoming).map(|s| s.aired).sum();
        let ask = Self::due(it, Some(aired));
        it.insert("onIndexer".into(), json!(false));
        let titles = uniq([Some(st(it, "title")), Some(st(it, "originalTitle"))]);
        let want = self.wanted_label(it);
        let offered: Vec<String> = it.get("ready").and_then(|g| g.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let mut ready: Vec<String> = Vec::new();
        let wait_note = |sn: i64, list: &[i64]| {
            tf("S{n} : attend {list}{want} sur {site}", &[("n", &pad2(&sn.to_string())), ("list", &list.iter().map(|e| format!("E{e}")).collect::<Vec<_>>().join(", ")), ("want", &if want.is_empty() { String::new() } else { tf(" en {x}", &[("x", &want)]) }), ("site", &self.site())])
        };
        for s in &details.seasons {
            if s.number < since {
                continue;
            }
            let mut out = if s.upcoming { 0 } else { s.aired }; // épisodes disponibles
            if Self::signal(it) && out < s.episodes {
                if found.is_none() {
                    found = Some(self.index_series(&id).await?);
                }
                let (packs, eps) = found.as_ref().unwrap();
                let flat: Vec<Release> = eps.get(&s.number).map(|m| m.values().flatten().cloned().collect()).unwrap_or_default();
                for r in self.wanted(it, &flat) {
                    if let Some(c) = EP_NUM.captures(&r.name) {
                        out = out.max(c[1].parse().unwrap_or(0));
                    }
                }
                if s.aired == 0 && !self.wanted(it, packs.get(&s.number).map(|v| v.as_slice()).unwrap_or(&[])).is_empty() {
                    out = s.episodes; // saison mise en ligne d'un coup
                }
            }
            if out < 1 {
                notes.push(tf("S{n} pas encore diffusée", &[("n", &pad2(&s.number.to_string()))]));
                waiting = true;
                continue;
            }
            let q = Query { titles: titles.clone(), tv: true, tmdb_id: Some(id.clone()), season: Some(s.number.to_string()), expected_episodes: Some(out.to_string()), ..Default::default() };
            let chk = self.deps.media_check(&q).await?;
            let have: Vec<i64> = chk.get("haveEpisodes").and_then(|h| h.as_array()).map(|a| a.iter().filter_map(as_i64).collect()).unwrap_or_default();
            let missing: Vec<i64> = (1..=out).filter(|e| !have.contains(e) && !grabbed.contains(&format!("S{}E{}", s.number, e))).collect();
            if out < s.episodes {
                waiting = true; // saison en cours : d'autres épisodes viendront
            }
            if missing.is_empty() {
                notes.push(tf("S{n} à jour ({a}/{b})", &[("n", &pad2(&s.number.to_string())), ("a", &out), ("b", &s.episodes)]));
                continue;
            }
            it.insert("onIndexer".into(), json!(true));
            if !ask && found.is_none() {
                // rien de nouveau à chercher : ce qui était proposé et manque toujours le reste
                let prefix = format!("S{}E", s.number);
                let kept: Vec<String> = offered.iter().filter(|o| o.strip_prefix(&prefix).and_then(|e| e.parse().ok()).is_some_and(|e| missing.contains(&e))).cloned().collect();
                if manual(it) && !kept.is_empty() {
                    ready.extend(kept);
                    waiting = true;
                    continue;
                }
                notes.push(wait_note(s.number, &missing));
                waiting = true;
                continue;
            }
            if found.is_none() {
                found = Some(self.index_series(&id).await?);
            }
            let (packs, eps) = found.as_ref().unwrap();
            // Saison terminée, rien dessus : un pack complet vaut mieux que N épisodes.
            let prefix = format!("S{}E", s.number);
            let nothing_yet = have.is_empty() && !grabbed.iter().any(|g| g.starts_with(&prefix));
            let mut good_packs = self.wanted(it, packs.get(&s.number).map(|v| v.as_slice()).unwrap_or(&[]));
            // Le pack de cette seule saison d'abord. Une intégrale (S01-S05) n'est prise que faute de mieux, et seulement si
            // toutes les saisons qu'elle contient sont suivies et encore entièrement manquantes.
            let (spans, singles): (Vec<Release>, Vec<Release>) = std::mem::take(&mut good_packs).into_iter().partition(|r| RE_SPAN.is_match(&r.name));
            good_packs = singles;
            if good_packs.is_empty() && nothing_yet && out >= s.episodes {
                for r in spans {
                    if self.span_wanted(&details, since, s.number, &r.name, &grabbed, &q).await? {
                        good_packs.push(r);
                    }
                }
            }
            if let Some(at) = self.av1_wait(it, &format!("S{}pack", s.number), &good_packs) {
                retry_at = if retry_at != 0 { retry_at.min(at) } else { at };
                good_packs.clear(); // pas de pack H265 pour l'instant : on regarde les épisodes
            }
            if nothing_yet && out >= s.episodes && !good_packs.is_empty() {
                let best = pick(&good_packs).unwrap();
                // en Manuel : proposé ; au-delà d'un clic, le pack reste proposé
                let full = budget - done < 1;
                if manual(it) || (full && st(it, "mode") == "manual") {
                    ready.extend((1..=s.episodes).map(|e| format!("S{}E{}", s.number, e)));
                    waiting = true;
                    continue;
                }
                if full {
                    notes.push(t("⏳ File d'attente (plafond de téléchargements atteint)"));
                    waiting = true;
                    queued = true;
                    continue;
                }
                self.grab(&key_of(it), &best, &format!("{} S{} (pack)", st(it, "title"), pad2(&s.number.to_string()))).await?;
                // une intégrale couvre aussi les saisons suivantes : sans les noter, elle serait renvoyée pour chacune
                let (a, z) = RE_SPAN.captures(&best.name).map(|c| (c[1].parse().unwrap_or(s.number), c[2].parse().unwrap_or(s.number))).unwrap_or((s.number, s.number));
                for k in details.seasons.iter().filter(|k| k.number == s.number || (k.number >= a && k.number <= z && !k.upcoming)) {
                    // une autre saison encore en cours : ses épisodes à venir ne sont pas dans l'intégrale
                    for e in 1..=(if k.number == s.number { k.episodes } else { k.aired }) {
                        grabbed.push(format!("S{}E{}", k.number, e));
                    }
                }
                it.insert("grabbed".into(), json!(grabbed)); // noté tout de suite : si la suite échoue (Plex, indexeur…), rien ne repart au prochain passage
                notes.push(tf("S{n} : pack téléchargé", &[("n", &pad2(&s.number.to_string()))]));
                done += 1;
                continue;
            }
            let (mut got, mut wait): (Vec<i64>, Vec<i64>) = (vec![], vec![]);
            let mut offer: Vec<String> = Vec::new();
            for e in &missing {
                let all = eps.get(&s.number).and_then(|m| m.get(e)).map(|v| v.as_slice()).unwrap_or(&[]);
                let mut list = self.wanted(it, all);
                if list.is_empty() {
                    match self.vf_fallback(it, &format!("S{}E{}", s.number, e), all) {
                        Fb::Use(v) => list = v,
                        Fb::Wait(at) => {
                            retry_at = if retry_at != 0 { retry_at.min(at) } else { at };
                            wait.push(*e);
                            continue;
                        }
                        Fb::No => {
                            wait.push(*e);
                            continue;
                        }
                    }
                }
                if let Some(at) = self.av1_wait(it, &format!("S{}E{}", s.number, e), &list) {
                    retry_at = if retry_at != 0 { retry_at.min(at) } else { at };
                    wait.push(*e);
                    continue;
                }
                if !manual(it) && budget - done < 1 {
                    if st(it, "mode") == "manual" {
                        offer.push(format!("S{}E{}", s.number, e)); // au-delà d'un clic : reste proposé
                        continue;
                    }
                    wait.push(*e);
                    queued = true;
                    continue;
                }
                let best = pick(&list).unwrap();
                if !has(&best.name, &RE_1080) && !has(&best.name, &RE_4K) {
                    // Même patience qu'un film, suivie par épisode.
                    let k = format!("S{}E{}", s.number, e);
                    let mut low = it.get("low").and_then(|l| l.as_object().cloned()).unwrap_or_default();
                    if !truthy(low.get(&k)) {
                        low.insert(k.clone(), json!(now_ms()));
                    }
                    let since_low = js_num(&low[&k]) as i64;
                    it.insert("low".into(), Value::Object(low));
                    if now_ms() - since_low < LOW_QUALITY_WAIT_MS {
                        let at = since_low + LOW_QUALITY_WAIT_MS;
                        retry_at = if retry_at != 0 { retry_at.min(at) } else { at };
                        wait.push(*e);
                        continue;
                    }
                }
                if manual(it) {
                    offer.push(format!("S{}E{}", s.number, e));
                    continue;
                }
                self.grab(&key_of(it), &best, &format!("{} S{}E{}", st(it, "title"), pad2(&s.number.to_string()), pad2(&e.to_string()))).await?;
                grabbed.push(format!("S{}E{}", s.number, e));
                it.insert("grabbed".into(), json!(grabbed)); // même raison
                got.push(*e);
                done += 1;
            }
            if !got.is_empty() {
                notes.push(tf("S{n} : {list} téléchargé(s)", &[("n", &pad2(&s.number.to_string())), ("list", &got.iter().map(|e| format!("E{e}")).collect::<Vec<_>>().join(", "))]));
            }
            if !offer.is_empty() {
                ready.append(&mut offer);
                waiting = true;
            }
            if !wait.is_empty() {
                notes.push(wait_note(s.number, &wait));
                waiting = true;
            }
        }
        it.insert("grabbed".into(), json!(grabbed));
        self.offer(it, ready);
        if found.is_some() {
            Self::asked(it, Asked { again: queued, retry_at, aired: Some(aired) });
        }
        it.insert("done".into(), json!(!waiting && done == 0 && !notes.is_empty()));
        if let Some(ready) = it.get("ready").and_then(|r| r.as_array()) {
            let tags: Vec<String> = ready.iter().filter_map(|x| x.as_str().map(String::from)).collect();
            notes.insert(0, ready_note(&tags));
        }
        it.insert("note".into(), json!(if notes.is_empty() { "⏳ En attente".to_string() } else { notes.join(" · ") }));
        Ok(done)
    }

    /// Un passage. `force` : « Vérifier maintenant » (vraie recherche pour chaque titre).
    pub async fn run_once(&self, force: bool) -> Value {
        if self.running.load(Ordering::SeqCst) {
            return json!({ "already": true });
        }
        if !self.state.lock().unwrap().enabled && !force {
            return json!({ "disabled": true });
        }
        if self.running.swap(true, Ordering::SeqCst) {
            return json!({ "already": true });
        }
        let _running = Running(&self.running);
        let mut total = 0i64;
        if force {
            for i in self.state.lock().unwrap().items.iter_mut() {
                i.insert("hit".into(), json!(true)); // « Vérifier maintenant » : vraie recherche
            }
        } else {
            self.read_feed().await;
        }
        let keys: Vec<String> = self.state.lock().unwrap().items.iter().map(key_of).collect();
        for key in keys {
            if total >= MAX_PER_RUN {
                break;
            }
            total += self.check_one(&key, MAX_PER_RUN - total, false).await;
        }
        self.check_sent().await;
        *self.last_run.lock().unwrap() = Some(iso_now());
        self.save();
        json!({ "downloaded": total })
    }

    /// Vérifie un titre et enregistre le résultat. `go` : le propriétaire a demandé le téléchargement d'un titre en mode Manuel.
    async fn check_one(&self, key: &str, budget: i64, go: bool) -> i64 {
        let Some(mut it) = self.state.lock().unwrap().items.iter().find(|i| key_of(i) == key).cloned() else { return 0 };
        let before = it.clone();
        if b(&it, "done") {
            return 0; // jamais de nouveau téléchargement pour un titre déjà récupéré
        }
        if go {
            it.insert("go".into(), json!(true));
            it.insert("hit".into(), json!(true));
        }
        let r = if st(&it, "type") == "tv" { self.check_tv(&mut it, budget).await } else { self.check_movie(&mut it, budget).await };
        it.remove("go");
        let got = match r {
            Ok(d) => d,
            Err(e) => {
                it.insert("note".into(), json!(format!("⚠️ {}", e.msg)));
                it.insert("hit".into(), json!(true)); // à refaire au prochain passage
                // ce qui est parti avant l'erreur n'est plus à proposer
                let gone = it.get("grabbed").and_then(|g| g.as_array()).cloned().unwrap_or_default();
                if let Some(ready) = it.get_mut("ready").and_then(|r| r.as_array_mut()) {
                    ready.retain(|x| !gone.contains(x));
                    if ready.is_empty() {
                        it.remove("ready");
                    }
                }
                0
            }
        };
        it.insert("checked".into(), json!(iso_now()));
        let mut s = self.state.lock().unwrap();
        if let Some(slot) = s.items.iter_mut().find(|i| key_of(i) == key) {
            // le mode, la langue et la première saison ont pu changer pendant la recherche : ils restent ceux choisis en dernier,
            // et le titre est cherché à nouveau au prochain passage
            let mut changed = false;
            for k in ["mode", "lang", "sinceSeason"] {
                changed |= slot.get(k) != before.get(k);
                match slot.get(k) {
                    Some(v) => it.insert(k.into(), v.clone()),
                    None => it.remove(k),
                };
            }
            if changed && st(&it, "type") == "tv" {
                it.insert("done".into(), json!(false));
            }
            // envoyé à la main pendant la recherche (voir `mark_sent`) : c'est noté aussi
            for k in ["sent", "done", "note"] {
                if b(slot, "sent") && !b(&before, "sent") {
                    it.insert(k.into(), slot[k].clone());
                }
            }
            add_grabbed(&mut it, &grabbed_of(slot));
            if changed || (b(slot, "hit") && !b(&before, "hit")) {
                it.insert("hit".into(), json!(true));
            }
            if !manual(&it) {
                it.remove("ready");
            }
            *slot = it;
        }
        got
    }

    /// Bouton « Télécharger » d'un titre en mode Manuel : prend tout ce qui est disponible. None : une vérification est déjà en cours.
    /// Le travail continue même si l'appli est fermée entre-temps : sinon on oublierait ce qui vient d'être envoyé.
    pub async fn fetch(self: &Arc<Self>, key: &str) -> Option<i64> {
        let (w, key) = (self.clone(), key.to_string());
        let task = tokio::spawn(async move {
            if w.running.swap(true, Ordering::SeqCst) {
                return None;
            }
            let _running = Running(&w.running);
            let got = w.check_one(&key, MAX_PER_RUN, true).await;
            w.save();
            Some(got)
        });
        task.await.unwrap_or(Some(0))
    }

    /// Une version choisie à la main vient de partir au téléchargement : si le titre est suivi, le suivi n'en prendra pas une deuxième.
    /// `tags` : les épisodes qu'elle apporte (série).
    pub fn mark_sent(&self, key: &str, name: &str, tags: &[String]) {
        {
            let mut s = self.state.lock().unwrap();
            let Some(it) = s.items.iter_mut().find(|i| key_of(i) == key && !b(i, "done")) else { return };
            if st(it, "type") == "tv" {
                add_grabbed(it, tags);
            } else {
                it.insert("done".into(), json!(true));
                it.insert("sent".into(), json!(true));
                it.remove("ready");
                it.insert("note".into(), json!(tf("📥 Téléchargé : {name}", &[("name", &name)])));
            }
        }
        self.save();
    }

    /// Ce que le suivi dit d'un titre (« 📥 Téléchargé… », « ⚠️ … »).
    pub fn note(&self, key: &str) -> String {
        self.state.lock().unwrap().items.iter().find(|i| key_of(i) == key).map(|i| st(i, "note")).unwrap_or_default()
    }

    /// Mode (« auto » ou « manual ») et langue (vide = réglage général) d'un titre suivi. Faux s'il n'est pas suivi.
    pub fn set_item(&self, key: &str, p: &Value) -> bool {
        {
            let mut s = self.state.lock().unwrap();
            let Some(it) = s.items.iter_mut().find(|i| key_of(i) == key) else { return false };
            let mut changed = false;
            if let Some(m) = p["mode"].as_str().filter(|m| matches!(*m, "auto" | "manual")) {
                changed |= (m == "manual") != manual(it);
                it.insert("mode".into(), json!(m));
                if m == "auto" {
                    it.remove("ready");
                }
            }
            if let Some(l) = p["lang"].as_str() {
                if l.is_empty() {
                    changed |= it.remove("lang").is_some();
                } else if lang_pref(l).is_some() {
                    changed |= st(it, "lang") != l;
                    it.insert("lang".into(), json!(l));
                }
            }
            if changed {
                // une série « à jour » reste terminée ; un titre qui attend est cherché à nouveau
                it.insert("hit".into(), json!(true));
                if st(it, "type") == "tv" {
                    it.insert("done".into(), json!(false));
                }
            }
        }
        self.save();
        true
    }

    /// Première saison suivie d'une série (None : elle n'est pas suivie).
    pub fn since(&self, key: &str) -> Option<i64> {
        self.state.lock().unwrap().items.iter().find(|i| key_of(i) == key).map(since_season)
    }

    /// Titres suivis en mode Auto : (série ?, numéro TMDB). Le Rangement les copie tout seul.
    pub fn automatic(&self) -> Vec<(bool, u64)> {
        let s = self.state.lock().unwrap();
        s.items.iter().filter(|i| !manual(i)).filter_map(|i| st(i, "id").parse().ok().map(|id| (st(i, "type") == "tv", id))).collect()
    }

    /// Ce que le suivi a envoyé est-il vraiment arrivé ? Un torrent sans source reste bloqué, alors que le titre est noté « téléchargé ».
    /// Un jour après l'envoi, on le dit une fois ; rien n'est relancé tout seul. Terminé ou retiré du client : on n'y pense plus.
    async fn check_sent(&self) {
        let now = now_ms();
        let at = |x: &Value| js_num(&x["at"]) as i64;
        {
            let mut s = self.state.lock().unwrap();
            s.sent.retain(|x| now - at(x) < SENT_KEEP_MS);
            if !s.sent.iter().any(|x| now - at(x) >= STUCK_MS) {
                return;
            }
        }
        let Some(progress) = self.deps.progress().await else { return };
        let mut texts = Vec::new();
        {
            let mut s = self.state.lock().unwrap();
            let WState { sent, items, .. } = &mut *s;
            sent.retain_mut(|x| {
                if now - at(x) < STUCK_MS {
                    return true;
                }
                let Some(p) = progress.get(&js_str(&x["hash"])).copied().filter(|p| *p < 1.0) else { return false };
                if !truthy(x.get("warned")) {
                    x["warned"] = json!(true);
                    let text = tf("⚠️ {label} : toujours pas téléchargé un jour après ({n} %). Essayez une autre version depuis sa fiche.", &[("label", &js_str(&x["label"])), ("n", &((p * 100.0).floor() as i64))]);
                    let key = js_str(&x["key"]);
                    if let Some(it) = items.iter_mut().find(|i| key_of(i) == key && b(i, "done")) {
                        it.insert("note".into(), json!(text));
                    }
                    texts.push(text);
                }
                true
            });
        }
        for text in texts {
            self.deps.stuck(&text);
            self.log(text);
        }
    }

    pub fn enabled(&self) -> bool {
        self.state.lock().unwrap().enabled
    }

    /// Assez de temps depuis le dernier passage, d'après le réglage ?
    pub fn pass_due(&self, since_last: Duration) -> bool {
        since_last.as_secs() as i64 >= self.state.lock().unwrap().every_min * 60
    }

    pub fn start(self: &Arc<Self>) {
        let w = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            loop {
                let started = std::time::Instant::now();
                w.run_once(false).await;
                // Relu toutes les 20 s : un nouveau réglage s'applique sans redémarrer.
                while !w.pass_due(started.elapsed()) {
                    tokio::time::sleep(Duration::from_secs(20)).await;
                }
            }
        });
    }

    pub fn list(&self) -> Value {
        let s = self.state.lock().unwrap();
        json!({ "enabled": s.enabled, "prefs": { "lang": s.prefs.0, "codec": s.prefs.1, "vostfrDays": s.vostfr_days, "av1Days": s.av1_days, "everyMin": s.every_min }, "lastRun": *self.last_run.lock().unwrap(), "running": self.running.load(Ordering::SeqCst), "items": s.items, "log": s.log })
    }

    pub fn items(&self) -> Vec<It> {
        self.state.lock().unwrap().items.clone()
    }

    pub fn set_enabled(&self, v: bool) {
        self.state.lock().unwrap().enabled = v;
        self.save();
    }

    pub fn set_prefs(&self, p: &Value) {
        {
            let mut s = self.state.lock().unwrap();
            if let Some(l) = p["lang"].as_str().filter(|k| lang_pref(k).is_some()) {
                s.prefs.0 = l.to_string();
            }
            if let Some(c) = p["codec"].as_str().filter(|k| codec_pref(k).is_some()) {
                s.prefs.1 = c.to_string();
            }
            if p.get("vostfrDays").is_some() {
                s.vostfr_days = (js_num(&p["vostfrDays"]) as i64).clamp(0, 60);
            }
            if p.get("av1Days").is_some() {
                s.av1_days = (js_num(&p["av1Days"]) as i64).clamp(0, 30);
            }
            if let Some(n) = every_min(&p["everyMin"]) {
                s.every_min = n;
            }
            if ["lang", "codec", "vostfrDays", "av1Days"].iter().any(|k| p.get(k).is_some()) {
                for i in s.items.iter_mut() {
                    i.insert("hit".into(), json!(true)); // une version déjà en ligne peut convenir désormais
                }
            }
        }
        self.save();
    }

    /// Suit un titre demandé par un invité. Déjà suivi : on ajoute seulement les saisons plus anciennes qu'il demande. Vrai si le titre vient d'être ajouté.
    /// `grabbed` : les épisodes déjà partis au téléchargement, à ne pas reprendre.
    pub async fn follow(&self, item: &Value) -> Res<bool> {
        let key = format!("{}{}", js_str(&item["type"]), js_str(&item["id"]));
        let season = js_num(&item["season"]);
        let known = {
            let mut s = self.state.lock().unwrap();
            let it = s.items.iter_mut().find(|i| key_of(i) == key);
            it.map(|it| {
                if season > 0.0 && (n(it, "sinceSeason") as f64) > season {
                    it.insert("sinceSeason".into(), json!(season as i64));
                    it.insert("done".into(), json!(false));
                    it.insert("hit".into(), json!(true));
                }
                add_grabbed(it, &strings(&item["grabbed"]));
            })
            .is_some()
        };
        if known {
            self.save();
            return Ok(false);
        }
        self.add(item).await?;
        Ok(true)
    }

    pub async fn add(&self, item: &Value) -> Res<()> {
        let key = format!("{}{}", js_str(&item["type"]), js_str(&item["id"]));
        if self.state.lock().unwrap().items.iter().any(|i| key_of(i) == key) {
            return Ok(());
        }
        let title = js_str(&item["title"]);
        let mut entry = Map::new();
        entry.insert("id".into(), item["id"].clone());
        entry.insert("type".into(), item["type"].clone());
        entry.insert("title".into(), item["title"].clone());
        entry.insert("originalTitle".into(), if truthy(item.get("originalTitle")) { item["originalTitle"].clone() } else { item["title"].clone() });
        entry.insert("year".into(), if truthy(item.get("year")) { item["year"].clone() } else { json!("") });
        entry.insert("date".into(), if truthy(item.get("date")) { item["date"].clone() } else { json!("") });
        entry.insert("poster".into(), if truthy(item.get("poster")) { item["poster"].clone() } else { Value::Null });
        entry.insert("added".into(), json!(iso_now()));
        entry.insert("note".into(), json!(t("⏳ Ajouté, première vérification dans quelques minutes")));
        entry.insert("done".into(), json!(false));
        entry.insert("grabbed".into(), json!(strings(&item["grabbed"])));
        if item["type"].as_str() == Some("tv") {
            // On ne suit que la saison la plus récente (ou à venir) : pas de rattrapage massif des anciennes saisons.
            let d = self.deps.tv_details(&js_str(&item["id"])).await?;
            let given = js_num(&item["season"]);
            let since = if given != 0.0 && !given.is_nan() { given as i64 } else { d.seasons.iter().map(|s| s.number).max().unwrap_or(1) };
            entry.insert("sinceSeason".into(), json!(since));
        }
        let since = entry.get("sinceSeason").map(|s| format!(" (saison {})", js_str(s))).unwrap_or_default();
        self.state.lock().unwrap().items.push(entry);
        self.log(format!("➕ Suivi : {title}{since}"));
        self.save();
        Ok(())
    }

    pub fn remove(&self, key: &str) {
        self.state.lock().unwrap().items.retain(|i| key_of(i) != key);
        self.save();
    }

    /// Une série « à jour » n'est plus vérifiée. Quand un nouvel épisode sort pour de bon (tag = « S2E1 »), on la
    /// réveille une seule fois : le prochain passage le cherche. Faux si elle n'était pas terminée ou déjà réveillée pour ce tag.
    pub fn wake(&self, key: &str, tag: &str) -> bool {
        {
            let mut s = self.state.lock().unwrap();
            let Some(it) = s.items.iter_mut().find(|i| key_of(i) == key) else { return false };
            if !b(it, "done") || st(it, "wokeFor") == tag {
                return false;
            }
            it.insert("done".into(), json!(false));
            it.insert("hit".into(), json!(true));
            it.insert("wokeFor".into(), json!(tag));
        }
        self.save();
        true
    }
}

fn fr(d: &str) -> String {
    if d.is_empty() { String::new() } else { d.split('-').rev().collect::<Vec<_>>().join("/") }
}
