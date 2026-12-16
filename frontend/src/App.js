import React, { useState, useEffect, useCallback, useRef } from 'react';
import axios from 'axios';
import Calendar from './Calendar';
import Seasons from './Seasons';
import History from './History';
import { SiteContext } from './site';
import { t, LANGS, getLang, setLang, setVars } from './i18n';
import './App.css';

const SERVER_NAMES = { plex: 'Plex', jellyfin: 'Jellyfin' };
const EMPTY = { tmdbKey: '', indexerName: '', indexerUrl: '', indexerKey: '', tmdbLanguage: '', tmdbRegion: '', qbitUrl: '', qbitUser: '', qbitPass: '', qbitSavepath: '', qbitCategory: '', plexUrl: '', plexToken: '', jellyfinUrl: '', jellyfinKey: '', mediaServer: 'plex', speed: '', processingTime: '' };

function Field({ label, value, onChange, type = 'text', placeholder }) {
  return (
    <div>
      <label>{label}</label>
      <input type={type} value={value} placeholder={placeholder} onChange={e => onChange(e.target.value)} autoComplete="off" />
    </div>
  );
}

// Un bloc de réglages avec le résultat du dernier test de connexion.
function Group({ title, hint, h, children }) {
  return (
    <section className="group">
      <div className="ghead"><h3>{title}</h3>{h && h.ok !== null && <span className={'conn ' + (h.ok ? 'ok' : 'bad')}>{h.ok ? '✅' : '❌'} {h.msg}</span>}</div>
      {hint && <div className="small">{hint}</div>}
      <div className="grid">{children}</div>
    </section>
  );
}

// Écrans de l'appli et leur adresse (#...) : on peut recharger la page ou la mettre en favori.
const HASH = { search: '#search', cal: '#calendar', hist: '#history', settings: '#settings' };
const viewFromHash = h => ({ '#calendar': 'cal', '#history': 'hist', '#settings': 'settings' }[h] || 'search');
const BLANK = { view: 'search', title: '', year: '', results: null, onPlex: {}, selected: null, overview: null, season: null, episode: '', plex: null, summary: null, bundle: null, releases: [], cast: [], person: null, personPlex: {}, fromPerson: null };
// Ce qu'on garde de chaque écran pour le retrouver tel quel au retour (un chargement interrompu n'est pas gardé).
const snapshotOf = live => ({ ...live, person: live.person === 'loading' ? null : live.person, overview: live.overview === 'loading' ? null : live.overview });

const DEPT = { Acting: t('Acteur / actrice'), Directing: t('Réalisation'), Writing: t('Scénario'), Production: t('Production'), Sound: t('Musique / son') };
const kindName = type => (type === 'tv' ? t('Série') : t('Film'));

// Nouveautés parmi les titres suivis : nouvel épisode, nouvelle saison, film sorti. Un clic ouvre la fiche, ✕ masque.
const daysSince = d => Math.max(0, Math.round((Date.parse(new Date().toISOString().slice(0, 10)) - Date.parse(d)) / 86400000));
function Alerts({ items, onOpen, onDismiss, onDismissAll }) {
  const ago = d => { const n = daysSince(d); return n === 0 ? t('Sorti aujourd\'hui') : n === 1 ? t('Sorti hier') : t('Sorti il y a {n} jours', { n }); };
  const label = a => a.kind === 'movie' ? t('🎬 Le film est sorti')
    : a.kind === 'season' ? (a.count > 1 ? t('🆕 Nouvelle saison : saison {s} ({n} épisodes)', { s: a.season, n: a.count }) : t('🆕 Nouvelle saison : saison {s}', { s: a.season }))
    : t('🆕 Nouvel épisode : saison {s}, épisode {e}', { s: a.season, e: a.episode });
  const state = a => a.state === 'plex' ? t('✅ Déjà sur {srv}') : a.state === 'sent' ? t('📥 Envoyé à qBittorrent') : t('🔎 Pas encore récupéré');
  return (
    <div className="alerts">
      <div className="pfhead">
        <h2 style={{ margin: 0 }}>{t('🔔 Nouveautés de vos titres suivis')}</h2>
        {items.length > 1 && <button className="ghost" onClick={onDismissAll}>{t('Tout masquer')}</button>}
      </div>
      {items.map(a => (
        <div key={a.key} className="card arow">
          <div role="button" tabIndex={0} className="amain" onClick={() => onOpen(a)} onKeyDown={e => { if (e.key === 'Enter') onOpen(a); }}>
            {a.poster ? <img src={a.poster} alt="" /> : <div className="noimg" />}
            <div className="atxt">
              <div><b>{a.title}</b></div>
              <div>{label(a)}</div>
              <div className="small">{ago(a.date)} · <span className={'astate ' + a.state}>{state(a)}</span></div>
            </div>
          </div>
          <button className="ghost" title={t('Masquer')} aria-label={t('Masquer')} onClick={() => onDismiss(a.key)}>✕</button>
        </div>
      ))}
    </div>
  );
}

