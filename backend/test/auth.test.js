const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const express = require('express');
const { createAuth, isPrivateIp } = require('../auth');
const FROM_INTERNET = { 'X-Forwarded-For': '203.0.113.7' };  // derrière un proxy : la requête peut venir d'Internet

async function start({ trustProxy, ...opts } = {}) {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'auth-')), 'auth.json');
  const auth = createAuth({ file, envPassword: '', disabled: false, ...opts });
  const app = express();
  if (trustProxy) app.set('trust proxy', trustProxy);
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
  return { auth, call, base, close: () => server.close() };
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

// ── Comptes invités ────────────────────────────────────────────────────────
async function withOwner(opts = {}) {
  const s = await start(opts);
  const owner = await s.call('/api/auth/setup', { code: s.auth.setupCode, password: 'motdepasse1' }, undefined, FROM_INTERNET);
  const send = (method, p, body, cookie) => fetch(s.base + p, { method, headers: { 'Content-Type': 'application/json', ...(cookie ? { Cookie: cookie } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) })
    .then(async r => ({ status: r.status, json: await r.json().catch(() => ({})), cookie: (r.headers.get('set-cookie') || '').split(';')[0] }));
  return { ...s, send, owner: owner.cookie };
}
const login = (s, user, password) => s.call('/api/auth/login', { user, password });

test('invités : sans compte, le champ « nom » n\'existe pas et un nom inconnu est refusé', async () => {
  const s = await withOwner();
  assert.strictEqual((await s.call('/api/auth/status')).json.guests, false);
  assert.strictEqual((await login(s, 'sophie', 'invites-2026')).status, 401);
  assert.strictEqual((await login(s, '', 'motdepasse1')).json.role, 'admin', 'le propriétaire entre sans nom');
  assert.strictEqual((await login(s, 'Admin', 'motdepasse1')).json.role, 'admin', '« admin » aussi');
  s.close();
});

test('invités : le propriétaire crée un compte, l\'invité entre avec son nom et un accès limité', async () => {
  const s = await withOwner();
  const { send, owner, call } = s;
  assert.strictEqual((await send('POST', '/api/auth/guests', { name: 'S', password: 'invites-2026' }, owner)).status, 400, 'nom trop court');
  assert.strictEqual((await send('POST', '/api/auth/guests', { name: 'Sophie', password: 'court' }, owner)).status, 400, 'mot de passe trop court');
  assert.strictEqual((await send('POST', '/api/auth/guests', { name: 'Sophie', password: 'motdepasse1' }, owner)).status, 400, 'même mot de passe que le propriétaire');
  assert.strictEqual((await send('POST', '/api/auth/guests', { name: 'admin', password: 'invites-2026' }, owner)).status, 400, 'nom réservé');
  const made = await send('POST', '/api/auth/guests', { name: '  Sophie  ', password: 'invites-2026' }, owner);
  assert.strictEqual(made.status, 200);
  assert.deepStrictEqual(made.json.guests.map(g => [g.name, g.download]), [['Sophie', false]]);
  assert.ok(!JSON.stringify(made.json).match(/hash|salt|invites-2026/), 'rien de secret dans la liste');
  assert.strictEqual((await send('POST', '/api/auth/guests', { name: 'SOPHIE', password: 'autre-mdp-2026' }, owner)).status, 400, 'nom déjà pris (casse ignorée)');
  assert.strictEqual((await call('/api/auth/status')).json.guests, true);

  assert.strictEqual((await login(s, 'sophie', 'mauvais-mdp-12')).status, 401);
  assert.strictEqual((await login(s, 'sophie', 'motdepasse1')).status, 401, 'le mot de passe du propriétaire n\'ouvre pas un compte invité');
  assert.strictEqual((await login(s, 'inconnu', 'invites-2026')).status, 401);
  const g = await login(s, 'sophie', 'invites-2026');
  assert.strictEqual(g.status, 200);
  assert.strictEqual(g.json.role, 'guest');
  const st = (await call('/api/auth/status', undefined, g.cookie)).json;
  assert.deepStrictEqual([st.authed, st.role, st.user, st.canDownload], [true, 'guest', 'Sophie', false]);
  // Liste blanche : fermé, même pour une route qui existe ; ni liste des comptes, ni création, ni changement de mot de passe.
  const denied = await call('/api/secret', undefined, g.cookie);
  assert.strictEqual(denied.status, 403);
  assert.strictEqual(denied.json.access, true);
  assert.strictEqual((await send('GET', '/api/auth/guests', undefined, g.cookie)).status, 403);
  assert.strictEqual((await send('POST', '/api/auth/guests', { name: 'Intrus', password: 'invites-2026' }, g.cookie)).status, 403);
  assert.strictEqual((await send('PATCH', `/api/auth/guests/${made.json.guests[0].id}`, { download: true }, g.cookie)).status, 403);
  assert.strictEqual((await send('DELETE', `/api/auth/guests/${made.json.guests[0].id}`, undefined, g.cookie)).status, 403);
  assert.strictEqual((await call('/api/password', { current: 'invites-2026', password: 'pirate-2026' }, g.cookie)).status, 403);
  // Le propriétaire garde tout.
  assert.strictEqual((await call('/api/secret', undefined, (await login(s, '', 'motdepasse1')).cookie)).status, 200);
  assert.strictEqual((await send('GET', '/api/auth/guests', undefined, owner)).status, 200);
  s.close();
});

test('invités : chaque compte a son droit de télécharger, appliqué à chaque requête', async () => {
  const s = await withOwner();
  const { send, owner, call } = s;
  const a = (await send('POST', '/api/auth/guests', { name: 'Alice', password: 'alice-mdp-2026', download: true }, owner)).json.guests[0];
  await send('POST', '/api/auth/guests', { name: 'Bob', password: 'bob-mdp-2026' }, owner);
  const ca = (await login(s, 'alice', 'alice-mdp-2026')).cookie, cb = (await login(s, 'bob', 'bob-mdp-2026')).cookie;
  assert.deepStrictEqual([(await call('/api/auth/status', undefined, ca)).json.canDownload, (await call('/api/auth/status', undefined, cb)).json.canDownload], [true, false]);
  await send('PATCH', `/api/auth/guests/${a.id}`, { download: false }, owner);
  assert.strictEqual((await call('/api/auth/status', undefined, ca)).json.canDownload, false, 'retiré tout de suite, sans reconnexion');
  s.close();
});

test('invités : mot de passe changé ou compte supprimé = ce compte est déconnecté, pas les autres', async () => {
  const s = await withOwner();
  const { send, owner, call } = s;
  const list = (await send('POST', '/api/auth/guests', { name: 'Alice', password: 'alice-mdp-2026' }, owner)).json.guests;
  const bobs = (await send('POST', '/api/auth/guests', { name: 'Bob', password: 'bob-mdp-2026' }, owner)).json.guests;
  const alice = list[0], bob = bobs.find(g => g.name === 'Bob');
  const ca = (await login(s, 'alice', 'alice-mdp-2026')).cookie, cb = (await login(s, 'bob', 'bob-mdp-2026')).cookie;
  assert.strictEqual((await send('PATCH', `/api/auth/guests/${alice.id}`, { password: 'court' }, owner)).status, 400);
  assert.strictEqual((await send('PATCH', `/api/auth/guests/${alice.id}`, { password: 'alice-nouveau-2027' }, owner)).status, 200);
  assert.strictEqual((await call('/api/auth/status', undefined, ca)).json.authed, false, 'ancienne session d\'Alice tombée');
  assert.strictEqual((await call('/api/auth/status', undefined, cb)).json.authed, true, 'Bob inchangé');
  assert.strictEqual((await login(s, 'alice', 'alice-mdp-2026')).status, 401);
  const ca2 = (await login(s, 'alice', 'alice-nouveau-2027')).cookie;
  assert.strictEqual((await call('/api/auth/status', undefined, ca2)).json.role, 'guest');
  assert.strictEqual((await send('DELETE', `/api/auth/guests/${bob.id}`, undefined, owner)).status, 200);
  assert.strictEqual((await call('/api/auth/status', undefined, cb)).json.authed, false, 'compte supprimé : session invalide');
  assert.strictEqual((await login(s, 'bob', 'bob-mdp-2026')).status, 401);
  assert.strictEqual((await send('DELETE', `/api/auth/guests/${bob.id}`, undefined, owner)).status, 404);
  assert.strictEqual((await call('/api/auth/status', undefined, ca2)).json.authed, true);
  s.close();
});

test('invités : une session invitée ne peut pas se faire passer pour propriétaire ni pour un autre invité', async () => {
  const s = await withOwner();
  const { send, owner, call } = s;
  await send('POST', '/api/auth/guests', { name: 'Alice', password: 'alice-mdp-2026' }, owner);
  const bob = (await send('POST', '/api/auth/guests', { name: 'Bob', password: 'bob-mdp-2026' }, owner)).json.guests[1];
  const g = (await login(s, 'alice', 'alice-mdp-2026')).cookie; // session=<exp>.<id>.<version>.<signature>
  const [exp, id, gen, mac] = decodeURIComponent(g.slice('session='.length)).split('.');
  for (const forged of [`${exp}.${mac}`, `${exp}.${id}.${gen}.${'0'.repeat(64)}`, `${exp}.${id}.9.${mac}`, `${exp}.${bob.id}.${gen}.${mac}`, `${exp}.${id}.${gen}`]) {
    assert.strictEqual((await call('/api/secret', undefined, 'session=' + encodeURIComponent(forged))).status, 401, forged);
  }
  s.close();
});

test('invités : le mot de passe propriétaire ne peut pas devenir celui d\'un invité', async () => {
  const s = await withOwner();
  await s.send('POST', '/api/auth/guests', { name: 'Alice', password: 'alice-mdp-2026' }, s.owner);
  assert.strictEqual((await s.call('/api/password', { current: 'motdepasse1', password: 'alice-mdp-2026' }, s.owner)).status, 400);
  s.close();
});

test('invités : les comptes survivent à un redémarrage', async () => {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'auth-')), 'auth.json');
  const first = await start({ file });
  const owner = (await first.call('/api/auth/setup', { code: first.auth.setupCode, password: 'motdepasse1' }, undefined, FROM_INTERNET)).cookie;
  await fetch(first.base + '/api/auth/guests', { method: 'POST', headers: { 'Content-Type': 'application/json', Cookie: owner }, body: JSON.stringify({ name: 'Alice', password: 'alice-mdp-2026', download: true }) });
  const cookie = (await login(first, 'alice', 'alice-mdp-2026')).cookie;
  first.close();
  const second = await start({ file });
  const st = (await second.call('/api/auth/status', undefined, cookie)).json;
  assert.deepStrictEqual([st.role, st.user, st.canDownload], ['guest', 'Alice', true]);
  second.close();
});

