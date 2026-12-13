const { t } = require('./i18n');
const axios = require('axios');
const { findIn, presenceIn, checkSeries } = require('./match');

// Jellyfin 12 n'accepte plus X-Emby-Token : l'en-tête Authorization marche sur toutes les versions.
const mk = (baseUrl, key) => {
  const base = String(baseUrl).replace(/\/+$/, '');
  const headers = { Authorization: `MediaBrowser Token="${key}"`, Accept: 'application/json' };
  return (path, params) => axios.get(`${base}${path}`, { headers, params, timeout: 15000 });
};

// Tous les films ou toutes les séries, avec l'identifiant TMDB connu de Jellyfin. Gardé 60 s en mémoire.
const libCache = new Map();
async function library(baseUrl, key, type) {
  const k = `${baseUrl}|${type}`;
  const hit = libCache.get(k);
  if (hit && Date.now() - hit.t < 60000) return hit.items;
  const r = await mk(baseUrl, key)('/Items', {
    IncludeItemTypes: type === 'tv' ? 'Series' : 'Movie', Recursive: true,
    Fields: 'ProviderIds,OriginalTitle,ProductionYear', EnableTotalRecordCount: false
  });
  const items = (r.data.Items || []).map(m => ({
    ratingKey: m.Id, title: m.Name, originalTitle: m.OriginalTitle, year: m.ProductionYear, tmdb: m.ProviderIds?.Tmdb ? String(m.ProviderIds.Tmdb) : null
  }));
  libCache.set(k, { t: Date.now(), items });
  return items;
}

const find = async (baseUrl, key, { tmdbId, titles, year, type }) => findIn(await library(baseUrl, key, type), { tmdbId, titles, year, type });

// Épisodes réellement présents { saison → [numéros] } : on écarte les épisodes « manquants » que Jellyfin peut afficher,
// et un fichier double (S01E01-E02) compte pour ses deux épisodes.
async function episodes(baseUrl, key, seriesId) {
  const r = await mk(baseUrl, key)(`/Shows/${seriesId}/Episodes`, { IsMissing: false });
  const out = {};
  for (const e of r.data.Items || []) {
    if (e.LocationType === 'Virtual' || !Number.isInteger(e.ParentIndexNumber)) continue;
    const list = out[e.ParentIndexNumber] || (out[e.ParentIndexNumber] = []);
    if (Number.isInteger(e.IndexNumber)) for (let n = e.IndexNumber; n <= Math.max(e.IndexNumber, e.IndexNumberEnd || 0); n++) list.push(n);
  }
  return out;
}

async function check(baseUrl, key, opts) {
  const { titles, year, type, season, episode, expectedEpisodes, tmdbId } = opts;
  try {
    const found = await find(baseUrl, key, { tmdbId, titles, year, type });
    if (!found) return { present: false, available: false, detail: type === 'tv' ? t('Série absente de {srv}') : t('Pas sur {srv}') };
    if (type !== 'tv') return { present: true, ratingKey: found.ratingKey, available: true, detail: t('Film présent sur {srv}') };
    const eps = season ? await episodes(baseUrl, key, found.ratingKey) : {};
    return { present: true, ...checkSeries({ found, eps, season, episode, expectedEpisodes }, t) };
  } catch (e) {
    throw new Error(t('Erreur {srv} : {msg}', { msg: e.message }));
  }
}

// Épisodes présents pour chaque saison d'une série : { present, seasons: { 1: 8, 2: 3 } }
async function seasonsOnServer(baseUrl, key, titles, tmdbId) {
  const found = await find(baseUrl, key, { tmdbId, titles, type: 'tv' });
  if (!found) return { present: false, seasons: {} };
  const eps = await episodes(baseUrl, key, found.ratingKey);
  const seasons = {};
  for (const [n, list] of Object.entries(eps)) if (Number(n) > 0) seasons[n] = new Set(list).size;
  return { present: true, ratingKey: found.ratingKey, seasons };
}

async function presence(baseUrl, key, items) {
  const [movies, shows] = await Promise.all([library(baseUrl, key, 'movie'), library(baseUrl, key, 'tv')]);
  return presenceIn(movies, shows, items);
}

// Test de connexion : /System/Info exige une clé valide et donne le nom et la version du serveur.
async function ping(baseUrl, key) {
  try {
    const r = await mk(baseUrl, key)('/System/Info');
    return `${r.data.ServerName || 'Jellyfin'} ${r.data.Version || ''}`.trim();
  } catch (e) {
    if (e.response && (e.response.status === 401 || e.response.status === 403)) throw new Error(t('Jellyfin refuse cette clé API (⚙️ Réglages).'));
    if (['ECONNREFUSED', 'ENOTFOUND', 'ETIMEDOUT', 'ECONNABORTED', 'EHOSTUNREACH'].includes(e.code)) throw new Error(t('Jellyfin injoignable ({url}) : vérifiez l\'adresse.', { url: baseUrl }));
    throw new Error(t('Erreur Jellyfin : {msg}', { msg: e.message }));
  }
}

module.exports = { ping, presence, check, seasonsOnServer };
