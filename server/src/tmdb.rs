//! TMDB : recherche films + séries + personnes, fiches, plateformes de streaming.
use crate::http::{client, send, AppError, Res};
use crate::i18n::{t, tf};
use crate::util::*;
use futures::future::{join_all, try_join_all};
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;

const IMG: &str = "https://image.tmdb.org/t/p/w185";
const PROFILE: &str = "https://image.tmdb.org/t/p/w185";

pub struct Tmdb {
    lang: RwLock<String>,
    region: RwLock<String>,
    base: RwLock<String>,
    /// Fiches lues pour le calendrier, gardées un moment : elles sont les mêmes d'un pays et d'une plateforme à l'autre.
    sheets: Mutex<HashMap<String, (Instant, Value)>>,
}

const SHEET_TTL: Duration = Duration::from_secs(30 * 60);
const MAX_SHEETS: usize = 1500;

impl Tmdb {
    pub fn new() -> Self {
        let base = std::env::var("TMDB_API_URL").unwrap_or_else(|_| "https://api.themoviedb.org/3".to_string());
        Tmdb { lang: RwLock::new("fr-FR".into()), region: RwLock::new("FR".into()), base: RwLock::new(base.trim_end_matches('/').to_string()), sheets: Mutex::new(HashMap::new()) }
    }
    /// Adresse de l'API (pour les tests : un faux TMDB).
    pub fn set_base(&self, url: &str) {
        *self.base.write().unwrap() = url.trim_end_matches('/').to_string();
    }
    /// Langue des titres et pays des plateformes (réglables).
    pub fn configure(&self, language: &str, region: &str) {
        if !language.is_empty() {
            *self.lang.write().unwrap() = language.to_string();
        }
        if !region.is_empty() {
            *self.region.write().unwrap() = region.to_string();
        }
    }
    pub fn lang(&self) -> String {
        self.lang.read().unwrap().clone()
    }
    pub fn region(&self) -> String {
        self.region.read().unwrap().clone()
    }

    fn key_ok(key: &str) -> Res<()> {
        if key.is_empty() {
            return Err(AppError::new(t("Clé TMDB manquante (Réglages)")));
        }
        Ok(())
    }

    /// GET sur l'API : renvoie le corps JSON.
    async fn get(&self, key: &str, path: &str, params: &[(&str, String)]) -> Res<Value> {
        Self::key_ok(key)?;
        // TMDB donne deux clés : la courte (« Clé API ») et la longue (« Jeton d'accès en lecture »). Les deux marchent.
        let long = key.starts_with("eyJ");
        let mut q: Vec<(String, String)> = vec![("language".into(), self.lang())];
        if !long {
            q.push(("api_key".into(), key.into()));
        }
        for (k, v) in params {
            q.retain(|(n, _)| n != k);
            q.push((k.to_string(), v.clone()));
        }
        let mut rb = client().get(format!("{}{}", self.base.read().unwrap(), path)).query(&q);
        if long {
            rb = rb.bearer_auth(key);
        }
        match send(rb, 10_000).await {
            Ok(r) => r.json(),
            Err(e) if e.status == Some(401) => Err(AppError::new(t("Clé TMDB invalide"))),
            Err(e) => Err(AppError::new(tf("Erreur TMDB : {msg}", &[("msg", &e.msg)]))),
        }
    }

    /// Une fiche du calendrier. `fields` : ce qu'on en garde.
    async fn sheet(&self, key: &str, path: &str, fields: &[&str]) -> Res<Value> {
        let id = format!("{}{path}", self.lang());
        if let Some((at, v)) = self.sheets.lock().unwrap().get(&id) {
            if at.elapsed() < SHEET_TTL {
                return Ok(v.clone());
            }
        }
        let full = self.get(key, path, &[]).await?;
        let v = Value::Object(fields.iter().map(|f| (f.to_string(), full[*f].clone())).collect());
        let mut sheets = self.sheets.lock().unwrap();
        if sheets.len() >= MAX_SHEETS {
            sheets.retain(|_, (at, _)| at.elapsed() < SHEET_TTL);
            if sheets.len() >= MAX_SHEETS {
                sheets.clear();
            }
        }
        sheets.insert(id, (Instant::now(), v.clone()));
        Ok(v)
    }

    // ---------------------------------------------------------------- recherche

    async fn raw_search(&self, key: &str, query: &str) -> Res<Vec<Value>> {
        let data = self.get(key, "/search/multi", &[("query", query.to_string()), ("include_adult", "false".into())]).await?;
        Ok(results(&data)
            .iter()
            .filter(|r| matches!(r["media_type"].as_str(), Some("movie") | Some("tv")))
            .map(|r| {
                json!({
                    "id": r["id"],
                    "type": r["media_type"],
                    "title": first_str(r, &["title", "name"]),
                    "originalTitle": first_str(r, &["original_title", "original_name", "title", "name"]),
                    "year": year_of(&first_str(r, &["release_date", "first_air_date"])),
                    "poster": poster(r, IMG),
                    "overview": s(r, "overview").unwrap_or("")
                })
            })
            .collect())
    }

