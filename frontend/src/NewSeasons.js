import React, { useState, useEffect, useCallback } from 'react';
import axios from 'axios';
import { t, date, locale } from './i18n';
import { summary, confirmBig, sendAll } from './send';

const FIRST = 3; // séries montrées avant « Voir les {n} »
const pad = n => 'S' + String(n).padStart(2, '0');
// « saison 9 », « saisons 20 à 23 », « saisons 2, 4 »
const seasonsText = l => (l.length === 1 ? t('Saison {n}', { n: l[0] })
  : l.length > 2 && l[l.length - 1] - l[0] === l.length - 1 ? t('Saisons {a} à {b}', { a: l[0], b: l[l.length - 1] }) : t('Saisons {list}', { list: l.join(', ') }));

function Row({ r, site, work, canSearch, onOpen, onGet, onCheck, onFollow, onHide }) {
  const a = r.check;
  const busy = work?.id === r.id && !work.error;
  const sending = !!work && !work.error; // un seul envoi à la fois
  const can = a && (a.state === 'ready' || a.state === 'other');
  const ongoing = r.aired < r.episodes;
  const rest = ongoing && !r.followed && !a?.paused; // des épisodes viendront : on suit la suite en même temps
  const line = (cls, head, ...more) => <div className="rstate"><b className={cls}>{head}</b>{more.filter(Boolean).map((m, i) => <div key={i} className="small">{m}</div>)}</div>;
  const state = () => {
    if (busy && work.step === 'check') return <div className="loadline rstate"><span className="spin sm" aria-hidden="true" /> {t('Recherche sur {site}…', { site })}</div>;
    if (!a) return null;
    const missing = a.missing && t('Introuvable pour l\'instant : {list}.', { list: a.missing });
    switch (a.state) {
      case 'ready': return line('ok', t('🟢 Disponible sur {site}', { site }), summary(a), missing);
      case 'other': return line('mid', a.low ? t('🟡 Disponible, mais seulement en basse qualité') : t('🟡 Disponible, mais pas en {want}', { want: a.want }), summary(a), missing);
      case 'check': return line('mid', t('🟡 Des versions à vérifier vous-même'), t('Seulement des intégrales, qui contiennent plus que ce qui est demandé.'));
      case 'none': return line('', t('⏳ Pas encore disponible sur {site}', { site }));
      default: return null;
    }
  };
  return (
    <div className="card reqrow">
      {r.poster ? <img src={r.poster} alt="" /> : <div className="noimg" />}
      <div className="rbody">
        <div className="name"><span role="button" tabIndex={0} style={{ cursor: 'pointer' }} onClick={() => onOpen(r)} onKeyDown={e => { if (e.key === 'Enter') onOpen(r); }}>{r.title}</span>{' '}
          <span className="small">· {seasonsText(r.seasons)}</span></div>
        <div className="small">{ongoing
          ? t('{s} en cours : {a} épisodes sortis sur {b}', { s: pad(r.seasons[r.seasons.length - 1]), a: r.aired, b: r.episodes })
          : t('{s} sortie à partir du {date}', { s: pad(r.seasons[r.seasons.length - 1]), date: date(r.date) })}</div>
        {state()}
        {work?.id === r.id && work.error && <div className="small graberr" style={{ maxWidth: 'none' }}>{t('Erreur : {msg}', { msg: work.error })}</div>}
        <div className="rbtns">
          {can && <button className={a.state === 'other' ? 'ghost' : ''} disabled={sending} onClick={() => onGet(r, rest)}>
            {busy && work.step === 'send' ? t('⏳ Envoi {a}/{b}…', { a: work.a, b: work.b })
              : rest ? t('📥 Télécharger et suivre la suite') : a.state === 'other' ? t('📥 Télécharger quand même') : t('📥 Télécharger')}</button>}
          {!a && canSearch && <button disabled={sending} onClick={() => onCheck(r)}>{t('🔎 Chercher sur {site}', { site })}</button>}
          {a?.state === 'check' && <button onClick={() => onOpen(r)}>{t('Voir les versions')}</button>}
          {!r.followed && canSearch && <button className="ghost" disabled={busy} onClick={() => onFollow(r)} title={t('Télécharger automatiquement dès que c\'est sur {site}', { site })}>{t('＋ Suivre')}</button>}
          <button className="ghost" disabled={busy} onClick={() => onHide(r, true)}>{t('Ça ne m\'intéresse pas')}</button>
        </div>
      </div>
    </div>
  );
}

