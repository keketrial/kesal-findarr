//! Client qBittorrent (API web v2).
use crate::http::{client, is_unreachable, send, AppError, Res};
use crate::i18n::{t, tf};
use crate::util::*;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::sync::Mutex;

const DEFAULT_CATEGORY: &str = "arr";

/// Durée (ms) pendant laquelle un téléchargement fini reste affiché (FINISHED_VISIBLE_MIN, 15 min par défaut).
pub fn finished_visible_ms() -> i64 {
    let min = std::env::var("FINISHED_VISIBLE_MIN").ok().and_then(|v| v.parse::<f64>().ok()).filter(|v| *v != 0.0).unwrap_or(15.0);
    (min * 60_000.0) as i64
}

pub struct Qbit {
    sid: Mutex<Option<String>>,
    finished_visible_ms: i64,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Added {
    Added,
    Duplicate,
}

impl Qbit {
    pub fn new() -> Self {
        let min = std::env::var("FINISHED_VISIBLE_MIN").ok().and_then(|v| v.parse::<f64>().ok()).filter(|v| *v != 0.0).unwrap_or(15.0);
        Qbit { sid: Mutex::new(None), finished_visible_ms: (min * 60_000.0) as i64 }
    }

    fn sid(&self) -> String {
        self.sid.lock().unwrap().clone().unwrap_or_default()
    }

