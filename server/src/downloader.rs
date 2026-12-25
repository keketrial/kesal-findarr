//! Client de téléchargement au choix : qBittorrent, Transmission, Deluge, ou un simple dossier surveillé (le .torrent y est déposé :
//! tout client capable de surveiller un dossier le prend, y compris rTorrent, Synology Download Station, aria2…).
//! Les adresses, identifiants, dossier et catégorie sont les mêmes champs pour tous les clients (clés `qbittorrent.*` de la
//! configuration, gardées pour que les installations existantes continuent de marcher) ; le choix est la clé `downloader`.
use crate::http::{client, is_unreachable, send, send_any, AppError, Res};
use crate::i18n::{t, tf};
use crate::qbit::{Added, Qbit};
use crate::util::*;
use base64::Engine;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Qbittorrent,
    Transmission,
    Deluge,
    Folder,
}

impl Kind {
    /// Inconnu ou vide : qBittorrent (les installations d'avant le choix du client).
    pub fn parse(s: &str) -> Kind {
        match s.trim().to_lowercase().as_str() {
            "transmission" => Kind::Transmission,
            "deluge" => Kind::Deluge,
            "folder" | "watch" | "dossier" => Kind::Folder,
            _ => Kind::Qbittorrent,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Kind::Qbittorrent => "qbittorrent",
            Kind::Transmission => "transmission",
            Kind::Deluge => "deluge",
            Kind::Folder => "folder",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Kind::Qbittorrent => "qBittorrent",
            Kind::Transmission => "Transmission",
            Kind::Deluge => "Deluge",
            Kind::Folder => "Dossier surveillé",
        }
    }
}

/// Réglages du client choisi.
#[derive(Debug, Clone)]
pub struct Conf {
    pub kind: Kind,
    pub url: String,
    pub user: String,
    pub pass: String,
    pub savepath: String,
    pub category: String,
    /// Dossier surveillé (client « Dossier »).
    pub folder: String,
}

impl Conf {
    pub fn configured(&self) -> bool {
        if self.kind == Kind::Folder { !self.folder.trim().is_empty() } else { !self.url.trim().is_empty() }
    }
}

pub struct Downloader {
    pub qbit: Qbit,
    trans: Mutex<String>, // identifiant de session Transmission
    deluge: Mutex<Option<String>>, // cookie de session Deluge
}

/// Le Rangement et le serveur partagent le même client (même session ouverte) : une seule connexion par client.
pub static SHARED: std::sync::LazyLock<Downloader> = std::sync::LazyLock::new(Downloader::new);

fn unreachable(name: &str, url: &str, e: &AppError) -> AppError {
    if is_unreachable(e) {
        return AppError::new(tf("{name} injoignable ({url}) : vérifiez l'adresse et que son interface web est activée.", &[("name", &name), ("url", &url)]));
    }
    e.clone()
}

fn not_set(name: &str) -> AppError {
    AppError::new(tf("{name} n'est pas configuré : renseignez son adresse dans ⚙️ Réglages.", &[("name", &name)]))
}

impl Downloader {
    pub fn new() -> Self {
        Downloader { qbit: Qbit::new(), trans: Mutex::new(String::new()), deluge: Mutex::new(None) }
    }

    pub async fn ping(&self, c: &Conf) -> Res<String> {
        match c.kind {
            Kind::Qbittorrent => self.qbit.ping(&c.url, &c.user, &c.pass).await.map(|v| tf("qBittorrent {version} connecté", &[("version", &v)])),
            Kind::Transmission => {
                let a = self.trans_rpc(c, "session-get", json!({"fields": ["version"]})).await?;
                Ok(tf("Transmission {version} connecté", &[("version", &a["version"].as_str().unwrap_or("").split(' ').next().unwrap_or(""))]))
            }
            Kind::Deluge => {
                self.deluge_login(c, true).await?;
                let v = self.deluge_call(c, "daemon.get_version", json!([])).await.ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
                Ok(tf("Deluge {version} connecté", &[("version", &v)]))
            }
            Kind::Folder => {
                let d = check_folder(&c.folder)?;
                Ok(tf("Dossier prêt : {path}", &[("path", &d.display())]))
            }
        }
    }

