mod common;
use common::*;
use kesal_findarr::i18n;
use kesal_findarr::jellyfin::Jellyfin;
use kesal_findarr::matching::Query;
use kesal_findarr::plex::Plex;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(()); // `{srv}` est un réglage global : un serveur à la fois

fn fake_jellyfin(seen: Arc<Mutex<String>>) -> impl std::future::Future<Output = Fake> {
    fake_fn(move |req| {
        let seen = seen.clone();
        async move {
            let auth = header_of(&req, "authorization");
            *seen.lock().unwrap() = auth.clone();
            if auth != "MediaBrowser Token=\"KEY\"" {
                return status(401);
            }
            let q = query_of(&req);
            match req.uri().path() {
                "/Items" => jres(json!({ "Items": if q.get("IncludeItemTypes").map(|v| v == "Series").unwrap_or(false) {
                    json!([{ "Id": "s1", "Name": "Severance", "OriginalTitle": "Severance", "ProductionYear": 2022, "ProviderIds": { "Tmdb": "95396" } }, { "Id": "s2", "Name": "Sans identifiant", "ProviderIds": {} }])
                } else {
                    json!([{ "Id": "m1", "Name": "Dune", "OriginalTitle": "Dune", "ProductionYear": 2021, "ProviderIds": { "Tmdb": "438631" } }])
                } })),
                "/Shows/s1/Episodes" => jres(json!({ "Items": [
                    { "ParentIndexNumber": 1, "IndexNumber": 1 }, { "ParentIndexNumber": 1, "IndexNumber": 2, "IndexNumberEnd": 3, "MediaSources": [{ "Size": 2147483648u64, "MediaStreams": [{ "Type": "Video", "Codec": "hevc", "Width": 1920, "Height": 1080 }] }] }, // fichier double E2-E3
                    { "ParentIndexNumber": 1, "IndexNumber": 9, "LocationType": "Virtual" },                                          // épisode « manquant » affiché
                    { "ParentIndexNumber": 2, "IndexNumber": 1 }, { "ParentIndexNumber": 0, "IndexNumber": 1 }                         // saison 2 partielle, spécial
                ] })),
                _ => status(404),
            }
        }
    })
}

async fn fake_plex() -> Fake {
    fake_fn(|req| async move {
        if header_of(&req, "x-plex-token") != "TOK" {
            return status(401);
        }
        let mc = |m: Value| jres(json!({ "MediaContainer": m }));
        match req.uri().path() {
            "/library/sections" => mc(json!({ "Directory": [{ "key": "1", "type": "movie" }, { "key": "2", "type": "show" }] })),
            "/library/sections/1/all" => mc(json!({ "Metadata": [{ "ratingKey": "10", "title": "Dune", "originalTitle": "Dune", "year": 2021, "Guid": [{ "id": "tmdb://438631" }] }] })),
            "/library/sections/2/all" => mc(json!({ "Metadata": [{ "ratingKey": "20", "title": "Severance", "year": 2022, "Guid": [{ "id": "tmdb://95396" }] }, { "ratingKey": "30", "title": "Serie HDR", "year": 2020, "Guid": [{ "id": "tmdb://3030" }] }] })),
            "/library/metadata/10" => mc(json!({ "Metadata": [{ "Media": [{ "videoCodec": "h264", "videoResolution": "1080", "width": 1920, "height": 800, "Part": [{ "size": 8589934592u64, "file": "/x/film.mkv", "Stream": [{ "streamType": 1 }, { "streamType": 2, "languageCode": "fra" }, { "streamType": 2, "languageCode": "eng" }] }] }] }] })),
            "/library/metadata/20/children" => mc(json!({ "Metadata": [{ "index": 1, "ratingKey": "21", "leafCount": 3 }, { "index": 2, "ratingKey": "22", "leafCount": 1 }] })),
            "/library/metadata/21/children" => mc(json!({ "Metadata": [
                { "index": 1, "Media": [{ "videoCodec": "h264", "width": 1920, "height": 1080, "Part": [{ "size": 1073741824u64 }] }] },
                { "index": 2, "Media": [{ "videoCodec": "h264", "width": 1920, "height": 1080, "Part": [{ "size": 1073741824u64 }] }] },
                { "index": 3, "Media": [{ "videoCodec": "hevc", "width": 1920, "height": 1080, "Part": [{ "size": 536870912u64 }] }] }] })),
            // liste de saison sans détail des pistes, fiches complètes demandées ensemble ; E1-E2 dans un même fichier
            "/library/metadata/30/children" => mc(json!({ "Metadata": [{ "index": 1, "ratingKey": "31" }] })),
            "/library/metadata/31/children" => mc(json!({ "Metadata": (1..=3).map(|n| json!({ "index": n, "ratingKey": format!("{}", 310 + n), "Media": [{ "videoCodec": "hevc", "width": 3840, "height": 2160, "Part": [{ "size": 1073741824u64 }] }] })).collect::<Vec<_>>() })),
            "/library/metadata/311,312,313" => mc(json!({ "Metadata": (1..=3).map(|n| json!({ "ratingKey": format!("{}", 310 + n), "Media": [{ "videoCodec": "hevc", "width": 3840, "height": 2160, "Part": [{ "size": 1073741824u64, "file": if n < 3 { "/x/e01-e02.mkv" } else { "/x/e03.mkv" }, "Stream": [{ "streamType": 1, "colorTrc": "smpte2084" }, { "streamType": 2, "languageCode": "fra" }] }] }] })).collect::<Vec<_>>() })),
            "/library/metadata/22/children" => mc(json!({ "Metadata": [{ "index": 1 }] })),
            _ => status(404),
        }
    })
    .await
}

