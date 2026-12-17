require('dotenv').config();
const express = require('express');
const { createAuth } = require('./auth');
const { t, getLang, setLang, setVars, SUPPORTED } = require('./i18n');
const torznab = require('./torznab');
const qbit = require('./qbittorrent');
const plexRaw = require('./plex');
const jellyfinRaw = require('./jellyfin');
const tmdb = require('./tmdb');
const { createHistory } = require('./history');
const history = createHistory();

const fs = require('fs');
const CONFIG_FILE = process.env.CONFIG_FILE || '/data/config.json';

const app = express();
// Derrière un proxy (nginx, Traefik, Caddy…), TRUST_PROXY=1 (ou une plage d'adresses) donne la vraie adresse du client.
if (process.env.TRUST_PROXY) app.set('trust proxy', /^\d+$/.test(process.env.TRUST_PROXY) ? Number(process.env.TRUST_PROXY) : process.env.TRUST_PROXY === 'true' ? true : process.env.TRUST_PROXY);
app.disable('x-powered-by');
app.use(express.json({ limit: '1mb' }));
app.use((req, res, next) => { res.setHeader('X-Content-Type-Options', 'nosniff'); res.setHeader('Referrer-Policy', 'no-referrer'); next(); });

const { createMyList } = require('./mylist');
const mylist = createMyList();
const auth = createAuth({ onGuestRemoved: id => mylist.forget(id) });
mylist.prune(auth.guestIds());
auth.routes(app);
app.use(auth.guard);

let config = {
  indexer: { name: process.env.INDEXER_NAME, url: process.env.INDEXER_URL, key: process.env.INDEXER_KEY },
  qbittorrent: {
    url: process.env.QBIT_URL,
    user: process.env.QBIT_USER,
    pass: process.env.QBIT_PASS,
    savepath: process.env.QBIT_SAVEPATH || '/downloads',
    category: process.env.QBIT_CATEGORY || 'arr'
  },
  mediaServer: process.env.MEDIA_SERVER, // 'plex' | 'jellyfin' ; vide = celui qui est renseigné
  publicUrl: process.env.PUBLIC_URL, // adresse à donner aux invités (message d'invitation)
  plex: { url: process.env.PLEX_URL, token: process.env.PLEX_TOKEN },
  jellyfin: { url: process.env.JELLYFIN_URL, key: process.env.JELLYFIN_KEY },
  tmdb: { key: process.env.TMDB_KEY, language: process.env.TMDB_LANGUAGE, region: process.env.TMDB_REGION },
  downloadSpeedMbps: parseFloat(process.env.DOWNLOAD_SPEED_MBPS) || 100,
  processingTimeSeconds: parseFloat(process.env.PROCESSING_TIME_SECONDS) || 120
};

// Fusionne en ignorant les champs vides / NaN (le formulaire ne doit pas écraser le .env par du vide).
function mergeDefined(target, patch) {
  for (const [k, v] of Object.entries(patch || {})) {
    if (k === '__proto__' || k === 'constructor' || k === 'prototype') continue;
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      target[k] = mergeDefined({ ...(target[k] || {}) }, v);
    } else if (v !== '' && v !== null && v !== undefined && !(typeof v === 'number' && Number.isNaN(v))) {
      target[k] = v;
    }
  }
  return target;
}

// Réglages saisis dans l'interface : conservés dans /data (volume) et prioritaires sur le .env.
try {
  config = mergeDefined(config, JSON.parse(fs.readFileSync(CONFIG_FILE, 'utf8')));
} catch (e) { /* premier démarrage */ }
// Serveur de médias : Plex ou Jellyfin, facultatif. Sans adresse ni identifiants, tout est simplement « pas dessus ».
const SERVER_NAMES = { plex: 'Plex', jellyfin: 'Jellyfin' };
const activeServer = () => {
  const p = !!(config.plex.url && config.plex.token), j = !!(config.jellyfin.url && config.jellyfin.key);
  if (config.mediaServer === 'jellyfin') return j ? 'jellyfin' : null;
  if (config.mediaServer === 'plex') return p ? 'plex' : null;
  return p ? 'plex' : j ? 'jellyfin' : null; // pas de choix explicite : celui qui est configuré (Plex d'abord)
};
const media = {
  presence: items => {
    const s = activeServer();
    if (!s) return Promise.resolve(items.map(() => ({ present: false })));
    return s === 'plex' ? plexRaw.presence(config.plex.url, config.plex.token, items) : jellyfinRaw.presence(config.jellyfin.url, config.jellyfin.key, items);
  },
  check: q => {
    const s = activeServer();
    if (!s) return Promise.resolve({ available: false, present: null, detail: null, haveEpisodes: [] });
    return s === 'plex' ? plexRaw.check(config.plex.url, config.plex.token, q) : jellyfinRaw.check(config.jellyfin.url, config.jellyfin.key, q);
  },
  seasons: (titles, id) => {
    const s = activeServer();
    if (!s) return Promise.resolve({ present: false, seasons: {} });
    return s === 'plex' ? plexRaw.seasonsOnPlex(config.plex.url, config.plex.token, titles, id) : jellyfinRaw.seasonsOnServer(config.jellyfin.url, config.jellyfin.key, titles, id);
  }
};
// Langue des titres et pays des plateformes : ceux saisis, sinon ceux qui vont avec la langue de l'interface.
const TMDB_BY_LANG = { fr: ['fr-FR', 'FR'], en: ['en-US', 'US'], es: ['es-ES', 'ES'] };
const applySettings = () => {
  setVars({ srv: SERVER_NAMES[activeServer()] || 'Plex' });
  const [language, region] = TMDB_BY_LANG[getLang()] || TMDB_BY_LANG.en;
  torznab.configure({ ...config.indexer, name: config.indexer.name || t('Indexeur') });
  tmdb.configure({ ...config.tmdb, language: config.tmdb.language || language, region: config.tmdb.region || region });
};
if (config.lang) setLang(config.lang);
applySettings();

