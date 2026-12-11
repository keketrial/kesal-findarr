const test = require('node:test');
const assert = require('node:assert');
const http = require('http');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { setVars } = require('../i18n');
const plex = require('../plex');
const jellyfin = require('../jellyfin');

// Faux serveurs de médias : mêmes films et séries, vus par l'API de Plex et par celle de Jellyfin.
const listen = handler => new Promise(r => { const s = http.createServer(handler).listen(0, () => r(s)); });
const url = s => `http://127.0.0.1:${s.address().port}`;
const json = (res, body) => { res.setHeader('content-type', 'application/json'); res.end(JSON.stringify(body)); };

const fakeJellyfin = (seen = {}) => listen((req, res) => {
  const u = new URL(req.url, 'http://x');
  seen.auth = req.headers.authorization;
  if (req.headers.authorization !== 'MediaBrowser Token="KEY"') { res.statusCode = 401; return res.end(); }
  if (u.pathname === '/Items') {
    return json(res, { Items: u.searchParams.get('IncludeItemTypes') === 'Series'
      ? [{ Id: 's1', Name: 'Severance', OriginalTitle: 'Severance', ProductionYear: 2022, ProviderIds: { Tmdb: '95396' } }, { Id: 's2', Name: 'Sans identifiant', ProviderIds: {} }]
      : [{ Id: 'm1', Name: 'Dune', OriginalTitle: 'Dune', ProductionYear: 2021, ProviderIds: { Tmdb: '438631' } }] });
  }
  if (u.pathname === '/Shows/s1/Episodes') {
    return json(res, { Items: [
      { ParentIndexNumber: 1, IndexNumber: 1 }, { ParentIndexNumber: 1, IndexNumber: 2, IndexNumberEnd: 3 }, // fichier double E2-E3
      { ParentIndexNumber: 1, IndexNumber: 9, LocationType: 'Virtual' },                                       // épisode « manquant » affiché
      { ParentIndexNumber: 2, IndexNumber: 1 }, { ParentIndexNumber: 0, IndexNumber: 1 }                       // saison 2 partielle, spécial
    ] });
  }
  res.statusCode = 404; res.end();
});

const fakePlex = () => listen((req, res) => {
  const u = new URL(req.url, 'http://x');
  if (req.headers['x-plex-token'] !== 'TOK') { res.statusCode = 401; return res.end(); }
  const MC = m => json(res, { MediaContainer: m });
  if (u.pathname === '/library/sections') return MC({ Directory: [{ key: '1', type: 'movie' }, { key: '2', type: 'show' }] });
  if (u.pathname === '/library/sections/1/all') return MC({ Metadata: [{ ratingKey: '10', title: 'Dune', originalTitle: 'Dune', year: 2021, Guid: [{ id: 'tmdb://438631' }] }] });
  if (u.pathname === '/library/sections/2/all') return MC({ Metadata: [{ ratingKey: '20', title: 'Severance', year: 2022, Guid: [{ id: 'tmdb://95396' }] }] });
  if (u.pathname === '/library/metadata/20/children') return MC({ Metadata: [{ index: 1, ratingKey: '21', leafCount: 3 }, { index: 2, ratingKey: '22', leafCount: 1 }] });
  if (u.pathname === '/library/metadata/21/children') return MC({ Metadata: [{ index: 1 }, { index: 2 }, { index: 3 }] });
  if (u.pathname === '/library/metadata/22/children') return MC({ Metadata: [{ index: 1 }] });
  res.statusCode = 404; res.end();
});