fn q(tv: bool, id: Option<&str>, titles: &[&str], year: Option<&str>) -> Query {
    Query { tv, tmdb_id: id.map(String::from), titles: titles.iter().map(|s| s.to_string()).collect(), year: year.map(String::from), ..Default::default() }
}
fn s(v: &Value, k: &str) -> Value {
    v[k].clone()
}

// Les deux serveurs doivent répondre exactement pareil : on déroule les mêmes vérifications sur chacun.
async fn scenario(name: &str, base: &str, secret: &str) {
    i18n::set_srv(name);
    i18n::set_lang("fr");
    let (plex, jf) = (Plex::new(), Jellyfin::new());
    let presence = |items: Vec<Value>| async move { if name == "Plex" { Plex::new().presence(base, secret, &items).await } else { Jellyfin::new().presence(base, secret, &items).await } };
    let check = |q: Query| async move { if name == "Plex" { Plex::new().check(base, secret, &q).await } else { Jellyfin::new().check(base, secret, &q).await } };
    // Présence d'une liste : par identifiant TMDB, et un homonyme d'une autre année n'est pas pris pour le film
    let p = presence(vec![
        json!({ "id": 438631, "type": "movie", "title": "Dune", "year": 2021 }),
        json!({ "id": 1, "type": "movie", "title": "Dune", "year": 1984 }),
        json!({ "id": 95396, "type": "tv", "title": "Severance" }),
        json!({ "id": 7, "type": "tv", "title": "Inconnue" }),
    ])
    .await
    .unwrap();
    assert_eq!(p.iter().map(|x| x["present"].clone()).collect::<Vec<_>>(), vec![json!(true), json!(false), json!(true), json!(false)], "{name}");
    assert!(!p[0]["ratingKey"].is_null() && !p[2]["ratingKey"].is_null());

    // Film
    let movie = check(q(false, Some("438631"), &["Dune"], Some("2021"))).await.unwrap();
    assert_eq!(movie["available"], true);
    assert_eq!(movie["detail"], format!("Film présent sur {name}"));
    let none = check(q(false, Some("5"), &["Rien"], Some("2000"))).await.unwrap();
    assert_eq!((s(&Value::Object(none.clone()), "available"), none["present"].clone(), none["detail"].clone()), (json!(false), json!(false), json!(format!("Pas sur {name}"))));

    // Série : saison complète, saison partielle, épisode précis, saison absente
    let tv = |season: &str, extra: (&str, &str)| {
        let mut x = q(true, Some("95396"), &["Severance"], None);
        x.season = Some(season.into());
        match extra.0 { "episodes" => x.expected_episodes = Some(extra.1.into()), "episode" => x.episode = Some(extra.1.into()), _ => {} }
        x
    };
    let full = check(tv("1", ("episodes", "3"))).await.unwrap();
    assert_eq!(full["available"], true);
    assert_eq!(full["haveEpisodes"], json!([1, 2, 3]));
    let part = check(tv("2", ("episodes", "4"))).await.unwrap();
    assert_eq!(part["available"], false);
    assert_eq!(part["missingEpisodes"], json!([2, 3, 4]));
    assert!(part["detail"].as_str().unwrap().contains(&format!("1/4 sur {name}")), "{}", part["detail"]);
    assert_eq!(check(tv("2", ("episode", "1"))).await.unwrap()["available"], true);
    assert_eq!(check(tv("2", ("episode", "3"))).await.unwrap()["available"], false);
    let absent = check(tv("5", ("episodes", "8"))).await.unwrap();
    assert_eq!(absent["available"], false);
    assert!(absent["detail"].as_str().unwrap().contains("pas la saison 5"), "{}", absent["detail"]);

    // Nombre d'épisodes par saison (le spécial S00 est ignoré, l'épisode « manquant » aussi)
    let titles = vec!["Severance".to_string()];
    let seasons = if name == "Plex" { plex.seasons(base, secret, &titles, Some("95396")).await } else { jf.seasons(base, secret, &titles, Some("95396")).await }.unwrap();
    assert!(seasons.present);
    let mut got: Vec<_> = seasons.seasons.iter().map(|(k, v)| (*k, *v)).collect();
    got.sort();
    assert_eq!(got, vec![(1, 3), (2, 1)], "{name}");
    let unknown = if name == "Plex" { plex.seasons(base, secret, &["Inconnue".to_string()], Some("7")).await } else { jf.seasons(base, secret, &["Inconnue".to_string()], Some("7")).await }.unwrap();
    assert!(!unknown.present);
}

