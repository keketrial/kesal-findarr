//! Demande d'un invité pour une série déjà en partie sur le serveur de médias : elle n'est fermée que quand les saisons voulues sont arrivées.
mod common;
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

type Lib = Arc<Mutex<Option<BTreeMap<i64, i64>>>>; // épisodes par saison ; None = série absente

struct World {
    s: Server,
    owner: String,
    guest: String,
    lib: Lib,
    tmdb_down: Arc<Mutex<bool>>,
    _fakes: (Fake, Fake),
}

/// Série de 3 saisons déjà diffusées (4, 3 et 2 épisodes) et une 4e annoncée.
async fn world(lib: &[(i64, i64)]) -> World {
    let lib: Lib = Arc::new(Mutex::new((!lib.is_empty()).then(|| lib.iter().copied().collect())));
    let l2 = lib.clone();
    let plex = fake_fn(move |req| {
        let lib = l2.lock().unwrap().clone();
        async move {
            let mc = |m: Value| jres(json!({ "MediaContainer": m }));
            match req.uri().path() {
                "/library/sections" => mc(json!({ "Directory": [{ "key": "2", "type": "show" }] })),
                "/library/sections/2/all" => mc(json!({ "Metadata": if lib.is_some() { json!([{ "ratingKey": "20", "title": "Severance", "year": 2022, "Guid": [{ "id": "tmdb://95396" }] }]) } else { json!([{ "ratingKey": "9", "title": "Autre", "year": 2000, "Guid": [{ "id": "tmdb://1" }] }]) } })),
                "/library/metadata/20/children" => mc(json!({ "Metadata": lib.unwrap_or_default().iter().map(|(s, n)| json!({ "index": s, "ratingKey": format!("s{s}"), "leafCount": n })).collect::<Vec<_>>() })),
                _ => status(404),
            }
        }
    })
    .await;
    let tmdb_down = Arc::new(Mutex::new(false));
    let d2 = tmdb_down.clone();
    let tmdb = fake_fn(move |_| {
        let down = *d2.lock().unwrap();
        async move {
            if down {
                return status(500);
            }
            jres(json!({ "id": 95396, "seasons": [
                { "season_number": 0, "episode_count": 5, "air_date": "2022-01-01" }, { "season_number": 1, "episode_count": 4, "air_date": "2022-01-01" },
                { "season_number": 2, "episode_count": 3, "air_date": "2023-01-01" }, { "season_number": 3, "episode_count": 2, "air_date": "2024-01-01" },
                { "season_number": 4, "episode_count": 6, "air_date": "2999-01-01" }] }))
        }
    })
    .await;
    let s = start(Opts { config: Some(json!({ "plex": { "url": plex.base, "token": "TOK" }, "mediaServer": "plex", "tmdb": { "key": "cle" } })), ..Default::default() }).await;
    s.state.tmdb.set_base(&tmdb.base);
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026" }), &owner).await;
    let guest = s.login("Sophie", "invites-2026").await.cookie;
    World { s, owner, guest, lib, tmdb_down, _fakes: (plex, tmdb) }
}

impl World {
    async fn ask(&self, seasons: Value) -> Value {
        let r = self.s.post_as("/api/requests", json!({ "id": 95396, "type": "tv", "title": "Severance", "year": "2022", "seasons": seasons }), &self.guest).await;
        assert_eq!(r.status, 200);
        self.mine().await
    }
    async fn mine(&self) -> Value {
        self.s.get_as("/api/requests/mine", &self.guest).await.json["items"][0].clone()
    }
    async fn sweep(&self) -> String {
        self.s.state.sweep_requests().await;
        self.mine().await["status"].as_str().unwrap().to_string()
    }
    fn put(&self, season: i64, episodes: i64) {
        self.lib.lock().unwrap().get_or_insert_with(BTreeMap::new).insert(season, episodes);
    }
}

