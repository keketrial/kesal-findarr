import React, { useState, useEffect, useRef, useCallback } from 'react';
import axios from 'axios';
import { t, date, locale } from './i18n';

const when = ts => new Date(ts).toLocaleString(locale(), { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
const kindName = type => (type === 'tv' ? t('Série') : t('Film'));
// « · S02, S03 » quand la demande porte sur des saisons précises
export const seasonList = r => (r.seasons && r.seasons.length ? ' · ' + r.seasons.map(n => 'S' + String(n).padStart(2, '0')).join(', ') : '');
const uniq = l => [...new Set(l.filter(Boolean))].join('/');
const slot = r => r.id + r.status; // une réponse par demande et par état
const BIG_GB = 100; // au-delà, on redemande avant de tout télécharger

// La version à prendre, en une ligne : « S01 E1-E8 · 1080p · H265 · MULTI · 12.40 Go · 34 sources ».
const summary = a => {
  const { items } = a;
  return [
    a.episodes, uniq(items.map(x => x.quality)), uniq(items.map(x => x.codec)), uniq(items.map(x => x.lang)), t('{size} Go', { size: a.sizeGB }),
    t('🌱 {n} sources', { n: Math.min(...items.map(x => x.seeders)) }), items.length > 1 && t('{n} fichiers', { n: items.length })
  ].filter(Boolean).join(' · ');
};

// Une demande : l'appli regarde elle-même si le titre est disponible, et ne propose que ce qui a un sens.
// `a` : réponse de /check ; 'busy' tant qu'elle cherche ; { error } si elle n'a pas pu.
function Row({ r, a, site, hasServer, work, onOpen, onStatus, onGet, onCheck }) {
  const follow = r.status === 'follow';
  const open = () => onOpen({ id: r.tmdbId, type: r.type, title: r.title, originalTitle: a?.originalTitle || r.title, year: r.year, poster: r.poster, overview: '' });
  const sending = !!work && !work.error; // un seul envoi à la fois
  const busy = sending && work.id === r.id;
  const got = a && a !== 'busy' && !a.error ? a : null;
  const canGet = got && (got.state === 'ready' || got.state === 'other');
  const rest = got?.more && !got.paused; // des épisodes viendront plus tard : le téléchargement automatique s'en charge

  const line = (cls, head, ...more) => <div className="rstate"><b className={cls}>{head}</b>{more.filter(Boolean).map((m, i) => <div key={i} className="small">{m}</div>)}</div>;
  const state = () => {
    if (!a || a === 'busy') return <div className="loadline rstate"><span className="spin sm" aria-hidden="true" /> {t('Recherche sur {site}…', { site })}</div>;
    if (a.error) return line('mid', t('⚠️ Vérification impossible'), a.error);
    const paused = a.paused && t('Le téléchargement automatique est en pause : réactivez-le dans l\'onglet Calendrier.');
    const missing = a.missing && t('Introuvable pour l\'instant : {list}.', { list: a.missing });
    const name = a.items.length === 1 && a.items[0].title;
    switch (a.state) {
      case 'here': return line('ok', t('✅ Déjà sur {srv}'));
      case 'sent': return line('ok', t('📥 Déjà envoyé au téléchargement'), a.more ? t('Des épisodes sont encore à venir.') : hasServer && t('La demande se fermera toute seule à son arrivée sur {srv}.'));
      case 'ready': return line('ok', t('🟢 Disponible'), summary(a), name, missing);
      case 'other': return line('mid', a.low ? t('🟡 Disponible, mais seulement en basse qualité') : t('🟡 Disponible, mais pas en {want}', { want: a.want }), summary(a), name, missing, paused);
      case 'check': return line('mid', t('🟡 Des versions à vérifier vous-même'), r.type === 'tv' ? t('Seulement des intégrales, qui contiennent plus que ce qui est demandé.') : t('Leur nom ne permet pas d\'être sûr que c\'est le bon film.'));
      case 'noindexer': return line('mid', t('Aucun indexeur réglé'), t('Ajoutez-en un dans ⚙️ Réglages pour voir ce qui est disponible.'));
      default: return line('', a.date ? t('⏳ Pas encore disponible : sort le {date}', { date: date(a.date) }) : t('⏳ Pas encore disponible sur {site}', { site }),
        a.cam && t('Seulement filmé au cinéma pour l\'instant.'), paused);
    }
  };

  const ghost = (text, act, title) => <button className="ghost" disabled={busy} title={title} onClick={act}>{text}</button>;
  const later = (text, main) => <button className={main ? '' : 'ghost'} disabled={busy} title={t('Téléchargé tout seul dès qu\'une version convient. L\'invité est prévenu.')} onClick={() => onStatus(r, 'follow')}>{text}</button>;
  // Fermer à la main : utile seulement quand rien ne le fera à notre place.
  const byHand = got ? !hasServer || ['here', 'sent', 'noindexer', 'check'].includes(got.state) : !!a?.error;
  return (
    <div className="card reqrow">
      {r.poster ? <img src={r.poster} alt="" /> : <div className="noimg" />}
      <div className="rbody">
        <div className="name"><span role="button" tabIndex={0} style={{ cursor: 'pointer' }} onClick={open} onKeyDown={e => { if (e.key === 'Enter') open(); }}>{r.title}</span>{' '}
          <span className="small">{kindName(r.type)}{r.year ? ` · ${r.year}` : ''}{seasonList(r)}</span></div>
        <div className="small">{t('Demandé par {names}', { names: r.by.map(b => b.name).join(', ') })} · {when(r.at)}</div>
        {r.by.filter(b => b.note).map(b => <div key={b.id} className="small rnote">« {b.note} » — {b.name}</div>)}
        {state()}
        {follow && r.note && <div className="small">{t('🤖 Suivi : {note}', { note: r.note })}</div>}
        {work && work.id === r.id && work.error && <div className="small graberr" style={{ maxWidth: 'none' }}>{t('Erreur : {msg}', { msg: work.error })}</div>}
        <div className="rbtns">
          {!follow && got && !got.paused && (got.state === 'other' ? later(t('🤖 Attendre la bonne version'), true)
            : got.state === 'none' ? later(t('🤖 Télécharger dès que possible'), true)
            : got.state === 'check' ? later(t('🤖 Télécharger dès que possible')) : got.state === 'sent' && got.more && later(t('🤖 Suivre la suite')))}
          {canGet && <button className={got.state === 'other' && !follow ? 'ghost' : ''} disabled={sending} onClick={() => onGet(r, got)}>
            {busy ? t('⏳ Envoi {a}/{b}…', { a: work.a, b: work.b })
              : rest ? t('📥 Télécharger et suivre la suite') : got.state === 'other' ? t('📥 Télécharger quand même') : t('📥 Télécharger')}</button>}
          {a?.error && <button disabled={busy} onClick={() => onCheck(r)}>{t('Réessayer')}</button>}
          {ghost(got && ['ready', 'other', 'check'].includes(got.state) ? t('Voir les versions') : t('Ouvrir la fiche'), open)}
          {byHand && ghost(t('✓ Traitée'), () => onStatus(r, 'done'))}
          {follow && ghost(t('Remettre en attente'), () => onStatus(r, 'pending'))}
          {ghost(t('✕ Refuser'), () => onStatus(r, 'declined'))}
        </div>
      </div>
    </div>
  );
}

// Onglet « Demandes » du propriétaire : ce que les invités aimeraient voir, avec pour chacune ce qui est disponible maintenant.
export default function Requests({ items, site, hasServer, onOpen, onStatus, onRemove }) {
  const [avail, setAvail] = useState({}); // « id de demande + état » → réponse
  const [work, setWork] = useState(null); // envoi en cours : { id, a, b } ou { id, error }
  const [round, setRound] = useState(0); // « Vérifier maintenant » : combien de fois
  const asked = useRef(new Set());
  const fresh = useRef(new Set()); // à redemander à l'indexeur, même si la réponse est récente
  const alive = useRef(true);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);
  const pending = items.filter(r => r.status === 'pending');
  const follow = items.filter(r => r.status === 'follow');
  const closed = items.filter(r => r.status !== 'pending' && r.status !== 'follow');

  // La réponse à montrer : la plus récente entre celle de cette page et celle que le serveur a gardée (30 minutes).
  const answer = r => {
    const mine = avail[slot(r)];
    return mine && (mine === 'busy' || mine.error || !r.check || mine.at >= r.check.at) ? mine : r.check;
  };

  const check = useCallback(async r => {
    const k = slot(r);
    asked.current.add(k);
    const again = fresh.current.delete(k);
    setAvail(m => ({ ...m, [k]: 'busy' }));
    let a;
    try { a = (await axios.get(`/api/requests/${r.id}/check${again ? '?fresh=1' : ''}`)).data; } catch (e) { a = { error: e.response?.data?.error || e.message }; }
    if (alive.current) setAvail(m => ({ ...m, [k]: a }));
  }, []);

  // L'une après l'autre : les indexeurs refusent les demandes en rafale. Ce que le serveur sait déjà n'est pas redemandé.
  const todo = useRef([]);
  todo.current = [...pending, ...follow];
  const running = useRef(false);
  const keys = todo.current.map(r => slot(r) + (r.check ? '+' : '')).join();
  useEffect(() => {
    if (running.current) return;
    running.current = true;
    (async () => {
      const next = () => alive.current && todo.current.find(r => fresh.current.has(slot(r)) || (!r.check && !asked.current.has(slot(r))));
      for (let r = next(); r; r = next()) await check(r);
      running.current = false;
    })();
  }, [keys, check, round]);
  const recheck = () => { fresh.current = new Set(todo.current.map(slot)); setRound(n => n + 1); };
  const known = todo.current.map(answer);
  const busy = known.some(a => !a || a === 'busy');
  const last = Math.min(...known.map(a => a?.at).filter(Number.isFinite)); // la plus ancienne : tout ce qui est affiché date au moins de là

  // Télécharger ce qui est proposé : un fichier après l'autre, puis la demande est traitée (ou suivie, s'il reste des épisodes à venir).
  const get = async (r, a) => {
    if (Number(a.sizeGB) >= BIG_GB && !window.confirm(t('« {title} » : {size} Go à télécharger ({what}). Continuer ?', { title: r.title, size: a.sizeGB, what: a.episodes || a.items[0].title }))) return;
    let error = null;
    for (let i = 0; i < a.items.length; i++) {
      setWork({ id: r.id, a: i + 1, b: a.items.length });
      try { await axios.post('/api/download', { releaseId: a.items[i].id, item: { type: r.type, id: r.tmdbId }, request: r.id }); } catch (e) { error = e.response?.data?.error || e.message; }
      if (i + 1 < a.items.length) await new Promise(done => setTimeout(done, 1500));
    }
    if (error) {
      setWork({ id: r.id, error });
      check(r); // ce qui est parti ne sera plus proposé
      return;
    }
    const ok = await onStatus(r, a.more && !a.paused ? 'follow' : 'done');
    if (alive.current) setWork(null);
    if (!ok || r.status === 'follow') check(r); // sinon la carte a changé de rubrique, et se vérifie toute seule
  };

  const row = r => <Row key={r.id} r={r} a={answer(r)} site={site} hasServer={hasServer} work={work} onOpen={onOpen} onStatus={onStatus} onGet={get} onCheck={check} />;
  return (
    <div style={{ marginTop: 16 }}>
      <h2>{t('Demandes en attente ({n})', { n: pending.length })}</h2>
      {known.length > 0 && !known.some(a => a?.state === 'noindexer') && (
        <div className="small reqlast">{Number.isFinite(last) && t('Vérifié le {at}', { at: when(last) })}
          <button className="ghost" disabled={busy || !!(work && !work.error)} onClick={recheck} title={t('Sans ce bouton, une réponse est gardée 30 minutes.')}>{t('🔄 Vérifier maintenant')}</button></div>
      )}
      {pending.length + follow.length === 0 && <div className="small">{t('Aucune demande pour l\'instant. Quand un invité demande un titre, il apparaît ici.')}</div>}
      {pending.map(row)}
      {follow.length > 0 && <h2>{t('🤖 Téléchargement automatique ({n})', { n: follow.length })}</h2>}
      {follow.map(row)}
      {closed.length > 0 && (
        <details style={{ marginTop: 14 }}>
          <summary className="small" style={{ cursor: 'pointer' }}>{t('Traitées et refusées ({n})', { n: closed.length })}</summary>
          {closed.map(r => (
            <div key={r.id} className="card reqrow closed">
              <div style={{ flex: 1, minWidth: 0 }}>
                <div className="name">{r.title} <span className="small">{kindName(r.type)}{r.year ? ` · ${r.year}` : ''}{seasonList(r)}</span></div>
                <div className="small">{r.auto ? t('✅ Retirée : déjà sur {srv}') : r.status === 'done' ? t('✅ Traitée') : t('❌ Refusée')} · {r.by.map(b => b.name).join(', ')} · {when(r.updated || r.at)}</div>
              </div>
              <div className="rbtns">
                <button className="ghost" onClick={() => onStatus(r, 'pending')}>{t('Remettre en attente')}</button>
                <button className="ghost" onClick={() => onRemove(r)} title={t('Supprimer')} aria-label={t('Supprimer')}>🗑</button>
              </div>
            </div>
          ))}
        </details>
      )}
    </div>
  );
}
