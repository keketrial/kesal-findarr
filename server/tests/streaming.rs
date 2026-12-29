mod common;
use common::*;
use kesal_findarr::tmdb::{platform_of, Tmdb};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Lists = Arc<dyn Fn(&HashMap<String, String>) -> Vec<Value> + Send + Sync>;

/// Faux TMDB : `lists` = résultats de /discover/tv selon les chaînes demandées, `shows` = fiches /tv/:id.
struct FakeTmdb {
    _srv: Fake,
    tmdb: Tmdb,
    calls: Arc<Mutex<Vec<(String, HashMap<String, String>)>>>,
}

async fn fake_tmdb(lists: Lists, shows: Vec<(i64, Value)>) -> FakeTmdb {
    let calls: Arc<Mutex<Vec<(String, HashMap<String, String>)>>> = Arc::default();
    let shows: HashMap<i64, Value> = shows.into_iter().collect();
    let c2 = calls.clone();
    let srv = fake_fn(move |req| {
        let (lists, shows, calls) = (lists.clone(), shows.clone(), c2.clone());
        async move {
            let path = req.uri().path().to_string();
            let q = query_of(&req);
            calls.lock().unwrap().push((path.clone(), q.clone()));
            if path == "/discover/tv" {
                let results = if q.get("page").map(|p| p == "1").unwrap_or(false) { lists(&q) } else { vec![] };
                return jres(json!({ "results": results }));
            }
            match path.rsplit('/').next().and_then(|id| id.parse::<i64>().ok()).and_then(|id| shows.get(&id)) {
                Some(d) => jres(d.clone()),
                None => status(404),
            }
        }
    })
    .await;
    let tmdb = Tmdb::new();
    tmdb.set_base(&srv.base);
    FakeTmdb { _srv: srv, tmdb, calls }
}

impl FakeTmdb {
    fn discover(&self) -> Vec<HashMap<String, String>> {
        self.calls.lock().unwrap().iter().filter(|c| c.0 == "/discover/tv").map(|c| c.1.clone()).collect()
    }
    async fn series(&self, platform: &str, when: &str) -> Vec<Value> {
        self.tmdb.series_episodes("cle", &platform_of(platform).unwrap(), when, &self.tmdb.region()).await.unwrap()
    }
}

fn row(id: i64) -> Value {
    json!({ "id": id, "name": format!("S{id}"), "poster_path": "/p.jpg", "popularity": 100 - id })
}
fn show(id: i64, lang: &str, ep: i64, when: &str) -> (i64, Value) {
    let e = json!({ "air_date": if when == "new" { day(-3) } else { day(5) }, "season_number": 2, "episode_number": ep });
    let mut d = json!({ "id": id, "original_language": lang, "first_air_date": "2015-01-01" });
    d[if when == "new" { "last_episode_to_air" } else { "next_episode_to_air" }] = e;
    (id, d)
}
fn ids(v: &[Value]) -> Vec<i64> {
    let mut o: Vec<i64> = v.iter().map(|x| x["id"].as_i64().unwrap()).collect();
    o.sort();
    o
}
fn lists(f: impl Fn(&HashMap<String, String>) -> Vec<Value> + Send + Sync + 'static) -> Lists {
    Arc::new(f)
}

#[tokio::test]
async fn series_recentes_une_seule_requete_catalogue_france_et_chaine_ou_partenaires() {
    i18n_fr();
    let f = fake_tmdb(lists(|_| vec![row(1)]), vec![show(1, "en", 3, "new")]).await;
    f.series("netflix", "new").await;
    let q = f.discover();
    assert_eq!(q.len(), 2, "deux pages, une seule recherche");
    assert_eq!(q[0]["with_networks"], "213");
    assert_eq!(q[0]["with_watch_providers"], "8");
    assert_eq!(q[0]["with_watch_monetization_types"], "flatrate");
    let d = fake_tmdb(lists(|_| vec![]), vec![]).await;
    d.series("disney", "new").await;
    let first = &d.discover()[0];
    assert_eq!(first["with_networks"], "2739|453|2|88|19|1267|43", "Disney+ : sa chaîne + Hulu, ABC, FX…");
    assert!(!first["with_networks"].split('|').any(|n| n == "16"), "pas CBS sur Disney+");
    assert!(first["without_genres"].contains("10766"), "feuilletons écartés");
}

