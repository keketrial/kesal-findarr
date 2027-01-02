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

/// Les chaînes d'un source Rust, hors commentaires et hors tests ; `{x}` et `{}` deviennent {0}, {1}… comme dans les dictionnaires.
fn literals(src: &str) -> Vec<String> {
    let src = src.split("#[cfg(test)]\nmod").next().unwrap().split("#[cfg(all(test").next().unwrap();
    let c: Vec<char> = src.chars().collect();
    let (mut out, mut i) = (vec![], 0);
    while i < c.len() {
        match c[i] {
            '/' if c.get(i + 1) == Some(&'/') => while i < c.len() && c[i] != '\n' { i += 1 },
            '\'' if c.get(i + 1) == Some(&'\\') => { i += 3; while i < c.len() && c[i] != '\'' { i += 1 } i += 1 }
            '\'' if c.get(i + 2) == Some(&'\'') => i += 3,
            '"' => {
                let mut s = String::new();
                i += 1;
                while i < c.len() && c[i] != '"' {
                    if c[i] == '\\' {
                        i += 1;
                        match c[i] { 'n' => s.push('\n'), '\n' => { while c[i + 1].is_whitespace() { i += 1 } } x => s.push(x) }
                    } else {
                        s.push(c[i]);
                    }
                    i += 1;
                }
                i += 1;
                out.push(s);
            }
            _ => i += 1,
        }
    }
    let hole = Regex::new(r"\{[^{}\s]*\}").unwrap();
    out.into_iter().map(|s| { let mut n = 0; hole.replace_all(&s.replace("{{", "⟨").replace("}}", "⟩"), |_: &regex::Captures| { n += 1; format!("{{{}}}", n - 1) }).replace('⟨', "{").replace('⟩', "}") }).collect()
}

/// Morceaux de messages : la phrase complète est dans le dictionnaire (et vérifiée dans rangement/lang.rs).
const FRAGMENTS: [&str; 4] = ["{0} {1}{2}   ← déplacé depuis {3}/", ", et {0} épisode(s) manquant(s) ajouté(s)", "bibliothèque {0} : {1} (disque démonté ?)", "déjà présent (la nouvelle version"];

/// L'onglet Rangement : l'écran (tr`…`, tr("…"), data-tr) et les messages du moteur, qui n'appellent pas t() mais sont traduits à l'envoi.
#[test]
fn rangement_tous_les_textes_sont_traduits() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (en, es) = (read(&root.join("locales/rangement.en.json")), read(&root.join("locales/rangement.es.json")));
    assert_eq!(en.keys().collect::<Vec<_>>(), es.keys().collect::<Vec<_>>());
    let holes = |s: &str| { let mut v: Vec<String> = Regex::new(r"\{\d\}").unwrap().find_iter(s).map(|m| m.as_str().into()).collect(); v.sort(); v };
    for (k, v) in &en {
        assert_eq!(holes(v.as_str().unwrap()), holes(k), "anglais : « {k} »");
        assert_eq!(holes(es[k].as_str().unwrap()), holes(k), "espagnol : « {k} »");
    }
    let web = root.join("src/rangement/web");
    let page = ["app.js", "i18n.js", "index.html"].map(|f| std::fs::read_to_string(web.join(f)).unwrap()).join("\n");
    let simple = Regex::new(r#"\btr\("((?:[^"\\]|\\.)*)"\)|\bdata-tr="([^"]*)"|(?:: )"([^"]*[ éèàê][^"]*)""#).unwrap();
    let mut n = 0;
    for c in simple.captures_iter(&page) {
        let k = c.get(1).or(c.get(2)).or(c.get(3)).unwrap().as_str().replace("\\n", "\n").replace("\\\"", "\"");
        if k.contains('<') || k.starts_with(' ') && k.len() < 12 && !en.contains_key(&k) { continue }
        assert!(en.contains_key(&k), "écran : « {k} » n'est pas traduit");
        n += 1;
    }
    // gabarits : le texte entre accents graves, chaque ${…} (qui peut lui-même en contenir) devient {0}, {1}…
    let c: Vec<char> = page.chars().collect();
    for i in 2..c.len() {
        if c[i] != '`' || c[i - 1] != 'r' || c[i - 2] != 't' || c.get(i.wrapping_sub(3)).is_some_and(|x| x.is_alphanumeric()) {
            continue;
        }
        let (mut j, mut k, mut vals) = (i + 1, String::new(), 0);
        while c[j] != '`' {
            if c[j] == '$' && c[j + 1] == '{' {
                k += &format!("{{{vals}}}");
                vals += 1;
                let mut depth = 1;
                j += 2;
                while depth > 0 {
                    depth += match c[j] { '{' => 1, '}' => -1, _ => 0 };
                    j += 1;
                }
            } else {
                if c[j] == '\\' { j += 1; k.push(if c[j] == 'n' { '\n' } else { c[j] }) } else { k.push(c[j]) }
                j += 1;
            }
        }
        assert!(en.contains_key(&k), "écran : « {k} » n'est pas traduit");
        n += 1;
    }
    assert!(n > 250, "textes de l'écran trouvés : {n}");
    // Un message est une phrase en français : deux mots au moins, ou une lettre accentuée. Le reste (codes, clés, adresses) est ignoré.
    let exact: BTreeSet<String> = en.keys().cloned().collect();
    let french = Regex::new(r"(?i)[éèêàçùî«]|\b(le|la|les|un|une|des|du|de|pas|aucun|aucune|est|dans|sur|voir)\b").unwrap();
    let skip = Regex::new(r"^\[|^[a-z_./{}0-9 -]*$|^/|=|https?://|dictionnaire|^expression|illisible \(\{0\}\) : conservé|non enregistré|impossible : \{0\}$").unwrap();
    let mut missing = vec![];
    for f in ["api.rs", "plan.rs", "exec.rs", "naming.rs", "notify.rs", "qbit.rs", "regroup.rs", "replace.rs", "serveur.rs", "tmdb.rs", "config.rs"] {
        for l in literals(&std::fs::read_to_string(root.join("src/rangement").join(f)).unwrap()) {
            let l = l.trim();
            if l.contains(' ') && french.is_match(l) && !skip.is_match(l) && !exact.contains(l) && kesal_findarr::rangement::lang::phrase_in("en", l) == l {
                // début d'un message complété ensuite (« création de X : raison »)
                let whole = format!("{l} : x");
                if kesal_findarr::rangement::lang::phrase_in("en", &whole) != whole || FRAGMENTS.contains(&l) {
                    continue;
                }
                missing.push(format!("{f} : {l}"));
            }
        }
    }
    assert!(missing.is_empty(), "messages sans traduction :\n{}", missing.join("\n"));
}
