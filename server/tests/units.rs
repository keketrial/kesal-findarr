mod common;
use common::*;
use kesal_findarr::bundle::{season_bundle, season_plan};
use kesal_findarr::history::History;
use kesal_findarr::mylist::{self, MyList, Saved};
use kesal_findarr::qbit::{info_hash, Qbit};
use kesal_findarr::requests::{self, NewRequest, Requests};
use kesal_findarr::tmdb::{fold, lev, pick_people, similarity};
use kesal_findarr::torznab::Release;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

fn r(name: &str) -> Release {
    rel(name)
}
fn ep(s: i64, n: &[i64]) -> Vec<Release> {
    n.iter().map(|e| r(&format!("X.S0{s}E0{e}.1080p"))).collect()
}
fn names(l: &[Release]) -> Vec<String> {
    l.iter().map(|x| x.name.clone()).collect()
}

// ── bundle ────────────────────────────────────────────────────────────────────

#[test]
fn bundle_saison_sans_pack_un_episode_manquant_est_signale() {
    let b = season_bundle(&ep(1, &[1, 2, 4]), 4, 4, &[]);
    assert_eq!(b.items.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), vec![vec![1], vec![2], vec![4]]);
    assert_eq!(b.missing, vec![3]);
}

#[test]
fn bundle_un_fichier_e05_e06_couvre_deux_episodes() {
    let mut l = ep(1, &[1]);
    l.push(r("X.S01E02-E03.1080p"));
    let b = season_bundle(&l, 3, 3, &[]);
    assert!(b.missing.is_empty());
    assert_eq!(b.items.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), vec![vec![1], vec![2, 3]]);
}

#[test]
fn bundle_episodes_deja_sur_plex_ecartes_episodes_a_venir_comptes() {
    let b = season_bundle(&ep(1, &[1, 2, 3]), 3, 8, &[1, 2]);
    assert_eq!(b.items.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), vec![vec![3]]);
    assert_eq!(b.upcoming, 5);
}

#[test]
fn bundle_la_version_non_sous_titree_est_preferee() {
    let b = season_bundle(&[r("X.S01E01.VOSTFR.1080p"), r("X.S01E01.MULTi.1080p")], 1, 1, &[]);
    assert!(b.items[0].0.name.contains("MULTi"));
}

#[test]
fn plan_un_pack_1080p_gagne_sur_les_episodes() {
    let mut l = vec![r("X.S01.1080p")];
    l.extend(ep(1, &[1, 2]));
    assert_eq!(season_plan(&l, 1, 2, 2, &[]).kind, "pack");
}

#[test]
fn plan_episodes_1080p_preferes_a_un_pack_720p() {
    let mut l = vec![r("X.S01.720p")];
    l.extend(ep(1, &[1, 2]));
    assert_eq!(season_plan(&l, 1, 2, 2, &[]).kind, "episodes");
}

#[test]
fn plan_saison_a_moitie_sur_plex_seulement_ce_qui_manque() {
    let mut l = vec![r("X.S01.1080p")];
    l.extend(ep(1, &[1, 2]));
    assert_eq!(names(&season_plan(&l, 1, 2, 2, &[1]).releases), vec!["X.S01E02.1080p"]);
}

#[test]
fn plan_integrale_utilisee_a_defaut_de_pack() {
    assert_eq!(season_plan(&[r("X.S01-S03.1080p")], 2, 8, 8, &[]).kind, "integrale");
}

#[test]
fn plan_rien_de_disponible() {
    assert_eq!(season_plan(&ep(1, &[1]), 2, 2, 2, &[]).kind, "none");
}

// ── recherche, empreinte, historique ──────────────────────────────────────────

#[test]
fn recherche_accents_ponctuation_et_casse_sont_ignores() {
    assert_eq!(fold("Pékin Express : La Route!"), "pekin express la route");
    assert_eq!(lev("kitten", "sitting"), 3);
}

#[test]
fn recherche_une_faute_de_frappe_reste_proche_du_bon_titre() {
    assert!(similarity("frenshie shor", "Frenchie Shore") > 0.7);
    assert!(similarity("frenshie shor", "Breaking Bad") < 0.4);
}