// Langue des messages du serveur : suit celle choisie dans l'interface.
app.post('/api/lang', (req, res) => {
  const lang = String((req.body || {}).lang || '');
  if (!SUPPORTED.includes(lang)) return res.status(400).json({ error: 'lang' });
  if (config.lang !== lang) {
    config.lang = lang; setLang(lang); applySettings();
    try { fs.mkdirSync(require('path').dirname(CONFIG_FILE), { recursive: true }); fs.writeFileSync(CONFIG_FILE, JSON.stringify(config), { mode: 0o600 }); } catch (e) { /* non bloquant */ }
  }
  res.json({ lang });
});

// Adresse publique : http(s) seulement, sans « / » final.
const cleanUrl = v => { try { const u = new URL(String(v)); return /^https?:$/.test(u.protocol) ? (u.origin + u.pathname).replace(/\/+$/, '') : null; } catch (e) { return null; } };
app.post('/api/config', (req, res) => {
  const body = { ...(req.body || {}) };
  if (typeof body.publicUrl === 'string' && body.publicUrl.trim()) {
    body.publicUrl = cleanUrl(body.publicUrl.trim());
    if (!body.publicUrl) return res.status(400).json({ error: t('Adresse du site invalide (elle doit commencer par http:// ou https://).') });
  }
  config = mergeDefined(config, body);
  health = null;
  applySettings();
  try {
    fs.mkdirSync(require('path').dirname(CONFIG_FILE), { recursive: true });
    fs.writeFileSync(CONFIG_FILE, JSON.stringify(config), { mode: 0o600 });
  } catch (e) { return res.status(500).json({ error: t('Écriture de la configuration impossible : {msg}', { msg: e.message }) }); }
  res.json({ status: 'ok' });
});

// --- Test des connexions (⚙️ Réglages et pastilles de l'en-tête) ---
// Pour chaque service : ok = true (répond), false (erreur, avec la raison) ou null (pas renseigné).
let health = null;
async function checkConnections() {
  const one = async (configured, fn) => {
    if (!configured) return { ok: null, msg: t('Non renseigné') };
    try { return { ok: true, msg: await fn() }; } catch (e) { return { ok: false, msg: e.message }; }
  };
  const srv = activeServer();
  const [tm, ix, qb, md] = await Promise.all([
    one(!!config.tmdb.key, async () => { await tmdb.ping(config.tmdb.key); return t('Clé TMDB valide'); }),
    one(!!(config.indexer.url && config.indexer.key), async () => { await torznab.ping(config.indexer.url, config.indexer.key); return t('{site} répond.', { site: config.indexer.name || t('Indexeur') }); }),
    one(!!config.qbittorrent.url, async () => t('qBittorrent {version} connecté', { version: await qbit.ping(config.qbittorrent.url, config.qbittorrent.user, config.qbittorrent.pass) })),
    one(!!srv, async () => t('{srv} connecté : {detail}', {
      detail: srv === 'plex' ? await plexRaw.ping(config.plex.url, config.plex.token) : await jellyfinRaw.ping(config.jellyfin.url, config.jellyfin.key)
    }))
  ]);
  return { tmdb: tm, indexer: ix, qbit: qb, media: md, server: srv };
}
// Gardé 60 s : l'en-tête interroge à chaque ouverture de la page ; ?fresh=1 (bouton « Tester ») force une vraie vérification.
app.get('/api/health', async (req, res) => {
  if (!health || req.query.fresh || Date.now() - health.t > 60000) health = { t: Date.now(), v: await checkConnections() };
  res.json(health.v);
});

