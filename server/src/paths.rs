//! Chemins de dossiers tels qu'on les saisit : « /medias/films » (Linux, Docker, Mac) ou « D:\Medias\Films », « \\nas\films » (Windows).
//! Le client de téléchargement peut tourner sur une autre machine que l'appli : les deux écritures existent donc partout.

/// « C:… »
fn drive(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// Chemin Windows (lettre de lecteur ou partage réseau).
pub fn windows(p: &str) -> bool {
    drive(p) || p.starts_with("\\\\")
}

pub fn absolute(p: &str) -> bool {
    p.starts_with('/') || p.starts_with("\\\\") || (drive(p) && matches!(p.as_bytes().get(2), None | Some(b'/') | Some(b'\\')))
}

/// Sans barre finale ; la racine (« / », « C:\ ») reste entière.
pub fn trim(p: &str) -> &str {
    if p.len() <= 1 || (drive(p) && p.len() <= 3) {
        return p;
    }
    let s = if windows(p) { p.trim_end_matches(['/', '\\']) } else { p.trim_end_matches('/') };
    if s.is_empty() {
        &p[..1]
    } else if drive(s) && s.len() == 2 {
        &p[..3]
    } else {
        s
    }
}

/// `p` moins le dossier `dir` qui le contient : « » si c'est le même, None s'il n'est pas dedans.
pub fn inside<'a>(p: &'a str, dir: &str) -> Option<&'a str> {
    let d = trim(dir);
    if d.is_empty() {
        return None;
    }
    let rest = p.strip_prefix(d)?;
    if rest.is_empty() || d.ends_with(['/', '\\']) {
        return Some(rest);
    }
    let sep = |c: char| c == '/' || (c == '\\' && windows(d));
    rest.starts_with(sep).then(|| rest.trim_start_matches(sep))
}

/// Dernier morceau d'un chemin.
pub fn last(p: &str) -> &str {
    let p = trim(p);
    if windows(p) { p.rsplit(['/', '\\']).next().unwrap_or("") } else { p.rsplit('/').next().unwrap_or("") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins_linux_et_windows() {
        for (p, t) in [("/", "/"), ("/a/", "/a"), ("//", "/"), ("C:\\", "C:\\"), ("C:\\\\", "C:\\"), ("C:", "C:"), ("D:\\Films\\", "D:\\Films"), ("D:/Films/", "D:/Films"), ("\\\\nas\\films\\", "\\\\nas\\films"), ("/a\\", "/a\\"), ("", "")] {
            assert_eq!(trim(p), t, "{p}");
        }
        for p in ["/a", "C:\\x", "c:/x", "\\\\nas\\x", "D:"] {
            assert!(absolute(p), "{p}");
        }
        for p in ["", "a/b", "C:x", "\\x"] {
            assert!(!absolute(p), "{p}");
        }
        assert_eq!(inside("/dl/a/b", "/dl/"), Some("a/b"));
        assert_eq!(inside("/dl", "/dl"), Some(""));
        assert_eq!(inside("/dl2/a", "/dl"), None);
        assert_eq!(inside("D:\\DL\\Film\\a.mkv", "D:\\DL"), Some("Film\\a.mkv"));
        assert_eq!(inside("D:/DL/Film", "D:/DL"), Some("Film"));
        assert_eq!(inside("D:\\Film", "D:\\"), Some("Film"));
        assert_eq!((last("/a/b/"), last("D:\\a\\b c"), last("/a/b\\c")), ("b", "b c", "b\\c"));
    }
}
