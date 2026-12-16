// Alertes de l'accueil : un nouvel épisode, une nouvelle saison ou la sortie d'un film parmi les titres suivis
// (liste de suivi du calendrier). Une alerte reste 14 jours, ou jusqu'à ce qu'on la masque.
const fs = require('fs');
const path = require('path');

const DAYS = 14;
const CACHE_MS = 10 * 60 * 1000;   // TMDB et le serveur de médias ne sont pas interrogés à chaque ouverture de la page
const KEEP = 300;                  // alertes masquées gardées en mémoire
const MAX = 12;

const dayStr = offset => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);
const gapDays = (a, b) => Math.round((Date.parse(b) - Date.parse(a)) / 86400000);
const uniq = a => [...new Set(a.filter(Boolean))];

function createAlerts({ watcher, tmdb, media, getConfig, file = process.env.ALERTS_FILE || '/data/alerts.json' }) {
  let dismissed = [];
  try { const d = JSON.parse(fs.readFileSync(file, 'utf8')); if (Array.isArray(d.dismissed)) dismissed = d.dismissed; } catch (e) { /* première fois */ }
  let cache = null, pending = null;

  const save = () => {
    try {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, JSON.stringify({ dismissed }));
    } catch (e) { console.error('alertes : écriture impossible', e.message); }
  };

  // État de ce qui vient de sortir : déjà sur le serveur de médias, envoyé à qBittorrent, ou pas encore récupéré.
  const stateOf = (need, have, grabbed, season) => {
    if (need.every(e => have.includes(e))) return 'plex';
    if (need.every(e => have.includes(e) || grabbed.includes(`S${season}E${e}`))) return 'sent';
    return 'wait';
  };

  async function tvAlert(it) {
    const d = await tmdb.tvDetails(getConfig().tmdb.key, it.id);
    const last = d.last;
    if (!last || last.season < (it.sinceSeason || 1) || last.date < dayStr(-DAYS)) return null;
    const season = (d.seasons || []).find(s => s.number === last.season);
    // Saison mise en ligne d'un coup (ou premier épisode) : « nouvelle saison » plutôt que « nouvel épisode ».
    const dropped = !!season && !!season.airDate && gapDays(season.airDate, last.date) <= 1;
    const kind = last.episode === 1 || dropped ? 'season' : 'episode';
    const need = kind === 'season' ? Array.from({ length: last.episode }, (_, i) => i + 1) : [last.episode];
    let have = [];
    try { have = (await media.check({ titles: uniq([it.title, it.originalTitle]), type: 'tv', tmdbId: it.id, season: last.season, expectedEpisodes: last.episode })).haveEpisodes || []; } catch (e) { /* serveur injoignable : « pas encore récupéré » */ }
    const state = stateOf(need, have, it.grabbed || [], last.season);
    // Une série terminée n'était plus surveillée : on la réveille pour que le prochain passage cherche cet épisode.
    if (state === 'wait' && it.done) watcher.wake(`${it.type}${it.id}`, `S${last.season}E${last.episode}`);
    return {
      key: `tv${it.id}:S${last.season}E${last.episode}`, type: 'tv', id: it.id, title: it.title, originalTitle: it.originalTitle || it.title,
      year: it.year || '', poster: it.poster || null, kind, season: last.season, episode: last.episode, count: need.length, date: last.date, state
    };
  }

  async function movieAlert(it) {
    if (!it.date || it.date > dayStr(0) || it.date < dayStr(-DAYS)) return null;
    let present = false;
    try { present = !!(await media.presence([it]))[0].present; } catch (e) { /* idem */ }
    return {
      key: `movie${it.id}`, type: 'movie', id: it.id, title: it.title, originalTitle: it.originalTitle || it.title,
      year: it.year || '', poster: it.poster || null, kind: 'movie', date: it.date, state: present ? 'plex' : it.sent ? 'sent' : 'wait'
    };
  }

  async function compute() {
    const out = [];
    for (const it of watcher.list().items) {
      try {
        const a = it.type === 'tv' ? await tvAlert(it) : await movieAlert(it);
        if (a) out.push(a);
      } catch (e) { console.error('alertes :', it.title, e.message); } // un titre en échec n'empêche pas les autres
    }
    out.sort((a, b) => b.date.localeCompare(a.date) || a.title.localeCompare(b.title));
    return out.slice(0, MAX);
  }

  const all = () => {
    if (cache && Date.now() - cache.at < CACHE_MS) return Promise.resolve(cache.items);
    if (!pending) pending = compute().then(items => { cache = { at: Date.now(), items }; return items; }).finally(() => { pending = null; });
    return pending;
  };

  return {
    list: async () => (await all()).filter(a => !dismissed.includes(a.key)),
    invalidate() { cache = null; },
    dismiss(key) {
      if (dismissed.includes(key)) return;
      dismissed = [...dismissed, key].slice(-KEEP);
      save();
    },
    async dismissAll() {
      dismissed = uniq([...dismissed, ...(await all()).map(a => a.key)]).slice(-KEEP);
      save();
    }
  };
}

module.exports = { createAlerts };