// Valeurs non secrètes + indicateurs « renseigné ou non » pour les secrets.
app.get('/api/config', (req, res) => {
  // Un invité ne reçoit que de quoi afficher l'interface : ni adresses, ni indicateurs de clés.
  if (req.role === 'guest') {
    const can = !!req.guest.download;
    return res.json({ guest: true, canDownload: can, server: activeServer(), mediaServer: config.mediaServer || '', lang: getLang(), indexerName: can ? config.indexer.name || '' : '' });
  }
  res.json({
    publicUrl: config.publicUrl || '',
    indexerName: config.indexer.name || '', indexerUrl: config.indexer.url || '', indexerKeySet: !!config.indexer.key,
    tmdbLanguage: config.tmdb.language || '', tmdbRegion: config.tmdb.region || '',
    qbitUrl: config.qbittorrent.url || '', qbitUser: config.qbittorrent.user || '',
    qbitPassSet: !!config.qbittorrent.pass, qbitSavepath: config.qbittorrent.savepath || '', qbitCategory: config.qbittorrent.category || 'arr',
    plexUrl: config.plex.url || '', plexTokenSet: !!config.plex.token,
    jellyfinUrl: config.jellyfin.url || '', jellyfinKeySet: !!config.jellyfin.key, mediaServer: config.mediaServer || '', server: activeServer(),
    tmdbKeySet: !!config.tmdb.key, lang: getLang(),
    speed: config.downloadSpeedMbps, processingTime: config.processingTimeSeconds
  });
});

// --- TMDB : recherche films + séries, saisons d'une série ---
app.get('/api/tmdb/search', async (req, res) => {
  if (!req.query.q) return res.status(400).json({ error: t('Recherche vide') });
  try {
    // Les acteurs proposés pendant la frappe doivent aussi l'être après « Chercher » : un échec de leur recherche n'empêche pas les titres.
    const [results, people] = await Promise.all([
      tmdb.search(config.tmdb.key, req.query.q, req.query.year),
      tmdb.people(config.tmdb.key, String(req.query.q).trim()).catch(() => ({ items: [], first: false }))
    ]);
    res.json({ results, corrected: !!results.corrected, people: people.items, peopleFirst: people.first });
  }
  catch (e) { res.status(500).json({ error: e.message }); }
});

app.get('/api/tmdb/tv/:id/season/:n', async (req, res) => {
  try { res.json(await tmdb.seasonInfo(config.tmdb.key, req.params.id, req.params.n)); }
  catch (e) { res.status(500).json({ error: e.message }); }
});

app.get('/api/tmdb/suggest', async (req, res) => {
  const q = String(req.query.q || '').trim();
  if (q.length < 2) return res.json({ suggestions: [] });
  try { res.json({ suggestions: await tmdb.suggest(config.tmdb.key, q) }); }
  catch (e) { res.status(500).json({ error: e.message }); }
});

const PLATFORM_NAMES = { netflix: 'Netflix', prime: 'Prime Video', disney: 'Disney+', apple: 'Apple TV+', canal: 'Canal+', paramount: 'Paramount+' };

app.get('/api/tmdb/streaming', async (req, res) => {
  const { platform, when, type } = req.query;
  const w = when === 'soon' ? 'soon' : 'new';
  const kind = type === 'movie' || type === 'tv' ? type : 'all';
  try {
    const one = pf => cached(`st:${pf}:${w}:${kind}:${getLang()}`, () => tmdb.streaming(config.tmdb.key, pf, w, kind), 30 * 60 * 1000);
    if (platform !== 'all') return res.json({ items: (await one(platform)).map(i => ({ ...i, platforms: [PLATFORM_NAMES[platform]] })) });
    // Toutes les plateformes : fusion sans doublon, triée par date (à venir) ou ordre d'arrivée (récent).
    const merged = new Map();
    for (const pf of Object.keys(PLATFORM_NAMES)) {
      for (const i of await one(pf)) {
        const k = i.type + i.id;
        if (merged.has(k)) merged.get(k).platforms.push(PLATFORM_NAMES[pf]);
        else merged.set(k, { ...i, platforms: [PLATFORM_NAMES[pf]] });
      }
    }
    const items = [...merged.values()];
    if (w === 'soon') items.sort((a, b) => String(a.date).localeCompare(String(b.date)));
    res.json({ items });
  } catch (e) { res.status(500).json({ error: e.message }); }
});

app.get('/api/tmdb/credits', async (req, res) => {
  const { type, id } = req.query;
  if (!id) return res.status(400).json({ error: t('id requis') });
  try { res.json({ cast: await cached(`cr:${getLang()}:${type}:${id}`, () => tmdb.credits(config.tmdb.key, type === 'tv' ? 'tv' : 'movie', id), 60 * 60 * 1000) }); }
  catch (e) { res.status(500).json({ error: e.message }); }
});

app.get('/api/tmdb/person/:id', async (req, res) => {
  try { res.json(await cached(`pe:${getLang()}:${req.params.id}`, () => tmdb.person(config.tmdb.key, req.params.id), 60 * 60 * 1000)); }
  catch (e) { res.status(500).json({ error: e.message }); }
});

// Présence sur Plex d'une longue liste (filmographie) : oui / non + lien, sans le détail des épisodes.
app.post('/api/media/presence', async (req, res) => {
  const items = Array.isArray(req.body.items) ? req.body.items.slice(0, 300) : [];
  try { res.json({ present: await media.presence(items) }); }
  catch (e) { res.status(500).json({ error: e.message }); }
});

app.get('/api/tmdb/tv/:id', async (req, res) => {
  try { res.json(await tmdb.tvDetails(config.tmdb.key, req.params.id)); }
  catch (e) { res.status(500).json({ error: e.message }); }
});

const uniq = arr => [...new Set(arr.filter(Boolean))];