#[tokio::test]
async fn series_a_venir_annonces_de_la_chaine_sans_pays_plus_partenaires_au_catalogue() {
    i18n_fr();
    let f = fake_tmdb(lists(|p| if p["with_networks"] == "2739" { vec![row(1)] } else { vec![row(2)] }), vec![show(1, "en", 3, "soon"), show(2, "en", 3, "soon")]).await;
    let out = f.series("disney", "soon").await;
    let q: Vec<_> = f.discover().into_iter().filter(|c| c["page"] == "1").collect();
    assert_eq!(q.len(), 2);
    let own = q.iter().find(|c| c["with_networks"] == "2739").unwrap();
    let partners = q.iter().find(|c| c["with_networks"] != "2739").unwrap();
    assert!(!own.contains_key("with_watch_providers"), "les annonces d'une chaîne n'ont pas encore de catalogue");
    assert_eq!(partners["with_watch_providers"], "337");
    assert_eq!(partners["with_networks"], "453|2|88|19|1267|43");
    assert_eq!(ids(&out), vec![1, 2]);
    // Netflix n'a pas de partenaire : une seule recherche.
    let nf = fake_tmdb(lists(|_| vec![]), vec![]).await;
    nf.series("netflix", "soon").await;
    assert_eq!(nf.discover().iter().filter(|c| c["page"] == "1").count(), 1);
}

#[tokio::test]
async fn annonces_feuilletons_et_langues_sans_rapport_ecartes() {
    i18n_fr();
    let f = fake_tmdb(
        lists(|p| if p["with_networks"] == "213" { (1..=5).map(row).collect() } else { vec![] }),
        vec![show(1, "en", 3, "soon"), show(2, "pt", 3, "soon"), show(3, "es", 231, "soon"), show(4, "hi", 3, "soon"), show(5, "ko", 3, "soon")],
    )
    .await;
    assert_eq!(ids(&f.series("netflix", "soon").await), vec![1, 5]);
    // Récentes : la langue n'est pas un critère (le catalogue français fait foi), les épisodes à rallonge si.
    let rec = fake_tmdb(lists(|_| vec![row(1), row(2), row(3)]), vec![show(1, "pt", 3, "new"), show(2, "en", 51, "new"), show(3, "hi", 12, "new")]).await;
    assert_eq!(ids(&rec.series("netflix", "new").await), vec![1, 3]);
}

#[tokio::test]
async fn series_sans_affiche_ou_sans_episode_date_ignorees_titre_trouve_deux_fois_une_seule() {
    i18n_fr();
    let mut no_poster = row(2);
    no_poster["poster_path"] = Value::Null;
    let f = fake_tmdb(lists(move |_| vec![row(1), row(1), no_poster.clone(), row(3)]), vec![show(1, "en", 3, "soon"), show(2, "en", 3, "soon"), (3, json!({ "id": 3, "original_language": "en" }))]).await;
    let out = f.series("apple", "soon").await;
    assert_eq!(ids(&out), vec![1]);
    assert!(out[0]["tag"].as_str().unwrap().contains("épisode 3"), "{}", out[0]["tag"]);
}

#[tokio::test]
async fn un_partenaire_vu_aussi_dans_les_annonces_brutes_garde_le_droit_a_la_langue_du_catalogue() {
    i18n_fr();
    // Série coréenne de Hulu : annoncée par la recherche de la chaîne (sans pays) ET par celle du catalogue français.
    let both = fake_tmdb(lists(|_| vec![row(1)]), vec![show(1, "pt", 3, "soon")]).await;
    assert_eq!(ids(&both.series("disney", "soon").await), vec![1], "présente dans le catalogue français : gardée malgré la langue");
}

