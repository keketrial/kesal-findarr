mod common;
use common::*;
use kesal_findarr::alerts::Alerts;
use kesal_findarr::tmdb::{Last, Season, TvDetails};
use kesal_findarr::watch::Watcher;
use serde_json::{json, Value};
use std::sync::Arc;

struct Setup {
    alerts: Alerts,
    mock: Arc<Mock>,
    watcher: Arc<Watcher>,
    dir: tempfile::TempDir,
}

/// `items` : la liste de suivi telle qu'enregistrée sur disque.
fn setup(items: Vec<Value>) -> Setup {
    let mock = Mock::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("watch.json"), json!({ "enabled": true, "items": items }).to_string()).unwrap();
    let watcher = Watcher::new(dir.path().join("watch.json"), mock.clone());
    let alerts = Alerts::new(watcher.clone(), mock.clone(), dir.path().join("alerts.json"));
    Setup { alerts, mock, watcher, dir }
}

fn tv(over: Value) -> Value {
    let mut it = json!({ "id": 1, "type": "tv", "title": "Série", "originalTitle": "Show", "poster": "p.jpg", "sinceSeason": 1, "grabbed": [], "done": false });
    for (k, v) in over.as_object().unwrap() {
        it[k] = v.clone();
    }
    it
}

fn details(season: i64, episode: i64, date: String, seasons: Option<Vec<(i64, i64, String)>>) -> TvDetails {
    let seasons = seasons.unwrap_or_else(|| vec![(season, 10, day(-60))]);
    TvDetails {
        id: json!(1),
        last: Some(Last { season, episode, date }),
        seasons: seasons.into_iter().map(|(number, episodes, air)| Season { number, name: json!(""), episodes, year: String::new(), air_date: air, upcoming: false, aired: episodes }).collect(),
    }
}

impl Setup {
    fn set(&self, id: &str, d: TvDetails) {
        self.mock.w().tv.insert(id.to_string(), d);
    }
}

