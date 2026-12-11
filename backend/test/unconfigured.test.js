const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');

// Installation vierge, sans Plex, sans indexeur, sans qBittorrent : l'application répond proprement.
test('sans Plex ni indexeur ni qBittorrent : messages clairs, pas d\'erreur technique', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'blank-'));
  for (const k of ['INDEXER_URL', 'INDEXER_KEY', 'PLEX_URL', 'PLEX_TOKEN', 'QBIT_URL', 'TMDB_KEY']) delete process.env[k];
  Object.assign(process.env, {
    AUTH: 'off', CONFIG_FILE: path.join(dir, 'config.json'), AUTH_FILE: path.join(dir, 'auth.json'),
    WATCH_FILE: path.join(dir, 'watch.json'), HISTORY_FILE: path.join(dir, 'history.json'), STATIC_DIR: path.join(dir, 'none')
  });
  const app = require('../server');
  const server = await new Promise(r => { const s = app.listen(0, () => r(s)); });
  const base = `http://127.0.0.1:${server.address().port}`;
  const get = async p => ({ status: (await fetch(base + p)).status, json: await (await fetch(base + p)).json() });
  try {
    const plex = await get('/api/media/check?tmdbId=1&title=X&type=movie');
    assert.strictEqual(plex.json.available, false);
    assert.ok(!plex.json.error);
    const search = await get('/api/search?tmdbId=1&title=X&type=movie');
    assert.match(search.json.error, /n'est pas configuré/);
    const qbit = await get('/api/qbit/status');
    assert.match(qbit.json.error, /n'est pas configuré/);
    const cfg = (await get('/api/config')).json;
    assert.strictEqual(cfg.indexerKeySet, false);
    assert.strictEqual(cfg.tmdbLanguage, '', 'vide = suit la langue de l\'interface');
    assert.strictEqual((await get('/api/inconnue')).status, 404);
  } finally { server.close(); }
});
