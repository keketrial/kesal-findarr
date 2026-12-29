import React, { useState, useEffect, useCallback, useContext, useRef } from 'react';
import axios from 'axios';
import { t, locale } from './i18n';
import { SiteContext, AccessContext } from './site';
import Countries, { countryName, flag } from './Countries';

const PLATFORMS = [['all', t('Toutes')], ['netflix', 'Netflix'], ['prime', 'Prime Video'], ['disney', 'Disney+'], ['apple', 'Apple TV+'], ['canal', 'Canal+'], ['paramount', 'Paramount+']];

const longDate = d => {
  if (!d) return t('Date inconnue');
  const dt = new Date(d + 'T12:00:00');
  return dt.toLocaleDateString(locale(), { weekday: 'long', day: 'numeric', month: 'long', year: dt.getFullYear() === new Date().getFullYear() ? undefined : 'numeric' });
};
const shortDate = d => (d ? d.split('-').reverse().join('/') : '');
const dayMonth = d => new Date(d + 'T12:00:00').toLocaleDateString(locale(), { day: '2-digit', month: '2-digit' });
const keyOf = it => it.type + it.id;

// listed : clés (type + id) des titres de la liste d'un invité (null pour le propriétaire) ; onList(item) l'ajoute ou la retire.
// memo : filtres gardés d'une visite à l'autre ; onReady() : la liste est affichée.
export default function Calendar({ onOpen, listed, onList, memo, onReady }) {
  const site = useContext(SiteContext);
  const guest = useContext(AccessContext).role === 'guest'; // un invité regarde le calendrier, sans suivi ni téléchargement automatique
  const [platform, setPlatform] = useState(memo.platform || 'all');
  const [mode, setMode] = useState(memo.mode || 'soon');      // soon = calendrier à venir | new = sorties récentes
  const [type, setType] = useState(memo.type || 'all');
  const [items, setItems] = useState(null);
  const [failed, setFailed] = useState([]); // plateformes qui n'ont pas répondu
  const [countries, setCountries] = useState([]); // pays dont les sorties sont affichées
  const [reload, setReload] = useState(0);        // le choix de pays a changé
  const [presence, setPresence] = useState({});
  const [err, setErr] = useState(null);
  const [watch, setWatch] = useState({ enabled: true, items: [], log: [] });
  const [busy, setBusy] = useState(false);

  const loadWatch = useCallback(() => axios.get('/api/watch').then(r => setWatch(r.data)).catch(() => {}), []);
  useEffect(() => {
    if (guest) return;
    loadWatch(); const id = setInterval(loadWatch, 20000); return () => clearInterval(id);
  }, [loadWatch, guest]);

  useEffect(() => {
    let stale = false;
    setItems(null); setErr(null); setPresence({}); setFailed([]);
    axios.get('/api/tmdb/streaming', { params: { platform, when: mode, type } })
      .then(r => {
        if (stale) return;
        const list = r.data.items || [];
        setItems(list);
        setFailed(r.data.failed || []);
        setCountries(r.data.countries || []);
        axios.post('/api/media/presence', { items: list }).then(p => {
          if (stale) return;
          const m = {}; list.forEach((it, i) => { m[keyOf(it)] = p.data.present[i]; });
          setPresence(m);
        }).catch(() => {});
      })
      .catch(e => { if (!stale) setErr(e.response?.data?.error || e.message); });
    return () => { stale = true; };
  }, [platform, mode, type, reload]);

  useEffect(() => { Object.assign(memo, { platform, mode, type }); }, [memo, platform, mode, type]);
  const ready = useRef(onReady);
  ready.current = onReady;
  useEffect(() => { if (items) ready.current(); }, [items]);

  const followed = new Set(watch.items.map(keyOf));
  const every = (watch.prefs && watch.prefs.everyMin) || 15;

  const follow = async it => {
    try { setWatch((await axios.post('/api/watch', { id: it.id, type: it.type, title: it.title, originalTitle: it.originalTitle, year: it.year, date: it.date, poster: it.poster, season: it.season })).data); }
    catch (e) { setErr(e.response?.data?.error || e.message); }
  };
  const unfollow = async it => {
    if (!window.confirm(t('Ne plus suivre « {title} » ?', { title: it.title }))) return;
    setWatch((await axios.delete(`/api/watch/${keyOf(it)}`)).data);
  };
  const setItem = async (it, patch) => {
    try { setWatch((await axios.post(`/api/watch/${keyOf(it)}`, patch)).data); }
    catch (e) { setErr(e.response?.data?.error || e.message); }
  };
  const fetchNow = async it => {
    setBusy(true);
    try {
      const { data } = await axios.post(`/api/watch/${keyOf(it)}/get`);
      setWatch(data); setErr(data.problem ? `${it.title} : ${data.problem}` : null);
    } catch (e) { setErr(e.response?.data?.error || e.message); }
    setBusy(false);
  };
  const toggleAuto = async () => setWatch((await axios.post('/api/watch/enabled', { enabled: !watch.enabled })).data);
  const setPref = async (key, value) => {
    try { setWatch((await axios.post('/api/watch/prefs', { [key]: value })).data); }
    catch (e) { setErr(e.response?.data?.error || e.message); }
  };
  const runNow = async () => {
    setBusy(true);
    try { setWatch((await axios.post('/api/watch/run')).data); } catch (e) { setErr(e.response?.data?.error || e.message); }
    setBusy(false);
  };

  // Calendrier : regroupé par jour.
  const groups = [];
  if (items && mode === 'soon') {
    items.forEach(it => {
      const last = groups[groups.length - 1];
      if (last && last.date === it.date) last.items.push(it); else groups.push({ date: it.date, items: [it] });
    });
  }

  const card = it => {
    const p = presence[keyOf(it)];
    const on = followed.has(keyOf(it));
    return (
      <div key={keyOf(it)} className="poster calcard">
        <div role="button" tabIndex={0} onClick={() => onOpen(it)} onKeyDown={e => { if (e.key === 'Enter') onOpen(it); }} style={{ cursor: 'pointer' }}>
          {it.poster ? <img src={it.poster} alt="" /> : <div className="noimg">?</div>}
          <div className="ptitle">{it.title}</div>
        </div>
        <div className="psub"><span className={'badge ' + (it.type === 'tv' ? 'h265' : '')}>{it.type === 'tv' ? t('Série') : t('Film')}</span> {mode === 'new' ? shortDate(it.date) : ''}</div>
        {it.tag && <div className="small eptag">{it.tag}</div>}
        {countries.length > 1 && Object.keys(it.dates || {}).length > 0 && (
          <div className="small cdates">{countries.filter(c => it.dates[c]).map(c => <span key={c} title={countryName(c)}>{flag(c)} {dayMonth(it.dates[c])}</span>)}</div>
        )}
        <div className="pfs">{(it.platforms || []).map(n => <span key={n} className={'pf pf-' + n.split(/[ +]/)[0].toLowerCase()}>{n}</span>)}</div>
        {p && (p.present ? <div className="plexb ok">✅ {it.type === 'tv' ? t('Série sur {srv}') : t('Déjà sur {srv}')}</div> : null)}
        {guest ? (listed && (listed.has(keyOf(it))
          ? <button className="followed" onClick={() => onList(it)} title={t('Retirer de ma liste')}>{t('★ Dans ma liste')}</button>
          : <button className="follow" onClick={() => onList(it)}>{t('☆ Ma liste')}</button>)) : on
          ? <button className="followed" onClick={() => unfollow(it)}>{t('✓ Suivi')}</button>
          : <button className="follow" onClick={() => follow(it)} title={t('Télécharger automatiquement dès que c\'est sur {site}', { site })}>{t('＋ Suivre')}</button>}
      </div>
    );
  };

  return (
    <div style={{ marginTop: 16 }}>
      {!guest && <>
      <div className="card">
        <div className="row" style={{ justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
          <div>
            <b>{t('🤖 Téléchargement automatique')}</b>
            <div className="small">{t('Chaque titre suivi est en Auto (récupéré dès qu\'il est chez {site}, puis rangé) ou en Manuel (vous êtes prévenu et vous décidez).', { site })}</div>
          </div>
          <div className="row" style={{ gap: 8 }}>
            <button className={watch.enabled ? '' : 'ghost'} onClick={toggleAuto}>{watch.enabled ? t('● Activé') : t('○ En pause')}</button>
            <button className="ghost" onClick={runNow} disabled={busy || watch.running}>{busy || watch.running ? t('Vérification…') : t('Vérifier maintenant')}</button>
          </div>
        </div>
        {watch.prefs && (
          <div className="prefs">
            <div>
              <label htmlFor="pref-lang">{t('Langue exigée')}</label>
              <select id="pref-lang" value={watch.prefs.lang} onChange={e => setPref('lang', e.target.value)}>
                <option value="multivff">MULTI VFF</option>
                <option value="multi">{t('MULTI (toute version française)')}</option>
                <option value="vf">{t('En français (MULTI ou VF)')}</option>
                <option value="any">{t('Peu importe')}</option>
              </select>
            </div>
            <div>
              <label htmlFor="pref-codec">{t('Codec exigé')}</label>
              <select id="pref-codec" value={watch.prefs.codec} onChange={e => setPref('codec', e.target.value)}>
                <option value="h265">H265</option>
                <option value="h265av1">{t('AV1 de préférence, sinon H265')}</option>
                <option value="av1">AV1</option>
                <option value="any">{t('Peu importe')}</option>
              </select>
            </div>
            {watch.prefs.codec === 'h265av1' && (
              <div>
                <label htmlFor="pref-av1">{t('Si l\'AV1 tarde')}</label>
                <select id="pref-av1" value={String(watch.prefs.av1Days || 0)} onChange={e => setPref('av1Days', Number(e.target.value))}>
                  <option value="0">{t('Prendre le H265 tout de suite')}</option>
                  {[1, 2, 3, 5, 7].map(d => <option key={d} value={d}>{t('Attendre l\'AV1 {n} jours avant le H265', { n: d })}</option>)}
                </select>
              </div>
            )}
            {watch.prefs.lang !== 'any' && (
              <div>
                <label htmlFor="pref-vost">{t('Si la version française tarde')}</label>
                <select id="pref-vost" value={String(watch.prefs.vostfrDays || 0)} onChange={e => setPref('vostfrDays', Number(e.target.value))}>
                  <option value="0">{t('Attendre toujours la version française')}</option>
                  {[2, 3, 5, 7, 14].map(d => <option key={d} value={d}>{t('Prendre la VOSTFR après {n} jours', { n: d })}</option>)}
                </select>
              </div>
            )}
            <div>
              <label htmlFor="pref-every">{t('Lire les nouveautés de {site}', { site })}</label>
              <select id="pref-every" value={String(every)} onChange={e => setPref('everyMin', Number(e.target.value))}>
                {[...new Set([15, 30, 60, 120, every])].sort((a, b) => a - b).map(n => <option key={n} value={n}>{t('Toutes les {n} minutes', { n })}</option>)}
              </select>
            </div>
            <div className="small" style={{ flexBasis: '100%' }}>{t('Un titre suivi attend la version choisie, aussi longtemps qu\'il faut. Le bouton « Récupérer » n\'est pas concerné.')}</div>
          </div>
        )}
      </div>

      <h2>{t('Ma liste suivie ({n})', { n: watch.items.length })}</h2>
      {watch.items.length === 0 && <div className="small">{t('Rien de suivi pour l\'instant : cliquez sur « ＋ Suivre » sous une affiche ci-dessous.')}</div>}
      {watch.items.map(it => (
        <div key={keyOf(it)} className="card watchrow">
          {it.poster && <img src={it.poster} alt="" />}
          <div style={{ flex: 1, minWidth: 0 }}>
            <div className="name"><span role="button" tabIndex={0} style={{ cursor: 'pointer' }} onClick={() => onOpen(it)} onKeyDown={e => { if (e.key === 'Enter') onOpen(it); }}>{it.title}</span>{' '}
              <span className="small">{it.type === 'tv' ? t('Série · saison {n}', { n: it.sinceSeason || 1 }) : t('Film')}{it.date ? ` · ${shortDate(it.date)}` : ''}</span></div>
            <div className="small" style={{ marginTop: 4 }}>{it.note}</div>
            <div className="watchopts">
              <select aria-label={t('Mode de « {title} »', { title: it.title })} value={it.mode || 'auto'} onChange={e => setItem(it, { mode: e.target.value })}>
                <option value="auto">{t('Auto : télécharger et ranger')}</option>
                <option value="manual">{t('Manuel : me prévenir')}</option>
              </select>
              <select aria-label={t('Langue de « {title} »', { title: it.title })} value={it.lang || ''} onChange={e => setItem(it, { lang: e.target.value })}>
                <option value="">{t('Langue : réglage général')}</option>
                <option value="multivff">MULTI VFF</option>
                <option value="multi">{t('MULTI (toute version française)')}</option>
                <option value="vf">{t('En français (MULTI ou VF)')}</option>
                <option value="any">{t('Peu importe')}</option>
              </select>
              {it.ready && <button onClick={() => fetchNow(it)} disabled={busy}>{t('📥 Télécharger')}</button>}
            </div>
          </div>
          <button className="ghost" onClick={() => unfollow(it)} title={t('Ne plus suivre')}>✕</button>
        </div>
      ))}
      {watch.log.length > 0 && (
        <details style={{ marginTop: 8 }}>
          <summary className="small" style={{ cursor: 'pointer' }}>{t('Journal des téléchargements automatiques')}</summary>
          {watch.log.slice(0, 12).map((l, i) => <div key={i} className="small">{new Date(l.t).toLocaleString(locale(), { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' })} — {l.text}</div>)}
        </details>
      )}
      </>}

      <h2>{mode === 'soon' ? t('Calendrier des sorties') : t('Sorties récentes')}</h2>
      <Countries onChange={() => setReload(n => n + 1)} />
      <div className="row filters" style={{ gap: 8, marginBottom: 10 }}>
        {[['soon', t('📅 À venir')], ['new', t('🆕 Récentes')]].map(([k, l]) => <button key={k} className={'chipbtn' + (mode === k ? ' on' : '')} onClick={() => setMode(k)}>{l}</button>)}
        <span style={{ width: 10 }} />
        {[['all', t('Tout')], ['movie', t('Films')], ['tv', t('Séries')]].map(([k, l]) => <button key={k} className={'chipbtn' + (type === k ? ' on' : '')} onClick={() => setType(k)}>{l}</button>)}
      </div>
      <div className="row filters" style={{ gap: 8, marginBottom: 14 }}>
        {PLATFORMS.map(([k, l]) => <button key={k} className={'chipbtn' + (platform === k ? ' on' : '')} onClick={() => setPlatform(k)}>{l}</button>)}
      </div>

      {err && <div className="banner err">{err}</div>}
      {failed.length > 0 && <div className="banner warn">{t('Sans réponse pour l\'instant : {list}. Ces titres manquent ci-dessous, revenez dans un moment.', { list: failed.join(', ') })}</div>}
      {!items && !err && <div className="banner">{t('⏳ Chargement…')}</div>}
      {items && items.length === 0 && <div className="small">{t('Rien d\'annoncé pour cette sélection.')}</div>}

      {mode === 'soon' && groups.map(g => (
        <div key={g.date}>
          <div className="caldate">{longDate(g.date)}</div>
          <div className="posters">{g.items.map(card)}</div>
        </div>
      ))}
      {mode === 'new' && items && platform !== 'all' && <div className="posters">{items.map(card)}</div>}
      {/* « Toutes » : un bloc par plateforme, sinon la première de la liste cache les autres. */}
      {mode === 'new' && items && platform === 'all' && PLATFORMS.slice(1).map(([key, name]) => {
        const list = items.filter(it => (it.platforms || []).includes(name));
        if (!list.length) return null;
        return (
          <div key={key}>
            <div className="pfhead">
              <div className="caldate">{name}</div>
              {list.length > 6 && <button className="chipbtn" onClick={() => setPlatform(key)}>{t('Voir les {n} ›', { n: list.length })}</button>}
            </div>
            <div className="posters">{list.slice(0, 6).map(card)}</div>
          </div>
        );
      })}
      <div className="small" style={{ marginTop: 14 }}>{guest
        ? t('Disponibilités et annonces fournies par TMDB. Les dates des films sont celles de sortie.')
        : t('Disponibilités et annonces fournies par TMDB. Les dates des films sont celles de sortie ; le téléchargement ne démarre que lorsque {site} propose le titre.', { site })}</div>
    </div>
  );
}