#[tokio::test]
async fn series_cherchees_dans_le_fuseau_du_pays() {
    i18n_fr();
    let f = fake_tmdb(lists(|_| vec![]), vec![]).await;
    f.series("netflix", "new").await;
    assert_eq!(f.discover()[0]["timezone"], "Europe/Paris");
    f.tmdb.configure("en-US", "US");
    f.series("netflix", "new").await;
    assert_eq!(f.discover().last().unwrap()["timezone"], "America/New_York");
    assert_eq!(kesal_findarr::tmdb::timezone_of("ES"), "Europe/Madrid");
    assert_eq!(kesal_findarr::tmdb::timezone_of("ZZ"), "America/New_York");
}

#[test]
fn date_de_sortie_du_pays_choisie_dans_la_periode() {
    use kesal_findarr::tmdb::{release_date_in, Local};
    let d = json!({ "results": [
        { "iso_3166_1": "US", "release_dates": [{ "type": 3, "release_date": "2026-03-01T00:00:00.000Z" }] },
        { "iso_3166_1": "FR", "release_dates": [
            { "type": 1, "release_date": "2026-01-05T00:00:00.000Z" },
            { "type": 3, "release_date": "2026-05-06T00:00:00.000Z" },
            { "type": 6, "release_date": "2026-12-13T00:00:00.000Z" },
            { "type": 4, "release_date": "2026-09-02T00:00:00.000Z" } ] } ] });
    let on = |s: &str| Local::On(s.to_string());
    assert_eq!(release_date_in(&d, "FR", "2026-04-01", "2026-06-30"), on("2026-05-06"), "salles en France, pas la date américaine");
    assert_eq!(release_date_in(&d, "FR", "2026-08-01", "2026-12-31"), on("2026-09-02"), "la rediffusion télé de décembre ne compte pas");
    assert_eq!(release_date_in(&d, "FR", "2026-12-01", "2026-12-31"), Local::Outside, "ni festival ni télé : rien en décembre");
    assert_eq!(release_date_in(&d, "US", "2026-01-01", "2026-12-31"), on("2026-03-01"));
    assert_eq!(release_date_in(&d, "DE", "2026-01-01", "2026-12-31"), Local::Unknown);
}

#[tokio::test]
async fn films_filtres_et_dates_sur_le_pays_pas_sur_la_sortie_mondiale() {
    i18n_fr();
    let calls: Arc<Mutex<Vec<(String, HashMap<String, String>)>>> = Arc::default();
    let c2 = calls.clone();
    let srv = fake_fn(move |req| {
        let calls = c2.clone();
        async move {
            let path = req.uri().path().to_string();
            let q = query_of(&req);
            calls.lock().unwrap().push((path.clone(), q.clone()));
            let film = |id: i64, date: &str| json!({ "id": id, "title": format!("F{id}"), "poster_path": "/p.jpg", "release_date": date, "popularity": 10 });
            match path.as_str() {
                "/discover/movie" => jres(json!({ "results": if q["page"] == "1" { vec![film(1, "2026-03-01"), film(2, &day(10)), film(3, "2026-03-03"), film(4, "1977-10-19")] } else { vec![] } })),
                "/movie/1/release_dates" => jres(json!({ "results": [{ "iso_3166_1": "FR", "release_dates": [{ "type": 3, "release_date": format!("{}T00:00:00.000Z", day(20)) }] }] })),
                "/movie/3/release_dates" => jres(json!({ "results": [{ "iso_3166_1": "FR", "release_dates": [{ "type": 4, "release_date": "2020-01-01T00:00:00.000Z" }] }] })),
                _ => status(404),
            }
        }
    })
    .await;
    let tmdb = Tmdb::new();
    tmdb.set_base(&srv.base);
    let out = tmdb.streaming("cle", "netflix", "soon", "movie", "FR").await.unwrap();
    let all: Vec<_> = calls.lock().unwrap().iter().filter(|c| c.0 == "/discover/movie").map(|c| c.1.clone()).collect();
    assert_eq!(all.len(), 4, "deux recherches (pays, monde) sur deux pages");
    assert!(all.iter().any(|q| q.contains_key("primary_release_date.gte")), "les films sans date pour le pays restent trouvés par leur sortie mondiale");
    let d = all.iter().find(|q| q.contains_key("region")).unwrap().clone();
    assert_eq!(d["region"], "FR");
    assert_eq!(d["with_release_type"], "2|3|4");
    assert!(d.contains_key("release_date.gte") && !d.contains_key("primary_release_date.gte"), "recherche sur le pays");
    let f1 = out.iter().find(|x| x["id"] == 1).unwrap();
    assert_eq!(f1["date"], json!(day(20)), "date française");
    assert_eq!(f1["year"].to_string().trim_matches('"'), "2026", "année du film, pas celle de la sortie affichée");
    let f2 = out.iter().find(|x| x["id"] == 2).unwrap();
    assert_eq!(f2["date"], json!(day(10)), "pas de fiche de dates : on garde la date mondiale");
    assert!(out.iter().all(|x| x["id"] != 3), "sortie mondiale dans la période mais sortie française hors période : écarté");
    assert!(out.iter().all(|x| x["id"] != 4), "date française introuvable et vieille date : écarté, pas affiché en 1977");
    assert_eq!(out.len(), 2);
    assert_eq!(out[0]["id"], 2, "annonces triées par date croissante");
}