function PersonView({ person, presence, PlexLink, onOpen, onBack }) {
  const [filter, setFilter] = useState('all');   // all | plex | missing
  const [kind, setKind] = useState('all');       // all | movie | tv
  if (person === 'loading') return <div className="banner">{t('⏳ Chargement de la filmographie…')}</div>;
  const loaded = Object.keys(presence).length > 0;
  const list = person.credits
    .filter(c => kind === 'all' || c.type === kind)
    .filter(c => filter === 'all' || !loaded || (filter === 'plex') === !!presence[c.type + c.id]?.present);
  const onPlexCount = person.credits.filter(c => presence[c.type + c.id]?.present).length;
  return (
    <div style={{ marginTop: 16 }}>
      <div className="card sel">
        {person.photo && <img src={person.photo} alt="" />}
        <div style={{ flex: 1 }}>
          <div><b>{person.name}</b> <span className="small">{DEPT[person.department] || person.department}{person.birthday ? t(' · né(e) le {date}', { date: person.birthday.split('-').reverse().join('/') }) : ''}</span></div>
          {person.bio && <div className="small" style={{ marginTop: 6 }}>{person.bio}{person.bio.length >= 400 ? '…' : ''}</div>}
          <div style={{ marginTop: 8 }}>
            {loaded ? <b className="ok">{t('✅ {n} sur {srv}', { n: onPlexCount })}</b> : <span className="small">{t('Vérification de {srv}…')}</span>}
            <span className="small">{t(' · {n} films et séries', { n: person.credits.length })}</span>
          </div>
        </div>
        <button className="ghost" onClick={onBack}>{t('← Retour')}</button>
      </div>

      <div className="row" style={{ marginTop: 14, flexWrap: 'wrap', gap: 8 }}>
        {[['all', t('Tout')], ['movie', t('Films')], ['tv', t('Séries')]].map(([k, l]) =>
          <button key={k} className={'chipbtn' + (kind === k ? ' on' : '')} onClick={() => setKind(k)}>{l}</button>)}
        <span style={{ width: 12 }} />
        {[['all', t('Tous')], ['plex', t('Sur {srv}')], ['missing', t('Pas sur {srv}')]].map(([k, l]) =>
          <button key={k} className={'chipbtn' + (filter === k ? ' on' : '')} onClick={() => setFilter(k)} disabled={!loaded}>{l}</button>)}
      </div>

      <h2>{t('Filmographie ({n})', { n: list.length })}</h2>
      <div className="posters">
        {list.map(c => {
          const p = presence[c.type + c.id];
          return (
            <div key={c.type + c.id} role="button" tabIndex={0} className="poster" onClick={() => onOpen(c)} onKeyDown={e => { if (e.key === 'Enter') onOpen(c); }} title={c.overview}>
              {c.poster ? <img src={c.poster} alt="" /> : <div className="noimg">?</div>}
              <div className="ptitle">{c.title}</div>
              <div className="psub"><span className={'badge ' + (c.type === 'tv' ? 'h265' : '')}>{kindName(c.type)}</span> {c.year}</div>
              {c.roles[0] && <div className="small arole">{c.roles[0]}</div>}
              {p && (p.present
                ? <div className="plexb ok"><PlexLink ratingKey={p.ratingKey}>{t('✅ Sur {srv}')}</PlexLink></div>
                : <div className="plexb bad">{t('Pas sur {srv}')}</div>)}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function App() {
  const [form, setForm] = useState(EMPTY);
  const [status, setStatus] = useState(null); // réglages côté serveur
  const [wl, setWl] = useState(null);       // watchlist Plex du titre ouvert : { found, inList, busy, error }
  const [health, setHealth] = useState(null); // test des connexions : { tmdb, indexer, qbit, media } → { ok, msg }
  const [view, setView] = useState(() => viewFromHash(window.location.hash)); // search | cal | hist | settings
  const [smsg, setSmsg] = useState(null);       // message de la page Réglages
  const [alerts, setAlerts] = useState([]);   // nouveautés des titres suivis
  const [notice, setNotice] = useState(null);   // confirmation affichée sous l'en-tête, quel que soit l'écran
  const [title, setTitle] = useState('');
  const [year, setYear] = useState('');
  const [results, setResults] = useState(null); // résultats TMDB
  const [selected, setSelected] = useState(null);
  const [overview, setOverview] = useState(null); // 'loading' | { seasons, seriesOnPlex }
  const [season, setSeason] = useState(null);
  const [episode, setEpisode] = useState('');
  const [plex, setPlex] = useState(null); // { available, present, detail }
  const [summary, setSummary] = useState(null); // résumé de la saison côté indexeur
  const [bundle, setBundle] = useState(null);   // saison sans pack : tous les épisodes en un clic
  const [bulk, setBulk] = useState(null);       // envoi groupé en cours (id de sa première release)
  const [onPlex, setOnPlex] = useState({}); // « type+id » → état Plex
  const [plexInfo, setPlexInfo] = useState(null); // { machineId, port }
  const [releases, setReleases] = useState([]);
  const [torrents, setTorrents] = useState([]);
  const [loading, setLoading] = useState(false);
  const [msg, setMsg] = useState(null); // {type, text}
  const [sent, setSent] = useState({}); // id de release → 'busy' | 'added' | 'duplicate' | texte d'erreur
  const site = status?.indexerName || t('Indexeur');
  const [sugs, setSugs] = useState([]);          // suggestions pendant la frappe
  const [sugOpen, setSugOpen] = useState(false);
  const [sugIdx, setSugIdx] = useState(-1);
  const [cast, setCast] = useState([]);            // distribution du titre ouvert
  const [person, setPerson] = useState(null);      // 'loading' | fiche d'un acteur
  const [personPlex, setPersonPlex] = useState({}); // « type+id » → { present, ratingKey }
  const [fromPerson, setFromPerson] = useState(null); // acteur d'où l'on vient (bouton retour)
  const [recents, setRecents] = useState(() => { try { return JSON.parse(localStorage.getItem('recents') || '[]'); } catch (e) { return []; } });

  // Dernières recherches (8 max, dédoublonnées), conservées dans ce navigateur.
  const remember = q => {
    const next = [q, ...recents.filter(x => x.toLowerCase() !== q.toLowerCase())].slice(0, 8);
    setRecents(next); localStorage.setItem('recents', JSON.stringify(next));
  };
  const forget = () => { setRecents([]); localStorage.removeItem('recents'); };

  // ── Navigation ──────────────────────────────────────────────────────────
  // Chaque écran visité (onglet, réglages, fiche d'un titre, saison, acteur) est une entrée de l'historique du navigateur :
  // « Retour » (bouton, balayage, souris) revient à l'écran d'avant au lieu de quitter l'appli. L'état de chaque écran est
  // gardé en mémoire pour le retrouver tel quel, sans rien recharger.
  const live = useRef({});
  live.current = { view, title, year, results, onPlex, selected, overview, season, episode, plex, summary, bundle, releases, cast, person, personPlex, fromPerson };
  const nav = useRef(null);
  if (!nav.current) {
    const sid = Date.now().toString(36);
    nav.current = { sid, seq: 0, id: sid + ':0', depth: (window.history.state && window.history.state.depth) || 0, snaps: {} };
  }
  // Une réponse réseau qui arrive après un changement d'écran est ignorée (sel : fiche du titre, rel : releases, res : résultats, per : acteur).
  const gen = useRef({ sel: 0, rel: 0, res: 0, per: 0 });
  const fresh = k => { const g = ++gen.current[k]; return () => g === gen.current[k]; };
  const lastQ = useRef('');

  const go = useCallback((to, replace) => {
    const n = nav.current;
    if (replace) window.history.replaceState({ app: n.id, depth: n.depth }, '', HASH[to]);
    else {
      n.snaps[n.id] = snapshotOf(live.current);
      n.id = n.sid + ':' + (++n.seq); n.depth += 1;
      window.history.pushState({ app: n.id, depth: n.depth }, '', HASH[to]);
      window.scrollTo(0, 0);
    }
    setView(to);
  }, []);
  // Remonte d'un écran ; s'il n'y a rien avant dans l'appli (page ouverte directement), on fait l'action de secours.
  const goBack = fallback => { if (nav.current.depth > 0) window.history.back(); else fallback(); };

  const restore = useCallback(s => {
    Object.keys(gen.current).forEach(k => { gen.current[k]++; });
    setView(s.view); setTitle(s.title); setYear(s.year); setResults(s.results); setOnPlex(s.onPlex); setSelected(s.selected); setOverview(s.overview);
    setSeason(s.season); setEpisode(s.episode); setPlex(s.plex); setSummary(s.summary); setBundle(s.bundle); setReleases(s.releases); setCast(s.cast);
    setPerson(s.person); setPersonPlex(s.personPlex); setFromPerson(s.fromPerson);
    setLoading(false); setMsg(null); setSugOpen(false);
  }, []);

  useEffect(() => {
    const n = nav.current;
    window.history.replaceState({ app: n.id, depth: n.depth }, '', HASH[viewFromHash(window.location.hash)]);
    const onPop = e => {
      n.snaps[n.id] = snapshotOf(live.current);
      if (e.state && e.state.app) { n.id = e.state.app; n.depth = e.state.depth || 0; }
      else { n.id = n.sid + ':' + (++n.seq); n.depth = 1; window.history.replaceState({ app: n.id, depth: n.depth }, ''); } // adresse modifiée à la main
      restore(n.snaps[n.id] || { ...BLANK, view: viewFromHash(window.location.hash) });
    };
    window.addEventListener('popstate', onPop);
    return () => window.removeEventListener('popstate', onPop);
  }, [restore]);

  const loadAlerts = useCallback(() => { axios.get('/api/alerts').then(r => setAlerts(r.data.items || [])).catch(() => {}); }, []);
  useEffect(() => { if (view === 'search') loadAlerts(); }, [view, loadAlerts]);
  useEffect(() => { const id = setInterval(loadAlerts, 10 * 60 * 1000); return () => clearInterval(id); }, [loadAlerts]);
  const dismissAlert = key => { setAlerts(a => a.filter(x => x.key !== key)); axios.post('/api/alerts/dismiss', { key }).catch(() => {}); };
  const dismissAllAlerts = () => { setAlerts([]); axios.post('/api/alerts/dismiss', { all: true }).catch(() => {}); };
  const openTab = v => { if (v !== live.current.view) go(v); };
  const leaveSettings = () => goBack(() => go('search', true));
  useEffect(() => {
    if (!notice) return;
    const id = setTimeout(() => setNotice(null), 6000);
    return () => clearTimeout(id);
  }, [notice]);

  const set = k => v => setForm(f => ({ ...f, [k]: v }));

  const loadConfig = useCallback(async () => {
    try {
      const { data } = await axios.get('/api/config');
      setVars({ srv: SERVER_NAMES[data.server || data.mediaServer] || 'Plex' });
      setStatus(data);
      setForm(f => ({
        ...f, indexerName: data.indexerName, indexerUrl: data.indexerUrl, tmdbLanguage: data.tmdbLanguage, tmdbRegion: data.tmdbRegion, qbitUrl: data.qbitUrl, qbitUser: data.qbitUser,
        qbitSavepath: data.qbitSavepath, qbitCategory: data.qbitCategory, plexUrl: data.plexUrl, jellyfinUrl: data.jellyfinUrl,
        mediaServer: data.mediaServer || data.server || 'plex',
        speed: String(data.speed ?? ''), processingTime: String(data.processingTime ?? '')
      }));
      if (data.lang !== getLang()) axios.post('/api/lang', { lang: getLang() }).catch(() => {});
      return data;
    } catch (e) { return null; /* backend pas prêt */ }
  }, []);

  const loadHealth = useCallback(async fresh => {
    try { const { data } = await axios.get('/api/health', { params: fresh ? { fresh: 1 } : {} }); setHealth(data); return data; } catch (e) { return null; }
  }, []);
  // Au tout premier lancement (rien de renseigné), on arrive directement sur les réglages.
  useEffect(() => {
    loadConfig().then(d => { if (d && (!d.indexerKeySet || !d.tmdbKeySet)) go('settings', true); });
    loadHealth();
  }, [loadConfig, loadHealth, go]);
  const loadMedia = useCallback(() => axios.get('/api/media/info').then(r => setPlexInfo(r.data)).catch(() => {}), []);
  useEffect(() => { loadMedia(); }, [loadMedia]);

  // Lien vers la fiche Plex ou Jellyfin. Plex :
  //  - iPhone / iPad : lien natif plex:// (ouvre l'appli Plex, un lien web n'y fait rien d'utile) ;
  //  - sinon app.plex.tv (vous y êtes en général déjà connecté, quelle que soit l'adresse de cette page) ;
  //  - « local » = l'interface web du serveur Plex lui-même.
  const isIOS = /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
  const plexUrl = (ratingKey, mode) => {
    if (!plexInfo?.server || !ratingKey) return null;
    // Jellyfin : l'interface web du serveur, sur le même hôte que cette page.
    if (plexInfo.server === 'jellyfin') return `http://${window.location.hostname}:${plexInfo.port}/web/index.html#!/details?id=${encodeURIComponent(ratingKey)}`;
    const key = encodeURIComponent('/library/metadata/' + ratingKey);
    if (mode === 'local') return `http://${window.location.hostname}:${plexInfo.port}/web/index.html#!/server/${plexInfo.machineId}/details?key=${key}`;
    if (mode === 'ios') return `plex://preplay/?metadataKey=${key}&server=${plexInfo.machineId}`;
    return `https://app.plex.tv/desktop/#!/server/${plexInfo.machineId}/details?key=${key}`;
  };
  // Pas de target=_blank pour plex:// (iOS l'ignore) ; les autres liens s'ouvrent dans un nouvel onglet.
  const plexAttrs = isIOS && plexInfo?.server === 'plex' ? {} : { target: '_blank', rel: 'noreferrer' };
  const mainMode = isIOS && plexInfo?.server === 'plex' ? 'ios' : undefined;
  // useCallback : le composant garde la même identité d'un rendu à l'autre (sinon le lien est recréé toutes les 5 s
  // par le suivi qBittorrent et un clic en cours peut être perdu).
  const PlexLink = useCallback(({ ratingKey, children }) => {
    const href = plexUrl(ratingKey, mainMode);
    return href
      ? <a className="plexlink" href={href} {...plexAttrs} onClick={e => e.stopPropagation()}>{children} ↗</a>
      : <>{children}</>;
  }, [plexInfo]);

  const saveConfig = async () => {
    try {
      await axios.post('/api/config', {
        tmdb: { key: form.tmdbKey, language: form.tmdbLanguage, region: form.tmdbRegion },
        indexer: { name: form.indexerName, url: form.indexerUrl, key: form.indexerKey },
        qbittorrent: { url: form.qbitUrl, user: form.qbitUser, pass: form.qbitPass, savepath: form.qbitSavepath, category: form.qbitCategory },
        mediaServer: form.mediaServer,
        plex: { url: form.plexUrl, token: form.plexToken },
        jellyfin: { url: form.jellyfinUrl, key: form.jellyfinKey },
        downloadSpeedMbps: form.speed === '' ? '' : parseFloat(form.speed),
        processingTimeSeconds: form.processingTime === '' ? '' : parseFloat(form.processingTime)
      });
      setForm(f => ({ ...f, tmdbKey: '', indexerKey: '', qbitPass: '', plexToken: '', jellyfinKey: '' }));
      await loadConfig();
      loadMedia();
      // On vérifie tout de suite que ça marche : le panneau reste ouvert tant qu'une connexion pose problème.
      const h = await loadHealth(true);
      const broken = h && ['tmdb', 'indexer', 'qbit', 'media'].some(k => h[k].ok === false);
      if (broken) setSmsg({ type: 'warn', text: t('Configuration enregistrée, mais une connexion pose problème : voir ci-dessous.') });
      else { setSmsg(null); setNotice({ type: 'ok', text: t('Configuration enregistrée.') }); leaveSettings(); }
    } catch (e) {
      setSmsg({ type: 'err', text: t('Erreur : {msg}', { msg: e.response?.data?.error || e.message }) });
    }
  };

  // Watchlist Plex : état du titre ouvert, puis ajout / retrait en un clic (Plex seulement).
  const wlParams = it => ({ type: it.type, tmdbId: it.id, title: it.title, year: it.year });
  useEffect(() => {
    setWl(null);
    if (!selected || plexInfo?.server !== 'plex') return;
    let stale = false;
    axios.get('/api/watchlist', { params: wlParams(selected) })
      .then(r => { if (!stale && r.data.available) setWl({ found: r.data.found, inList: r.data.inList }); })
      .catch(() => {});
    return () => { stale = true; };
  }, [selected, plexInfo]);
  const toggleWatchlist = async () => {
    const on = !wl.inList;
    setWl(w => ({ ...w, busy: true, error: null }));
    try {
      const { data } = await axios.post('/api/watchlist', { ...wlParams(selected), on });
      setWl({ found: true, inList: data.inList });
    } catch (e) { setWl(w => ({ ...w, busy: false, error: e.response?.data?.error || e.message })); }
  };

  const resetSelection = () => { gen.current.sel++; gen.current.rel++; setCast([]); setSelected(null); setOverview(null); setSeason(null); setEpisode(''); setPlex(null); setReleases([]); setSummary(null); setBundle(null); };

  // Affiche des résultats TMDB avec leur présence sur Plex. L'indexeur n'est interrogé qu'au clic sur un titre.
  const showItems = res => {
    setResults(res); setOnPlex({});
    const ok = fresh('res');
    axios.post('/api/media/batch', { items: res }).then(b => {
      if (!ok()) return;
      const m = {}; res.forEach((it, i) => { m[it.type + it.id] = b.data.present[i]; });
      setOnPlex(m);
    }).catch(() => {});
  };

  const handleSearch = async (e, override) => {
    if (e) e.preventDefault();
    const q = (override ?? title).trim();
    if (!q) return;
    if (override !== undefined) setTitle(override);
    const key = q.toLowerCase() + '|' + (override !== undefined ? '' : year);
    if (!(lastQ.current === key && live.current.results && !live.current.selected && !live.current.person)) go('search');
    lastQ.current = key;
    setSugOpen(false); setPerson(null); setFromPerson(null);
    setLoading(true); setResults(null); resetSelection(); setMsg(null);
    try {
      const r = await axios.get('/api/tmdb/search', { params: { q, year: override !== undefined ? '' : year } });
      const res = r.data.results || [];
      if (res.length) remember(r.data.corrected ? res[0].title : q);
      showItems(res);
      if (!(r.data.results || []).length) setMsg({ type: 'warn', text: t('Aucun film ni série trouvé. Essayez avec moins de mots ou une autre orthographe.') });
      else if (r.data.corrected) setMsg({ type: 'warn', text: t('Aucun titre exactement « {q} » : voici les plus proches (faute de frappe corrigée).', { q }) });
    } catch (err) {
      setMsg({ type: 'err', text: t('Erreur recherche : {msg}', { msg: err.response?.data?.error || err.message }) });
    }
    setLoading(false);
  };

  // Plex d'abord, puis l'indexeur si le contenu n'y est pas déjà.
  const findReleases = async (item, seasonObj, ep) => {
    setLoading(true); setPlex(null); setReleases([]); setSummary(null); setBundle(null); setMsg(null);
    const ok = fresh('rel');
    const params = {
      tmdbId: item.id, title: item.title, originalTitle: item.originalTitle, year: item.year, type: item.type,
      season: seasonObj?.number, episode: ep || undefined, episodes: seasonObj?.aired ?? seasonObj?.episodes
    };
    try {
      const p = await axios.get('/api/media/check', { params });
      if (!ok()) return;
      setPlex(p.data);
      if (!p.data.available) {
        const r = await axios.get('/api/search', { params });
        if (!ok()) return;
        setReleases(r.data.releases || []);
        setSummary(r.data.summary || null);
        setBundle(r.data.bundle || null);
        if (!(r.data.releases || []).length) setMsg({ type: 'warn', text: t('Aucune release trouvée sur {site}.', { site }) });
      }
    } catch (err) {
      if (!ok()) return;
      setMsg({ type: 'err', text: t('Erreur : {msg}', { msg: err.response?.data?.error || err.message }) });
    }
    setLoading(false);
  };

  // push = false quand l'appelant a déjà ouvert une entrée d'historique pour cet écran.
  const pick = async (item, push = true) => {
    if (push) go('search');
    resetSelection(); setSelected(item); setMsg(null);
    const ok = fresh('sel');
    axios.get('/api/tmdb/credits', { params: { type: item.type, id: item.id } }).then(r => { if (ok()) setCast(r.data.cast || []); }).catch(() => {});
    if (item.type === 'movie') return findReleases(item);
    setOverview('loading');
    try {
      const { data } = await axios.get('/api/series/overview', { params: { tmdbId: item.id, title: item.title, originalTitle: item.originalTitle } });
      if (!ok()) return;
      setOverview(data);
    } catch (err) {
      if (!ok()) return;
      setOverview(null);
      setMsg({ type: 'err', text: t('Erreur : {msg}', { msg: err.response?.data?.error || err.message }) });
    }
  };

  // Suggestions : on attend 250 ms après la dernière touche, et on ignore les réponses périmées.
  useEffect(() => {
    const q = title.trim();
    if (q.length < 2 || !sugOpen) { if (q.length < 2) setSugs([]); return; }
    let stale = false;
    const timer = setTimeout(() => {
      axios.get('/api/tmdb/suggest', { params: { q } })
        .then(r => { if (!stale) { setSugs(r.data.suggestions || []); setSugIdx(-1); } })
        .catch(() => {});
    }, 250);
    return () => { stale = true; clearTimeout(timer); };
  }, [title, sugOpen]);

  const openFromSuggestion = sg => {
    setSugOpen(false); setPerson(null); setFromPerson(null); setMsg(null);
    go('search');
    if (sg.kind === 'person') { setTitle(sg.name); return openPerson(sg.id, false); }
    setTitle(sg.title); remember(sg.title);
    showItems([sg]);
    pick(sg, false);
  };

  const onTitleKey = e => {
    if (!sugOpen || !sugs.length) return;
    if (e.key === 'ArrowDown') { e.preventDefault(); setSugIdx(i => (i + 1) % sugs.length); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); setSugIdx(i => (i <= 0 ? sugs.length - 1 : i - 1)); }
    else if (e.key === 'Escape') setSugOpen(false);
    else if (e.key === 'Enter' && sugIdx >= 0) { e.preventDefault(); openFromSuggestion(sugs[sugIdx]); }
  };

  // Fiche d'un acteur : tous ses films/séries, et lesquels sont déjà sur Plex.
  const openPerson = async (id, push = true) => {
    if (push) go('search');
    const ok = fresh('per');
    setPerson('loading'); setPersonPlex({}); setMsg(null);
    try {
      const { data } = await axios.get(`/api/tmdb/person/${id}`);
      if (!ok()) return;
      setPerson(data);
      const items = data.credits.map(c => ({ id: c.id, type: c.type, title: c.title, originalTitle: c.originalTitle, year: c.year }));
      const pr = await axios.post('/api/media/presence', { items });
      if (!ok()) return;
      const m = {}; data.credits.forEach((c, i) => { m[c.type + c.id] = pr.data.present[i]; });
      setPersonPlex(m);
    } catch (err) {
      if (!ok()) return;
      setPerson(null);
      setMsg({ type: 'err', text: t('Erreur : {msg}', { msg: err.response?.data?.error || err.message }) });
    }
  };

  const openFromPerson = c => {
    const p = personPlex[c.type + c.id];
    go('search');
    setFromPerson(person);
    setPerson(null);
    const item = { id: c.id, type: c.type, title: c.title, originalTitle: c.originalTitle, year: c.year, poster: c.poster, overview: c.overview || '' };
    setResults([item]);
    setOnPlex(p ? { [c.type + c.id]: { state: p.present ? 'complete' : 'absent', ratingKey: p.ratingKey } } : {});
    pick(item, false);
  };

  // Ouvre la fiche d'un titre du calendrier ou de la liste suivie, dans l'onglet Recherche.
  const openFromCalendar = async it => {
    go('search'); setPerson(null); setFromPerson(null); setMsg(null);
    const item = { id: it.id, type: it.type, title: it.title, originalTitle: it.originalTitle || it.title, year: it.year, poster: it.poster, overview: it.overview || '' };
    setResults(null);
    const ok = fresh('res');
    try {
      const pr = await axios.post('/api/media/presence', { items: [item] });
      const p = pr.data.present[0];
      if (ok()) setOnPlex({ [item.type + item.id]: { state: p.present ? 'complete' : 'absent', ratingKey: p.ratingKey } });
    } catch (e) { if (ok()) setOnPlex({}); }
    if (ok()) pick(item, false);
  };

  // Passer d'une saison à l'autre remplace l'entrée d'historique (un seul « Retour » ramène à la liste des saisons).
  const openSeason = s => { go('search', season !== null); setSeason(s); setEpisode(''); findReleases(selected, s, ''); };
  const backToSeasons = () => { setSeason(null); setEpisode(''); setPlex(null); setReleases([]); setSummary(null); setBundle(null); setMsg(null); };

  const handleDownload = async (r) => {
    const mark = v => setSent(s => ({ ...s, [r.id]: v }));
    mark('busy');
    try {
      const { data } = await axios.post('/api/download', { releaseId: r.id });
      mark(data.duplicate ? 'duplicate' : 'added');
    } catch (err) {
      mark(err.response?.data?.error || err.message);
    }
  };

  const isSent = r => sent[r.id] === 'added' || sent[r.id] === 'duplicate';
  // Un épisode après l'autre : chacun affiche son propre résultat, et un échec n'arrête pas les suivants.
  const grabAll = async items => {
    setBulk(items[0].id);
    for (const r of items.filter(x => !isSent(x))) {
      await handleDownload(r);
      await new Promise(done => setTimeout(done, 1500)); // sans cette pause, les indexeurs refusent les demandes en rafale
    }
    setBulk(null);
  };
  const epList = nums => nums.map(n => 'E' + n).join(', ');

  const bundleCard = () => {
    const { items, missing, upcoming } = bundle;
    const done = items.filter(isSent).length;
    const failed = items.filter(r => sent[r.id] && sent[r.id] !== 'busy' && !isSent(r));
    const running = bulk === items[0].id;
    const incomplete = missing.length > 0 || upcoming > 0 || (summary?.onPlex || []).length > 0;
    const n = bundle.episodes;
    return (
      <div className="card bundle">
        <div className="cta-row">
          <div style={{ flex: '1 1 220px', minWidth: 0 }}>
            <div className="star">{t('📦 PAS DE PACK : ÉPISODE PAR ÉPISODE')}</div>
            <div className="name">{incomplete ? t(n > 1 ? '{n} épisodes à récupérer' : '{n} épisode à récupérer', { n }) : t('Saison complète : {n} épisodes', { n })}</div>
            <div className="small" style={{ marginTop: 4 }}>{t('{size} Go au total · dispo sur {srv} dans ~{eta}', { size: bundle.sizeGB, eta: bundle.estimatedLabel })}</div>
          </div>
          <div className="grab">
            <button onClick={() => grabAll(items)} disabled={!!bulk || done === items.length}>
              {running ? t('⏳ Envoi {a}/{b}…', { a: done + 1, b: items.length })
                : done === items.length ? t('✅ Tout envoyé')
                : failed.length ? t('🔁 Réessayer ({n})', { n: items.length - done })
                : t(n > 1 ? '📥 Récupérer les {n} épisodes' : '📥 Récupérer l\'épisode', { n })}
            </button>
            {!running && failed.length > 0 && <div className="small graberr">{t('{n} envoi(s) en échec : {msg}', { n: failed.length, msg: sent[failed[0].id] })}</div>}
          </div>
        </div>
        {missing.length > 0 && <div className="banner err">{t(missing.length > 1 ? '⚠️ Saison incomplète : {list} introuvables sur {site}.' : '⚠️ Saison incomplète : {list} introuvable sur {site}.', { list: epList(missing), site })}</div>}
        {upcoming > 0 && <div className="banner warn">{t(upcoming > 1 ? '{n} épisodes pas encore diffusés.' : '{n} épisode pas encore diffusé.', { n: upcoming })}</div>}
        <details style={{ marginTop: 8 }}>
          <summary className="small" style={{ cursor: 'pointer' }}>{t('Voir les fichiers choisis')}</summary>
          {items.map(r => (
            <div key={r.id} className="small bline">
              <b>{epList(r.episodes)}</b> {r.quality} · {r.codec}{r.lang ? ` · ${r.lang}` : ''} · {t('{size} Go', { size: r.sizeGB })}
              {isSent(r) ? ' ✅' : sent[r.id] === 'busy' ? ' ⏳' : sent[r.id] ? ' ❌' : ''}
              <div className="arole">{r.title}</div>
            </div>
          ))}
        </details>
        {items.some(r => r.quality !== '1080p' || r.lang === 'VOSTFR') && (
          <div className="small" style={{ marginTop: 6 }}>
            {items.some(r => r.quality !== '1080p') && <div>{t('Pas en 1080p : {list}.', { list: items.filter(r => r.quality !== '1080p').map(r => `${epList(r.episodes)} (${r.quality})`).join(', ') })}</div>}
            {items.some(r => r.lang === 'VOSTFR') && <div>{t('En VOSTFR seulement : {list}.', { list: epList(items.filter(r => r.lang === 'VOSTFR').flatMap(r => r.episodes)) })}</div>}
          </div>
        )}
      </div>
    );
  };

  // Le résultat s'affiche sur le bouton lui-même : un message en haut de page passe inaperçu.
  const grabButton = r => {
    const s = sent[r.id];
    const done = s === 'added' || s === 'duplicate';
    return (
      <div className="grab">
        <button onClick={() => handleDownload(r)} disabled={s === 'busy' || done}>
          {s === 'busy' ? t('⏳ Envoi…') : s === 'added' ? t('✅ Envoyé') : s === 'duplicate' ? t('✅ Déjà dans qBittorrent') : t('📥 Récupérer')}
        </button>
        {s === 'added' && <div className="small">{t('Sur {srv} dans ~{eta}', { eta: r.estimatedLabel })}</div>}
        {s && s !== 'busy' && !done && <div className="small graberr">{t('Erreur : {msg}', { msg: s })}</div>}
      </div>
    );
  };

  useEffect(() => {
    const tick = async () => {
      try { setTorrents((await axios.get('/api/qbit/status')).data.torrents || []); } catch (e) { /* silencieux */ }
    };
    tick();
    const id = setInterval(tick, 5000);
    return () => clearInterval(id);
  }, []);

  // Pastille : verte si la connexion répond, rouge si elle échoue (survol = raison), grise si rien n'est renseigné.
  const dot = (ok, h) => {
    const state = h ? h.ok : (ok ? true : null);
    return <span className={'chip ' + (state === true ? 'ok' : state === false ? 'bad' : '')} title={h ? h.msg : ''}>{state === true ? '●' : '○'}</span>;
  };

  return (
    <SiteContext.Provider value={site}>
    <div className="wrap">
      <header>
        <h1>{t('🎬 Films et séries')}</h1>
        <div className="row">
          {status && <>
            <span className="small">TMDB {dot(status.tmdbKeySet, health?.tmdb)}</span>
            <span className="small">{site} {dot(status.indexerKeySet, health?.indexer)}</span>
            <span className="small">{SERVER_NAMES[status.server || status.mediaServer] || 'Plex'} {dot(!!status.server, health?.media)}</span>
            <span className="small">qBit {dot(status.qbitPassSet, health?.qbit)}</span>
          </>}
          <button className={'ghost' + (view === 'settings' ? ' on' : '')} aria-current={view === 'settings' ? 'page' : undefined}
            onClick={() => (view === 'settings' ? leaveSettings() : go('settings'))}>{t('⚙️ Réglages')}</button>
          <button className="ghost" title={t('Se déconnecter')} onClick={async () => { await axios.post('/api/auth/logout'); window.location.reload(); }}>⎋</button>
        </div>
      </header>

      {notice && <div className={'banner ' + notice.type} role="status" onClick={() => setNotice(null)}>{notice.text}</div>}

      {view === 'settings' && (
        <div className="settings">
          <div className="pagehead">
            <button className="ghost" onClick={leaveSettings}>{t('← Retour')}</button>
            <h2>{t('⚙️ Réglages')}</h2>
          </div>
          {smsg && <div className={'banner ' + smsg.type} style={{ marginTop: 0 }}>{smsg.text}</div>}
          {status && !status.indexerKeySet && (
            <div className="banner warn" style={{ marginTop: 0 }}>
              {t('Pour commencer, renseignez ci-dessous : la clé TMDB, l\'adresse et la clé API de votre indexeur Torznab (Prowlarr, Jackett ou un tracker compatible), puis qBittorrent. Plex ou Jellyfin est facultatif. Cliquez sur Enregistrer : chaque connexion est testée.')}
            </div>
          )}
          <Group title={t('TMDB (recherche)')} hint={t('Pour chercher les films et séries. La clé est gratuite.')} h={health?.tmdb}>
            <Field label={t('Clé API TMDB') + (status?.tmdbKeySet ? t(' (déjà enregistrée)') : '')} type="password" value={form.tmdbKey} onChange={set('tmdbKey')} placeholder={status?.tmdbKeySet ? t('•••••• (laisser vide pour garder)') : t('themoviedb.org → Réglages → API')} />
            <Field label={t('Langue des titres (TMDB)')} value={form.tmdbLanguage} onChange={set('tmdbLanguage')} placeholder={t('automatique (suit la langue de l\'interface)')} />
            <Field label={t('Pays des plateformes de streaming')} value={form.tmdbRegion} onChange={set('tmdbRegion')} placeholder={t('automatique (suit la langue de l\'interface)')} />
          </Group>
          <Group title={t('Indexeur (Torznab)')} h={health?.indexer}>
            <Field label={t('Nom de l\'indexeur (affiché dans l\'interface)')} value={form.indexerName} onChange={set('indexerName')} placeholder={t('Indexeur')} />
            <Field label={t('URL de l\'indexeur (Torznab)')} value={form.indexerUrl} onChange={set('indexerUrl')} placeholder="http://prowlarr:9696/1/" />
            <Field label={t('Clé API de l\'indexeur') + (status?.indexerKeySet ? t(' (déjà enregistrée)') : '')} type="password" value={form.indexerKey} onChange={set('indexerKey')} placeholder={status?.indexerKeySet ? t('•••••• (laisser vide pour garder)') : t('Collez la clé ici')} />
          </Group>
          <Group title="qBittorrent" hint={t('Le dossier est celui que qBittorrent voit ; la catégorie sert à retrouver vos téléchargements.')} h={health?.qbit}>
            <Field label={t('URL qBittorrent')} value={form.qbitUrl} onChange={set('qbitUrl')} placeholder="http://host.docker.internal:8080" />
            <Field label={t('Utilisateur qBittorrent')} value={form.qbitUser} onChange={set('qbitUser')} />
            <Field label={t('Mot de passe qBittorrent') + (status?.qbitPassSet ? t(' (déjà enregistré)') : '')} type="password" value={form.qbitPass} onChange={set('qbitPass')} placeholder={status?.qbitPassSet ? t('•••••• (laisser vide pour garder)') : ''} />
            <Field label={t('Dossier de téléchargement (chemin vu par qBittorrent)')} value={form.qbitSavepath} onChange={set('qbitSavepath')} placeholder="/downloads" />
            <Field label={t('Catégorie qBittorrent')} value={form.qbitCategory} onChange={set('qbitCategory')} placeholder="arr" />
          </Group>
          <Group title={t('Serveur de médias')} hint={t('Facultatif : sert à savoir ce que vous avez déjà.')} h={health?.media}>
            <div>
              <label htmlFor="media-server">{t('Serveur de médias')}</label>
              <select id="media-server" value={form.mediaServer} onChange={e => set('mediaServer')(e.target.value)}>
                <option value="plex">Plex</option>
                <option value="jellyfin">Jellyfin</option>
              </select>
            </div>
            {form.mediaServer === 'jellyfin' ? <>
              <Field label={t('URL Jellyfin')} value={form.jellyfinUrl} onChange={set('jellyfinUrl')} placeholder="http://host.docker.internal:8096" />
              <Field label={t('Clé API Jellyfin') + (status?.jellyfinKeySet ? t(' (déjà enregistrée)') : '')} type="password" value={form.jellyfinKey} onChange={set('jellyfinKey')} placeholder={status?.jellyfinKeySet ? t('•••••• (laisser vide pour garder)') : t('Tableau de bord → Clés API')} />
            </> : <>
              <Field label={t('URL Plex')} value={form.plexUrl} onChange={set('plexUrl')} placeholder="http://host.docker.internal:32400" />
              <Field label={t('Token Plex') + (status?.plexTokenSet ? t(' (déjà enregistré)') : '')} type="password" value={form.plexToken} onChange={set('plexToken')} placeholder={status?.plexTokenSet ? t('•••••• (laisser vide pour garder)') : ''} />
            </>}
          </Group>
          <Group title={t('Estimation du délai')} hint={t('Servent uniquement à afficher « dispo dans ~X ».')}>
            <Field label={t('Vitesse de connexion (Mbps)')} type="number" value={form.speed} onChange={set('speed')} />
            <Field label={t('Temps de traitement de l\'appli (s)')} type="number" value={form.processingTime} onChange={set('processingTime')} />
          </Group>
          <Group title={t('Interface')}>
            <div>
              <label htmlFor="ui-lang">{t('Langue de l\'interface')}</label>
              <select id="ui-lang" value={getLang()} onChange={e => { setLang(e.target.value); window.location.reload(); }}>
                {LANGS.map(([k, l]) => <option key={k} value={k}>{l}</option>)}
              </select>
            </div>
          </Group>
          <section className="group">
            <details>
              <summary style={{ cursor: 'pointer' }}><b>{t('Changer le mot de passe')}</b></summary>
              <div className="grid" style={{ marginTop: 10 }}>
                <Field label={t('Mot de passe actuel')} type="password" value={form.pwCurrent || ''} onChange={set('pwCurrent')} />
                <Field label={t('Nouveau mot de passe (8 caractères minimum)')} type="password" value={form.pwNew || ''} onChange={set('pwNew')} />
              </div>
              <button style={{ marginTop: 10 }} disabled={!form.pwCurrent || !form.pwNew} onClick={async () => {
                try {
                  await axios.post('/api/password', { current: form.pwCurrent, password: form.pwNew });
                  setForm(f => ({ ...f, pwCurrent: '', pwNew: '' }));
                  setSmsg({ type: 'ok', text: t('Mot de passe changé. Les autres appareils devront se reconnecter.') });
                } catch (e) { setSmsg({ type: 'err', text: t('Erreur : {msg}', { msg: e.response?.data?.error || e.message }) }); }
              }}>{t('Changer le mot de passe')}</button>
            </details>
          </section>
          <div className="savebar row">
            <button onClick={saveConfig}>{t('💾 Enregistrer')}</button>
            <button className="ghost" onClick={() => loadHealth(true)} title={t('Vérifie les réglages déjà enregistrés')}>{t('🔌 Tester les connexions')}</button>
            <span className="small">{t('Conservé après redémarrage (dossier ./data).')}</span>
          </div>
        </div>
      )}

      <div style={{ display: view === 'settings' ? 'none' : 'block' }}>
      <div className="tabs">
        <button className={'tab' + (view === 'search' ? ' on' : '')} onClick={() => openTab('search')}>{t('🔎 Recherche')}</button>
        <button className={'tab' + (view === 'cal' ? ' on' : '')} onClick={() => openTab('cal')}>{t('📅 Calendrier')}</button>
        <button className={'tab' + (view === 'hist' ? ' on' : '')} onClick={() => openTab('hist')}>{t('🕘 Historique')}</button>
      </div>

      {view === 'cal' && <Calendar onOpen={openFromCalendar} />}
      {view === 'hist' && <History />}

      <div style={{ display: view === 'search' ? 'block' : 'none' }}>
      <form className="search card" onSubmit={handleSearch}>
        <div className="suggest-wrap">
          <input placeholder={t('Film, série ou acteur (ex : South Park)')} value={title} autoFocus
            onChange={e => { setTitle(e.target.value); setSugOpen(true); }}
            onFocus={() => setSugOpen(true)}
            onBlur={() => setTimeout(() => setSugOpen(false), 150)}
            onKeyDown={onTitleKey} />
          {sugOpen && sugs.length > 0 && title.trim().length >= 2 && (
            <div className="suggest">
              {sugs.map((sg, i) => (
                <div key={sg.kind + (sg.type || '') + sg.id} className={'sug' + (i === sugIdx ? ' on' : '')}
                  onMouseDown={e => { e.preventDefault(); openFromSuggestion(sg); }} onMouseEnter={() => setSugIdx(i)}>
                  {(sg.kind === 'person' ? sg.photo : sg.poster) ? <img src={sg.kind === 'person' ? sg.photo : sg.poster} alt="" /> : <div className="noimg" />}
                  <div className="sugtxt">
                    <div className="sugtitle">{sg.kind === 'person' ? sg.name : sg.title}</div>
                    <div className="small">
                      {sg.kind === 'person'
                        ? `${t('👤 Acteur')}${sg.known ? ' · ' + sg.known : ''}`
                        : `${kindName(sg.type)}${sg.year ? ' · ' + sg.year : ''}`}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
        <input placeholder={t('Année')} value={year} onChange={e => setYear(e.target.value)} inputMode="numeric" />
        <button type="submit" disabled={loading}>{loading ? t('Recherche…') : t('Chercher')}</button>
      </form>

      {recents.length > 0 && !selected && !person && (
        <div className="recents">
          <span className="small">{t('Récent :')}</span>
          {recents.map(r => <button type="button" key={r} className="recent-chip" onClick={() => handleSearch(null, r)}>{r}</button>)}
          <button type="button" className="recent-chip clear" onClick={forget} title={t('Effacer l\'historique')}>✕</button>
        </div>
      )}

      {alerts.length > 0 && !results && !selected && !person && (
        <Alerts items={alerts} onOpen={openFromCalendar} onDismiss={dismissAlert} onDismissAll={dismissAllAlerts} />
      )}

      {msg && <div className={'banner ' + msg.type}>{msg.text}</div>}

      {person && (
        <PersonView person={person} presence={personPlex} PlexLink={PlexLink} onOpen={openFromPerson} onBack={() => goBack(() => setPerson(null))} />
      )}

      <div style={{ display: person ? 'none' : 'block' }}>
      {results && results.length > 0 && !selected && (
        <>
          <h2>{t('Résultats')}</h2>
          <div className="posters">
            {results.map(it => (
              <div key={it.type + it.id} role="button" tabIndex={0} className="poster" onClick={() => pick(it)} onKeyDown={e => { if (e.key === 'Enter') pick(it); }} title={it.overview}>
                {it.poster ? <img src={it.poster} alt="" /> : <div className="noimg">?</div>}
                <div className="ptitle">{it.title}</div>
                <div className="psub"><span className={'badge ' + (it.type === 'tv' ? 'h265' : '')}>{kindName(it.type)}</span> {it.year}</div>
                {(() => {
                  const p = onPlex[it.type + it.id];
                  if (!p) return null;
                  if (p.state === 'complete') return <div className="plexb ok"><PlexLink ratingKey={p.ratingKey}>{it.type === 'tv' ? t('✅ Complète sur {srv}') : t('✅ Sur {srv}')}</PlexLink></div>;
                  if (p.state === 'partial') return <div className="plexb mid"><PlexLink ratingKey={p.ratingKey}>{t('⚠️ Incomplète sur {srv} ({have}/{total} ép.)', { have: p.have, total: p.total })}</PlexLink></div>;
                  return <div className="plexb bad">{t('Pas sur {srv}')}</div>;
                })()}
              </div>
            ))}
          </div>
        </>
      )}

      {selected && (
        <div className="card sel">
          {selected.poster && <img src={selected.poster} alt="" />}
          <div style={{ flex: 1 }}>
            <div><b>{selected.title}</b> <span className="small">({selected.year}) — {kindName(selected.type)}</span></div>
            <div className="small" style={{ marginTop: 6 }}>{selected.overview.slice(0, 220)}{selected.overview.length > 220 ? '…' : ''}</div>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, alignItems: 'flex-end' }}>
            {fromPerson
              ? <button className="ghost" onClick={() => goBack(() => { resetSelection(); setPerson(fromPerson); })}>← {fromPerson.name}</button>
              : <button className="ghost" onClick={() => goBack(resetSelection)}>{t('← Autre résultat')}</button>}
            {plexUrl(onPlex[selected.type + selected.id]?.ratingKey, mainMode) && (
              <>
                <a className="plexbtn" href={plexUrl(onPlex[selected.type + selected.id].ratingKey, mainMode)} {...plexAttrs}>{t('▶ Ouvrir dans {srv}')}</a>
                {isIOS && plexInfo?.server === 'plex' && <a className="small" href={plexUrl(onPlex[selected.type + selected.id].ratingKey)} target="_blank" rel="noreferrer">{t('ou dans le navigateur ↗')}</a>}
                {plexInfo?.server === 'plex' && <a className="small" href={plexUrl(onPlex[selected.type + selected.id].ratingKey, 'local')} target="_blank" rel="noreferrer">{t('ou sur le serveur local ↗')}</a>}
              </>
            )}
            {wl && (wl.found
              ? <button className={wl.inList ? 'ghost' : ''} disabled={wl.busy} onClick={toggleWatchlist}
                  title={wl.inList ? t('Cliquer pour la retirer de la watchlist') : ''}>
                  {wl.busy ? t('⏳ Watchlist…') : wl.inList ? t('★ Dans ma watchlist Plex') : t('☆ Ajouter à ma watchlist Plex')}
                </button>
              : <span className="small">{t('Introuvable dans le catalogue Plex')}</span>)}
            {wl?.error && <span className="small graberr">{wl.error}</span>}
          </div>
        </div>
      )}

      {selected && cast.length > 0 && (
        <div className="cast">
          <div className="small" style={{ marginBottom: 6 }}>{t('Distribution — cliquez sur un acteur pour voir sa filmographie')}</div>
          <div className="castrow">
            {cast.map(c => (
              <button key={c.id} className="actor" onClick={() => { setFromPerson(null); openPerson(c.id); }} title={c.character}>
                {c.photo ? <img src={c.photo} alt="" /> : <div className="noimg" />}
                <div className="aname">{c.name}</div>
                {c.character && <div className="small arole">{c.character}</div>}
              </button>
            ))}
          </div>
        </div>
      )}

      {selected?.type === 'tv' && overview === 'loading' && <div className="banner">{t('⏳ Analyse des saisons sur {site} et {srv}…', { site })}</div>}

      {selected?.type === 'tv' && overview && overview !== 'loading' && !season && (
        <Seasons key={selected.id} seasons={overview.seasons} sent={sent} busy={bulk !== null} grabAll={grabAll} onOpen={openSeason} />
      )}

      {selected?.type === 'tv' && season && (
        <div className="row" style={{ marginTop: 16, flexWrap: 'wrap' }}>
          <button className="ghost" onClick={() => goBack(backToSeasons)}>{t('← Toutes les saisons')}</button>
          {/* Passer d'une saison à l'autre sans revenir en arrière. */}
          {overview?.seasons?.map(s => (
            <button key={s.number} className={'chipbtn' + (s.number === season.number ? ' on' : '')}
              disabled={loading || s.status === 'upcoming' || s.status === 'none'} onClick={() => { if (s.number !== season.number) openSeason(s); }}>S{s.number}</button>
          ))}
          <details style={{ marginLeft: 'auto' }}>
            <summary className="small" style={{ cursor: 'pointer' }}>{t('Un seul épisode ?')}</summary>
            <div className="row" style={{ marginTop: 8 }}>
              <input style={{ width: 120 }} placeholder={t('N° d\'épisode')} value={episode} onChange={e => setEpisode(e.target.value.replace(/\D/g, ''))} inputMode="numeric" />
              <button disabled={loading || !episode} onClick={() => findReleases(selected, season, episode)}>{t('Chercher')}</button>
            </div>
          </details>
        </div>
      )}

      {plex && plex.detail && <div className={'banner ' + (plex.available ? 'ok' : plex.present === false ? 'err' : 'warn')}>{plex.available ? '✅ ' : plex.present === false ? '❌ ' : 'ℹ️ '}{plex.detail}</div>}

      {summary && summary.onPlex && summary.onPlex.length > 0 && releases.length > 0 && (
        <div className="small" style={{ margin: '6px 2px' }}>
          {t('Déjà sur {srv}, donc masqués : {list}.', { list: summary.onPlex.map(n => 'E' + n).join(', ') })}
        </div>
      )}

      {plex && !plex.available && bundle && bundleCard()}

      {plex && !plex.available && !bundle && releases.length > 0 && (
        <div className="card cta">
          <div style={{ flex: 1 }}>
            <div className="star">{t('★ MEILLEURE VERSION')}</div>
            <div className="name">{releases[0].title}</div>
            <div className="small" style={{ marginTop: 4 }}>{t('{quality} · {codec} · {size} Go · {seeders} sources · dispo sur {srv} dans ~{eta}', { quality: releases[0].quality, codec: releases[0].codec, size: releases[0].sizeGB, seeders: releases[0].seeders, eta: releases[0].estimatedLabel })}</div>
          </div>
          {grabButton(releases[0])}
        </div>
      )}

      {releases.length > (bundle ? 0 : 1) && (
        <>
          <h2>{bundle ? t('Épisodes à l\'unité') : t('Autres versions')}</h2>
          {releases.slice(plex && !plex.available && !bundle ? 1 : 0).map((r, i) => (
            <div key={r.id} className="card release">
              <div>
                <div className="name">{r.title}</div>
                <div className="meta">
                  <span className="badge">{r.quality}</span>
                  <span className={'badge ' + r.codec.toLowerCase()}>{r.codec}</span>
                  {r.lang && <span className="badge">{r.lang}</span>}
                  {r.kind === 'pack' && <span className="badge h265">{summary && summary.total > summary.aired ? t('Pack saison ({aired}/{total} diffusés)', { aired: summary.aired, total: summary.total }) : t('Saison complète')}</span>}
                  {r.kind === 'partial' && <span className="badge">{t('Plusieurs épisodes')}</span>}
                  {r.kind === 'episode' && <span className="badge">{t('Épisode')}</span>}
                  <span className="badge">{t('{size} Go', { size: r.sizeGB })}</span>
                  <span className="badge">{t('🌱 {n} sources', { n: r.seeders })}</span>
                  <span className="badge">{t('⏱ ~{eta}', { eta: r.estimatedLabel })}</span>
                </div>
              </div>
              {grabButton(r)}
            </div>
          ))}
        </>
      )}

      </div>
      </div>

      {torrents.length > 0 && (
        <>
          <h2>{t('En cours de récupération')}</h2>
          {torrents.map(tr => (
            <div key={tr.hash} className="card" style={{ marginBottom: 10 }}>
              <div className="name">{tr.name}</div>
              <div className="bar"><div style={{ width: `${(tr.progress * 100).toFixed(1)}%` }} /></div>
              <div className="small">{tr.completed ? t('✅ Terminé') : t('{pct} % — {speed} Mo/s', { pct: (tr.progress * 100).toFixed(1), speed: (tr.dlspeed / 1024 / 1024).toFixed(2) })}</div>
            </div>
          ))}
        </>
      )}
      </div>

      <footer className="small tmdbnote">
        {t('Ce produit utilise l\'API TMDB mais n\'est ni approuvé ni certifié par TMDB.')}{' '}
        <a href="https://www.themoviedb.org" target="_blank" rel="noreferrer">themoviedb.org</a>
      </footer>
    </div>
    </SiteContext.Provider>
  );
}

export default App;
