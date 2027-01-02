//! Nouvelles saisons : toutes les séries du serveur de médias sont comparées avec TMDB, et ce qui manque est proposé sur l'accueil.
mod common;
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Default, Clone)]
struct Outside {
    /// Série → (titre, saisons présentes et leur nombre d'épisodes). Numéro vide : pas reconnue par Plex.
    plex: Vec<(&'static str, &'static str, Vec<(i64, i64)>)>,
    /// Série → (numéro, épisodes, date de sortie).
    tmdb: BTreeMap<&'static str, Vec<(i64, i64, String)>>,
    /// (nom, numéro TMDB)
    site: Vec<(&'static str, &'static str)>,
    plex_down: bool,
    site_down: bool,
    asked: Vec<String>,
    told: Vec<String>,
}

struct World {
    s: Server,
    owner: String,
    o: Arc<Mutex<Outside>>,
    _drop: tempfile::TempDir,
    _fakes: Vec<Fake>,
}

fn show(id: &'static str, title: &'static str, seasons: &[(i64, i64)]) -> (&'static str, &'static str, Vec<(i64, i64)>) {
    (id, title, seasons.to_vec())
}

/// Chez TMDB : Rick et Morty (S9 sortie il y a 200 jours), une série finie, une ancienne (S2 sortie il y a 3 ans).
/// Sur Plex : tout sauf ces deux saisons.
async fn world(site: &[(&'static str, &'static str)]) -> World {
    std::env::set_var("ASK_PAUSE_MS", "0");
    let o = Arc::new(Mutex::new(Outside {
        plex: vec![show("60625", "Rick et Morty", &[(7, 10), (8, 10)]), show("1396", "Breaking Bad", &[(1, 7)]), show("555", "Vieille série", &[(1, 5)]), show("", "Inconnue", &[(1, 3)])],
        tmdb: BTreeMap::from([
            ("60625", vec![(7, 10, day(-1200)), (8, 10, day(-600)), (9, 10, day(-200))]),
            ("1396", vec![(1, 7, day(-4000))]),
            ("555", vec![(1, 5, day(-2000)), (2, 5, day(-1100))]),
        ]),
        site: site.to_vec(),
        ..Default::default()
    }));
    let p = o.clone();
    let plex = fake_fn(move |req| {
        let o = p.lock().unwrap().clone();
        async move {
            if o.plex_down {
                return status(500);
            }
            let mc = |m: Vec<Value>| jres(json!({ "MediaContainer": { "Metadata": m } }));
            let path = req.uri().path().to_string();
            if path == "/library/sections" {
                return jres(json!({ "MediaContainer": { "Directory": [{ "key": "1", "type": "movie" }, { "key": "2", "type": "show" }] } }));
            }
            if path == "/library/sections/2/all" {
                return mc(if query_of(&req).get("type").is_some_and(|t| t == "3") {
                    o.plex.iter().flat_map(|(id, _, l)| l.iter().map(move |(n, _)| json!({ "type": "season", "index": n, "parentRatingKey": format!("rk{id}") }))).collect()
                } else {
                    o.plex.iter().map(|(id, title, _)| json!({ "ratingKey": format!("rk{id}"), "title": title, "Guid": if id.is_empty() { json!([]) } else { json!([{ "id": format!("tmdb://{id}") }]) } })).collect()
                });
            }
            let key = path.trim_start_matches("/library/metadata/rk").trim_end_matches("/children");
            let (id, season) = key.split_once('s').unwrap_or((key, ""));
            let Some((_, _, l)) = o.plex.iter().find(|x| x.0 == id) else { return status(404) };
            mc(match season.parse::<i64>() {
                Ok(s) => (1..=l.iter().find(|x| x.0 == s).map_or(0, |x| x.1)).map(|e| json!({ "index": e })).collect(),
                Err(_) => l.iter().map(|(n, c)| json!({ "index": n, "ratingKey": format!("rk{id}s{n}"), "leafCount": c })).collect(),
            })
        }
    })
    .await;
    let p = o.clone();
    let tmdb = fake_fn(move |req| {
        let o = p.lock().unwrap().clone();
        async move {
            let id = req.uri().path().trim_start_matches("/tv/").to_string();
            let Some(l) = o.tmdb.get(id.as_str()) else { return status(404) };
            let name = o.plex.iter().find(|x| x.0 == id).map_or("?", |x| x.1);
            jres(json!({ "id": 1, "name": name, "original_name": format!("{name} VO"), "first_air_date": "2013-12-02", "poster_path": "/a.jpg",
                "seasons": l.iter().map(|(n, e, d)| json!({ "season_number": n, "episode_count": e, "air_date": d })).collect::<Vec<_>>() }))
        }
    })
    .await;
    let p = o.clone();
    let indexer = fake_fn(move |req| {
        let o = p.clone();
        async move {
            let q = query_of(&req);
            if req.uri().path() == "/dl" {
                return axum::response::IntoResponse::into_response(format!("d4:infod4:name{}:{}ee", q["n"].len(), q["n"]));
            }
            let mut o = o.lock().unwrap();
            let id = q.get("tmdbid").cloned().unwrap_or_default();
            o.asked.push(id.clone());
            if o.site_down {
                return status(500);
            }
            let host = header_of(&req, "host");
            let items: String = o.site.iter().filter(|x| x.1 == id).map(|(n, id)| format!(r#"<item><title>{n}</title><enclosure url="http://{host}/dl?n={n}" length="2147483648"/><torznab:attr name="category" value="5000"/><torznab:attr name="tmdbid" value="{id}"/><torznab:attr name="seeders" value="9"/></item>"#)).collect();
            axum::response::IntoResponse::into_response(format!(r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>{items}</channel></rss>"#))
        }
    })
    .await;
    let p = o.clone();
    let phone = fake_fn(move |req| {
        let o = p.clone();
        async move {
            let b: Value = serde_json::from_str(&body_of(req).await).unwrap();
            o.lock().unwrap().told.push(format!("{} | {}", b["title"].as_str().unwrap(), b["message"].as_str().unwrap()));
            jres(json!({}))
        }
    })
    .await;
    let drop = tempfile::tempdir().unwrap();
    let config = json!({ "plex": { "url": plex.base, "token": "TOK" }, "mediaServer": "plex", "tmdb": { "key": "cle", "region": "FR" },
        "indexer": { "url": indexer.base, "key": "K", "name": "Site" }, "downloader": "folder", "downloadFolder": drop.path() });
    let s = start(Opts { config: Some(config), ..Default::default() }).await;
    s.state.tmdb.set_base(&tmdb.base);
    let owner = s.post("/api/auth/setup", json!({ "password": "motdepasse1" })).await.cookie;
    s.post_as("/api/watch/prefs", json!({ "lang": "multivff", "codec": "h265" }), &owner).await;
    assert_eq!(s.post_as("/api/notify/settings", json!({ "ntfyUrl": format!("{}/sujet", phone.base) }), &owner).await.status, 200);
    World { s, owner, o, _drop: drop, _fakes: vec![plex, tmdb, indexer, phone] }
}

const S9: (&str, &str) = ("Rick.et.Morty.S09.MULTi.VFF.1080p.WEB.H265-X", "60625");

impl World {
    /// Un passage quotidien : vrai s'il s'est bien déroulé.
    async fn pass(&self) -> bool {
        self.s.state.plex.forget();
        self.s.state.look_for_seasons().await
    }
    async fn view(&self) -> Value {
        let r = self.s.get_as("/api/seasons", &self.owner).await;
        assert_eq!(r.status, 200);
        r.json
    }
    /// « 60625:[9]:ready »
    async fn rows(&self) -> Vec<String> {
        self.view().await["items"].as_array().unwrap().iter().map(|i| format!("{}:{}:{}", i["id"].as_str().unwrap(), i["seasons"], i["check"]["state"].as_str().unwrap_or("?"))).collect()
    }
    async fn set(&self, id: &str, b: Value) -> R {
        self.s.post_as(&format!("/api/seasons/{id}"), b, &self.owner).await
    }
    /// Notifications reçues jusqu'ici (envoyées en arrière-plan : on leur laisse le temps d'arriver).
    async fn told(&self) -> Vec<String> {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        self.o.lock().unwrap().told.clone()
    }
    fn change(&self, f: impl FnOnce(&mut Outside)) {
        f(&mut self.o.lock().unwrap());
    }
    fn next_in_hours(&self) -> i64 {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(self.s.dir.join("seasons.json")).unwrap()).unwrap();
        ((v["next"].as_i64().unwrap() - chrono::Utc::now().timestamp_millis()) as f64 / 3_600_000.0).round() as i64
    }
}

#[tokio::test]
async fn la_saison_manquee_est_proposee_sans_suivre_la_serie_et_sans_notification_la_premiere_fois() {
    let w = world(&[S9]).await;
    assert!(w.pass().await);
    assert_eq!(w.rows().await, ["60625:[9]:ready", "555:[2]:?"], "disponible d'abord ; l'ancienne est listée sans être cherchée");
    let v = w.view().await;
    let r = &v["items"][0];
    assert_eq!((r["title"].as_str(), r["originalTitle"].as_str(), r["year"].as_str(), r["recent"].as_bool()), (Some("Rick et Morty"), Some("Rick et Morty VO"), Some("2013"), Some(true)));
    assert_eq!(v["items"][1]["recent"], false);
    assert_eq!(v["unknown"], json!(["Inconnue"]));
    assert_eq!(w.o.lock().unwrap().asked, ["60625"], "une seule demande à l'indexeur");
    assert!(w.told().await.is_empty(), "disponible depuis longtemps : pas une nouvelle");
    assert_eq!(w.next_in_hours(), 24);
    // le lendemain : toujours pas de notification, ni de nouvelle demande à l'indexeur
    assert!(w.pass().await);
    assert!(w.told().await.is_empty());
    assert_eq!(w.o.lock().unwrap().asked.len(), 1);
    assert!(!w.s.state.seasons.due());
}

#[tokio::test]
async fn une_saison_qui_devient_disponible_est_annoncee_une_seule_fois() {
    let w = world(&[]).await;
    w.pass().await;
    assert_eq!(w.rows().await[1], "60625:[9]:none");
    w.change(|o| o.site = vec![("Rick.and.Morty.S09.VOSTFR.1080p.WEB.H265-X", "60625")]);
    w.pass().await;
    assert_eq!(w.rows().await[0], "60625:[9]:other");
    assert!(w.told().await.is_empty(), "pas dans la langue voulue");
    w.change(|o| o.site.push(S9));
    w.pass().await;
    w.pass().await;
    assert_eq!(w.told().await, ["Nouvelle saison disponible | Rick et Morty : saison 9"]);
}

#[tokio::test]
async fn une_saison_qui_vient_de_sortir_est_annoncee_meme_si_d_autres_manquaient_deja() {
    let w = world(&[S9]).await;
    w.pass().await;
    w.change(|o| {
        o.tmdb.get_mut("60625").unwrap().push((10, 10, day(-1)));
        o.tmdb.get_mut("1396").unwrap().push((2, 13, day(-2)));
    });
    w.pass().await;
    assert!(w.told().await.is_empty(), "sorties, mais pas encore chez l'indexeur");
    w.change(|o| o.site.extend([("Rick.et.Morty.S10E01.MULTi.VFF.1080p.WEB.H265-X", "60625"), ("Breaking.Bad.S02.MULTi.VFF.1080p.WEB.H265-X", "1396")]));
    // la saison 9 est encore « disponible depuis hier », mais la question a changé : on redemande
    w.pass().await;
    let mut told = w.told().await;
    assert_eq!(told.len(), 1, "un seul message pour les deux");
    let m = told.remove(0);
    assert!(m.starts_with("Nouvelles saisons disponibles | ") && m.contains("Rick et Morty : saison 10") && m.contains("Breaking Bad : saison 2"), "{m}");
    assert!(w.rows().await.contains(&"60625:[9,10]:ready".to_string()));
}

#[tokio::test]
async fn une_serie_ajoutee_a_la_bibliotheque_n_annonce_pas_ses_saisons_deja_sorties() {
    let w = world(&[S9, ("Dune.Prophecy.S02.MULTi.VFF.1080p.WEB.H265-X", "90228")]).await;
    w.pass().await;
    w.change(|o| {
        o.plex.push(show("90228", "Dune", &[(1, 6)]));
        o.tmdb.insert("90228", vec![(1, 6, day(-500)), (2, 6, day(-90))]);
    });
    w.pass().await;
    assert!(w.rows().await.contains(&"90228:[2]:ready".to_string()));
    assert!(w.told().await.is_empty());
}

#[tokio::test]
async fn ce_qui_part_au_telechargement_ou_est_suivi_n_est_plus_propose() {
    let w = world(&[S9]).await;
    w.pass().await;
    let a = w.s.get_as("/api/seasons/60625/check", &w.owner).await.json;
    assert_eq!((a["state"].as_str(), a["items"].as_array().unwrap().len()), (Some("ready"), 1));
    let r = w.s.post_as("/api/download", json!({ "releaseId": a["items"][0]["id"], "item": { "type": "tv", "id": "60625" } }), &w.owner).await;
    assert_eq!(r.status, 200, "{}", r.json);
    assert_eq!(w.rows().await, ["555:[2]:?"]);
    assert_eq!(w.s.get_as("/api/seasons/60625/check", &w.owner).await.json, Value::Null);
    // « Suivre » : à partir de la saison proposée, sans reprendre ce qui vient de partir
    assert_eq!(w.set("60625", json!({ "follow": true })).await.status, 200);
    let it = &w.s.state.watcher().items()[0];
    assert_eq!((it["id"].clone(), it["sinceSeason"].clone(), it["title"].clone(), it["grabbed"].as_array().unwrap().len()), (json!(60625), json!(9), json!("Rick et Morty"), 10));
    assert_eq!(w.set("555", json!({ "follow": true })).await.json["items"], json!([]), "suivie : c'est le suivi qui s'en occupe");
    w.s.state.watcher().set_enabled(false);
    assert_eq!(w.set("60625", json!({ "follow": true })).await.status, 409);
}

#[tokio::test]
async fn deja_arrivee_sur_le_serveur_avant_le_prochain_passage() {
    let w = world(&[S9]).await;
    w.pass().await;
    w.change(|o| o.plex[0].2.push((9, 10)));
    w.s.state.plex.forget();
    w.s.state.forget_checks();
    assert_eq!(w.s.get_as("/api/seasons/60625/check", &w.owner).await.json, Value::Null);
    assert_eq!(w.rows().await, ["555:[2]:?"]);
}

#[tokio::test]
async fn ca_ne_m_interesse_pas_puis_remettre() {
    let w = world(&[]).await;
    w.pass().await;
    let v = w.set("60625", json!({ "hide": true })).await.json;
    assert_eq!((v["items"].as_array().unwrap().len(), v["hidden"].clone()), (1, json!([{ "id": "60625", "title": "Rick et Morty" }])));
    w.change(|o| o.site.push(S9));
    w.pass().await;
    assert!(w.told().await.is_empty() && w.o.lock().unwrap().asked.len() == 1, "ni cherchée ni annoncée");
    assert_eq!(w.rows().await, ["555:[2]:?"]);
    let v = w.set("60625", json!({ "hide": false })).await.json;
    assert_eq!((v["items"].as_array().unwrap().len(), v["hidden"].clone()), (2, json!([])));
    assert_eq!(w.set("60625", json!({ "hide": false })).await.status, 404);
    assert_eq!(w.set("42", json!({ "hide": true })).await.status, 404);
}

#[tokio::test]
async fn saison_effacee_apres_l_avoir_regardee_et_saisons_decoupees_autrement() {
    let w = world(&[S9]).await;
    w.change(|o| {
        o.plex[0].2.push((9, 10));
        o.plex[2].2 = vec![(1, 10)]; // les deux saisons de TMDB, rangées en une seule
    });
    w.pass().await;
    assert!(w.rows().await.is_empty());
    w.change(|o| o.plex[0].2.retain(|x| x.0 < 9)); // pour faire de la place
    w.pass().await;
    assert!(w.rows().await.is_empty(), "elle a déjà été sur le serveur : pas « manquante »");
    w.change(|o| o.tmdb.get_mut("60625").unwrap().push((10, 10, day(-1))));
    w.pass().await;
    assert_eq!(w.rows().await, ["60625:[10]:none"]);
}

#[tokio::test]
async fn des_episodes_en_trop_dans_une_vieille_saison_ne_cachent_pas_la_nouvelle() {
    let w = world(&[]).await;
    w.change(|o| {
        o.plex[1].2 = vec![(1, 20), (2, 13)];
        o.tmdb.insert("1396", vec![(1, 7, day(-4000)), (2, 13, day(-3600)), (3, 13, day(-30))]);
    });
    w.pass().await;
    assert!(w.rows().await.contains(&"1396:[3]:none".to_string()));
}

#[tokio::test]
async fn saison_annoncee_mais_pas_commencee() {
    let w = world(&[]).await;
    w.change(|o| o.tmdb.get_mut("60625").unwrap()[2].2 = day(20));
    w.pass().await;
    assert_eq!(w.rows().await, ["555:[2]:?"]);
}

#[tokio::test]
async fn un_service_en_panne_ne_fait_rien_perdre_et_on_reessaie_dans_une_heure() {
    let w = world(&[S9]).await;
    w.pass().await;
    let before = w.rows().await;
    w.change(|o| o.plex_down = true);
    assert!(!w.pass().await);
    assert_eq!((w.rows().await, w.next_in_hours()), (before.clone(), 1));
    w.change(|o| {
        o.plex_down = false;
        o.tmdb.clear();
    });
    assert!(!w.pass().await);
    assert_eq!((w.rows().await, w.next_in_hours()), (before, 1));
}

#[tokio::test]
async fn indexeur_en_panne_la_liste_est_la_et_la_recherche_reprend() {
    let w = world(&[S9]).await;
    w.change(|o| o.site_down = true);
    assert!(!w.pass().await);
    assert_eq!(w.next_in_hours(), 1);
    assert!(w.rows().await.contains(&"60625:[9]:?".to_string()));
    w.change(|o| o.site_down = false);
    assert!(w.pass().await);
    assert_eq!(w.rows().await[0], "60625:[9]:ready");
    assert!(w.told().await.is_empty(), "elle était déjà disponible quand on a découvert la série");
}

#[tokio::test]
async fn garde_apres_un_redemarrage_et_coupe_dans_les_reglages() {
    let w = world(&[S9]).await;
    w.pass().await;
    let again = kesal_findarr::seasons::Seasons::new(w.s.dir.join("seasons.json"));
    assert!(!again.due());
    assert_eq!(again.get("60625").unwrap().parts[0].n, 9);
    assert_eq!(w.s.get_as("/api/config", &w.owner).await.json["newSeasons"], true);
    assert_eq!(w.s.post_as("/api/config", json!({ "newSeasons": false }), &w.owner).await.status, 200);
    let v = w.view().await;
    assert_eq!((v["on"].clone(), v["items"].clone()), (json!(false), json!([])));
    assert!(!w.pass().await);
}

#[tokio::test]
async fn notification_desactivable_et_rien_pour_les_invites() {
    let w = world(&[]).await;
    w.pass().await;
    let r = w.s.post_as("/api/notify/settings", json!({ "onSeason": false }), &w.owner).await;
    assert_eq!(r.json["settings"]["onSeason"], false);
    w.change(|o| o.site.push(S9));
    w.pass().await;
    assert!(w.told().await.is_empty());
    w.s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "invites-2026", "download": true }), &w.owner).await;
    let guest = w.s.login("Sophie", "invites-2026").await.cookie;
    assert_eq!(w.s.get_as("/api/seasons", &guest).await.status, 403);
    assert_eq!(w.s.post_as("/api/seasons/run", json!({}), &guest).await.status, 403);
    assert_eq!(w.s.post_as("/api/seasons/60625", json!({ "hide": true }), &guest).await.status, 403);
}

#[tokio::test]
async fn jellyfin_la_plus_haute_saison_page_par_page_sans_les_episodes_manquants() {
    let jelly = fake_fn(|req| async move {
        let q = query_of(&req);
        let (from, n): (usize, usize) = (q["StartIndex"].parse().unwrap(), q["Limit"].parse().unwrap());
        // 2 500 épisodes de la saison 1, puis un de la saison 4, puis un « manquant » de la saison 5
        let all: Vec<Value> = (0..2500)
            .map(|_| json!({ "SeriesId": "a", "ParentIndexNumber": 1, "LocationType": "FileSystem" }))
            .chain([json!({ "SeriesId": "a", "ParentIndexNumber": 4, "LocationType": "FileSystem" }), json!({ "SeriesId": "a", "ParentIndexNumber": 5, "LocationType": "Virtual" }), json!({ "SeriesId": "b", "ParentIndexNumber": 0 })])
            .collect();
        jres(json!({ "Items": all.into_iter().skip(from).take(n).collect::<Vec<_>>() }))
    })
    .await;
    let tops = kesal_findarr::jellyfin::Jellyfin::new().tops(&jelly.base, "K").await.unwrap();
    assert_eq!((tops["a"], tops["b"]), (4, 0));
}
