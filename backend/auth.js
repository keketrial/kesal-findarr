const { t } = require('./i18n');
// Mot de passe unique pour l'interface. Trois façons de l'obtenir :
//  - APP_PASSWORD (variable d'environnement) ;
//  - sinon, au premier lancement, on propose simplement de choisir son mot de passe. Depuis le réseau local (adresse
//    privée, sans proxy devant), aucun code n'est demandé. Depuis Internet ou derrière un proxy, un code d'installation
//    affiché dans les journaux du conteneur est exigé : le premier venu ne devient pas propriétaire de l'application ;
//  - AUTH=off pour désactiver (si un proxy d'authentification est déjà devant l'application).
// Comptes « invités », facultatifs : le propriétaire crée un compte par personne (nom d'utilisateur + mot de passe) dans les
// réglages. Un invité peut chercher et voir ce qui est déjà sur le serveur de médias ; tout le reste est réservé au propriétaire,
// sauf le téléchargement, que le propriétaire accorde compte par compte. Le propriétaire n'a pas de nom : champ laissé vide.
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const SESSION_MS = 30 * 24 * 3600 * 1000; // « Connexion automatique » cochée : le cookie reste 30 jours sur l'appareil
const SHORT_MS = 12 * 3600 * 1000;         // décochée : cookie de session (effacé à la fermeture du navigateur) et 12 h au plus côté serveur
const MAX_FAILS = 5;
const LOCK_MS = 15 * 60 * 1000;
const MIN_LENGTH = 8;
const NAME_MIN = 2, NAME_MAX = 30, MAX_GUESTS = 50;
const OWNER_NAME = 'admin'; // nom réservé : se connecte comme propriétaire, comme un champ laissé vide
const OPEN = new Set(['/api/auth/status', '/api/auth/setup', '/api/auth/login', '/api/auth/logout']);
// Ce qu'un invité peut appeler. Liste blanche : une route ajoutée plus tard reste fermée aux invités tant qu'on ne l'ouvre pas ici.
const GUEST_ALWAYS = [
  ['GET', /^\/api\/config$/],                    // version réduite (voir server.js)
  ['GET', /^\/api\/tmdb\//],
  ['POST', /^\/api\/media\/(presence|batch)$/],
  ['GET', /^\/api\/media\/(info|check)$/],
  ['GET', /^\/api\/series\/overview$/],         // sans interroger l'indexeur si le téléchargement leur est fermé
  ['POST', /^\/api\/requests$/],                 // « faire une demande » (validée côté serveur)
  ['GET', /^\/api\/requests\/mine$/],            // leurs propres demandes
  ['GET', /^\/api\/mylist$/], ['POST', /^\/api\/mylist$/], ['DELETE', /^\/api\/mylist\/(movie|tv)\/\d{1,10}$/] // leur liste « à voir »
];
const GUEST_DOWNLOAD = [['GET', /^\/api\/search$/], ['POST', /^\/api\/download$/], ['GET', /^\/api\/qbit\/status$/]];
const allowed = (list, req) => list.some(([m, re]) => m === req.method && re.test(req.path));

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

// onGuestRemoved(id) : appelé quand le propriétaire supprime un invité (pour effacer ce qui lui appartient ailleurs).
function createAuth({ file = process.env.AUTH_FILE || '/data/auth.json', envPassword = process.env.APP_PASSWORD, disabled = process.env.AUTH === 'off', onGuestRemoved } = {}) {
  let state = {};
  try { state = JSON.parse(fs.readFileSync(file, 'utf8')); } catch (e) { /* premier lancement */ }
  const save = () => {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, JSON.stringify(state), { mode: 0o600 });
  };
  if (!Array.isArray(state.guests)) state.guests = []; // { id, name, salt, hash, gen, download, created }
  if (!state.secret) { state.secret = crypto.randomBytes(32).toString('hex'); if (!disabled) { try { save(); } catch (e) { /* lecture seule */ } } }

  const setUp = () => !!(envPassword || state.hash);
  const setupCode = crypto.randomBytes(4).toString('hex').toUpperCase();
  const fails = new Map(); // adresse → { n, until }

  const hash = (password, salt) => crypto.scryptSync(password, salt, 64).toString('hex');
  const matches = (password, salt, hex) => crypto.timingSafeEqual(Buffer.from(hash(password, salt), 'hex'), Buffer.from(hex, 'hex'));
  const passwordOk = password => {
    if (envPassword) return same(password, envPassword);
    if (!state.hash) return false;
    return matches(password, state.salt, state.hash);
  };
  // Invités : noms comparés sans tenir compte de la casse ni des espaces en trop.
  const norm = v => String(v || '').normalize('NFC').trim().replace(/\s+/g, ' ');
  const nameKey = v => norm(v).toLowerCase();
  const findGuest = name => state.guests.find(g => nameKey(g.name) === nameKey(name));
  const guestById = id => state.guests.find(g => g.id === id);
  const guestOk = (g, password) => matches(password, g.salt, g.hash);
  const anyGuestHas = password => state.guests.some(g => guestOk(g, password));
  let dummy = null; // nom inconnu : on calcule quand même un hachage, pour ne pas révéler quels noms existent par le temps de réponse
  const fakeCheck = password => { if (!dummy) { const salt = crypto.randomBytes(16).toString('hex'); dummy = { salt, hex: hash('x', salt) }; } matches(password, dummy.salt, dummy.hex); return false; };

  const sign = payload => crypto.createHmac('sha256', state.secret).update(payload).digest('hex');
  const macOk = (payload, mac) => { const good = sign(payload); return mac.length === good.length && crypto.timingSafeEqual(Buffer.from(mac), Buffer.from(good)); };
  // Session propriétaire : « échéance.signature » ; session invité : « échéance.id.version.signature » (la version d'un compte
  // change avec son mot de passe, et un compte supprimé n'existe plus : ses sessions tombent).
  const token = (guest, ms = SESSION_MS) => {
    const exp = String(Date.now() + ms);
    if (!guest) return `${exp}.${sign(exp)}`;
    const p = `${exp}.${guest.id}.${guest.gen}`;
    return `${p}.${sign(p)}`;
  };
  // { role: 'admin' } | { role: 'guest', guest } | null
  const whoOfToken = tok => {
    const parts = String(tok || '').split('.');
    if (!(Number(parts[0]) >= Date.now())) return null;
    if (parts.length === 2) return parts[1] && macOk(parts[0], parts[1]) ? { role: 'admin' } : null;
    if (parts.length === 4 && parts[3]) {
      const g = guestById(parts[1]);
      if (!g || String(g.gen) !== parts[2]) return null;
      return macOk(parts.slice(0, 3).join('.'), parts[3]) ? { role: 'guest', guest: g } : null;
    }
    return null;
  };
  const cookieOf = req => {
    const m = /(?:^|;\s*)session=([^;]+)/.exec(req.headers.cookie || '');
    return m ? decodeURIComponent(m[1]) : '';
  };
  const secure = req => req.secure || String(req.headers['x-forwarded-proto'] || '').split(',')[0].trim() === 'https';
  // remember = false : cookie sans date de fin (le navigateur l'oublie en se fermant) et valable 12 h seulement côté serveur.
  const give = (req, res, guest, remember = true) => {
    const age = remember ? `; Max-Age=${SESSION_MS / 1000}` : '';
    res.setHeader('Set-Cookie', `session=${encodeURIComponent(token(guest, remember ? SESSION_MS : SHORT_MS))}; HttpOnly; SameSite=Lax; Path=/${age}${secure(req) ? '; Secure' : ''}`);
  };
  const locked = ip => { const f = fails.get(ip); return !!f && f.until > Date.now(); };
  const failed = ip => {
    const f = fails.get(ip) || { n: 0, until: 0 };
    f.n += 1;
    if (f.n >= MAX_FAILS) { f.until = Date.now() + LOCK_MS; f.n = 0; }
    fails.set(ip, f);
  };
  const tooMany = res => res.status(429).json({ error: t('Trop d\'essais : réessayez dans 15 minutes.') });

  const who = req => (disabled ? { role: 'admin' } : setUp() ? whoOfToken(cookieOf(req)) : null);
  const roleOf = req => { const w = who(req); return w ? w.role : null; };
  const canDownload = w => !!w && (w.role === 'admin' || !!w.guest.download);
  const denied = (res, error) => res.status(403).json({ error, access: true });
  // Ces routes sont enregistrées avant guard() : elles se protègent elles-mêmes.
  const ownerOnly = (req, res, next) => {
    const role = roleOf(req);
    if (role === 'admin') return next();
    if (!role) return res.status(401).json({ error: t('Connexion requise'), setup: !setUp() });
    denied(res, t('Réservé au propriétaire de l\'application.'));
  };

  const publicGuest = g => ({ id: g.id, name: g.name, download: !!g.download, created: g.created });
  const guestList = () => state.guests.map(publicGuest);
  // Enregistre ; en cas d'échec, remet la liste des invités comme elle était.
  const persist = (res, before) => {
    try { save(); return true; } catch (e) {
      state.guests = before;
      res.status(500).json({ error: t('Écriture impossible : {msg}', { msg: e.message }) });
      return false;
    }
  };
  const checkPassword = (res, password) => {
    if (typeof password !== 'string' || password.length < MIN_LENGTH) { res.status(400).json({ error: t('Mot de passe trop court ({n} caractères minimum).', { n: MIN_LENGTH }) }); return false; }
    if (passwordOk(password)) { res.status(400).json({ error: t('Le mot de passe d\'un invité doit être différent du vôtre.') }); return false; }
    return true;
  };
  const newSecret = password => { const salt = crypto.randomBytes(16).toString('hex'); return { salt, hash: hash(password, salt) }; };

  return {
    disabled, setupCode, isSetUp: setUp, roleOf,
    authed: req => !!who(req),

    // Bloque tout /api sauf l'identification elle-même ; un invité n'accède qu'à la liste blanche ci-dessus.
    guard(req, res, next) {
      if (disabled) { req.role = 'admin'; return next(); }
      if (OPEN.has(req.path) || !req.path.startsWith('/api/')) return next();
      const w = who(req);
      if (!w) return res.status(401).json({ error: t('Connexion requise'), setup: !setUp() });
      req.role = w.role; req.guest = w.guest || null;
      if (w.role === 'admin' || allowed(GUEST_ALWAYS, req)) return next();
      if (allowed(GUEST_DOWNLOAD, req)) return w.guest.download ? next() : denied(res, t('Le téléchargement n\'est pas autorisé pour ce compte.'));
      denied(res, t('Réservé au propriétaire de l\'application.'));
    },

    routes(app) {
      app.get('/api/auth/status', (req, res) => {
        const w = who(req);
        res.json({ disabled, setup: !disabled && !setUp(), needCode: !isLocal(req), authed: !!w, role: w ? w.role : null, user: w && w.guest ? w.guest.name : null, canDownload: canDownload(w), guests: state.guests.length > 0, fixedPassword: !!envPassword });
      });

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

      // Sans nom (ou « admin ») : propriétaire. Avec un nom : le compte invité de ce nom.
      app.post('/api/auth/login', (req, res) => {
        if (disabled) return res.json({ ok: true });
        if (!setUp()) return res.status(409).json({ error: t('Aucun mot de passe défini.') });
        if (locked(req.ip)) return tooMany(res);
        const { user, password, remember } = req.body || {};
        const name = typeof user === 'string' ? norm(user) : '';
        let ok = false, guest = null;
        if (typeof password === 'string') {
          if (!name || nameKey(name) === OWNER_NAME) ok = passwordOk(password);
          else { guest = findGuest(name) || null; ok = guest ? guestOk(guest, password) : fakeCheck(password); }
        }
        if (!ok) { failed(req.ip); return res.status(401).json({ error: name ? t('Identifiant ou mot de passe incorrect.') : t('Mot de passe incorrect.') }); }
        fails.delete(req.ip);
        give(req, res, guest, remember !== false); // « Connexion automatique » : activée sauf demande contraire
        res.json({ ok: true, role: guest ? 'guest' : 'admin' });
      });

      app.post('/api/auth/logout', (req, res) => {
        res.setHeader('Set-Cookie', 'session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0');
        res.json({ ok: true });
      });

      // Ces routes sont enregistrées avant guard() : elles se protègent elles-mêmes (ownerOnly).
      app.post('/api/password', ownerOnly, (req, res) => {
        if (envPassword) return res.status(400).json({ error: t('Le mot de passe est fixé par APP_PASSWORD.') });
        const { current, password } = req.body || {};
        if (locked(req.ip)) return tooMany(res);
        if (typeof current !== 'string' || !passwordOk(current)) { failed(req.ip); return res.status(403).json({ error: t('Mot de passe actuel incorrect.') }); }
        if (typeof password !== 'string' || password.length < MIN_LENGTH) return res.status(400).json({ error: t('Mot de passe trop court ({n} caractères minimum).', { n: MIN_LENGTH }) });
        if (anyGuestHas(password)) return res.status(400).json({ error: t('Ce mot de passe est déjà celui d\'un invité : choisissez-en un autre.') });
        state.salt = crypto.randomBytes(16).toString('hex');
        state.hash = hash(password, state.salt);
        state.secret = crypto.randomBytes(32).toString('hex'); // déconnecte les autres appareils (invités compris)
        try { save(); } catch (e) { return res.status(500).json({ error: t('Écriture impossible : {msg}', { msg: e.message }) }); }
        give(req, res);
        res.json({ ok: true });
      });

      // Comptes invités (propriétaire seulement).
      app.get('/api/auth/guests', ownerOnly, (req, res) => res.json({ guests: guestList() }));

      app.post('/api/auth/guests', ownerOnly, (req, res) => {
        if (disabled) return res.status(400).json({ error: t('Sans mot de passe (AUTH=off), il n\'y a pas d\'invités.') });
        const { name: rawName, password, download } = req.body || {};
        const name = norm(rawName);
        if (name.length < NAME_MIN || name.length > NAME_MAX) return res.status(400).json({ error: t('Le nom doit faire entre {min} et {max} caractères.', { min: NAME_MIN, max: NAME_MAX }) });
        if (nameKey(name) === OWNER_NAME || findGuest(name)) return res.status(400).json({ error: t('Ce nom est déjà pris.') });
        if (state.guests.length >= MAX_GUESTS) return res.status(400).json({ error: t('Trop d\'invités ({n} maximum).', { n: MAX_GUESTS }) });
        if (!checkPassword(res, password)) return;
        const before = state.guests;
        state.guests = [...before, { id: crypto.randomBytes(6).toString('hex'), name, ...newSecret(password), gen: 1, download: download === true, created: new Date().toISOString().slice(0, 10) }];
        if (persist(res, before)) res.json({ ok: true, guests: guestList() });
      });

      // Droit de télécharger et/ou nouveau mot de passe (qui déconnecte cet invité).
      app.patch('/api/auth/guests/:id', ownerOnly, (req, res) => {
        const g = guestById(req.params.id);
        if (!g) return res.status(404).json({ error: t('Introuvable') });
        const { download, password } = req.body || {};
        if (password !== undefined && !checkPassword(res, password)) return;
        const before = state.guests;
        state.guests = before.map(x => x !== g ? x : {
          ...g,
          ...(typeof download === 'boolean' ? { download } : {}),
          ...(password !== undefined ? { ...newSecret(password), gen: g.gen + 1 } : {})
        });
        if (persist(res, before)) res.json({ ok: true, guests: guestList() });
      });

      app.delete('/api/auth/guests/:id', ownerOnly, (req, res) => {
        if (!guestById(req.params.id)) return res.status(404).json({ error: t('Introuvable') });
        const before = state.guests;
        state.guests = before.filter(g => g.id !== req.params.id);
        if (persist(res, before)) { if (onGuestRemoved) onGuestRemoved(req.params.id); res.json({ ok: true, guests: guestList() }); }
      });
    },
    guestIds: () => state.guests.map(g => g.id)
  };
}

module.exports = { createAuth, MIN_LENGTH, isPrivateIp };
