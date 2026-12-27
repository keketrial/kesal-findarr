//! Lecture du nom d'une release (qualité, codec, langue) et choix de la meilleure.
use crate::torznab::Release;
use regex::Regex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::LazyLock;

macro_rules! re {
    ($name:ident, $pat:expr) => {
        pub static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}

re!(RE_1080, r"1080p");
re!(RE_4K, r"2160p|\b4k\b|\buhd\b");
re!(RE_AV1, r"\bav1\b");
re!(RE_H265, r"h\.?265|hevc|x265");
re!(RE_H264, r"h\.?264|\bavc\b|x264");
re!(RE_MULTI, r"\bmulti\b");
re!(RE_VOSTFR, r"vostfr");
re!(RE_VF, r"truefrench|\bvff\b|\bvfi\b|\bvfq\b|\bvf2\b|\bvof\b|\bfrench\b");

pub static RE_S_E: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)s[0-9]+e[0-9]+").unwrap());
pub static RE_S_E_RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)s[0-9]+e[0-9]+[-_.]?(?:e|-)[0-9]+").unwrap());
pub static RE_S_E_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)s[0-9]+e([0-9]+)").unwrap());
pub static RE_RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)s[0-9]+e([0-9]+)[-_.]?(?:e|-)([0-9]+)").unwrap());
pub static RE_SPAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bS([0-9]{1,2})\s?[-–_.]\s?S([0-9]{1,2})\b").unwrap());
pub static RE_EP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bS([0-9]{1,2})E([0-9]{1,3})").unwrap());
pub static RE_SEASON_ONLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bS([0-9]{1,2})(?:[^0-9]|$)").unwrap());
pub static RE_VOSTFR_I: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)vostfr").unwrap());

pub fn has(name: &str, re: &Regex) -> bool {
    re.is_match(&name.to_lowercase())
}

pub fn codec_rank(name: &str) -> i32 {
    if has(name, &RE_AV1) {
        3
    } else if has(name, &RE_H265) {
        2
    } else if has(name, &RE_H264) {
        1
    } else {
        0
    }
}

pub fn detect_quality(name: &str) -> &'static str {
    if has(name, &RE_1080) {
        "1080p"
    } else if has(name, &RE_4K) {
        "4K"
    } else {
        "SD/720p"
    }
}

pub fn detect_codec(name: &str) -> &'static str {
    match codec_rank(name) {
        3 => "AV1",
        2 => "H265",
        1 => "H264",
        _ => "?",
    }
}

pub fn detect_lang(name: &str) -> &'static str {
    if has(name, &RE_MULTI) {
        "MULTI"
    } else if has(name, &RE_VOSTFR) {
        "VOSTFR"
    } else if has(name, &RE_VF) {
        "VF"
    } else {
        ""
    }
}

/// Langue préférée des versions : 0 = français d'abord (par défaut), 1 = VOSTFR d'abord, 2 = peu importe.
static LANG_PREF: AtomicU8 = AtomicU8::new(0);

/// Règle depuis le réglage `releaseLang` : « fr » (ou vide), « vostfr » ou « any ».
pub fn set_lang_pref(v: &str) {
    LANG_PREF.store(
        match v.trim().to_lowercase().as_str() {
            "vostfr" => 1,
            "any" => 2,
            _ => 0,
        },
        Ordering::Relaxed,
    );
}

/// Rang de la langue d'une release (0 = à proposer en premier), selon la préférence.
/// Français d'abord : MULTI/VF, puis sans mention, puis VOSTFR seul.
/// VOSTFR d'abord : VOSTFR et MULTI (qui garde la VO), puis sans mention, puis VF seul.
/// Peu importe : toutes égales, seuls le codec et les sources comptent.
pub fn lang_rank(name: &str) -> i32 {
    let lang = detect_lang(name);
    match LANG_PREF.load(Ordering::Relaxed) {
        2 => 0,
        1 => match lang {
            "VOSTFR" | "MULTI" => 0,
            "VF" => 2,
            _ => 1,
        },
        _ => match lang {
            "MULTI" | "VF" => 0,
            "VOSTFR" => 2,
            _ => 1,
        },
    }
}

pub fn resolution_score(name: &str) -> i32 {
    if has(name, &RE_1080) {
        2
    } else if has(name, &RE_4K) {
        1
    } else {
        0
    }
}

pub fn format_duration(seconds: f64) -> String {
    let total_min = ((seconds / 60.0).round() as i64).max(1);
    let (h, m) = (total_min / 60, total_min % 60);
    if h > 0 {
        format!("{h}h {m}min")
    } else {
        format!("{m}min")
    }
}

/// Vrai pour les versions à préférer : celles qui ont au moins une source, s'il en existe dans la meilleure langue de la liste. Sinon (aucune
/// source nulle part, indexeur qui ne donne pas ce nombre, ou seulement dans une langue moins bonne), toutes se valent.
pub fn alive_in(list: &[Release]) -> impl Fn(&Release) -> bool {
    let best = list.iter().map(|r| lang_rank(&r.name)).min().unwrap_or(0);
    let any = list.iter().any(|r| r.seeders > 0.0 && lang_rank(&r.name) == best);
    move |r| !any || r.seeders > 0.0
}

/// Meilleure release selon vos règles : jamais une version sans source s'il en existe une vivante, puis 1080p (sinon 4K), puis la langue
/// (français avant VOSTFR), puis AV1 > H265 > H264, puis sources.
pub fn best_of(list: &[Release]) -> Option<Release> {
    let alive = alive_in(list);
    let mut r: Vec<&Release> = list.iter().filter(|x| alive(x)).collect();
    if r.iter().any(|x| has(&x.name, &RE_1080)) {
        r.retain(|x| has(&x.name, &RE_1080));
    } else if r.iter().any(|x| has(&x.name, &RE_4K)) {
        r.retain(|x| has(&x.name, &RE_4K));
    }
    r.sort_by(|a, b| lang_rank(&a.name).cmp(&lang_rank(&b.name)).then_with(|| codec_rank(&b.name).cmp(&codec_rank(&a.name))).then_with(|| b.seeders.partial_cmp(&a.seeders).unwrap_or(std::cmp::Ordering::Equal)));
    r.first().map(|x| (*x).clone())
}

/// Parmi des candidats : avec « français d'abord », jamais un VOSTFR seul si une autre version existe.
pub fn pick(list: &[Release]) -> Option<Release> {
    if LANG_PREF.load(Ordering::Relaxed) != 0 {
        return best_of(list); // best_of classe déjà par langue
    }
    let not_sub: Vec<Release> = list.iter().filter(|r| !RE_VOSTFR_I.is_match(&r.name)).cloned().collect();
    best_of(if not_sub.is_empty() { list } else { &not_sub })
}

#[cfg(test)]
mod tests_langue {
    use super::*;

    #[test]
    fn vof_et_vf2_sont_du_francais() {
        for n in ["Film.VOF.1080p.H265", "Film.VF2.1080p.H265"] {
            assert_eq!(detect_lang(n), "VF", "{n}");
        }
    }
}
