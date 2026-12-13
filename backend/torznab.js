const { t } = require('./i18n');
// Client Torznab (le protocole des indexeurs lus par Prowlarr / Jackett / Sonarr / Radarr) :
//   recherche : GET {URL}/api?t=search|movie|tvsearch&q=...&apikey=CLE   → flux RSS/XML
//   fichier   : le <link> de chaque résultat (contient déjà la clé)
const axios = require('axios');
const crypto = require('crypto');
const { XMLParser } = require('fast-xml-parser');

const parser = new XMLParser({
  ignoreAttributes: false,
  attributeNamePrefix: '@_',
  isArray: name => name === 'item' || name === 'torznab:attr'
});

// id (court, côté navigateur) → lien de téléchargement + nom. Le navigateur ne fournit jamais d'URL : pas de SSRF.
const links = new Map();
const MAX_LINKS = 3000;

let NAME = 'Indexeur';
const configure = o => { if (o && o.name) NAME = o.name; };

// Messages clairs plutôt qu'une erreur technique quand l'indexeur n'est pas encore réglé.
const needConfig = (baseUrl, token) => {
  if (!baseUrl || !token) throw new Error(t('{site} n\'est pas configuré : renseignez son adresse et sa clé API dans ⚙️ Réglages.', { site: NAME }));
};

const pad = n => String(n).padStart(2, '0');
const api = baseUrl => `${baseUrl.replace(/\/+$/, '')}/api`;

function authError(e) {
  return e.response && (e.response.status === 401 || e.response.status === 403);
}

function unreachable(baseUrl, e) {
  return ['ECONNREFUSED', 'ENOTFOUND', 'ETIMEDOUT', 'ECONNABORTED'].includes(e.code) || /ECONNREFUSED|ENOTFOUND/.test(e.message)
    ? new Error(t('{site} injoignable ({url}) : vérifiez l\'adresse (le domaine est peut-être bloqué par votre DNS).', { site: NAME, url: baseUrl }))
    : null;
}

// Les indexeurs limitent le rythme des demandes (429) : on patiente puis on réessaie, au lieu d'échouer tout de suite.
const tooManyMessage = () => t('{site} limite les demandes (trop rapprochées) : réessayez dans une minute.', { site: NAME });
const tooMany = e => e.response && e.response.status === 429;
async function patient(request) {
  for (let attempt = 0; ; attempt++) {
    try { return await request(); }
    catch (e) {
      const asked = Number(e.response?.headers?.['retry-after']);
      const wait = asked > 0 ? asked : 5 * (attempt + 1);
      if (!tooMany(e) || attempt >= 2 || wait > 30) throw e;
      await new Promise(r => setTimeout(r, wait * 1000));
    }
  }
}

async function query(baseUrl, token, params) { return queryPage(baseUrl, token, params, 0); }

async function queryPage(baseUrl, token, params, offset) {
  const resp = await patient(() => axios.get(api(baseUrl), {
    params: { ...params, apikey: token, limit: 100, offset, extended: 1 },
    headers: { 'Accept': 'application/xml,text/xml,*/*', 'Authorization': `Bearer ${token}` },
    responseType: 'text',
    transformResponse: r => r,
    timeout: 20000
  }));
  const xml = parser.parse(resp.data);
  if (xml.error) {
    const code = Number(xml.error['@_code']);
    const err = new Error(xml.error['@_description'] || t('Erreur Torznab {code}', { code }));
    err.torznabCode = code;
    throw err;
  }
  return xml.rss?.channel?.item || [];
}

function toRelease(item, baseUrl, token) {
  const attrs = {};
  for (const a of item['torznab:attr'] || []) attrs[a['@_name']] = a['@_value'];
  // <enclosure> = le fichier .torrent (API « t=get ») ; <link> n'est que la page web du torrent.
  let link = item.enclosure?.['@_url'] || item.link;
  if (!link) return null;
  try {
    const u = new URL(link, baseUrl);
    if (!u.searchParams.has('apikey')) u.searchParams.set('apikey', token);
    link = u.toString();
  } catch (e) { return null; }

  const id = crypto.createHash('sha1').update(link).digest('hex').slice(0, 16);
  if (links.size >= MAX_LINKS) links.delete(links.keys().next().value);
  links.set(id, { link, name: String(item.title ?? ''), size: Number(attrs.size || item.size || item.enclosure?.['@_length'] || 0) });

  return {
    id,
    name: String(item.title ?? ''),
    size: Number(attrs.size || item.size || item.enclosure?.['@_length'] || 0),
    seeders: Number(attrs.seeders || 0),
    tmdbid: attrs.tmdbid ? String(attrs.tmdbid) : ''
  };
}

// opts : { type: 'movie'|'tv', season, episode, tmdbId }  (tmdbId → recherche exacte, sans texte)
async function searchReleases(baseUrl, token, q, opts = {}) {
  needConfig(baseUrl, token);
  try {
    const tv = opts.type === 'tv';
    let items;
    try {
      const id = opts.tmdbId ? { tmdbid: opts.tmdbId } : { q };
      const params = tv
        ? { t: 'tvsearch', ...id, ...(opts.season ? { season: opts.season } : {}), ...(opts.episode ? { ep: opts.episode } : {}) }
        : { t: 'movie', ...id };
      items = await query(baseUrl, token, params);
      // Saison entière : au-delà de 100 résultats on lit les pages suivantes, sinon des épisodes sembleraient manquer.
      if (tv && opts.season && !opts.episode) {
        for (let page = items, offset = 100; page.length === 100 && offset < 500; offset += 100) {
          page = await queryPage(baseUrl, token, params, offset);
          items = items.concat(page);
        }
      }
    } catch (e) {
      // Fonction spécialisée absente (code 202/203) : recherche générale avec SxxExx dans le texte.
      if (e.torznabCode === 202 || e.torznabCode === 203) {
        const suffix = tv && opts.season ? ` S${pad(opts.season)}${opts.episode ? 'E' + pad(opts.episode) : ''}` : '';
        items = await query(baseUrl, token, { t: 'search', q: `${q}${suffix}` });
      } else throw e;
    }
    return items.map(i => toRelease(i, baseUrl, token)).filter(Boolean);
  } catch (e) {
    if (authError(e) || (e.torznabCode >= 100 && e.torznabCode < 200)) throw new Error(t('Clé API {site} invalide ou expirée', { site: NAME }));
    if (tooMany(e)) throw new Error(tooManyMessage());
    const u = unreachable(baseUrl, e);
    if (u) throw u;
    throw new Error(t('Erreur {site} : {msg}', { site: NAME, msg: e.message }));
  }
}