#[test]
fn empreinte_dun_torrent_sha1_du_dictionnaire_info() {
    let info = format!("d6:lengthi5e4:name1:x12:piece lengthi16384e6:pieces20:{}e", "a".repeat(20));
    let torrent = format!("d8:announce12:http://t/ann4:info{info}e");
    let expected = hex::encode(Sha1::digest(info.as_bytes()));
    assert_eq!(info_hash(torrent.as_bytes()).unwrap(), Some(expected));
    assert_eq!(kesal_findarr::qbit::torrent_names(torrent.as_bytes()), ["x"]);
    assert_eq!(kesal_findarr::qbit::torrent_names("d4:infod4:name3:a b10:name.utf-84:é ce".as_bytes()), ["a b", "é c"]);
    assert!(kesal_findarr::qbit::torrent_names(b"d4:spamle").is_empty() && kesal_findarr::qbit::torrent_names(b"d4:infod4:name99:x").is_empty());
}

#[test]
fn historique_le_plus_recent_dabord_conserve_sur_disque_plafonne() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("h.json");
    let h = History::new(file.clone());
    h.add(json!({ "name": "a", "source": "manuel", "status": "added" }));
    h.add(json!({ "name": "b", "source": "auto", "status": "duplicate" }));
    let n = |h: &History| h.list().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(n(&History::new(file)), vec!["b", "a"]);
    for i in 0..600 {
        h.add(json!({ "name": format!("x{i}") }));
    }
    assert_eq!(h.list().len(), 500);
}

// ── qBittorrent simulé ────────────────────────────────────────────────────────

#[tokio::test]
async fn liste_de_recuperation_les_telechargements_finis_disparaissent_apres_un_moment() {
    let now = chrono::Utc::now().timestamp();
    let torrents = json!([
        { "name": "en cours", "hash": "a", "progress": 0.4, "dlspeed": 1000, "size": 10, "eta": 60, "completion_on": -1 },
        { "name": "fini à l'instant", "hash": "b", "progress": 1, "dlspeed": 0, "size": 10, "eta": 0, "completion_on": now - 60 },
        { "name": "fini hier", "hash": "c", "progress": 1, "dlspeed": 0, "size": 10, "eta": 0, "completion_on": now - 86400 },
        { "name": "fini, date inconnue", "hash": "d", "progress": 1, "dlspeed": 0, "size": 10, "eta": 0, "completion_on": 0 },
        { "name": "en pause", "hash": "e", "progress": 0, "dlspeed": 0, "size": 10, "eta": 8640000, "completion_on": -1 }
    ]);
    let srv = fake_fn(move |req| {
        let torrents = torrents.clone();
        async move {
            if req.uri().path() == "/api/v2/auth/login" {
                return ([("set-cookie", "SID=abc; path=/")], "Ok.").into_response_();
            }
            if req.uri().path() == "/api/v2/torrents/info" {
                return jres(torrents);
            }
            status(404)
        }
    })
    .await;
    let items = Qbit::new().active_items(&srv.base, "u", "p", "arr").await.unwrap();
    let got: Vec<(String, bool)> = items.iter().map(|i| (i["name"].as_str().unwrap().to_string(), i["completed"].as_bool().unwrap())).collect();
    assert_eq!(got, vec![("en cours".to_string(), false), ("fini à l'instant".to_string(), true), ("en pause".to_string(), false)]);
}

trait IntoResp {
    fn into_response_(self) -> axum::response::Response;
}
impl<T: axum::response::IntoResponse> IntoResp for T {
    fn into_response_(self) -> axum::response::Response {
        axum::response::IntoResponse::into_response(self)
    }
}

// ── recherche de personnes ────────────────────────────────────────────────────

