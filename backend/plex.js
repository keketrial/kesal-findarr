const { t } = require('./i18n');
const axios = require('axios');

const { findIn, presenceIn, checkSeries } = require('./match');

const mk = (baseUrl, token) => {
  const headers = { 'X-Plex-Token': token, 'Accept': 'application/json' };
  return (path, params) => axios.get(`${baseUrl}${path}`, { headers, params, timeout: 15000 });
};

// Contenu de toutes les bibliothèques d'un type, avec l'identifiant TMDB que Plex connaît pour chaque fiche.
// Gardé 60 s en mémoire : une seule requête par bibliothèque au lieu d'une par recherche.
const libCache = new Map();
async function library(baseUrl, token, type) {
  const key = `${baseUrl}|${type}`;
  const hit = libCache.get(key);
  if (hit && Date.now() - hit.t < 60000) return hit.items;
  const get = mk(baseUrl, token);
  const sections = ((await get('/library/sections')).data.MediaContainer.Directory || [])
    .filter(s => s.type === (type === 'tv' ? 'show' : 'movie'));
  const items = [];
  for (const section of sections) {
    const all = (await get(`/library/sections/${section.key}/all`, { includeGuids: 1 })).data.MediaContainer.Metadata || [];
    for (const m of all) {
      const g = (m.Guid || []).map(x => x.id).find(id => id.startsWith('tmdb://'));
      items.push({ ratingKey: m.ratingKey, title: m.title, originalTitle: m.originalTitle, year: m.year, tmdb: g ? g.slice(7) : null });
    }
  }
  libCache.set(key, { t: Date.now(), items });
  return items;
}

// Retrouve la fiche Plex (identifiant TMDB, sinon titre).
async function find(baseUrl, token, { tmdbId, titles, year, type }) {
  return findIn(await library(baseUrl, token, type), { tmdbId, titles, year, type });
}

async function check(baseUrl, token, opts) {
  const r = await check0(baseUrl, token, opts);
  return { present: r.present ?? true, ...r };
}

async function check0(baseUrl, token, opts) {
  const { titles, year, type, season, episode, expectedEpisodes, tmdbId } = opts;
  const get = mk(baseUrl, token);
  try {
    const found = await find(baseUrl, token, { tmdbId, titles, year, type });
    if (!found) return { available: false, present: false, detail: type === 'tv' ? t('Série absente de {srv}') : t('Pas sur {srv}') };
    if (type !== 'tv') return { ratingKey: found.ratingKey, available: true, detail: t('Film présent sur {srv}') };
    // Numéros réels des épisodes présents de la saison demandée (le nombre seul ne dit pas LESQUELS manquent).
    const eps = {};
    if (season) {
      const seasons = (await get(`/library/metadata/${found.ratingKey}/children`)).data.MediaContainer.Metadata || [];
      const s = seasons.find(x => x.index === Number(season));
      if (s) eps[season] = ((await get(`/library/metadata/${s.ratingKey}/children`)).data.MediaContainer.Metadata || []).map(e => e.index).filter(Number.isInteger);
    }
    return checkSeries({ found, eps, season, episode, expectedEpisodes }, t);
  } catch (e) {
    throw new Error(t('Erreur {srv} : {msg}', { msg: e.message }));
  }
}

// Épisodes présents sur Plex pour chaque saison d'une série : { present, seasons: { 1: 8, 2: 3 } }
async function seasonsOnPlex(baseUrl, token, titles, tmdbId) {
  const found = await find(baseUrl, token, { tmdbId, titles, type: 'tv' });
  if (!found) return { present: false, seasons: {} };
  const get = mk(baseUrl, token);
  const kids = (await get(`/library/metadata/${found.ratingKey}/children`)).data.MediaContainer.Metadata || [];
  const seasons = {};
  kids.forEach(k => { if (k.index > 0) seasons[k.index] = k.leafCount || 0; });
  return { present: true, ratingKey: found.ratingKey, seasons };
}

// Identifiant du serveur Plex (nécessaire pour construire un lien direct vers une fiche).
async function identity(baseUrl, token) {
  const r = await axios.get(`${baseUrl}/identity`, { headers: { 'X-Plex-Token': token, 'Accept': 'application/json' }, timeout: 8000 });
  return r.data.MediaContainer.machineIdentifier;
}

// Présence simple (oui / non + lien) d'une longue liste de films et séries : une seule lecture de la bibliothèque.
async function presence(baseUrl, token, items) {
  const [movies, shows] = await Promise.all([library(baseUrl, token, 'movie'), library(baseUrl, token, 'tv')]);
  return presenceIn(movies, shows, items);
}

// Test de connexion : le token est vérifié en lisant les bibliothèques (l'adresse /identity ne le demande pas).
async function ping(baseUrl, token) {
  try {
    const r = await mk(baseUrl, token)('/library/sections');
    const n = (r.data.MediaContainer.Directory || []).length;
    return t(n > 1 ? '{n} bibliothèques' : '{n} bibliothèque', { n });
  } catch (e) {
    if (e.response && e.response.status === 401) throw new Error(t('Plex refuse ce token (⚙️ Réglages).'));
    if (['ECONNREFUSED', 'ENOTFOUND', 'ETIMEDOUT', 'ECONNABORTED', 'EHOSTUNREACH'].includes(e.code)) throw new Error(t('Plex injoignable ({url}) : vérifiez l\'adresse.', { url: baseUrl }));
    throw new Error(t('Erreur Plex : {msg}', { msg: e.message }));
  }
}

module.exports = { ping, presence, check, seasonsOnPlex, identity };