    /// Films + séries, triés par popularité. L'année, si fournie, remonte les bons résultats.
    /// Si la saisie ne ressemble à rien de trouvé (faute de frappe), on cherche large puis on classe par ressemblance.
    pub async fn search(&self, key: &str, query: &str, year: Option<&str>) -> Res<(Vec<Value>, bool)> {
        Self::key_ok(key)?;
        let mut items = self.raw_search(key, query).await?;
        let mut corrected = false;
        let best = items.iter().map(|i| best_score(query, i)).fold(0.0_f64, f64::max);
        if best < 0.85 {
            let extra: Vec<Value> = join_all(variants(query).iter().map(|v| self.raw_search(key, v)))
                .await
                .into_iter()
                .flat_map(|r| r.unwrap_or_default())
                .collect();
            let mut seen: HashSet<String> = items.iter().map(item_key).collect();
            let mut pool = items.clone();
            pool.extend(extra.into_iter().filter(|i| seen.insert(item_key(i))));
            let mut ranked: Vec<(Value, f64)> = pool.into_iter().map(|i| { let sc = best_score(query, &i); (i, sc) }).filter(|(_, sc)| *sc >= 0.6).collect();
            ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            if !ranked.is_empty() {
                items = ranked.into_iter().map(|(i, _)| i).collect();
                corrected = true;
            }
        }
        if let Some(y) = year.filter(|y| !y.is_empty()) {
            let (a, b): (Vec<Value>, Vec<Value>) = items.into_iter().partition(|i| i["year"].as_str() == Some(y));
            items = a.into_iter().chain(b).collect();
        }
        items.truncate(12);
        Ok((items, corrected))
    }

    pub async fn tv_details(&self, key: &str, id: &str) -> Res<TvDetails> {
        Ok(self.tv_card(key, id).await?.0)
    }

    /// Les saisons d'une série, avec de quoi l'afficher (titre, année, affiche).
    pub async fn tv_card(&self, key: &str, id: &str) -> Res<(TvDetails, Value)> {
        Self::key_ok(key)?;
        let data = self.get(key, &format!("/tv/{}", enc(id)), &[]).await?;
        let card = json!({
            "title": first_str(&data, &["name", "original_name"]), "originalTitle": first_str(&data, &["original_name", "name"]),
            "year": year_of(&data["first_air_date"]), "poster": poster(&data, IMG)
        });
        let next = data.get("next_episode_to_air").filter(|v| v.is_object());
        let last = data.get("last_episode_to_air").filter(|v| v.is_object());
        let today = today();
        let last_out = last.and_then(|l| {
            let air = s(l, "air_date")?;
            (js_num(&l["season_number"]) > 0.0).then(|| Last { season: as_i64(&l["season_number"]).unwrap_or(0), episode: as_i64(&l["episode_number"]).unwrap_or(0), date: air.to_string() })
        });
        let seasons = data["seasons"]
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or(&[])
            .iter()
            .filter(|s| js_num(&s["season_number"]) > 0.0)
            .map(|sn| {
                let number = as_i64(&sn["season_number"]).unwrap_or(0);
                let air = s(sn, "air_date").unwrap_or("").to_string();
                let episodes = as_i64(&sn["episode_count"]).unwrap_or(0);
                let aired = match next {
                    Some(n) if as_i64(&n["season_number"]) == Some(number) => (as_i64(&n["episode_number"]).unwrap_or(0) - 1).max(0),
                    _ => episodes,
                };
                Season { number, name: sn["name"].clone(), episodes, year: year_of(&Value::String(air.clone())), air_date: air.clone(), upcoming: air.is_empty() || air > today, aired }
            })
            .collect();
        Ok((TvDetails { id: data["id"].clone(), last: last_out, seasons }, card))
    }

    /// Titre d'origine et dates de sortie d'un film (gardés en mémoire comme les fiches du calendrier).
    pub async fn movie_sheet(&self, key: &str, id: &str) -> Res<Value> {
        self.sheet(key, &format!("/movie/{}?append_to_response=release_dates", enc(id)), &["original_title", "release_date", "release_dates"]).await
    }

    /// Nombre d'épisodes d'une saison et combien sont déjà diffusés.
    pub async fn season_info(&self, key: &str, id: &str, season: &str) -> Res<Value> {
        Self::key_ok(key)?;
        let data = self.get(key, &format!("/tv/{}/season/{}", enc(id), enc(season)), &[]).await?;
        let eps = data["episodes"].as_array().cloned().unwrap_or_default();
        let today = today();
        let aired = eps.iter().filter(|e| s(e, "air_date").map(|d| d <= today.as_str()).unwrap_or(false)).count();
        Ok(json!({ "total": eps.len(), "aired": aired }))
    }

    pub async fn people(&self, key: &str, query: &str) -> Res<(Vec<Value>, bool)> {
        Self::key_ok(key)?;
        let data = self.get(key, "/search/person", &[("query", query.to_string()), ("include_adult", "false".into())]).await?;
        Ok(pick_people(&results(&data), query))
    }

