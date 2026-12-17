const { t } = require('./i18n');
const axios = require('axios');

const API = 'https://api.themoviedb.org/3';
const IMG = 'https://image.tmdb.org/t/p/w185';

// Langue des titres et pays des plateformes de streaming (réglables).
let LANG = 'fr-FR', REGION = 'FR';
const configure = o => { if (o && o.language) LANG = o.language; if (o && o.region) REGION = o.region; };

function client(key) {
  if (!key) throw new Error(t('Clé TMDB manquante (Réglages)'));
  return (path, params = {}) =>
    axios.get(`${API}${path}`, { params: { api_key: key, language: LANG, ...params }, timeout: 10000 })
      .catch(e => {
        if (e.response && e.response.status === 401) throw new Error(t('Clé TMDB invalide'));
        throw new Error(t('Erreur TMDB : {msg}', { msg: e.message }));
      });
}

const yearOf = d => (d ? String(d).slice(0, 4) : '');

const fold = t => String(t || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/&/g, ' and ').replace(/[^a-z0-9]+/g, ' ').trim();

function lev(a, b) {
  const m = a.length, n = b.length;
  let prev = Array.from({ length: n + 1 }, (_, j) => j);
  for (let i = 1; i <= m; i++) {
    const cur = [i];
    for (let j = 1; j <= n; j++) cur[j] = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    prev = cur;
  }
  return prev[n];
}
const ratio = (a, b) => (a || b ? 1 - lev(a, b) / Math.max(a.length, b.length) : 1);

// Ressemblance (0-1) entre ce qui a été tapé et un titre : mot à mot (un mot tapé peut n'être que le début d'un mot du titre), puis phrase entière.
function similarity(query, title) {
  const q = fold(query), t = fold(title);
  if (!q || !t) return 0;
  if (t.startsWith(q) || t.includes(' ' + q)) return 1;
  const qt = q.split(' '), tt = t.split(' ');
  const tokenScore = qt.reduce((sum, w) => sum + Math.max(...tt.map(x => Math.max(ratio(w, x), ratio(w, x.slice(0, w.length))))), 0) / qt.length;
  return 0.8 * tokenScore + 0.2 * ratio(q, t);
}
const bestScore = (query, it) => Math.max(similarity(query, it.title), similarity(query, it.originalTitle));

async function rawSearch(get, query) {
  const { data } = await get('/search/multi', { query, include_adult: false });
  return (data.results || [])
    .filter(r => r.media_type === 'movie' || r.media_type === 'tv')
    .map(r => ({
      id: r.id,
      type: r.media_type,
      title: r.title || r.name,
      originalTitle: r.original_title || r.original_name || r.title || r.name,
      year: yearOf(r.release_date || r.first_air_date),
      poster: r.poster_path ? IMG + r.poster_path : null,
      overview: r.overview || ''
    }));
}

// Variantes de la recherche pour rattraper une faute : chaque mot entier ou tronqué (TMDB ne fait que de la recherche par début de mot).
function variants(query) {
  const words = fold(query).split(' ').filter(w => w.length >= 3);
  const out = new Set();
  words.forEach(w => { out.add(w); [6, 5, 4, 3].forEach(k => { if (w.length > k) out.add(w.slice(0, k)); }); });
  const q = fold(query);
  for (let k = 1; k <= 3; k++) if (q.length - k >= 4) out.add(q.slice(0, -k));
  out.delete(q);
  return [...out].slice(0, 12);
}

// Films + séries, triés par popularité. L'année, si fournie, remonte les bons résultats.
// Si la saisie ne ressemble à rien de trouvé (faute de frappe), on cherche large puis on classe par ressemblance.
async function search(key, query, year) {
  const get = client(key);
  let items = await rawSearch(get, query);
  let corrected = false;
  const best = Math.max(0, ...items.map(i => bestScore(query, i)));
  if (best < 0.85) {
    const extra = (await Promise.all(variants(query).map(v => rawSearch(get, v).catch(() => [])))).flat();
    const seen = new Set(items.map(i => i.type + i.id));
    const pool = [...items, ...extra.filter(i => !seen.has(i.type + i.id) && seen.add(i.type + i.id))];
    const ranked = pool.map(i => ({ i, s: bestScore(query, i) })).filter(x => x.s >= 0.6).sort((a, b) => b.s - a.s);
    if (ranked.length) { items = ranked.map(x => x.i); corrected = true; }
  }
  if (year) {
    items = [...items.filter(i => i.year === String(year)), ...items.filter(i => i.year !== String(year))];
  }
  items = items.slice(0, 12);
  if (corrected) items.corrected = true;
  return items;
}

