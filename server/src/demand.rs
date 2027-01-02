//! Demandes des invités : ce qui est demandé est-il disponible maintenant, et que faut-il prendre ?
//! On regarde d'abord ce qui est déjà sur le serveur de médias ou déjà parti au téléchargement, et seulement ensuite l'indexeur.
use crate::bundle;
use crate::http::Res;
use crate::release::*;
use crate::requests::Request;
use crate::state::AppState;
use crate::tmdb::{fold, release_date_in, Local, Season};
use crate::torznab::{Opts, Release};
use crate::util::*;
use crate::watch::{ready_label, BAD_MOVIE};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Un envoi plus ancien ne compte plus : s'il n'est toujours pas arrivé, c'est qu'il n'arrivera pas.
const SENT_MS: i64 = 14 * 24 * 3600 * 1000;

/// Saison → épisodes.
pub type Eps = BTreeMap<i64, BTreeSet<i64>>;

fn tags(e: &Eps) -> Vec<String> {
    e.iter().flat_map(|(s, l)| l.iter().map(move |n| format!("S{s}E{n}"))).collect()
}

/// « S01-S04 · S05 E1-E3 » : les saisons entières se regroupent, les épisodes ne sont détaillés que pour les autres.
fn label(e: &Eps, seasons: &[Season]) -> String {
    let whole = |n: i64| seasons.iter().any(|s| s.number == n && e.get(&n).is_some_and(|l| l.len() as i64 >= s.episodes));
    let mut out: Vec<String> = vec![];
    let mut it = e.keys().copied().peekable();
    while let Some(a) = it.next() {
        if !whole(a) {
            out.push(ready_label(&tags(&Eps::from([(a, e[&a].clone())]))));
            continue;
        }
        let mut z = a;
        while it.peek().is_some_and(|n| *n == z + 1 && whole(*n)) {
            z = it.next().unwrap_or(z);
        }
        out.push(if z > a { format!("S{a:02}-S{z:02}") } else { format!("S{a:02}") });
    }
    out.join(" · ")
}

/// Ce que la carte d'une demande doit savoir.
#[derive(Default)]
pub struct Found {
    /// here : déjà sur le serveur · sent : déjà parti au téléchargement · ready : une version comme on les veut est en ligne ·
    /// other : seulement d'autres versions · check : des résultats dont on n'est pas sûr · none : rien · noindexer : aucun indexeur réglé
    pub state: &'static str,
    pub items: Vec<Release>,
    /// Épisodes qu'apportent ces versions, et ceux déjà diffusés qu'on ne trouve pas (« S01-S02 · S03 E1 »).
    pub episodes: String,
    pub missing: String,
    /// Il restera quelque chose à prendre plus tard (épisodes à venir ou introuvables).
    pub more: bool,
    /// Bonne langue et bon codec, mais seulement en 720p ou moins.
    pub low: bool,
    /// Il n'existe que des copies filmées au cinéma.
    pub cam: bool,
    /// Prochaine sortie connue (« 2027-02-12 »), vide si elle est passée ou inconnue.
    pub date: String,
    pub original: String,
}

/// Épisodes apportés par une version, d'après son nom.
pub fn covers(name: &str, seasons: &[Season]) -> Vec<(i64, i64)> {
    let whole = |a: i64, z: i64| seasons.iter().filter(|s| s.number >= a && s.number <= z).flat_map(|s| (1..=s.aired).map(|e| (s.number, e))).collect();
    let n = |c: &regex::Captures, i: usize| c[i].parse::<i64>().unwrap_or(0);
    if let Some(c) = RE_SPAN.captures(name) {
        return whole(n(&c, 1), n(&c, 2));
    }
    if let Some(c) = RE_EP.captures(name) {
        return bundle::range(name).unwrap_or_else(|| vec![n(&c, 2)]).into_iter().map(|e| (n(&c, 1), e)).collect();
    }
    RE_SEASON_ONLY.captures(name).map(|c| whole(n(&c, 1), n(&c, 1))).unwrap_or_default()
}

/// Envois récents au client de téléchargement : (titre concerné quand on le connaît, « tv1399 » ; nom de la version).
fn sent(st: &AppState) -> Vec<(String, String)> {
    let since = iso_from_ms(now_ms() - SENT_MS);
    st.history.list().iter().filter(|h| h["t"].as_str().unwrap_or("") >= since.as_str()).map(|h| (js_str(&h["key"]), js_str(&h["name"]))).collect()
}