    /// Suggestions pendant la frappe : films, séries et personnes. Repli tolérant aux fautes si rien ne sort.
    pub async fn suggest(&self, key: &str, query: &str) -> Res<Vec<Value>> {
        Self::key_ok(key)?;
        let data = self.get(key, "/search/multi", &[("query", query.to_string()), ("include_adult", "false".into())]).await?;
        let mut out: Vec<Value> = results(&data)
            .iter()
            .take(12)
            .filter_map(|r| {
                match r["media_type"].as_str() {
                    Some("person") => {
                        if s(r, "profile_path").is_none() || known_for(r).is_empty() {
                            return None; // inconnus sans photo : du bruit
                        }
                        Some(json!({ "kind": "person", "id": r["id"], "name": r["name"], "photo": poster_of(r, "profile_path", PROFILE), "known": known_text(r), "popularity": r["popularity"] }))
                    }
                    Some("movie") | Some("tv") => Some(json!({
                        "kind": "item", "id": r["id"], "type": r["media_type"], "title": first_str(r, &["title", "name"]),
                        "originalTitle": first_str(r, &["original_title", "original_name", "title", "name"]),
                        "year": year_of(&first_str(r, &["release_date", "first_air_date"])), "poster": poster(r, IMG),
                        "overview": s(r, "overview").unwrap_or(""), "popularity": r["popularity"]
                    })),
                    _ => None,
                }
            })
            .collect();
        // Une personne très peu connue ne doit pas passer devant les films : on garde l'ordre TMDB (popularité), 8 max.
        out.truncate(8);
        if out.is_empty() && query.chars().count() >= 4 {
            let (found, _) = self.search(key, query, None).await?;
            out = found
                .into_iter()
                .take(6)
                .map(|mut i| {
                    if let Some(o) = i.as_object_mut() {
                        let mut m = Map::new();
                        m.insert("kind".into(), json!("item"));
                        m.extend(std::mem::take(o));
                        *o = m;
                    }
                    i
                })
                .collect();
        }
        Ok(out)
    }

    /// Distribution d'un film ou d'une série (acteurs principaux).
    pub async fn credits(&self, key: &str, kind: &str, id: &str) -> Res<Vec<Value>> {
        Self::key_ok(key)?;
        let path = if kind == "tv" { format!("/tv/{}/aggregate_credits", enc(id)) } else { format!("/movie/{}/credits", enc(id)) };
        let data = self.get(key, &path, &[]).await?;
        Ok(data["cast"]
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or(&[])
            .iter()
            .take(18)
            .map(|c| {
                let character = if kind == "tv" {
                    c["roles"].as_array().and_then(|r| r.first()).and_then(|r| s(r, "character")).unwrap_or("").to_string()
                } else {
                    s(c, "character").unwrap_or("").to_string()
                };
                json!({ "id": c["id"], "name": c["name"], "character": character, "photo": poster_of(c, "profile_path", PROFILE) })
            })
            .collect())
    }

    /// Fiche d'une personne + tous ses films et séries (jeu et réalisation), sans les plateaux télé / actualités.
    pub async fn person(&self, key: &str, id: &str) -> Res<Value> {
        Self::key_ok(key)?;
        let (path_p, path_c) = (format!("/person/{}", enc(id)), format!("/person/{}/combined_credits", enc(id)));
        let (p, c) = futures::try_join!(self.get(key, &path_p, &[]), self.get(key, &path_c, &[]))?;
        let mut map: IndexMap<String, Value> = IndexMap::new();
        let mut add = |r: &Value, role: &str| {
            if !matches!(r["media_type"].as_str(), Some("movie") | Some("tv")) {
                return;
            }
            let genres: Vec<i64> = r["genre_ids"].as_array().map(|a| a.iter().filter_map(as_i64).collect()).unwrap_or_default();
            if genres.iter().any(|g| *g == 10767 || *g == 10763) {
                return; // talk-show, actualités
            }
            // « Lui-même » : invité, archives, documentaire. On garde seulement en télé-réalité (là, c'est le vrai rôle).
            let low = role.to_lowercase();
            if (low.starts_with("self") || low.starts_with("himself") || low.starts_with("herself") || low.starts_with("lui-m") || low.starts_with("elle-m")) && !genres.contains(&10764) {
                return;
            }
            let k = format!("{}{}", r["media_type"].as_str().unwrap_or(""), js_str(&r["id"]));
            let entry = map.entry(k).or_insert_with(|| {
                json!({
                    "id": r["id"], "type": r["media_type"], "title": first_str(r, &["title", "name"]),
                    "originalTitle": first_str(r, &["original_title", "original_name", "title", "name"]),
                    "year": year_of(&first_str(r, &["release_date", "first_air_date"])), "poster": poster(r, IMG),
                    "overview": s(r, "overview").unwrap_or(""), "popularity": if truthy(r.get("popularity")) { r["popularity"].clone() } else { json!(0) }, "roles": []
                })
            });
            if !role.is_empty() {
                let roles = entry["roles"].as_array_mut().unwrap();
                if !roles.iter().any(|x| x.as_str() == Some(role)) {
                    roles.push(json!(role));
                }
            }
        };
        for r in c["cast"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let role = s(r, "character").map(|x| x.to_string()).unwrap_or_else(|| t("Acteur"));
            add(r, &role);
        }
        for r in c["crew"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            if r["job"].as_str() == Some("Director") {
                add(r, &t("Réalisateur"));
            }
        }
        let mut credits: Vec<Value> = map.into_values().collect();
        credits.sort_by(|a, b| {
            let ya = s(a, "year").unwrap_or("0");
            let yb = s(b, "year").unwrap_or("0");
            yb.cmp(ya).then_with(|| js_num(&b["popularity"]).partial_cmp(&js_num(&a["popularity"])).unwrap_or(std::cmp::Ordering::Equal))
        });
        credits.truncate(200);
        let bio: String = s(&p, "biography").unwrap_or("").chars().take(400).collect();
        Ok(json!({
            "id": p["id"], "name": p["name"], "department": s(&p, "known_for_department").unwrap_or(""),
            "photo": poster_of(&p, "profile_path", PROFILE),
            "birthday": s(&p, "birthday").unwrap_or(""), "bio": bio, "credits": credits
        }))
    }

