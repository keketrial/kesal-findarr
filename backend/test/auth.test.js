const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const express = require('express');
const { createAuth, isPrivateIp } = require('../auth');
const FROM_INTERNET = { 'X-Forwarded-For': '203.0.113.7' };  // derrière un proxy : la requête peut venir d'Internet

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
  const call = async (p, body, cookie, headers = {}) => {
    const r = await fetch(base + p, { method: body === undefined ? 'GET' : 'POST', headers: { 'Content-Type': 'application/json', ...(cookie ? { Cookie: cookie } : {}), ...headers }, body: body === undefined ? undefined : JSON.stringify(body) });
    return { status: r.status, json: await r.json().catch(() => ({})), cookie: (r.headers.get('set-cookie') || '').split(';')[0] };
  };
  return { auth, call, close: () => server.close() };
}

test('premier lancement depuis le réseau local : on choisit son mot de passe, sans code', async () => {
  const { call, close } = await start();
  assert.strictEqual((await call('/api/secret')).status, 401);
  const st = (await call('/api/auth/status')).json;
  assert.strictEqual(st.setup, true);
  assert.strictEqual(st.needCode, false);
  assert.strictEqual((await call('/api/auth/setup', { password: 'court' })).status, 400);
  const ok = await call('/api/auth/setup', { password: 'motdepasse1' });
  assert.strictEqual(ok.status, 200);
  assert.strictEqual((await call('/api/secret', undefined, ok.cookie)).status, 200);
  assert.strictEqual((await call('/api/auth/setup', { password: 'autre-mot-de-passe' })).status, 409);
  close();
});

test('premier lancement depuis Internet ou derrière un proxy : le code d\'installation est exigé', async () => {
  const { auth, call, close } = await start();
  assert.strictEqual((await call('/api/auth/status', undefined, undefined, FROM_INTERNET)).json.needCode, true);
  assert.strictEqual((await call('/api/auth/setup', { password: 'motdepasse1' }, undefined, FROM_INTERNET)).status, 403);
  assert.strictEqual((await call('/api/auth/setup', { code: 'FAUX', password: 'motdepasse1' }, undefined, FROM_INTERNET)).status, 403);
  assert.strictEqual((await call('/api/auth/setup', { code: auth.setupCode, password: 'court' }, undefined, FROM_INTERNET)).status, 400);
  const ok = await call('/api/auth/setup', { code: auth.setupCode.toLowerCase(), password: 'motdepasse1' }, undefined, FROM_INTERNET);
  assert.strictEqual(ok.status, 200);
  assert.strictEqual((await call('/api/secret', undefined, ok.cookie)).status, 200);
  close();
});

test('adresses du réseau local reconnues, adresses publiques refusées', () => {
  for (const ip of ['127.0.0.1', '::1', '::ffff:192.168.1.40', '10.0.0.5', '172.17.0.1', '172.31.255.1', '192.168.0.2', '169.254.1.1', 'fd12:3456::1', 'fe80::1']) assert.ok(isPrivateIp(ip), ip);
  for (const ip of ['8.8.8.8', '172.32.0.1', '172.15.0.1', '203.0.113.7', '2001:db8::1', '', undefined]) assert.ok(!isPrivateIp(ip), String(ip));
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