    async fn login(&self, base: &str, user: &str, pass: &str) -> Res<bool> {
        let rb = client()
            .post(format!("{base}/api/v2/auth/login"))
            .header("Referer", base)
            .form(&[("username", user), ("password", pass)]);
        match send(rb, 10_000).await {
            Ok(resp) => {
                // Succès : « Ok. » (HTTP 200, anciennes versions) ou réponse vide (HTTP 204, versions récentes), avec un cookie de session.
                // Échec : « Fails. » en HTTP 200, sans cookie.
                let body = resp.text();
                let cookie = resp.headers.get_all("set-cookie").iter().next().and_then(|v| v.to_str().ok()).map(|c| c.split(';').next().unwrap_or("").to_string());
                if body.trim() != "Fails." {
                    if let Some(c) = cookie {
                        *self.sid.lock().unwrap() = Some(c);
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Err(e) => {
                if e.status == Some(401) {
                    return Err(AppError::new(t("qBittorrent refuse l'identifiant ou le mot de passe (⚙️ Réglages).")));
                }
                if is_unreachable(&e) {
                    return Err(AppError::new(tf("qBittorrent injoignable ({url}) : vérifiez l'adresse et que son interface web est activée.", &[("url", &base)])));
                }
                Err(AppError::new(tf("Erreur login qBittorrent : {msg}", &[("msg", &e.msg)])))
            }
        }
    }

    async fn ensure_login(&self, base: &str, user: &str, pass: &str, force: bool) -> Res<()> {
        if base.is_empty() {
            return Err(AppError::new(t("qBittorrent n'est pas configuré : renseignez son adresse dans ⚙️ Réglages.")));
        }
        if force {
            *self.sid.lock().unwrap() = None;
        }
        if self.sid.lock().unwrap().is_none() && !self.login(base, user, pass).await? {
            return Err(AppError::new(t("Login qBittorrent échoué (identifiants invalides ?)")));
        }
        Ok(())
    }

    /// Exécute une requête authentifiée ; si la session a expiré (403), se reconnecte et réessaie une fois.
    async fn authed<F, Fut>(&self, base: &str, user: &str, pass: &str, mut request: F) -> Res<crate::http::Resp>
    where
        F: FnMut(String) -> Fut,
        Fut: std::future::Future<Output = Res<crate::http::Resp>>,
    {
        self.ensure_login(base, user, pass, false).await?;
        match request(self.sid()).await {
            Err(e) if e.status == Some(403) => {
                self.ensure_login(base, user, pass, true).await?;
                request(self.sid()).await
            }
            other => other,
        }
    }

    /// Le torrent est-il déjà dans qBittorrent (quelle que soit sa catégorie) ?
    async fn is_present(&self, base: &str, user: &str, pass: &str, buf: &[u8]) -> Res<bool> {
        let Some(hash) = info_hash(buf)? else { return Ok(false) };
        let resp = self
            .authed(base, user, pass, |sid| {
                send(client().get(format!("{base}/api/v2/torrents/info")).query(&[("hashes", hash.as_str())]).header("Cookie", sid).header("Referer", base), 10_000)
            })
            .await?;
        Ok(resp.json().ok().and_then(|v| v.as_array().map(|a| !a.is_empty())).unwrap_or(false))
    }

    /// `Added`, `Duplicate` (déjà dans qBittorrent) ou `None` (fichier refusé).
    pub async fn add_item(&self, base: &str, user: &str, pass: &str, buf: &[u8], filename: &str, savepath: &str, category: &str) -> Res<Option<Added>> {
        let category = if category.is_empty() { DEFAULT_CATEGORY } else { category };
        let r = self
            .authed(base, user, pass, |sid| {
                // Le formulaire est reconstruit à chaque essai (un flux ne se relit pas).
                let part = reqwest::multipart::Part::bytes(buf.to_vec()).file_name(filename.to_string()).mime_str("application/x-bittorrent").unwrap();
                let form = reqwest::multipart::Form::new()
                    .part("torrents", part)
                    .text("savepath", savepath.to_string())
                    .text("category", category.to_string())
                    .text("paused", "false");
                send(client().post(format!("{base}/api/v2/torrents/add")).multipart(form).header("Cookie", sid).header("Referer", base), 30_000)
            })
            .await;
        match r {
            // qBittorrent répond "Fails." en 200 si le fichier est refusé.
            Ok(resp) => {
                if !resp.text().contains("Fails") {
                    return Ok(Some(Added::Added));
                }
                Ok(if self.is_present(base, user, pass, buf).await? { Some(Added::Duplicate) } else { None })
            }
            // qBittorrent récent répond 409 quand rien n'a été ajouté, le plus souvent parce qu'il l'a déjà.
            Err(e) if e.status == Some(409) => {
                if self.is_present(base, user, pass, buf).await.unwrap_or(false) {
                    return Ok(Some(Added::Duplicate));
                }
                Err(AppError::new(t("qBittorrent a refusé ce torrent (erreur 409)")))
            }
            Err(e) => Err(AppError::new(tf("Erreur ajout à qBittorrent : {msg}", &[("msg", &e.msg)]))),
        }
    }

    /// Un téléchargement terminé reste affiché un moment (pour voir qu'il est fini), puis disparaît de la liste.
    pub async fn active_items(&self, base: &str, user: &str, pass: &str, category: &str) -> Res<Vec<Value>> {
        let category = if category.is_empty() { DEFAULT_CATEGORY } else { category };
        let resp = self
            .authed(base, user, pass, |sid| send(client().get(format!("{base}/api/v2/torrents/info")).query(&[("category", category)]).header("Cookie", sid).header("Referer", base), 10_000))
            .await
            .map_err(|e| AppError::new(tf("Erreur état qBittorrent : {msg}", &[("msg", &e.msg)])))?;
        let now = now_ms();
        let list = resp.json().ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
        Ok(list
            .iter()
            .filter(|t| {
                let progress = js_num(&t["progress"]);
                progress < 1.0 || (js_num(&t["completion_on"]) > 0.0 && (now as f64 - js_num(&t["completion_on"]) * 1000.0) < self.finished_visible_ms as f64)
            })
            .map(|t| {
                json!({
                    "name": t["name"], "hash": t["hash"], "progress": t["progress"], "completed": js_num(&t["progress"]) >= 1.0,
                    "dlspeed": t["dlspeed"], "size": t["size"], "eta": t["eta"]
                })
            })
            .collect())
    }

    /// Dossier d'enregistrement par défaut de qBittorrent (Options → Téléchargements), tel que qBittorrent le voit.
    pub async fn default_save_path(&self, base: &str, user: &str, pass: &str) -> Res<String> {
        if base.is_empty() {
            return Err(AppError::new(t("qBittorrent n'est pas configuré : renseignez son adresse dans ⚙️ Réglages.")));
        }
        let r = self.authed(base, user, pass, |sid| send(client().get(format!("{base}/api/v2/app/defaultSavePath")).header("Cookie", sid).header("Referer", base), 10_000)).await?;
        Ok(r.text().trim().to_string())
    }

    /// Test de connexion : identifiants valides, puis version de qBittorrent.
    pub async fn ping(&self, base: &str, user: &str, pass: &str) -> Res<String> {
        if base.is_empty() {
            return Err(AppError::new(t("qBittorrent n'est pas configuré : renseignez son adresse dans ⚙️ Réglages.")));
        }
        *self.sid.lock().unwrap() = None; // on repart d'une session neuve : c'est bien les identifiants saisis qui sont testés
        self.ensure_login(base, user, pass, false).await?;
        let r = send(client().get(format!("{base}/api/v2/app/version")).header("Cookie", self.sid()).header("Referer", base), 10_000).await?;
        Ok(r.text().trim().to_string())
    }
}

/// Position juste après l'élément bencode qui commence en `i`.
fn end(buf: &[u8], i: usize, depth: u32) -> Option<usize> {
    if depth > 64 {
        return None; // un .torrent n'imbrique jamais autant : fichier hostile ou corrompu
    }
    let c = *buf.get(i)?;
    match c {
        b'i' => buf[i..].iter().position(|b| *b == b'e').map(|p| i + p + 1),
        b'l' | b'd' => {
            let mut j = i + 1;
            while j < buf.len() && buf[j] != b'e' {
                j = end(buf, j, depth + 1)?;
            }
            (j < buf.len()).then_some(j + 1)
        }
        _ => {
            let colon = i + buf[i..].iter().position(|b| *b == b':')?;
            let len: usize = std::str::from_utf8(&buf[i..colon]).ok()?.parse().ok()?;
            let next = colon.checked_add(1)?.checked_add(len)?;
            (next <= buf.len()).then_some(next)
        }
    }
}

/// Les paires (clé, valeur) d'un dictionnaire bencode, telles qu'écrites. `None` : illisible.
fn pairs(buf: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    let (mut i, mut out) = (1, Vec::new());
    while i < buf.len() && buf[i] != b'e' {
        let k = end(buf, i, 0)?;
        let v = end(buf, k, 0)?;
        out.push((&buf[i..k], &buf[k..v]));
        i = v;
    }
    Some(out)
}

fn info(buf: &[u8]) -> Res<Option<&[u8]>> {
    let all = pairs(buf).ok_or_else(|| AppError::new(t("fichier .torrent illisible")))?;
    Ok(all.into_iter().find(|(k, _)| *k == b"4:info").map(|(_, v)| v))
}

/// Empreinte (infohash) d'un .torrent : SHA-1 du dictionnaire « info », tel qu'écrit dans le fichier.
pub fn info_hash(buf: &[u8]) -> Res<Option<String>> {
    Ok(info(buf)?.map(|v| hex::encode(Sha1::digest(v))))
}

/// Nom du fichier ou du dossier que ce .torrent créera (deux écritures possibles).
pub fn torrent_names(buf: &[u8]) -> Vec<String> {
    let Some(all) = info(buf).ok().flatten().and_then(pairs) else { return vec![] };
    let mut out: Vec<String> = all
        .into_iter()
        .filter(|(k, _)| *k == b"4:name" || *k == b"10:name.utf-8")
        .filter_map(|(_, v)| v.iter().position(|b| *b == b':').and_then(|p| String::from_utf8(v[p + 1..].to_vec()).ok()))
        .filter(|n| !n.is_empty())
        .collect();
    out.dedup();
    out
}