fn p(name: &str, popularity: f64) -> Value {
    json!({ "id": name.len(), "name": name, "popularity": popularity, "profile_path": "/x.jpg", "known_for": [{ "title": "Forrest Gump" }] })
}
fn names_of(items: &[Value]) -> Vec<String> {
    items.iter().map(|x| x["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn personne_le_nom_entier_tape_la_met_en_tete_meme_peu_connue() {
    let (items, first) = pick_people(&[p("Jean Dujardin", 2.0), p("Jean Dujardin Jr", 0.1)], "jean dujardin");
    assert!(first);
    assert_eq!(items[0]["name"], "Jean Dujardin");
    assert_eq!(items[0]["kind"], "person");
    assert!(items[0]["photo"].as_str().unwrap().starts_with("https://image.tmdb.org/"));
    assert_eq!(items[0]["known"], "Forrest Gump");
    assert_eq!(pick_people(&[p("Zendaya", 17.0)], "Zendaïa").0.len(), 1, "accents et petite faute tolérés");
    assert!(pick_people(&[p("Tom Hanks", 10.0)], "tom hank").1);
}

#[test]
fn personne_une_partie_du_nom_ne_la_met_pas_en_tete_et_seules_les_personnes_connues_restent() {
    let (items, first) = pick_people(&[p("Timothée Chalamet", 13.4), p("Pauline Chalamet", 1.0)], "Chalamet");
    assert!(!first, "un nom de famille seul : les titres d'abord");
    assert_eq!(names_of(&items), vec!["Timothée Chalamet"], "Pauline (1,0) est trop peu connue pour un nom partiel");
    // Une recherche de titre ne doit pas ramener des inconnus qui portent le mot.
    let (noise, first) = pick_people(&[p("Aggy Dune", 0.5), p("Nicky Dune", 0.2), p("Ida Lupino", 1.2)], "Dune");
    assert!(noise.is_empty() && !first);
    assert_eq!(names_of(&pick_people(&[p("Brad Pitt", 10.8), p("Brad Bird", 2.2), p("Brad Carter", 1.7)], "Brad").0), vec!["Brad Pitt", "Brad Bird"]);
}

#[test]
fn personne_sans_photo_ni_titre_connu_ecartee_six_au_plus_reponse_vide_sans_plantage() {
    let mut no_photo = p("Tom Hanks", 10.0);
    no_photo["profile_path"] = Value::Null;
    let mut no_known = p("Tom Hanks", 10.0);
    no_known["known_for"] = json!([]);
    assert!(pick_people(&[no_photo, no_known], "Tom Hanks").0.is_empty());
    let many: Vec<Value> = (0..10).map(|i| p(&format!("Tom Nom{}", "abcdefghij".chars().nth(i).unwrap()), 5.0)).collect();
    assert_eq!(pick_people(&many, "Tom").0.len(), 6);
    assert_eq!(pick_people(&[], "x"), (vec![], false));
    // known_for avec des séries (name) et des entrées vides
    let mut odd = p("Tom Hanks", 10.0);
    odd["known_for"] = json!([{ "name": "Band of Brothers" }, {}, { "title": "Big" }, { "title": "Cast Away" }]);
    assert_eq!(pick_people(&[odd], "Tom Hanks").0[0]["known"], "Band of Brothers, Big");
}

// ── Ma liste ──────────────────────────────────────────────────────────────────

fn saved(kind: &str, id: &str, title: &str, year: &str) -> Saved {
    Saved { kind: kind.into(), tmdb_id: id.into(), title: title.into(), year: year.into(), poster: String::new(), at: String::new(), copied: false }
}
fn dune() -> Saved {
    saved("movie", "438631", "Dune", "2021")
}
fn serie() -> Saved {
    saved("tv", "438631", "Autre chose", "")
}
fn titles(l: &[Saved]) -> Vec<String> {
    l.iter().map(|x| x.title.clone()).collect()
}
fn file(dir: &tempfile::TempDir, n: &str) -> std::path::PathBuf {
    dir.path().join(n)
}

#[test]
fn ma_liste_ajout_doublon_film_et_serie_de_meme_numero_distincts_le_plus_recent_dabord() {
    let d = tempfile::tempdir().unwrap();
    let l = MyList::new(file(&d, "m.json"));
    assert!(l.list("s1").is_empty());
    assert!(matches!(l.add("s1", dune()), mylist::Added::Ok));
    assert!(matches!(l.add("s1", dune()), mylist::Added::Duplicate));
    assert!(matches!(l.add("s1", serie()), mylist::Added::Ok));
    assert_eq!(titles(&l.list("s1")), vec!["Autre chose", "Dune"]);
    assert!(chrono::DateTime::parse_from_rfc3339(&l.list("s1")[0].at).is_ok());
}

#[test]
fn ma_liste_chaque_invite_a_la_sienne() {
    let d = tempfile::tempdir().unwrap();
    let l = MyList::new(file(&d, "m.json"));
    l.add("s1", dune());
    assert!(l.list("m1").is_empty());
    l.add("m1", serie());
    assert_eq!(titles(&l.list("s1")), vec!["Dune"]);
    assert!(!l.remove("m1", "movie", "438631"), "rien à retirer chez Marc");
    assert_eq!(l.list("s1").len(), 1, "la liste de Sophie est intacte");
    assert!(l.remove("s1", "movie", "438631"));
    assert!(!l.remove("s1", "movie", "438631"));
    assert!(l.list("s1").is_empty());
}

#[test]
fn ma_liste_200_titres_au_plus_identifiants_bizarres_sans_danger() {
    let d = tempfile::tempdir().unwrap();
    let l = MyList::new(file(&d, "m.json"));
    for i in 0..mylist::MAX {
        assert!(matches!(l.add("s1", saved("movie", &i.to_string(), "Dune", "2021")), mylist::Added::Ok));
    }
    assert!(matches!(l.add("s1", saved("movie", "99999", "Dune", "2021")), mylist::Added::Full));
    assert!(matches!(l.add("m1", dune()), mylist::Added::Ok), "les autres ne sont pas gênés");
    for k in ["__proto__", "constructor", "toString"] {
        assert!(l.list(k).is_empty());
    }
}

#[test]
fn ma_liste_conservee_apres_redemarrage_effacee_avec_linvite_nettoyee_au_demarrage() {
    let d = tempfile::tempdir().unwrap();
    let f = file(&d, "m.json");
    let a = MyList::new(f.clone());
    a.add("s1", dune());
    a.add("m1", serie());
    a.add("x1", dune());
    let b = MyList::new(f.clone());
    assert_eq!(b.list("s1").len(), 1);
    b.forget("m1");
    b.forget("inconnu");
    assert!(b.list("m1").is_empty());
    b.prune(&["s1".to_string()]);
    assert!(MyList::new(f.clone()).list("x1").is_empty(), "invité disparu : liste retirée");
    assert_eq!(MyList::new(f).list("s1").len(), 1);
}

#[test]
fn ma_liste_fichier_abime_ou_illisible_liste_vide() {
    let d = tempfile::tempdir().unwrap();
    let f = file(&d, "m.json");
    std::fs::write(&f, "[1,2").unwrap();
    assert!(MyList::new(f.clone()).list("s1").is_empty());
    std::fs::write(&f, "[]").unwrap();
    assert!(matches!(MyList::new(f).add("s1", dune()), mylist::Added::Ok));
}

// ── Demandes ──────────────────────────────────────────────────────────────────

fn nr(kind: &str, id: &str, title: &str, note: &str) -> NewRequest {
    NewRequest { kind: kind.into(), tmdb_id: id.into(), title: title.into(), year: "2021".into(), poster: String::new(), note: note.into(), seasons: vec![] }
}
fn done(a: &requests::Added) -> bool {
    matches!(a, requests::Added::Done { duplicate: false })
}

#[test]
fn demandes_ajout_doublon_du_meme_invite_deuxieme_invite_sur_le_meme_titre() {
    let d = tempfile::tempdir().unwrap();
    let rq = Requests::new(file(&d, "r.json"));
    assert!(done(&rq.add(nr("movie", "438631", "Dune", "en VF si possible"), "s1", "Sophie")));
    assert_eq!((rq.list()[0].status.clone(), rq.list()[0].by.len()), ("pending".to_string(), 1));
    assert!(matches!(rq.add(nr("movie", "438631", "Dune", ""), "s1", "Sophie"), requests::Added::Done { duplicate: true }), "même invité, même titre : pas de doublon");
    assert_eq!(rq.list().len(), 1);
    let first_id = rq.list()[0].id.clone();
    rq.add(nr("movie", "438631", "Dune", ""), "m1", "Marc");
    assert_eq!(rq.list().len(), 1);
    assert_eq!(rq.list()[0].id, first_id, "un seul dossier par titre en attente");
    assert_eq!(rq.list()[0].by.iter().map(|x| x.name.clone()).collect::<Vec<_>>(), vec!["Sophie", "Marc"]);
    assert_eq!(rq.pending_count(), 1);
    // Un film et une série qui ont le même numéro TMDB sont deux demandes différentes.
    rq.add(nr("tv", "438631", "Dune", ""), "s1", "Sophie");
    assert_eq!(rq.list().len(), 2);
}

#[test]
fn demandes_chaque_invite_ne_voit_que_les_siennes_avec_sa_propre_note() {
    let d = tempfile::tempdir().unwrap();
    let rq = Requests::new(file(&d, "r.json"));
    rq.add(nr("movie", "438631", "Dune", "en VF"), "s1", "Sophie");
    rq.add(nr("movie", "438631", "Dune", "en 4K"), "m1", "Marc");
    rq.add(nr("tv", "1", "Une série", ""), "m1", "Marc");
    let tn = |v: Vec<Value>| { let mut o: Vec<(String, String)> = v.iter().map(|x| (x["title"].as_str().unwrap().to_string(), x["note"].as_str().unwrap().to_string())).collect(); o.sort(); o };
    assert_eq!(tn(rq.mine("s1")), vec![("Dune".to_string(), "en VF".to_string())]);
    assert_eq!(tn(rq.mine("m1")), vec![("Dune".to_string(), "en 4K".to_string()), ("Une série".to_string(), String::new())]);
    assert!(rq.mine("inconnu").is_empty());
    assert!(!json!(rq.mine("s1")).to_string().contains("Marc"), "rien sur les autres invités");
}

#[test]
fn demandes_traitee_ou_refusee_puis_une_nouvelle_demande_du_meme_titre_est_possible() {
    let d = tempfile::tempdir().unwrap();
    let rq = Requests::new(file(&d, "r.json"));
    rq.add(nr("movie", "438631", "Dune", ""), "s1", "Sophie");
    let id = rq.list()[0].id.clone();
    assert!(rq.set_status(&id, "inconnu").is_none());
    assert!(rq.set_status("nimporte", "done").is_none());
    assert!(rq.set_status(&id, "declined").is_some());
    assert_eq!(rq.list()[0].status, "declined");
    assert_eq!(rq.pending_count(), 0);
    rq.add(nr("movie", "438631", "Dune", ""), "s1", "Sophie");
    assert_eq!(rq.list().len(), 2, "nouvelle demande, pas la refusée");
    let mut st: Vec<String> = rq.mine("s1").iter().map(|x| x["status"].as_str().unwrap().to_string()).collect();
    st.sort();
    assert_eq!(st, vec!["declined", "pending"]);
    assert!(rq.remove(&id));
    assert!(!rq.remove(&id));
}

#[test]
fn demandes_20_en_attente_au_plus_par_invite() {
    let d = tempfile::tempdir().unwrap();
    let rq = Requests::new(file(&d, "r.json"));
    for i in 0..requests::MAX_PENDING {
        assert!(done(&rq.add(nr("movie", &(1000 + i).to_string(), &format!("T{i}"), ""), "s1", "Sophie")));
    }
    assert!(matches!(rq.add(nr("movie", "9999", "Trop", ""), "s1", "Sophie"), requests::Added::Full));
    assert!(done(&rq.add(nr("movie", "9999", "Trop", ""), "m1", "Marc")), "les autres invités ne sont pas gênés");
}

#[test]
fn demandes_conservees_apres_un_redemarrage() {
    let d = tempfile::tempdir().unwrap();
    let f = file(&d, "r.json");
    Requests::new(f.clone()).add(nr("movie", "438631", "Dune", ""), "s1", "Sophie");
    let again = Requests::new(f);
    assert_eq!(again.list().len(), 1);
    assert_eq!(again.pending_count(), 1);
}

// ── langue : le français avant le VOSTFR, quel que soit le codec ─────────────

#[test]
fn langue_vff_h264_avant_vostfr_h265() {
    use kesal_findarr::release::{best_of, lang_rank};
    let vostfr_h265 = r("Le.Film.2024.VOSTFR.1080p.WEB.x265-GRP");
    let vff_h264 = r("Le.Film.2024.FRENCH.1080p.WEB.x264-GRP");
    let multi_h264 = r("Le.Film.2024.MULTi.1080p.WEB.x264-GRP");
    let sans_mention = r("Le.Film.2024.1080p.WEB.x265-GRP");
    assert!(lang_rank(&vff_h264.name) < lang_rank(&sans_mention.name));
    assert!(lang_rank(&sans_mention.name) < lang_rank(&vostfr_h265.name));
    assert_eq!(best_of(&[vostfr_h265.clone(), vff_h264.clone()]).unwrap().name, vff_h264.name);
    assert!(!best_of(&[vostfr_h265.clone(), multi_h264.clone(), vff_h264.clone()]).unwrap().name.contains("VOSTFR"));
    // Seul le VOSTFR existe : on le garde.
    assert_eq!(best_of(&[vostfr_h265.clone()]).unwrap().name, vostfr_h265.name);
}

#[test]
fn les_reponses_davant_la_mise_a_jour_ne_sont_pas_des_nouvelles() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("r.json");
    let old = |id: &str, status: &str| json!({ "id": id, "type": "movie", "tmdbId": id, "title": "T", "status": status, "at": "", "updated": "", "by": [{ "id": "s1", "name": "Sophie", "at": "" }] });
    std::fs::write(&f, json!([old("1", "done"), old("2", "pending"), old("3", "follow")]).to_string()).unwrap();
    let rq = Requests::new(f);
    assert!(rq.mine("s1").iter().all(|r| r["news"] == false));
    rq.set_status("2", "declined");
    assert_eq!(rq.mine("s1")[1]["news"], true, "une nouvelle réponse est annoncée");
    // plus suivi, puis accepté à nouveau : la même réponse est annoncée une deuxième fois
    rq.unfollowed("movie3");
    rq.set_status("3", "follow");
    assert_eq!(rq.mine("s1")[2]["news"], true);
}
