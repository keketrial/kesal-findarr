const { t } = require('./i18n');
// Liste de suivi : les films / séries cochés dans le calendrier sont téléchargés tout seuls dès qu'ils sont
// disponibles chez l'indexeur et pas encore sur Plex. Rien d'autre (pas de renommage, pas de rangement).
const fs = require('fs');
const path = require('path');

const FILE = process.env.WATCH_FILE || '/data/watchlist.json';
const EVERY_MS = 30 * 60 * 1000;      // une vérification toutes les 30 min
const SAFETY_MS = 24 * 3600 * 1000;   // même sans rien dans le flux, une vraie recherche par jour et par titre
const ASK_PAUSE_MS = Number(process.env.ASK_PAUSE_MS ?? 2000);            // au moins 2 s entre deux demandes à l'indexeur (pas de rafale)
const MAX_PER_RUN = 6;                // plafond de téléchargements par passage (garde-fou)
const LOW_QUALITY_WAIT_MS = 48 * 3600 * 1000; // pas de 1080p/4K ? on patiente 48 h avant d'accepter du 720p/SD
const BAD_MOVIE = /\b(cam|camrip|hdcam|ts|hdts|telesync|tc|hdtc|telecine|scr|screener|workprint)\b/i;

// Version exigée avant de télécharger un titre suivi (réglable dans le calendrier). Rien d'autre n'est pris.
const PREFS = {
  lang: {
    multivff: { label: 'MULTI VFF', test: n => /\bmulti\b/i.test(n) && /\b(vff|vf2|truefrench)\b/i.test(n) }, // VF2 = VFF + VFQ
    multi: { label: 'MULTI', test: n => /\bmulti\b/i.test(n) },
    vf: { label: 'en français', test: n => /\b(multi|vff|vf2|vfi|vfq|vof|truefrench|french)\b/i.test(n) },
    any: { label: '', test: () => true }
  },
  codec: {
    h265: { label: 'H265', test: n => /[hx][ .]?265|hevc/i.test(n) },
    h265av1: { label: 'H265 ou AV1', test: n => /[hx][ .]?265|hevc|\bav1\b/i.test(n) },
    av1: { label: 'AV1', test: n => /\bav1\b/i.test(n) },
    any: { label: '', test: () => true }
  }
};
const DEFAULT_PREFS = { lang: 'multivff', codec: 'h265' };

const pad = n => String(n).padStart(2, '0');
const today = () => new Date().toISOString().slice(0, 10);
const fr = d => (d ? d.split('-').reverse().join('/') : '');
const uniq = a => [...new Set(a.filter(Boolean))];