fn keys(l: &[Value]) -> Vec<String> {
    l.iter().map(|a| a["key"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn nouvel_episode_recent_alerte_episode_pas_encore_recupere() {
    let s = setup(vec![tv(json!({}))]);
    s.set("1", details(3, 5, day(-2), None));
    let l = s.alerts.list().await;
    assert_eq!(l.len(), 1);
    assert_eq!((l[0]["kind"].clone(), l[0]["season"].clone(), l[0]["episode"].clone(), l[0]["state"].clone(), l[0]["key"].clone()), (json!("episode"), json!(3), json!(5), json!("wait"), json!("tv1:S3E5")));
}

#[tokio::test]
async fn episode_trop_ancien_ou_saison_non_suivie_pas_dalerte() {
    let s = setup(vec![tv(json!({ "sinceSeason": 4 })), tv(json!({ "id": 2 }))]);
    s.set("1", details(3, 5, day(-2), None)); // saison 3 < suivie depuis la 4
    s.set("2", details(1, 5, day(-20), None)); // plus de 14 jours
    assert!(s.alerts.list().await.is_empty());
}

#[tokio::test]
async fn etat_envoye_a_qbittorrent_puis_deja_sur_le_serveur() {
    let s = setup(vec![tv(json!({ "grabbed": ["S3E5"] }))]);
    s.set("1", details(3, 5, day(-1), None));
    assert_eq!(s.alerts.list().await[0]["state"], "sent");
    s.mock.w().on_plex = vec![5];
    s.alerts.invalidate();
    assert_eq!(s.alerts.list().await[0]["state"], "plex");
}

#[tokio::test]
async fn saison_mise_en_ligne_dun_coup_ou_premier_episode_nouvelle_saison() {
    let s = setup(vec![tv(json!({})), tv(json!({ "id": 2 }))]);
    s.set("1", details(2, 8, day(-1), Some(vec![(2, 8, day(-1))])));
    let mut d2 = details(4, 1, day(0), None);
    d2.id = json!(2);
    s.set("2", d2);
    let l = s.alerts.list().await;
    let a = l.iter().find(|x| x["id"] == 1).unwrap();
    let b = l.iter().find(|x| x["id"] == 2).unwrap();
    assert_eq!((a["kind"].clone(), a["count"].clone()), (json!("season"), json!(8)));
    assert_eq!((b["kind"].clone(), b["count"].clone()), (json!("season"), json!(1)));
    // saison complète : il faut les 8 épisodes pour être « déjà sur le serveur »
    let w = setup(vec![tv(json!({}))]);
    w.set("1", details(2, 8, day(-1), Some(vec![(2, 8, day(-1))])));
    w.mock.w().on_plex = vec![1, 2, 3];
    assert_eq!(w.alerts.list().await[0]["state"], "wait");
    w.mock.w().on_plex = (1..=8).collect();
    w.alerts.invalidate();
    assert_eq!(w.alerts.list().await[0]["state"], "plex");
}

#[tokio::test]
async fn masquer_une_alerte_elle_disparait_le_prochain_episode_en_cree_une_autre_et_cest_conserve() {
    let s = setup(vec![tv(json!({}))]);
    s.set("1", details(3, 5, day(-1), None));
    assert_eq!(s.alerts.list().await.len(), 1);
    s.alerts.dismiss("tv1:S3E5");
    assert_eq!(s.alerts.list().await.len(), 0);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(s.dir.path().join("alerts.json")).unwrap()).unwrap();
    assert_eq!(saved["dismissed"], json!(["tv1:S3E5"]));
    // après un redémarrage
    let again = Alerts::new(s.watcher.clone(), s.mock.clone(), s.dir.path().join("alerts.json"));
    assert_eq!(again.list().await.len(), 0);
    s.set("1", details(3, 6, day(0), None));
    s.alerts.invalidate();
    assert_eq!(keys(&s.alerts.list().await), vec!["tv1:S3E6"]);
    s.alerts.dismiss_all().await;
    assert_eq!(s.alerts.list().await.len(), 0);
}

#[tokio::test]
async fn film_sorti_recemment_oui_pas_encore_sorti_non_envoye_ou_deja_sur_le_serveur() {
    let s = setup(vec![
        json!({ "id": 10, "type": "movie", "title": "A", "date": day(-3), "sent": true }),
        json!({ "id": 11, "type": "movie", "title": "B", "date": day(5) }),
        json!({ "id": 12, "type": "movie", "title": "C", "date": day(-40) }),
        json!({ "id": 13, "type": "movie", "title": "D", "date": day(-1) }),
    ]);
    let l = s.alerts.list().await;
    let got: Vec<_> = l.iter().map(|a| (a["id"].clone(), a["state"].clone())).collect();
    assert_eq!(got, vec![(json!(13), json!("wait")), (json!(10), json!("sent"))]);
    s.mock.w().present = true;
    s.alerts.invalidate();
    assert!(s.alerts.list().await.iter().all(|a| a["state"] == "plex"));
}

#[tokio::test]
async fn serie_terminee_reveillee_pour_que_le_prochain_passage_cherche_le_nouvel_episode() {
    let s = setup(vec![tv(json!({ "done": true }))]);
    s.set("1", details(2, 1, day(0), None));
    s.alerts.list().await;
    let it = &s.watcher.items()[0];
    assert_eq!((it["done"].clone(), it["wokeFor"].clone()), (json!(false), json!("S2E1")));
    // déjà sur le serveur : rien à réveiller
    let w = setup(vec![tv(json!({ "done": true }))]);
    w.set("1", details(2, 1, day(0), None));
    w.mock.w().on_plex = vec![1];
    w.alerts.list().await;
    assert_eq!(w.watcher.items()[0]["done"], true);
}

#[tokio::test]
async fn tmdb_en_panne_pour_un_titre_les_autres_alertes_restent() {
    let s = setup(vec![tv(json!({})), tv(json!({ "id": 2, "title": "B" }))]);
    let mut d = details(1, 2, day(0), None);
    d.id = json!(2);
    s.set("2", d);
    s.mock.w().fail.insert("1".into());
    let l = s.alerts.list().await;
    assert_eq!(l.iter().map(|a| a["id"].clone()).collect::<Vec<_>>(), vec![json!(2)]);
}

#[tokio::test]
async fn le_plus_recent_dabord_12_alertes_au_plus() {
    let items: Vec<Value> = (0..15).map(|i| tv(json!({ "id": i + 1, "title": format!("S{i:02}") }))).collect();
    let s = setup(items);
    for i in 0..15i64 {
        let mut d = details(1, 3, day(-(i % 10)), Some(vec![(1, 10, day(-60))]));
        d.id = json!(i + 1);
        s.set(&(i + 1).to_string(), d);
    }
    let l = s.alerts.list().await;
    assert_eq!(l.len(), 12);
    for w in l.windows(2) {
        assert!(w[0]["date"].as_str().unwrap() >= w[1]["date"].as_str().unwrap());
    }
}

// Une série « à jour » doit repartir sans que personne n'ouvre la page d'accueil, et une seule fois par épisode.
#[tokio::test]
async fn serie_terminee_reveillee_en_tache_de_fond_par_un_nouvel_episode() {
    let s = setup(vec![tv(json!({ "done": true, "grabbed": ["S1E1"] })), tv(json!({ "id": 2, "done": true })), json!({ "id": 3, "type": "movie", "title": "Film", "done": true })]);
    let done = |i: usize| s.watcher.items()[i]["done"].clone();
    s.set("1", details(1, 1, day(-1), None));
    s.set("2", details(1, 10, day(-90), None));
    s.alerts.wake_finished().await;
    assert_eq!((done(0), done(1), done(2)), (json!(true), json!(true), json!(true)), "rien de nouveau : personne n'est réveillé");
    s.set("1", details(1, 2, day(-1), None));
    s.watcher.set_enabled(false);
    s.alerts.wake_finished().await;
    assert_eq!(done(0), true, "suivi coupé : on ne touche à rien");
    s.watcher.set_enabled(true);
    s.alerts.wake_finished().await;
    assert_eq!((done(0), done(1)), (json!(false), json!(true)), "seule la série qui a un nouvel épisode repart");
    assert!(!s.watcher.wake("tv1", "S1E2"), "déjà réveillée pour cet épisode");
    // TMDB en panne pour un titre : les autres sont quand même vérifiés
    let s = setup(vec![tv(json!({ "done": true })), tv(json!({ "id": 2, "done": true }))]);
    s.mock.w().fail.insert("1".into());
    s.set("2", details(1, 2, day(0), None));
    s.alerts.wake_finished().await;
    assert_eq!(s.watcher.items()[1]["done"], false);
}

#[tokio::test]
async fn tout_masquer_vaut_aussi_pour_les_titres_disponibles() {
    let s = setup(vec![tv(json!({ "mode": "manual", "ready": ["S3E5"] }))]);
    s.set("1", details(3, 5, day(-1), None));
    assert_eq!(keys(&s.alerts.list().await), vec!["ready:tv1:S3E5"]);
    s.alerts.dismiss_all().await;
    assert!(s.alerts.list().await.is_empty());
}
