// Rapprochement d'un titre TMDB avec les fiches d'un serveur de médias (Plex, Jellyfin).
// Une fiche : { ratingKey, title, originalTitle, year, tmdb }.

// Compare sans accents, sans casse, sans ponctuation.
const norm = t => String(t || '').normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim();

// D'abord par identifiant TMDB (exact), sinon par titre pour les fiches sans identifiant.
function findIn(items, { tmdbId, titles, year, type }) {
  if (tmdbId) {
    const byId = items.find(i => i.tmdb === String(tmdbId));
    if (byId) return byId;
  }
  const wanted = (titles || []).map(norm).filter(Boolean);
  return items.find(m => {
    if (m.tmdb && tmdbId) return false; // identifiée comme autre chose : pas un homonyme
    if (!(wanted.includes(norm(m.title)) || wanted.includes(norm(m.originalTitle)))) return false;
    // Films : l'année (à ±1) évite les faux positifs (remakes).
    return !(type !== 'tv' && year && m.year && Math.abs(Number(m.year) - Number(year)) > 1);
  }) || null;
}

// Présence simple (oui / non + clé) d'une longue liste de films et séries.
function presenceIn(movies, shows, items) {
  return items.map(it => {
    const hit = findIn(it.type === 'tv' ? shows : movies, { tmdbId: it.id, titles: [it.title, it.originalTitle], year: it.year, type: it.type });
    return hit ? { present: true, ratingKey: hit.ratingKey } : { present: false };
  });
}

// Analyse d'une série à partir des épisodes présents { season → [numéros] } : même réponse pour tous les serveurs.
function checkSeries({ found, eps, season, episode, expectedEpisodes }, t) {
  const base = { ratingKey: found.ratingKey };
  if (!season) return { ...base, available: true, detail: t('Série présente sur {srv}') };
  const have = [...new Set(eps[season] || [])].sort((a, b) => a - b);
  if (!(season in eps)) return { ...base, available: false, detail: t('Série présente sur {srv}, mais pas la saison {s}', { s: season }) };
  if (episode) {
    return have.includes(Number(episode))
      ? { available: true, detail: t('S{s}E{e} présent sur {srv}', { s: season, e: episode }) }
      : { available: false, detail: t('Saison {s} partiellement sur {srv} ({n} épisodes), sans l\'épisode {e}', { s: season, n: have.length, e: episode }) };
  }
  const total = Number(expectedEpisodes) || 0;
  if (total && have.length >= total) return { ...base, available: true, haveEpisodes: have, detail: t('Saison {s} complète sur {srv} ({have}/{total})', { s: season, have: have.length, total }) };
  const missing = total ? Array.from({ length: total }, (_, i) => i + 1).filter(n => !have.includes(n)) : [];
  const detail = missing.length
    ? t('Saison {s} : {have}/{total} sur {srv} (déjà là : {got}) — manque {miss}', { s: season, have: have.length, total, got: have.map(n => 'E' + n).join(', '), miss: missing.map(n => 'E' + n).join(', ') })
    : t('Saison {s} : {n} épisodes sur {srv}', { s: season, n: have.length + (total ? '/' + total : '') });
  return { ...base, available: false, haveEpisodes: have, missingEpisodes: missing, detail };
}

module.exports = { norm, findIn, presenceIn, checkSeries };