// Présence sur Plex de plusieurs résultats TMDB d'un coup (badges sur les affiches).
app.post('/api/media/batch', async (req, res) => {
  const items = Array.isArray(req.body.items) ? req.body.items.slice(0, 20) : [];
  const out = await Promise.all(items.map(async it => {
    try {
      const titles = uniq([it.title, it.originalTitle]);
      if (it.type !== 'tv') {
        const r = await media.check({ titles, year: it.year, type: 'movie', tmdbId: it.id });
        return { state: r.available ? 'complete' : 'absent', ratingKey: r.ratingKey };
      }
      // Série : on compare les épisodes présents sur Plex à ceux déjà diffusés (TMDB).
      const onPlex = await media.seasons(titles, it.id);
      if (!onPlex.present) return { state: 'absent' };
      const { seasons } = await tmdb.tvDetails(config.tmdb.key, it.id);
      let have = 0, total = 0;
      for (const s of seasons) {
        if (s.upcoming) continue;
        total += s.aired;
        have += Math.min(onPlex.seasons[s.number] || 0, s.aired);
      }
      return { state: total > 0 && have >= total ? 'complete' : 'partial', have, total, ratingKey: onPlex.ratingKey };
    } catch (e) { return null; }
  }));
  res.json({ present: out });
});

// Serveur de médias actif + de quoi construire les liens « Ouvrir dans Plex / Jellyfin » (l'hôte est celui du navigateur).
app.get('/api/media/info', async (req, res) => {
  const server = activeServer();
  if (!server) return res.json({ server: null });
  try {
    const port = (() => { try { return new URL(config[server].url).port || (server === 'plex' ? '32400' : '8096'); } catch (e) { return server === 'plex' ? '32400' : '8096'; } })();
    if (server === 'jellyfin') return res.json({ server, name: 'Jellyfin', port });
    const machineId = await cached('plex:identity', () => plexRaw.identity(config.plex.url, config.plex.token), 60 * 60 * 1000);
    res.json({ server, name: 'Plex', machineId, port });
  } catch (e) { res.status(500).json({ error: e.message }); }
});

// Watchlist Plex : disponible seulement avec Plex (Jellyfin n'a pas d'équivalent).
const watchlist = require('./watchlist');
const wlItem = o => ({ type: o.type === 'tv' ? 'tv' : 'movie', tmdbId: o.tmdbId ? String(o.tmdbId) : '', title: o.title, year: o.year });
app.get('/api/watchlist', async (req, res) => {
  if (activeServer() !== 'plex') return res.json({ available: false });
  try { res.json({ available: true, ...(await watchlist.state(config.plex.token, wlItem(req.query))) }); }
  catch (e) { res.status(502).json({ error: e.message }); }
});
app.post('/api/watchlist', async (req, res) => {
  if (activeServer() !== 'plex') return res.status(400).json({ error: t('La watchlist n\'existe qu\'avec Plex.') });
  const it = wlItem(req.body || {});
  if (!it.tmdbId && !it.title) return res.status(400).json({ error: t('Titre requis') });
  try { res.json(await watchlist.set(config.plex.token, it, !!(req.body || {}).on)); }
  catch (e) { res.status(502).json({ error: e.message }); }
});

app.get('/api/media/check', async (req, res) => {
  const { title, originalTitle, year, type, season, episode, episodes, tmdbId } = req.query;
  if (!title) return res.status(400).json({ error: t('Titre requis') });
  try {
    res.json(await media.check({
      titles: uniq([title, originalTitle]), year, type: type === 'tv' ? 'tv' : 'movie', tmdbId,
      season, episode, expectedEpisodes: episodes
    }));
  } catch (e) {
    res.status(500).json({ error: e.message });
  }
});

const has = (name, re) => re.test((name || '').toLowerCase());
const RE_1080 = /1080p/;
const RE_4K = /2160p|\b4k\b|\buhd\b/;
const RE_AV1 = /\bav1\b/;
const RE_H265 = /h\.?265|hevc|x265/;
const RE_H264 = /h\.?264|\bavc\b|x264/;

function codecRank(name) {
  if (has(name, RE_AV1)) return 3;
  if (has(name, RE_H265)) return 2;
  if (has(name, RE_H264)) return 1;
  return 0;
}

function detectQuality(name) {
  if (has(name, RE_1080)) return '1080p';
  if (has(name, RE_4K)) return '4K';
  return 'SD/720p';
}

function detectCodec(name) {
  switch (codecRank(name)) {
    case 3: return 'AV1';
    case 2: return 'H265';
    case 1: return 'H264';
    default: return '?';
  }
}

function formatDuration(seconds) {
  const totalMin = Math.max(1, Math.round(seconds / 60));
  const h = Math.floor(totalMin / 60);
  const m = totalMin % 60;
  return h > 0 ? `${h}h ${m}min` : `${m}min`;
}

const pad = n => String(n).padStart(2, '0');
const { seasonBundle, seasonPlan } = require('./bundle');
const resolutionScore = name => (has(name, RE_1080) ? 2 : has(name, RE_4K) ? 1 : 0);
const estimate = bytes => (bytes / (1024 ** 3) * 8 * 1024) / config.downloadSpeedMbps + config.processingTimeSeconds;