fn i18n_fr() {
    kesal_findarr::i18n::set_lang("fr");
}

// Une plateforme en panne n'emporte pas tout le calendrier ; toutes en panne, l'erreur s'affiche.
#[tokio::test]
async fn toutes_les_plateformes_survit_a_une_panne() {
    let down = Arc::new(Mutex::new(false));
    let d2 = down.clone();
    let srv = fake_fn(move |req| {
        let all_down = *d2.lock().unwrap();
        async move {
            let q = query_of(&req);
            match req.uri().path() {
                "/discover/movie" if all_down || q["with_watch_providers"] == "381" => status(500),
                "/discover/movie" if q["with_watch_providers"] == "8" && q["page"] == "1" => {
                    jres(json!({ "results": [{ "id": 2, "title": "Un film", "release_date": day(10), "popularity": 50, "vote_count": 100, "genre_ids": [18], "original_language": "fr", "poster_path": "/a.jpg" }] }))
                }
                "/discover/movie" => jres(json!({ "results": [] })),
                _ => status(404),
            }
        }
    })
    .await;
    let s = start(Opts { disabled: true, config: Some(json!({ "tmdb": { "key": "cle-test" } })), ..Default::default() }).await;
    s.state.tmdb.set_base(&srv.base);
    let r = s.get("/api/tmdb/streaming?platform=all&when=soon&type=movie").await;
    assert_eq!(r.status, 200, "{}", r.json);
    assert_eq!(r.json["failed"], json!(["Canal+"]));
    assert_eq!(r.json["items"].as_array().unwrap().len(), 1);
    *down.lock().unwrap() = true;
    let r = s.get("/api/tmdb/streaming?platform=all&when=new&type=movie").await;
    assert_eq!(r.status, 500, "tout est en panne : on le dit");
}

