const { t } = require('./i18n');
// Mot de passe unique pour l'interface. Trois façons de l'obtenir :
//  - APP_PASSWORD (variable d'environnement) ;
//  - sinon, au premier lancement, on propose simplement de choisir son mot de passe. Depuis le réseau local (adresse
//    privée, sans proxy devant), aucun code n'est demandé. Depuis Internet ou derrière un proxy, un code d'installation
//    affiché dans les journaux du conteneur est exigé : le premier venu ne devient pas propriétaire de l'application ;
//  - AUTH=off pour désactiver (si un proxy d'authentification est déjà devant l'application).
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const SESSION_MS = 30 * 24 * 3600 * 1000;
const MAX_FAILS = 5;
const LOCK_MS = 15 * 60 * 1000;
const MIN_LENGTH = 8;
const OPEN = new Set(['/api/auth/status', '/api/auth/setup', '/api/auth/login', '/api/auth/logout']);

// Adresse du réseau local : boucle locale, réseaux privés (10/8, 172.16/12, 192.168/16), lien local, IPv6 privé.
function isPrivateIp(ip) {
  const a = String(ip || '').replace(/^::ffff:/i, '').toLowerCase();
  if (/^\d+\.\d+\.\d+\.\d+$/.test(a)) {
    const [x, y] = a.split('.').map(Number);
    return x === 127 || x === 10 || (x === 172 && y >= 16 && y <= 31) || (x === 192 && y === 168) || (x === 169 && y === 254);
  }
  return a === '::1' || /^f[cd][0-9a-f]{2}:/.test(a) || /^fe[89ab][0-9a-f]:/.test(a);
}
// Une requête qui passe par un proxy ou un tunnel (Cloudflare, nginx, Traefik…) peut venir d'Internet même si elle arrive d'une adresse privée.
const PROXY_HEADERS = ['x-forwarded-for', 'x-forwarded-host', 'x-real-ip', 'forwarded', 'cf-connecting-ip', 'cf-ray', 'true-client-ip'];
const isLocal = req => isPrivateIp(req.socket && req.socket.remoteAddress) && isPrivateIp(req.ip) && !PROXY_HEADERS.some(h => req.headers[h]);

const sha = s => crypto.createHash('sha256').update(String(s)).digest();
const same = (a, b) => crypto.timingSafeEqual(sha(a), sha(b)); // compare des empreintes : longueur et durée constantes