    /// `Added`, `Duplicate` ou `None` (fichier refusé).
    pub async fn add(&self, c: &Conf, buf: &[u8], filename: &str) -> Res<Option<Added>> {
        match c.kind {
            Kind::Qbittorrent => self.qbit.add_item(&c.url, &c.user, &c.pass, buf, filename, &c.savepath, &c.category).await,
            Kind::Transmission => {
                let mut args = json!({ "metainfo": base64::engine::general_purpose::STANDARD.encode(buf), "paused": false });
                if !c.savepath.trim().is_empty() {
                    args["download-dir"] = json!(c.savepath.trim());
                }
                if !c.category.trim().is_empty() {
                    args["labels"] = json!([c.category.trim()]);
                }
                let r = self.trans_rpc(c, "torrent-add", args).await?;
                Ok(if r.get("torrent-duplicate").map_or(false, |d| d.is_object()) { Some(Added::Duplicate) } else if r.get("torrent-added").map_or(false, |d| d.is_object()) { Some(Added::Added) } else { None })
            }
            Kind::Deluge => {
                let mut opts = json!({ "add_paused": false });
                if !c.savepath.trim().is_empty() {
                    opts["download_location"] = json!(c.savepath.trim());
                }
                let b64 = base64::engine::general_purpose::STANDARD.encode(buf);
                match self.deluge_call(c, "core.add_torrent_file", json!([filename, b64, opts])).await {
                    Ok(Value::String(hash)) if !hash.is_empty() => {
                        if !c.category.trim().is_empty() {
                            // Étiquette : nécessite le module « Label » de Deluge ; sans lui, on l'ignore. Deluge les veut en minuscules.
                            let label = c.category.trim().to_lowercase();
                            let _ = self.deluge_call(c, "label.add", json!([label])).await;
                            let _ = self.deluge_call(c, "label.set_torrent", json!([hash, label])).await;
                        }
                        Ok(Some(Added::Added))
                    }
                    // Deluge répond null sans dire pourquoi : c'est un doublon seulement si le torrent est vraiment dans Deluge.
                    Ok(_) => {
                        let Some(hash) = crate::qbit::info_hash(buf)? else { return Ok(None) };
                        let r = self.deluge_call(c, "core.get_torrents_status", json!([{"id": hash}, ["name"]])).await?;
                        Ok(if r.as_object().map_or(false, |o| !o.is_empty()) { Some(Added::Duplicate) } else { None })
                    }
                    Err(e) if e.msg.to_lowercase().contains("already") => Ok(Some(Added::Duplicate)),
                    Err(e) => Err(e),
                }
            }
            Kind::Folder => {
                let dir = check_folder(&c.folder)?;
                let name: String = filename.chars().map(|ch| if ch.is_alphanumeric() || matches!(ch, '.' | '-' | '_') { ch } else { '_' }).collect();
                let name = if name.to_lowercase().ends_with(".torrent") { name } else { format!("{name}.torrent") };
                let target = dir.join(&name);
                if target.exists() {
                    return Ok(Some(Added::Duplicate));
                }
                // Écrit sous un nom provisoire puis renomme : le client ne lit jamais un fichier à moitié écrit.
                let tmp = dir.join(format!(".{name}.tmp"));
                std::fs::write(&tmp, buf).map_err(|e| AppError::new(tf("Écriture impossible dans le dossier surveillé : {msg}", &[("msg", &e)])))?;
                std::fs::rename(&tmp, &target).map_err(|e| AppError::new(tf("Écriture impossible dans le dossier surveillé : {msg}", &[("msg", &e)])))?;
                Ok(Some(Added::Added))
            }
        }
    }

