const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const express = require('express');
const { createAuth } = require('../auth');

async function start(opts = {}) {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'auth-')), 'auth.json');
  const auth = createAuth({ file, envPassword: '', disabled: false, ...opts });
  const app = express();
  app.use(express.json());
  auth.routes(app);
  app.use(auth.guard);
  app.get('/api/secret', (req, res) => res.json({ ok: true }));
  app.post('/api/password', (req, res, next) => next());
  const server = await new Promise(r => { const s = app.listen(0, () => r(s)); });
  const base = `http://127.0.0.1:${server.address().port}`;
  const call = async (p, body, cookie) => {
    const r = await fetch(base + p, { method: body === undefined ? 'GET' : 'POST', headers: { 'Content-Type': 'application/json', ...(cookie ? { Cookie: cookie } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) });
    return { status: r.status, json: await r.json().catch(() => ({})), cookie: (r.headers.get('set-cookie') || '').split(';')[0] };
  };
  return { auth, call, close: () => server.close() };
}

test('premier lancement : tout est bloqué, le code d\'installation est exigé', async () => {
  const { auth, call, close } = await start();
  assert.strictEqual((await call('/api/secret')).status, 401);
  assert.strictEqual((await call('/api/auth/status')).json.setup, true);
  assert.strictEqual((await call('/api/auth/setup', { code: 'FAUX', password: 'motdepasse1' })).status, 403);
  assert.strictEqual((await call('/api/auth/setup', { code: auth.setupCode, password: 'court' })).status, 400);
  const ok = await call('/api/auth/setup', { code: auth.setupCode, password: 'motdepasse1' });
  assert.strictEqual(ok.status, 200);
  assert.strictEqual((await call('/api/secret', undefined, ok.cookie)).status, 200);
  assert.strictEqual((await call('/api/auth/setup', { code: auth.setupCode, password: 'autre-mot-de-passe' })).status, 409);
  close();
});

test('connexion : bon et mauvais mot de passe, session refusée si falsifiée', async () => {
  const { auth, call, close } = await start();
  await call('/api/auth/setup', { code: auth.setupCode, password: 'motdepasse1' });
  assert.strictEqual((await call('/api/auth/login', { password: 'mauvais' })).status, 401);
  const ok = await call('/api/auth/login', { password: 'motdepasse1' });
  assert.strictEqual(ok.status, 200);
  assert.strictEqual((await call('/api/secret', undefined, ok.cookie)).status, 200);
  assert.strictEqual((await call('/api/secret', undefined, ok.cookie.slice(0, -2) + 'aa')).status, 401);
  assert.strictEqual((await call('/api/secret', undefined, 'session=9999999999999.abc')).status, 401);
  close();
});

test('cinq échecs de suite verrouillent les essais', async () => {
  const { auth, call, close } = await start();
  await call('/api/auth/setup', { code: auth.setupCode, password: 'motdepasse1' });
  for (let i = 0; i < 5; i++) await call('/api/auth/login', { password: 'non' });
  assert.strictEqual((await call('/api/auth/login', { password: 'motdepasse1' })).status, 429);
  close();
});

test('APP_PASSWORD : mot de passe fixé, pas de création', async () => {
  const { call, close } = await start({ envPassword: 'depuis-lenv' });
  assert.strictEqual((await call('/api/auth/status')).json.setup, false);
  assert.strictEqual((await call('/api/auth/login', { password: 'non' })).status, 401);
  const ok = await call('/api/auth/login', { password: 'depuis-lenv' });
  assert.strictEqual(ok.status, 200);
  assert.strictEqual((await call('/api/secret', undefined, ok.cookie)).status, 200);
  close();
});

test('AUTH=off : tout est ouvert', async () => {
  const { call, close } = await start({ disabled: true });
  assert.strictEqual((await call('/api/secret')).status, 200);
  close();
});

test('changement de mot de passe : les anciennes sessions tombent', async () => {
  const express2 = express();
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'auth-')), 'auth.json');
  const auth = createAuth({ file, envPassword: '', disabled: false });
  express2.use(express.json());
  auth.routes(express2);
  express2.use(auth.guard);
  express2.get('/api/secret', (req, res) => res.json({ ok: true }));
  const server = await new Promise(r => { const s = express2.listen(0, () => r(s)); });
  const base = `http://127.0.0.1:${server.address().port}`;
  const post = (p, body, cookie) => fetch(base + p, { method: 'POST', headers: { 'Content-Type': 'application/json', ...(cookie ? { Cookie: cookie } : {}) }, body: JSON.stringify(body) });
  const first = await post('/api/auth/setup', { code: auth.setupCode, password: 'motdepasse1' });
  const old = first.headers.get('set-cookie').split(';')[0];
  const changed = await post('/api/password', { current: 'motdepasse1', password: 'nouveaumdp99' }, old);
  assert.strictEqual(changed.status, 200);
  assert.strictEqual((await fetch(base + '/api/secret', { headers: { Cookie: old } })).status, 401);
  assert.strictEqual((await post('/api/auth/login', { password: 'nouveaumdp99' })).status, 200);
  server.close();
});
