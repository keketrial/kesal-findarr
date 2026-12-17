//! Lecture / écriture des petits fichiers JSON de /data.
use serde_json::Value;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Écrit le JSON (compact, comme `JSON.stringify`). `private` : lisible par le propriétaire seulement (mots de passe, clés).
pub fn write_json(path: &Path, v: &Value, private: bool) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    if private {
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(serde_json::to_string(v)?.as_bytes())
}