function createAuth({ file = process.env.AUTH_FILE || '/data/auth.json', envPassword = process.env.APP_PASSWORD, disabled = process.env.AUTH === 'off' } = {}) {
  let state = {};
  try { state = JSON.parse(fs.readFileSync(file, 'utf8')); } catch (e) { /* premier lancement */ }
  const save = () => {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, JSON.stringify(state), { mode: 0o600 });
  };
  if (!state.secret) { state.secret = crypto.randomBytes(32).toString('hex'); if (!disabled) { try { save(); } catch (e) { /* lecture seule */ } } }

  const setUp = () => !!(envPassword || state.hash);
  const setupCode = crypto.randomBytes(4).toString('hex').toUpperCase();
  const fails = new Map(); // adresse → { n, until }

  const hash = (password, salt) => crypto.scryptSync(password, salt, 64).toString('hex');
  const passwordOk = password => {
    if (envPassword) return same(password, envPassword);
    if (!state.hash) return false;
    return crypto.timingSafeEqual(Buffer.from(hash(password, state.salt), 'hex'), Buffer.from(state.hash, 'hex'));
  };
  const sign = payload => crypto.createHmac('sha256', state.secret).update(payload).digest('hex');
  const token = () => { const exp = String(Date.now() + SESSION_MS); return `${exp}.${sign(exp)}`; };
  const valid = tok => {
    const [exp, mac] = String(tok || '').split('.');
    if (!exp || !mac || Number(exp) < Date.now()) return false;
    const good = sign(exp);
    return mac.length === good.length && crypto.timingSafeEqual(Buffer.from(mac), Buffer.from(good));
  };
  const cookieOf = req => {
    const m = /(?:^|;\s*)session=([^;]+)/.exec(req.headers.cookie || '');
    return m ? decodeURIComponent(m[1]) : '';
  };
  const secure = req => req.secure || String(req.headers['x-forwarded-proto'] || '').split(',')[0].trim() === 'https';
  const give = (req, res) => {
    res.setHeader('Set-Cookie', `session=${encodeURIComponent(token())}; HttpOnly; SameSite=Lax; Path=/; Max-Age=${SESSION_MS / 1000}${secure(req) ? '; Secure' : ''}`);
  };
  const locked = ip => { const f = fails.get(ip); return !!f && f.until > Date.now(); };
  const failed = ip => {
    const f = fails.get(ip) || { n: 0, until: 0 };
    f.n += 1;
    if (f.n >= MAX_FAILS) { f.until = Date.now() + LOCK_MS; f.n = 0; }
    fails.set(ip, f);
  };
  const tooMany = res => res.status(429).json({ error: t('Trop d\'essais : réessayez dans 15 minutes.') });

  return {
    disabled, setupCode, isSetUp: setUp,
    authed: req => disabled || (setUp() && valid(cookieOf(req))),

    // Bloque tout /api sauf l'identification elle-même.
    guard(req, res, next) {
      if (disabled || OPEN.has(req.path) || !req.path.startsWith('/api/')) return next();
      if (setUp() && valid(cookieOf(req))) return next();
      res.status(401).json({ error: t('Connexion requise'), setup: !setUp() });
    },

    routes(app) {
      app.get('/api/auth/status', (req, res) => res.json({ disabled, setup: !disabled && !setUp(), needCode: !isLocal(req), authed: this.authed(req), fixedPassword: !!envPassword }));

      app.post('/api/auth/setup', (req, res) => {
        if (disabled || setUp()) return res.status(409).json({ error: t('Le mot de passe est déjà défini.') });
        if (locked(req.ip)) return tooMany(res);
        const { code, password } = req.body || {};
        if (!isLocal(req) && !same(String(code || '').trim().toUpperCase(), setupCode)) { failed(req.ip); return res.status(403).json({ error: t('Code d\'installation incorrect (voir les journaux du conteneur).') }); }
        if (typeof password !== 'string' || password.length < MIN_LENGTH) return res.status(400).json({ error: t('Mot de passe trop court ({n} caractères minimum).', { n: MIN_LENGTH }) });
        state.salt = crypto.randomBytes(16).toString('hex');
        state.hash = hash(password, state.salt);
        state.secret = crypto.randomBytes(32).toString('hex');
        try { save(); } catch (e) { return res.status(500).json({ error: t('Écriture impossible : {msg}', { msg: e.message }) }); }
        give(req, res);
        res.json({ ok: true });
      });

      app.post('/api/auth/login', (req, res) => {
        if (disabled) return res.json({ ok: true });
        if (!setUp()) return res.status(409).json({ error: t('Aucun mot de passe défini.') });
        if (locked(req.ip)) return tooMany(res);
        const { password } = req.body || {};
        if (typeof password !== 'string' || !passwordOk(password)) { failed(req.ip); return res.status(401).json({ error: t('Mot de passe incorrect.') }); }
        fails.delete(req.ip);
        give(req, res);
        res.json({ ok: true });
      });

      app.post('/api/auth/logout', (req, res) => {
        res.setHeader('Set-Cookie', 'session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0');
        res.json({ ok: true });
      });

      // Protégé par guard(), comme le reste.
      app.post('/api/password', (req, res) => {
        if (envPassword) return res.status(400).json({ error: t('Le mot de passe est fixé par APP_PASSWORD.') });
        const { current, password } = req.body || {};
        if (locked(req.ip)) return tooMany(res);
        if (typeof current !== 'string' || !passwordOk(current)) { failed(req.ip); return res.status(403).json({ error: t('Mot de passe actuel incorrect.') }); }
        if (typeof password !== 'string' || password.length < MIN_LENGTH) return res.status(400).json({ error: t('Mot de passe trop court ({n} caractères minimum).', { n: MIN_LENGTH }) });
        state.salt = crypto.randomBytes(16).toString('hex');
        state.hash = hash(password, state.salt);
        state.secret = crypto.randomBytes(32).toString('hex'); // déconnecte les autres appareils
        try { save(); } catch (e) { return res.status(500).json({ error: t('Écriture impossible : {msg}', { msg: e.message }) }); }
        give(req, res);
        res.json({ ok: true });
      });
    }
  };
}

module.exports = { createAuth, MIN_LENGTH, isPrivateIp };
