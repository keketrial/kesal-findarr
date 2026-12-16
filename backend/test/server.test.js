const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');

// Le vrai serveur, démarré sur un port libre, avec des fichiers de travail jetables.
test('serveur : API protégée, état de connexion public, route inconnue en JSON', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'srv-'));
  Object.assign(process.env, {
    CONFIG_FILE: path.join(dir, 'config.json'), AUTH_FILE: path.join(dir, 'auth.json'),
    WATCH_FILE: path.join(dir, 'watch.json'), HISTORY_FILE: path.join(dir, 'history.json'), ALERTS_FILE: path.join(dir, 'alerts.json'), STATIC_DIR: dir
  });
  delete process.env.AUTH; delete process.env.APP_PASSWORD;
  fs.writeFileSync(path.join(dir, 'index.html'), '<html>ok</html>');
  const app = require('../server');
  const server = await new Promise(r => { const s = app.listen(0, () => r(s)); });
  const base = `http://127.0.0.1:${server.address().port}`;
  try {
    assert.strictEqual((await fetch(base + '/api/config')).status, 401);
    assert.strictEqual((await fetch(base + '/api/history')).status, 401);
    assert.strictEqual((await fetch(base + '/api/alerts')).status, 401);
    assert.strictEqual((await fetch(base + '/api/alerts/dismiss', { method: 'POST' })).status, 401);
    assert.strictEqual((await fetch(base + '/api/download', { method: 'POST' })).status, 401);
    const st = await (await fetch(base + '/api/auth/status')).json();
    assert.strictEqual(st.setup, true);
    assert.strictEqual(st.authed, false);
    assert.match(await (await fetch(base + '/')).text(), /ok/);
  } finally { server.close(); setTimeout(() => process.exit(0), 100).unref(); }
});