    // ---------------------------------------------------------------- streaming

    /// Séries d'une plateforme ayant des épisodes dans la période, dans le pays `region`.
    ///  - récentes : au catalogue du pays ET venant de la chaîne de la plateforme ou d'un partenaire ;
    ///  - à venir : annonces de la chaîne de la plateforme (sans pays, donc filtrées par langue), plus les épisodes
    ///    des partenaires déjà au catalogue du pays.
    /// TMDB ne donne pas l'épisode avec la liste : on lit chaque fiche.
    pub async fn series_episodes(&self, key: &str, pf: &Platform, when: &str, region: &str) -> Res<Vec<Value>> {
        let new = when == "new";
        let range: Vec<(&str, String)> = if new {
            vec![("air_date.gte", iso_day(-45)), ("air_date.lte", iso_day(0))]
        } else {
            vec![("air_date.gte", iso_day(0)), ("air_date.lte", iso_day(240))]
        };
        // Journaux, talk-shows et feuilletons écartés : ils rempliraient la liste.
        let mut base = range;
        base.push(("sort_by", "popularity.desc".into()));
        base.push(("timezone", timezone_of(region).into()));
        base.push(("without_genres", "10763,10767,10766".into()));
        let in_country = |base: &Vec<(&'static str, String)>| {
            let mut p = base.clone();
            p.push(("watch_region", region.to_string()));
            p.push(("with_watch_monetization_types", "flatrate".into()));
            p.push(("with_watch_providers", pf.id.to_string()));
            p
        };
        let join = |ids: Vec<i64>| ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("|");
        let mut queries: Vec<(bool, Vec<(&str, String)>)> = Vec::new();
        if new {
            let mut p = in_country(&base);
            let mut all = vec![pf.net];
            all.extend(pf.partners);
            p.push(("with_networks", join(all)));
            queries.push((true, p));
        } else {
            let mut p = base.clone();
            p.push(("with_networks", pf.net.to_string()));
            queries.push((false, p));
            if !pf.partners.is_empty() {
                let mut p = in_country(&base);
                p.push(("with_networks", join(pf.partners.to_vec())));
                queries.push((true, p));
            }
        }
        let mut jobs = Vec::new();
        for (scoped, params) in &queries {
            for page in [1, 2] {
                let mut p = params.clone();
                p.push(("page", page.to_string()));
                jobs.push(async move {
                    let d = self.get(key, "/discover/tv", &p).await?;
                    Ok::<_, AppError>(results(&d).into_iter().map(|x| (x, *scoped)).collect::<Vec<_>>())
                });
            }
        }
        let pages = try_join_all(jobs).await?;
        let mut seen: IndexMap<i64, (Value, bool)> = IndexMap::new();
        for (r, scoped) in pages.into_iter().flatten() {
            if s(&r, "poster_path").is_none() {
                continue;
            }
            let id = as_i64(&r["id"]).unwrap_or(0);
            match seen.get_mut(&id) {
                None => {
                    seen.insert(id, (r, scoped));
                }
                Some(prev) => {
                    if scoped {
                        prev.1 = true;
                    }
                }
            }
        }
        let mut list: Vec<(Value, bool)> = seen.into_values().collect();
        list.sort_by(|a, b| js_num(&b.0["popularity"]).partial_cmp(&js_num(&a.0["popularity"])).unwrap_or(std::cmp::Ordering::Equal));
        list.truncate(50);
        let langs = self.allowed_languages();
        let (min_new, min_soon, max_soon) = (iso_day(-45), iso_day(0), iso_day(240));
        let out = join_all(list.into_iter().map(|(r, scoped)| {
            let (langs, min_new, min_soon, max_soon) = (&langs, &min_new, &min_soon, &max_soon);
            async move {
                let d = self.sheet(key, &format!("/tv/{}", js_str(&r["id"])), &["last_episode_to_air", "next_episode_to_air", "original_language", "first_air_date"]).await.ok()?;
                let e = if new { d.get("last_episode_to_air") } else { d.get("next_episode_to_air") }.filter(|v| v.is_object())?;
                let air = s(e, "air_date")?;
                let season = as_i64(&e["season_number"]).filter(|n| *n != 0)?;
                let episode = as_i64(&e["episode_number"]).unwrap_or(0);
                let out_of_range = if new { air < min_new.as_str() } else { air < min_soon.as_str() || air > max_soon.as_str() };
                if out_of_range || episode > MAX_EPISODE {
                    return None;
                }
                if !scoped && !langs.contains(s(&d, "original_language").unwrap_or("")) {
                    return None;
                }
                let first_air = s(&d, "first_air_date");
                let tag = if season == 1 && (episode == 1 || first_air.map(|f| f >= min_new.as_str()).unwrap_or(false)) {
                    t("Nouvelle série")
                } else if episode == 1 {
                    tf("Nouvelle saison {n}", &[("n", &season)])
                } else {
                    tf("S{s} · épisode {e}", &[("s", &season), ("e", &episode)])
                };
                let mut item = r.clone();
                let o = item.as_object_mut()?;
                o.insert("media_type".into(), json!("tv"));
                o.insert("date".into(), json!(air));
                o.insert("season".into(), json!(season));
                o.insert("tag".into(), json!(tag));
                Some(item)
            }
        }))
        .await;
        Ok(out.into_iter().flatten().collect())
    }

