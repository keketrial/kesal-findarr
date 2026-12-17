const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { createMyList } = require('../mylist');

const tmp = () => path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'ml-')), 'mylist.json');
const dune = { type: 'movie', tmdbId: '438631', title: 'Dune', year: '2021', poster: '' };
const serie = { type: 'tv', tmdbId: '438631', title: 'Autre chose', year: '', poster: '' };

test('ma liste : ajout, doublon, film et série de même numéro distincts, le plus récent d\'abord', () => {
  const l = createMyList({ file: tmp() });
  assert.deepStrictEqual(l.list('s1'), []);
  assert.deepStrictEqual(l.add('s1', dune), { ok: true });
  assert.deepStrictEqual(l.add('s1', dune), { duplicate: true });
  assert.deepStrictEqual(l.add('s1', serie), { ok: true });
  assert.deepStrictEqual(l.list('s1').map(x => x.title), ['Autre chose', 'Dune']);
  assert.ok(!Number.isNaN(Date.parse(l.list('s1')[0].at)));
});

test('ma liste : chaque invité a la sienne', () => {
  const l = createMyList({ file: tmp() });
  l.add('s1', dune);
  assert.deepStrictEqual(l.list('m1'), []);
  l.add('m1', serie);
  assert.deepStrictEqual(l.list('s1').map(x => x.title), ['Dune']);
  assert.strictEqual(l.remove('m1', 'movie', '438631'), false, 'rien à retirer chez Marc');
  assert.strictEqual(l.list('s1').length, 1, 'la liste de Sophie est intacte');
  assert.strictEqual(l.remove('s1', 'movie', '438631'), true);
  assert.strictEqual(l.remove('s1', 'movie', '438631'), false);
  assert.deepStrictEqual(l.list('s1'), []);
});

test('ma liste : 200 titres au plus, identifiants bizarres sans danger', () => {
  const l = createMyList({ file: tmp() });
  for (let i = 0; i < l.MAX; i++) assert.deepStrictEqual(l.add('s1', { ...dune, tmdbId: String(i) }), { ok: true });
  assert.deepStrictEqual(l.add('s1', { ...dune, tmdbId: '99999' }), { full: true });
  assert.deepStrictEqual(l.add('m1', dune), { ok: true }, 'les autres ne sont pas gênés');
  assert.deepStrictEqual(l.list('__proto__'), []);
  assert.deepStrictEqual(l.list('constructor'), []);
  assert.deepStrictEqual(l.list('toString'), []);
});

test('ma liste : conservée après redémarrage, effacée avec l\'invité, nettoyée au démarrage', () => {
  const file = tmp();
  const a = createMyList({ file });
  a.add('s1', dune); a.add('m1', serie); a.add('x1', dune);
  const b = createMyList({ file });
  assert.strictEqual(b.list('s1').length, 1);
  b.forget('m1');
  b.forget('inconnu');
  assert.deepStrictEqual(b.list('m1'), []);
  b.prune(['s1']);
  assert.deepStrictEqual(createMyList({ file }).list('x1'), [], 'invité disparu : liste retirée');
  assert.strictEqual(createMyList({ file }).list('s1').length, 1);
});

test('ma liste : fichier abîmé ou illisible = liste vide, pas de plantage', () => {
  const file = tmp();
  fs.writeFileSync(file, '[1,2');
  assert.deepStrictEqual(createMyList({ file }).list('s1'), []);
  fs.writeFileSync(file, '[]');
  const l = createMyList({ file });
  assert.deepStrictEqual(l.add('s1', dune), { ok: true });
});
