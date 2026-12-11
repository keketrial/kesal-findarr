const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const crypto = require('crypto');
const { _test: { fold, lev, similarity } } = require('../tmdb');
const { infoHash } = require('../qbittorrent');
const { createHistory } = require('../history');

test('recherche : accents, ponctuation et casse sont ignorés', () => {
  assert.strictEqual(fold('Pékin Express : La Route!'), 'pekin express la route');
  assert.strictEqual(lev('kitten', 'sitting'), 3);
});

test('recherche : une faute de frappe reste proche du bon titre', () => {
  assert.ok(similarity('frenshie shor', 'Frenchie Shore') > 0.7);
  assert.ok(similarity('frenshie shor', 'Breaking Bad') < 0.4);
});

test('empreinte d\'un .torrent : SHA-1 du dictionnaire « info »', () => {
  const info = Buffer.from('d6:lengthi5e4:name1:x12:piece lengthi16384e6:pieces20:' + 'a'.repeat(20) + 'e', 'latin1');
  const torrent = Buffer.concat([Buffer.from('d8:announce12:http://t/ann4:info'), info, Buffer.from('e')]);
  assert.strictEqual(infoHash(torrent), crypto.createHash('sha1').update(info).digest('hex'));
});

test('historique : le plus récent d\'abord, conservé sur disque, plafonné', () => {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'hist-')), 'h.json');
  const h = createHistory(file);
  h.add({ name: 'a', source: 'manuel', status: 'added' });
  h.add({ name: 'b', source: 'auto', status: 'duplicate' });
  assert.deepStrictEqual(createHistory(file).list().map(x => x.name), ['b', 'a']);
  for (let i = 0; i < 600; i++) h.add({ name: 'x' + i });
  assert.strictEqual(h.list().length, 500);
});