#[tokio::test]
async fn sans_precision_la_demande_attend_tout_ce_qui_manque() {
    let w = world(&[(1, 4), (2, 1)]).await;
    assert_eq!(w.ask(json!([])).await["seasons"], json!([2, 3]), "saison 2 incomplète et saison 3 absente ; ni la 1, ni celle à venir");
    assert_eq!(w.sweep().await, "pending", "la série est là, mais pas ce qui est demandé");
    w.put(2, 3);
    assert_eq!(w.sweep().await, "pending");
    w.put(3, 1);
    assert_eq!(w.sweep().await, "pending", "saison à moitié arrivée");
    w.put(3, 2);
    assert_eq!(w.sweep().await, "done");
}

#[tokio::test]
async fn une_saison_choisie_suffit_a_fermer_la_demande() {
    let w = world(&[(1, 4)]).await;
    assert_eq!(w.ask(json!([2, 1, 4, "x", -3])).await["seasons"], json!([2]), "seules les saisons qui manquent vraiment sont gardées");
    // TMDB en panne : dans le doute, on ne ferme pas
    w.put(2, 3);
    *w.tmdb_down.lock().unwrap() = true;
    assert_eq!(w.sweep().await, "pending");
    *w.tmdb_down.lock().unwrap() = false;
    assert_eq!(w.sweep().await, "done");
}