// Toutes les releases d'une série (toutes saisons) : 100 par page, jusqu'à 1000.
async function listSeries(baseUrl, token, tmdbId) {
  needConfig(baseUrl, token);
  try {
    const out = [];
    for (let offset = 0; offset < 1000; offset += 100) {
      const items = await queryPage(baseUrl, token, { t: 'tvsearch', tmdbid: tmdbId }, offset);
      out.push(...items);
      if (items.length < 100) break;
    }
    return out.map(i => toRelease(i, baseUrl, token)).filter(Boolean);
  } catch (e) {
    if (authError(e) || (e.torznabCode >= 100 && e.torznabCode < 200)) throw new Error(t('Clé API {site} invalide ou expirée', { site: NAME }));
    if (tooMany(e)) throw new Error(tooManyMessage());
    const u = unreachable(baseUrl, e);
    if (u) throw u;
    throw new Error(t('Erreur {site} : {msg}', { site: NAME, msg: e.message }));
  }
}

// Flux des derniers ajouts (le « RSS ») : films (catégories 2xxx) et séries (5xxx), 100 par page.
// Renvoie ce qui est plus récent que `since` ; complete = false si on n'a pas pu remonter jusque-là.
async function latest(baseUrl, token, since) {
  needConfig(baseUrl, token);
  try {
    const out = [];
    for (let page = 0; page < 5; page++) {
      const items = await queryPage(baseUrl, token, { t: 'search', cat: '2000,5000' }, page * 100);
      let reached = items.length < 100;
      for (const i of items) {
        const attrs = {};
        for (const a of i['torznab:attr'] || []) attrs[a['@_name']] = a['@_value'];
        const date = Date.parse(i.pubDate) || 0;
        if (date <= since) { reached = true; continue; }
        const cat = String(attrs.category || i.category || '');
        out.push({ date, tmdbid: attrs.tmdbid ? String(attrs.tmdbid) : '', type: cat.startsWith('5') ? 'tv' : 'movie' });
      }
      if (reached) return { items: out, complete: true };
    }
    return { items: out, complete: false };
  } catch (e) {
    if (authError(e) || (e.torznabCode >= 100 && e.torznabCode < 200)) throw new Error(t('Clé API {site} invalide ou expirée', { site: NAME }));
    if (tooMany(e)) throw new Error(tooManyMessage());
    throw unreachable(baseUrl, e) || new Error(t('Erreur {site} : {msg}', { site: NAME, msg: e.message }));
  }
}

async function getReleaseFile(baseUrl, token, id) {
  needConfig(baseUrl, token);
  const link = links.get(String(id))?.link;
  if (!link) throw new Error(t('Résultat expiré : relancez la recherche puis cliquez sur Récupérer.'));
  try {
    const resp = await patient(() => axios.get(link, {
      headers: { 'Authorization': `Bearer ${token}` },
      responseType: 'arraybuffer',
      timeout: 30000,
      maxRedirects: 5
    }));
    const buf = Buffer.from(resp.data);
    // Un vrai .torrent commence par « d » (bencode) ; sinon c'est une page ou une erreur.
    if (!buf.length || buf[0] !== 0x64) throw new Error(t('la réponse n\'est pas un fichier .torrent'));
    return buf;
  } catch (e) {
    if (authError(e)) throw new Error(t('Clé API {site} invalide ou expirée', { site: NAME }));
    if (tooMany(e)) throw new Error(tooManyMessage());
    const u = unreachable(baseUrl, e);
    if (u) throw u;
    throw new Error(t('Erreur récupération du fichier : {msg}', { msg: e.message }));
  }
}

// Nom et taille d'une release vue récemment (pour l'historique).
const releaseInfo = id => { const r = links.get(String(id)); return r ? { name: r.name, size: r.size } : { name: String(id), size: 0 }; };

// Test de connexion : la fiche « caps » de l'indexeur (sans recherche), qui exige quand même une clé valide.
async function ping(baseUrl, token) {
  needConfig(baseUrl, token);
  try { await query(baseUrl, token, { t: 'caps' }); }
  catch (e) {
    if (authError(e) || (e.torznabCode >= 100 && e.torznabCode < 200)) throw new Error(t('Clé API {site} invalide ou expirée', { site: NAME }));
    const u = unreachable(baseUrl, e);
    if (u) throw u;
    if (e.response && e.response.status === 404) throw new Error(t('{site} : adresse incorrecte (page introuvable). Elle doit se terminer comme celle de Prowlarr : http://prowlarr:9696/1/', { site: NAME }));
    throw new Error(t('Erreur {site} : {msg}', { site: NAME, msg: e.message }));
  }
}

module.exports = { ping, configure, releaseInfo, searchReleases, listSeries, latest, getReleaseFile };