/// Parmi ces saisons, celles dont quelque chose est parti récemment au téléchargement.
pub fn sent_seasons(st: &AppState, key: &str, seasons: &[Season]) -> HashSet<i64> {
    sent(st).iter().filter(|(k, _)| k == key).flat_map(|(_, name)| covers(name, seasons)).map(|(s, _)| s).filter(|s| seasons.iter().any(|x| x.number == *s)).collect()
}

/// Quelque chose est-il parti récemment au téléchargement pour cette demande ?
pub fn under_way(st: &AppState, r: &Request) -> bool {
    sent(st).iter().any(|(k, _)| *k == r.key())
}

/// Ce qu'une demande de série attend, saison par saison.
pub struct Scope {
    /// Saisons demandées dont au moins un épisode est diffusé.
    pub seasons: Vec<Season>,
    /// Première saison demandée qui n'a pas commencé : (numéro, date).
    next: Option<(i64, String)>,
    have: Eps,
    pub sent: Eps,
}

impl Scope {
    /// Épisodes diffusés qui ne sont ni sur le serveur ni partis au téléchargement.
    fn left(&self, s: &Season) -> Vec<i64> {
        let in_ = |e: &Eps, n: i64| e.get(&s.number).is_some_and(|l| l.contains(&n));
        (1..=s.aired).filter(|n| !in_(&self.have, *n) && !in_(&self.sent, *n)).collect()
    }
    /// Plus rien à prendre pour l'instant, et ce qui manquait est en route.
    pub fn all_sent(&self) -> bool {
        !self.sent.is_empty() && self.seasons.iter().all(|s| self.left(s).is_empty())
    }
    /// Il reste des épisodes à venir dans une saison demandée.
    pub fn ongoing(&self) -> bool {
        self.seasons.iter().any(|s| s.aired < s.episodes)
    }
    /// Première saison que le téléchargement automatique doit suivre pour finir cette demande.
    pub fn since(&self) -> Option<i64> {
        self.seasons.iter().find(|s| s.aired < s.episodes || !self.left(s).is_empty()).map(|s| s.number).or(self.next.as_ref().map(|n| n.0))
    }
    pub fn sent_tags(&self) -> Vec<String> {
        tags(&self.sent)
    }
}

pub async fn scope(st: &AppState, r: &Request) -> Res<Scope> {
    let (key, titles) = (st.tmdb_key(), [r.title.clone()]);
    let (details, there) = futures::join!(st.tmdb.tv_details(&key, &r.tmdb_id), st.media_seasons(&titles, Some(&r.tmdb_id)));
    let (details, there) = (details?, there.unwrap_or_default());
    let mut all = details.seasons;
    all.retain(|s| r.seasons.is_empty() || r.seasons.contains(&s.number));
    all.sort_by_key(|s| s.number);
    let next = all.iter().find(|s| s.upcoming).map(|s| (s.number, s.air_date.clone()));
    all.retain(|s| !s.upcoming && s.aired > 0);
    let mut have = Eps::new();
    for s in &all {
        let n = there.seasons.get(&s.number).copied().unwrap_or(0);
        if n >= s.aired {
            have.insert(s.number, (1..=s.aired).collect());
        } else if n > 0 {
            have.insert(s.number, st.have_episodes(&titles, &r.tmdb_id, s.number, s.aired).await.into_iter().collect());
        }
    }
    let mut gone = Eps::new();
    for (_, name) in sent(st).iter().filter(|(k, _)| *k == r.key()) {
        for (s, e) in covers(name, &all).into_iter().filter(|(s, _)| all.iter().any(|x| x.number == *s)) {
            gone.entry(s).or_default().insert(e);
        }
    }
    Ok(Scope { seasons: all, next, have, sent: gone })
}

/// Le nom de cette version désigne-t-il vraiment ce film ? Sert quand l'indexeur ne connaît pas les numéros TMDB : il faut le titre
/// en tête et la bonne année (à un an près, les dates de sortie varient d'un pays à l'autre).
pub fn named(name: &str, titles: &[String], year: &str) -> bool {
    let hay = format!("{} ", fold(name));
    let Ok(year) = year.parse::<i64>() else { return false };
    titles.iter().map(|t| fold(t)).filter(|t| !t.is_empty()).any(|t| {
        let Some(rest) = hay.strip_prefix(&format!("{t} ")) else { return false };
        rest.split(' ').next().and_then(|w| w.parse::<i64>().ok()).is_some_and(|y| (y - year).abs() <= 1)
    })
}

fn hd(r: &Release) -> bool {
    has(&r.name, &RE_1080) || has(&r.name, &RE_4K)
}