#[tokio::test]
async fn plex_films_series_saisons_et_episodes() {
    let _g = SERIAL.lock().await;
    let srv = fake_plex().await;
    scenario("Plex", &srv.base, "TOK").await;
}

#[tokio::test]
async fn plex_dit_sous_quelle_forme_est_un_film() {
    let _g = SERIAL.lock().await;
    let srv = fake_plex().await;
    let v = Plex::new().versions(&srv.base, "TOK", &q(false, Some("438631"), &["Dune"], Some("2021"))).await.unwrap();
    assert_eq!(serde_json::to_value(&v).unwrap(), json!([{ "quality": "1080p", "codec": "H264", "sizeGB": "8.00", "audio": ["FRA", "ENG"], "hdr": false }]));
    assert!(Plex::new().versions(&srv.base, "TOK", &q(false, Some("1"), &["Inconnu"], None)).await.unwrap().is_empty());
}

#[tokio::test]
async fn plex_regroupe_les_episodes_dune_saison_par_forme() {
    let _g = SERIAL.lock().await;
    let srv = fake_plex().await;
    let plex = Plex::new();
    let v = plex.season_versions(&srv.base, "TOK", &q(true, Some("95396"), &["Severance"], None), 1, None).await.unwrap();
    assert_eq!(serde_json::to_value(&v).unwrap(), json!([
        { "quality": "1080p", "codec": "H264", "sizeGB": "2.00", "audio": [], "hdr": false, "episodes": 2 },
        { "quality": "1080p", "codec": "H265", "sizeGB": "0.50", "audio": [], "hdr": false, "episodes": 1 }]));
    let un = plex.season_versions(&srv.base, "TOK", &q(true, Some("95396"), &["Severance"], None), 1, Some(3)).await.unwrap();
    assert_eq!((un.len(), un[0].codec.as_str()), (1, "H265"));
}

#[tokio::test]
async fn jellyfin_films_series_saisons_et_episodes() {
    let _g = SERIAL.lock().await;
    let srv = fake_jellyfin(Arc::default()).await;
    scenario("Jellyfin", &srv.base, "KEY").await;
}

#[tokio::test]
async fn jellyfin_en_tete_dauthentification_et_mauvaise_cle_erreur_claire() {
    let _g = SERIAL.lock().await;
    i18n::set_srv("Jellyfin");
    i18n::set_lang("fr");
    let seen = Arc::new(Mutex::new(String::new()));
    let srv = fake_jellyfin(seen.clone()).await;
    Jellyfin::new().presence(&format!("{}/", srv.base), "KEY", &[json!({ "id": 1, "type": "movie", "title": "X" })]).await.unwrap(); // barre finale tolérée
    assert_eq!(*seen.lock().unwrap(), "MediaBrowser Token=\"KEY\"");
    let e = Jellyfin::new().check(&srv.base, "MAUVAISE", &q(true, None, &["X"], None)).await.unwrap_err();
    assert!(e.msg.contains("Erreur Jellyfin"), "{}", e.msg);
}