    /// Téléchargements en cours de la catégorie (et ceux finis depuis peu).
    /// `strict` (invités) : sans étiquette pour reconnaître nos téléchargements, on ne montre rien plutôt que tous les torrents du propriétaire.
    pub async fn active(&self, c: &Conf, strict: bool) -> Res<Vec<Value>> {
        match c.kind {
            Kind::Qbittorrent => self.qbit.active_items(&c.url, &c.user, &c.pass, &c.category).await,
            Kind::Transmission => {
                let a = self.trans_rpc(c, "torrent-get", json!({"fields": ["name", "hashString", "percentDone", "rateDownload", "totalSize", "eta", "doneDate", "labels"]})).await?;
                let cat = c.category.trim();
                let now = now_ms() as f64;
                let all = a["torrents"].as_array().cloned().unwrap_or_default();
                // Transmission 4 pose notre étiquette à l'ajout : on ne montre que celle de la catégorie. Une version sans étiquettes
                // (aucun torrent n'en porte, `labels` absent ou vide) ne permet pas de filtrer : on montre tout plutôt que rien.
                let has_labels = all.iter().any(|x| x["labels"].as_array().map_or(false, |l| !l.is_empty()));
                Ok(all
                    .iter()
                    .filter(|_| !(strict && !has_labels))
                    .filter(|x| cat.is_empty() || !has_labels || x["labels"].as_array().map_or(false, |l| l.iter().any(|v| v.as_str() == Some(cat))))
                    .filter(|x| js_num(&x["percentDone"]) < 1.0 || (js_num(&x["doneDate"]) > 0.0 && now - js_num(&x["doneDate"]) * 1000.0 < crate::qbit::finished_visible_ms() as f64))
                    .map(|x| {
                        let eta = js_num(&x["eta"]);
                        json!({ "name": x["name"], "hash": x["hashString"], "progress": x["percentDone"], "completed": js_num(&x["percentDone"]) >= 1.0,
                                "dlspeed": x["rateDownload"], "size": x["totalSize"], "eta": if eta < 0.0 { json!(8640000) } else { json!(eta) } })
                    })
                    .collect())
            }
            Kind::Deluge => {
                let keys = json!(["name", "progress", "download_payload_rate", "total_size", "eta", "completed_time", "label"]);
                let r = self.deluge_call(c, "core.get_torrents_status", json!([{}, keys])).await?;
                let cat = c.category.trim();
                let now = now_ms() as f64;
                let mut out = vec![];
                let all = r.as_object().cloned().unwrap_or_default();
                // Sans le module « Label » de Deluge, aucun torrent n'a d'étiquette : impossible de filtrer, on montre tout.
                let has_labels = all.values().any(|x| x["label"].as_str().map_or(false, |l| !l.is_empty()));
                if strict && !has_labels {
                    return Ok(vec![]);
                }
                // Deluge met les étiquettes en minuscules
                let cat_l = cat.to_lowercase();
                for (hash, x) in all {
                    let progress = js_num(&x["progress"]) / 100.0;
                    if !cat.is_empty() && has_labels && x["label"].as_str() != Some(cat_l.as_str()) {
                        continue;
                    }
                    if progress >= 1.0 && !(js_num(&x["completed_time"]) > 0.0 && now - js_num(&x["completed_time"]) * 1000.0 < crate::qbit::finished_visible_ms() as f64) {
                        continue;
                    }
                    let eta = js_num(&x["eta"]);
                    out.push(json!({ "name": x["name"], "hash": hash, "progress": progress, "completed": progress >= 1.0, "dlspeed": x["download_payload_rate"], "size": x["total_size"], "eta": if eta <= 0.0 { json!(8640000) } else { json!(eta) } }));
                }
                Ok(out)
            }
            Kind::Folder => Ok(vec![]),
        }
    }

    /// Dossier où le client enregistre quand on ne lui en impose pas (son réglage « dossier par défaut »), tel que LUI le voit.
    /// Sert à ne pas faire retaper ce dossier : laissé vide dans les réglages, c'est celui-ci qui est surveillé par le Rangement.
    pub async fn default_dir(&self, c: &Conf) -> Res<String> {
        let dir = match c.kind {
            Kind::Qbittorrent => self.qbit.default_save_path(&c.url, &c.user, &c.pass).await?,
            Kind::Transmission => self.trans_rpc(c, "session-get", json!({"fields": ["download-dir"]})).await?["download-dir"].as_str().unwrap_or("").to_string(),
            Kind::Deluge => {
                // Avec « Déplacer les téléchargements terminés vers » coché, les fichiers finis arrivent dans ce second dossier :
                // c'est lui qu'il faut surveiller, pas celui où Deluge télécharge.
                let v = self.deluge_call(c, "core.get_config_values", json!([["download_location", "move_completed", "move_completed_path"]])).await?;
                let moved = v["move_completed_path"].as_str().unwrap_or("").trim();
                if v["move_completed"] == json!(true) && !moved.is_empty() { moved.to_string() } else { v["download_location"].as_str().unwrap_or("").to_string() }
            }
            Kind::Folder => String::new(),
        };
        let dir = dir.trim();
        // seul un chemin absolu a un sens ici (Windows : « C:\… » n'est pas géré par le Rangement, on ne propose rien)
        Ok(if dir.starts_with('/') { if dir.len() > 1 { dir.trim_end_matches('/').to_string() } else { dir.to_string() } } else { String::new() })
    }