// Les deux serveurs doivent répondre exactement pareil : on déroule les mêmes vérifications sur chacun.
for (const [name, start, mod, secret, seasonsFn] of [
  ['Plex', fakePlex, plex, 'TOK', 'seasonsOnPlex'],
  ['Jellyfin', fakeJellyfin, jellyfin, 'KEY', 'seasonsOnServer']
]) {
  test(`${name} : films, séries, saisons et épisodes`, async () => {
    setVars({ srv: name });
    const srv = await start();
    const base = url(srv);
    try {
      // Présence d'une liste : par identifiant TMDB, et un homonyme d'une autre année n'est pas pris pour le film
      const p = await mod.presence(base, secret, [
        { id: 438631, type: 'movie', title: 'Dune', year: 2021 },
        { id: 1, type: 'movie', title: 'Dune', year: 1984 },
        { id: 95396, type: 'tv', title: 'Severance' },
        { id: 7, type: 'tv', title: 'Inconnue' }
      ]);
      assert.deepStrictEqual(p.map(x => x.present), [true, false, true, false]);
      assert.ok(p[0].ratingKey && p[2].ratingKey);

      // Film
      const movie = await mod.check(base, secret, { type: 'movie', tmdbId: 438631, titles: ['Dune'], year: 2021 });
      assert.strictEqual(movie.available, true);
      assert.strictEqual(movie.detail, `Film présent sur ${name}`.replace('Film présent sur', 'Film présent sur'));
      const none = await mod.check(base, secret, { type: 'movie', tmdbId: 5, titles: ['Rien'], year: 2000 });
      assert.deepStrictEqual([none.available, none.present, none.detail], [false, false, `Pas sur ${name}`]);

      // Série : saison complète, saison partielle, épisode précis, saison absente
      const tv = { type: 'tv', tmdbId: 95396, titles: ['Severance'] };
      const full = await mod.check(base, secret, { ...tv, season: 1, expectedEpisodes: 3 });
      assert.strictEqual(full.available, true);
      assert.deepStrictEqual(full.haveEpisodes, [1, 2, 3]);
      const part = await mod.check(base, secret, { ...tv, season: 2, expectedEpisodes: 4 });
      assert.strictEqual(part.available, false);
      assert.deepStrictEqual(part.missingEpisodes, [2, 3, 4]);
      assert.match(part.detail, new RegExp(`1/4 sur ${name}`));
      assert.strictEqual((await mod.check(base, secret, { ...tv, season: 2, episode: 1 })).available, true);
      assert.strictEqual((await mod.check(base, secret, { ...tv, season: 2, episode: 3 })).available, false);
      const absent = await mod.check(base, secret, { ...tv, season: 5, expectedEpisodes: 8 });
      assert.strictEqual(absent.available, false);
      assert.match(absent.detail, /pas la saison 5/);

      // Nombre d'épisodes par saison (le spécial S00 est ignoré, l'épisode « manquant » aussi)
      const seasons = await mod[seasonsFn](base, secret, ['Severance'], 95396);
      assert.strictEqual(seasons.present, true);
      assert.deepStrictEqual(seasons.seasons, { 1: 3, 2: 1 });
      assert.strictEqual((await mod[seasonsFn](base, secret, ['Inconnue'], 7)).present, false);
    } finally { srv.close(); }
  });
}

test('Jellyfin : en-tête d\'authentification compatible Jellyfin 12, mauvaise clé = erreur claire', async () => {
  setVars({ srv: 'Jellyfin' });
  const seen = {};
  const srv = await fakeJellyfin(seen);
  try {
    await jellyfin.presence(url(srv) + '/', 'KEY', [{ id: 1, type: 'movie', title: 'X' }]); // barre finale tolérée
    assert.strictEqual(seen.auth, 'MediaBrowser Token="KEY"');
    await assert.rejects(jellyfin.check(url(srv), 'MAUVAISE', { type: 'tv', titles: ['X'] }), /Erreur Jellyfin/);
  } finally { srv.close(); }
});

// Bout en bout : l'appli choisit le serveur renseigné, et ses messages portent son nom.
test('serveur : Jellyfin renseigné → utilisé, nom dans les messages, lien et infos', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'jf-'));
  const jf = await fakeJellyfin();
  for (const k of ['INDEXER_URL', 'INDEXER_KEY', 'PLEX_URL', 'PLEX_TOKEN', 'QBIT_URL', 'TMDB_KEY', 'MEDIA_SERVER']) delete process.env[k];
  Object.assign(process.env, {
    AUTH: 'off', CONFIG_FILE: path.join(dir, 'config.json'), AUTH_FILE: path.join(dir, 'auth.json'), WATCH_FILE: path.join(dir, 'watch.json'),
    HISTORY_FILE: path.join(dir, 'history.json'), STATIC_DIR: path.join(dir, 'none'), JELLYFIN_URL: url(jf), JELLYFIN_KEY: 'KEY'
  });
  const app = require('../server');
  const server = await new Promise(r => { const s = app.listen(0, () => r(s)); });
  const base = `http://127.0.0.1:${server.address().port}`;
  const get = async p => (await fetch(base + p)).json();
  const post = (p, body) => fetch(base + p, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  try {
    const cfg = await get('/api/config');
    assert.strictEqual(cfg.server, 'jellyfin');
    assert.strictEqual(cfg.jellyfinKeySet, true);
    assert.ok(!JSON.stringify(cfg).includes('KEY"') && !('jellyfinKey' in cfg), 'la clé ne ressort jamais');
    const info = await get('/api/media/info');
    assert.deepStrictEqual([info.server, info.port], ['jellyfin', String(jf.address().port)]);
    const ok = await get('/api/media/check?tmdbId=438631&title=Dune&year=2021&type=movie');
    assert.strictEqual(ok.available, true);
    assert.match(ok.detail, /Jellyfin/);
    const batch = await (await post('/api/media/presence', { items: [{ id: 438631, type: 'movie', title: 'Dune', year: 2021 }] })).json();
    assert.strictEqual(batch.present[0].present, true);

    // Choix explicite de Plex alors qu'il n'est pas renseigné : rien n'est actif, pas d'erreur
    await post('/api/config', { mediaServer: 'plex' });
    assert.strictEqual((await get('/api/config')).server, null);
    assert.strictEqual((await get('/api/media/info')).server, null);
    const off = await get('/api/media/check?tmdbId=438631&title=Dune&type=movie');
    assert.strictEqual(off.available, false);
    assert.ok(!off.error);
    await post('/api/config', { mediaServer: 'jellyfin' });
    assert.strictEqual((await get('/api/config')).server, 'jellyfin');
  } finally { server.close(); jf.close(); }
});