    fn allowed_languages(&self) -> HashSet<String> {
        let mut set: HashSet<String> = ["fr", "en", "es", "de", "it", "ko", "ja"].iter().map(|s| s.to_string()).collect();
        set.insert(self.lang().chars().take(2).collect::<String>().to_lowercase());
        set
    }

    /// Sorties d'une plateforme : when = 'new' (récentes, les plus populaires d'abord)
    /// ou 'soon' (annoncées, par date). kind = 'all' | 'movie' | 'tv'. region = le pays dont on veut les sorties.
    /// « dates » : la date de sortie du film dans ce pays, si TMDB la donne.
    pub async fn streaming(&self, key: &str, platform: &str, when: &str, kind: &str, region: &str) -> Res<Vec<Value>> {
        let pf = platform_of(platform).ok_or_else(|| AppError::new(t("Plateforme inconnue")))?;
        Self::key_ok(key)?;
        if platform == "canal" && !CANAL.contains(&region) {
            return Ok(vec![]);
        }
        let new = when == "new";
        let mut all: Vec<Value> = Vec::new();
        let movies = async {
            if kind == "tv" {
                return Ok::<Vec<Value>, AppError>(vec![]);
            }
            // Dates DU PAYS : avec `region`, TMDB filtre sur les sorties de ce pays (salles, numérique) et non sur la première
            // sortie mondiale : un film sorti aux États-Unis en mars peut sortir ici en mai. Les rediffusions télé et les
            // sorties physiques sont écartées, sinon de vieux films reviendraient dans les « nouveautés ».
            // Beaucoup de films de plateforme n'ont aucune date pour notre pays : on garde aussi la recherche par sortie
            // mondiale, et ceux-là gardent leur date mondiale.
            let (lo, hi) = if new { (iso_day(-60), iso_day(0)) } else { (iso_day(0), iso_day(240)) };
            let sort = if new { "popularity.desc" } else { "primary_release_date.asc" };
            let common: Vec<(&str, String)> = vec![
                ("watch_region", region.to_string()),
                ("with_watch_monetization_types", "flatrate".into()),
                ("include_adult", "false".into()),
                ("with_watch_providers", pf.id.to_string()),
                ("sort_by", sort.into()),
            ];
            let mut by_country = common.clone();
            by_country.push(("region", region.to_string()));
            by_country.push(("with_release_type", "2|3|4".into()));
            by_country.push(("release_date.gte", lo.clone()));
            by_country.push(("release_date.lte", hi.clone()));
            let mut by_world = common;
            by_world.push(("primary_release_date.gte", lo.clone()));
            by_world.push(("primary_release_date.lte", hi.clone()));
            let mut jobs = Vec::new();
            for params in [by_country, by_world] {
                for page in [1, 2] {
                    let mut p = params.clone();
                    p.push(("page", page.to_string()));
                    jobs.push(async move { Ok::<_, AppError>(results(&self.get(key, "/discover/movie", &p).await?)) });
                }
            }
            let mut seen: HashSet<i64> = HashSet::new();
            let mut rows: Vec<Value> = Vec::new();
            for x in try_join_all(jobs).await?.into_iter().flatten() {
                if s(&x, "poster_path").is_some() && seen.insert(as_i64(&x["id"]).unwrap_or(0)) {
                    rows.push(x);
                }
            }
            rows.truncate(40);
            // La date de sortie dans le pays vient de la fiche « release_dates » ; sans elle, on garde la date mondiale.
            let (lo_ref, hi_ref) = (&lo, &hi);
            Ok(join_all(rows.into_iter().map(|mut x| async move {
                // Ces demandes partent toutes ensemble : un refus passager de TMDB mérite un second essai.
                let path = format!("/movie/{}/release_dates", js_str(&x["id"]));
                let mut answer = self.sheet(key, &path, &["results"]).await;
                if answer.is_err() {
                    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                    answer = self.sheet(key, &path, &["results"]).await;
                }
                let local = match answer {
                    Ok(d) => release_date_in(&d, region, lo_ref, hi_ref),
                    Err(_) => Local::Unknown,
                };
                let o = x.as_object_mut()?;
                o.insert("media_type".into(), json!("movie"));
                let d = match local {
                    Local::On(d) => {
                        o.insert("dates".into(), json!({ region: d }));
                        json!(d)
                    }
                    // Sorti dans le monde dans la période, mais chez nous avant ou après : pas une sortie d'ici.
                    Local::Outside => return None,
                    // Date locale inconnue : on ne garde la date du film que si elle est dans la période. Sinon une
                    // ressortie s'afficherait à sa toute première date (« mercredi 19 octobre 1977 »).
                    Local::Unknown => match o.get("release_date").and_then(Value::as_str) {
                        Some(w) if w >= lo_ref.as_str() && w <= hi_ref.as_str() => json!(w),
                        _ => return None,
                    },
                };
                // « release_date » reste tel quel : l'année affichée (et cherchée sur Plex) est celle du film, pas d'une ressortie.
                o.insert("date".into(), d);
                Some(x)
            }))
            .await
            .into_iter()
            .flatten()
            .collect())
        };
        let series = async {
            if kind == "movie" {
                return Ok(vec![]);
            }
            self.series_episodes(key, &pf, when, region).await
        };
        let (m, sr) = futures::try_join!(movies, series)?;
        all.extend(m);
        all.extend(sr);
        all.retain(|r| s(r, "poster_path").is_some());
        if new {
            all.sort_by(|a, b| js_num(&b["popularity"]).partial_cmp(&js_num(&a["popularity"])).unwrap_or(std::cmp::Ordering::Equal));
        } else {
            all.sort_by(|a, b| s(a, "date").unwrap_or("undefined").cmp(s(b, "date").unwrap_or("undefined")));
        }
        all.truncate(40);
        Ok(all
            .iter()
            .map(|r| {
                let mut o = json!({
                    "id": r["id"], "type": r["media_type"], "title": first_str(r, &["title", "name"]),
                    "originalTitle": first_str(r, &["original_title", "original_name", "title", "name"]),
                    "year": year_of(&first_str(r, &["release_date", "first_air_date"])), "date": s(r, "date").unwrap_or(""),
                    "dates": r.get("dates").cloned().unwrap_or_else(|| json!({})), "popularity": js_num(&r["popularity"])
                });
                let m = o.as_object_mut().unwrap();
                if let Some(v) = r.get("season").filter(|v| !v.is_null()) {
                    m.insert("season".into(), v.clone());
                }
                if let Some(v) = r.get("tag").filter(|v| !v.is_null()) {
                    m.insert("tag".into(), v.clone());
                }
                m.insert("poster".into(), json!(format!("{}{}", IMG, s(r, "poster_path").unwrap_or(""))));
                m.insert("overview".into(), json!(s(r, "overview").unwrap_or("")));
                o
            })
            .collect())
    }

