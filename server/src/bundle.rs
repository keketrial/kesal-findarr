//! « Toute la saison » quand il n'existe pas de pack : la meilleure release pour chaque épisode,
//! et la liste de ceux qu'on ne trouve pas (la saison serait alors incomplète).
use crate::release::*;
use crate::torznab::Release;
use std::collections::{BTreeMap, HashSet};

pub fn range(name: &str) -> Option<Vec<i64>> {
    let m = RE_RANGE.captures(name)?;
    let (a, b): (i64, i64) = (m[1].parse().ok()?, m[2].parse().ok()?);
    (b > a && b - a < 30).then(|| (a..=b).collect())
}

pub struct Bundle {
    pub wanted: Vec<i64>,
    pub items: Vec<(Release, Vec<i64>)>,
    pub missing: Vec<i64>,
    pub upcoming: i64,
}

/// releases : celles de la saison, AVANT tout filtre de résolution (un épisode qui n'existe qu'en 720p n'est pas « manquant »).
pub fn season_bundle(releases: &[Release], aired: i64, total: i64, on_plex: &[i64]) -> Bundle {
    let mut singles: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    let mut ranges: Vec<(usize, Vec<i64>)> = Vec::new();
    for (i, r) in releases.iter().enumerate() {
        if let Some(eps) = range(&r.name) {
            ranges.push((i, eps));
            continue;
        }
        if let Some(m) = RE_S_E_NUM.captures(&r.name) {
            if let Ok(n) = m[1].parse::<i64>() {
                if n > 0 {
                    singles.entry(n).or_default().push(i);
                }
            }
        }
    }
    let last = singles.keys().copied().chain(ranges.iter().flat_map(|x| x.1.iter().copied())).chain([aired, 0]).max().unwrap_or(0);
    let wanted: Vec<i64> = (1..=last).filter(|e| !on_plex.contains(e)).collect();

    let pick_idx = |idxs: &[usize]| -> usize {
        let list: Vec<Release> = idxs.iter().map(|i| releases[*i].clone()).collect();
        let best = pick(&list).expect("liste non vide");
        // Le meilleur est l'une des releases de la liste (même identifiant, même nom).
        *idxs.iter().find(|i| releases[**i].id == best.id && releases[**i].name == best.name).unwrap_or(&idxs[0])
    };

    let mut chosen: Vec<(usize, Vec<i64>)> = Vec::new(); // release → épisodes qu'elle apporte
    let mut covered: HashSet<i64> = HashSet::new();
    fn take(chosen: &mut Vec<(usize, Vec<i64>)>, covered: &mut HashSet<i64>, r: usize, eps: Vec<i64>) {
        for e in &eps {
            covered.insert(*e);
        }
        match chosen.iter_mut().find(|c| c.0 == r) {
            Some(c) => c.1 = eps,
            None => chosen.push((r, eps)),
        }
    }
    // D'abord les fichiers « E01-E02 » pour les épisodes qui n'existent pas seuls, puis les épisodes un par un.
    for e in &wanted {
        if covered.contains(e) || singles.contains_key(e) {
            continue;
        }
        let list: Vec<&(usize, Vec<i64>)> = ranges.iter().filter(|x| x.1.contains(e)).collect();
        if list.is_empty() {
            continue;
        }
        let idxs: Vec<usize> = list.iter().map(|x| x.0).collect();
        let best = pick_idx(&idxs);
        let eps = list.iter().find(|x| x.0 == best).map(|x| x.1.clone()).unwrap_or_default();
        take(&mut chosen, &mut covered, best, eps);
    }
    for e in &wanted {
        if covered.contains(e) {
            continue;
        }
        if let Some(list) = singles.get(e) {
            let best = pick_idx(list);
            take(&mut chosen, &mut covered, best, vec![*e]);
        }
    }
    let mut items: Vec<(Release, Vec<i64>)> = chosen.iter().map(|(i, eps)| (releases[*i].clone(), eps.clone())).collect();
    items.sort_by_key(|x| x.1.first().copied().unwrap_or(0));
    let missing = wanted.iter().copied().filter(|e| !covered.contains(e)).collect();
    Bundle { wanted, items, missing, upcoming: (total - last).max(0) }
}

pub struct Plan {
    pub kind: &'static str,
    pub releases: Vec<Release>,
    pub missing: Vec<i64>,
    pub upcoming: i64,
}

/// Ce qu'il faut prendre pour UNE saison, à partir de toutes les releases de la série :
/// un pack, les épisodes un par un, ou à défaut une intégrale « S01-S03 ».
pub fn season_plan(releases: &[Release], season: i64, aired: i64, total: i64, on_plex: &[i64]) -> Plan {
    let mut own: Vec<Release> = Vec::new();
    let mut spans: Vec<Release> = Vec::new();
    let tag = regex::Regex::new(&format!(r"(?i)s{:02}(?:[^0-9]|$)", season)).unwrap();
    for r in releases {
        if let Some(sp) = RE_SPAN.captures(&r.name) {
            let (a, b): (i64, i64) = (sp[1].parse().unwrap_or(0), sp[2].parse().unwrap_or(0));
            if season >= a && season <= b {
                spans.push(r.clone());
            }
            continue;
        }
        if tag.is_match(&r.name) {
            own.push(r.clone());
        }
    }
    let b = season_bundle(&own, aired, total, on_plex);
    let packs: Vec<Release> = own.iter().filter(|r| !RE_S_E.is_match(&r.name)).cloned().collect();
    let pack = if packs.is_empty() { None } else { pick(&packs) };
    let span = if spans.is_empty() { None } else { pick(&spans) };
    let plan = |kind: &'static str, rels: Vec<Release>, missing: Vec<i64>| Plan { kind, releases: rels, missing, upcoming: b.upcoming };

    if aired > 0 && b.wanted.is_empty() {
        return plan("plex", vec![], vec![]);
    }
    let episodes: Vec<Release> = b.items.iter().map(|x| x.0.clone()).collect();
    let all_there = !episodes.is_empty() && b.missing.is_empty();
    // Les épisodes un par un évitent de retélécharger ce qui est sur Plex, et suivent une saison en cours.
    if all_there {
        let min_score = episodes.iter().map(|r| resolution_score(&r.name)).min().unwrap_or(0);
        if !on_plex.is_empty() || total > aired || pack.is_none() || min_score > resolution_score(&pack.as_ref().unwrap().name) {
            return plan("episodes", episodes, vec![]);
        }
    }
    if let Some(p) = pack {
        return plan("pack", vec![p], vec![]);
    }
    if let Some(sp) = span {
        if on_plex.is_empty() || episodes.is_empty() {
            return plan("integrale", vec![sp], vec![]);
        }
    }
    if !episodes.is_empty() {
        return plan("episodes", episodes, b.missing.clone());
    }
    plan("none", vec![], b.wanted.clone())
}
