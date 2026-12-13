const test = require('node:test');
const assert = require('node:assert');
const http = require('http');
const fs = require('fs');
const os = require('os');
const path = require('path');

const listen = handler => new Promise(r => { const s = http.createServer(handler).listen(0, () => r(s)); });
const url = s => `http://127.0.0.1:${s.address().port}`;

// Faux indexeur Torznab, faux qBittorrent, faux Jellyfin : seule la bonne clé ou le bon mot de passe est accepté.
test('test des connexions : indexeur, qBittorrent, serveur de médias (bons et mauvais réglages)', async () => {
  const indexer = await listen((req, res) => {
    const u = new URL(req.url, 'http://x');
    if (u.searchParams.get('apikey') !== 'BONNE-CLE') { res.statusCode = 200; res.setHeader('content-type', 'text/xml'); return res.end('<error code="100" description="Incorrect user credentials"/>'); }
    res.setHeader('content-type', 'text/xml'); res.end('<caps><server title="faux"/></caps>');
  });
  const qb = await listen((req, res) => {
    if (req.url === '/api/v2/auth/login') {
      let body = ''; req.on('data', c => body += c); req.on('end', () => {
        if (body.includes('password=bon')) { res.setHeader('set-cookie', 'SID=abc; path=/'); return res.end('Ok.'); }
        res.end('Fails.');
      });
      return;
    }
    if (req.url === '/api/v2/app/version') return res.end('v5.0.1');
    res.statusCode = 404; res.end();
  });
  const jf = await listen((req, res) => {
    if (req.headers.authorization !== 'MediaBrowser Token="CLE"') { res.statusCode = 401; return res.end(); }
    res.setHeader('content-type', 'application/json'); res.end(JSON.stringify({ ServerName: 'Salon', Version: '10.9.0' }));
  });

  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'health-'));
  for (const k of ['TMDB_KEY', 'PLEX_URL', 'PLEX_TOKEN']) delete process.env[k];
  Object.assign(process.env, {
    AUTH: 'off', APP_LANG: 'fr', CONFIG_FILE: path.join(dir, 'config.json'), AUTH_FILE: path.join(dir, 'auth.json'),
    WATCH_FILE: path.join(dir, 'watch.json'), HISTORY_FILE: path.join(dir, 'history.json'), STATIC_DIR: path.join(dir, 'none'),
    INDEXER_NAME: 'MonTracker', INDEXER_URL: url(indexer), INDEXER_KEY: 'BONNE-CLE',
    QBIT_URL: url(qb), QBIT_USER: 'admin', QBIT_PASS: 'bon', JELLYFIN_URL: url(jf), JELLYFIN_KEY: 'CLE', MEDIA_SERVER: 'jellyfin'
  });
  const app = require('../server');
  const server = await new Promise(r => { const s = app.listen(0, () => r(s)); });
  const base = `http://127.0.0.1:${server.address().port}`;
  const health = async () => (await fetch(base + '/api/health?fresh=1')).json();
  const save = body => fetch(base + '/api/config', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  try {
    let h = await health();
    assert.strictEqual(h.tmdb.ok, null, 'TMDB non renseigné');
    assert.strictEqual(h.indexer.ok, true);
    assert.match(h.indexer.msg, /MonTracker/);
    assert.strictEqual(h.qbit.ok, true);
    assert.match(h.qbit.msg, /v5\.0\.1/);
    assert.strictEqual(h.media.ok, true);
    assert.match(h.media.msg, /Jellyfin connecté : Salon 10\.9\.0/);

    await save({ indexer: { key: 'MAUVAISE' }, qbittorrent: { pass: 'faux' }, jellyfin: { key: 'AUTRE' } });
    h = await health();
    assert.strictEqual(h.indexer.ok, false);
    assert.match(h.indexer.msg, /invalide/);
    assert.strictEqual(h.qbit.ok, false);
    assert.match(h.qbit.msg, /qBittorrent/);
    assert.strictEqual(h.media.ok, false);
    assert.match(h.media.msg, /Jellyfin refuse cette clé/);

    // injoignable : message clair, pas d'erreur technique
    await save({ indexer: { url: 'http://127.0.0.1:1', key: 'x' } });
    h = await health();
    assert.strictEqual(h.indexer.ok, false);
    assert.match(h.indexer.msg, /injoignable/);
  } finally { server.close(); indexer.close(); qb.close(); jf.close(); setTimeout(() => process.exit(0), 100).unref(); }
});