test('invités : un nom inconnu et un mauvais mot de passe donnent la même réponse', async () => {
  const s = await withOwner();
  await s.send('POST', '/api/auth/guests', { name: 'Alice', password: 'alice-mdp-2026' }, s.owner);
  const a = await login(s, 'alice', 'mauvais-mdp-12'), b = await login(s, 'inconnu', 'mauvais-mdp-12');
  assert.deepStrictEqual([a.status, b.status], [401, 401]);
  assert.strictEqual(a.json.error, b.json.error);
  s.close();
});

test('AUTH=off : pas d\'invités, tout le monde est propriétaire', async () => {
  const s = await start({ disabled: true });
  const r = await fetch(s.base + '/api/auth/guests', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name: 'Alice', password: 'alice-mdp-2026' }) });
  assert.strictEqual(r.status, 400);
  assert.strictEqual((await s.call('/api/auth/status')).json.role, 'admin');
  s.close();
});

// Derrière un tunnel ou un proxy, toutes les requêtes arrivent de la même adresse : sans TRUST_PROXY, cinq échecs d'un visiteur bloquent tout le monde.
test('proxy : sans TRUST_PROXY le blocage touche tous les visiteurs, avec TRUST_PROXY seulement celui qui échoue', async () => {
  const visitor = ip => ({ 'X-Forwarded-For': ip });
  for (const trustProxy of [undefined, 1]) {
    const { auth, call, close } = await start({ trustProxy });
    await call('/api/auth/setup', { code: auth.setupCode, password: 'motdepasse1' }, undefined, visitor('203.0.113.1'));
    for (let i = 0; i < 5; i++) await call('/api/auth/login', { password: 'non' }, undefined, visitor('198.51.100.1'));
    assert.strictEqual((await call('/api/auth/login', { password: 'motdepasse1' }, undefined, visitor('198.51.100.1'))).status, 429, 'le visiteur qui a échoué est bloqué');
    const other = await call('/api/auth/login', { password: 'motdepasse1' }, undefined, visitor('198.51.100.2'));
    assert.strictEqual(other.status, trustProxy ? 200 : 429, trustProxy ? 'un autre visiteur passe' : 'sans TRUST_PROXY, tout le monde est bloqué');
    close();
  }
});