// Une release telle qu'affichée dans l'interface.
function describe(r) {
  const totalSeconds = estimate(r.size || 0);
  return {
    id: r.id,
    title: r.name,
    sizeGB: ((r.size || 0) / (1024 ** 3)).toFixed(2),
    seeders: r.seeders || 0,
    quality: detectQuality(r.name),
    codec: detectCodec(r.name),
    lang: detectLang(r.name),
    kind: /s\d+e\d+[-_.]?(e|-)\d+/i.test(r.name) ? 'partial' : /s\d+e\d+/i.test(r.name) ? 'episode' : 'pack',
    estimatedSeconds: Math.round(totalSeconds),
    estimatedLabel: formatDuration(totalSeconds)
  };
}

// Vue d'ensemble d'une série : pour chaque saison, l'indexeur (pack complet / épisodes / rien) et Plex.
// Petit cache mémoire (5 min) : évite de réinterroger l'indexeur / Plex à chaque recherche.
const cache = new Map();
async function cached(key, fn, ttl = 5 * 60 * 1000) {
  const hit = cache.get(key);
  if (hit && Date.now() - hit.t < ttl) return hit.v;
  const v = await fn();
  cache.set(key, { t: Date.now(), v });
  if (cache.size > 500) cache.delete(cache.keys().next().value);
  return v;
}

// Ce que le bouton « Récupérer » prendrait pour cette saison.
function planFor(releases, s, plexCount, plexEpisodes) {
  if (s.upcoming || (plexCount > 0 && plexCount >= s.aired)) return null;
  const p = seasonPlan({ releases, season: s.number, aired: s.aired, total: s.episodes, onPlex: plexEpisodes || [], bestOf, score: resolutionScore });
  const items = p.releases.map(describe);
  return {
    kind: p.kind, items, missing: p.missing, upcoming: p.upcoming,
    bytes: p.releases.reduce((n, r) => n + (r.size || 0), 0)
  };
}

// Vue d'ensemble d'une série : pour chaque saison, l'indexeur (pack complet / épisodes / rien) et Plex.
// lite = sans interroger l'indexeur (invité qui ne peut pas télécharger : seule la présence sur le serveur de médias compte).
function seriesOverview(tmdbId, title, originalTitle, lite) {
  return cached(`tv:${lite ? 'lite:' : ''}${getLang()}:${tmdbId}`, async () => {
    const [details, releases, onPlex] = await Promise.all([
      tmdb.tvDetails(config.tmdb.key, tmdbId),
      lite ? [] : torznab.listSeries(config.indexer.url, config.indexer.key, tmdbId),
      media.seasons(uniq([title, originalTitle]), tmdbId).catch(() => null)
    ]);

    const packs = {}, eps = {};
    for (const r of releases) {
      const n = r.name;
      // Intégrale « S01-S05 » : compte comme pack pour chaque saison couverte.
      const span = /\bS(\d{1,2})\s?[-–_.]\s?S(\d{1,2})\b/i.exec(n);
      if (span) { for (let k = Number(span[1]); k <= Number(span[2]); k++) packs[k] = (packs[k] || 0) + 1; continue; }
      const ep = /\bS(\d{1,2})E(\d{1,3})/i.exec(n);
      if (ep) {
        if (/S\d+E\d+[-_.]?(E|-)\d+/i.test(n)) continue; // plusieurs épisodes d'un coup : ignoré pour le décompte
        const k = Number(ep[1]);
        (eps[k] = eps[k] || new Set()).add(Number(ep[2]));
        continue;
      }
      const se = /\bS(\d{1,2})(?!\d)/i.exec(n);
      if (se) packs[Number(se[1])] = (packs[Number(se[1])] || 0) + 1;
    }

    // Saisons à moitié sur Plex : il faut les numéros des épisodes présents.
    const have_ = {};
    for (const s of details.seasons) {
      const n = onPlex?.seasons?.[s.number] || 0;
      if (!lite && n > 0 && n < s.aired) {
        const p = await media.check({ titles: uniq([title, originalTitle]), type: 'tv', tmdbId, season: s.number, expectedEpisodes: s.aired }).catch(() => null);
        have_[s.number] = p?.haveEpisodes || [];
      }
    }

    const seasons = details.seasons.map(s => {
      const nPacks = packs[s.number] || 0;
      const nEps = eps[s.number] ? eps[s.number].size : 0;
      const status = nPacks > 0 ? 'complete'
        : (s.episodes > 0 && nEps >= s.aired && nEps > 0) ? 'episodes'
        : nEps > 0 ? 'partial'
        : s.upcoming ? 'upcoming' : 'none';
      const have = onPlex?.seasons?.[s.number] || 0;
      return {
        number: s.number, year: s.year, episodes: s.episodes, aired: s.aired, ongoing: s.aired < s.episodes && !s.upcoming,
        status, packs: nPacks, episodesFound: nEps,
        plexHave: have, plexComplete: have > 0 && have >= s.aired,
        plan: lite ? null : planFor(releases, s, have, have_[s.number])
      };
    });
    return { seasons, seriesOnPlex: !!onPlex?.present, lite: !!lite };
  });
}

