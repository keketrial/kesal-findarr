mod common;
use common::*;
use kesal_findarr::watch::Watcher;
use serde_json::json;
use std::sync::Arc;

struct Setup {
    w: Arc<Watcher>,
    mock: Arc<Mock>,
    _dir: tempfile::TempDir,
}

fn setup(aired: i64, upcoming: bool) -> Setup {
    let mock = Mock::new();
    {
        let mut w = mock.w();
        w.aired = aired;
        w.upcoming = upcoming;
    }
    let dir = tempfile::tempdir().unwrap();
    let w = Watcher::new(dir.path().join("watch.json"), mock.clone());
    Setup { w, mock, _dir: dir }
}

impl Setup {
    /// Un passage : les appels faits et les fichiers pris pendant ce passage.
    async fn pass(&self, force: bool) -> (Vec<String>, Vec<String>) {
        {
            let mut w = self.mock.w();
            w.calls.clear();
            w.taken.clear();
        }
        self.w.run_once(force).await;
        let w = self.mock.w();
        (w.calls.clone(), w.taken.clone())
    }
}

#[tokio::test]
async fn liste_vide_aucune_demande() {
    let s = setup(0, true);
    assert!(s.pass(false).await.0.is_empty());
}

#[tokio::test]
async fn film_attend_la_version_voulue_puis_telecharge_quand_le_flux_la_signale() {
    let s = setup(0, true);
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![rel("F.MULTi.VFF.1080p.AV1"), rel("F.MULTi.VFQ.1080p.x265"), rel("F.FRENCH.1080p.H265")];
    assert!(s.pass(false).await.1.is_empty(), "aucune ne correspond à MULTI VFF H265");
    assert!(s.w.list()["items"][0]["note"].as_str().unwrap().contains("pas encore en MULTI VFF H265"));
    assert_eq!(s.pass(false).await.0, vec!["flux"], "ensuite : seulement le flux");
    {
        let mut w = s.mock.w();
        w.movie.push(rel("F.MULTi.VF2.1080p.HEVC"));
        w.feed = vec![feed_item("movie", "1")];
    }
    assert_eq!(s.pass(false).await.1, vec!["F.MULTi.VF2.1080p.HEVC"]);
    assert_eq!(s.w.list()["items"][0]["done"], true);
}

#[tokio::test]
async fn film_pas_encore_sorti_pris_des_quil_apparait_dans_le_flux() {
    let s = setup(0, true);
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2999-01-01" })).await.unwrap();
    s.pass(false).await; // première recherche, rien
    s.mock.w().movie = vec![rel("F.MULTi.VFF.1080p.H265")];
    assert!(s.pass(false).await.1.is_empty(), "pas de signal : on ne cherche pas");
    s.mock.w().feed = vec![feed_item("movie", "1")];
    assert_eq!(s.pass(false).await.1, vec!["F.MULTi.VFF.1080p.H265"]);
}

#[tokio::test]
async fn les_versions_cam_ts_sont_ignorees() {
    let s = setup(0, true);
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![rel("F.MULTi.VFF.CAM.1080p.H265")];
    assert!(s.pass(false).await.1.is_empty());
}

#[tokio::test]
async fn serie_un_episode_diffuse_et_disponible_est_pris_pas_deux_fois() {
    let s = setup(2, false);
    s.w.add(&json!({ "id": 2, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.mock.w().series = vec![rel("S.S01E01.MULTi.VFF.1080p.H265"), rel("S.S01E02.VOSTFR.1080p.H265")];
    assert_eq!(s.pass(false).await.1, vec!["S.S01E01.MULTi.VFF.1080p.H265"]);
    assert!(s.pass(true).await.1.is_empty(), "même en forçant : déjà pris");
}

#[tokio::test]
async fn serie_les_episodes_deja_sur_plex_ne_sont_pas_repris() {
    let s = setup(2, false);
    s.mock.w().on_plex = vec![1];
    s.w.add(&json!({ "id": 2, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.mock.w().series = vec![rel("S.S01E01.MULTi.VFF.1080p.H265"), rel("S.S01E02.MULTi.VFF.1080p.H265")];
    assert_eq!(s.pass(false).await.1, vec!["S.S01E02.MULTi.VFF.1080p.H265"]);
}

#[tokio::test]
async fn serie_episode_chez_lindexeur_avant_lannonce_tmdb_pris_sur_signal_du_flux() {
    let s = setup(0, true);
    s.w.add(&json!({ "id": 2, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.pass(false).await;
    s.mock.w().series = vec![rel("S.S01E01.MULTi.VFF.1080p.H265")];
    assert!(s.pass(false).await.1.is_empty());
    s.mock.w().feed = vec![feed_item("tv", "2")];
    assert_eq!(s.pass(false).await.1, vec!["S.S01E01.MULTi.VFF.1080p.H265"]);
}

#[tokio::test]
async fn reglages_langue_et_codec_exiges_valeur_inconnue_refusee() {
    let s = setup(0, true);
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![rel("F.FRENCH.1080p.x264")];
    assert!(s.pass(false).await.1.is_empty());
    s.w.set_prefs(&json!({ "lang": "vf", "codec": "bidon" }));
    assert_eq!(s.w.list()["prefs"], json!({ "lang": "vf", "codec": "h265" }));
    s.w.set_prefs(&json!({ "codec": "any" }));
    assert_eq!(s.pass(false).await.1, vec!["F.FRENCH.1080p.x264"]);
}

#[tokio::test]
async fn wake_une_serie_terminee_est_reveillee_une_seule_fois_par_episode() {
    let s = setup(8, false);
    s.mock.w().on_plex = (1..=8).collect();
    s.w.add(&json!({ "id": 1, "type": "tv", "title": "Série", "season": 1 })).await.unwrap();
    s.pass(false).await;
    assert_eq!(s.w.list()["items"][0]["done"], true, "à jour : plus surveillée");
    assert!(s.w.wake("tv1", "S2E1"));
    assert_eq!(s.w.list()["items"][0]["done"], false);
    assert!(!s.w.wake("tv1", "S2E1"), "déjà fait pour cet épisode");
    assert!(!s.w.wake("tv99", "S2E1"), "inconnue");
}

#[tokio::test]
async fn suivi_conserve_sur_disque() {
    let mock = Mock::new();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("watch.json");
    let w = Watcher::new(file.clone(), mock.clone());
    w.add(&json!({ "id": 5, "type": "movie", "title": "Gardé", "date": "2020-01-01" })).await.unwrap();
    w.set_prefs(&json!({ "lang": "multi" }));
    let again = Watcher::new(file, mock);
    assert_eq!(again.list()["items"][0]["title"], "Gardé");
    assert_eq!(again.list()["prefs"]["lang"], "multi");
}