/// Les versions comme on les veut : celles que le téléchargement automatique prendrait tout seul, et qui ont des sources.
fn wanted(st: &AppState, key: &str, list: &[Release]) -> Vec<Release> {
    let alive = alive_in(list);
    let live: Vec<Release> = list.iter().filter(|r| hd(r) && alive(r)).cloned().collect();
    st.watcher().accepts(key, &live)
}

pub async fn check(st: &AppState, r: &Request) -> Res<Found> {
    if r.kind == "tv" { series(st, r).await } else { movie(st, r).await }
}

async fn movie(st: &AppState, r: &Request) -> Res<Found> {
    let key = r.key();
    if st.arrived(std::slice::from_ref(r)).await == [true] {
        return Ok(Found { state: "here", ..Default::default() });
    }
    let gone = sent(st);
    if gone.iter().any(|(k, _)| *k == key) {
        return Ok(Found { state: "sent", ..Default::default() });
    }
    if st.no_indexer() {
        return Ok(Found { state: "noindexer", ..Default::default() });
    }
    // Titre d'origine et date de sortie : utiles, pas indispensables.
    let sheet = st.tmdb.movie_sheet(&st.tmdb_key(), &r.tmdb_id).await.unwrap_or(Value::Null);
    let original = js_str(&sheet["original_title"]);
    let date = match release_date_in(&sheet["release_dates"], &st.tmdb.region(), &today(), "9999-12-31") {
        Local::On(d) => d,
        Local::Outside => String::new(),
        Local::Unknown => js_str(&sheet["release_date"]),
    };
    let date = if date > today() { date } else { String::new() };
    let base = Found { state: "none", date, original: original.clone(), ..Default::default() };

    let titles = uniq([Some(r.title.clone()), Some(original)]);
    st.watcher().gently().await;
    let opts = Opts { tmdb_id: Some(r.tmdb_id.clone()), ..Default::default() };
    let (found, by_name) = st.releases_of(&titles, Some(&r.year), &opts).await?;
    if found.iter().any(|x| gone.iter().any(|(_, n)| *n == x.name)) {
        return Ok(Found { state: "sent", ..base });
    }
    let (sure, unsure): (Vec<Release>, Vec<Release>) = found.into_iter().partition(|x| !by_name || x.tmdbid == r.tmdb_id || named(&x.name, &titles, &r.year));
    let (cams, list): (Vec<Release>, Vec<Release>) = sure.into_iter().partition(|x| BAD_MOVIE.is_match(&x.name));
    if let Some(best) = pick(&wanted(st, &key, &list)) {
        return Ok(Found { state: "ready", items: vec![best], ..base });
    }
    if let Some(best) = pick(&list) {
        let low = !hd(&best) && !st.watcher().accepts(&key, std::slice::from_ref(&best)).is_empty();
        return Ok(Found { state: "other", items: vec![best], low, ..base });
    }
    if !unsure.is_empty() {
        return Ok(Found { state: "check", ..base });
    }
    Ok(Found { cam: !cams.is_empty(), ..base })
}

