const { t } = require('./i18n');
// Watchlist Plex (« À voir ») : elle vit chez plex.tv, pas sur votre serveur. On y accède avec le token du compte Plex.
//   retrouver le titre : metadata.provider.plex.tv/library/metadata/matches?type=1|2&guid=tmdb://ID
//   est-il dans la liste : discover.provider.plex.tv/library/metadata/{clé}/userState  (watchlistedAt)
//   ajouter / retirer    : PUT discover.provider.plex.tv/actions/addToWatchlist | removeFromWatchlist?ratingKey={clé}
const axios = require('axios');
const { norm } = require('./match');

// Adresses surchargeables : uniquement pour les tests.
const bases = () => ({
  discover: (process.env.PLEX_DISCOVER_URL || 'https://discover.provider.plex.tv').replace(/\/+$/, ''),
  metadata: (process.env.PLEX_METADATA_URL || 'https://metadata.provider.plex.tv').replace(/\/+$/, '')
});

const call = (token, method, url, params) => axios({
  method, url, params, timeout: 15000,
  headers: { Accept: 'application/json', 'X-Plex-Token': token, 'X-Plex-Client-Identifier': 'kesal-findarr', 'X-Plex-Product': 'kesal-findarr' }
});

function explain(e) {
  if (e.response && (e.response.status === 401 || e.response.status === 403)) return new Error(t('La watchlist Plex n\'est pas accessible avec ce token (il faut celui de votre compte Plex).'));
  return new Error(t('Erreur watchlist Plex : {msg}', { msg: e.message }));
}

// Clé Plex (fin du « guid ») du titre, ou null si le catalogue Plex ne le connaît pas.
async function find(token, { type, tmdbId, title, year }) {
  const kind = type === 'tv' ? 2 : 1;
  const url = bases().metadata + '/library/metadata/matches';
  const tail = m => String(m.guid || '').split('/').pop() || m.ratingKey;
  try {
    if (tmdbId) {
      const r = await call(token, 'get', url, { type: kind, guid: `tmdb://${tmdbId}` });
      const m = (r.data.MediaContainer.Metadata || [])[0];
      if (m) return tail(m);
    }
    if (!title) return null;
    const r = await call(token, 'get', url, { type: kind, title, ...(year ? { year } : {}), includeGuids: 1 });
    const list = r.data.MediaContainer.Metadata || [];
    const same = list.find(m => (m.Guid || []).some(g => g.id === `tmdb://${tmdbId}`))
      || (!tmdbId && list.find(m => norm(m.title) === norm(title) && (!year || Math.abs(Number(m.year) - Number(year)) <= 1)));
    return same ? tail(same) : null;
  } catch (e) { throw explain(e); }
}

async function inList(token, key) {
  try {
    const r = await call(token, 'get', `${bases().discover}/library/metadata/${key}/userState`);
    const st = (r.data.MediaContainer.UserState || [])[0] || {};
    return !!st.watchlistedAt;
  } catch (e) { throw explain(e); }
}

// { found, inList } : found = false quand Plex ne connaît pas ce titre.
async function state(token, item) {
  const key = await find(token, item);
  if (!key) return { found: false, inList: false };
  return { found: true, inList: await inList(token, key) };
}

async function set(token, item, on) {
  const key = await find(token, item);
  if (!key) throw new Error(t('Titre introuvable dans le catalogue Plex.'));
  try { await call(token, 'put', `${bases().discover}/actions/${on ? 'addToWatchlist' : 'removeFromWatchlist'}`, { ratingKey: key }); }
  catch (e) { throw explain(e); }
  return { found: true, inList: on };
}

module.exports = { state, set };