// Accueil du propriétaire : les saisons sorties après la dernière qu'il possède, pour toutes les séries de sa bibliothèque.
export default function NewSeasons({ data, site, canSearch, onData, onOpen, onDone, onFollowed }) {
  const [all, setAll] = useState(false);
  const [old, setOld] = useState(false);
  const [work, setWork] = useState(null); // { id, step: 'check' | 'send', a, b } ou { id, error }
  const load = useCallback(() => axios.get('/api/seasons').then(r => onData(r.data)).catch(() => {}), [onData]);
  useEffect(() => {
    if (!data.running) return;
    const id = setTimeout(load, 4000);
    return () => clearTimeout(id);
  }, [data, load]);

  const fail = (r, e) => setWork({ id: r.id, error: e.response?.data?.error || e.message });
  const check = async r => {
    setWork({ id: r.id, step: 'check' });
    const { data: a } = await axios.get(`/api/seasons/${r.id}/check`);
    return a;
  };
  const look = async r => { try { await check(r); setWork(null); load(); } catch (e) { fail(r, e); } };
  // La réponse affichée peut dater de la veille : on regarde d'abord ce qu'il y a maintenant.
  const get = async (r, rest) => {
    try {
      const a = await check(r);
      if (!a || !(a.state === 'ready' || (a.state === 'other' && r.check.state === 'other'))) { setWork(null); load(); return; }
      if (!confirmBig(r.title, a)) { setWork(null); return; }
      const error = await sendAll(a.items, { item: { type: 'tv', id: r.id } }, (x, b) => setWork({ id: r.id, step: 'send', a: x, b }));
      if (error) { setWork({ id: r.id, error }); load(); return; }
      if (rest) { onData((await axios.post(`/api/seasons/${r.id}`, { follow: true })).data); onFollowed(); } else load();
      setWork(null);
      onDone(rest ? t('📥 « {title} » envoyé au téléchargement, la suite est suivie.', { title: r.title }) : t('📥 « {title} » envoyé au téléchargement.', { title: r.title }));
    } catch (e) { fail(r, e); load(); }
  };
  const follow = async r => {
    try {
      onData((await axios.post(`/api/seasons/${r.id}`, { follow: true })).data); onFollowed();
      onDone(t('🤖 « {title} » est suivie à partir de la saison {n}.', { title: r.title, n: r.seasons[r.seasons.length - 1] }));
    } catch (e) { fail(r, e); }
  };
  const hide = async (r, on) => { try { onData((await axios.post(`/api/seasons/${r.id}`, { hide: on })).data); } catch (e) { fail(r, e); } };
  const run = async () => { try { onData((await axios.post('/api/seasons/run')).data); } catch (e) { /* le bouton reste là */ } };

  const recent = data.items.filter(r => r.recent), older = data.items.filter(r => !r.recent);
  const shown = [...(all ? recent : recent.slice(0, FIRST)), ...(all && old ? older : [])];
  if (!data.on || (!data.items.length && !data.hidden.length)) return null;
  const open = all || !recent.length;
  return (
    <div className="alerts newseasons">
      <div className="pfhead">
        <h2 style={{ margin: 0 }}>{t('📺 Nouvelles saisons de vos séries')}</h2>
        {recent.length > FIRST && <button className="chipbtn" onClick={() => setAll(x => !x)}>{all ? t('Réduire') : t('Voir les {n} ›', { n: recent.length })}</button>}
      </div>
      {shown.map(r => <Row key={r.id} r={r} site={site} work={work} canSearch={canSearch} onOpen={onOpen} onGet={get} onCheck={look} onFollow={follow} onHide={hide} />)}
      {open && (
        <div className="nsfoot small">
          {older.length > 0 && <button className="ghost" onClick={() => { setAll(true); setOld(o => !(o && all)); }}>{all && old ? t('Masquer les plus anciennes') : t('Voir aussi celles de plus d\'un an ({n})', { n: older.length })}</button>}
          <div className="reqlast">{data.running ? t('Comparaison de votre bibliothèque avec TMDB…') : data.at > 0 && t('Vérifié le {at}', { at: new Date(data.at).toLocaleString(locale(), { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' }) })}
            <button className="ghost" disabled={data.running} onClick={run} title={t('Se fait tout seul une fois par jour.')}>{t('🔄 Vérifier maintenant')}</button></div>
          {data.hidden.length > 0 && (
            <details>
              <summary style={{ cursor: 'pointer' }}>{t('Séries qui ne vous intéressent plus ({n})', { n: data.hidden.length })}</summary>
              {data.hidden.map(h => <div key={h.id} className="row nshid"><span>{h.title}</span><button className="ghost" onClick={() => hide(h, false)}>{t('Remettre')}</button></div>)}
            </details>
          )}
          {data.unknown.length > 0 && <div>{t('Non comparées, car {srv} ne les a pas reconnues : {list}', { list: data.unknown.slice(0, 8).join(', ') + (data.unknown.length > 8 ? '…' : '') })}</div>}
        </div>
      )}
    </div>
  );
}
