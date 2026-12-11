const test = require('node:test');
const assert = require('node:assert');
const { seasonBundle, seasonPlan } = require('../bundle');

const score = n => (/1080p/.test(n) ? 2 : /2160p/.test(n) ? 1 : 0);
const bestOf = l => [...l].sort((a, b) => score(b.name) - score(a.name) || (b.seeders || 0) - (a.seeders || 0))[0];
const R = name => ({ name, seeders: 1 });
const ep = (s, ...n) => n.map(e => R(`X.S0${s}E0${e}.1080p`));

test('saison sans pack : un épisode manquant est signalé, les autres sont choisis', () => {
  const b = seasonBundle({ releases: ep(1, 1, 2, 4), aired: 4, total: 4, bestOf });
  assert.deepStrictEqual(b.items.map(x => x.eps), [[1], [2], [4]]);
  assert.deepStrictEqual(b.missing, [3]);
});

test('un fichier « E05-E06 » couvre deux épisodes', () => {
  const b = seasonBundle({ releases: [...ep(1, 1), R('X.S01E02-E03.1080p')], aired: 3, total: 3, bestOf });
  assert.deepStrictEqual(b.missing, []);
  assert.deepStrictEqual(b.items.map(x => x.eps), [[1], [2, 3]]);
});

test('les épisodes déjà sur Plex sont écartés, les épisodes à venir comptés', () => {
  const b = seasonBundle({ releases: ep(1, 1, 2, 3), aired: 3, total: 8, onPlex: [1, 2], bestOf });
  assert.deepStrictEqual(b.items.map(x => x.eps), [[3]]);
  assert.strictEqual(b.upcoming, 5);
});

test('la version non sous-titrée est préférée', () => {
  const b = seasonBundle({ releases: [R('X.S01E01.VOSTFR.1080p'), R('X.S01E01.MULTi.1080p')], aired: 1, total: 1, bestOf });
  assert.match(b.items[0].r.name, /MULTi/);
});

test('plan : un pack 1080p gagne sur les épisodes', () => {
  const p = seasonPlan({ releases: [R('X.S01.1080p'), ...ep(1, 1, 2)], season: 1, aired: 2, total: 2, bestOf, score });
  assert.strictEqual(p.kind, 'pack');
});

test('plan : épisodes 1080p préférés à un pack 720p', () => {
  const p = seasonPlan({ releases: [R('X.S01.720p'), ...ep(1, 1, 2)], season: 1, aired: 2, total: 2, bestOf, score });
  assert.strictEqual(p.kind, 'episodes');
});

test('plan : saison à moitié sur Plex → seulement ce qui manque', () => {
  const p = seasonPlan({ releases: [R('X.S01.1080p'), ...ep(1, 1, 2)], season: 1, aired: 2, total: 2, onPlex: [1], bestOf, score });
  assert.deepStrictEqual(p.releases.map(r => r.name), ['X.S01E02.1080p']);
});

test('plan : intégrale utilisée à défaut de pack', () => {
  const p = seasonPlan({ releases: [R('X.S01-S03.1080p')], season: 2, aired: 8, total: 8, bestOf, score });
  assert.strictEqual(p.kind, 'integrale');
});

test('plan : rien de disponible', () => {
  const p = seasonPlan({ releases: ep(1, 1), season: 2, aired: 2, total: 2, bestOf, score });
  assert.strictEqual(p.kind, 'none');
});
