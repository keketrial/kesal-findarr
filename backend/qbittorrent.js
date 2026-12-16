const { t } = require('./i18n');
const axios = require('axios');
const crypto = require('crypto');
const FormData = require('form-data');

const DEFAULT_CATEGORY = 'arr';
let sidCookie = null;

async function login(baseUrl, username, password) {
  try {
    const params = new URLSearchParams();
    params.append('username', username);
    params.append('password', password);

    const resp = await axios.post(`${baseUrl}/api/v2/auth/login`, params.toString(), {
      headers: { 'Content-Type': 'application/x-www-form-urlencoded', 'Referer': baseUrl },
      timeout: 10000
    });

    // Succès : « Ok. » (HTTP 200, anciennes versions) ou réponse vide (HTTP 204, versions récentes), avec un cookie de session.
    // Échec : « Fails. » en HTTP 200, sans cookie.
    const body = String(resp.data ?? '').trim();
    const setCookie = resp.headers['set-cookie'];
    if (body !== 'Fails.' && setCookie && setCookie.length > 0) {
      sidCookie = setCookie[0].split(';')[0];
      return true;
    }
    return false;
  } catch (e) {
    if (e.response && e.response.status === 401) throw new Error(t('qBittorrent refuse l\'identifiant ou le mot de passe (⚙️ Réglages).'));
    if (['ECONNREFUSED', 'ENOTFOUND', 'ETIMEDOUT', 'ECONNABORTED', 'EHOSTUNREACH'].includes(e.code)) throw new Error(t('qBittorrent injoignable ({url}) : vérifiez l\'adresse et que son interface web est activée.', { url: baseUrl }));
    throw new Error(t('Erreur login qBittorrent : {msg}', { msg: e.message }));
  }
}

async function ensureLogin(baseUrl, username, password, force = false) {
  if (!baseUrl) throw new Error(t('qBittorrent n\'est pas configuré : renseignez son adresse dans ⚙️ Réglages.'));
  if (force) sidCookie = null;
  if (!sidCookie) {
    const ok = await login(baseUrl, username, password);
    if (!ok) throw new Error(t('Login qBittorrent échoué (identifiants invalides ?)'));
  }
}

// Exécute une requête authentifiée ; si la session a expiré (403), se reconnecte et réessaie une fois.
async function authed(baseUrl, username, password, doRequest) {
  await ensureLogin(baseUrl, username, password);
  try {
    return await doRequest();
  } catch (e) {
    if (e.response && e.response.status === 403) {
      await ensureLogin(baseUrl, username, password, true);
      return await doRequest();
    }
    throw e;
  }
}

// Empreinte (infohash) d'un .torrent : SHA-1 du dictionnaire « info », tel qu'écrit dans le fichier.
function infoHash(buf) {
  const end = i => {
    if (buf[i] === 0x69) return buf.indexOf(0x65, i) + 1;                 // entier : i…e
    if (buf[i] === 0x6c || buf[i] === 0x64) {                             // liste ou dictionnaire
      let j = i + 1;
      while (j < buf.length && buf[j] !== 0x65) j = end(j);
      return j + 1;
    }
    const colon = buf.indexOf(0x3a, i);                                   // chaîne : longueur:contenu
    const next = colon + 1 + Number(buf.toString('latin1', i, colon));
    if (colon < 0 || !(next > colon)) throw new Error(t('fichier .torrent illisible'));
    return next;
  };
  let i = 1;
  while (i < buf.length && buf[i] !== 0x65) {
    const keyEnd = end(i);
    const valueEnd = end(keyEnd);
    if (buf.toString('latin1', i, keyEnd) === '4:info') return crypto.createHash('sha1').update(buf.subarray(keyEnd, valueEnd)).digest('hex');
    i = valueEnd;
  }
  return null;
}