async function tvDetails(key, id) {
  const get = client(key);
  const { data } = await get(`/tv/${encodeURIComponent(id)}`);
  const next = data.next_episode_to_air;
  const last = data.last_episode_to_air;
  const today = new Date().toISOString().slice(0, 10);
  return {
    id: data.id,
    // Dernier épisode diffusé (pour les alertes « nouvel épisode / nouvelle saison »).
    last: last && last.air_date && last.season_number > 0 ? { season: last.season_number, episode: last.episode_number, date: last.air_date } : null,
    seasons: (data.seasons || [])
      .filter(s => s.season_number > 0)
      .map(s => ({
        number: s.season_number, name: s.name, episodes: s.episode_count, year: yearOf(s.air_date), airDate: s.air_date || '',
        upcoming: !s.air_date || s.air_date > today,
        // Saison en cours : seuls les épisodes avant le prochain sont déjà sortis.
        aired: next && next.season_number === s.season_number ? Math.max(0, next.episode_number - 1) : s.episode_count
      }))
  };
}

// Nombre d'épisodes d'une saison et combien sont déjà diffusés (saison terminée ou en cours).
async function seasonInfo(key, id, season) {
  const get = client(key);
  const { data } = await get(`/tv/${encodeURIComponent(id)}/season/${encodeURIComponent(season)}`);
  const eps = data.episodes || [];
  const today = new Date().toISOString().slice(0, 10);
  return { total: eps.length, aired: eps.filter(e => e.air_date && e.air_date <= today).length };
}

const PROFILE = 'https://image.tmdb.org/t/p/w185';

// Suggestions pendant la frappe : films, séries et personnes. Repli tolérant aux fautes si rien ne sort.
// Personnes dont le nom ressemble à ce qui a été tapé : l'acteur proposé pendant la frappe doit rester proposé après « Chercher ».
// Écartés comme dans les suggestions : sans photo ni titre connu (du bruit). Si on n'a tapé qu'une partie du nom (« Dune », « Lupin »),
// seules les personnes un peu connues restent : sinon chaque recherche de titre ramènerait des inconnus qui portent ce mot.
// `first` : on a tapé (presque) le nom entier, la personne passe avant les titres ; « Chalamet », lui, reste sous les titres.
const MIN_POPULARITY = 2;
function pickPeople(results, query) {
  const full = r => ratio(fold(query), fold(r.name)) >= 0.8;
  const found = (results || [])
    .filter(r => r.profile_path && (r.known_for || []).length && similarity(query, r.name) >= 0.8 && (full(r) || (r.popularity || 0) >= MIN_POPULARITY))
    .slice(0, 6);
  return {
    items: found.map(r => ({ kind: 'person', id: r.id, name: r.name, photo: PROFILE + r.profile_path, known: (r.known_for || []).map(k => k.title || k.name).filter(Boolean).slice(0, 2).join(', ') })),
    first: found.length > 0 && full(found[0])
  };
}
async function people(key, query) {
  const { data } = await client(key)('/search/person', { query, include_adult: false });
  return pickPeople(data.results, query);
}

async function suggest(key, query) {
  const get = client(key);
  const { data } = await get('/search/multi', { query, include_adult: false });
  let out = (data.results || []).slice(0, 12).map(r => {
    if (r.media_type === 'person') {
      if (!r.profile_path || !(r.known_for || []).length) return null; // inconnus sans photo : du bruit
      return { kind: 'person', id: r.id, name: r.name, photo: r.profile_path ? PROFILE + r.profile_path : null, known: (r.known_for || []).map(k => k.title || k.name).filter(Boolean).slice(0, 2).join(', '), popularity: r.popularity };
    }
    if (r.media_type !== 'movie' && r.media_type !== 'tv') return null;
    return {
      kind: 'item', id: r.id, type: r.media_type, title: r.title || r.name,
      originalTitle: r.original_title || r.original_name || r.title || r.name,
      year: yearOf(r.release_date || r.first_air_date), poster: r.poster_path ? IMG + r.poster_path : null,
      overview: r.overview || '', popularity: r.popularity
    };
  }).filter(Boolean);
  // Une personne très peu connue ne doit pas passer devant les films : on garde l'ordre TMDB (popularité), 8 max.
  out = out.slice(0, 8);
  if (!out.length && query.length >= 4) {
    out = (await search(key, query)).slice(0, 6).map(i => ({ kind: 'item', ...i }));
  }
  return out;
}

// Distribution d'un film ou d'une série (acteurs principaux).
async function credits(key, type, id) {
  const get = client(key);
  const path = type === 'tv' ? `/tv/${encodeURIComponent(id)}/aggregate_credits` : `/movie/${encodeURIComponent(id)}/credits`;
  const { data } = await get(path);
  return (data.cast || []).slice(0, 18).map(c => ({
    id: c.id, name: c.name,
    character: type === 'tv' ? (c.roles && c.roles[0] && c.roles[0].character) || '' : c.character || '',
    photo: c.profile_path ? PROFILE + c.profile_path : null
  }));
}

