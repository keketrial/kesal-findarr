const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');

// Un suivi complet avec des services simulés : rien ne sort du processus.
function setup({ aired = 0, upcoming = true } = {}) {
  process.env.WATCH_FILE = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'watch-')), 'watch.json');
  delete require.cache[require.resolve('../watch')];
  const { createWatcher } = require('../watch');
  const calls = [], taken = [];
  const world = { movie: [], series: [], feed: [], aired, upcoming, onPlex: [] };
  const w = createWatcher({
    getConfig: () => ({ indexer: { name: 'Test' }, plex: {}, qbittorrent: {}, tmdb: {} }),
    indexer: {
      latest: async () => { calls.push('flux'); const items = world.feed; world.feed = []; return { items, complete: true }; },
      searchReleases: async () => { calls.push('film'); return world.movie; },
      listSeries: async () => { calls.push('série'); return world.series; },
      getReleaseFile: async (u, k, id) => id
    },
    media: { presence: async () => [{ present: false }], check: async () => ({ haveEpisodes: world.onPlex }) },
    qbit: { addItem: async (a, b, c, buf) => { taken.push(buf); return 'added'; } },
    tmdb: { tvDetails: async () => ({ seasons: [{ number: 1, aired: world.aired, episodes: 8, upcoming: world.upcoming }] }) },
    bestOf: l => l[0], has: (n, re) => re.test(n.toLowerCase()), RE_1080: /1080p/, RE_4K: /2160p/
  });
  const pass = async force => { calls.length = 0; taken.length = 0; await w.runOnce(force); return { calls: [...calls], taken: [...taken] }; };
  return { w, world, pass };
}
const R = name => ({ id: name, name });

test('liste vide : aucune demande', async () => {
  const { pass } = setup();
  assert.deepStrictEqual((await pass()).calls, []);
});

test('film : rien tant que la version voulue n\'existe pas, puis téléchargé quand le flux la signale', async () => {
  const { w, world, pass } = setup();
  await w.add({ id: 1, type: 'movie', title: 'Film', date: '2020-01-01' });
  world.movie = [R('F.MULTi.VFF.1080p.AV1'), R('F.MULTi.VFQ.1080p.x265'), R('F.FRENCH.1080p.H265')];
  assert.deepStrictEqual((await pass()).taken, []);          // aucune ne correspond à MULTI VFF H265
  assert.match(w.list().items[0].note, /pas encore en MULTI VFF H265/);
  assert.deepStrictEqual((await pass()).calls, ['flux']);   // ensuite : seulement le flux
  world.movie.push(R('F.MULTi.VF2.1080p.HEVC'));
  world.feed = [{ type: 'movie', tmdbid: '1', date: Date.now() }];
  const r = await pass();
  assert.deepStrictEqual(r.taken, ['F.MULTi.VF2.1080p.HEVC']);
  assert.ok(w.list().items[0].done);
});

test('film pas encore sorti : pris dès qu\'il apparaît dans le flux', async () => {
  const { w, world, pass } = setup();
  await w.add({ id: 1, type: 'movie', title: 'Film', date: '2999-01-01' });
  world.movie = [];
  await pass();                                              // première recherche, rien
  world.movie = [R('F.MULTi.VFF.1080p.H265')];
  assert.deepStrictEqual((await pass()).taken, []);          // pas de signal : on ne cherche pas
  world.feed = [{ type: 'movie', tmdbid: '1', date: Date.now() }];
  assert.deepStrictEqual((await pass()).taken, ['F.MULTi.VFF.1080p.H265']);
});

test('les versions CAM / TS sont ignorées', async () => {
  const { w, world, pass } = setup();
  await w.add({ id: 1, type: 'movie', title: 'Film', date: '2020-01-01' });
  world.movie = [R('F.MULTi.VFF.CAM.1080p.H265')];
  assert.deepStrictEqual((await pass()).taken, []);
});

test('série : un épisode diffusé et disponible est pris, pas deux fois', async () => {
  const { w, world, pass } = setup({ aired: 2, upcoming: false });
  await w.add({ id: 2, type: 'tv', title: 'Serie', season: 1 });
  world.series = [R('S.S01E01.MULTi.VFF.1080p.H265'), R('S.S01E02.VOSTFR.1080p.H265')];
  const r = await pass();
  assert.deepStrictEqual(r.taken, ['S.S01E01.MULTi.VFF.1080p.H265']);
  assert.deepStrictEqual((await pass(true)).taken, []);      // même en forçant : déjà pris
});

test('série : les épisodes déjà sur Plex ne sont pas repris', async () => {
  const { w, world, pass } = setup({ aired: 2, upcoming: false });
  world.onPlex = [1];
  await w.add({ id: 2, type: 'tv', title: 'Serie', season: 1 });
  world.series = [R('S.S01E01.MULTi.VFF.1080p.H265'), R('S.S01E02.MULTi.VFF.1080p.H265')];
  assert.deepStrictEqual((await pass()).taken, ['S.S01E02.MULTi.VFF.1080p.H265']);
});

test('série : un épisode présent chez l\'indexeur avant l\'annonce de TMDB est pris sur signal du flux', async () => {
  const { w, world, pass } = setup({ aired: 0, upcoming: true });
  await w.add({ id: 2, type: 'tv', title: 'Serie', season: 1 });
  await pass();
  world.series = [R('S.S01E01.MULTi.VFF.1080p.H265')];
  assert.deepStrictEqual((await pass()).taken, []);
  world.feed = [{ type: 'tv', tmdbid: '2', date: Date.now() }];
  assert.deepStrictEqual((await pass()).taken, ['S.S01E01.MULTi.VFF.1080p.H265']);
});

test('réglages : la langue et le codec exigés se changent, une valeur inconnue est refusée', async () => {
  const { w, world, pass } = setup();
  await w.add({ id: 1, type: 'movie', title: 'Film', date: '2020-01-01' });
  world.movie = [R('F.FRENCH.1080p.x264')];
  assert.deepStrictEqual((await pass()).taken, []);
  w.setPrefs({ lang: 'vf', codec: 'bidon' });
  assert.deepStrictEqual(w.list().prefs, { lang: 'vf', codec: 'h265' });
  w.setPrefs({ codec: 'any' });
  assert.deepStrictEqual((await pass()).taken, ['F.FRENCH.1080p.x264']);
});

test('wake : une série terminée est réveillée une seule fois par épisode', async () => {
  const { w, world, pass } = setup({ aired: 8, upcoming: false });
  world.onPlex = [1, 2, 3, 4, 5, 6, 7, 8];
  await w.add({ id: 1, type: 'tv', title: 'Série', season: 1 });
  await pass();
  assert.ok(w.list().items[0].done);                         // à jour : plus surveillée
  assert.strictEqual(w.wake('tv1', 'S2E1'), true);
  assert.strictEqual(w.list().items[0].done, false);
  assert.strictEqual(w.wake('tv1', 'S2E1'), false);          // déjà fait pour cet épisode
  assert.strictEqual(w.wake('tv99', 'S2E1'), false);         // inconnue
});