// Bout en bout : l'appli choisit le serveur renseigné, et ses messages portent son nom.
#[tokio::test]
async fn serveur_jellyfin_renseigne_utilise_nom_dans_les_messages_lien_et_infos() {
    let _g = SERIAL.lock().await;
    let jf = fake_jellyfin(Arc::default()).await;
    let s = start(Opts { disabled: true, config: Some(json!({ "jellyfin": { "url": jf.base, "key": "KEY" } })), ..Default::default() }).await;
    let cfg = s.get("/api/config").await.json;
    assert_eq!(cfg["server"], "jellyfin");
    assert_eq!(cfg["jellyfinKeySet"], true);
    assert!(!cfg.to_string().contains("KEY\"") && cfg.get("jellyfinKey").is_none(), "la clé ne ressort jamais");
    let info = s.get("/api/media/info").await.json;
    let port = jf.base.rsplit(':').next().unwrap().to_string();
    assert_eq!((info["server"].clone(), info["port"].clone()), (json!("jellyfin"), json!(port)));
    let ok = s.get("/api/media/check?tmdbId=438631&title=Dune&year=2021&type=movie").await.json;
    assert_eq!(ok["available"], true);
    assert!(ok["detail"].as_str().unwrap().contains("Jellyfin"));
    let batch = s.post("/api/media/presence", json!({ "items": [{ "id": 438631, "type": "movie", "title": "Dune", "year": 2021 }] })).await.json;
    assert_eq!(batch["present"][0]["present"], true);

    // Choix explicite de Plex alors qu'il n'est pas renseigné : rien n'est actif, pas d'erreur
    s.post("/api/config", json!({ "mediaServer": "plex" })).await;
    assert_eq!(s.get("/api/config").await.json["server"], Value::Null);
    assert_eq!(s.get("/api/media/info").await.json["server"], Value::Null);
    let off = s.get("/api/media/check?tmdbId=438631&title=Dune&type=movie").await.json;
    assert_eq!(off["available"], false);
    assert!(off.get("error").is_none());
    s.post("/api/config", json!({ "mediaServer": "jellyfin" })).await;
    assert_eq!(s.get("/api/config").await.json["server"], "jellyfin");
}

// Une demande d'invité dont le titre est déjà sur le serveur de médias sort de la liste « en attente » toute seule (fermée, marquée automatique).
#[tokio::test]
async fn demande_deja_sur_le_serveur_de_medias_est_fermee_toute_seule() {
    use kesal_findarr::requests::NewRequest;
    let _g = SERIAL.lock().await;
    let jf = fake_jellyfin(Arc::default()).await;
    let s = start(Opts { disabled: true, config: Some(json!({ "jellyfin": { "url": jf.base, "key": "KEY" } })), ..Default::default() }).await;
    let nouvelle = |id: &str, titre: &str, an: &str| NewRequest { kind: "movie".into(), tmdb_id: id.into(), title: titre.into(), year: an.into(), poster: String::new(), note: String::new(), seasons: vec![] };
    s.state.requests.add(nouvelle("438631", "Dune", "2021"), "g1", "Sophie");
    s.state.requests.add(nouvelle("999999", "Un film que personne n'a", "2030"), "g1", "Sophie");
    let items = s.get("/api/requests").await.json["items"].clone();
    let par_titre = |t: &str| items.as_array().unwrap().iter().find(|r| r["title"] == t).unwrap().clone();
    assert_eq!(par_titre("Dune")["status"], "done", "déjà sur le serveur : fermée");
    assert_eq!(par_titre("Dune")["auto"], true);
    assert_eq!(par_titre("Un film que personne n'a")["status"], "pending", "absent : reste en attente");
    assert_eq!(s.state.requests.pending_count(), 1);
    // La rouvrir à la main la remet en attente (et n'est plus « automatique ») ; elle sera refermée au prochain balayage.
    let id = par_titre("Dune")["id"].as_str().unwrap().to_string();
    s.post(&format!("/api/requests/{id}"), json!({ "status": "pending" })).await;
    let rouverte = s.state.requests.list().into_iter().find(|r| r.id == id).unwrap();
    assert_eq!((rouverte.status.as_str(), rouverte.auto), ("pending", false));
    assert_eq!(s.state.sweep_requests().await, 1);
}

#[tokio::test]
async fn plex_dit_le_hdr_dune_saison_et_ne_compte_un_fichier_double_quune_fois() {
    let _g = SERIAL.lock().await;
    let srv = fake_plex().await;
    let v = Plex::new().season_versions(&srv.base, "TOK", &q(true, Some("3030"), &["Serie HDR"], None), 1, None).await.unwrap();
    assert_eq!(serde_json::to_value(&v).unwrap(), json!([{ "quality": "4K", "codec": "H265", "sizeGB": "2.00", "audio": ["FRA"], "hdr": true, "episodes": 3 }]));
}

#[tokio::test]
async fn jellyfin_un_fichier_double_compte_pour_ses_deux_episodes() {
    let _g = SERIAL.lock().await;
    let srv = fake_jellyfin(Arc::default()).await;
    let ask = |e| { let (b, j) = (srv.base.clone(), Jellyfin::new()); async move { j.season_versions(&b, "KEY", &q(true, Some("95396"), &["Severance"], None), 1, e).await.unwrap() } };
    let all = ask(None).await;
    assert_eq!((all.len(), all[0].episodes, all[0].size_gb.as_str()), (1, 2, "2.00"));
    let second = ask(Some(3)).await;
    assert_eq!((second[0].episodes, second[0].size_gb.as_str()), (1, "2.00"));
}