// Chacun choisit ses pays : la recherche les suit, sans toucher à ceux des autres.
#[tokio::test]
async fn chacun_choisit_les_pays_de_son_calendrier() {
    let calls: Arc<Mutex<Vec<(String, HashMap<String, String>)>>> = Arc::default();
    let c2 = calls.clone();
    let srv = fake_fn(move |req| {
        let calls = c2.clone();
        async move {
            let (path, q) = (req.uri().path().to_string(), query_of(&req));
            calls.lock().unwrap().push((path.clone(), q.clone()));
            let film = |id: i64| json!({ "id": id, "title": format!("F{id}"), "poster_path": "/p.jpg", "release_date": day(15), "popularity": id });
            let on = |c: &str, n: i64| json!({ "iso_3166_1": c, "release_dates": [{ "type": 4, "release_date": format!("{}T00:00:00.000Z", day(n)) }] });
            match path.as_str() {
                "/discover/movie" if q["page"] == "1" && q["with_watch_providers"] == "8" => jres(json!({ "results": if q["watch_region"] == "US" { vec![film(1), film(2)] } else { vec![film(1)] } })),
                "/discover/movie" => jres(json!({ "results": [] })),
                "/movie/1/release_dates" => jres(json!({ "results": [on("FR", 20), on("US", 5)] })),
                "/movie/2/release_dates" => jres(json!({ "results": [on("US", 7)] })),
                _ => status(404),
            }
        }
    })
    .await;
    let s = start(Opts { config: Some(json!({ "tmdb": { "key": "cle-test" } })), ..Default::default() }).await;
    s.state.tmdb.set_base(&srv.base);
    let owner = s.owner().await;
    let id = s.post_as("/api/auth/guests", json!({ "name": "Sophie", "password": "motdepasse2" }), &owner).await;
    assert_eq!(id.status, 200, "{}", id.json);
    let guest = s.login("Sophie", "motdepasse2").await.cookie;
    let url = "/api/tmdb/streaming?platform=all&when=soon&type=movie";
    let films = |r: R| r.json["items"].as_array().unwrap().iter().map(|i| (i["id"].as_i64().unwrap(), i["date"].as_str().unwrap().to_string())).collect::<Vec<_>>();

    // rien de choisi : le pays des réglages
    let state = s.get_as("/api/countries", &guest).await.json;
    assert_eq!((state["countries"].clone(), state["chosen"].clone()), (json!(["FR"]), json!(false)));
    assert_eq!(films(s.get_as(url, &guest).await), [(1, day(20))]);

    assert_eq!(s.post_as("/api/countries", json!({ "countries": ["FR", "US"] }), &guest).await.json["countries"], json!(["FR", "US"]));
    let r = s.get_as(url, &guest).await;
    assert_eq!((r.json["countries"].clone(), r.json["items"][0]["dates"].clone()), (json!(["FR", "US"]), json!({ "FR": day(20), "US": day(5) })));
    assert_eq!(films(r), [(1, day(5)), (2, day(7))], "la première des deux dates, et ce qui ne sort qu'aux États-Unis en plus");
    let sheets = calls.lock().unwrap().iter().filter(|c| c.0 == "/movie/1/release_dates").count();
    assert_eq!(sheets, 1, "la fiche d'un film n'est lue qu'une fois pour tous les pays");
    assert_eq!(films(s.get_as(url, &owner).await), [(1, day(20))], "le propriétaire garde les siens");

    // refusé : pays inconnu, trop de pays, personne non connectée
    for bad in [json!(["ZZ"]), json!(["FR", "US", "GB", "BE", "CH", "CA"]), json!("FR")] {
        assert_eq!(s.post_as("/api/countries", json!({ "countries": bad }), &guest).await.status, 400);
    }
    assert_eq!(s.get("/api/countries").await.status, 401);
    // conservé au redémarrage, effacé avec l'invité ; une liste vide revient au pays des réglages
    let file = s.dir.join("countries.json");
    assert!(std::fs::read_to_string(&file).unwrap().contains("US"));
    let gid = s.get_as("/api/auth/guests", &owner).await.json["guests"][0]["id"].as_str().unwrap().to_string();
    s.post_as("/api/countries", json!({ "countries": ["US"] }), &owner).await;
    assert_eq!(s.call("DELETE", &format!("/api/auth/guests/{gid}"), None, &owner).await.status, 200);
    assert!(!std::fs::read_to_string(&file).unwrap().contains(&gid));
    assert_eq!(films(s.get_as(url, &owner).await), [(1, day(5)), (2, day(7))]);
    assert_eq!(s.post_as("/api/countries", json!({ "countries": [] }), &owner).await.json["countries"], json!(["FR"]));
}

// Canal+ n'existe pas aux États-Unis ; Prime Video y porte un autre numéro qu'en France.
#[tokio::test]
async fn les_plateformes_suivent_le_pays() {
    i18n_fr();
    let f = fake_tmdb(lists(|_| vec![]), vec![]).await;
    assert!(f.tmdb.streaming("cle", "canal", "soon", "all", "US").await.unwrap().is_empty());
    assert!(f.calls.lock().unwrap().is_empty(), "rien à demander");
    let prime = platform_of("prime").unwrap();
    assert!(["119", "9"].iter().all(|n| prime.id.split('|').any(|x| x == *n)));
}
