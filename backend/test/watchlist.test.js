const test = require('node:test');
const assert = require('node:assert');
const http = require('http');
const fs = require('fs');
const os = require('os');
const path = require('path');

const listen = handler => new Promise(r => { const s = http.createServer(handler).listen(0, () => r(s)); });
const url = s => `http://127.0.0.1:${s.address().port}`;
const json = (res, body, code = 200) => { res.statusCode = code; res.setHeader('content-type', 'application/json'); res.end(JSON.stringify(body)); };

// Faux plex.tv : le catalogue (metadata) et les actions de la watchlist (discover).
test('watchlist Plex : retrouver le titre, savoir s\'il y est, ajouter et retirer', async () => {
  const mine = new Set(['KEYDUNE2']);       // clés déjà dans la watchlist
  const seen = [];
  const auth = (req, res) => { if (req.headers['x-plex-token'] !== 'TOK') { json(res, {}, 401); return false; } return true; };
  const metadata = await listen((req, res) => {
    const u = new URL(req.url, 'http://x');
    if (!auth(req, res)) return;
    if (u.pathname !== '/library/metadata/matches') return json(res, {}, 404);
    const guid = u.searchParams.get('guid'), title = u.searchParams.get('title'), kind = u.searchParams.get('type');
    const mc = m => json(res, { MediaContainer: { Metadata: m } });
    if (guid === 'tmdb://693134' && kind === '1') return mc([{ title: 'Dune: Part Two', guid: 'plex://movie/KEYDUNE2' }]);
    if (guid === 'tmdb://95396' && kind === '2') return mc([{ title: 'Severance', guid: 'plex://show/KEYSEV' }]);
    if (title === 'Sans identifiant' && kind === '1') return mc([{ title: 'Sans identifiant', year: 2020, guid: 'plex://movie/KEYSANS', Guid: [] }]);
    mc([]);
  });
  const discover = await listen((req, res) => {
    const u = new URL(req.url, 'http://x');
    if (!auth(req, res)) return;
    const m = /^\/library\/metadata\/(\w+)\/userState$/.exec(u.pathname);
    if (m && req.method === 'GET') return json(res, { MediaContainer: { UserState: [mine.has(m[1]) ? { ratingKey: m[1], watchlistedAt: 1762200291 } : { ratingKey: m[1] }] } });
    const a = /^\/actions\/(add|remove)(?:To|From)Watchlist$/.exec(u.pathname);
    if (a && req.method === 'PUT') { seen.push(a[1] + ':' + u.searchParams.get('ratingKey')); a[1] === 'add' ? mine.add(u.searchParams.get('ratingKey')) : mine.delete(u.searchParams.get('ratingKey')); return json(res, {}); }
    json(res, {}, 404);
  });
  process.env.PLEX_METADATA_URL = url(metadata); process.env.PLEX_DISCOVER_URL = url(discover);
  const wl = require('../watchlist');
  try {
    // par identifiant TMDB (film et série) ; déjà dans la liste / pas encore
    assert.deepStrictEqual(await wl.state('TOK', { type: 'movie', tmdbId: '693134', title: 'Dune : Deuxième partie', year: '2024' }), { found: true, inList: true });
    assert.deepStrictEqual(await wl.state('TOK', { type: 'tv', tmdbId: '95396', title: 'Severance' }), { found: true, inList: false });
    // repli par titre et année quand l'identifiant TMDB est inconnu de Plex
    assert.deepStrictEqual(await wl.state('TOK', { type: 'movie', tmdbId: '', title: 'Sans identifiant', year: '2021' }), { found: true, inList: false });
    // titre que Plex ne connaît pas
    assert.deepStrictEqual(await wl.state('TOK', { type: 'movie', tmdbId: '1', title: 'Inconnu total', year: '2000' }), { found: false, inList: false });
    await assert.rejects(wl.set('TOK', { type: 'movie', tmdbId: '1', title: 'Inconnu total' }, true), /introuvable/);
    // ajouter puis retirer
    assert.deepStrictEqual(await wl.set('TOK', { type: 'tv', tmdbId: '95396', title: 'Severance' }, true), { found: true, inList: true });
    assert.strictEqual((await wl.state('TOK', { type: 'tv', tmdbId: '95396', title: 'Severance' })).inList, true);
    await wl.set('TOK', { type: 'tv', tmdbId: '95396', title: 'Severance' }, false);
    assert.strictEqual((await wl.state('TOK', { type: 'tv', tmdbId: '95396', title: 'Severance' })).inList, false);
    assert.deepStrictEqual(seen, ['add:KEYSEV', 'remove:KEYSEV']);
    // mauvais token : message clair
    await assert.rejects(wl.state('MAUVAIS', { type: 'tv', tmdbId: '95396', title: 'Severance' }), /votre compte Plex/);
  } finally { metadata.close(); discover.close(); }
});

test('routes /api/watchlist : Plex seulement', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'wl-'));
  for (const k of ['PLEX_URL', 'PLEX_TOKEN', 'JELLYFIN_URL', 'JELLYFIN_KEY', 'MEDIA_SERVER']) delete process.env[k];
  Object.assign(process.env, {
    AUTH: 'off', APP_LANG: 'fr', CONFIG_FILE: path.join(dir, 'config.json'), AUTH_FILE: path.join(dir, 'auth.json'),
    WATCH_FILE: path.join(dir, 'watch.json'), HISTORY_FILE: path.join(dir, 'history.json'), STATIC_DIR: path.join(dir, 'none')
  });
  const app = require('../server');
  const server = await new Promise(r => { const s = app.listen(0, () => r(s)); });
  const base = `http://127.0.0.1:${server.address().port}`;
  const post = (p, body) => fetch(base + p, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  try {
    // sans Plex : pas de watchlist, sans erreur
    assert.deepStrictEqual(await (await fetch(base + '/api/watchlist?type=movie&tmdbId=1&title=X')).json(), { available: false });
    assert.strictEqual((await post('/api/watchlist', { type: 'movie', tmdbId: 1, title: 'X', on: true })).status, 400);
    // avec Jellyfin : pareil
    await post('/api/config', { mediaServer: 'jellyfin', jellyfin: { url: 'http://127.0.0.1:1', key: 'k' } });
    assert.deepStrictEqual(await (await fetch(base + '/api/watchlist?type=movie&tmdbId=1&title=X')).json(), { available: false });
  } finally { server.close(); setTimeout(() => process.exit(0), 100).unref(); }
});
