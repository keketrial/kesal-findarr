// « Toute la saison » quand il n'existe pas de pack : la meilleure release pour chaque épisode,
// et la liste de ceux qu'on ne trouve pas (la saison serait alors incomplète).

const range = name => {
  const m = /s\d+e(\d+)[-_.]?(?:e|-)(\d+)/i.exec(name);
  if (!m) return null;
  const [a, b] = [Number(m[1]), Number(m[2])];
  return b > a && b - a < 30 ? Array.from({ length: b - a + 1 }, (_, i) => a + i) : null;
};

// releases : celles de la saison, AVANT tout filtre de résolution (un épisode qui n'existe qu'en 720p n'est pas « manquant »).
function seasonBundle({ releases, aired = 0, total = 0, onPlex = [], bestOf }) {
  const singles = {}, ranges = [];
  for (const r of releases) {
    const eps = range(r.name);
    if (eps) { ranges.push({ r, eps }); continue; }
    const m = /s\d+e(\d+)/i.exec(r.name);
    if (m && Number(m[1]) > 0) (singles[Number(m[1])] = singles[Number(m[1])] || []).push(r);
  }
  const found = [...Object.keys(singles).map(Number), ...ranges.flatMap(x => x.eps)];
  const last = Math.max(aired, ...found, 0);
  const wanted = Array.from({ length: last }, (_, i) => i + 1).filter(e => !onPlex.includes(e));

  const pick = list => {
    const notSub = list.filter(r => !/vostfr/i.test(r.name));
    return bestOf(notSub.length ? notSub : list);
  };

  const chosen = new Map(); // release → épisodes qu'elle apporte
  const covered = new Set();
  const take = (r, eps) => { chosen.set(r, eps); eps.forEach(e => covered.add(e)); };
  // D'abord les fichiers « E01-E02 » pour les épisodes qui n'existent pas seuls, puis les épisodes un par un.
  for (const e of wanted) {
    if (covered.has(e) || singles[e]) continue;
    const list = ranges.filter(x => x.eps.includes(e));
    if (!list.length) continue;
    const best = pick(list.map(x => x.r));
    take(best, list.find(x => x.r === best).eps);
  }
  for (const e of wanted) if (!covered.has(e) && singles[e]) take(pick(singles[e]), [e]);

  return {
    wanted,
    items: [...chosen].map(([r, eps]) => ({ r, eps })).sort((a, b) => a.eps[0] - b.eps[0]),
    missing: wanted.filter(e => !covered.has(e)),
    upcoming: Math.max(0, total - last)
  };
}

// Ce qu'il faut prendre pour UNE saison, à partir de toutes les releases de la série :
// un pack, les épisodes un par un, ou à défaut une intégrale « S01-S03 ».
function seasonPlan({ releases, season, aired = 0, total = 0, onPlex = [], bestOf, score }) {
  const own = [], spans = [];
  const tag = new RegExp(`s${String(season).padStart(2, '0')}(?!\\d)`, 'i');
  for (const r of releases) {
    const sp = /\bS(\d{1,2})\s?[-–_.]\s?S(\d{1,2})\b/i.exec(r.name);
    if (sp) { if (season >= Number(sp[1]) && season <= Number(sp[2])) spans.push(r); continue; }
    if (tag.test(r.name)) own.push(r);
  }
  const pick = list => {
    const notSub = list.filter(r => !/vostfr/i.test(r.name));
    return bestOf(notSub.length ? notSub : list);
  };
  const b = seasonBundle({ releases: own, aired, total, onPlex, bestOf });
  const packs = own.filter(r => !/s\d+e\d+/i.test(r.name));
  const pack = packs.length ? pick(packs) : null;
  const span = spans.length ? pick(spans) : null;
  const plan = (kind, rels, missing = []) => ({ kind, releases: rels, missing, upcoming: b.upcoming });

  if (aired > 0 && !b.wanted.length) return plan('plex', []);
  const episodes = b.items.map(x => x.r);
  const allThere = episodes.length > 0 && !b.missing.length;
  // Les épisodes un par un évitent de retélécharger ce qui est sur Plex, et suivent une saison en cours.
  if (allThere && (onPlex.length || total > aired || !pack || Math.min(...episodes.map(r => score(r.name))) > score(pack.name))) return plan('episodes', episodes);
  if (pack) return plan('pack', [pack]);
  if (span && (!onPlex.length || !episodes.length)) return plan('integrale', [span]);
  if (episodes.length) return plan('episodes', episodes, b.missing);
  return plan('none', [], b.wanted);
}

module.exports = { seasonBundle, seasonPlan };