    /// État des torrents pour le Rangement : « terminé » quand le client le dit, au lieu de deviner avec un délai.
    /// Les états sont ramenés au vocabulaire de qBittorrent (`uploading`, `pausedUP`, `checking…`, `moving`, `error`…).
    pub async fn torrents(&self, c: &Conf) -> Result<Vec<crate::rangement::qbit::Torrent>, String> {
        use crate::rangement::qbit::Torrent;
        let join = |dir: &str, name: &str| format!("{}/{}", dir.trim_end_matches('/'), name);
        match c.kind {
            Kind::Qbittorrent => crate::rangement::qbit::fetch(&c.url, &c.user, &c.pass).await,
            Kind::Transmission => {
                let a = self.trans_rpc(c, "torrent-get", json!({"fields": ["hashString", "name", "downloadDir", "percentDone", "status", "error"]})).await.map_err(|e| e.msg)?;
                Ok(a["torrents"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|x| {
                        let progress = js_num(&x["percentDone"]);
                        let state = match (js_num(&x["status"]) as i64, js_num(&x["error"]) as i64) {
                            // 1 et 2 = avertissement / erreur de tracker : le fichier est bien là, seul 3 (erreur locale) est une vraie panne
                            (_, 3) if progress >= 1.0 => "error",
                            (1 | 2, _) => "checkingUP",
                            (5 | 6, _) => "uploading",
                            (0, _) if progress >= 1.0 => "pausedUP",
                            (3 | 4, _) => "downloading",
                            _ => "pausedDL",
                        };
                        Torrent { name: x["name"].as_str().unwrap_or("").into(), content_path: join(x["downloadDir"].as_str().unwrap_or(""), x["name"].as_str().unwrap_or("")), progress, state: state.into(), hash: x["hashString"].as_str().unwrap_or("").to_lowercase() }
                    })
                    .collect())
            }
            Kind::Deluge => {
                let r = self.deluge_call(c, "core.get_torrents_status", json!([{}, ["name", "save_path", "progress", "state"]])).await.map_err(|e| e.msg)?;
                Ok(r.as_object()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|(hash, x)| {
                        let progress = js_num(&x["progress"]) / 100.0;
                        let state = match (x["state"].as_str().unwrap_or(""), progress >= 1.0) {
                            ("Seeding", _) => "uploading",
                            ("Checking", _) => "checkingUP",
                            ("Moving", _) => "moving",
                            ("Error", _) => "error",
                            ("Paused", true) | ("Queued", true) => "pausedUP",
                            ("Downloading", _) => "downloading",
                            _ => "pausedDL",
                        };
                        Torrent { name: x["name"].as_str().unwrap_or("").into(), content_path: join(x["save_path"].as_str().unwrap_or(""), x["name"].as_str().unwrap_or("")), progress, state: state.into(), hash: hash.to_lowercase() }
                    })
                    .collect())
            }
            Kind::Folder => Ok(vec![]),
        }
    }

    // ---------------------------------------------------------------- Transmission (RPC JSON)

    async fn trans_rpc(&self, c: &Conf, method: &str, args: Value) -> Res<Value> {
        if c.url.trim().is_empty() {
            return Err(not_set("Transmission"));
        }
        let url = transmission_url(&c.url);
        for _ in 0..3 {
            let mut rb = client().post(&url).json(&json!({ "method": method, "arguments": args }));
            if !c.user.is_empty() {
                rb = rb.basic_auth(&c.user, Some(&c.pass));
            }
            let sid = self.trans.lock().unwrap().clone();
            if !sid.is_empty() {
                rb = rb.header("X-Transmission-Session-Id", sid);
            }
            let resp = send_any(rb, 20_000).await.map_err(|e| unreachable("Transmission", &c.url, &e))?;
            match resp.status {
                409 => match resp.header("x-transmission-session-id") {
                    Some(s) => *self.trans.lock().unwrap() = s, // première requête : Transmission donne son identifiant de session, on recommence
                    None => return Err(AppError::new(t("Transmission n'a pas donné d'identifiant de session (adresse RPC correcte ?)"))),
                },
                401 | 403 => return Err(AppError::new(t("Transmission refuse l'identifiant ou le mot de passe (⚙️ Réglages)."))),
                200 => {
                    let v = resp.json()?;
                    return if v["result"].as_str() == Some("success") { Ok(v["arguments"].clone()) } else { Err(AppError::new(tf("Erreur Transmission : {msg}", &[("msg", &v["result"].as_str().unwrap_or("?"))]))) };
                }
                s => return Err(AppError { msg: format!("Request failed with status code {s}"), status: Some(s), ..Default::default() }),
            }
        }
        Err(AppError::new(t("Transmission refuse la session (réessayez)")))
    }

    // ---------------------------------------------------------------- Deluge (interface web, JSON-RPC)

    async fn deluge_raw(&self, c: &Conf, method: &str, params: Value, with_cookie: bool) -> Res<(Value, Option<String>)> {
        let url = format!("{}/json", c.url.trim().trim_end_matches('/'));
        let mut rb = client().post(&url).json(&json!({ "method": method, "params": params, "id": 1 }));
        if with_cookie {
            if let Some(ck) = self.deluge.lock().unwrap().clone() {
                rb = rb.header("Cookie", ck);
            }
        }
        let resp = send(rb, 20_000).await.map_err(|e| unreachable("Deluge", &c.url, &e))?;
        let cookie = resp.headers.get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).map(|s| s.split(';').next().unwrap_or("").to_string()).find(|s| s.starts_with("_session_id"));
        let v = resp.json()?;
        if !v["error"].is_null() {
            return Err(AppError::new(v["error"]["message"].as_str().unwrap_or("erreur Deluge").to_string()));
        }
        Ok((v["result"].clone(), cookie))
    }

    /// Identification, puis connexion de l'interface web au démon Deluge (la première fois).
    async fn deluge_login(&self, c: &Conf, force: bool) -> Res<()> {
        if c.url.trim().is_empty() {
            return Err(not_set("Deluge"));
        }
        if !force && self.deluge.lock().unwrap().is_some() {
            return Ok(());
        }
        *self.deluge.lock().unwrap() = None;
        let (ok, cookie) = self.deluge_raw(c, "auth.login", json!([c.pass]), false).await?;
        if ok != json!(true) || cookie.is_none() {
            return Err(AppError::new(t("Deluge refuse le mot de passe (⚙️ Réglages).")));
        }
        *self.deluge.lock().unwrap() = cookie;
        let (connected, _) = self.deluge_raw(c, "web.connected", json!([]), true).await?;
        if connected != json!(true) {
            let (hosts, _) = self.deluge_raw(c, "web.get_hosts", json!([]), true).await?;
            let id = hosts.as_array().and_then(|h| h.first()).and_then(|h| h[0].as_str()).map(String::from).ok_or_else(|| AppError::new(t("Deluge : aucun démon connecté à l'interface web.")))?;
            self.deluge_raw(c, "web.connect", json!([id]), true).await?;
        }
        Ok(())
    }

    async fn deluge_call(&self, c: &Conf, method: &str, params: Value) -> Res<Value> {
        self.deluge_login(c, false).await?;
        match self.deluge_raw(c, method, params.clone(), true).await {
            Err(e) if e.msg.to_lowercase().contains("not authenticated") => {
                self.deluge_login(c, true).await?;
                self.deluge_raw(c, method, params, true).await.map(|r| r.0)
            }
            other => other.map(|r| r.0),
        }
    }
}