app.get('/api/series/overview', async (req, res) => {
  const { tmdbId, title, originalTitle } = req.query;
  if (!tmdbId) return res.status(400).json({ error: t('tmdbId requis') });
  try { res.json(await seriesOverview(tmdbId, title, originalTitle, req.role === 'guest' && !req.guest.download)); }
  catch (e) { res.status(500).json({ error: e.message }); }
});

// Meilleure release selon vos règles : 1080p (sinon 4K), puis AV1 > H265 > H264, puis sources.
function bestOf(list) {
  let r = list;
  if (r.some(x => has(x.name, RE_1080))) r = r.filter(x => has(x.name, RE_1080));
  else if (r.some(x => has(x.name, RE_4K))) r = r.filter(x => has(x.name, RE_4K));
  return [...r].sort((a, b) => (codecRank(b.name) - codecRank(a.name)) || ((b.seeders || 0) - (a.seeders || 0)))[0];
}

function detectLang(name) {
  const n = (name || '').toLowerCase();
  if (/\bmulti\b/.test(n)) return 'MULTI';
  if (/vostfr/.test(n)) return 'VOSTFR';
  if (/truefrench|\bvff\b|\bvfi\b|\bvfq\b|\bfrench\b/.test(n)) return 'VF';
  return '';
}

app.get('/api/search', async (req, res) => {
  const { title, originalTitle, year, type, season, episode, tmdbId } = req.query;
  if (!title) return res.status(400).json({ error: t('Titre requis') });
  const isTv = type === 'tv';
  try {
    const opts = { type: isTv ? 'tv' : 'movie', season, episode, tmdbId };
    let releases = [];
    // 1) Recherche exacte par identifiant TMDB (la plupart des indexeurs le gèrent) : uniquement le bon film / la bonne série.
    if (tmdbId) {
      releases = (await torznab.searchReleases(config.indexer.url, config.indexer.key, title, opts)).filter(r => !r.tmdbid || r.tmdbid === String(tmdbId));
    }
    // 2) Repli par texte (titre français + titre original), en écartant les résultats d'un autre TMDB.
    if (!releases.length) {
      const queries = uniq([title, originalTitle]).map(t => (isTv ? t : `${t}${year ? ' ' + year : ''}`.trim()));
      const batches = await Promise.all(queries.map(q =>
        torznab.searchReleases(config.indexer.url, config.indexer.key, q, { ...opts, tmdbId: undefined })));
      const seen = new Set();
      releases = batches.flat().filter(r => !seen.has(r.id) && seen.add(r.id))
        .filter(r => !tmdbId || !r.tmdbid || r.tmdbid === String(tmdbId));
    }

    if (isTv && season) {
      const se = new RegExp(`s${pad(season)}(?!\\d)`, 'i');
      releases = releases.filter(r => se.test(r.name));
      if (episode) {
        const ep = new RegExp(`s${pad(season)}e${pad(episode)}(?!\\d)`, 'i');
        releases = releases.filter(r => ep.test(r.name));
      }
    }

    // Résumé de la saison (avant filtre de résolution) : packs, épisodes isolés, épisodes diffusés.
    let summary = null;
    if (isTv && season && !episode) {
      const isRange = n => /s\d+e\d+[-_.]?(e|-)\d+/i.test(n);
      const epNum = n => { const m = /s\d+e(\d+)/i.exec(n); return m ? Number(m[1]) : null; };
      const packs = releases.filter(r => !/s\d+e\d+/i.test(r.name));
      const eps = [...new Set(releases.filter(r => /s\d+e\d+/i.test(r.name) && !isRange(r.name)).map(r => epNum(r.name)))].sort((a, b) => a - b);
      let info = null;
      if (tmdbId) { try { info = await tmdb.seasonInfo(config.tmdb.key, tmdbId, season); } catch (e) { /* facultatif */ } }
      summary = { packs: packs.length, episodes: eps, total: info?.total || 0, aired: info?.aired || 0 };
    }

    const seasonReleases = releases; // toute la saison, avant les filtres Plex et résolution

    // Saison partiellement sur Plex : on écarte les épisodes déjà présents (par NUMÉRO, pas par nombre).
    if (isTv && season && !episode) {
      let have = [];
      try {
        const p = await media.check({
          titles: uniq([title, originalTitle]), type: 'tv', tmdbId, season, expectedEpisodes: summary?.aired || summary?.total
        });
        have = p.haveEpisodes || [];
      } catch (e) { /* Plex facultatif ici */ }
      if (have.length) {
        const covered = n => {
          const range = /s\d+e(\d+)[-_.]?(?:e|-)(\d+)/i.exec(n);
          if (range) { for (let k = Number(range[1]); k <= Number(range[2]); k++) if (!have.includes(k)) return false; return true; }
          const one = /s\d+e(\d+)/i.exec(n);
          return !!one && have.includes(Number(one[1]));
        };
        const before = releases.length;
        releases = releases.filter(r => !covered(r.name));
        if (summary) { summary.onPlex = have; summary.hidden = before - releases.length; }
      }
    }

    // Résolution : 1080p en priorité absolue ; sinon, seulement les 4K ; sinon tout ce qui reste.
    if (releases.some(r => has(r.name, RE_1080))) {
      releases = releases.filter(r => has(r.name, RE_1080));
    } else if (releases.some(r => has(r.name, RE_4K))) {
      releases = releases.filter(r => has(r.name, RE_4K));
    }

    const isPack = r => isTv && season && !episode && !/s\d+e\d+/i.test(r.name);

    // Saison demandée : les packs complets d'abord. Puis AV1 > H265 > H264, puis sources actives.
    releases.sort((a, b) => {
      const p = Number(isPack(b)) - Number(isPack(a));
      if (p !== 0) return p;
      const c = codecRank(b.name) - codecRank(a.name);
      if (c !== 0) return c;
      return (b.seeders || 0) - (a.seeders || 0);
    });

    const results = releases.slice(0, isTv ? 60 : 15).map(r => (isTv ? describe(r) : { ...describe(r), kind: 'film' }));

    // Aucun pack pour la saison : on propose tous les épisodes en un clic.
    let bundle = null;
    if (isTv && season && !episode && !releases.some(isPack)) {
      const b = seasonBundle({ releases: seasonReleases, aired: summary?.aired, total: summary?.total, onPlex: summary?.onPlex, bestOf });
      if (b.items.length && b.wanted.length > 1) {
        const bytes = b.items.reduce((n, x) => n + (x.r.size || 0), 0);
        bundle = {
          items: b.items.map(x => ({ ...describe(x.r), episodes: x.eps })),
          episodes: b.wanted.length - b.missing.length,
          missing: b.missing,
          upcoming: b.upcoming,
          sizeGB: (bytes / (1024 ** 3)).toFixed(2),
          estimatedLabel: formatDuration(estimate(bytes))
        };
      }
    }

    res.json({ releases: results, summary, bundle });
  } catch (e) {
    res.status(500).json({ error: e.message });
  }
});