    /// Test de la clé : appel le plus léger de l'API.
    pub async fn ping(&self, key: &str) -> Res<()> {
        self.get(key, "/configuration", &[]).await.map(|_| ())
    }
}

// -------------------------------------------------------------------- types

#[derive(Debug, Clone, Serialize)]
pub struct Last {
    pub season: i64,
    pub episode: i64,
    pub date: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Season {
    pub number: i64,
    pub name: Value,
    pub episodes: i64,
    pub year: String,
    #[serde(rename = "airDate")]
    pub air_date: String,
    pub upcoming: bool,
    pub aired: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TvDetails {
    pub id: Value,
    pub last: Option<Last>,
    pub seasons: Vec<Season>,
}

// -------------------------------------------------------------------- plateformes

/// Où Canal+ existe (elle n'annonce rien ailleurs, alors que ses séries seraient trouvées par leur chaîne).
const CANAL: [&str; 5] = ["FR", "BE", "CH", "LU", "MC"];

/// Plateformes : identifiant « où regarder » TMDB, identifiant de la chaîne (réseau) de la plateforme elle-même,
/// et chaînes partenaires dont les épisodes y arrivent le jour même ou le lendemain (Hulu, ABC… sur Disney+).
/// TMDB sait qu'une série est au catalogue d'une plateforme, mais pas si le dernier épisode y est : sans ce filtre par chaîne,
/// New York Unité Spéciale (NBC) ressortirait « nouveauté » de Netflix, Prime et Disney+ à la fois parce que leurs anciennes saisons y sont.
#[derive(Debug, Clone, Copy)]
pub struct Platform {
    pub id: &'static str,
    pub net: i64,
    pub partners: &'static [i64],
}

pub const MAX_EPISODE: i64 = 40; // au-delà : feuilleton quotidien ou émission à rallonge (épisode 231 d'une saison…)

pub const PLATFORM_KEYS: [&str; 6] = ["netflix", "prime", "disney", "apple", "canal", "paramount"];

/// Ce que dit TMDB de la sortie d'un film dans notre pays.
#[derive(Debug, PartialEq)]
pub enum Local {
    /// Date de sortie dans le pays, dans la période demandée.
    On(String),
    /// Le pays a des sorties, mais aucune dans la période.
    Outside,
    /// Rien pour ce pays (ou fiche introuvable) : on ne sait pas.
    Unknown,
}

/// Date de sortie d'un film dans un pays, d'après la réponse de `/movie/{id}/release_dates`.
/// Seules comptent les sorties en salles (limitée ou générale) et en numérique : ni avant-premières de festival,
/// ni sorties physiques, ni diffusions télé. On prend la plus proche du début de la période [lo, hi].
pub fn release_date_in(d: &Value, region: &str, lo: &str, hi: &str) -> Local {
    let mut dates: Vec<String> = results(d)
        .iter()
        .filter(|c| s(c, "iso_3166_1") == Some(region))
        .flat_map(|c| c["release_dates"].as_array().cloned().unwrap_or_default())
        .filter(|r| matches!(as_i64(&r["type"]), Some(2..=4)))
        .filter_map(|r| s(&r, "release_date").map(|x| x.chars().take(10).collect::<String>()))
        .filter(|x| x.len() == 10)
        .collect();
    dates.sort();
    if dates.is_empty() {
        return Local::Unknown;
    }
    match dates.into_iter().find(|x| x.as_str() >= lo && x.as_str() <= hi) {
        Some(d) => Local::On(d),
        None => Local::Outside,
    }
}

/// Fuseau horaire d'un pays, pour que « sorti aujourd'hui » veuille dire aujourd'hui chez nous
/// et non à New York (TMDB compte les dates des séries dans ce fuseau par défaut).
pub fn timezone_of(region: &str) -> &'static str {
    match region {
        "FR" | "MC" | "LU" => "Europe/Paris",
        "BE" => "Europe/Brussels",
        "CH" => "Europe/Zurich",
        "ES" => "Europe/Madrid",
        "PT" => "Europe/Lisbon",
        "IT" => "Europe/Rome",
        "DE" => "Europe/Berlin",
        "AT" => "Europe/Vienna",
        "NL" => "Europe/Amsterdam",
        "GB" | "IE" => "Europe/London",
        "SE" => "Europe/Stockholm",
        "NO" => "Europe/Oslo",
        "DK" => "Europe/Copenhagen",
        "FI" => "Europe/Helsinki",
        "PL" => "Europe/Warsaw",
        "CA" => "America/Toronto",
        "MX" => "America/Mexico_City",
        "BR" => "America/Sao_Paulo",
        "AR" => "America/Argentina/Buenos_Aires",
        "CO" => "America/Bogota",
        "CL" => "America/Santiago",
        "JP" => "Asia/Tokyo",
        "KR" => "Asia/Seoul",
        "IN" => "Asia/Kolkata",
        "AU" => "Australia/Sydney",
        "NZ" => "Pacific/Auckland",
        _ => "America/New_York",
    }
}

pub fn platform_of(name: &str) -> Option<Platform> {
    Some(match name {
        "netflix" => Platform { id: "8", net: 213, partners: &[] },
        // Le numéro change avec le pays : 119 en France, 9 aux États-Unis, au Royaume-Uni ou en Allemagne.
        "prime" => Platform { id: "119|9", net: 1024, partners: &[] },
        "disney" => Platform { id: "337", net: 2739, partners: &[453, 2, 88, 19, 1267, 43] }, // Hulu, ABC, FX, FOX, Freeform, National Geographic
        "apple" => Platform { id: "350", net: 2552, partners: &[] },
        "canal" => Platform { id: "381", net: 285, partners: &[49, 3186] }, // HBO, HBO Max
        // Paramount+ existe sous plusieurs offres (directe, Premium, Essential aux États-Unis, via Amazon) : « | » = l'une ou l'autre.
        "paramount" => Platform { id: "531|2303|2616|582", net: 4330, partners: &[16, 67, 47, 13, 33] }, // CBS, Showtime, Comedy Central, Nickelodeon, MTV
        _ => return None,
    })
}

pub fn platform_name(key: &str) -> &'static str {
    match key {
        "netflix" => "Netflix",
        "prime" => "Prime Video",
        "disney" => "Disney+",
        "apple" => "Apple TV+",
        "canal" => "Canal+",
        "paramount" => "Paramount+",
        _ => "",
    }
}

