//! Onglet Demandes : l'appli dit elle-même si le titre demandé est disponible, et répond à la demande en un clic.
mod common;
use common::*;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Site {
    /// (nom, numéro TMDB ou vide, sources)
    items: Vec<(&'static str, &'static str, u32)>,
    /// Ne connaît pas les numéros TMDB : ne répond qu'aux recherches par le nom.
    by_name: bool,
    down: bool,
    asked: usize,
}

struct World {
    s: Server,
    owner: String,
    guest: String,
    site: Arc<Mutex<Site>>,
    lib: Arc<Mutex<Vec<(i64, i64)>>>, // épisodes par saison de la série 95396 sur Plex
    drop: tempfile::TempDir,
    _fakes: (Fake, Fake, Fake),
}

/// Série 95396 : S1 (4 épisodes) et S2 (3) finies, S3 en cours (2 diffusés sur 5), S4 annoncée. Film 603 : sort en 2999.
async fn world(items: &[(&'static str, &'static str, u32)]) -> World {
    std::env::set_var("ASK_PAUSE_MS", "0");
    let site = Arc::new(Mutex::new(Site { items: items.to_vec(), ..Default::default() }));
    let s2 = site.clone();
    let indexer = fake_fn(move |req| {
        let site = s2.clone();
        async move {
            if req.uri().path() == "/dl" {
                let n = query_of(&req)["n"].clone();
                return axum::response::IntoResponse::into_response(format!("d4:infod4:name{}:{n}ee", n.len()));
            }
            let mut s = site.lock().unwrap();
            s.asked += 1;
            if s.down {
                return status(500);
            }
            let by_id = query_of(&req).contains_key("tmdbid");
            let host = header_of(&req, "host");
            let items: String = s
                .items
                .iter()
                .filter(|_| !(by_id && s.by_name))
                .map(|(n, id, seeders)| format!(r#"<item><title>{n}</title><enclosure url="http://{host}/dl?n={n}" length="2147483648"/><torznab:attr name="category" value="2000"/><torznab:attr name="tmdbid" value="{id}"/><torznab:attr name="seeders" value="{seeders}"/></item>"#))
                .collect();
            axum::response::IntoResponse::into_response(format!(r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>{items}</channel></rss>"#))
        }
    })
    .await;
    let lib: Arc<Mutex<Vec<(i64, i64)>>> = Arc::default();
    let l2 = lib.clone();
    let plex = fake_fn(move |req| {
        let lib = l2.lock().unwrap().clone();
        async move {
            let mc = |m: Value| jres(json!({ "MediaContainer": m }));
            match req.uri().path() {
                "/library/sections" => mc(json!({ "Directory": [{ "key": "2", "type": "show" }] })),
                "/library/sections/2/all" => mc(json!({ "Metadata": if lib.is_empty() { json!([]) } else { json!([{ "ratingKey": "20", "title": "Severance", "year": 2022, "Guid": [{ "id": "tmdb://95396" }] }]) } })),
                "/library/metadata/20/children" => mc(json!({ "Metadata": lib.iter().map(|(s, n)| json!({ "index": s, "ratingKey": format!("s{s}"), "leafCount": n })).collect::<Vec<_>>() })),
                p if p.starts_with("/library/metadata/s") => {
                    let s: i64 = p.trim_start_matches("/library/metadata/s").trim_end_matches("/children").parse().unwrap();
                    let n = lib.iter().find(|x| x.0 == s).map_or(0, |x| x.1);
                    mc(json!({ "Metadata": (1..=n).map(|e| json!({ "index": e })).collect::<Vec<_>>() }))
                }
                _ => status(404),
            }
        }
    })
    .await;
    let tmdb = fake_fn(|req| async move {
        if req.uri().path().starts_with("/movie") {
            return jres(json!({ "id": 603, "original_title": "The Matrix", "release_date": "2026-01-01",
                "release_dates": { "results": [{ "iso_3166_1": "FR", "release_dates": [{ "type": 3, "release_date": "2999-02-12T00:00:00.000Z" }] }] } }));
        }
        jres(json!({ "id": 95396, "next_episode_to_air": { "season_number": 3, "episode_number": 3, "air_date": "2999-01-01" }, "seasons": [
            { "season_number": 1, "episode_count": 4, "air_date": "2022-01-01" }, { "season_number": 2, "episode_count": 3, "air_date": "2023-01-01" },
            { "season_number": 3, "episode_count": 5, "air_date": "2024-01-01" }, { "season_number": 4, "episode_count": 6, "air_date": "2999-06-01" }] }))
    })
    .await;
    let drop = tempfile::tempdir().unwrap();
    let config = json!({ "plex": { "url": plex.base, "token": "TOK" }, "mediaServer": "plex", "tmdb": { "key": "cle", "region": "FR" },
        "indexer": { "url": indexer.base, "key": "K", "name": "Site" }, "downloader": "folder", "downloadFolder": drop.path() });
    let s = start(Opts { config: Some(config), ..Default::default() }).await;
    s.state.tmdb.set_base(&tmdb.base);
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;
    s.post_as("/api/watch/prefs", json!({ "lang": "multivff", "codec": "h265" }), &owner).await;
    World { s, owner, guest, site, lib, drop, _fakes: (indexer, plex, tmdb) }
}

impl World {
    async fn ask(&self, kind: &str, seasons: Value) -> String {
        let (id, title, year) = if kind == "tv" { (95396, "Severance", "2022") } else { (603, "Matrix", "2026") };
        let r = self.s.post_as("/api/requests", json!({ "id": id, "type": kind, "title": title, "year": year, "seasons": seasons }), &self.guest).await;
        assert_eq!(r.status, 200);
        self.s.state.requests.list()[0].id.clone()
    }
    async fn check(&self, id: &str) -> Value {
        let r = self.s.get_as(&format!("/api/requests/{id}/check"), &self.owner).await;
        assert_eq!(r.status, 200, "{}", r.json);
        r.json
    }
    /// Ce que fait le bouton « Télécharger » : chaque version proposée, puis la réponse à la demande.
    async fn take(&self, id: &str, found: &Value) {
        let key = self.s.state.requests.get(id).unwrap();
        for x in found["items"].as_array().unwrap() {
            let r = self.s.post_as("/api/download", json!({ "releaseId": x["id"], "item": { "type": key.kind, "id": key.tmdb_id }, "request": id }), &self.owner).await;
            assert_eq!(r.status, 200, "{}", r.json);
        }
        self.set(id, if found["more"] == true { "follow" } else { "done" }).await;
    }
    async fn set(&self, id: &str, status: &str) {
        assert_eq!(self.s.post_as(&format!("/api/requests/{id}"), json!({ "status": status }), &self.owner).await.status, 200);
    }
    /// La vérification que la liste des demandes donne avec la première demande (null : rien de récent).
    async fn kept(&self) -> Value {
        self.s.get_as("/api/requests", &self.owner).await.json["items"][0]["check"].clone()
    }
    fn status(&self, id: &str) -> String {
        self.s.state.requests.get(id).unwrap().status
    }
    async fn wait_status(&self, id: &str, want: &str) -> bool {
        for _ in 0..60 {
            if self.status(id) == want {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        false
    }
    fn files(&self) -> usize {
        std::fs::read_dir(self.drop.path()).unwrap().count()
    }
    fn put(&self, items: &[(&'static str, &'static str, u32)]) {
        self.site.lock().unwrap().items = items.to_vec();
        self.s.state.cache.lock().unwrap().clear();
    }
}

fn names(v: &Value) -> Vec<String> {
    v["items"].as_array().unwrap().iter().map(|x| x["title"].as_str().unwrap().to_string()).collect()
}

const GOOD: (&str, &str, u32) = ("Matrix.2026.MULTi.VFF.1080p.WEB.H265-A", "603", 12);
const SUBS: (&str, &str, u32) = ("Matrix.2026.VOSTFR.1080p.WEB.H264-B", "603", 90);

#[tokio::test]
async fn film_disponible_telecharge_en_un_clic_et_la_demande_est_traitee() {
    let w = world(&[SUBS, GOOD]).await;
    let id = w.ask("movie", json!([])).await;
    let f = w.check(&id).await;
    assert_eq!((f["state"].as_str(), names(&f)), (Some("ready"), vec![GOOD.0.to_string()]), "la version voulue, pas celle qui a le plus de sources : {f}");
    assert_eq!(f["more"], false);
    w.take(&id, &f).await;
    assert_eq!((w.status(&id).as_str(), w.files()), ("done", 1));
    assert!(w.s.state.watcher().list()["items"].as_array().unwrap().is_empty(), "rien à suivre");
    // Un autre invité le demande pendant le téléchargement : on le sait déjà en route.
    let again = w.ask("movie", json!([])).await;
    assert_ne!(again, id);
    assert_eq!(w.check(&again).await["state"], "sent");
}

#[tokio::test]
async fn film_present_mais_pas_comme_voulu_absent_ou_filme_au_cinema() {
    let w = world(&[SUBS]).await;
    let id = w.ask("movie", json!([])).await;
    let f = w.check(&id).await;
    assert_eq!((f["state"].as_str(), names(&f)), (Some("other"), vec![SUBS.0.to_string()]));
    assert_eq!((f["want"].as_str(), f["low"].as_bool()), (Some("MULTI VFF H265"), Some(false)));

    w.put(&[("Matrix.2026.MULTi.VFF.720p.WEB.H265-C", "603", 3)]);
    assert_eq!((w.check(&id).await["state"].clone(), w.check(&id).await["low"].clone()), (json!("other"), json!(true)), "bonne langue, mais en 720p");

    w.put(&[("Matrix.2026.TRUEFRENCH.HDCAM.1080p.H265", "603", 300)]);
    let f = w.check(&id).await;
    assert_eq!((f["state"].as_str(), f["cam"].as_bool(), f["date"].as_str()), (Some("none"), Some(true), Some("2999-02-12")));

    w.put(&[]);
    let f = w.check(&id).await;
    assert_eq!((f["state"].as_str(), f["cam"].as_bool(), f["originalTitle"].as_str()), (Some("none"), Some(false), Some("The Matrix")));

    // L'indexeur en panne : une erreur claire, jamais « pas disponible ».
    w.put(&[GOOD]);
    w.site.lock().unwrap().down = true;
    let r = w.s.get_as(&format!("/api/requests/{id}/check"), &w.owner).await;
    assert_eq!(r.status, 500);
    assert!(r.json["error"].as_str().unwrap().contains("Site"));
    w.site.lock().unwrap().down = false;
    assert_eq!(w.check(&id).await["state"], "ready", "une erreur n'est pas gardée en mémoire");
}

#[tokio::test]
async fn indexeur_sans_numero_tmdb_seul_un_nom_sans_ambiguite_est_propose() {
    let w = world(&[("Matrix.1999.MULTi.VFF.1080p.H265", "", 50), ("Matrix.Le.Concert.2026.MULTi.VFF.1080p.H265", "", 50)]).await;
    w.site.lock().unwrap().by_name = true;
    let id = w.ask("movie", json!([])).await;
    let f = w.check(&id).await;
    assert_eq!((f["state"].as_str(), names(&f).len()), (Some("check"), 0), "un autre film n'est jamais proposé en un clic");
    w.put(&[("Matrix.1999.MULTi.VFF.1080p.H265", "", 50), ("The.Matrix.2026.MULTi.VFF.1080p.H265", "", 2)]);
    let f = w.check(&id).await;
    assert_eq!((f["state"].as_str(), names(&f)), (Some("ready"), vec!["The.Matrix.2026.MULTi.VFF.1080p.H265".to_string()]), "par son titre d'origine");
}

#[tokio::test]
async fn telecharger_depuis_la_fiche_traite_aussi_la_demande() {
    let w = world(&[SUBS]).await;
    let id = w.ask("movie", json!([])).await;
    w.set(&id, "follow").await;
    let f = w.check(&id).await;
    let r = w.s.post_as("/api/download", json!({ "releaseId": f["items"][0]["id"], "item": { "type": "movie", "id": 603 } }), &w.owner).await;
    assert_eq!(r.status, 200);
    assert!(w.wait_status(&id, "done").await);
    let it = &w.s.state.watcher().list()["items"][0];
    assert_eq!((it["done"].as_bool(), it["sent"].as_bool()), (Some(true), Some(true)), "le suivi n'en prendra pas une deuxième : {it}");
    // Une adresse de titre fantaisiste ne ferme rien et n'empêche pas le téléchargement.
    let other = w.ask("movie", json!([])).await;
    assert_eq!(w.s.post_as("/api/download", json!({ "releaseId": f["items"][0]["id"], "item": { "type": "x", "id": "../1" } }), &w.owner).await.status, 200);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(w.status(&other), "pending");
}

#[tokio::test]
async fn serie_ce_qui_est_sorti_est_pris_et_la_suite_est_suivie_sans_doublon() {
    let w = world(&[
        ("Severance.S01.MULTi.VFF.1080p.H265", "95396", 9),
        ("Severance.S02E01.MULTi.VFF.1080p.H265", "95396", 9), ("Severance.S02E02.MULTi.VFF.1080p.H265", "95396", 9), ("Severance.S02E03.MULTi.VFF.1080p.H265", "95396", 9),
        ("Severance.S03E01.MULTi.VFF.1080p.H265", "95396", 9),
    ]).await;
    let id = w.ask("tv", json!([])).await;
    let f = w.check(&id).await;
    assert_eq!(f["state"], "ready", "{f}");
    assert_eq!((f["episodes"].as_str(), f["missing"].as_str()), (Some("S01-S02 · S03 E1"), Some("S03 E2")));
    assert_eq!((names(&f).len(), f["more"].as_bool()), (5, Some(true)));
    w.take(&id, &f).await;
    assert_eq!((w.status(&id).as_str(), w.files()), ("follow", 5));
    let it = w.s.state.watcher().list()["items"][0].clone();
    assert_eq!(it["sinceSeason"], 3, "les saisons finies ne sont pas suivies");
    assert!(it["grabbed"].as_array().unwrap().contains(&json!("S3E1")), "{it}");
    w.s.state.watcher().run_once(true).await;
    assert_eq!(w.files(), 5, "rien n'est repris");
    // L'épisode qui manquait sort : il part tout seul.
    w.site.lock().unwrap().items.push(("Severance.S03E02.MULTi.VFF.1080p.H265", "95396", 9));
    w.s.state.watcher().run_once(true).await;
    assert_eq!(w.files(), 6);
    let f = w.check(&id).await;
    assert_eq!((f["state"].as_str(), f["more"].as_bool()), (Some("sent"), Some(true)));
}

#[tokio::test]
async fn serie_seulement_ce_qui_manque_et_pas_une_integrale_trop_large() {
    let w = world(&[("Severance.S01-S03.INTEGRALE.MULTi.VFF.1080p.H265", "95396", 9)]).await;
    *w.lib.lock().unwrap() = vec![(1, 4), (2, 1)];
    let id = w.ask("tv", json!([2])).await;
    assert_eq!(w.check(&id).await["state"], "check", "l'intégrale reprendrait la saison 1, déjà là");
    w.put(&[("Severance.S02E01.MULTi.VFF.1080p.H265", "95396", 9), ("Severance.S02E02.MULTi.VFF.1080p.H265", "95396", 9), ("Severance.S02E03.VOSTFR.1080p.H264", "95396", 9)]);
    let f = w.check(&id).await;
    assert_eq!((f["state"].as_str(), f["episodes"].as_str(), f["more"].as_bool()), (Some("other"), Some("S02 E2, E3"), Some(false)), "{f}");
    // Le premier épisode part depuis la fiche : la demande attend encore l'autre.
    let send = |i: usize| w.s.post_as("/api/download", json!({ "releaseId": f["items"][i]["id"], "item": { "type": "tv", "id": 95396 } }), &w.owner);
    assert_eq!(send(0).await.status, 200);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(w.status(&id), "pending");
    assert_eq!(w.check(&id).await["episodes"], "S02 E3");
    assert_eq!(send(1).await.status, 200);
    assert!(w.wait_status(&id, "done").await, "tout est parti");
}

#[tokio::test]
async fn sans_indexeur_reponse_en_memoire_et_reserve_au_proprietaire() {
    let w = world(&[GOOD]).await;
    let id = w.ask("movie", json!([])).await;
    let path = format!("/api/requests/{id}/check");
    assert_eq!(w.s.get_as(&path, &w.guest).await.status, 403);
    assert_eq!(w.s.get_as("/api/requests/inconnue/check", &w.owner).await.status, 404);
    w.check(&id).await;
    let n = w.site.lock().unwrap().asked;
    w.check(&id).await;
    assert_eq!(w.site.lock().unwrap().asked, n, "l'indexeur n'est pas interrogé deux fois de suite");
    // Page rechargée : la liste donne la réponse gardée, sans rien demander à l'indexeur.
    let kept = w.kept().await;
    assert_eq!((kept["state"].as_str(), names(&kept)), (Some("ready"), vec![GOOD.0.to_string()]));
    assert!(kept["at"].as_i64().unwrap() > 0 && kept["paused"].is_boolean(), "{kept}");
    assert_eq!(w.site.lock().unwrap().asked, n);
    // « Vérifier maintenant » redemande pour de vrai ; en panne, la dernière réponse connue reste.
    let again = format!("{path}?fresh=1");
    assert_eq!(w.s.get_as(&again, &w.owner).await.json["state"], "ready");
    let n2 = w.site.lock().unwrap().asked;
    assert!(n2 > n);
    w.site.lock().unwrap().down = true;
    assert_eq!(w.s.get_as(&again, &w.owner).await.status, 500);
    w.site.lock().unwrap().down = false;
    assert_eq!(w.kept().await["state"], "ready");
    let key = w.s.state.config.read().unwrap()["indexer"].clone();
    w.s.state.config.write().unwrap()["indexer"] = json!({});
    w.s.state.cache.lock().unwrap().clear();
    assert_eq!(w.check(&id).await["state"], "noindexer");
    w.s.state.config.write().unwrap()["indexer"] = key;
    assert_eq!(w.check(&id).await["state"], "ready", "un indexeur vient d'être réglé");
    // La liste donne ce que dit le suivi des titres qui lui sont confiés.
    w.set(&id, "follow").await;
    assert!(w.s.get_as("/api/requests", &w.owner).await.json["items"][0]["note"].as_str().unwrap().contains("première vérification"));
}

#[tokio::test]
async fn la_reponse_gardee_est_oubliee_quand_elle_ne_vaut_plus_rien() {
    let w = world(&[GOOD]).await;
    let id = w.ask("movie", json!([])).await;
    let sent = |key: &str, name: &str| w.s.state.log_sent(json!({ "key": key, "name": name, "status": "added" }));
    w.check(&id).await;
    sent("movie604", "Autre.Film.2026.MULTi.1080p");
    assert_eq!(w.kept().await["state"], "ready", "un autre titre est parti : rien à revérifier");
    sent("movie6", "Autre.Film.2026.MULTi.1080p");
    assert_eq!(w.kept().await["state"], "ready", "un numéro qui commence pareil n'est pas le même titre");
    sent("movie604", GOOD.0);
    assert_eq!(w.kept().await, Value::Null, "la version proposée est déjà partie");
    // Même titre, titre inconnu, préférences ou réglages changés : à revérifier.
    w.check(&id).await;
    sent("movie603", "Matrix.2026.VOSTFR.1080p");
    assert_eq!(w.kept().await, Value::Null);
    w.check(&id).await;
    assert_eq!(w.kept().await["state"], "sent");
    sent("", "Matrix.2026.VOSTFR.1080p");
    assert_eq!(w.kept().await, Value::Null);
    w.check(&id).await;
    w.s.post_as("/api/watch/prefs", json!({ "lang": "any" }), &w.owner).await;
    assert_eq!(w.kept().await, Value::Null);
    w.check(&id).await;
    w.s.post_as("/api/config", json!({}), &w.owner).await;
    assert_eq!(w.kept().await, Value::Null);
    // Une demande refusée n'a plus rien à montrer.
    w.check(&id).await;
    w.set(&id, "declined").await;
    assert_eq!(w.kept().await, Value::Null);
}