app.post('/api/download', async (req, res) => {
  const { releaseId } = req.body;
  if (!releaseId) return res.status(400).json({ error: t('releaseId requis') });
  try {
    const buffer = await torznab.getReleaseFile(config.indexer.url, config.indexer.key, releaseId);
    const ok = await qbit.addItem(
      config.qbittorrent.url, config.qbittorrent.user, config.qbittorrent.pass,
      buffer, `release-${releaseId}.torrent`, config.qbittorrent.savepath, config.qbittorrent.category
    );
    if (!ok) throw new Error(t('qBittorrent a refusé le fichier'));
    history.add({ ...torznab.releaseInfo(releaseId), source: req.role === 'guest' ? 'invité' : 'manuel', by: req.guest ? req.guest.name : undefined, status: ok === 'duplicate' ? 'duplicate' : 'added' });
    res.json({ ok: true, duplicate: ok === 'duplicate' });
  } catch (e) {
    res.status(500).json({ error: e.message });
  }
});

// --- Liste de suivi : téléchargement automatique des titres cochés dans le calendrier ---
const { createWatcher } = require('./watch');
const watcher = createWatcher({ getConfig: () => config, indexer: torznab, history, media, qbit, tmdb, bestOf, has, RE_1080, RE_4K });
watcher.start();
// Alertes de l'accueil : nouveautés parmi les titres suivis.
const { createAlerts } = require('./alerts');
const alerts = createAlerts({ watcher, tmdb, media, getConfig: () => config });
app.get('/api/alerts', async (req, res) => {
  try { res.json({ items: await alerts.list() }); } catch (e) { res.status(500).json({ error: e.message }); }
});
app.post('/api/alerts/dismiss', async (req, res) => {
  const { key, all } = req.body || {};
  if (all) await alerts.dismissAll();
  else if (typeof key === 'string' && key) alerts.dismiss(key);
  else return res.status(400).json({ error: 'key' });
  try { res.json({ items: await alerts.list() }); } catch (e) { res.status(500).json({ error: e.message }); }
});