// -------------------------------------------------------------------- aides

fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string().replace("%2D", "-").replace("%5F", "_").replace("%2E", ".")
}

fn results(data: &Value) -> Vec<Value> {
    data["results"].as_array().cloned().unwrap_or_default()
}

fn poster(r: &Value, base: &str) -> Value {
    poster_of(r, "poster_path", base)
}

fn poster_of(r: &Value, field: &str, base: &str) -> Value {
    match s(r, field) {
        Some(p) => json!(format!("{base}{p}")),
        None => Value::Null,
    }
}

fn item_key(i: &Value) -> String {
    format!("{}{}", i["type"].as_str().unwrap_or(""), js_str(&i["id"]))
}

fn known_for(r: &Value) -> Vec<Value> {
    r["known_for"].as_array().cloned().unwrap_or_default()
}

fn known_text(r: &Value) -> String {
    known_for(r).iter().filter_map(|k| first_string(k, &["title", "name"])).take(2).collect::<Vec<_>>().join(", ")
}

/// Compare sans accents, sans casse, sans ponctuation, « & » = « and ».
pub fn fold(t: &str) -> String {
    let base: String = t.nfd().filter(|c| !('\u{0300}'..='\u{036f}').contains(c)).collect::<String>().to_lowercase().replace('&', " and ");
    let mut out = String::new();
    let mut gap = false;
    for c in base.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

pub fn lev(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (m, n) = (a.len(), b.len());
    let mut prev: Vec<usize> = (0..=n).collect();
    for i in 1..=m {
        let mut cur = vec![i];
        for j in 1..=n {
            let v = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + if a[i - 1] == b[j - 1] { 0 } else { 1 });
            cur.push(v);
        }
        prev = cur;
    }
    prev[n]
}

