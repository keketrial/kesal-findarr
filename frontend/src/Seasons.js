import { t } from './i18n';
import React, { useState, useContext } from 'react';
import { SiteContext } from './site';

const KIND = { pack: t('Saison complète'), episodes: t('Épisode par épisode'), integrale: t('Intégrale (plusieurs saisons)') };
const done = (sent, r) => sent[r.id] === 'added' || sent[r.id] === 'duplicate';
const eps = nums => nums.map(n => 'E' + n).join(', ');

// Toutes les saisons sur un seul écran : on coche, on récupère, sans entrer dans chacune.
export default function Seasons({ seasons, sent, busy, grabAll, onOpen, readOnly }) {
  const site = useContext(SiteContext);
  const takeable = seasons.filter(s => s.plan && s.plan.items.length);
  const [picked, setPicked] = useState(() => new Set(takeable.map(s => s.number)));
  const toggle = n => setPicked(p => { const next = new Set(p); if (!next.delete(n)) next.add(n); return next; });

  const chosen = takeable.filter(s => picked.has(s.number));
  // Une intégrale couvre plusieurs saisons : elle n'est envoyée qu'une fois.
  const items = [...new Map(chosen.flatMap(s => s.plan.items).map(r => [r.id, r])).values()];
  const left = items.filter(r => !done(sent, r));
  const failed = items.find(r => sent[r.id] && sent[r.id] !== 'busy' && !done(sent, r));
  const size = items.reduce((n, r) => n + Number(r.sizeGB), 0);
  const label = chosen.length === 1 ? t('la saison {n}', { n: chosen[0].number }) : t('les {n} saisons', { n: chosen.length });
  const incomplete = chosen.filter(s => s.plan.missing.length);

  // Invité sans droit de téléchargement : seulement ce qui est déjà sur le serveur de médias.
  if (readOnly) {
    return (
      <>
        <h2>{t('Saisons')}</h2>
        <div className="slist">
          {seasons.map(s => (
            <div key={s.number} className="card srow">
              <div style={{ minWidth: 0 }}>
                <b>{t('Saison {n}', { n: s.number })}</b> <span className="small">{s.year}</span>
                {s.plexComplete ? <div className="plexb ok">{t('✅ Déjà sur {srv}')}</div>
                  : s.status === 'upcoming' ? <div className="small">{t('⏳ Pas encore diffusée')}</div>
                  : s.plexHave > 0 ? <div className="plexb mid">{t('{srv} : {have}/{total} épisodes', { have: s.plexHave, total: s.aired })}</div>
                  : <div className="plexb bad">{t('Pas sur {srv}')}</div>}
              </div>
            </div>
          ))}
        </div>
      </>
    );
  }

  const line = s => {
    if (s.plexComplete) return <div className="plexb ok">{t('✅ Déjà sur {srv}')}</div>;
    if (s.status === 'upcoming') return <div className="small">{t('⏳ Pas encore diffusée')}</div>;
    const p = s.plan;
    if (!p || !p.items.length) return <div className="small">{t('❌ Rien sur {site}', { site })}</div>;
    const sizeGB = (p.bytes / 1024 ** 3).toFixed(1);
    const first = p.items[0];
    const sentCount = p.items.filter(r => done(sent, r)).length;
    return (
      <>
        <div className="small">
          {KIND[p.kind]}{p.kind === 'episodes' ? ` (${t(p.items.length > 1 ? '{n} fichiers' : '{n} fichier', { n: p.items.length })})` : ''} · {first.quality} {first.codec}{first.lang ? ` · ${first.lang}` : ''} · {t('{size} Go', { size: sizeGB })}
        </div>
        {s.plexHave > 0 && <div className="plexb mid">{t('{srv} : {have}/{total} épisodes', { have: s.plexHave, total: s.aired })}</div>}
        {p.missing.length > 0 && <div className="small graberr">{t(p.missing.length > 1 ? '⚠️ Incomplète : {list} introuvables' : '⚠️ Incomplète : {list} introuvable', { list: eps(p.missing) })}</div>}
        {p.upcoming > 0 && <div className="small">{t(p.upcoming > 1 ? '⏳ {n} épisodes pas encore diffusés' : '⏳ {n} épisode pas encore diffusé', { n: p.upcoming })}</div>}
        {sentCount > 0 && <div className="plexb ok">{sentCount === p.items.length ? t('✅ Envoyée à qBittorrent') : t('Envoi {a}/{b}', { a: sentCount, b: p.items.length })}</div>}
        {p.items.some(r => sent[r.id] === 'busy') && <div className="small">{t('⏳ Envoi…')}</div>}
      </>
    );
  };

  return (
    <>
      <h2>{t('Saisons')}</h2>
      {takeable.length > 1 && (
        <div className="row" style={{ gap: 8, marginBottom: 10 }}>
          <button className="chipbtn" onClick={() => setPicked(new Set(takeable.map(s => s.number)))}>{t('Tout cocher')}</button>
          <button className="chipbtn" onClick={() => setPicked(new Set())}>{t('Tout décocher')}</button>
        </div>
      )}
      <div className="slist">
        {seasons.map(s => {
          const can = !!(s.plan && s.plan.items.length);
          const on = can && picked.has(s.number);
          return (
            <div key={s.number} className={'card srow' + (on ? ' on' : '')}>
              <label>
                <input type="checkbox" checked={on} disabled={!can} onChange={() => toggle(s.number)} />
                <div style={{ minWidth: 0 }}>
                  <b>{t('Saison {n}', { n: s.number })}</b> <span className="small">{s.year}</span>
                  {line(s)}
                </div>
              </label>
              {s.status !== 'none' && s.status !== 'upcoming' && <button className="ghost" onClick={() => onOpen(s)} title={t('Choisir une autre version')}>{t('Versions ›')}</button>}
            </div>
          );
        })}
      </div>

      {takeable.length > 0 && (
        <div className="card sbar">
          <button onClick={() => grabAll(left)} disabled={busy || !left.length}>
            {busy ? t('⏳ Envoi {a}/{b}…', { a: items.length - left.length + 1, b: items.length })
              : !chosen.length ? t('Cochez au moins une saison')
              : !left.length ? t('✅ Tout est envoyé')
              : failed ? t('🔁 Réessayer ({n})', { n: left.length })
              : t('📥 Récupérer {label} · {size} Go', { label, size: size.toFixed(1) })}
          </button>
          {!busy && failed && <div className="small graberr" style={{ maxWidth: 'none' }}>{t('Échec : {msg}', { msg: sent[failed.id] })}</div>}
          {incomplete.length > 0 && <div className="small graberr" style={{ maxWidth: 'none', marginTop: 6 }}>{t(incomplete.length > 1 ? '⚠️ Incomplètes : {list}' : '⚠️ Incomplète : {list}', { list: incomplete.map(s => `S${s.number} (${eps(s.plan.missing)})`).join(', ') })}</div>}
        </div>
      )}
    </>
  );
}
