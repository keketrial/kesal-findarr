//! Lecture / écriture des petits fichiers JSON de /data.
use serde_json::Value;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Contenu du fichier. Absent : None. Illisible ou abîmé : None aussi, mais une copie est gardée à côté (« .abime »), car la prochaine
/// écriture remplacera l'original.
pub fn read_json(path: &Path) -> Option<Value> {
    match check_json(path) {
        Ok(v) => v,
        Err(why) => {
            let aside = beside(path, "abime");
            let kept = !aside.exists() && std::fs::copy(path, &aside).is_ok();
            eprintln!("{} : {why}{}", path.display(), if kept { format!(" ; copie gardée dans {}", aside.display()) } else { String::new() });
            None
        }
    }
}

/// Comme `read_json`, mais dit pourquoi un fichier qui existe n'a pas pu être lu.
pub fn check_json(path: &Path) -> Result<Option<Value>, String> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| e.to_string()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{suffix}"));
    path.with_file_name(name)
}

/// Remplace un fichier. Sous Windows, un antivirus peut tenir l'ancien ouvert un instant : on réessaie avant d'abandonner.
fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut left = if cfg!(windows) { 10 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Err(e) if left > 0 && e.kind() == ErrorKind::PermissionDenied => {
                left -= 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            r => return r,
        }
    }
}

/// Écrit le JSON (compact, comme `JSON.stringify`). `private` : lisible par le propriétaire seulement (mots de passe, clés).
/// L'écriture se fait dans un fichier voisin qui remplace ensuite l'original d'un coup : une coupure de courant ou un disque plein
/// laisse toujours l'ancien contenu ou le nouveau, jamais un fichier vide.
pub fn write_json(path: &Path, v: &Value, private: bool) -> std::io::Result<()> {
    static N: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let data = serde_json::to_string(v)?;
    // un lien symbolique reste un lien : c'est le fichier visé qu'on remplace
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let tmp = beside(&target, &format!("tmp-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        opts.mode(if private { 0o600 } else { std::fs::metadata(&target).map(|m| m.permissions().mode() & 0o777).unwrap_or(0o644) });
    }
    let _ = private; // Windows : le dossier de données est déjà réservé à l'utilisateur
    let written = (|| {
        let mut f = opts.open(&tmp)?;
        f.write_all(data.as_bytes())?;
        f.sync_all()?;
        drop(f);
        replace(&tmp, &target)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        // Fichier monté seul dans le conteneur (« -v ./config.json:/data/config.json ») : il ne peut pas être remplacé, on écrit dedans.
        if e.kind() == ErrorKind::ResourceBusy || e.raw_os_error() == Some(18) {
            let mut f = opts.open(&target)?;
            f.write_all(data.as_bytes())?;
            return f.sync_all();
        }
        return Err(e);
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use serde_json::json;

    #[test]
    fn ecriture_d_un_coup_droits_et_lien_gardes() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.json");
        write_json(&f, &json!({ "n": 1 }), true).unwrap();
        write_json(&f, &json!({ "n": 2 }), true).unwrap();
        assert_eq!(read_json(&f), Some(json!({ "n": 2 })));
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1, "aucun fichier provisoire ne reste");
        let l = d.path().join("lien.json");
        std::os::unix::fs::symlink(&f, &l).unwrap();
        write_json(&l, &json!({ "n": 3 }), true).unwrap();
        assert!(std::fs::symlink_metadata(&l).unwrap().file_type().is_symlink());
        assert_eq!(read_json(&f), Some(json!({ "n": 3 })));
    }

    // Le dossier refuse les nouveaux fichiers (comme un disque plein) : l'écriture échoue, l'ancien contenu reste.
    #[test]
    fn une_ecriture_ratee_laisse_l_ancien_contenu() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.json");
        write_json(&f, &json!({ "n": 1 }), false).unwrap();
        // le fichier provisoire suivant ne peut pas être créé : sa place est prise par un dossier
        for i in 0..200 {
            std::fs::create_dir(beside(&f, &format!("tmp-{}-{i}", std::process::id()))).unwrap();
        }
        assert!(write_json(&f, &json!({ "n": 2 }), false).is_err());
        assert_eq!(read_json(&f), Some(json!({ "n": 1 })));
    }

    #[test]
    fn un_fichier_abime_est_mis_de_cote() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.json");
        assert_eq!(check_json(&f), Ok(None), "absent n'est pas abîmé");
        std::fs::write(&f, "{\"n\": 1").unwrap();
        assert!(check_json(&f).is_err());
        assert_eq!(read_json(&f), None);
        assert_eq!(std::fs::read_to_string(d.path().join("a.json.abime")).unwrap(), "{\"n\": 1");
    }
}