async fn series(st: &AppState, r: &Request) -> Res<Found> {
    let key = r.key();
    let mut sc = scope(st, r).await?;
    let nothing_left = |sc: &Scope| sc.seasons.iter().all(|s| sc.left(s).is_empty());
    let date = sc.next.as_ref().map(|n| n.1.clone()).filter(|d| *d > today()).unwrap_or_default();
    let base = Found { state: "none", more: sc.ongoing(), date, ..Default::default() };
    let settled = |sc: &Scope| Found { state: if !sc.sent.is_empty() { "sent" } else if !sc.have.is_empty() { "here" } else { "none" }, more: base.more, date: base.date.clone(), ..Default::default() };
    if nothing_left(&sc) {
        return Ok(settled(&sc));
    }
    if st.no_indexer() {
        return Ok(Found { state: "noindexer", ..base });
    }
    st.watcher().gently().await;
    let list: Vec<Release> = st.list_series(&r.tmdb_id).await?.into_iter().filter(|x| x.tmdbid.is_empty() || x.tmdbid == r.tmdb_id).collect();
    // Une version de cette liste déjà partie (depuis la fiche, avant que l'historique ne note le titre concerné).
    let names: HashSet<String> = sent(st).into_iter().map(|x| x.1).collect();
    for x in list.iter().filter(|x| names.contains(&x.name)) {
        for (s, e) in covers(&x.name, &sc.seasons) {
            sc.sent.entry(s).or_default().insert(e);
        }
    }
    if nothing_left(&sc) {
        return Ok(settled(&sc));
    }

    // Une intégrale (S01-S05) n'est proposée que si elle n'apporte rien d'autre que ce qui est demandé et manque en entier.
    let untouched = |n: i64| sc.seasons.iter().any(|s| s.number == n && sc.left(s).len() as i64 == s.aired);
    let span = |x: &Release| RE_SPAN.captures(&x.name).map(|c| (c[1].parse::<i64>().unwrap_or(0), c[2].parse::<i64>().unwrap_or(0)));
    let (list, too_big): (Vec<Release>, Vec<Release>) = list.into_iter().partition(|x| span(x).map_or(true, |(a, z)| a <= z && (a..=z).all(untouched)));
    let good = wanted(st, &key, &list);

    let mut plans: Vec<(i64, bundle::Plan, bool)> = vec![];
    for s in sc.seasons.iter().filter(|s| !sc.left(s).is_empty()) {
        let there: Vec<i64> = (1..=s.aired).filter(|e| !sc.left(s).contains(e)).collect();
        let plan = |l: &[Release]| bundle::season_plan(l, s.number, s.aired, s.episodes, &there);
        let (best, any) = (plan(&good), plan(&list));
        let as_wanted = !best.releases.is_empty() && best.missing.len() <= any.missing.len();
        plans.push((s.number, if as_wanted { best } else { any }, as_wanted));
    }
    let big: Vec<(i64, i64)> = plans.iter().filter(|p| p.1.kind == "integrale").filter_map(|p| p.1.releases.first().and_then(span)).collect();
    let (mut items, mut got, mut as_wanted): (Vec<Release>, Eps, bool) = (vec![], Eps::new(), true);
    for (n, p, ok) in plans {
        if p.kind != "integrale" && big.iter().any(|(a, z)| (*a..=*z).contains(&n)) {
            continue; // déjà dans l'intégrale retenue pour une autre saison
        }
        as_wanted &= ok || p.releases.is_empty();
        for x in p.releases {
            for (s, e) in covers(&x.name, &sc.seasons) {
                got.entry(s).or_default().insert(e);
            }
            if !items.iter().any(|i| i.id == x.id) {
                items.push(x);
            }
        }
    }
    let mut missing = Eps::new();
    for s in &sc.seasons {
        let l: BTreeSet<i64> = sc.left(s).into_iter().filter(|e| !got.get(&s.number).is_some_and(|g| g.contains(e))).collect();
        if !l.is_empty() {
            missing.insert(s.number, l);
        }
    }
    let more = base.more || !missing.is_empty();
    if items.is_empty() {
        return Ok(Found { state: if too_big.is_empty() { "none" } else { "check" }, more, ..base });
    }
    let low = !as_wanted && st.watcher().accepts(&key, &items).len() == items.len();
    Ok(Found { state: if as_wanted { "ready" } else { "other" }, items, episodes: label(&got, &sc.seasons), missing: label(&missing, &sc.seasons), more, low, ..base })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_nom_doit_designer_le_bon_film() {
        let t = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let eau = t(&["Changer l'Eau des Fleurs"]);
        assert!(named("Changer.l.Eau.des.Fleurs.2026.MULTi.1080p", &eau, "2026"));
        assert!(named("Changer l'eau des fleurs (2025) 1080p", &eau, "2026"), "un an d'écart : dates de sortie différentes selon les pays");
        assert!(!named("Changer.l.Eau.des.Fleurs.1080p", &eau, "2026"), "sans année, on ne sait pas");
        let mis = t(&["Les Misérables"]);
        assert!(!named("Les.Miserables.2012.1080p", &mis, "2026"));
        assert!(!named("Les.Miserables.Le.Concert.2026.1080p", &mis, "2026"), "un autre titre qui commence pareil");
        assert!(named("The.Count.2024.1080p", &t(&["Le Comte", "The Count"]), "2024"), "titre d'origine");
        assert!(!named("Film.2024.1080p", &t(&["Film"]), ""));
    }

    #[test]
    fn episodes_apportes_d_apres_le_nom() {
        let s = |n: i64, aired: i64| Season { number: n, name: Value::Null, episodes: aired, year: String::new(), air_date: String::new(), upcoming: false, aired };
        let l = [s(1, 2), s(2, 3)];
        assert_eq!(covers("X.S01.MULTi", &l), [(1, 1), (1, 2)]);
        assert_eq!(covers("X.S01-S02.MULTi", &l).len(), 5);
        assert_eq!(covers("X.S02E03.MULTi", &l), [(2, 3)]);
        assert_eq!(covers("X.S02E01-E03.MULTi", &l), [(2, 1), (2, 2), (2, 3)]);
        assert!(covers("Un.Film.2024", &l).is_empty());
    }
}