// Fiche d'une personne + tous ses films et séries (jeu et réalisation), sans les plateaux télé / actualités.
async function person(key, id) {
  const get = client(key);
  const [{ data: p }, { data: c }] = await Promise.all([
    get(`/person/${encodeURIComponent(id)}`),
    get(`/person/${encodeURIComponent(id)}/combined_credits`)
  ]);
  const NOISE = new Set([10767, 10763]); // talk-show, actualités
  const map = new Map();
  const add = (r, role) => {
    if (r.media_type !== 'movie' && r.media_type !== 'tv') return;
    const genres = r.genre_ids || [];
    if (genres.some(g => NOISE.has(g))) return;
    // « Lui-même » : invité, archives, documentaire. On garde seulement en télé-réalité (là, c'est le vrai rôle).
    if (/^(self|himself|herself|lui-m|elle-m)/i.test(role || '') && !genres.includes(10764)) return;
    const k = r.media_type + r.id;
    const entry = map.get(k) || {
      id: r.id, type: r.media_type, title: r.title || r.name,
      originalTitle: r.original_title || r.original_name || r.title || r.name,
      year: yearOf(r.release_date || r.first_air_date), poster: r.poster_path ? IMG + r.poster_path : null,
      overview: r.overview || '', popularity: r.popularity || 0, roles: []
    };
    if (role && !entry.roles.includes(role)) entry.roles.push(role);
    map.set(k, entry);
  };
  (c.cast || []).forEach(r => add(r, r.character ? r.character : t('Acteur')));
  (c.crew || []).filter(r => r.job === 'Director').forEach(r => add(r, t('Réalisateur')));
  const credits = [...map.values()].sort((a, b) => (b.year || '0').localeCompare(a.year || '0') || b.popularity - a.popularity);
  return {
    id: p.id, name: p.name, department: p.known_for_department || '',
    photo: p.profile_path ? PROFILE + p.profile_path : null,
    birthday: p.birthday || '', bio: (p.biography || '').slice(0, 400),
    credits: credits.slice(0, 200)
  };
}

// Plateformes (France) : identifiant « où regarder » TMDB, identifiant de la chaîne (réseau) de la plateforme elle-même,
// et chaînes partenaires dont les épisodes y arrivent le jour même ou le lendemain (Hulu, ABC… sur Disney+).
// TMDB sait qu'une série est au catalogue d'une plateforme, mais pas si le dernier épisode y est : sans ce filtre par chaîne,
// New York Unité Spéciale (NBC) ressortirait « nouveauté » de Netflix, Prime et Disney+ à la fois parce que leurs anciennes saisons y sont.
const PLATFORMS = {
  netflix: { id: 8, net: 213, partners: [] },
  prime:   { id: 119, net: 1024, partners: [] },
  disney:  { id: 337, net: 2739, partners: [453, 2, 88, 19, 1267, 43] },       // Hulu, ABC, FX, FOX, Freeform, National Geographic
  apple:   { id: 350, net: 2552, partners: [] },
  canal:   { id: 381, net: 285, partners: [49, 3186] },                        // HBO, HBO Max
  // Paramount+ existe sous plusieurs offres en France (directe, Premium, via Amazon) : « | » = l'une ou l'autre.
  paramount: { id: '531|2303|582', net: 4330, partners: [16, 67, 47, 13, 33] } // CBS, Showtime, Comedy Central, Nickelodeon, MTV
};

const isoDay = offset => new Date(Date.now() + offset * 864e5).toISOString().slice(0, 10);

// Une « annonce » de la chaîne propre à la plateforme n'est liée à aucun pays : on écarte ce qui ne viendra jamais chez nous.
const MAX_EPISODE = 40; // au-delà : feuilleton quotidien ou émission à rallonge (épisode 231 d'une saison…)
const allowedLanguages = () => new Set(['fr', 'en', 'es', 'de', 'it', 'ko', 'ja', String(LANG).slice(0, 2).toLowerCase()]);

