const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { createRequests } = require('../requests');

const tmp = () => path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'req-')), 'requests.json');
const dune = { type: 'movie', tmdbId: '438631', title: 'Dune', year: '2021', poster: '', note: '' };
const sophie = { id: 's1', name: 'Sophie' }, marc = { id: 'm1', name: 'Marc' };

test('demandes : ajout, doublon du même invité, deuxième invité sur le même titre', () => {
  const r = createRequests({ file: tmp() });
  const a = r.add({ ...dune, note: 'en VF si possible' }, sophie);
  assert.deepStrictEqual([a.duplicate, a.request.status, a.request.by.length], [false, 'pending', 1]);
  assert.strictEqual(r.add(dune, sophie).duplicate, true, 'même invité, même titre : pas de doublon');
  assert.strictEqual(r.list().length, 1);
  const b = r.add(dune, marc);
  assert.strictEqual(b.request.id, a.request.id, 'un seul dossier par titre en attente');
  assert.deepStrictEqual(r.list()[0].by.map(x => x.name), ['Sophie', 'Marc']);
  assert.strictEqual(r.pendingCount(), 1);
  // Un film et une série qui ont le même numéro TMDB sont deux demandes différentes.
  r.add({ ...dune, type: 'tv' }, sophie);
  assert.strictEqual(r.list().length, 2);
});

test('demandes : chaque invité ne voit que les siennes, avec sa propre note', () => {
  const r = createRequests({ file: tmp() });
  r.add({ ...dune, note: 'en VF' }, sophie);
  r.add({ ...dune, note: 'en 4K' }, marc);
  r.add({ ...dune, type: 'tv', tmdbId: '1', title: 'Une série' }, marc);
  assert.deepStrictEqual(r.mine('s1').map(x => [x.title, x.note]), [['Dune', 'en VF']]);
  assert.deepStrictEqual(r.mine('m1').map(x => [x.title, x.note]).sort(), [['Dune', 'en 4K'], ['Une série', '']]);
  assert.deepStrictEqual(r.mine('inconnu'), []);
  assert.ok(!JSON.stringify(r.mine('s1')).includes('Marc'), 'rien sur les autres invités');
});

test('demandes : traitée ou refusée, puis une nouvelle demande du même titre est possible', () => {
  const r = createRequests({ file: tmp() });
  const id = r.add(dune, sophie).request.id;
  assert.strictEqual(r.setStatus(id, 'inconnu'), null);
  assert.strictEqual(r.setStatus('nimporte', 'done'), null);
  assert.strictEqual(r.setStatus(id, 'declined').status, 'declined');
  assert.strictEqual(r.pendingCount(), 0);
  const again = r.add(dune, sophie);
  assert.notStrictEqual(again.request.id, id, 'nouvelle demande, pas la refusée');
  assert.deepStrictEqual(r.mine('s1').map(x => x.status).sort(), ['declined', 'pending']);
  assert.strictEqual(r.remove(id), true);
  assert.strictEqual(r.remove(id), false);
});

test('demandes : au plus 20 en attente par invité', () => {
  const r = createRequests({ file: tmp() });
  for (let i = 0; i < r.MAX_PENDING; i++) assert.ok(r.add({ ...dune, tmdbId: String(1000 + i), title: 'T' + i }, sophie).request);
  assert.strictEqual(r.add({ ...dune, tmdbId: '9999', title: 'Trop' }, sophie).full, true);
  assert.ok(r.add({ ...dune, tmdbId: '9999', title: 'Trop' }, marc).request, 'les autres invités ne sont pas gênés');
});

test('demandes : conservées après un redémarrage', () => {
  const file = tmp();
  const id = createRequests({ file }).add(dune, sophie).request.id;
  const again = createRequests({ file });
  assert.deepStrictEqual(again.list().map(x => x.id), [id]);
  assert.strictEqual(again.pendingCount(), 1);
});
