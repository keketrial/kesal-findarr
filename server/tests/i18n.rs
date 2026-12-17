use kesal_findarr::i18n::{self, t, tf};
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

fn read(p: &Path) -> serde_json::Map<String, Value> {
    serde_json::from_str::<Value>(&std::fs::read_to_string(p).unwrap()).unwrap().as_object().unwrap().clone()
}

/// Les textes passés à t("…") / tf("…", …) dans un source Rust.
fn keys_in(src: &str) -> BTreeSet<String> {
    let re = Regex::new(r#"\btf?\(\s*"((?:[^"\\\n]|\\.)*)""#).unwrap();
    re.captures_iter(src).map(|m| m[1].replace("\\\"", "\"").replace("\\\\", "\\").replace("\\n", "\n")).collect()
}

#[test]
fn serveur_traduction_parametres_et_repli_sur_le_francais() {
    i18n::set_lang("en");
    assert_eq!(t("Mot de passe incorrect."), "Wrong password.");
    assert_eq!(tf("Mot de passe trop court ({n} caractères minimum).", &[("n", &8)]), "Password too short (8 characters minimum).");
    assert_eq!(t("texte sans traduction"), "texte sans traduction");
    i18n::set_lang("es");
    assert_eq!(t("Mot de passe incorrect."), "Contraseña incorrecta.");
    i18n::set_lang("fr");
    assert_eq!(t("Mot de passe incorrect."), "Mot de passe incorrect.");
    assert_eq!(i18n::set_lang("de"), "fr", "langue inconnue ignorée");
}

#[test]
fn serveur_tous_les_textes_du_code_sont_traduits_en_anglais_et_en_espagnol() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let en = read(&root.join("locales/en.json"));
    let es = read(&root.join("locales/es.json"));
    assert_eq!(en.keys().collect::<Vec<_>>(), es.keys().collect::<Vec<_>>());
    let mut checked = 0;
    for f in std::fs::read_dir(root.join("src")).unwrap() {
        let f = f.unwrap().path();
        if f.extension().map(|e| e != "rs").unwrap_or(true) || f.file_name().unwrap() == "i18n.rs" {
            continue;
        }
        for k in keys_in(&std::fs::read_to_string(&f).unwrap()) {
            let name = f.file_name().unwrap().to_string_lossy();
            assert!(en.contains_key(&k), "{name} : « {k} » manque en anglais");
            assert!(es.contains_key(&k), "{name} : « {k} » manque en espagnol");
            checked += 1;
        }
    }
    assert!(checked > 100, "le scan doit trouver les textes du code ({checked})");
}

#[test]
fn interface_tous_les_textes_sont_traduits_et_les_parametres_conserves() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../frontend/src");
    if !dir.join("locales").exists() {
        return;
    }
    let en = read(&dir.join("locales/en.json"));
    let es = read(&dir.join("locales/es.json"));
    assert_eq!(en.keys().collect::<Vec<_>>(), es.keys().collect::<Vec<_>>());
    let re = Regex::new(r"\bt\(\s*(?:[^'`]*?\?\s*)?'((?:[^'\\\n]|\\.)*)'(?:\s*:\s*'((?:[^'\\\n]|\\.)*)')?").unwrap();
    for f in std::fs::read_dir(&dir).unwrap() {
        let f = f.unwrap().path();
        if f.extension().map(|e| e != "js").unwrap_or(true) || f.file_name().unwrap() == "i18n.js" {
            continue;
        }
        let src = std::fs::read_to_string(&f).unwrap();
        for m in re.captures_iter(&src) {
            for k in [m.get(1), m.get(2)].into_iter().flatten() {
                let k = k.as_str().replace("\\'", "'");
                let name = f.file_name().unwrap().to_string_lossy();
                assert!(en.contains_key(&k), "{name} : « {k} » manque en anglais");
                assert!(es.contains_key(&k), "{name} : « {k} » manque en espagnol");
            }
        }
    }
    let params = |s: &str| { let mut v: Vec<String> = Regex::new(r"\{\w+\}").unwrap().find_iter(s).map(|m| m.as_str().to_string()).collect(); v.sort(); v.join(",") };
    for (k, v) in &en {
        assert_eq!(params(v.as_str().unwrap()), params(k), "anglais : paramètres différents pour « {k} »");
        assert_eq!(params(es[k].as_str().unwrap()), params(k), "espagnol : paramètres différents pour « {k} »");
    }
}