/// Adresse du RPC : « http://hôte:9091 » → « …/transmission/rpc ».
pub fn transmission_url(u: &str) -> String {
    let u = u.trim().trim_end_matches('/');
    // On ne regarde que le chemin : « http://transmission:9091 » contient « /transmission » (le nom de l'hôte) sans l'avoir dans son chemin.
    let Ok(parsed) = url::Url::parse(u) else { return format!("{u}/transmission/rpc") };
    let path = parsed.path().trim_end_matches('/');
    let origin = u.strip_suffix(parsed.path().trim_end_matches('/')).unwrap_or(u);
    if path.is_empty() {
        format!("{origin}/transmission/rpc")
    } else if path.ends_with("/rpc") {
        format!("{origin}{path}")
    } else {
        format!("{origin}{path}/rpc")
    }
}

fn check_folder(f: &str) -> Res<PathBuf> {
    let f = f.trim();
    if f.is_empty() {
        return Err(AppError::new(t("Dossier surveillé non renseigné (⚙️ Réglages).")));
    }
    let p = Path::new(f);
    if !p.is_dir() {
        return Err(AppError::new(tf("Dossier introuvable : {path} (avec Docker, il doit être monté dans le conteneur).", &[("path", &f)])));
    }
    let probe = p.join(".kesal-test-ecriture");
    std::fs::write(&probe, b"").map_err(|e| AppError::new(tf("Écriture impossible dans le dossier surveillé : {msg}", &[("msg", &e)])))?;
    let _ = std::fs::remove_file(&probe);
    Ok(p.to_path_buf())
}
