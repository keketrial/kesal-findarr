import React, { useState, useEffect } from 'react';
import axios from 'axios';
import { t, locale } from './i18n';

const when = ts => new Date(ts).toLocaleString(locale(), { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
const kindName = type => (type === 'tv' ? t('Série') : t('Film'));
// « · S02, S03 » quand la demande porte sur des saisons précises
export const seasonList = r => (r.seasons && r.seasons.length ? ' · ' + r.seasons.map(n => 'S' + String(n).padStart(2, '0')).join(', ') : '');
const asItem = r => ({ id: r.tmdbId, type: r.type, title: r.title, originalTitle: r.title, year: r.year, poster: r.poster, overview: '' });

// Onglet « Demandes » du propriétaire : ce que les invités aimeraient voir. Ouvrir la fiche pour choisir une version, puis marquer comme traitée.
export default function Requests({ items, onOpen, onStatus, onRemove }) {
  const [present, setPresent] = useState({}); // id de demande → { present, ratingKey }
  const pending = items.filter(r => r.status === 'pending');
  const follow = items.filter(r => r.status === 'follow');
  const closed = items.filter(r => r.status !== 'pending' && r.status !== 'follow');

  // Certains titres demandés sont peut-être arrivés entre-temps : on le dit.
  useEffect(() => {
    // (pas pour des saisons précises : la série y est forcément déjà)
    const list = items.filter(r => r.status === 'pending' && !(r.seasons || []).length).slice(0, 50);
    if (!list.length) return;
    let stale = false;
    axios.post('/api/media/presence', { items: list.map(r => ({ id: r.tmdbId, type: r.type, title: r.title, originalTitle: r.title, year: r.year })) })
      .then(p => { if (stale) return; const m = {}; list.forEach((r, i) => { m[r.id] = p.data.present[i]; }); setPresent(m); })
      .catch(() => {});
    return () => { stale = true; };
  }, [items]);

  const names = r => r.by.map(b => b.name).join(', ');
  const row = r => (
      <div key={r.id} className="card reqrow">
        {r.poster ? <img src={r.poster} alt="" /> : <div className="noimg" />}
        <div style={{ flex: 1, minWidth: 0 }}>
          <div className="name"><span role="button" tabIndex={0} style={{ cursor: 'pointer' }} onClick={() => onOpen(asItem(r))} onKeyDown={e => { if (e.key === 'Enter') onOpen(asItem(r)); }}>{r.title}</span>{' '}
            <span className="small">{kindName(r.type)}{r.year ? ` · ${r.year}` : ''}{seasonList(r)}</span></div>
          <div className="small">{t('Demandé par {names}', { names: names(r) })} · {when(r.at)}</div>
          {r.by.filter(b => b.note).map(b => <div key={b.id} className="small rnote">« {b.note} » — {b.name}</div>)}
          {r.status === 'follow' && <div className="small">{t('Pas encore disponible : sera téléchargé tout seul dès sa sortie.')}</div>}
          {r.status === 'pending' && present[r.id] && (present[r.id].present ? <div className="plexb ok">{t('✅ Déjà sur {srv} maintenant')}</div> : <div className="plexb bad">{t('Pas sur {srv}')}</div>)}
        </div>
        <div className="rbtns">
          <button onClick={() => onOpen(asItem(r))}>{t('Ouvrir la fiche')}</button>
          {r.status === 'follow'
            ? <button className="ghost" onClick={() => onStatus(r, 'pending')}>{t('Remettre en attente')}</button>
            : <>
              <button className="ghost" title={t('Pas encore disponible : le télécharger automatiquement dès sa sortie, et prévenir l\'invité')} onClick={() => onStatus(r, 'follow')}>{t('🤖 Pas dispo : télécharger dès la sortie')}</button>
              <button className="ghost" onClick={() => onStatus(r, 'done')}>{t('✓ Traitée')}</button>
            </>}
          <button className="ghost" onClick={() => onStatus(r, 'declined')}>{t('✕ Refuser')}</button>
        </div>
      </div>
  );
  return (
    <div style={{ marginTop: 16 }}>
      <h2>{t('Demandes en attente ({n})', { n: pending.length })}</h2>
      {pending.length + follow.length === 0 && <div className="small">{t('Aucune demande pour l\'instant. Quand un invité demande un titre, il apparaît ici.')}</div>}
      {pending.map(r => row(r))}
      {follow.length > 0 && <h2>{t('🤖 Téléchargement automatique ({n})', { n: follow.length })}</h2>}
      {follow.map(r => row(r))}
      {closed.length > 0 && (
        <details style={{ marginTop: 14 }}>
          <summary className="small" style={{ cursor: 'pointer' }}>{t('Traitées et refusées ({n})', { n: closed.length })}</summary>
          {closed.map(r => (
            <div key={r.id} className="card reqrow closed">
              <div style={{ flex: 1, minWidth: 0 }}>
                <div className="name">{r.title} <span className="small">{kindName(r.type)}{r.year ? ` · ${r.year}` : ''}{seasonList(r)}</span></div>
                <div className="small">{r.auto ? t('✅ Retirée : déjà sur {srv}') : r.status === 'done' ? t('✅ Traitée') : t('❌ Refusée')} · {names(r)} · {when(r.updated || r.at)}</div>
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