pub fn ratio(a: &str, b: &str) -> f64 {
    let (la, lb) = (a.chars().count(), b.chars().count());
    if la == 0 && lb == 0 {
        1.0
    } else {
        1.0 - lev(a, b) as f64 / la.max(lb) as f64
    }
}

/// Ressemblance (0-1) entre ce qui a été tapé et un titre : mot à mot (un mot tapé peut n'être que le début d'un mot du titre), puis phrase entière.
pub fn similarity(query: &str, title: &str) -> f64 {
    let (q, t) = (fold(query), fold(title));
    if q.is_empty() || t.is_empty() {
        return 0.0;
    }
    if t.starts_with(&q) || t.contains(&format!(" {q}")) {
        return 1.0;
    }
    let qt: Vec<&str> = q.split(' ').collect();
    let tt: Vec<&str> = t.split(' ').collect();
    let token: f64 = qt
        .iter()
        .map(|w| {
            tt.iter()
                .map(|x| {
                    let head: String = x.chars().take(w.chars().count()).collect();
                    ratio(w, x).max(ratio(w, &head))
                })
                .fold(f64::MIN, f64::max)
        })
        .sum::<f64>()
        / qt.len() as f64;
    0.8 * token + 0.2 * ratio(&q, &t)
}

fn best_score(query: &str, it: &Value) -> f64 {
    similarity(query, it["title"].as_str().unwrap_or("")).max(similarity(query, it["originalTitle"].as_str().unwrap_or("")))
}

/// Variantes de la recherche pour rattraper une faute : chaque mot entier ou tronqué (TMDB ne fait que de la recherche par début de mot).
pub fn variants(query: &str) -> Vec<String> {
    let q = fold(query);
    let mut out: Vec<String> = Vec::new();
    let mut add = |v: String| {
        if !out.contains(&v) {
            out.push(v);
        }
    };
    for w in q.split(' ').filter(|w| w.chars().count() >= 3) {
        add(w.to_string());
        for k in [6usize, 5, 4, 3] {
            if w.chars().count() > k {
                add(w.chars().take(k).collect());
            }
        }
    }
    let len = q.chars().count();
    for k in 1..=3usize {
        if len >= k + 4 {
            add(q.chars().take(len - k).collect());
        }
    }
    out.retain(|v| *v != q);
    out.truncate(12);
    out
}

const MIN_POPULARITY: f64 = 2.0;

/// Personnes dont le nom ressemble à ce qui a été tapé : l'acteur proposé pendant la frappe doit rester proposé après « Chercher ».
/// Écartés comme dans les suggestions : sans photo ni titre connu (du bruit). Si on n'a tapé qu'une partie du nom (« Dune », « Lupin »),
/// seules les personnes un peu connues restent : sinon chaque recherche de titre ramènerait des inconnus qui portent ce mot.
/// `first` : on a tapé (presque) le nom entier, la personne passe avant les titres ; « Chalamet », lui, reste sous les titres.
pub fn pick_people(found: &[Value], query: &str) -> (Vec<Value>, bool) {
    let full = |r: &Value| ratio(&fold(query), &fold(r["name"].as_str().unwrap_or(""))) >= 0.8;
    let kept: Vec<&Value> = found
        .iter()
        .filter(|r| {
            s(r, "profile_path").is_some()
                && !known_for(r).is_empty()
                && similarity(query, r["name"].as_str().unwrap_or("")) >= 0.8
                && (full(r) || js_num(&r["popularity"]) >= MIN_POPULARITY)
        })
        .take(6)
        .collect();
    let first = kept.first().map(|r| full(r)).unwrap_or(false);
    let items = kept
        .iter()
        .map(|r| json!({ "kind": "person", "id": r["id"], "name": r["name"], "photo": poster_of(r, "profile_path", PROFILE), "known": known_text(r) }))
        .collect();
    (items, first)
}