#[tokio::test]
async fn traitee_a_la_main_on_previent_seulement_quand_la_saison_arrive() {
    let w = world(&[(1, 4)]).await;
    w.ask(json!([3])).await;
    let id = w.mine().await["id"].as_str().unwrap().to_string();
    w.s.post_as(&format!("/api/requests/{id}"), json!({ "status": "done" }), &w.owner).await;
    let waiting = || w.s.state.requests.list()[0].waiting;
    for _ in 0..40 {
        if waiting() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(waiting(), "la série est là mais pas la saison 3 : l'arrivée reste à annoncer");
    w.sweep().await;
    assert!(waiting());
    w.put(3, 2);
    w.sweep().await;
    assert!(!waiting(), "arrivée : annoncée");
}

#[tokio::test]
async fn serie_absente_sa_presence_suffit_comme_avant() {
    let w = world(&[]).await;
    assert_eq!(w.ask(json!([])).await["seasons"], json!([]));
    assert_eq!(w.sweep().await, "pending");
    // (la bibliothèque Plex est gardée une minute en mémoire : l'arrivée se vérifie avec une autre installation)
    let w = world(&[(1, 1)]).await;
    let g = w.s.state.auth.guest_ids()[0].clone();
    w.s.state.requests.add(kesal_findarr::requests::NewRequest { kind: "tv".into(), tmdb_id: "95396".into(), title: "Severance".into(), year: "2022".into(), poster: String::new(), note: String::new(), seasons: vec![] }, &g, "Sophie");
    assert_eq!(w.sweep().await, "done");
}

// ---- « Pas dispo : télécharger dès la sortie »

impl World {
    async fn set(&self, id: &Value, status: &str) -> R {
        self.s.post_as(&format!("/api/requests/{}", id.as_str().unwrap()), json!({ "status": status }), &self.owner).await
    }
    /// Les titres suivis : (clé, première saison suivie).
    async fn followed(&self) -> Vec<(String, i64)> {
        let l = self.s.get_as("/api/watch", &self.owner).await.json;
        l["items"].as_array().unwrap().iter().map(|i| (format!("{}{}", i["type"].as_str().unwrap(), i["id"]), i["sinceSeason"].as_i64().unwrap_or(0))).collect()
    }
    async fn status(&self) -> Value {
        self.mine().await["status"].clone()
    }
}

#[tokio::test]
async fn pas_dispo_la_demande_passe_au_telechargement_automatique_puis_se_ferme_a_l_arrivee() {
    let w = world(&[(1, 4)]).await;
    let r = w.ask(json!([2])).await;
    assert_eq!(w.set(&r["id"], "follow").await.status, 200);
    assert_eq!(w.status().await, "follow");
    assert_eq!(w.followed().await, [("tv95396".to_string(), 2)], "à partir de la saison demandée");
    assert_eq!(w.s.state.requests.pending_count(), 0, "plus rien à traiter pour le propriétaire");
    // Le même invité redemande : c'est la même demande.
    assert_eq!(w.ask(json!([2])).await["status"], "follow");
    assert_eq!(w.s.state.requests.list().len(), 1);
    assert_eq!(w.sweep().await, "follow", "pas encore arrivée");
    w.put(2, 3);
    assert_eq!(w.sweep().await, "done");
    assert_eq!(w.followed().await.len(), 1, "la suite de la série reste suivie");
}

#[tokio::test]
async fn refuser_ou_remettre_en_attente_arrete_le_telechargement_automatique() {
    let w = world(&[(1, 4)]).await;
    let r = w.ask(json!([2])).await;
    for next in ["declined", "pending"] {
        w.set(&r["id"], "follow").await;
        assert_eq!(w.followed().await.len(), 1);
        w.set(&r["id"], next).await;
        assert!(w.followed().await.is_empty(), "{next}");
        assert_eq!(w.status().await, next);
    }
    w.set(&r["id"], "follow").await;
    w.s.send("DELETE", &format!("/api/requests/{}", r["id"].as_str().unwrap()), None, Some(&w.owner), &[]).await;
    assert!(w.followed().await.is_empty(), "demande supprimée");
}

#[tokio::test]
async fn un_titre_que_le_proprietaire_suivait_deja_reste_suivi() {
    let w = world(&[(1, 4)]).await;
    w.s.post_as("/api/watch", json!({ "id": 95396, "type": "tv", "title": "Severance", "season": 3 }), &w.owner).await;
    let r = w.ask(json!([2])).await;
    w.set(&r["id"], "follow").await;
    assert_eq!(w.followed().await, [("tv95396".to_string(), 2)], "pas de doublon, et la saison demandée est comprise");
    w.set(&r["id"], "declined").await;
    assert_eq!(w.followed().await.len(), 1);
}

#[tokio::test]
async fn deux_demandes_sur_la_meme_serie_en_refuser_une_garde_l_autre() {
    let w = world(&[(1, 4)]).await;
    let a = w.ask(json!([2])).await;
    let b = w.ask(json!([3])).await;
    w.set(&a["id"], "follow").await;
    w.set(&b["id"], "follow").await;
    w.set(&a["id"], "declined").await;
    assert_eq!(w.followed().await.len(), 1, "l'autre demande compte dessus");
    w.set(&b["id"], "declined").await;
    assert!(w.followed().await.is_empty());
}

#[tokio::test]
async fn ne_plus_suivre_le_titre_remet_la_demande_en_attente() {
    let w = world(&[(1, 4)]).await;
    let r = w.ask(json!([2])).await;
    w.set(&r["id"], "follow").await;
    w.s.send("DELETE", "/api/watch/tv95396", None, Some(&w.owner), &[]).await;
    assert_eq!(w.status().await, "pending");
}

#[tokio::test]
async fn telechargement_automatique_en_pause_ou_tmdb_en_panne_rien_n_est_promis() {
    let w = world(&[(1, 4)]).await;
    let r = w.ask(json!([2])).await;
    w.s.post_as("/api/watch/enabled", json!({ "enabled": false }), &w.owner).await;
    assert_eq!(w.set(&r["id"], "follow").await.status, 409);
    w.s.post_as("/api/watch/enabled", json!({ "enabled": true }), &w.owner).await;
    assert_eq!(w.status().await, "pending");
    assert!(w.followed().await.is_empty());
    // Un invité ne peut pas le faire lui-même.
    let id = r["id"].as_str().unwrap();
    assert_eq!(w.s.post_as(&format!("/api/requests/{id}"), json!({ "status": "follow" }), &w.guest).await.status, 403);
    assert_eq!(w.set(&json!("inconnue"), "follow").await.status, 404);
}
