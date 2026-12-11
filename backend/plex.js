const { t } = require('./i18n');
const axios = require('axios');

// Compare sans accents, sans casse, sans ponctuation.
const norm = t => String(t || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim();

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

// Retrouve la fiche Plex : d'abord par identifiant TMDB (exact), sinon par titre pour les fiches sans identifiant.
async function find(baseUrl, token, { tmdbId, titles, year, type }) {
  const items = await library(baseUrl, token, type);
  if (tmdbId) {
    const byId = items.find(i => i.tmdb === String(tmdbId));
    if (byId) return byId;
  }
  const wanted = (titles || []).map(norm).filter(Boolean);
  return items.find(m => {
    if (m.tmdb && tmdbId) return false; // Plex l'a identifiée comme autre chose : pas un homonyme
    if (!(wanted.includes(norm(m.title)) || wanted.includes(norm(m.originalTitle)))) return false;
    // Films : l'année (à ±1) évite les faux positifs (remakes).
    return !(type !== 'tv' && year && m.year && Math.abs(Number(m.year) - Number(year)) > 1);
  }) || null;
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
    if (!found) return { available: false, present: false, detail: type === 'tv' ? t('Série absente de Plex') : t('Pas sur Plex') };
    if (type !== 'tv') return { ratingKey: found.ratingKey, available: true, detail: t('Film présent sur Plex') };
    if (!season) return { ratingKey: found.ratingKey, available: true, detail: t('Série présente sur Plex') };

    const seasons = (await get(`/library/metadata/${found.ratingKey}/children`)).data.MediaContainer.Metadata || [];
    const s = seasons.find(x => x.index === Number(season));
    if (!s) return { ratingKey: found.ratingKey, available: false, detail: t('Série présente sur Plex, mais pas la saison {s}', { s: season }) };

    if (episode) {
      const eps = (await get(`/library/metadata/${s.ratingKey}/children`)).data.MediaContainer.Metadata || [];
      const has = eps.some(e => e.index === Number(episode));
      return has
        ? { available: true, detail: t('S{s}E{e} présent sur Plex', { s: season, e: episode }) }
        : { available: false, detail: t('Saison {s} partiellement sur Plex ({n} épisodes), sans l\'épisode {e}', { s: season, n: s.leafCount || 0, e: episode }) };
    }
    // Numéros réels des épisodes présents (le nombre seul ne dit pas LESQUELS manquent).
    const eps = (await get(`/library/metadata/${s.ratingKey}/children`)).data.MediaContainer.Metadata || [];
    const haveEpisodes = [...new Set(eps.map(e => e.index).filter(Number.isInteger))].sort((a, b) => a - b);
    const have = haveEpisodes.length || s.leafCount || 0;
    const total = Number(expectedEpisodes) || 0;
    if (total && have >= total) return { ratingKey: found.ratingKey, available: true, haveEpisodes, detail: t('Saison {s} complète sur Plex ({have}/{total})', { s: season, have, total }) };
    const missing = total ? Array.from({ length: total }, (_, i) => i + 1).filter(n => !haveEpisodes.includes(n)) : [];
    const detail = missing.length
      ? t('Saison {s} : {have}/{total} sur Plex (déjà là : {got}) — manque {miss}', { s: season, have, total, got: haveEpisodes.map(n => 'E' + n).join(', '), miss: missing.map(n => 'E' + n).join(', ') })
      : t('Saison {s} : {n} épisodes sur Plex', { s: season, n: have + (total ? '/' + total : '') });
    return { ratingKey: found.ratingKey, available: false, haveEpisodes, missingEpisodes: missing, detail };
  } catch (e) {
    throw new Error(t('Erreur Plex : {msg}', { msg: e.message }));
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
  return items.map(it => {
    const f = it.type === 'tv' ? shows : movies;
    const wanted = [it.title, it.originalTitle].map(norm).filter(Boolean);
    const hit = f.find(i => i.tmdb === String(it.id)) || f.find(m => {
      if (m.tmdb) return false;
      if (!(wanted.includes(norm(m.title)) || wanted.includes(norm(m.originalTitle)))) return false;
      return !(it.type !== 'tv' && it.year && m.year && Math.abs(Number(m.year) - Number(it.year)) > 1);
    });
    return hit ? { present: true, ratingKey: hit.ratingKey } : { present: false };
  });
}

module.exports = { presence, check, seasonsOnPlex, identity };