// Séries d'une plateforme ayant des épisodes dans la période.
//  - récentes : au catalogue en France ET venant de la chaîne de la plateforme ou d'un partenaire ;
//  - à venir : annonces de la chaîne de la plateforme (sans pays, donc filtrées par langue), plus les épisodes
//    des partenaires déjà au catalogue en France.
// TMDB ne donne pas l'épisode avec la liste : on lit chaque fiche.
async function seriesEpisodes(get, pf, when) {
  const range = when === 'new'
    ? { 'air_date.gte': isoDay(-45), 'air_date.lte': isoDay(0) }
    : { 'air_date.gte': isoDay(0), 'air_date.lte': isoDay(240) };
  // Journaux, talk-shows et feuilletons écartés : ils rempliraient la liste.
  const base = { ...range, sort_by: 'popularity.desc', without_genres: '10763,10767,10766' };
  const inFrance = { watch_region: REGION, with_watch_monetization_types: 'flatrate', with_watch_providers: pf.id };
  const queries = when === 'new'
    ? [{ scoped: true, params: { ...base, ...inFrance, with_networks: [pf.net, ...pf.partners].join('|') } }]
    : [{ scoped: false, params: { ...base, with_networks: pf.net } }]
        .concat(pf.partners.length ? [{ scoped: true, params: { ...base, ...inFrance, with_networks: pf.partners.join('|') } }] : []);
  const pages = await Promise.all(queries.flatMap(q => [1, 2].map(page =>
    get('/discover/tv', { ...q.params, page }).then(r => r.data.results.map(x => ({ ...x, scoped: q.scoped }))))));
  const seen = new Map();
  for (const r of pages.flat()) {
    if (!r.poster_path) continue;
    const prev = seen.get(r.id);
    if (!prev) seen.set(r.id, r); else if (r.scoped) prev.scoped = true;
  }
  const list = [...seen.values()].sort((a, b) => (b.popularity || 0) - (a.popularity || 0)).slice(0, 50);
  const langs = allowedLanguages();
  const out = await Promise.all(list.map(async r => {
    const d = await get(`/tv/${r.id}`).then(x => x.data).catch(() => null);
    const e = d && (when === 'new' ? d.last_episode_to_air : d.next_episode_to_air);
    if (!e || !e.air_date || !e.season_number) return null;
    if (when === 'new' ? e.air_date < isoDay(-45) : e.air_date < isoDay(0) || e.air_date > isoDay(240)) return null;
    if (e.episode_number > MAX_EPISODE) return null;
    if (!r.scoped && !langs.has(d.original_language)) return null;
    const tag = e.season_number === 1 && (e.episode_number === 1 || d.first_air_date >= isoDay(-45)) ? t('Nouvelle série')
      : e.episode_number === 1 ? t('Nouvelle saison {n}', { n: e.season_number })
      : t('S{s} · épisode {e}', { s: e.season_number, e: e.episode_number });
    return { ...r, media_type: 'tv', date: e.air_date, season: e.season_number, tag };
  }));
  return out.filter(Boolean);
}

// Sorties d'une plateforme : when = 'new' (récentes, les plus populaires d'abord)
// ou 'soon' (annoncées, par date). type = 'all' | 'movie' | 'tv'.
async function streaming(key, platform, when, type) {
  const pf = PLATFORMS[platform];
  if (!pf) throw new Error(t('Plateforme inconnue'));
  const get = client(key);
  const base = { watch_region: REGION, with_watch_monetization_types: 'flatrate', include_adult: false };
  const jobs = [];
  if (type !== 'tv') {
    jobs.push(get('/discover/movie', when === 'new'
      ? { ...base, with_watch_providers: pf.id, 'primary_release_date.gte': isoDay(-60), 'primary_release_date.lte': isoDay(0), sort_by: 'popularity.desc' }
      : { ...base, with_watch_providers: pf.id, 'primary_release_date.gte': isoDay(0), 'primary_release_date.lte': isoDay(240), sort_by: 'primary_release_date.asc' })
      .then(r => r.data.results.map(x => ({ ...x, media_type: 'movie', date: x.release_date }))));
  }
  if (type !== 'movie') jobs.push(seriesEpisodes(get, pf, when));
  const all = (await Promise.all(jobs)).flat().filter(r => r.poster_path);
  all.sort(when === 'new'
    ? (a, b) => (b.popularity || 0) - (a.popularity || 0)
    : (a, b) => String(a.date).localeCompare(String(b.date)));
  return all.slice(0, 40).map(r => ({
    id: r.id, type: r.media_type, title: r.title || r.name,
    originalTitle: r.original_title || r.original_name || r.title || r.name,
    year: yearOf(r.release_date || r.first_air_date), date: r.date || '',
    season: r.season, tag: r.tag,
    poster: IMG + r.poster_path, overview: r.overview || ''
  }));
}

// Test de la clé : appel le plus léger de l'API.
async function ping(key) { await client(key)('/configuration'); }

module.exports = { _test: { fold, lev, similarity, seriesEpisodes, PLATFORMS, pickPeople }, ping, configure, streaming, search, people, suggest, credits, person, tvDetails, seasonInfo };