// --- Demandes des invités (voir requests.js) ---
const { createRequests } = require('./requests');
const requests = createRequests();
const TMDB_IMG = /^https:\/\/image\.tmdb\.org\/[\w./-]{1,200}$/;
app.post('/api/requests', (req, res) => {
  if (!req.guest) return res.status(400).json({ error: t('Seuls les invités font des demandes.') });
  const b = req.body || {};
  const type = b.type === 'tv' ? 'tv' : b.type === 'movie' ? 'movie' : null;
  const tmdbId = /^\d{1,10}$/.test(String(b.id)) ? String(b.id) : null;
  const title = String(b.title || '').trim().slice(0, 200);
  if (!type || !tmdbId || !title) return res.status(400).json({ error: t('id, type et title requis') });
  const r = requests.add({
    type, tmdbId, title, year: /^\d{4}$/.test(String(b.year)) ? String(b.year) : '',
    poster: TMDB_IMG.test(String(b.poster || '')) ? b.poster : '', note: String(b.note || '').trim().slice(0, 200)
  }, req.guest);
  if (r.full) return res.status(429).json({ error: t('Trop de demandes en attente ({n} maximum).', { n: requests.MAX_PENDING }) });
  res.json({ ok: true, duplicate: r.duplicate });
});
app.get('/api/requests/mine', (req, res) => res.json({ items: req.guest ? requests.mine(req.guest.id) : [] }));
// « Ma liste » : un invité garde des titres pour plus tard (le propriétaire a la watchlist Plex). Chacun ne voit que la sienne.
app.get('/api/mylist', (req, res) => res.json({ items: req.guest ? mylist.list(req.guest.id) : [] }));
app.post('/api/mylist', (req, res) => {
  if (!req.guest) return res.status(400).json({ error: t('Seuls les invités ont une liste.') });
  const b = req.body || {};
  const type = b.type === 'tv' ? 'tv' : b.type === 'movie' ? 'movie' : null;
  const tmdbId = /^\d{1,10}$/.test(String(b.id)) ? String(b.id) : null;
  const title = String(b.title || '').trim().slice(0, 200);
  if (!type || !tmdbId || !title) return res.status(400).json({ error: t('id, type et title requis') });
  const r = mylist.add(req.guest.id, {
    type, tmdbId, title, year: /^\d{4}$/.test(String(b.year)) ? String(b.year) : '',
    poster: TMDB_IMG.test(String(b.poster || '')) ? b.poster : ''
  });
  if (r.full) return res.status(429).json({ error: t('Votre liste est pleine ({n} titres maximum).', { n: mylist.MAX }) });
  res.json({ ok: true, duplicate: !!r.duplicate });
});
app.delete('/api/mylist/:type/:id', (req, res) => {
  if (!req.guest) return res.status(400).json({ error: t('Seuls les invités ont une liste.') });
  res.json({ ok: true, removed: mylist.remove(req.guest.id, req.params.type, req.params.id) });
});
app.get('/api/requests', (req, res) => res.json({ items: requests.list() }));
app.post('/api/requests/:id', (req, res) => {
  const r = requests.setStatus(req.params.id, (req.body || {}).status);
  if (!r) return res.status(404).json({ error: t('Introuvable') });
  res.json({ items: requests.list() });
});
app.delete('/api/requests/:id', (req, res) => {
  if (!requests.remove(req.params.id)) return res.status(404).json({ error: t('Introuvable') });
  res.json({ items: requests.list() });
});

app.get('/api/history', (req, res) => res.json({ items: history.list() }));

app.get('/api/watch', (req, res) => res.json(watcher.list()));
app.post('/api/watch', async (req, res) => {
  const it = req.body || {};
  if (!it.id || !['movie', 'tv'].includes(it.type) || !it.title) return res.status(400).json({ error: t('id, type et title requis') });
  try { await watcher.add(it); alerts.invalidate(); res.json(watcher.list()); } catch (e) { res.status(500).json({ error: e.message }); }
});
app.delete('/api/watch/:key', (req, res) => { watcher.remove(req.params.key); alerts.invalidate(); res.json(watcher.list()); });
app.post('/api/watch/prefs', (req, res) => { watcher.setPrefs(req.body); res.json(watcher.list()); });
app.post('/api/watch/enabled', (req, res) => { watcher.setEnabled(req.body.enabled); res.json(watcher.list()); });
app.post('/api/watch/run', async (req, res) => {
  try { await watcher.runOnce(true); res.json(watcher.list()); } catch (e) { res.status(500).json({ error: e.message }); }
});

app.get('/api/qbit/status', async (req, res) => {
  try {
    const items = await qbit.getActiveItems(
      config.qbittorrent.url, config.qbittorrent.user, config.qbittorrent.pass, config.qbittorrent.category
    );
    res.json({ torrents: items });
  } catch (e) {
    res.status(500).json({ error: e.message });
  }
});

// Interface web : servie par ce même programme (une seule image, un seul port).
app.use('/api', (req, res) => res.status(404).json({ error: t('Introuvable') }));
const STATIC_DIR = process.env.STATIC_DIR || require('path').join(__dirname, 'public');
if (fs.existsSync(STATIC_DIR)) {
  const path = require('path');
  app.use(express.static(STATIC_DIR, { setHeaders: (res, p) => { if (p.endsWith('index.html')) res.setHeader('Cache-Control', 'no-cache'); } }));
  app.get('*', (req, res) => res.sendFile(path.join(STATIC_DIR, 'index.html')));
}

const PORT = process.env.PORT || 3085;
if (require.main === module) {
  app.listen(PORT, () => {
    console.log(t('Démarré sur le port {port}', { port: PORT }));
    if (auth.disabled) console.log(t('⚠️  AUTH=off : l\'interface n\'est protégée par aucun mot de passe.'));
    else if (!auth.isSetUp()) console.log(t('🔐 Premier lancement : ouvrez l\'interface pour choisir votre mot de passe. Depuis un autre réseau que le vôtre (Internet, proxy), saisissez ce code d\'installation : {code}', { code: auth.setupCode }));
  });
}
module.exports = app;