function createWatcher({ getConfig, indexer, history, media, qbit, tmdb, bestOf, has, RE_1080, RE_4K }) {
  let state = { enabled: true, items: [], log: [] };
  try { state = { ...state, ...JSON.parse(fs.readFileSync(FILE, 'utf8')) }; } catch (e) { /* première fois */ }
  let running = false;
  let lastRun = null;
  state.prefs = { ...DEFAULT_PREFS, ...state.prefs };

  const wanted = list => list.filter(r => PREFS.lang[state.prefs.lang].test(r.name) && PREFS.codec[state.prefs.codec].test(r.name));
  const wantedLabel = () => [PREFS.lang[state.prefs.lang].label, PREFS.codec[state.prefs.codec].label].filter(Boolean).map(l => t(l)).join(' ');

  const save = () => {
    try {
      fs.mkdirSync(path.dirname(FILE), { recursive: true });
      fs.writeFileSync(FILE, JSON.stringify(state));
    } catch (e) { console.error('watchlist : écriture impossible', e.message); }
  };
  let lastAsk = 0;
  const gently = async () => {
    const wait = lastAsk + ASK_PAUSE_MS - Date.now();
    if (wait > 0) await new Promise(r => setTimeout(r, wait));
    lastAsk = Date.now();
  };
  const log = text => { state.log.unshift({ t: new Date().toISOString(), text }); state.log = state.log.slice(0, 60); };
  const site = () => getConfig().indexer.name || t('Indexeur');
  const keyOf = it => `${it.type}${it.id}`;

  // Le flux des derniers ajouts (une demande, quel que soit le nombre de titres) dit lesquels ont du nouveau.
  // Une recherche sur un titre n'est faite que dans ces cas :
  const due = (it, aired) => !!(it.hit                                   // vu dans le flux, réglage changé, échec…
    || !it.asked || Date.now() - it.asked > SAFETY_MS                    // jamais cherché, ou filet de sécurité
    || (it.retryAt && Date.now() >= it.retryAt)                          // fin de l'attente d'un 1080p
    || (aired !== undefined && aired > (it.airedSeen || 0)));            // nouvel épisode diffusé
  // Avant la date annoncée, on ne cherche que sur un signal : le flux, ou la toute première fois.
  const signal = it => !!(it.hit || !it.asked || (it.retryAt && Date.now() >= it.retryAt));
  const asked = (it, { again = false, retryAt = 0, aired } = {}) => {
    it.asked = Date.now(); it.hit = again; it.retryAt = retryAt;
    if (aired !== undefined) it.airedSeen = aired;
  };

  async function readFeed() {
    const waiting = state.items.filter(i => !i.done);
    // Le flux est lu tant qu'un titre est suivi, sorti ou non. Liste vide : aucune demande.
    if (!waiting.length) { state.rss = Date.now() - 3600 * 1000; return; }
    try {
      const cfg = getConfig();
      await gently();
      const feed = await indexer.latest(cfg.indexer.url, cfg.indexer.token, state.rss || Date.now() - 3600 * 1000);
      // Trop d'ajouts depuis la dernière lecture (PC éteint…) : on cherche chaque titre.
      if (!feed.complete) waiting.forEach(i => { i.hit = true; });
      for (const r of feed.items) {
        for (const i of state.items) if (!i.done && i.type === r.type && String(i.id) === r.tmdbid) i.hit = true;
        state.rss = Math.max(state.rss || 0, r.date);
      }
    } catch (e) { console.error('watch : flux illisible', e.message); }
  }

  // Parmi les candidats : on préfère une version non sous-titrée seule (VOSTFR) si une autre existe.
  const pick = list => {
    const notSub = list.filter(r => !/vostfr/i.test(r.name));
    return bestOf(notSub.length ? notSub : list);
  };

  async function grab(rel, label) {
    const cfg = getConfig();
    const buf = await indexer.getReleaseFile(cfg.indexer.url, cfg.indexer.token, rel.id);
    const ok = await qbit.addItem(cfg.qbittorrent.url, cfg.qbittorrent.user, cfg.qbittorrent.pass, buf, `release-${rel.id}.torrent`, cfg.qbittorrent.savepath, cfg.qbittorrent.category);
    if (!ok) throw new Error(t('qBittorrent a refusé le fichier'));
    if (history) history.add({ name: rel.name, size: rel.size || 0, source: 'auto', status: ok === 'duplicate' ? 'duplicate' : 'added', label });
    log(ok === 'duplicate' ? t('ℹ️ {label} : déjà dans qBittorrent ({name})', { label, name: rel.name }) : `📥 ${label} : ${rel.name}`);
  }

  async function checkMovie(it, budget) {
    const cfg = getConfig();
    it.onIndexer = false;
    const early = !!(it.date && it.date > today());
    if (early && !signal(it)) { it.note = t('⏳ Sort le {date} · flux {site} surveillé', { date: fr(it.date), site: site() }); return 0; }
    const [pres] = await media.presence([it]);
    if (pres.present) { it.done = true; it.note = t('✅ Déjà sur {srv}'); return 0; }
    it.onIndexer = true;
    if (!due(it)) return 0; // rien de nouveau : la note précédente reste vraie
    await gently();
    const rels = (await indexer.searchReleases(cfg.indexer.url, cfg.indexer.token, it.title, { type: 'movie', tmdbId: it.id }))
      .filter(r => (!r.tmdbid || r.tmdbid === String(it.id)) && !BAD_MOVIE.test(r.name));
    asked(it);
    if (!rels.length) { it.note = early ? t('⏳ Sort le {date} · flux {site} surveillé', { date: fr(it.date), site: site() }) : t('🔎 Pas encore sur {site}', { site: site() }); return 0; }
    const good = wanted(rels);
    if (!good.length) { it.note = t('🔎 Sur {site}, mais pas encore en {want}', { site: site(), want: wantedLabel() }); return 0; }
    const best = pick(good);
    if (!has(best.name, RE_1080) && !has(best.name, RE_4K)) {
      it.lowSince = it.lowSince || Date.now();
      if (Date.now() - it.lowSince < LOW_QUALITY_WAIT_MS) { it.retryAt = it.lowSince + LOW_QUALITY_WAIT_MS; it.note = t('🔎 Seulement en 720p/SD : j\'attends un 1080p (48 h max)'); return 0; }
    }
    if (budget < 1) { it.hit = true; it.note = t('⏳ File d\'attente (plafond de téléchargements atteint)'); return 0; }
    await grab(best, it.title);
    it.done = true; it.sent = true; it.note = t('📥 Téléchargé : {name}', { name: best.name });
    return 1;
  }

  async function checkTv(it, budget) {
    const cfg = getConfig();
    const details = await tmdb.tvDetails(cfg.tmdb.key, it.id);
    let found = null;
    const indexerReleases = async () => {
      if (found) return found;
      await gently();
      const rels = await indexer.listSeries(cfg.indexer.url, cfg.indexer.token, it.id);
      // Classement des releases par saison : packs / épisodes isolés (les « E01-E03 » sont ignorés).
      const packs = {}, eps = {};
      for (const r of rels) {
        const n = r.name;
        const span = /\bS(\d{1,2})\s?[-–_.]\s?S(\d{1,2})\b/i.exec(n);
        if (span) { for (let k = Number(span[1]); k <= Number(span[2]); k++) (packs[k] = packs[k] || []).push(r); continue; }
        const ep = /\bS(\d{1,2})E(\d{1,3})/i.exec(n);
        if (ep) {
          if (/S\d+E\d+[-_.]?(E|-)\d+/i.test(n)) continue;
          ((eps[Number(ep[1])] = eps[Number(ep[1])] || {})[Number(ep[2])] = eps[Number(ep[1])][Number(ep[2])] || []).push(r);
          continue;
        }
        const se = /\bS(\d{1,2})(?!\d)/i.exec(n);
        if (se) (packs[Number(se[1])] = packs[Number(se[1])] || []).push(r);
      }
      return (found = { packs, eps });
    };

    it.grabbed = it.grabbed || [];
    const notes = [];
    let done = 0, waiting = false, queued = false, retryAt = 0;
    const aired = details.seasons.filter(s => s.number >= (it.sinceSeason || 1) && !s.upcoming).reduce((n, s) => n + s.aired, 0);
    const ask = due(it, aired);
    it.onIndexer = false;
    const waitNote = (n, list) => t('S{n} : attend {list}{want} sur {site}', { n: pad(n), list: list.map(e => 'E' + e).join(', '), want: wantedLabel() ? t(' en {x}', { x: wantedLabel() }) : '', site: site() });
    for (const s of details.seasons) {
      if (s.number < (it.sinceSeason || 1)) continue;
      let out = s.upcoming ? 0 : s.aired; // épisodes disponibles
      if (signal(it) && out < s.episodes) {
        const { packs, eps } = await indexerReleases();
        out = Math.max(out, ...wanted(Object.values(eps[s.number] || {}).flat()).map(r => Number(/E(\d{1,3})/i.exec(r.name)[1])));
        if (!s.aired && wanted(packs[s.number] || []).length) out = s.episodes; // saison mise en ligne d'un coup
      }
      if (out < 1) { notes.push(t('S{n} pas encore diffusée', { n: pad(s.number) })); waiting = true; continue; }
      const chk = await media.check({ titles: uniq([it.title, it.originalTitle]), type: 'tv', tmdbId: it.id, season: s.number, expectedEpisodes: out });
      const have = chk.haveEpisodes || [];
      const grabbed = e => it.grabbed.includes(`S${s.number}E${e}`);
      const missing = Array.from({ length: out }, (_, i) => i + 1).filter(e => !have.includes(e) && !grabbed(e));
      if (out < s.episodes) waiting = true; // saison en cours : d'autres épisodes viendront
      if (!missing.length) { notes.push(t('S{n} à jour ({a}/{b})', { n: pad(s.number), a: out, b: s.episodes })); continue; }

      it.onIndexer = true;
      if (!ask && !found) { notes.push(waitNote(s.number, missing)); waiting = true; continue; }
      const { packs, eps } = await indexerReleases();
      // Saison terminée, rien dessus : un pack complet vaut mieux que N épisodes.
      const nothingYet = have.length === 0 && !it.grabbed.some(g => g.startsWith(`S${s.number}E`));
      const goodPacks = wanted(packs[s.number] || []);
      if (nothingYet && out >= s.episodes && goodPacks.length && budget - done >= 1) {
        const best = pick(goodPacks);
        await grab(best, `${it.title} S${pad(s.number)} (pack)`);
        for (let e = 1; e <= s.episodes; e++) it.grabbed.push(`S${s.number}E${e}`);
        notes.push(t('S{n} : pack téléchargé', { n: pad(s.number) })); done++;
        continue;
      }
      const got = [], wait = [];
      for (const e of missing) {
        const list = wanted((eps[s.number] || {})[e] || []);
        if (!list.length) { wait.push(e); continue; }
        if (budget - done < 1) { wait.push(e); queued = true; continue; }
        const best = pick(list);
        if (!has(best.name, RE_1080) && !has(best.name, RE_4K)) {
          // Même patience qu'un film, suivie par épisode.
          it.low = it.low || {};
          const k = `S${s.number}E${e}`;
          it.low[k] = it.low[k] || Date.now();
          if (Date.now() - it.low[k] < LOW_QUALITY_WAIT_MS) { const t = it.low[k] + LOW_QUALITY_WAIT_MS; retryAt = retryAt ? Math.min(retryAt, t) : t; wait.push(e); continue; }
        }
        await grab(best, `${it.title} S${pad(s.number)}E${pad(e)}`);
        it.grabbed.push(`S${s.number}E${e}`); got.push(e); done++;
      }
      if (got.length) notes.push(t('S{n} : {list} téléchargé(s)', { n: pad(s.number), list: got.map(e => 'E' + e).join(', ') }));
      if (wait.length) { notes.push(waitNote(s.number, wait)); waiting = true; }
    }
    if (found) asked(it, { again: queued, retryAt, aired });
    it.note = notes.length ? notes.join(' · ') : '⏳ En attente';
    // Une série reste suivie tant qu'une saison suivie est en cours ou à venir.
    it.done = !waiting && !done && notes.length > 0;
    return done;
  }

  async function runOnce(force = false) {
    if (running) return { already: true };
    if (!state.enabled && !force) return { disabled: true };
    running = true;
    let total = 0;
    try {
      if (force) state.items.forEach(i => { i.hit = true; }); // « Vérifier maintenant » : vraie recherche
      else await readFeed();
      for (const it of state.items) {
        if (it.done) continue; // jamais de nouveau téléchargement pour un titre déjà récupéré
        if (total >= MAX_PER_RUN) break;
        try {
          total += it.type === 'tv' ? await checkTv(it, MAX_PER_RUN - total) : await checkMovie(it, MAX_PER_RUN - total);
        } catch (e) {
          it.note = `⚠️ ${e.message}`;
          it.hit = true; // à refaire au prochain passage
        }
        it.checked = new Date().toISOString();
      }
    } finally {
      running = false; lastRun = new Date().toISOString(); save();
    }
    return { downloaded: total };
  }

  return {
    start() {
      setTimeout(() => runOnce().catch(e => console.error('watch', e.message)), 60 * 1000);
      setInterval(() => runOnce().catch(e => console.error('watch', e.message)), EVERY_MS);
    },
    runOnce,
    list: () => ({ enabled: state.enabled, prefs: state.prefs, lastRun, running, items: state.items, log: state.log }),
    setEnabled(v) { state.enabled = !!v; save(); },
    setPrefs(p) {
      for (const k of Object.keys(PREFS)) if (p && Object.prototype.hasOwnProperty.call(PREFS[k], p[k])) state.prefs[k] = p[k];
      state.items.forEach(i => { i.hit = true; }); // une version déjà en ligne peut convenir désormais
      save();
    },
    async add(item) {
      const k = keyOf(item);
      if (state.items.some(i => keyOf(i) === k)) return;
      const entry = {
        id: item.id, type: item.type, title: item.title, originalTitle: item.originalTitle || item.title,
        year: item.year || '', date: item.date || '', poster: item.poster || null, added: new Date().toISOString(),
        note: t('⏳ Ajouté, première vérification dans quelques minutes'), done: false, grabbed: []
      };
      if (item.type === 'tv') {
        // On ne suit que la saison la plus récente (ou à venir) : pas de rattrapage massif des anciennes saisons.
        const d = await tmdb.tvDetails(getConfig().tmdb.key, item.id);
        entry.sinceSeason = Number(item.season) || (d.seasons.length ? Math.max(...d.seasons.map(s => s.number)) : 1);
      }
      state.items.push(entry);
      log(`➕ Suivi : ${entry.title}${entry.sinceSeason ? ` (saison ${entry.sinceSeason})` : ''}`);
      save();
    },
    remove(key) { state.items = state.items.filter(i => keyOf(i) !== key); save(); },
    // Une série « à jour » n'est plus vérifiée. Quand un nouvel épisode sort pour de bon (tag = « S2E1 »), on la
    // réveille une seule fois : le prochain passage le cherche. Faux si elle n'était pas terminée ou déjà réveillée pour ce tag.
    wake(key, tag) {
      const it = state.items.find(i => keyOf(i) === key);
      if (!it || !it.done || it.wokeFor === tag) return false;
      it.done = false; it.hit = true; it.wokeFor = tag; save();
      return true;
    }
  };
}

module.exports = { createWatcher };
