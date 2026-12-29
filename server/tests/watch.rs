mod common;
use common::*;
use kesal_findarr::tmdb::{Season, TvDetails};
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
async fn serie_plex_en_panne_apres_un_envoi_l_episode_n_est_pas_renvoye() {
    let s = setup(1, false);
    let season = |n: i64| Season { number: n, name: json!(format!("Saison {n}")), episodes: 8, year: String::new(), air_date: String::new(), upcoming: false, aired: 1 };
    s.mock.w().tv.insert("2".into(), TvDetails { id: json!("2"), last: None, seasons: vec![season(1), season(2)] });
    s.w.add(&json!({ "id": 2, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.mock.w().series = vec![rel("S.S01E01.MULTi.VFF.1080p.H265"), rel("S.S02E01.MULTi.VFF.1080p.H265")];
    s.mock.w().fail.insert("plex-S2".into());
    assert_eq!(s.pass(true).await.1, vec!["S.S01E01.MULTi.VFF.1080p.H265"]);
    assert!(s.pass(true).await.1.is_empty(), "déjà parti, même si la vérification s'est arrêtée en route");
    s.mock.w().fail.clear();
    assert_eq!(s.pass(true).await.1, vec!["S.S02E01.MULTi.VFF.1080p.H265"], "la suite est prise dès que Plex répond");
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
    assert_eq!(s.w.list()["prefs"], json!({ "lang": "vf", "codec": "h265", "vostfrDays": 0, "av1Days": 0, "everyMin": 15 }));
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

// Option « VOSTFR après N jours » : coupée par défaut (que du français) ; activée, on laisse N jours à la VF, puis on prend la VOSTFR.
#[tokio::test]
async fn vostfr_jamais_par_defaut_et_apres_le_delai_si_l_option_est_activee() {
    let s = setup(0, true);
    s.w.set_prefs(&json!({ "lang": "multivff", "codec": "any" }));
    assert_eq!(s.w.list()["prefs"]["vostfrDays"], 0, "coupée par défaut");
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![rel("F.VOSTFR.1080p.H265")];
    assert!(s.pass(false).await.1.is_empty());
    assert!(s.w.list()["items"][0]["note"].as_str().unwrap().contains("pas encore en MULTI VFF"), "option coupée : la VOSTFR est ignorée");

    // Option activée : 2 jours d'attente, annoncés dans la note, puis la VOSTFR est prise.
    s.w.set_prefs(&json!({ "vostfrDays": 2 }));
    assert!(s.pass(true).await.1.is_empty());
    let note = s.w.list()["items"][0]["note"].as_str().unwrap().to_string();
    assert!(note.contains("VOSTFR") && note.contains("version française"), "{note}");
    // Le temps passe (on recule la date de première vue de 3 jours) : au passage suivant, la VOSTFR part.
    let file = s._dir.path().join("watch.json");
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let vieux = v["items"][0]["vfSince"]["film"].as_i64().unwrap() - 3 * 24 * 3600 * 1000;
    v["items"][0]["vfSince"]["film"] = json!(vieux);
    std::fs::write(&file, serde_json::to_string(&v).unwrap()).unwrap();
    let w2 = Watcher::new(file, s.mock.clone());
    s.mock.w().taken.clear();
    w2.run_once(true).await;
    assert_eq!(s.mock.w().taken, vec!["F.VOSTFR.1080p.H265"]);
    assert_eq!(w2.list()["items"][0]["done"], true);
}

// La VF qui sort pendant l'attente est prise, pas la VOSTFR.
#[tokio::test]
async fn la_vf_sortie_pendant_l_attente_est_prise_a_la_place_de_la_vostfr() {
    let s = setup(0, true);
    s.w.set_prefs(&json!({ "lang": "multivff", "codec": "any", "vostfrDays": 3 }));
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![rel("F.VOSTFR.1080p.H265")];
    assert!(s.pass(true).await.1.is_empty(), "on attend la VF");
    s.mock.w().movie.push(rel("F.MULTi.VFF.1080p.H265"));
    assert_eq!(s.pass(true).await.1, vec!["F.MULTi.VFF.1080p.H265"]);
}

#[tokio::test]
async fn reglage_vostfr_borne_et_ignore_si_langue_peu_importe() {
    let s = setup(0, true);
    s.w.set_prefs(&json!({ "vostfrDays": 9999 }));
    assert_eq!(s.w.list()["prefs"]["vostfrDays"], 60);
    s.w.set_prefs(&json!({ "vostfrDays": -4 }));
    assert_eq!(s.w.list()["prefs"]["vostfrDays"], 0);
    s.w.set_prefs(&json!({ "vostfrDays": "abc" }));
    assert_eq!(s.w.list()["prefs"]["vostfrDays"], 0);
}

// Série : l'attente de la VF se compte épisode par épisode ; l'épisode en VF part tout de suite, celui qui n'a que la VOSTFR attend.
#[tokio::test]
async fn serie_vostfr_acceptee_apres_le_delai_seulement_pour_l_episode_concerne() {
    let s = setup(2, false);
    s.w.set_prefs(&json!({ "lang": "multivff", "codec": "any", "vostfrDays": 2 }));
    s.w.add(&json!({ "id": 2, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.mock.w().series = vec![rel("S.S01E01.MULTi.VFF.1080p.H265"), rel("S.S01E02.VOSTFR.1080p.H265")];
    assert_eq!(s.pass(false).await.1, vec!["S.S01E01.MULTi.VFF.1080p.H265"], "la VF part, la VOSTFR attend");
    let file = s._dir.path().join("watch.json");
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let vieux = v["items"][0]["vfSince"]["S1E2"].as_i64().expect("attente notée pour E02") - 3 * 24 * 3600 * 1000;
    v["items"][0]["vfSince"]["S1E2"] = json!(vieux);
    std::fs::write(&file, serde_json::to_string(&v).unwrap()).unwrap();
    let w2 = Watcher::new(file, s.mock.clone());
    s.mock.w().taken.clear();
    w2.run_once(true).await;
    assert_eq!(s.mock.w().taken, vec!["S.S01E02.VOSTFR.1080p.H265"]);
}

// Option « Si l'AV1 tarde » : sans délai (défaut) le H265 part de suite ; avec délai on attend l'AV1, puis on prend le H265.
#[tokio::test]
async fn av1_attendu_n_jours_puis_h265_si_l_av1_ne_vient_pas() {
    let s = setup(0, true);
    s.w.set_prefs(&json!({ "lang": "any", "codec": "h265av1" }));
    assert_eq!(s.w.list()["prefs"]["av1Days"], 0, "sans attente par défaut");
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![rel("F.MULTi.VFF.1080p.H265")];
    assert_eq!(s.pass(true).await.1, vec!["F.MULTi.VFF.1080p.H265"], "délai 0 : le H265 part tout de suite");

    let s = setup(0, true);
    s.w.set_prefs(&json!({ "lang": "any", "codec": "h265av1", "av1Days": 3 }));
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![rel("F.MULTi.VFF.1080p.H265")];
    assert!(s.pass(true).await.1.is_empty(), "on attend l'AV1");
    let note = s.w.list()["items"][0]["note"].as_str().unwrap().to_string();
    assert!(note.contains("H265") && note.contains("AV1"), "{note}");
    // 4 jours plus tard (date de première vue reculée), toujours pas d'AV1 : le H265 part.
    let file = s._dir.path().join("watch.json");
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let vieux = v["items"][0]["av1Since"]["film"].as_i64().expect("attente notée") - 4 * 24 * 3600 * 1000;
    v["items"][0]["av1Since"]["film"] = json!(vieux);
    std::fs::write(&file, serde_json::to_string(&v).unwrap()).unwrap();
    let w2 = Watcher::new(file, s.mock.clone());
    s.mock.w().taken.clear();
    w2.run_once(true).await;
    assert_eq!(s.mock.w().taken, vec!["F.MULTi.VFF.1080p.H265"]);
    assert_eq!(w2.list()["items"][0]["done"], true);
}

#[tokio::test]
async fn l_av1_sorti_pendant_l_attente_est_pris_a_la_place_du_h265() {
    let s = setup(0, true);
    s.w.set_prefs(&json!({ "lang": "any", "codec": "h265av1", "av1Days": 5 }));
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![rel("F.MULTi.VFF.1080p.H265")];
    assert!(s.pass(true).await.1.is_empty());
    s.mock.w().movie.push(rel("F.MULTi.VFF.1080p.AV1"));
    assert_eq!(s.pass(true).await.1, vec!["F.MULTi.VFF.1080p.AV1"]);
}

#[tokio::test]
async fn l_attente_de_l_av1_ne_concerne_que_le_choix_av1_de_preference() {
    let s = setup(0, true);
    s.w.set_prefs(&json!({ "lang": "any", "codec": "h265", "av1Days": 5 }));
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![rel("F.MULTi.VFF.1080p.H265")];
    assert_eq!(s.pass(true).await.1, vec!["F.MULTi.VFF.1080p.H265"], "codec « H265 » : jamais d'attente");
}

#[tokio::test]
async fn reglage_av1_borne() {
    let s = setup(0, true);
    s.w.set_prefs(&json!({ "av1Days": 9999 }));
    assert_eq!(s.w.list()["prefs"]["av1Days"], 30);
    s.w.set_prefs(&json!({ "av1Days": -2 }));
    assert_eq!(s.w.list()["prefs"]["av1Days"], 0);
}

// Série : l'attente se compte épisode par épisode ; l'épisode déjà en AV1 part, celui qui n'a que du H265 attend.
#[tokio::test]
async fn serie_av1_attendu_seulement_pour_l_episode_sans_av1() {
    let s = setup(2, false);
    s.w.set_prefs(&json!({ "lang": "any", "codec": "h265av1", "av1Days": 2 }));
    s.w.add(&json!({ "id": 2, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.mock.w().series = vec![rel("S.S01E01.MULTi.VFF.1080p.AV1"), rel("S.S01E02.MULTi.VFF.1080p.H265")];
    assert_eq!(s.pass(false).await.1, vec!["S.S01E01.MULTi.VFF.1080p.AV1"], "l'AV1 part, le H265 attend");
    let file = s._dir.path().join("watch.json");
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let vieux = v["items"][0]["av1Since"]["S1E2"].as_i64().expect("attente notée pour E02") - 3 * 24 * 3600 * 1000;
    v["items"][0]["av1Since"]["S1E2"] = json!(vieux);
    std::fs::write(&file, serde_json::to_string(&v).unwrap()).unwrap();
    let w2 = Watcher::new(file, s.mock.clone());
    s.mock.w().taken.clear();
    w2.run_once(true).await;
    assert_eq!(s.mock.w().taken, vec!["S.S01E02.MULTi.VFF.1080p.H265"]);
}

// Un AV1 sans aucune source ne passe plus devant un H265 vivant ; mais la langue compte toujours plus que les sources.
#[test]
fn une_version_sans_source_ne_passe_pas_devant_une_version_vivante() {
    use kesal_findarr::release::{best_of, pick};
    let r = |n: &str, seeders: f64| kesal_findarr::torznab::Release { seeders, ..rel(n) };
    let name = |l: &[kesal_findarr::torznab::Release]| pick(l).unwrap().name;
    assert_eq!(name(&[r("F.MULTi.1080p.AV1", 0.0), r("F.MULTi.1080p.H265", 500.0)]), "F.MULTi.1080p.H265");
    assert_eq!(name(&[r("F.MULTi.1080p.AV1", 1.0), r("F.MULTi.1080p.H265", 500.0)]), "F.MULTi.1080p.AV1", "une source suffit : le codec décide");
    assert_eq!(name(&[r("F.MULTi.1080p.AV1", 0.0), r("F.MULTi.1080p.H265", 0.0)]), "F.MULTi.1080p.AV1", "nombre de sources inconnu : comme avant");
    assert_eq!(name(&[r("F.MULTi.1080p.AV1", 0.0), r("F.MULTi.2160p.H265", 9.0)]), "F.MULTi.2160p.H265");
    assert_eq!(name(&[r("F.FRENCH.1080p.H265", 0.0), r("F.VOSTFR.1080p.AV1", 90.0)]), "F.FRENCH.1080p.H265", "pas de VOSTFR à la place du français");
    assert_eq!(best_of(&[r("F.FRENCH.1080p.H265", 0.0), r("F.VOSTFR.1080p.AV1", 90.0)]).unwrap().name, "F.FRENCH.1080p.H265");
}

#[tokio::test]
async fn un_telechargement_envoye_par_le_suivi_est_surveille_jusqu_a_la_fin() {
    let s = setup(0, true);
    let torrent = "d4:infod4:name1:aee";
    let hash = kesal_findarr::qbit::info_hash(torrent.as_bytes()).unwrap().unwrap();
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.mock.w().movie = vec![kesal_findarr::torznab::Release { id: torrent.into(), ..rel("F.MULTi.VFF.1080p.H265") }];
    s.pass(false).await;
    let file = s._dir.path().join("watch.json");
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!((&saved["sent"][0]["hash"], &saved["sent"][0]["key"]), (&json!(hash), &json!("movie1")));

    // Reprise un jour plus tard, avec l'avancement donné par le client.
    let later = |progress: Option<f64>| {
        let mut v = saved.clone();
        v["sent"][0]["at"] = json!(chrono::Utc::now().timestamp_millis() - 25 * 3600 * 1000);
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("watch.json");
        std::fs::write(&f, v.to_string()).unwrap();
        let mock = Mock::new();
        mock.w().progress = progress.map(|p| [(hash.clone(), p)].into());
        (Watcher::new(f.clone(), mock.clone()), mock, f, dir)
    };
    let left = |f: &std::path::Path| serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(f).unwrap()).unwrap()["sent"].as_array().unwrap().len();
    let (w, mock, f, _d) = later(Some(0.0));
    w.run_once(false).await;
    w.run_once(false).await;
    assert_eq!(mock.w().stuck.len(), 1, "signalé une seule fois");
    assert!(w.list()["items"][0]["note"].as_str().unwrap().contains("toujours pas téléchargé"));
    assert!(mock.w().taken.is_empty(), "rien n'est relancé tout seul");
    mock.w().progress = Some([(hash.clone(), 1.0)].into());
    w.run_once(false).await;
    assert_eq!(left(&f), 0, "fini : on n'y pense plus");
    let (w, mock, f, _d) = later(Some(1.0));
    w.run_once(false).await;
    assert_eq!((mock.w().stuck.len(), left(&f)), (0, 0));
    let (w, mock, f, _d) = later(None);
    w.run_once(false).await;
    assert_eq!((mock.w().stuck.len(), left(&f)), (0, 1), "client injoignable : on redemandera");
}

// Rythme de lecture du flux : 15 min par défaut, réglable, gardé après redémarrage, jamais sous 10 min ; il ne relance pas de recherche.
#[tokio::test]
async fn rythme_de_lecture_du_flux_reglable() {
    use std::time::Duration;
    let min = |n: u64| Duration::from_secs(n * 60);
    let s = setup(0, true);
    assert_eq!(s.w.list()["prefs"]["everyMin"], 15);
    assert!(!s.w.pass_due(min(14)) && s.w.pass_due(min(15)));
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.pass(true).await;
    let hit = s.w.list()["items"][0]["hit"].clone();
    s.w.set_prefs(&json!({ "everyMin": 60 }));
    assert_eq!(s.w.list()["items"][0]["hit"], hit, "changer le rythme ne force pas de recherche");
    assert!(!s.w.pass_due(min(59)) && s.w.pass_due(min(60)));
    s.w.set_prefs(&json!({ "codec": "any" }));
    assert_eq!(s.w.list()["prefs"]["everyMin"], 60, "un autre réglage n'y touche pas");
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(s._dir.path().join("watch.json")).unwrap()).unwrap();
    assert_eq!(saved["prefs"]["everyMin"], 60);
    for (given, kept) in [(json!(1), 10), (json!(99999), 1440), (json!(0), 1440), (json!("abc"), 1440), (json!(null), 1440)] {
        s.w.set_prefs(&json!({ "everyMin": given }));
        assert_eq!(s.w.list()["prefs"]["everyMin"], kept);
    }
}

/// Deux saisons de 8 épisodes, toutes sorties.
fn deux_saisons(mock: &Mock) {
    let season = |n: i64| Season { number: n, name: json!(format!("Saison {n}")), episodes: 8, year: String::new(), air_date: String::new(), upcoming: false, aired: 8 };
    mock.w().tv.insert("7".into(), TvDetails { id: json!("7"), last: None, seasons: vec![season(1), season(2)] });
}

#[tokio::test]
async fn suivre_la_saison_2_ne_prend_pas_lintegrale() {
    let s = setup(8, false);
    deux_saisons(&s.mock);
    s.w.add(&json!({ "id": 7, "type": "tv", "title": "Serie", "season": 2 })).await.unwrap();
    let mut integrale = rel("S.S01-S02.MULTi.VFF.1080p.H265");
    integrale.seeders = 500.0;
    s.mock.w().series = vec![integrale.clone()];
    assert!(s.pass(true).await.1.is_empty(), "l'intégrale ramènerait la saison 1");
    s.mock.w().series = vec![integrale, rel("S.S02.MULTi.VFF.1080p.H265")];
    assert_eq!(s.pass(true).await.1, vec!["S.S02.MULTi.VFF.1080p.H265"]);
}

#[tokio::test]
async fn lintegrale_nest_prise_quune_fois_quand_tout_est_suivi() {
    let s = setup(8, false);
    deux_saisons(&s.mock);
    s.w.add(&json!({ "id": 7, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.mock.w().series = vec![rel("S.S01-S02.MULTi.VFF.1080p.H265")];
    assert_eq!(s.pass(true).await.1, vec!["S.S01-S02.MULTi.VFF.1080p.H265"]);
    assert!(s.pass(true).await.1.is_empty());
}

#[tokio::test]
async fn mode_manuel_propose_previent_une_fois_puis_telecharge_au_clic() {
    let s = setup(2, false);
    s.w.add(&json!({ "id": 7, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    assert!(s.w.set_item("tv7", &json!({ "mode": "manual" })));
    s.mock.w().series = vec![rel("S.S01E01.MULTi.VFF.1080p.H265"), rel("S.S01E02.MULTi.VFF.1080p.H265")];
    assert!(s.pass(true).await.1.is_empty(), "rien n'est pris sans accord");
    assert_eq!(s.w.list()["items"][0]["ready"], json!(["S1E1", "S1E2"]));
    s.pass(true).await;
    assert_eq!(s.mock.w().offered, vec!["Serie S01 E1, E2"], "prévenu une seule fois");
    s.pass(false).await;
    assert_eq!(s.w.list()["items"][0]["ready"], json!(["S1E1", "S1E2"]), "reste proposé sans nouvelle recherche");
    s.mock.w().taken.clear();
    assert_eq!(s.w.fetch("tv7").await, Some(2));
    assert_eq!(s.mock.w().taken.len(), 2);
    let item = s.w.list()["items"][0].clone();
    assert!(item.get("ready").is_none() && item.get("go").is_none() && item["mode"] == "manual", "{item}");
}

#[tokio::test]
async fn une_langue_propre_au_titre_passe_avant_le_reglage_general() {
    let s = setup(1, false);
    s.w.add(&json!({ "id": 7, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.mock.w().series = vec![rel("S.S01E01.FRENCH.1080p.H265")];
    assert!(s.pass(true).await.1.is_empty(), "le réglage général exige MULTI VFF");
    s.w.set_item("tv7", &json!({ "lang": "vf" }));
    assert_eq!(s.pass(true).await.1, vec!["S.S01E01.FRENCH.1080p.H265"]);
    assert_eq!(s.w.automatic(), vec![(true, 7)]);
}

#[tokio::test]
async fn film_en_mode_manuel() {
    let s = setup(0, true);
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2020-01-01" })).await.unwrap();
    s.w.set_item("movie1", &json!({ "mode": "manual" }));
    s.mock.w().movie = vec![rel("F.MULTi.VFF.1080p.H265")];
    assert!(s.pass(true).await.1.is_empty());
    assert_eq!(s.w.list()["items"][0]["ready"], json!(["film"]));
    assert!(s.w.automatic().is_empty());
    assert_eq!(s.w.fetch("movie1").await, Some(1));
    assert_eq!(s.w.list()["items"][0]["done"], true);
}

#[tokio::test]
async fn un_clic_prend_six_episodes_et_propose_toujours_le_reste() {
    let s = setup(8, false);
    s.w.add(&json!({ "id": 7, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.w.set_item("tv7", &json!({ "mode": "manual" }));
    s.mock.w().series = (1..=8).map(|e| rel(&format!("S.S01E0{e}.MULTi.VFF.1080p.H265"))).collect();
    s.pass(true).await;
    assert_eq!(s.w.list()["items"][0]["note"], "🟢 Disponible : S01 E1-E8");
    assert_eq!(s.w.fetch("tv7").await, Some(6));
    assert_eq!(s.w.list()["items"][0]["ready"], json!(["S1E7", "S1E8"]));
    assert_eq!(s.w.fetch("tv7").await, Some(2));
    assert!(s.w.list()["items"][0].get("ready").is_none());
}

#[tokio::test]
async fn une_integrale_ne_couvre_pas_les_episodes_a_venir() {
    let s = setup(8, false);
    let season = |n: i64, aired: i64| Season { number: n, name: json!(format!("Saison {n}")), episodes: 8, year: String::new(), air_date: String::new(), upcoming: false, aired };
    s.mock.w().tv.insert("7".into(), TvDetails { id: json!("7"), last: None, seasons: vec![season(1, 8), season(2, 3)] });
    s.w.add(&json!({ "id": 7, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.mock.w().series = vec![rel("S.S01-S02.MULTi.VFF.1080p.H265")];
    assert_eq!(s.pass(true).await.1.len(), 1);
    s.mock.w().tv.insert("7".into(), TvDetails { id: json!("7"), last: None, seasons: vec![season(1, 8), season(2, 4)] });
    s.mock.w().series = vec![rel("S.S02E04.MULTi.VFF.1080p.H265")];
    assert_eq!(s.pass(true).await.1, vec!["S.S02E04.MULTi.VFF.1080p.H265"], "l'épisode 4 sort plus tard : il est pris");
}

#[tokio::test]
async fn les_packs_au_dela_de_six_restent_proposes() {
    let s = setup(8, false);
    let season = |n: i64| Season { number: n, name: json!(format!("Saison {n}")), episodes: 8, year: String::new(), air_date: String::new(), upcoming: false, aired: 8 };
    s.mock.w().tv.insert("7".into(), TvDetails { id: json!("7"), last: None, seasons: (1..=8).map(season).collect() });
    s.w.add(&json!({ "id": 7, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.w.set_item("tv7", &json!({ "mode": "manual" }));
    s.mock.w().series = (1..=8).map(|n| rel(&format!("S.S0{n}.MULTi.VFF.1080p.H265"))).collect();
    s.pass(true).await;
    assert_eq!(s.w.fetch("tv7").await, Some(6));
    assert_eq!(s.w.list()["items"][0]["ready"].as_array().unwrap().len(), 16, "S07 et S08 restent proposées");
    assert_eq!(s.w.fetch("tv7").await, Some(2));
}

#[tokio::test]
async fn un_film_propose_avant_sa_date_garde_sa_note() {
    let s = setup(0, true);
    s.w.add(&json!({ "id": 1, "type": "movie", "title": "Film", "date": "2999-01-01" })).await.unwrap();
    s.w.set_item("movie1", &json!({ "mode": "manual" }));
    s.mock.w().movie = vec![rel("F.MULTi.VFF.1080p.H265")];
    s.pass(true).await;
    let note = s.w.list()["items"][0]["note"].clone();
    assert!(note.as_str().unwrap().contains("Disponible"), "{note}");
    s.pass(false).await;
    assert_eq!(s.w.list()["items"][0]["note"], note);
    assert_eq!(s.w.note("movie1"), note.as_str().unwrap());
}

#[tokio::test]
async fn changer_de_mode_pendant_une_verification_compte() {
    let s = setup(1, false);
    s.w.add(&json!({ "id": 7, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.w.set_item("tv7", &json!({ "mode": "manual" }));
    s.mock.w().series = vec![rel("S.S01E01.MULTi.VFF.1080p.H265")];
    s.mock.w().slow = 80;
    let w = s.w.clone();
    let run = tokio::spawn(async move { w.run_once(true).await });
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    s.w.set_item("tv7", &json!({ "mode": "auto" }));
    run.await.unwrap();
    assert!(s.w.list()["items"][0].get("ready").is_none(), "en Auto, plus rien à proposer");
    assert_eq!(s.pass(false).await.1, vec!["S.S01E01.MULTi.VFF.1080p.H265"], "pris dès le passage suivant, sans rien de neuf dans le flux");
}

#[tokio::test]
async fn fermer_lappli_ninterrompt_pas_un_telechargement_demande() {
    let s = setup(3, false);
    s.w.add(&json!({ "id": 7, "type": "tv", "title": "Serie", "season": 1 })).await.unwrap();
    s.w.set_item("tv7", &json!({ "mode": "manual" }));
    s.mock.w().series = (1..=3).map(|e| rel(&format!("S.S01E0{e}.MULTi.VFF.1080p.H265"))).collect();
    s.pass(true).await;
    s.mock.w().slow = 20;
    // la page se ferme : la demande est abandonnée en cours de route
    assert!(tokio::time::timeout(std::time::Duration::from_millis(50), s.w.fetch("tv7")).await.is_err());
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    let item = s.w.list()["items"][0].clone();
    assert_eq!(item["grabbed"], json!(["S1E1", "S1E2", "S1E3"]), "tout ce qui est parti est noté");
    assert!(item.get("ready").is_none());
}