// Le torrent est-il déjà dans qBittorrent (quelle que soit sa catégorie) ?
async function isPresent(baseUrl, username, password, buffer) {
  const hash = infoHash(buffer);
  if (!hash) return false;
  const resp = await authed(baseUrl, username, password, () =>
    axios.get(`${baseUrl}/api/v2/torrents/info`, {
      params: { hashes: hash },
      headers: { 'Cookie': sidCookie, 'Referer': baseUrl },
      timeout: 10000
    })
  );
  return (resp.data || []).length > 0;
}

// Renvoie 'added', 'duplicate' (déjà dans qBittorrent) ou false (fichier refusé).
async function addItem(baseUrl, username, password, buffer, filename, savepath, category = DEFAULT_CATEGORY) {
  try {
    const resp = await authed(baseUrl, username, password, () => {
      // Le formulaire est reconstruit à chaque essai (un flux ne se relit pas).
      const form = new FormData();
      form.append('torrents', buffer, { filename, contentType: 'application/x-bittorrent' });
      form.append('savepath', savepath);
      form.append('category', category || DEFAULT_CATEGORY);
      form.append('paused', 'false');
      return axios.post(`${baseUrl}/api/v2/torrents/add`, form, {
        headers: { ...form.getHeaders(), 'Cookie': sidCookie, 'Referer': baseUrl },
        maxContentLength: 100 * 1024 * 1024,
        timeout: 30000
      });
    });
    // qBittorrent répond "Fails." en 200 si le fichier est refusé.
    if (resp.status >= 200 && resp.status < 300 && !String(resp.data).includes('Fails')) return 'added';
    return (await isPresent(baseUrl, username, password, buffer)) ? 'duplicate' : false;
  } catch (e) {
    // qBittorrent récent répond 409 quand rien n'a été ajouté, le plus souvent parce qu'il l'a déjà.
    if (e.response && e.response.status === 409) {
      if (await isPresent(baseUrl, username, password, buffer).catch(() => false)) return 'duplicate';
      throw new Error(t('qBittorrent a refusé ce torrent (erreur 409)'));
    }
    throw new Error(t('Erreur ajout à qBittorrent : {msg}', { msg: e.message }));
  }
}

// Un téléchargement terminé reste affiché un moment (pour voir qu'il est fini), puis disparaît de la liste.
const FINISHED_VISIBLE_MS = (Number(process.env.FINISHED_VISIBLE_MIN) || 15) * 60 * 1000;

async function getActiveItems(baseUrl, username, password, category = DEFAULT_CATEGORY) {
  try {
    const resp = await authed(baseUrl, username, password, () =>
      axios.get(`${baseUrl}/api/v2/torrents/info`, {
        params: { category: category || DEFAULT_CATEGORY },
        headers: { 'Cookie': sidCookie, 'Referer': baseUrl },
        timeout: 10000
      })
    );
    const now = Date.now();
    return (resp.data || [])
      .filter(t => t.progress < 1 || (t.completion_on > 0 && now - t.completion_on * 1000 < FINISHED_VISIBLE_MS))
      .map(t => ({
        name: t.name,
        hash: t.hash,
        progress: t.progress,
        completed: t.progress >= 1,
        dlspeed: t.dlspeed,
        size: t.size,
        eta: t.eta
      }));
  } catch (e) {
    throw new Error(t('Erreur état qBittorrent : {msg}', { msg: e.message }));
  }
}

// Test de connexion : identifiants valides, puis version de qBittorrent.
async function ping(baseUrl, username, password) {
  if (!baseUrl) throw new Error(t('qBittorrent n\'est pas configuré : renseignez son adresse dans ⚙️ Réglages.'));
  sidCookie = null; // on repart d'une session neuve : c'est bien les identifiants saisis qui sont testés
  await ensureLogin(baseUrl, username, password);
  const r = await axios.get(`${baseUrl}/api/v2/app/version`, { headers: { 'Cookie': sidCookie, 'Referer': baseUrl }, timeout: 10000 });
  return String(r.data || '').trim();
}

module.exports = { ping, addItem, getActiveItems, infoHash };
