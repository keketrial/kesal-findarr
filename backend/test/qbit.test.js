const test = require('node:test');
const assert = require('node:assert');
const http = require('http');

// qBittorrent simulé : une connexion, puis la liste des torrents.
test('liste de récupération : les téléchargements finis disparaissent après un moment', async () => {
  const now = Math.floor(Date.now() / 1000);
  const torrents = [
    { name: 'en cours', hash: 'a', progress: 0.4, dlspeed: 1000, size: 10, eta: 60, completion_on: -1 },
    { name: 'fini à l\'instant', hash: 'b', progress: 1, dlspeed: 0, size: 10, eta: 0, completion_on: now - 60 },
    { name: 'fini hier', hash: 'c', progress: 1, dlspeed: 0, size: 10, eta: 0, completion_on: now - 86400 },
    { name: 'fini, date inconnue', hash: 'd', progress: 1, dlspeed: 0, size: 10, eta: 0, completion_on: 0 },
    { name: 'en pause', hash: 'e', progress: 0, dlspeed: 0, size: 10, eta: 8640000, completion_on: -1 }
  ];
  const srv = http.createServer((req, res) => {
    if (req.url.startsWith('/api/v2/auth/login')) { res.setHeader('set-cookie', 'SID=abc; path=/'); return res.end('Ok.'); }
    if (req.url.startsWith('/api/v2/torrents/info')) { res.setHeader('content-type', 'application/json'); return res.end(JSON.stringify(torrents)); }
    res.statusCode = 404; res.end();
  });
  await new Promise(r => srv.listen(0, '127.0.0.1', r));
  try {
    const { getActiveItems } = require('../qbittorrent');
    const items = await getActiveItems(`http://127.0.0.1:${srv.address().port}`, 'u', 'p', 'arr');
    assert.deepStrictEqual(items.map(i => [i.name, i.completed]), [['en cours', false], ['fini à l\'instant', true], ['en pause', false]]);
  } finally { srv.close(); }
});
