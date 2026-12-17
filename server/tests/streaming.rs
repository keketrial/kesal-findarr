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
        self.tmdb.series_episodes("cle", &platform_of(platform).unwrap(), when).await.unwrap()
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

fn i18n_fr() {
    kesal_findarr::i18n::set_lang("fr");
}