test('« Connexion automatique » : cochée (par défaut) = cookie de 30 jours ; décochée = cookie de session, 12 h au plus', async () => {
  const { call, base, close } = await start();
  await call('/api/auth/setup', { password: 'motdepasse1' });
  const login = async body => {
    const r = await fetch(base + '/api/auth/login', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
    const raw = r.headers.get('set-cookie') || '';
    const value = decodeURIComponent(/session=([^;]*)/.exec(raw)[1]);
    return { status: r.status, raw, left: Number(value.split('.')[0]) - Date.now(), cookie: raw.split(';')[0] };
  };
  const DAY = 24 * 3600 * 1000;
  const auto = await login({ password: 'motdepasse1' }); // champ absent : comme avant, 30 jours
  assert.match(auto.raw, /Max-Age=2592000/);
  assert.ok(auto.left > 29 * DAY && auto.left <= 30 * DAY);
  const on = await login({ password: 'motdepasse1', remember: true });
  assert.match(on.raw, /Max-Age=2592000/);
  const off = await login({ password: 'motdepasse1', remember: false });
  assert.strictEqual(off.status, 200);
  assert.doesNotMatch(off.raw, /Max-Age|Expires/i);   // cookie de session
  assert.match(off.raw, /HttpOnly/);
  assert.ok(off.left > 11 * 3600 * 1000 && off.left <= 12 * 3600 * 1000);
  assert.strictEqual((await call('/api/secret', undefined, off.cookie)).status, 200); // et il fonctionne
  close();
});
