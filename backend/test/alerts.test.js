const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { createAlerts } = require('../alerts');

const day = n => new Date(Date.now() + n * 86400000).toISOString().slice(0, 10);

// Services simulés : rien ne sort du processus.
function setup(items) {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'alerts-')), 'alerts.json');
  const world = { tv: {}, have: [], present: false, woke: [], fail: new Set() };
  const make = () => createAlerts({
    file,
    getConfig: () => ({ tmdb: { key: 'k' } }),
    watcher: { list: () => ({ items }), wake: (key, tag) => { world.woke.push(key + ' ' + tag); return true; } },
    tmdb: { tvDetails: async (key, id) => { if (world.fail.has(id)) throw new Error('TMDB en panne'); return world.tv[id]; } },
    media: { check: async () => ({ haveEpisodes: world.have }), presence: async () => [{ present: world.present }] }
  });
  return { world, file, alerts: make(), make };
}
const tv = (over = {}) => ({ id: 1, type: 'tv', title: 'Série', originalTitle: 'Show', poster: 'p.jpg', sinceSeason: 1, grabbed: [], done: false, ...over });
const details = (last, seasons) => ({ last, seasons: seasons || [{ number: last.season, episodes: 10, airDate: day(-60) }] });

test('nouvel épisode récent : alerte « épisode », pas encore récupéré', async () => {
  const { world, alerts } = setup([tv()]);
  world.tv[1] = details({ season: 3, episode: 5, date: day(-2) });
  const l = await alerts.list();
  assert.strictEqual(l.length, 1);
  assert.deepStrictEqual([l[0].kind, l[0].season, l[0].episode, l[0].state, l[0].key], ['episode', 3, 5, 'wait', 'tv1:S3E5']);
});

test('épisode trop ancien, ou d\'une saison non suivie : pas d\'alerte', async () => {
  const { world, alerts } = setup([tv({ sinceSeason: 4 }), tv({ id: 2 })]);
  world.tv[1] = details({ season: 3, episode: 5, date: day(-2) });   // saison 3 < suivie depuis la 4
  world.tv[2] = details({ season: 1, episode: 5, date: day(-20) }); // plus de 14 jours
  assert.deepStrictEqual(await alerts.list(), []);
});

test('état : envoyé à qBittorrent, puis déjà sur le serveur', async () => {
  const it = tv({ grabbed: ['S3E5'] });
  const { world, alerts } = setup([it]);
  world.tv[1] = details({ season: 3, episode: 5, date: day(-1) });
  assert.strictEqual((await alerts.list())[0].state, 'sent');
  world.have = [5]; alerts.invalidate();
  assert.strictEqual((await alerts.list())[0].state, 'plex');
});

test('saison mise en ligne d\'un coup, ou premier épisode : « nouvelle saison »', async () => {
  const { world, alerts } = setup([tv(), tv({ id: 2 })]);
  world.tv[1] = details({ season: 2, episode: 8, date: day(-1) }, [{ number: 2, episodes: 8, airDate: day(-1) }]);
  world.tv[2] = details({ season: 4, episode: 1, date: day(0) });
  const l = await alerts.list();
  const a = l.find(x => x.id === 1), b = l.find(x => x.id === 2);
  assert.deepStrictEqual([a.kind, a.count], ['season', 8]);
  assert.deepStrictEqual([b.kind, b.count], ['season', 1]);
  // saison complète : il faut les 8 épisodes pour être « déjà sur le serveur »
  const w = setup([tv()]);
  w.world.tv[1] = details({ season: 2, episode: 8, date: day(-1) }, [{ number: 2, episodes: 8, airDate: day(-1) }]);
  w.world.have = [1, 2, 3];
  assert.strictEqual((await w.alerts.list())[0].state, 'wait');
  w.world.have = [1, 2, 3, 4, 5, 6, 7, 8]; w.alerts.invalidate();
  assert.strictEqual((await w.alerts.list())[0].state, 'plex');
});

test('masquer une alerte : elle disparaît, le prochain épisode en crée une autre, et c\'est conservé', async () => {
  const { world, alerts, file, make } = setup([tv()]);
  world.tv[1] = details({ season: 3, episode: 5, date: day(-1) });
  assert.strictEqual((await alerts.list()).length, 1);
  alerts.dismiss('tv1:S3E5');
  assert.strictEqual((await alerts.list()).length, 0);
  assert.deepStrictEqual(JSON.parse(fs.readFileSync(file, 'utf8')).dismissed, ['tv1:S3E5']);
  assert.strictEqual((await make().list()).length, 0);              // après un redémarrage
  world.tv[1] = details({ season: 3, episode: 6, date: day(0) }); alerts.invalidate();
  assert.deepStrictEqual((await alerts.list()).map(a => a.key), ['tv1:S3E6']);
  await alerts.dismissAll();
  assert.strictEqual((await alerts.list()).length, 0);
});

test('film : sorti récemment oui, pas encore sorti non ; envoyé ou déjà sur le serveur', async () => {
  const { world, alerts } = setup([
    { id: 10, type: 'movie', title: 'A', date: day(-3), sent: true },
    { id: 11, type: 'movie', title: 'B', date: day(5) },
    { id: 12, type: 'movie', title: 'C', date: day(-40) },
    { id: 13, type: 'movie', title: 'D', date: day(-1) }
  ]);
  const l = await alerts.list();
  assert.deepStrictEqual(l.map(a => [a.id, a.state]), [[13, 'wait'], [10, 'sent']]);
  world.present = true; alerts.invalidate();
  assert.ok((await alerts.list()).every(a => a.state === 'plex'));
});

test('série terminée : réveillée pour que le prochain passage cherche le nouvel épisode', async () => {
  const { world, alerts } = setup([tv({ done: true })]);
  world.tv[1] = details({ season: 2, episode: 1, date: day(0) });
  await alerts.list();
  assert.deepStrictEqual(world.woke, ['tv1 S2E1']);
  const w = setup([tv({ done: true })]);          // déjà sur le serveur : rien à réveiller
  w.world.tv[1] = details({ season: 2, episode: 1, date: day(0) }); w.world.have = [1];
  await w.alerts.list();
  assert.deepStrictEqual(w.world.woke, []);
});

test('TMDB en panne pour un titre : les autres alertes restent', async () => {
  const { world, alerts } = setup([tv(), tv({ id: 2, title: 'B' })]);
  world.tv[2] = details({ season: 1, episode: 2, date: day(0) });
  world.fail.add(1);
  const l = await alerts.list();
  assert.deepStrictEqual(l.map(a => a.id), [2]);
});

test('le plus récent d\'abord, 12 alertes au plus', async () => {
  const items = Array.from({ length: 15 }, (_, i) => tv({ id: i + 1, title: 'S' + String(i).padStart(2, '0') }));
  const { world, alerts } = setup(items);
  items.forEach((it, i) => { world.tv[it.id] = details({ season: 1, episode: 3, date: day(-(i % 10)) }, [{ number: 1, episodes: 10, airDate: day(-60) }]); });
  const l = await alerts.list();
  assert.strictEqual(l.length, 12);
  assert.ok(l.every((a, i) => i === 0 || l[i - 1].date >= a.date));
});
