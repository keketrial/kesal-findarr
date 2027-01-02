import React, { useState, useEffect, useCallback, useRef, useContext } from 'react';
import axios from 'axios';
import Calendar from './Calendar';
import Countries from './Countries';
import Seasons from './Seasons';
import History from './History';
import Requests, { seasonList } from './Requests';
import Tutorial from './Tutorial';
import NewSeasons from './NewSeasons';
import Notifications, { installed, leaveDevice } from './Notifications';
import NotifyTip from './NotifyTip';
import Invite, { genPassword } from './Invite';
import RangementSettings from './RangementSettings';
import { OwnerName, PortField } from './Account';
import SessionLog from './SessionLog';
import { log, setJournal } from './journal';
import { SiteContext, AccessContext } from './site';
import { t, LANGS, getLang, setLang, setVars, date } from './i18n';
import './App.css';

const SERVER_NAMES = { plex: 'Plex', jellyfin: 'Jellyfin' };
const CLIENT_NAMES = { qbittorrent: 'qBittorrent', transmission: 'Transmission', deluge: 'Deluge', folder: 'Dossier surveillé' };
// Adresse d'exemple d'un service sur la même machine : sous Docker, « localhost » désignerait le conteneur.
const here = status => (status?.docker === false ? 'http://localhost' : 'http://host.docker.internal');
const CLIENT_PORTS = { qbittorrent: ':8080', transmission: ':9091', deluge: ':8112' };
const EMPTY = { tmdbKey: '', indexerName: '', indexerUrl: '', indexerKey: '', tmdbLanguage: '', tmdbRegion: '', qbitUrl: '', qbitUser: '', qbitPass: '', qbitSavepath: '', qbitCategory: '', downloader: 'qbittorrent', dlFolder: '', dlPaths: '', plexUrl: '', plexToken: '', jellyfinUrl: '', jellyfinKey: '', mediaServer: 'plex', speed: '', processingTime: '', releaseLang: 'fr', newSeasons: true, publicUrl: '', gName: '', gPw: '', gDl: false, backups: null, searchEmpty: false };

function Field({ label, value, onChange, type = 'text', placeholder }) {
  return (
    <div>
      <label>{label}</label>
      <input type={type} value={value} placeholder={placeholder} onChange={e => onChange(e.target.value)} autoComplete="off" />
    </div>
  );
}

// Indexeurs de secours (3 au plus) : interrogés quand le principal est en panne. La clé enregistrée n'est jamais renvoyée au navigateur.
function Backups({ list, searchEmpty, health, onList, onSearchEmpty }) {
  const change = (i, k, v) => onList(list.map((b, j) => (j === i ? { ...b, [k]: v } : b)));
  return (
    <div className="backups">
      <div><b>{t('Indexeurs de secours (facultatif)')}</b>
        <div className="small">{t('Interrogés quand l\'indexeur principal est en panne. Le suivi automatique n\'accepte d\'eux que les résultats identifiés par leur numéro TMDB, pour ne pas télécharger le mauvais titre.')}</div></div>
      {list.map((b, i) => {
        const h = (health || []).find(x => x.url === b.url);
        return (
          <div key={i} className="backup">
            <Field label={t('Nom du secours {n}', { n: i + 1 })} value={b.name} onChange={v => change(i, 'name', v)} />
            <Field label={t('URL (Torznab)')} value={b.url} onChange={v => change(i, 'url', v)} placeholder="http://prowlarr:9696/2/" />
            <Field label={t('Clé API') + (b.keySet ? t(' (déjà enregistrée)') : '')} type="password" value={b.key} onChange={v => change(i, 'key', v)} placeholder={b.keySet ? t('•••••• (laisser vide pour garder)') : t('Collez la clé ici')} />
            {h && <span className={'conn ' + (h.ok ? 'ok' : 'bad')}>{h.ok ? '✅' : '❌'} {h.msg}</span>}
            <button type="button" className="ghost" onClick={() => onList(list.filter((_, j) => j !== i))}>{t('Retirer')}</button>
          </div>
        );
      })}
      {list.length < 3 && <button type="button" className="ghost" onClick={() => onList([...list, { name: '', url: '', key: '', keySet: false }])}>{t('＋ Ajouter un indexeur de secours')}</button>}
      {list.length > 0 && (
        <label className="check"><input type="checkbox" checked={searchEmpty} onChange={e => onSearchEmpty(e.target.checked)} />
          {t('Les interroger aussi quand le principal ne trouve rien')}</label>
      )}
    </div>
  );
}

// Un bloc de réglages avec le résultat du dernier test de connexion.
// Le pas à pas de « Première configuration », dans la langue de l'interface.
const howTo = anchor => `https://github.com/keketrial/kesal-findarr/blob/main/docs/setup${getLang() === 'fr' ? '' : '.' + getLang()}.md#${anchor}`;
function Help({ to }) {
  return <a className="howto" href={howTo(to)} target="_blank" rel="noreferrer">{t('Comment faire ?')}</a>;
}

function Group({ title, hint, h, help, children }) {
  return (
    <section className="group">
      <div className="ghead"><h3>{title}</h3>{help && <Help to={help} />}{h && h.ok !== null && <span className={'conn ' + (h.ok ? 'ok' : 'bad')}>{h.ok ? '✅' : '❌'} {h.msg}</span>}</div>
      {hint && <div className="small">{hint}</div>}
      <div className="grid">{children}</div>
    </section>
  );
}

// Écrans de l'appli et leur adresse (#...) : on peut recharger la page ou la mettre en favori.
const HASH = { search: '#search', cal: '#calendar', req: '#requests', hist: '#history', rg: '#library', settings: '#settings' };
const viewFromHash = h => ({ '#calendar': 'cal', '#requests': 'req', '#history': 'hist', '#library': 'rg', '#settings': 'settings' }[h] || 'search');
const SAME_SPOT_MS = 600; // durée pendant laquelle un nouveau clic au même endroit est pris pour un double clic
const NO_PEOPLE = { items: [], first: false }; // acteurs trouvés par la recherche ; first : on a tapé leur nom entier, ils passent avant les titres
const BLANK = { view: 'search', title: '', year: '', results: null, people: NO_PEOPLE, onPlex: {}, selected: null, overview: null, season: null, episode: '', plex: null, summary: null, bundle: null, releases: [], cast: [], person: null, personPlex: {}, fromPerson: null };
// Ce qu'on garde de chaque écran pour le retrouver tel quel au retour (un chargement interrompu est gardé dans `job` et relancé).
const snapshotOf = (live, extra) => ({ ...live, ...extra, person: live.person === 'loading' ? null : live.person, overview: live.overview === 'loading' ? null : live.overview });

const DEPT = { Acting: t('Acteur / actrice'), Directing: t('Réalisation'), Writing: t('Scénario'), Production: t('Production'), Sound: t('Musique / son') };
const kindName = type => (type === 'tv' ? t('Série') : t('Film'));

// Nouveautés parmi les titres suivis : nouvel épisode, nouvelle saison, film sorti. Un clic ouvre la fiche, ✕ masque.
const daysSince = d => Math.max(0, Math.round((Date.parse(new Date().toISOString().slice(0, 10)) - Date.parse(d)) / 86400000));
// Par rapport à la version qu'on a déjà : ce que celle-ci changerait (la meilleure des nôtres sert de référence).
const RES_RANK = { '4K': 4, '1080p': 3, '720p': 2, SD: 1 };
const SPAN = /\bS\d{1,2}\s?[-–_.]\s?S\d{1,2}\b/i; // intégrale : « S01-S05 »
const CODEC_RANK = { AV1: 3, H265: 2, H264: 1 };
function compare(r, owned, aired) {
  if (!owned || !owned.length) return [];
  // Série : la forme la plus répandue dans la saison sert de référence. Film : la meilleure de nos versions.
  const series = !!owned[0].episodes;
  const best = series ? owned[0] : [...owned].sort((a, b) => (RES_RANK[b.quality] || 0) - (RES_RANK[a.quality] || 0) || (CODEC_RANK[b.codec] || 0) - (CODEC_RANK[a.codec] || 0))[0];
  const out = [];
  const had = RES_RANK[best.quality];
  // « SD/720p » : le nom ne dit pas lequel des deux. On sait seulement que c'est moins bien que du 1080p.
  const res = r.quality === 'SD/720p' ? (had > 2 ? 2 : had) : RES_RANK[r.quality];
  if (res && had && res !== had) out.push(res > had ? t('▲ Meilleure image') : t('▼ Image plus petite'));
  const codec = CODEC_RANK[r.codec], old = CODEC_RANK[best.codec];
  if (codec && old && codec > old) out.push(t('▲ Meilleur codec'));
  // Poids : comparé à ce qui est comparable (un épisode à la moyenne des nôtres, un pack à la saison seulement si on l'a en entier).
  const count = owned.reduce((n, v) => n + (v.episodes || 0), 0);
  const total = owned.reduce((n, v) => n + Number(v.sizeGB), 0);
  let ref = null;
  if (!series) ref = Number(best.sizeGB);
  else if (r.kind === 'episode') ref = total / count;
  else if (r.kind === 'pack' && !SPAN.test(r.title) && aired && count >= aired) ref = total;
  const diff = Number(r.sizeGB) - ref;
  if (ref !== null && Math.abs(diff) >= 0.1) out.push(t(diff < 0 ? '{size} Go de moins' : '{size} Go de plus', { size: Math.abs(diff).toFixed(1) }));
  return out;
}

function Alerts({ items, onOpen, onDismiss, onDismissAll, onGet, busy }) {
  const ago = d => { const n = daysSince(d); return n === 0 ? t('Sorti aujourd\'hui') : n === 1 ? t('Sorti hier') : t('Sorti il y a {n} jours', { n }); };
  const label = a => a.kind === 'ready' ? (a.what ? t('🟢 Disponible : {name}', { name: a.what }) : t('🟢 Le film est disponible'))
    : a.kind === 'movie' ? t('🎬 Le film est sorti')
    : a.kind === 'season' ? (a.count > 1 ? t('🆕 Nouvelle saison : saison {s} ({n} épisodes)', { s: a.season, n: a.count }) : t('🆕 Nouvelle saison : saison {s}', { s: a.season }))
    : t('🆕 Nouvel épisode : saison {s}, épisode {e}', { s: a.season, e: a.episode });
  const state = a => a.state === 'plex' ? t('✅ Déjà sur {srv}') : a.state === 'sent' ? t('📥 Envoyé à {client}') : t('🔎 Pas encore récupéré');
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
              <div className="small">{a.kind === 'ready' ? <span className="astate ready">{t('En attente de votre accord')}</span> : <>{ago(a.date)} · <span className={'astate ' + a.state}>{state(a)}</span></>}</div>
            </div>
          </div>
          {a.kind === 'ready' && <button className="aget" disabled={busy} onClick={() => onGet(a)}>{t('📥 Télécharger')}</button>}
          <button className="ghost" title={t('Masquer')} aria-label={t('Masquer')} onClick={() => onDismiss(a.key)}>✕</button>
        </div>
      ))}
    </div>
  );
}

// Invité sans droit de téléchargement : il demande le titre au propriétaire (qui le voit dans l'onglet Demandes).
// `missing` : saisons déjà diffusées qui ne sont pas (entièrement) sur le serveur ; à partir de deux, il peut n'en demander qu'une.
function RequestBox({ item, mine, missing, onSend }) {
  const [note, setNote] = useState('');
  const [only, setOnly] = useState('');
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState(null);
  const same = mine.filter(r => r.type === item.type && String(r.tmdbId) === String(item.id));
  const pending = same.find(r => r.status === 'pending' || r.status === 'follow');
  const last = same[0];
  const send = async () => {
    setBusy(true); setErr(null);
    try { await onSend(item, note.trim(), only ? [Number(only)] : []); setNote(''); } catch (e) { setErr(e.response?.data?.error || e.message); }
    setBusy(false);
  };
  return (
    <div className="card reqbox">
      {pending
        ? pending.status === 'follow'
          ? <div><b>{t('🤖 Demande acceptée')}</b><div className="small">{t('Le titre sera téléchargé automatiquement dès que possible.')}</div></div>
          : <div><b>{t('⏳ Demande envoyée')}</b> <span className="small">{t('le {date}', { date: date(pending.at.slice(0, 10)) })}</span>
            <div className="small">{t('Le propriétaire la verra et s\'en occupera. L\'état s\'affiche dans « Mes demandes », sur la page d\'accueil.')}</div></div>
        : <>
          <div className="small">{t('🔒 Vous ne pouvez pas lancer de téléchargement vous-même. Faites une demande : le propriétaire la recevra.')}</div>
          {last && last.status === 'declined' && <div className="small graberr" style={{ maxWidth: 'none' }}>{t('❌ Votre précédente demande n\'a pas été retenue.')}</div>}
          {last && last.status === 'done' && <div className="small">{t('✅ Votre précédente demande a été traitée : le titre devrait bientôt apparaître sur {srv}.')}</div>}
          <div className="row" style={{ marginTop: 10, flexWrap: 'wrap' }}>
            {missing.length > 1 && (
              <select value={only} onChange={e => setOnly(e.target.value)} aria-label={t('Saison demandée')}>
                <option value="">{t('Toutes les saisons manquantes')}</option>
                {missing.map(n => <option key={n} value={n}>{t('Saison {n}', { n })}</option>)}
              </select>
            )}
            <input style={{ flex: '1 1 220px', minWidth: 0 }} maxLength={200} value={note} onChange={e => setNote(e.target.value)} placeholder={t('Précisions (facultatif) : saison, version…')} onKeyDown={e => { if (e.key === 'Enter' && !busy) send(); }} />
            <button onClick={send} disabled={busy}>{busy ? t('⏳ Envoi…') : t('🙋 Faire une demande')}</button>
          </div>
          {err && <div className="small graberr" style={{ maxWidth: 'none' }}>{t('Erreur : {msg}', { msg: err })}</div>}
        </>}
      {pending && <Notifications ask />}
    </div>
  );
}

// « 🔎 Recherche » : icône et texte séparés, pour les empiler (onglets) ou ne garder que l'icône (Réglages) au téléphone.
function IconLabel({ text }) {
  const i = text.indexOf(' ');
  return <><span className="tico" aria-hidden="true">{text.slice(0, i)}</span> <span className="tlbl">{text.slice(i + 1)}</span></>;
}

// Page d'accueil d'un invité : l'état de ses demandes.
function MyRequests({ items, onOpen }) {
  const label = s => (s === 'follow' ? t('🤖 Acceptée : téléchargement automatique dès que possible') : s === 'done' ? t('✅ Traitée') : s === 'declined' ? t('❌ Refusée') : t('⏳ En attente'));
  return (
    <div className="alerts">
      <h2 style={{ margin: 0 }}>{t('🙋 Mes demandes')}</h2>
      {items.slice(0, 8).map(r => (
        <div key={r.id} className="card arow">
          <div role="button" tabIndex={0} className="amain" onClick={() => onOpen({ id: r.tmdbId, type: r.type, title: r.title, originalTitle: r.title, year: r.year, poster: r.poster })}
            onKeyDown={e => { if (e.key === 'Enter') onOpen({ id: r.tmdbId, type: r.type, title: r.title, originalTitle: r.title, year: r.year, poster: r.poster }); }}>
            {r.poster ? <img src={r.poster} alt="" /> : <div className="noimg" />}
            <div className="atxt"><div><b>{r.title}</b> <span className="small">{kindName(r.type)}{r.year ? ` · ${r.year}` : ''}{seasonList(r)}</span></div><div className="small">{label(r.status)}</div></div>
          </div>
        </div>
      ))}
    </div>
  );
}

// À la première visite après la réponse du propriétaire : ce que sont devenues ses demandes, jusqu'à ce qu'il dise « vu ».
function RequestNews({ items, onOpen, onSeen }) {
  const text = r => ({
    ready: t('✅ Disponible sur {srv}'), coming: t('👍 Demande traitée : bientôt sur {srv}'),
    follow: t('👍 Acceptée : téléchargement automatique dès que possible'), declined: t('❌ Demande refusée')
  })[r.answer];
  const open = r => onOpen({ id: r.tmdbId, type: r.type, title: r.title, originalTitle: r.title, year: r.year, poster: r.poster });
  return (
    <div className="card reqnews">
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <b>{t(items.length > 1 ? '🔔 {n} réponses à vos demandes' : '🔔 Réponse à votre demande', { n: items.length })}</b>
        <button className="ghost" onClick={() => onSeen(items)}>{t('OK, vu')}</button>
      </div>
      {items.slice(0, 5).map(r => (
        <div key={r.id} role="button" tabIndex={0} className="amain" onClick={() => open(r)} onKeyDown={e => { if (e.key === 'Enter') open(r); }}>
          {r.poster ? <img src={r.poster} alt="" /> : <div className="noimg" />}
          <div className="atxt"><div><b>{r.title}</b> <span className="small">{r.year}{seasonList(r)}</span></div><div className="small">{text(r)}</div></div>
        </div>
      ))}
      {items.length > 5 && <div className="small">{t('… et {n} de plus dans « Mes demandes »', { n: items.length - 5 })}</div>}
    </div>
  );
}

// Accueil d'un invité : sa liste « à voir », avec ce qui est déjà arrivé sur Plex ou Jellyfin.
// mine + onAsk : un invité sans droit de téléchargement demande un titre absent directement depuis sa liste.
function MyList({ items, onOpen, onRemove, mine, onAsk }) {
  const [asking, setAsking] = useState(null);
  const [present, setPresent] = useState({});
  const [all, setAll] = useState(false);
  const key = it => it.type + it.tmdbId;
  const asItem = r => ({ id: r.tmdbId, type: r.type, title: r.title, originalTitle: r.title, year: r.year, poster: r.poster, overview: '' });
  useEffect(() => {
    const list = items.slice(0, 100);
    if (!list.length) return;
    let stale = false;
    axios.post('/api/media/presence', { items: list.map(r => ({ id: r.tmdbId, type: r.type, title: r.title, originalTitle: r.title, year: r.year })) })
      .then(p => { if (stale) return; const m = {}; list.forEach((r, i) => { m[key(r)] = p.data.present[i]; }); setPresent(m); })
      .catch(() => {});
    return () => { stale = true; };
  }, [items]);
  const shown = all ? items : items.slice(0, 6);
  return (
    <div className="alerts">
      <div className="pfhead">
        <h2 style={{ margin: 0 }}>{t('⭐ Ma liste')}</h2>
        {items.length > 6 && <button className="chipbtn" onClick={() => setAll(a => !a)}>{all ? t('Réduire') : t('Voir les {n} ›', { n: items.length })}</button>}
      </div>
      {shown.map(r => {
        const p = present[key(r)];
        return (
          <div key={key(r)} className="card arow mlrow">
            <div role="button" tabIndex={0} className="amain" onClick={() => onOpen(asItem(r))} onKeyDown={e => { if (e.key === 'Enter') onOpen(asItem(r)); }}>
              {r.poster ? <img src={r.poster} alt="" /> : <div className="noimg" />}
              <div className="atxt">
                <div><b>{r.title}</b> <span className="small">{kindName(r.type)}{r.year ? ` · ${r.year}` : ''}</span></div>
                {p && <div className="small">{p.present ? <span className="astate plex">{t('✅ Disponible sur {srv}')}</span> : <span className="astate wait">{t('Pas encore sur {srv}')}</span>}</div>}
              </div>
            </div>
            {onAsk && p && !p.present && (mine.some(m => m.type === r.type && String(m.tmdbId) === String(r.tmdbId) && (m.status === 'pending' || m.status === 'follow'))
              ? <span className="small">{t('⏳ Demandé')}</span>
              : <button disabled={asking === key(r)} onClick={async () => { setAsking(key(r)); await onAsk(asItem(r)); setAsking(null); }}>{t('🙋 Demander')}</button>)}
            <button className="ghost" title={t('Retirer de ma liste')} aria-label={t('Retirer de ma liste')} onClick={() => onRemove(asItem(r))}>✕</button>
          </div>
        );
      })}
    </div>
  );
}

// Liaison du compte Plex d'un invité : il s'identifie sur la page de Plex, puis « Ajouter à ma watchlist Plex » écrit dans SA watchlist.
function PlexAccount({ account, onLink, onUnlink }) {
  if (account.linked) {
    return (
      <div className="small plexacc">
        {account.name ? t('✓ Compte Plex relié : {name}', { name: account.name }) : t('✓ Compte Plex relié')}
        {' '}<button className="chipbtn" onClick={onUnlink}>{t('Délier')}</button>
      </div>
    );
  }
  return (
    <div className="card plexacc">
      <div><b>{t('Votre watchlist Plex')}</b></div>
      <div className="small">{t('Reliez votre compte Plex pour ajouter des titres à votre watchlist, et les retrouver dans Plex sur la télé ou le téléphone. La connexion se fait sur la page de Plex (votre mot de passe n\'est pas vu par cette application), qui garde ensuite un accès à votre compte jusqu\'à ce que vous le déliiez.')}</div>
      <button onClick={onLink}>{t('Relier mon compte Plex')}</button>
      {account.url && <div className="small">{t('En attente de votre accord chez Plex…')} <a href={account.url} target="_blank" rel="noreferrer">{t('Ouvrir la page Plex ↗')}</a></div>}
      {account.error && <div className="small graberr">{account.error}</div>}
    </div>
  );
}

// Acteurs trouvés par la recherche : les mêmes que les suggestions de la frappe, qui disparaissaient après « Chercher ».
function PeopleRow({ items, onOpen }) {
  return (
    <div className="cast">
      <h2>{t('👤 Acteurs et réalisateurs')}</h2>
      <div className="castrow">
        {items.map(p => (
          <button key={p.id} className="actor" onClick={() => onOpen(p.id)} title={p.known}>
            {p.photo ? <img src={p.photo} alt="" /> : <div className="noimg" />}
            <div className="aname">{p.name}</div>
            {p.known && <div className="small arole">{p.known}</div>}
          </button>
        ))}
      </div>
    </div>
  );
}

// Ce qui est en train de charger : un rond qui tourne et, s'il y a une liste à venir, des cartes vides à sa place.
function Loader({ text, rows = 0 }) {
  return (
    <div className="loader">
      <div className="loadline" role="status"><span className="spin" aria-hidden="true" />{text}</div>
      {Array.from({ length: rows }, (_, i) => <div key={i} className="card ghostcard" aria-hidden="true"><i /><i /></div>)}
    </div>
  );
}

function PersonView({ person, presence, PlexLink, onOpen, onBack }) {
  const [filter, setFilter] = useState('all');   // all | plex | missing
  const [kind, setKind] = useState('all');       // all | movie | tv
  if (person === 'loading') return <Loader text={t('Chargement de la filmographie…')} rows={3} />;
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
  // Propriétaire ou invité : un invité n'a ni réglages, ni historique, ni suivi ; il ne cherche des versions et ne télécharge que si le propriétaire l'a autorisé.
  const { role, user, canDownload: canGet, noAuth } = useContext(AccessContext);
  const isGuest = role === 'guest';
  const vfh = useCallback(h => { const v = viewFromHash(h); return isGuest && v !== 'search' && v !== 'cal' ? 'search' : v; }, [isGuest]);
  const [form, setForm] = useState(EMPTY);
  const [status, setStatus] = useState(null); // réglages côté serveur
  const [wl, setWl] = useState(null);       // watchlist Plex du titre ouvert : { found, inList, busy, error }
  const [health, setHealth] = useState(null); // test des connexions : { tmdb, indexer, qbit, media } → { ok, msg }
  const [view, setView] = useState(() => vfh(window.location.hash)); // search | cal | hist | settings
  const [gmsg, setGmsg] = useState(null);         // message du bloc « Invités » des réglages
  const [guests, setGuests] = useState([]);       // comptes invités (propriétaire)
  const [pwFor, setPwFor] = useState(null);       // invité dont on change le mot de passe
  const [pwVal, setPwVal] = useState('');
  const [invite, setInvite] = useState(null);     // message d'invitation à copier : { name, password, changed }
  const [gShow, setGShow] = useState(false);      // afficher le mot de passe de l'invité en clair
  const inviteRef = useRef(null);
  const [reqs, setReqs] = useState([]);           // demandes des invités (propriétaire)
  const [mine, setMine] = useState([]);           // mes demandes (invité)
  const [myList, setMyList] = useState([]);       // ma liste « à voir » (invité)
  const [tuto, setTuto] = useState(false);        // aide de première connexion (invité)
  const [tip, setTip] = useState(false);          // « être prévenu quand c'est prêt » (invité qui fait des demandes)
  const [account, setAccount] = useState({ available: false, linked: false, name: '' }); // compte Plex relié (invité) ; url = accord en attente
  const [smsg, setSmsg] = useState(null);       // message de la page Réglages
  const [alerts, setAlerts] = useState([]);   // nouveautés des titres suivis
  const [newSeasons, setNewSeasons] = useState(null); // saisons sorties après celles de la bibliothèque (propriétaire)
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
  const site = status?.indexerName || t('l\'indexeur');
  // Aucun indexeur réglé : la recherche et le calendrier marchent, mais il n'y a pas de version à proposer.
  const noIndexer = !isGuest && !!status && !(status.indexerUrl && status.indexerKeySet) && !(status.indexerBackups || []).length;
  const [sugs, setSugs] = useState([]);          // suggestions pendant la frappe
  const [sugOpen, setSugOpen] = useState(false);
  const [sugIdx, setSugIdx] = useState(-1);
  const [cast, setCast] = useState([]);            // distribution du titre ouvert
  const [people, setPeople] = useState(NO_PEOPLE); // acteurs trouvés par la recherche (avec les titres)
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
  live.current = { view, title, year, results, people, onPlex, selected, overview, season, episode, plex, summary, bundle, releases, cast, person, personPlex, fromPerson };
  const nav = useRef(null);
  if (!nav.current) {
    const sid = Date.now().toString(36);
    nav.current = { sid, seq: 0, id: sid + ':0', depth: (window.history.state && window.history.state.depth) || 0, snaps: {} };
  }
  // Une réponse réseau qui arrive après un changement d'écran est ignorée (sel : fiche du titre, cast : sa distribution, rel : releases, res : résultats, per : acteur).
  const gen = useRef({ sel: 0, rel: 0, res: 0, per: 0, cast: 0 });
  const fresh = k => { const g = ++gen.current[k]; return () => g === gen.current[k]; };
  const lastQ = useRef('');
  // Chargement principal de l'écran en cours : s'il est interrompu par un changement d'écran, « Retour » le relance (voir resume).
  const job = useRef(null);
  const begin = j => { job.current = j; return () => { if (job.current === j) job.current = null; }; };
  const resume = useRef(() => {});
  const wantY = useRef(null); // position à retrouver après un « Retour »
  const calMemo = useRef({}); // filtres du calendrier, gardés quand on en sort
  const snap = () => snapshotOf(live.current, { job: job.current, lastQ: lastQ.current, y: window.scrollY });

  // Double clic : l'écran change sous le doigt dès le premier clic, le second tomberait sur ce qui vient d'arriver à la même place
  // (un onglet, « Récupérer »…). On ignore donc un clic au même endroit juste après un changement d'écran.
  const tap = useRef({ x: -1000, y: -1000, until: 0, skip: false, moved: false, back: false });
  const arm = () => { tap.current.until = Date.now() + SAME_SPOT_MS; };
  useEffect(() => {
    const k = tap.current;
    const on = e => {
      if (e.type === 'click') {
        if (e.detail === 0) return; // clavier
        // On juge l'appui (mousedown), pas le relâchement ; `moved` : l'écran a déjà changé à l'appui (suggestion), ce clic n'a plus de cible.
        if (k.skip || k.moved) { e.preventDefault(); e.stopPropagation(); }
        k.skip = false; k.moved = false;
        return;
      }
      k.skip = Date.now() < k.until && Math.abs(e.clientX - k.x) < 30 && Math.abs(e.clientY - k.y) < 30;
      k.moved = false;
      if (k.skip) { e.preventDefault(); e.stopPropagation(); } else { k.x = e.clientX; k.y = e.clientY; }
    };
    window.addEventListener('mousedown', on, true);
    window.addEventListener('click', on, true);
    return () => { window.removeEventListener('mousedown', on, true); window.removeEventListener('click', on, true); };
  }, []);
  useEffect(arm, [results, overview, releases, person]); // du contenu vient d'arriver : lui aussi se place sous le doigt

  const go = useCallback((to, replace) => {
    const n = nav.current;
    arm(); tap.current.moved = true; wantY.current = null;
    if (replace) window.history.replaceState({ app: n.id, depth: n.depth }, '', HASH[to]);
    else {
      n.snaps[n.id] = snap();
      n.id = n.sid + ':' + (++n.seq); n.depth += 1;
      window.history.pushState({ app: n.id, depth: n.depth }, '', HASH[to]);
      window.scrollTo(0, 0);
    }
    setView(to);
  }, []);
  // Remonte d'un écran ; s'il n'y a rien avant dans l'appli (page ouverte directement), on fait l'action de secours.
  const goBack = fallback => { if (nav.current.depth > 0) { tap.current.back = true; window.history.back(); } else { arm(); fallback(); } };

  const restore = useCallback(s => {
    Object.keys(gen.current).forEach(k => { gen.current[k]++; });
    setView(s.view); setTitle(s.title); setYear(s.year); setResults(s.results); setPeople(s.people || NO_PEOPLE); setOnPlex(s.onPlex); setSelected(s.selected); setOverview(s.overview);
    setSeason(s.season); setEpisode(s.episode); setPlex(s.plex); setSummary(s.summary); setBundle(s.bundle); setReleases(s.releases); setCast(s.cast);
    setPerson(s.person); setPersonPlex(s.personPlex); setFromPerson(s.fromPerson);
    setLoading(false); setMsg(null); setSugOpen(false);
    job.current = null; lastQ.current = s.lastQ || '';
    resume.current(s);
  }, []);
  // Position de l'écran retrouvé ; le calendrier recharge d'abord sa liste (onReady).
  const settle = () => { if (wantY.current === null) return; window.scrollTo(0, wantY.current); wantY.current = null; };
  useEffect(() => { if (view !== 'cal') settle(); });

  // L'icône de l'en-tête : l'accueil tel qu'à l'ouverture (recherche et fiche fermées). « Retour » ramène à l'écran quitté.
  const goHome = () => {
    const l = live.current;
    if (l.view === 'search' && !l.title && !l.year && !l.results && !l.selected && !l.person) { window.scrollTo({ top: 0, behavior: 'smooth' }); return; }
    go('search');
    restore(BLANK);
  };

  useEffect(() => {
    const n = nav.current;
    if ('scrollRestoration' in window.history) window.history.scrollRestoration = 'manual';
    window.history.replaceState({ app: n.id, depth: n.depth }, '', HASH[vfh(window.location.hash)]);
    const onPop = e => {
      // « Retour » du navigateur ou balayage : ce n'est pas un clic dans la page, le prochain sera voulu, même au même endroit.
      if (tap.current.back) arm(); else tap.current.x = -1000;
      tap.current.back = false;
      n.snaps[n.id] = snap();
      if (e.state && e.state.app) { n.id = e.state.app; n.depth = e.state.depth || 0; }
      else { n.id = n.sid + ':' + (++n.seq); n.depth = 1; window.history.replaceState({ app: n.id, depth: n.depth }, ''); } // adresse modifiée à la main
      const s = n.snaps[n.id] || { ...BLANK, view: vfh(window.location.hash) };
      wantY.current = s.y || 0;
      restore(s);
    };
    window.addEventListener('popstate', onPop);
    return () => window.removeEventListener('popstate', onPop);
  }, [restore, vfh]);

  const loadAlerts = useCallback(() => { if (!isGuest) axios.get('/api/alerts').then(r => setAlerts(r.data.items || [])).catch(() => {}); }, [isGuest]);
  useEffect(() => { if (view === 'search') loadAlerts(); }, [view, loadAlerts]);
  const loadSeasons = useCallback(() => { if (!isGuest) axios.get('/api/seasons').then(r => setNewSeasons(r.data)).catch(() => {}); }, [isGuest]);
  useEffect(() => { if (view === 'search' && !selected) loadSeasons(); }, [view, selected, loadSeasons]); // au retour d'une fiche : ce qui vient de partir n'est plus à proposer
  const sayDone = useCallback(text => setNotice({ type: 'ok', text }), []);
  useEffect(() => { const id = setInterval(loadAlerts, 10 * 60 * 1000); return () => clearInterval(id); }, [loadAlerts]);
  const dismissAlert = key => { setAlerts(a => a.filter(x => x.key !== key)); axios.post('/api/alerts/dismiss', { key }).catch(() => {}); };
  const [getting, setGetting] = useState(false);
  const getAlert = async a => {
    setGetting(true);
    try {
      const { data } = await axios.post(`/api/watch/${a.watch}/get`);
      setMsg(data.problem ? { type: 'err', text: `${a.title} : ${data.problem}` } : null);
      loadAlerts();
    }
    catch (e) { setMsg({ type: 'err', text: e.response?.data?.error || e.message }); }
    setGetting(false);
  };
  const dismissAllAlerts = () => { setAlerts([]); axios.post('/api/alerts/dismiss', { all: true }).catch(() => {}); };
  const rgRef = useRef(null); // bloc « Rangement » des réglages : même bouton Enregistrer que le reste de la page
  // Présence de l'onglet Rangement retenue d'une visite à l'autre : sinon il s'ajoute après coup et décale les autres sous le doigt.
  const hasRg = status ? !!status.rangement : localStorage.getItem('rgTab') === '1';
  useEffect(() => { if (status && !isGuest) localStorage.setItem('rgTab', status.rangement ? '1' : '0'); }, [status, isGuest]);
  const openTab = v => { if (v !== live.current.view) go(v); };
  // Depuis l'onglet Rangement, « Réglages » ouvre les réglages de l'appli (un seul endroit pour tout régler).
  useEffect(() => {
    const on = e => {
      if (e.origin !== window.location.origin || !e.data || !e.data.kesalRangement) return;
      if (e.data.journal) log('rangement', e.data.journal);
      if (e.data.goto !== 'settings') return;
      if (live.current.view !== 'settings') go('settings');
      setTimeout(() => { rgRef.current?.open(); document.getElementById('rg-settings')?.scrollIntoView({ behavior: 'smooth' }); }, 400);
    };
    window.addEventListener('message', on);
    return () => window.removeEventListener('message', on);
  }, [go]);
  // Notification touchée alors que l'appli est déjà ouverte : le service worker dit quel écran montrer.
  const openHash = useRef(null);
  openHash.current = h => { const v = vfh(h); if (v === 'search') { goHome(); loadAlerts(); loadSeasons(); } else openTab(v); };
  useEffect(() => {
    const sw = navigator.serviceWorker;
    if (!sw) return;
    const on = e => {
      if (!e.data || !e.data.findarrOpen) return;
      if (e.ports && e.ports[0]) e.ports[0].postMessage('ok');
      openHash.current(e.data.findarrOpen);
    };
    sw.addEventListener('message', on);
    return () => sw.removeEventListener('message', on);
  }, []);
  const leaveSettings = () => goBack(() => go('search', true));
  // Dossier par défaut annoncé par le client enregistré (affiché quand le champ est vide, pour le client réellement enregistré).
  const detectedDir = status?.clientDirDetected && status.downloader === form.downloader ? status.clientDir : '';
  useEffect(() => {
    if (!notice) return;
    const id = setTimeout(() => setNotice(null), 6000);
    return () => clearTimeout(id);
  }, [notice]);

  const set = k => v => setForm(f => ({ ...f, [k]: v }));

  const loadConfig = useCallback(async () => {
    try {
      const { data } = await axios.get('/api/config');
      setVars({ srv: SERVER_NAMES[data.server || data.mediaServer] || 'Plex', ...(data.guest ? (data.client ? { client: data.client === 'Dossier surveillé' ? t('Dossier surveillé') : data.client } : {}) : { client: data.downloader === 'folder' ? t('Dossier surveillé') : (CLIENT_NAMES[data.downloader] || 'qBittorrent') }) });
      setStatus(data);
      setJournal(!isGuest && !!data.sessionLog);
      if (isGuest) return data; // un invité ne reçoit pas les réglages
      setForm(f => ({
        ...f, publicUrl: data.publicUrl || '', indexerName: data.indexerName, indexerUrl: data.indexerUrl, tmdbLanguage: data.tmdbLanguage, tmdbRegion: data.tmdbRegion, qbitUrl: data.qbitUrl, qbitUser: data.qbitUser,
        qbitSavepath: data.qbitSavepath, qbitCategory: data.qbitCategory, downloader: data.downloader || 'qbittorrent', dlFolder: data.downloadFolder || '', dlPaths: data.downloadPaths || '', plexUrl: data.plexUrl, jellyfinUrl: data.jellyfinUrl,
        mediaServer: data.mediaServer || data.server || 'plex',
        speed: String(data.speed ?? ''), processingTime: String(data.processingTime ?? ''), releaseLang: data.releaseLang || 'fr',
        backups: (data.indexerBackups || []).map(b => ({ name: b.name || '', url: b.url || '', key: '', keySet: b.keySet })), searchEmpty: !!data.indexerSearchEmpty, newSeasons: data.newSeasons !== false
      }));
      if (data.lang !== getLang()) axios.post('/api/lang', { lang: getLang() }).catch(() => {});
      return data;
    } catch (e) { return null; /* backend pas prêt */ }
  }, [isGuest]);

  const loadHealth = useCallback(async fresh => {
    try { const { data } = await axios.get('/api/health', { params: fresh ? { fresh: 1 } : {} }); setHealth(data); return data; } catch (e) { return null; }
  }, []);
  // Au tout premier lancement (rien de renseigné), on arrive directement sur les réglages.
  useEffect(() => {
    // Seule la clé TMDB est indispensable : sans indexeur, on cherche et on range quand même.
    loadConfig().then(d => { if (!isGuest && d && !d.tmdbKeySet) go('settings', true); });
    if (!isGuest) loadHealth();
  }, [loadConfig, loadHealth, go, isGuest]);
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
      const saved = await axios.post('/api/config', {
        tmdb: { key: form.tmdbKey, language: form.tmdbLanguage, region: form.tmdbRegion },
        indexer: { name: form.indexerName, url: form.indexerUrl, key: form.indexerKey },
        // Pas de liste tant que les réglages ne sont pas chargés : un envoi vide effacerait les secours.
        ...(form.backups ? { indexerBackups: form.backups.map(b => ({ name: b.name, url: b.url, key: b.key })), indexerSearchEmpty: form.searchEmpty } : {}),
        downloader: form.downloader, downloadFolder: form.dlFolder.trim(), downloadPaths: form.dlPaths.trim(),
        qbittorrent: { url: form.qbitUrl, user: form.qbitUser, pass: form.qbitPass, savepath: form.qbitSavepath, category: form.qbitCategory },
        mediaServer: form.mediaServer,
        releaseLang: form.releaseLang, newSeasons: form.newSeasons,
        publicUrl: form.publicUrl.trim(),
        plex: { url: form.plexUrl, token: form.plexToken },
        jellyfin: { url: form.jellyfinUrl, key: form.jellyfinKey },
        downloadSpeedMbps: form.speed === '' ? '' : parseFloat(form.speed),
        processingTimeSeconds: form.processingTime === '' ? '' : parseFloat(form.processingTime)
      });
      setForm(f => ({ ...f, tmdbKey: '', indexerKey: '', qbitPass: '', plexToken: '', jellyfinKey: '' }));
      // Les réglages de l'appli d'abord (le Rangement en reprend les connexions, la langue et le dossier de téléchargement), puis ceux du Rangement.
      const rg = rgRef.current ? await rgRef.current.save() : { ok: true };
      if (!rg.ok) { await loadConfig(); setSmsg({ type: 'err', text: t('Réglages de l\'appli enregistrés, mais pas ceux du Rangement : {msg}', { msg: rg.error }) }); return; }
      const hadDir = !!status?.clientDir;
      const now = await loadConfig();
      loadMedia();
      rgRef.current?.test();
      // On vérifie tout de suite que ça marche : le panneau reste ouvert tant qu'une connexion pose problème.
      const h = await loadHealth(true);
      const broken = h && ['tmdb', 'indexer', 'qbit', 'media'].some(k => h[k].ok === false);
      const cleared = [...((saved.data && saved.data.cleared) || []), ...(rg.cleared || [])];
      if (cleared.length) setSmsg({ type: 'warn', text: t('Adresse modifiée : saisissez à nouveau la clé ou le mot de passe de {list} (l\'ancien n\'est jamais envoyé à une autre adresse).', { list: cleared.map(k => ({ qbittorrent: t('client de téléchargement'), plex: 'Plex', jellyfin: 'Jellyfin', indexer: t('indexeur'), indexerBackups: t('un indexeur de secours') }[k] || k)).join(', ') }) });
      else if (broken) setSmsg({ type: 'warn', text: t('Configuration enregistrée, mais une connexion pose problème : voir ci-dessous.') });
      // Le dossier du client vient d'être connu et le Rangement n'est pas réglé : on le propose tout de suite (une seule fois), au lieu de fermer la page.
      else if (now?.rangement && !hadDir && now.clientDir && rgRef.current?.isEmpty()) {
        setSmsg({ type: 'ok', text: t('Connexions enregistrées. Dernière étape, facultative : le Rangement, ci-dessous, peut ranger tout seul les téléchargements terminés dans votre bibliothèque.') });
        rgRef.current.open();
        setTimeout(() => document.getElementById('rg-settings')?.scrollIntoView({ behavior: 'smooth' }), 200);
      }
      else { setSmsg(null); setNotice({ type: 'ok', text: t('Configuration enregistrée.') }); leaveSettings(); }
    } catch (e) {
      setSmsg({ type: 'err', text: t('Erreur : {msg}', { msg: e.response?.data?.error || e.message }) });
    }
  };

  // Comptes invités : chaque action est enregistrée tout de suite (pas besoin du bouton Enregistrer).
  const loadGuests = useCallback(() => axios.get('/api/auth/guests').then(r => setGuests(r.data.guests || [])).catch(() => {}), []);
  useEffect(() => { if (view === 'settings' && !isGuest) loadGuests(); }, [view, isGuest, loadGuests]);
  const guestDo = async (call, okText) => {
    setGmsg(null);
    try { const { data } = await call(); if (data.guests) setGuests(data.guests); if (okText) setGmsg({ type: 'ok', text: okText }); return true; }
    catch (e) { setGmsg({ type: 'err', text: t('Erreur : {msg}', { msg: e.response?.data?.error || e.message }) }); return false; }
  };
  const addGuest = async () => {
    const inv = { name: form.gName.trim(), password: form.gPw };
    if (await guestDo(() => axios.post('/api/auth/guests', { name: form.gName, password: form.gPw, download: !!form.gDl }))) {
      setForm(f => ({ ...f, gName: '', gPw: '', gDl: false })); setGShow(false); setInvite(inv);
    }
  };
  // La case réagit tout de suite ; si le serveur refuse, on relit la liste.
  const setGuestDownload = async (g, download) => {
    setGuests(list => list.map(x => (x.id === g.id ? { ...x, download } : x)));
    if (!(await guestDo(() => axios.patch(`/api/auth/guests/${g.id}`, { download })))) loadGuests();
  };
  const saveGuestPw = async g => {
    const inv = { name: g.name, password: pwVal, changed: true };
    if (await guestDo(() => axios.patch(`/api/auth/guests/${g.id}`, { password: pwVal }), t('Mot de passe changé : {name} devra se reconnecter.', { name: g.name }))) { setPwFor(null); setPwVal(''); setInvite(inv); }
  };
  // Le message d'invitation apparaît en bas du bloc : on l'amène à l'écran.
  useEffect(() => { if (invite && inviteRef.current) inviteRef.current.scrollIntoView({ behavior: 'smooth', block: 'center' }); }, [invite]);
  const siteUrl = (form.publicUrl || '').trim().replace(/\/+$/, '') || window.location.origin;

  // Demandes : le propriétaire les reçoit (onglet 🙋) ; l'invité suit les siennes.
  const loadReqs = useCallback(() => {
    if (isGuest) return;
    axios.get('/api/requests').then(r => { const next = r.data.items || []; setReqs(prev => (JSON.stringify(prev) === JSON.stringify(next) ? prev : next)); }).catch(() => {});
  }, [isGuest]);
  useEffect(() => { loadReqs(); const id = setInterval(loadReqs, 60 * 1000); return () => clearInterval(id); }, [loadReqs]);
  useEffect(() => { if (view === 'req') loadReqs(); }, [view, loadReqs]);
  const loadMine = useCallback(() => {
    if (!isGuest) return;
    axios.get('/api/requests/mine').then(r => setMine(r.data.items || [])).catch(() => {});
  }, [isGuest]);
  useEffect(() => { loadMine(); const id = setInterval(loadMine, 2 * 60 * 1000); return () => clearInterval(id); }, [loadMine]);
  const reqFail = e => setNotice({ type: 'err', text: t('Erreur : {msg}', { msg: e.response?.data?.error || e.message }) });
  const news = isGuest ? mine.filter(r => r.news) : [];
  const seenNews = list => {
    const ids = new Set(list.map(r => r.id));
    setMine(m => m.map(r => (ids.has(r.id) ? { ...r, news: false } : r)));
    axios.post('/api/requests/mine/seen', { items: list.map(r => ({ id: r.id, answer: r.answer })) }).then(r => setMine(r.data.items || [])).catch(loadMine);
  };

  // Pastille de l'onglet Rangement : ce qui attend un geste (prêt à ranger, ou à trier). Rien en Simulation : on ne peut pas ranger.
  const [rgTodo, setRgTodo] = useState(0);
  // « Remplacer ma version » : possible ou non (réglages du Rangement), et les remplacements en cours.
  const [swaps, setSwaps] = useState({ can: false, list: [] });
  const loadRgTodo = useCallback(() => {
    if (isGuest || !hasRg) return;
    axios.get('/api/rangement/status').then(({ data }) => {
      setRgTodo(data.essai ? 0 : (data.compteurs?.ranger || 0) + (data.compteurs?.a_trier || 0));
      setSwaps({ can: !!data.remplacer, list: data.remplacements || [] });
    }).catch(() => {});
  }, [isGuest, hasRg]);
  useEffect(() => { loadRgTodo(); const id = setInterval(loadRgTodo, (view === 'rg' ? 5 : 60) * 1000); return () => clearInterval(id); }, [loadRgTodo, view]);
  // Un clic dans l'onglet Rangement change ce qui reste à faire : la pastille suit tout de suite.
  useEffect(() => {
    const on = e => { if (e.origin === window.location.origin && e.data && e.data.kesalRangement && e.data.changed) loadRgTodo(); };
    window.addEventListener('message', on);
    return () => window.removeEventListener('message', on);
  }, [loadRgTodo]);

  const setReqStatus = async (r, status) => { try { setReqs((await axios.post(`/api/requests/${r.id}`, { status })).data.items || []); return true; } catch (e) { reqFail(e); return false; } };
  const removeReq = async r => { try { setReqs((await axios.delete(`/api/requests/${r.id}`)).data.items || []); } catch (e) { reqFail(e); } };
  const sendRequest = async (item, note, seasons) => {
    await axios.post('/api/requests', { type: item.type, id: item.id, title: item.title, year: item.year, poster: item.poster, note, seasons });
    loadMine();
    setTip(true);
  };
  const askNow = item => sendRequest(item, '', []).catch(reqFail);
  const askedFor = it => mine.some(m => m.type === it.type && String(m.tmdbId) === String(it.id) && (m.status === 'pending' || m.status === 'follow'));
  const pendingReqs = reqs.filter(r => r.status === 'pending');
  // Journal des sessions (s'il est activé) : l'écran affiché, les pastilles et les messages.
  useEffect(() => { log('écran', view); }, [view]);
  useEffect(() => { log('pastilles', `Demandes ${pendingReqs.length} · Rangement ${rgTodo}`); }, [pendingReqs.length, rgTodo]);
  useEffect(() => { [msg, notice, smsg].filter(Boolean).forEach(m => log('message', m.text)); }, [msg, notice, smsg]);
  // Fiche ouverte (propriétaire) : les invités qui attendent ce titre.
  const askers = selected ? [...new Set(reqs.filter(r => (r.status === 'pending' || r.status === 'follow') && r.type === selected.type && String(r.tmdbId) === String(selected.id)).flatMap(r => r.by.map(b => b.name)))] : [];

  // Ma liste (invités) : le propriétaire a la watchlist Plex, un invité garde ses titres ici.
  const loadMyList = useCallback(() => {
    if (!isGuest) return;
    axios.get('/api/mylist').then(r => setMyList(r.data.items || [])).catch(() => {});
  }, [isGuest]);
  useEffect(() => { loadMyList(); }, [loadMyList]);
  const sameTitle = (r, it) => r.type === it.type && String(r.tmdbId) === String(it.id);
  const inMyList = it => myList.some(r => sameTitle(r, it));
  const listedKeys = new Set(myList.map(r => r.type + r.tmdbId));
  const shownList = isGuest && account.linked ? myList.filter(r => !r.copied) : myList;
  // La liste réagit tout de suite ; si le serveur refuse, on la relit.
  const toggleMyList = async it => {
    const was = inMyList(it);
    setMyList(l => (was ? l.filter(r => !sameTitle(r, it)) : [{ type: it.type, tmdbId: String(it.id), title: it.title, year: it.year, poster: it.poster, at: new Date().toISOString() }, ...l]));
    try {
      if (was) await axios.delete(`/api/mylist/${it.type}/${it.id}`);
      else await axios.post('/api/mylist', { type: it.type, id: it.id, title: it.title, year: it.year, poster: it.poster });
    } catch (e) { loadMyList(); reqFail(e); }
  };

  // Compte Plex de l'invité : relié, il a la watchlist Plex à la place de « Ma liste ».
  const linked = isGuest && account.linked;
  const loadAccount = useCallback(() => {
    if (!isGuest) return;
    axios.get('/api/plexlink').then(r => setAccount(r.data)).catch(() => {});
  }, [isGuest]);
  useEffect(() => { loadAccount(); }, [loadAccount]);
  const linkPlex = async () => {
    // La fenêtre doit s'ouvrir pendant le clic, sinon le navigateur la bloque ; le lien « Ouvrir la page Plex » reste en secours.
    const win = window.open('', '_blank');
    if (win) win.opener = null;
    try {
      const { data } = await axios.post('/api/plexlink');
      if (win) win.location = data.url;
      setAccount(a => ({ ...a, url: data.url, error: null }));
    } catch (e) {
      if (win) win.close();
      setAccount(a => ({ ...a, error: e.response?.data?.error || e.message }));
    }
  };
  const unlinkPlex = async () => {
    if (!window.confirm(t('Délier votre compte Plex ?'))) return;
    try { setAccount((await axios.delete('/api/plexlink')).data); loadMyList(); } catch (e) { reqFail(e); }
  };
  // Tant qu'un accord est attendu : on demande au serveur toutes les 3 s (et au retour sur la page), 10 minutes au plus.
  useEffect(() => {
    if (!account.url) return;
    let stale = false;
    const ask = () => axios.post('/api/plexlink/check').then(r => {
      if (stale || !r.data.linked) return;
      setAccount(r.data);
      setNotice({ type: 'ok', text: t('Compte Plex relié. Les titres de « Ma liste » sont recopiés dans votre watchlist.') });
      // la recopie se fait côté serveur, en arrière-plan
      setTimeout(loadMyList, 5000);
      setTimeout(loadMyList, 30000);
    }).catch(() => {});
    const timer = setInterval(ask, 3000);
    const stop = setTimeout(() => setAccount(a => ({ ...a, url: null })), 10 * 60 * 1000);
    window.addEventListener('focus', ask);
    return () => { stale = true; clearInterval(timer); clearTimeout(stop); window.removeEventListener('focus', ask); };
  }, [account.url, loadMyList]);

  // Tuto de première connexion d'un invité, une fois par compte et par navigateur.
  const tutoKey = 'tuto1:' + (user || '');
  // Les notifications lui sont proposées à une autre visite, ou dès sa première demande ; tout de suite dans l'appli installée (iPhone).
  useEffect(() => {
    if (!isGuest || !user) return;
    const first = !localStorage.getItem(tutoKey);
    if (first) setTuto(true);
    if (!first || installed()) setTip(true);
  }, [isGuest, user, tutoKey]);
  const closeTip = useCallback(() => setTip(false), []);
  const closeTuto = useCallback(() => { localStorage.setItem(tutoKey, '1'); setTuto(false); }, [tutoKey]);
  const removeGuest = g => { if (window.confirm(t('Supprimer l\'invité « {name} » ? Il sera déconnecté.', { name: g.name }))) guestDo(() => axios.delete(`/api/auth/guests/${g.id}`), t('Invité supprimé.')); };

  // Watchlist Plex : état du titre ouvert, puis ajout / retrait en un clic (Plex seulement).
  const wlParams = it => ({ type: it.type, tmdbId: it.id, title: it.title, year: it.year });
  useEffect(() => {
    setWl(null);
    if (!selected || plexInfo?.server !== 'plex' || (isGuest && !linked)) return; // un invité n'a que la sienne, une fois son compte relié
    let stale = false;
    axios.get('/api/watchlist', { params: wlParams(selected) })
      .then(r => { if (stale) return; if (r.data.relink) loadAccount(); else if (r.data.available) setWl({ found: r.data.found, inList: r.data.inList }); })
      .catch(() => {});
    return () => { stale = true; };
  }, [selected, plexInfo, isGuest, linked, loadAccount]);
  const toggleWatchlist = async () => {
    const on = !wl.inList;
    setWl(w => ({ ...w, busy: true, error: null }));
    try {
      const { data } = await axios.post('/api/watchlist', { ...wlParams(selected), on });
      setWl({ found: true, inList: data.inList });
    } catch (e) { setWl(w => ({ ...w, busy: false, error: e.response?.data?.error || e.message })); loadAccount(); }
  };

  // Suivi (téléchargement automatique) : même liste que le calendrier. Le titre ouvert se suit ou se retire en un clic.
  const [followed, setFollowed] = useState(null); // clés « movie123 » des titres suivis, null tant que non lues
  const [followErr, setFollowErr] = useState(null);
  const loadFollowed = useCallback(() => {
    if (isGuest || !canGet) return;
    axios.get('/api/watch').then(r => setFollowed((r.data.items || []).map(i => i.type + i.id))).catch(() => {});
  }, [isGuest, canGet]);
  useEffect(loadFollowed, [loadFollowed, reqs]); // répondre à une demande peut ajouter ou retirer un titre
  const toggleFollow = async it => {
    const key = it.type + it.id;
    const on = followed.includes(key);
    if (on && !window.confirm(t('Ne plus suivre « {title} » ?', { title: it.title }))) return;
    setFollowErr(null);
    try {
      const { data } = on
        ? await axios.delete(`/api/watch/${key}`)
        : await axios.post('/api/watch', { id: it.id, type: it.type, title: it.title, originalTitle: it.originalTitle, year: it.year, poster: it.poster });
      setFollowed((data.items || []).map(i => i.type + i.id));
    } catch (e) { setFollowErr(e.response?.data?.error || e.message); }
  };

  const resetSelection = () => { gen.current.sel++; gen.current.rel++; gen.current.cast++; job.current = null; setLoading(false); setCast([]); setSelected(null); setOverview(null); setSeason(null); setEpisode(''); setPlex(null); setReleases([]); setSummary(null); setBundle(null); };

  // Affiche des résultats TMDB avec leur présence sur Plex. L'indexeur n'est interrogé qu'au clic sur un titre.
  const showItems = res => {
    setResults(res); setPeople(NO_PEOPLE); setOnPlex({});
    loadPresence(res);
  };
  const loadPresence = res => {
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
    runSearch(q, override !== undefined ? '' : year);
  };
  const runSearch = async (q, y) => {
    setSugOpen(false); setPerson(null); setFromPerson(null); setResults(null); setPeople(NO_PEOPLE); resetSelection(); setMsg(null);
    setLoading(true);
    gen.current.per++;
    const ok = fresh('res');
    const end = begin({ kind: 'search', q, year: y });
    try {
      const r = await axios.get('/api/tmdb/search', { params: { q, year: y } });
      if (!ok()) return; // on est passé à autre chose entre-temps
      const res = r.data.results || [];
      const found = r.data.people || [];
      if (res.length || found.length) remember(res.length && r.data.corrected && !r.data.peopleFirst ? res[0].title : q);
      showItems(res);
      setPeople({ items: found, first: !!r.data.peopleFirst });
      if (!res.length && !found.length) setMsg({ type: 'warn', text: t('Aucun film ni série trouvé. Essayez avec moins de mots ou une autre orthographe.') });
      else if (r.data.corrected && !r.data.peopleFirst) setMsg({ type: 'warn', text: t('Aucun titre exactement « {q} » : voici les plus proches (faute de frappe corrigée).', { q }) });
    } catch (err) {
      if (!ok()) return;
      setMsg({ type: 'err', text: t('Erreur recherche : {msg}', { msg: err.response?.data?.error || err.message }) });
    }
    end();
    setLoading(false);
  };

  // Plex d'abord, puis l'indexeur si le contenu n'y est pas déjà.
  // all : montrer aussi les versions de ce qu'on a déjà (pour le remplacer).
  const findReleases = async (item, seasonObj, ep, all) => {
    setLoading(true); setPlex(null); setReleases([]); setSummary(null); setBundle(null); setMsg(null);
    const ok = fresh('rel');
    const end = begin({ kind: 'releases', args: [item, seasonObj, ep, all] });
    const params = {
      tmdbId: item.id, title: item.title, originalTitle: item.originalTitle, year: item.year, type: item.type,
      season: seasonObj?.number, episode: ep || undefined, episodes: seasonObj?.aired ?? seasonObj?.episodes
    };
    try {
      const p = await axios.get('/api/media/check', { params });
      if (!ok()) return;
      setPlex(p.data);
      // Déjà là : le propriétaire voit quand même les autres versions, pour remplacer s'il veut.
      const owned = !isGuest && (all || (p.data.available && (item.type === 'movie' || !!seasonObj)));
      if (canGet && !noIndexer && (!p.data.available || owned)) {
        const r = await axios.get('/api/search', { params: owned ? { ...params, owned: 1 } : params });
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
    end();
    setLoading(false);
  };

  // push = false quand l'appelant a déjà ouvert une entrée d'historique pour cet écran.
  const pick = async (item, push = true) => {
    if (push) go('search');
    resetSelection(); setSelected(item); setMsg(null);
    loadCast(item);
    if (item.type === 'movie') return findReleases(item);
    return loadOverview(item);
  };
  const loadCast = item => {
    const ok = fresh('cast');
    axios.get('/api/tmdb/credits', { params: { type: item.type, id: item.id } }).then(r => { if (ok()) setCast(r.data.cast || []); }).catch(() => {});
  };
  const loadOverview = async item => {
    const ok = fresh('sel');
    const end = begin({ kind: 'overview', item });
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
    end();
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
    gen.current.res++; gen.current.per++; job.current = null; setLoading(false);
    if (sg.kind === 'person') { setTitle(sg.name); return openPerson(sg.id, false); }
    setTitle(sg.title); remember(sg.title);
    showItems([sg]);
    pick(sg, false);
  };

  // Entrée n'ouvre une suggestion que si on l'a choisie aux flèches : la souris posée là par hasard ne compte pas.
  const byKeys = useRef(false);
  const onTitleKey = e => {
    if (!sugOpen || !sugs.length) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') byKeys.current = true;
    if (e.key === 'ArrowDown') { e.preventDefault(); setSugIdx(i => (i + 1) % sugs.length); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); setSugIdx(i => (i <= 0 ? sugs.length - 1 : i - 1)); }
    else if (e.key === 'Escape') setSugOpen(false);
    else if (e.key === 'Enter' && sugIdx >= 0 && byKeys.current) { e.preventDefault(); openFromSuggestion(sugs[sugIdx]); }
  };

  // Fiche d'un acteur : tous ses films/séries, et lesquels sont déjà sur Plex.
  const openPerson = async (id, push = true) => {
    if (push) go('search');
    const ok = fresh('per');
    const end = begin({ kind: 'person', id });
    setPerson('loading'); setPersonPlex({}); setMsg(null);
    try {
      const { data } = await axios.get(`/api/tmdb/person/${id}`);
      if (!ok()) return;
      setPerson(data);
      loadPersonPlex(data);
    } catch (err) {
      if (!ok()) return;
      setPerson(null);
      setMsg({ type: 'err', text: t('Erreur : {msg}', { msg: err.response?.data?.error || err.message }) });
    }
    end();
  };
  const loadPersonPlex = data => {
    const ok = fresh('per');
    const items = data.credits.map(c => ({ id: c.id, type: c.type, title: c.title, originalTitle: c.originalTitle, year: c.year }));
    axios.post('/api/media/presence', { items }).then(pr => {
      if (!ok()) return;
      const m = {}; data.credits.forEach((c, i) => { m[c.type + c.id] = pr.data.present[i]; });
      setPersonPlex(m);
    }).catch(() => {});
  };

  // Au retour sur un écran, relance ce qui n'avait pas fini de charger quand on l'a quitté.
  resume.current = s => {
    const j = s.job;
    if (j?.kind === 'search') return runSearch(j.q, j.year);
    if (j?.kind === 'person') return openPerson(j.id, false);
    if (s.results && s.results.length && !Object.keys(s.onPlex).length) loadPresence(s.results);
    if (s.person && s.person.credits && !Object.keys(s.personPlex).length) loadPersonPlex(s.person);
    if (s.selected && !s.cast.length) loadCast(s.selected);
    if (j?.kind === 'overview') loadOverview(j.item);
    if (j?.kind === 'releases') findReleases(...j.args);
  };

  const openFromPerson = c => {
    const p = personPlex[c.type + c.id];
    go('search');
    gen.current.res++; gen.current.per++;
    setFromPerson(person);
    setPerson(null);
    const item = { id: c.id, type: c.type, title: c.title, originalTitle: c.originalTitle, year: c.year, poster: c.poster, overview: c.overview || '' };
    setResults([item]); setPeople(NO_PEOPLE);
    setOnPlex(p ? { [c.type + c.id]: { state: p.present ? 'complete' : 'absent', ratingKey: p.ratingKey } } : {});
    pick(item, false);
  };

  // Ouvre la fiche d'un titre du calendrier ou de la liste suivie, dans l'onglet Recherche.
  const openFromCalendar = it => {
    go('search'); setPerson(null); setFromPerson(null); setMsg(null);
    const item = { id: it.id, type: it.type, title: it.title, originalTitle: it.originalTitle || it.title, year: it.year, poster: it.poster, overview: it.overview || '' };
    setResults(null); setPeople(NO_PEOPLE);
    setOnPlex({}); gen.current.per++;
    const ok = fresh('res');
    pick(item, false); // tout de suite : le lien vers Plex arrive ensuite, sans faire attendre la fiche
    axios.post('/api/media/presence', { items: [item] }).then(pr => {
      const p = pr.data.present[0];
      if (ok()) setOnPlex({ [item.type + item.id]: { state: p.present ? 'complete' : 'absent', ratingKey: p.ratingKey } });
    }).catch(() => {});
  };

  // Passer d'une saison à l'autre remplace l'entrée d'historique (un seul « Retour » ramène à la liste des saisons).
  const openSeason = s => { go('search', season !== null); setSeason(s); setEpisode(''); findReleases(selected, s, ''); };
  const backToSeasons = () => { gen.current.rel++; job.current = null; setLoading(false); setSeason(null); setEpisode(''); setPlex(null); setReleases([]); setSummary(null); setBundle(null); setMsg(null); };

  const handleDownload = async (r, replace) => {
    const mark = v => setSent(s => ({ ...s, [r.id]: v }));
    mark('busy');
    try {
      const { data } = await axios.post('/api/download', { releaseId: r.id, item: { type: selected.type, id: selected.id }, replace: replace ? { type: selected.type, id: selected.id, title: selected.title } : undefined });
      mark(replace ? 'replace' : data.duplicate ? 'duplicate' : 'added');
      if (replace) loadRgTodo();
      else if (askers.length) setTimeout(loadReqs, 3000); // la demande de l'invité vient d'être traitée toute seule
    } catch (err) {
      mark(err.response?.data?.error || err.message);
    }
  };

  // Une version de ce qu'on possède déjà : téléchargée, puis échangée avec l'ancienne par le Rangement.
  const canSwap = !isGuest && hasRg && swaps.can && !!plex?.available && (plex.versions || []).length > 0;
  const describe = v => [v.quality, v.codec, v.hdr && 'HDR', v.lang || (v.audio || []).join(', '), t('{size} Go', { size: v.sizeGB })].filter(Boolean).join(' · ');
  const swap = r => {
    const lines = [
      t('Remplacer votre version de « {title} » ?', { title: selected.title }), '',
      ...plex.versions.map(v => t('Actuelle : {v}', { v: describe(v) + (v.episodes ? ' — ' + t('{n} épisode(s)', { n: v.episodes }) : '') })),
      t('Nouvelle : {v}', { v: describe(r) }),
      ...compare(r, plex.versions, summary?.aired), '',
      ...(selected.type === 'tv' ? [t('Seuls les épisodes contenus dans cette version sont remplacés. Ceux qui vous manquent sont ajoutés.')] : []),
      t('L\'ancienne reste en place jusqu\'à ce que la nouvelle soit arrivée et copiée, puis elle est gardée 7 jours dans la corbeille.')
    ];
    if (window.confirm(lines.join('\n'))) handleDownload(r, true);
  };
  const mySwaps = selected && !isGuest ? swaps.list.filter(o => o.tv === (selected.type === 'tv') && String(o.tmdb_id) === String(selected.id)) : [];
  const dropSwap = async o => {
    if (!o.motif && !window.confirm(t('Ne plus remplacer ? Le téléchargement continue, et votre version actuelle reste en place.'))) return;
    try { const { data } = await axios.post('/api/rangement/replace/cancel', { id: o.id }); setSwaps(s => ({ ...s, list: data.remplacements || [] })); if (data.trop_tard) setMsg({ type: 'err', text: t('Trop tard : l\'échange est déjà en cours. Vous pourrez l\'annuler depuis l\'historique du Rangement.') }); }
    catch (e) { setMsg({ type: 'err', text: e.response?.data?.error || e.message }); }
  };

  const isSent = r => ['added', 'duplicate', 'replace'].includes(sent[r.id]);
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
    const done = isSent(r);
    return (
      <div className="grab">
        <div className="grabbtns">
        {canSwap && !done && s !== 'busy' && <button onClick={() => swap(r)}>{t('🔁 Remplacer ma version')}</button>}
        <button className={canSwap && !done && s !== 'busy' ? 'ghost' : ''} onClick={() => handleDownload(r)} disabled={s === 'busy' || done}>
          {s === 'busy' ? t('⏳ Envoi…') : s === 'replace' ? t('✅ Remplacement demandé') : s === 'added' ? t('✅ Envoyé') : s === 'duplicate' ? t('✅ Déjà dans {client}') : t('📥 Récupérer')}
        </button>
        </div>
        {s === 'added' && <div className="small">{t('Sur {srv} dans ~{eta}', { eta: r.estimatedLabel })}</div>}
        {s && s !== 'busy' && !done && <div className="small graberr">{t('Erreur : {msg}', { msg: s })}</div>}
      </div>
    );
  };

  useEffect(() => {
    if (!canGet) return; // un invité sans droit de téléchargement ne voit pas les téléchargements du propriétaire
    const tick = async () => {
      try { setTorrents((await axios.get('/api/qbit/status')).data.torrents || []); } catch (e) { /* silencieux */ }
    };
    tick();
    const id = setInterval(tick, 5000);
    return () => clearInterval(id);
  }, [canGet]);

  // Pastille : verte si la connexion répond, rouge si elle échoue (survol = raison), grise si rien n'est renseigné.
  const dot = (ok, h) => {
    const state = h ? h.ok : (ok ? true : null);
    return <span className={'chip ' + (state === true ? 'ok' : state === false ? 'bad' : '')} title={h ? h.msg : ''}>{state === true ? '●' : '○'}</span>;
  };

  // Un invité sans droit de téléchargement peut demander ce titre : même règle pour le bouton du haut et le cadre du bas de la fiche.
  const canAsk = isGuest && !canGet && !!selected && (selected.type === 'movie'
    ? !!plex && !plex.available && !loading
    : !!overview && overview !== 'loading' && !season && overview.seasons.some(s => s.status !== 'upcoming' && !s.plexComplete));

  return (
    <SiteContext.Provider value={site}>
    <div className="wrap">
      <header>
        <h1><button className="home" title={t('Retour à l\'accueil')} aria-label={'Findarr – ' + t('Retour à l\'accueil')} onClick={goHome}><img src="/icon.svg" alt="" />Findarr</button></h1>
        <div className="row">
          {isGuest && <button className="ghost" title={t('Comment ça marche ?')} aria-label={t('Comment ça marche ?')} onClick={() => setTuto(true)}>❓</button>}
          {isGuest && <span className="chip who" title={t('Vous êtes connecté en tant qu\'invité.')}>{user ? t('👥 {name}', { name: user }) : t('👥 Invité')}</span>}
          {status && !isGuest && <div className="hstat row">
            <span className="small">TMDB {dot(status.tmdbKeySet, health?.tmdb)}</span>
            <span className="small">{status.indexerName || t('Indexeur')} {dot(status.indexerKeySet, health?.indexer)}</span>
            <span className="small">{SERVER_NAMES[status.server || status.mediaServer] || 'Plex'} {dot(!!status.server, health?.media)}</span>
            <span className="small">{CLIENT_NAMES[status.downloader] || 'qBit'} {dot(status.downloader === 'folder' ? !!status.downloadFolder : !!status.qbitUrl, health?.qbit)}</span>
          </div>}
          {!isGuest && <button className={'ghost' + (view === 'settings' ? ' on' : '')} aria-current={view === 'settings' ? 'page' : undefined}
            aria-label={t('⚙️ Réglages')} onClick={() => (view === 'settings' ? leaveSettings() : go('settings'))}><IconLabel text={t('⚙️ Réglages')} /></button>}
          <button className="ghost" title={t('Se déconnecter')} onClick={async () => { await leaveDevice(); await axios.post('/api/auth/logout'); window.location.reload(); }}>⎋</button>
        </div>
      </header>

      {notice && <div className={'banner ' + notice.type} role="status" onClick={() => setNotice(null)}>{notice.text}</div>}
      {tuto && isGuest && <Tutorial name={user} canDownload={canGet} plex={account.available} onClose={closeTuto} />}
      {tip && !tuto && isGuest && !canGet && <NotifyTip user={user} onClose={closeTip} />}

      {view === 'settings' && !isGuest && (
        <div className="settings">
          <div className="pagehead">
            <button className="ghost" onClick={leaveSettings}>{t('← Retour')}</button>
            <h2>{t('⚙️ Réglages')}</h2>
          </div>
          {smsg && <div className={'banner ' + smsg.type} style={{ marginTop: 0 }}>{smsg.text}</div>}
          {status && !status.indexerKeySet && (
            <div className="banner warn" style={{ marginTop: 0 }}>
              {t('Pour commencer, il suffit de la clé TMDB (gratuite). Pour télécharger, ajoutez un indexeur et votre client de téléchargement ; Plex ou Jellyfin est facultatif. Cliquez sur Enregistrer : chaque connexion est testée.')} <Help to="debut" />
            </div>
          )}
          <h2 className="sstep"><span>1</span>{t('Chercher')}</h2>
          <Group title={t('TMDB (recherche)')} hint={t('Pour chercher les films et séries. La clé est gratuite.')} h={health?.tmdb} help="tmdb">
            <Field label={t('Clé API TMDB') + (status?.tmdbKeySet ? t(' (déjà enregistrée)') : '')} type="password" value={form.tmdbKey} onChange={set('tmdbKey')} placeholder={status?.tmdbKeySet ? t('•••••• (laisser vide pour garder)') : t('themoviedb.org → Réglages → API')} />
            <Field label={t('Langue des titres (TMDB)')} value={form.tmdbLanguage} onChange={set('tmdbLanguage')} placeholder={t('automatique (suit la langue de l\'interface)')} />
            <Field label={t('Pays du calendrier, pour ceux qui n\'ont rien choisi')} value={form.tmdbRegion} onChange={set('tmdbRegion')} placeholder={t('automatique (suit la langue de l\'interface)')} />
          </Group>
          <section className="group">
            <div className="ghead"><h3>{t('📅 Votre calendrier')}</h3></div>
            <div className="small">{t('Les pays dont vous voulez voir les sorties. Chaque invité choisit les siens en haut de son calendrier.')}</div>
            <Countries />
          </section>
          <Group title={t('Indexeur (Torznab)')} hint={t('Le moteur qui trouve les versions à télécharger (Prowlarr, Jackett ou un tracker compatible). Sans lui, la recherche, le calendrier, les demandes et le Rangement marchent, mais rien ne peut être téléchargé.')} h={health?.indexer} help="indexer">
            <Field label={t('Nom de l\'indexeur (affiché dans l\'interface)')} value={form.indexerName} onChange={set('indexerName')} placeholder={t('Indexeur')} />
            <Field label={t('URL de l\'indexeur (Torznab)')} value={form.indexerUrl} onChange={set('indexerUrl')} placeholder="http://prowlarr:9696/1/" />
            <Field label={t('Clé API de l\'indexeur') + (status?.indexerKeySet ? t(' (déjà enregistrée)') : '')} type="password" value={form.indexerKey} onChange={set('indexerKey')} placeholder={status?.indexerKeySet ? t('•••••• (laisser vide pour garder)') : t('Collez la clé ici')} />
            {form.backups && <Backups list={form.backups} searchEmpty={form.searchEmpty} health={health?.indexerBackups} onList={set('backups')} onSearchEmpty={set('searchEmpty')} />}
          </Group>
          <h2 className="sstep"><span>2</span>{t('Télécharger')}</h2>
          <Group title={t('Client de téléchargement')} hint={t('Là où partent les téléchargements. Choisissez celui que vous utilisez ; avec « Dossier surveillé », le fichier .torrent est simplement déposé dans un dossier (rTorrent, aria2, Synology Download Station… le prennent de là).')} h={health?.qbit} help={form.downloader}>
            <div>
              <label htmlFor="dl-client">{t('Client de téléchargement')}</label>
              <select id="dl-client" value={form.downloader} onChange={e => set('downloader')(e.target.value)}>
                {Object.entries(CLIENT_NAMES).map(([k, n]) => <option key={k} value={k}>{k === 'folder' ? t('Dossier surveillé') : n}</option>)}
              </select>
            </div>
            {form.downloader === 'folder' ? <>
              <Field label={t('Dossier où déposer les .torrent')} value={form.dlFolder} onChange={set('dlFolder')} placeholder="/watch" />
            </> : <>
              <Field label={t('Adresse de {client}', { client: CLIENT_NAMES[form.downloader] })} value={form.qbitUrl} onChange={set('qbitUrl')} placeholder={(here(status) + (CLIENT_PORTS[form.downloader] || ''))} />
              {form.downloader !== 'deluge' && <Field label={form.downloader === 'transmission' ? t('Utilisateur (si demandé)') : t('Utilisateur')} value={form.qbitUser} onChange={set('qbitUser')} />}
              <Field label={(form.downloader === 'transmission' ? t('Mot de passe (si demandé)') : t('Mot de passe')) + (status?.qbitPassSet ? t(' (déjà enregistré)') : '')} type="password" value={form.qbitPass} onChange={set('qbitPass')} placeholder={status?.qbitPassSet ? t('•••••• (laisser vide pour garder)') : ''} />
              <div>
                <label htmlFor="dl-dir">{t('Dossier de téléchargement (chemin vu par {client})', { client: CLIENT_NAMES[form.downloader] })}</label>
                <input id="dl-dir" value={form.qbitSavepath} onChange={e => set('qbitSavepath')(e.target.value)} autoComplete="off" spellCheck="false"
                  placeholder={detectedDir || t('vide = dossier par défaut de {client}', { client: CLIENT_NAMES[form.downloader] })} />
                <span className="small" style={{ display: 'block', marginTop: 4 }}>{detectedDir && !form.qbitSavepath.trim()
                  ? t('Vide : {client} garde son dossier par défaut, {dir}.', { client: CLIENT_NAMES[form.downloader], dir: detectedDir })
                  : t('Laissez vide pour garder le dossier par défaut de {client}.', { client: CLIENT_NAMES[form.downloader] })}{status?.rangement ? ' ' + t('C\'est le dossier que le Rangement surveille (étape 4).') : ''}</span>
              </div>
              <Field label={form.downloader === 'qbittorrent' ? t('Catégorie') : t('Étiquette')} value={form.qbitCategory} onChange={set('qbitCategory')} placeholder="arr" />
            </>}
          </Group>
          <h2 className="sstep"><span>3</span>{t('Votre bibliothèque')} <em>{t('facultatif')}</em></h2>
          <Group title={t('Serveur de médias')} hint={t('Facultatif : sert à savoir ce que vous avez déjà.')} h={health?.media} help={form.mediaServer}>
            <div>
              <label htmlFor="media-server">{t('Serveur de médias')}</label>
              <select id="media-server" value={form.mediaServer} onChange={e => set('mediaServer')(e.target.value)}>
                <option value="plex">Plex</option>
                <option value="jellyfin">Jellyfin</option>
              </select>
            </div>
            {form.mediaServer === 'jellyfin' ? <>
              <Field label={t('URL Jellyfin')} value={form.jellyfinUrl} onChange={set('jellyfinUrl')} placeholder={here(status) + ':8096'} />
              <Field label={t('Clé API Jellyfin') + (status?.jellyfinKeySet ? t(' (déjà enregistrée)') : '')} type="password" value={form.jellyfinKey} onChange={set('jellyfinKey')} placeholder={status?.jellyfinKeySet ? t('•••••• (laisser vide pour garder)') : t('Tableau de bord → Clés API')} />
            </> : <>
              <Field label={t('URL Plex')} value={form.plexUrl} onChange={set('plexUrl')} placeholder={here(status) + ':32400'} />
              <Field label={t('Token Plex') + (status?.plexTokenSet ? t(' (déjà enregistré)') : '')} type="password" value={form.plexToken} onChange={set('plexToken')} placeholder={status?.plexTokenSet ? t('•••••• (laisser vide pour garder)') : ''} />
            </>}
            <label className="check" style={{ gridColumn: '1 / -1' }}>
              <input type="checkbox" checked={form.newSeasons} onChange={e => set('newSeasons')(e.target.checked)} />
              <span>
                <b>{t('Me signaler les nouvelles saisons de mes séries')}</b>
                <span className="small" style={{ display: 'block' }}>{t('Une fois par jour, toutes les séries de votre bibliothèque sont comparées avec TMDB. Les saisons qui vous manquent s\'affichent sur l\'accueil ; rien n\'est téléchargé tout seul.')}</span>
              </span>
            </label>
          </Group>
          {status?.rangement && <>
            <h2 className="sstep"><span>4</span>{t('Ranger dans la bibliothèque')} <em>{t('facultatif')}</em></h2>
            <section className="group" id="rg-settings">
              <div className="ghead"><h3>{t('🗂️ Rangement')}</h3></div>
              <div className="small">{t('Range tout seul les téléchargements terminés : le fichier arrive dans le dossier de téléchargement, son titre est reconnu avec TMDB, puis il est copié au bon endroit de la bibliothèque sous un nom propre.')}</div>
              <RangementSettings ref={rgRef} clientKind={form.downloader} dlPaths={form.dlPaths} onDlPaths={set('dlPaths')} srv={SERVER_NAMES[form.mediaServer] || 'Plex'} onOpenTab={() => go('rg')} />
            </section>
          </>}
          <h2 className="sstep">{t('Préférences')}</h2>
          <Group title={t('Versions proposées')} hint={t('Détermine quelle version passe en premier (★ MEILLEURE VERSION) et laquelle est téléchargée automatiquement pour les titres suivis. Les autres restent dans la liste.')}>
            <div>
              <label htmlFor="release-lang">{t('Langue préférée des versions')}</label>
              <select id="release-lang" value={form.releaseLang} onChange={e => set('releaseLang')(e.target.value)}>
                <option value="fr">{t('Français d\'abord (VF, MULTI), puis VOSTFR')}</option>
                <option value="vostfr">{t('VOSTFR d\'abord (sous-titres), puis français')}</option>
                <option value="any">{t('Peu importe : le codec et les sources décident')}</option>
              </select>
            </div>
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
            {status?.port && <PortField current={status.port} />}
          </Group>
          <h2 className="sstep">{t('Comptes')}</h2>
          {!noAuth && status && (
            <section className="group">
              <div className="ghead">
                <h3>{t('👥 Invités (famille, amis)')}</h3>
                {guests.length > 0 && <span className="conn ok">{t(guests.length > 1 ? '{n} comptes invités' : '{n} compte invité', { n: guests.length })}</span>}
              </div>
              <div className="small">{t('Un compte par personne, avec son nom d\'utilisateur et son mot de passe. Ils voient ce qui est déjà sur {srv} et cherchent des films, séries et acteurs. Ils n\'ont accès ni aux réglages, ni à l\'historique, ni à vos titres suivis. Vous pouvez supprimer un compte à tout moment ; le droit de télécharger se donne compte par compte.')}</div>
              <div className="grid" style={{ marginTop: 10 }}>
                <Field label={t('Adresse du site à donner aux invités')} value={form.publicUrl} onChange={set('publicUrl')} placeholder={window.location.origin} />
              </div>
              <div className="small">{t('Elle sert dans le message d\'invitation (à enregistrer avec le bouton Enregistrer). Mettez l\'adresse que vos invités peuvent ouvrir de chez eux.')}</div>
              {guests.map(g => (
                <div key={g.id} className="card grow">
                  <div className="gname"><b>{g.name}</b></div>
                  <label className="check">
                    <input type="checkbox" checked={g.download} onChange={e => setGuestDownload(g, e.target.checked)} />
                    <span>{t('Peut télécharger')}</span>
                  </label>
                  <button className="ghost" onClick={() => { setPwFor(pwFor === g.id ? null : g.id); setPwVal(''); }}>{t('Changer le mot de passe')}</button>
                  <button className="ghost" onClick={() => removeGuest(g)}>{t('Supprimer')}</button>
                  {pwFor === g.id && (
                    <div className="row" style={{ flexBasis: '100%' }}>
                      <input type="password" autoComplete="new-password" placeholder={t('Nouveau mot de passe (8 caractères minimum)')} value={pwVal} onChange={e => setPwVal(e.target.value)} style={{ flex: 1, minWidth: 0 }} />
                      <button disabled={pwVal.length < 8} onClick={() => saveGuestPw(g)}>{t('Valider')}</button>
                    </div>
                  )}
                </div>
              ))}
              {guests.length === 0 && <div className="small" style={{ marginTop: 10 }}>{t('Aucun invité pour l\'instant.')}</div>}
              <h4 className="gadd">{t('Ajouter un invité')}</h4>
              <div className="grid" style={{ marginTop: 0 }}>
                <Field label={t('Nom d\'utilisateur')} value={form.gName} onChange={set('gName')} />
                <div>
                  <label>{t('Mot de passe (8 caractères minimum)')}</label>
                  <div className="row" style={{ flexWrap: 'nowrap', gap: 8 }}>
                    <input type={gShow ? 'text' : 'password'} autoComplete="new-password" autoCapitalize="none" value={form.gPw} onChange={e => set('gPw')(e.target.value)} style={{ flex: 1, minWidth: 0 }} />
                    <button type="button" className="ghost" title={t('Générer un mot de passe')} aria-label={t('Générer un mot de passe')} onClick={() => { set('gPw')(genPassword()); setGShow(true); }}>🎲</button>
                  </div>
                </div>
                <label className="check">
                  <input type="checkbox" checked={!!form.gDl} onChange={e => set('gDl')(e.target.checked)} />
                  <span>
                    <b>{t('Peut télécharger')}</b>
                    <span className="small" style={{ display: 'block' }}>{t('Décoché : il voit seulement ce qui est déjà sur {srv}. Coché : il peut aussi chercher une version et l\'envoyer à {client} ; ses envois sont marqués à son nom dans l\'historique.')}</span>
                  </span>
                </label>
                <div className="row" style={{ gridColumn: '1 / -1' }}>
                  <button disabled={form.gName.trim().length < 2 || form.gPw.length < 8} onClick={addGuest}>{t('Ajouter l\'invité')}</button>
                </div>
              </div>
              {gmsg && <div className={'banner ' + gmsg.type} style={{ margin: '12px 0 0' }}>{gmsg.text}</div>}
              {invite && <div ref={inviteRef}><Invite inv={invite} url={siteUrl} onClose={() => setInvite(null)} /></div>}
            </section>
          )}
          <Notifications />
          <section className="group">
            <details>
              <summary style={{ cursor: 'pointer' }}><b>{t('Mon compte : nom et mot de passe')}</b></summary>
              <OwnerName />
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
          <SessionLog on={!!status?.sessionLog} onChange={sessionLog => setStatus(s => ({ ...s, sessionLog }))} />
          <div className="savebar row">
            <button onClick={saveConfig}>{t('💾 Enregistrer')}</button>
            <button className="ghost" onClick={() => { loadHealth(true); rgRef.current?.test(); }} title={t('Vérifie les réglages déjà enregistrés')}>{t('🔌 Tester les connexions')}</button>
            <span className="small">{t('Conservé après redémarrage.')}</span>
          </div>
        </div>
      )}

      <div style={{ display: view === 'settings' ? 'none' : 'block' }}>
      <div className="tabs">
        <button className={'tab' + (view === 'search' ? ' on' : '')} onClick={() => openTab('search')}><IconLabel text={t('🔎 Recherche')} />{news.length > 0 && <span className="badgen">{news.length}</span>}</button>
        <button className={'tab' + (view === 'cal' ? ' on' : '')} onClick={() => openTab('cal')}><IconLabel text={t('📅 Calendrier')} /></button>
        {!isGuest && <button className={'tab' + (view === 'req' ? ' on' : '')} onClick={() => openTab('req')}><IconLabel text={t('🙋 Demandes')} />{pendingReqs.length > 0 && <span className="badgen">{pendingReqs.length}</span>}</button>}
        {!isGuest && <button className={'tab' + (view === 'hist' ? ' on' : '')} onClick={() => openTab('hist')}><IconLabel text={t('🕘 Historique')} /></button>}
        {!isGuest && hasRg && <button className={'tab' + (view === 'rg' ? ' on' : '')} onClick={() => openTab('rg')}><IconLabel text={t('🗂️ Rangement')} />{rgTodo > 0 && <span className="badgen">{rgTodo}</span>}</button>}
      </div>

      {view === 'cal' && <Calendar memo={calMemo.current} onReady={settle} onOpen={openFromCalendar} listed={isGuest ? (linked ? false : listedKeys) : null} onList={toggleMyList} />}
      {view === 'req' && !isGuest && <Requests items={reqs} site={site} hasServer={!!status?.server} onOpen={openFromCalendar} onStatus={setReqStatus} onRemove={removeReq} />}
      {view === 'hist' && !isGuest && <History />}
      {view === 'rg' && !isGuest && <iframe className="rgframe" title={t('🗂️ Rangement')} src="/rangement/?embed=1" />}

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
                  onMouseDown={e => { e.preventDefault(); if (e.button === 0) openFromSuggestion(sg); }} onMouseEnter={() => { byKeys.current = false; setSugIdx(i); }}>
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

      {!isGuest && pendingReqs.length > 0 && !results && !selected && !person && (
        <div className="alerts">
          <div className="card arow">
            <div role="button" tabIndex={0} className="amain" onClick={() => openTab('req')} onKeyDown={e => { if (e.key === 'Enter') openTab('req'); }}>
              <div className="atxt">
                <div><b>{t(pendingReqs.length > 1 ? '🙋 {n} demandes en attente' : '🙋 {n} demande en attente', { n: pendingReqs.length })}</b></div>
                <div className="small">{[...new Set(pendingReqs.flatMap(r => r.by.map(b => b.name)))].join(', ')} · {pendingReqs.slice(0, 3).map(r => r.title).join(', ')}{pendingReqs.length > 3 ? '…' : ''}</div>
              </div>
            </div>
            <button onClick={() => openTab('req')}>{t('Voir')}</button>
          </div>
        </div>
      )}

      {news.length > 0 && !results && !selected && !person && <RequestNews items={news} onOpen={openFromCalendar} onSeen={seenNews} />}
      {isGuest && account.available && !results && !selected && !person && <PlexAccount account={account} onLink={linkPlex} onUnlink={unlinkPlex} />}
      {isGuest && !results && !selected && !person && <Notifications guest />}
      {isGuest && shownList.length > 0 && !results && !selected && !person && <MyList items={shownList} onOpen={openFromCalendar} onRemove={toggleMyList} mine={mine} onAsk={canGet ? null : askNow} />}
      {isGuest && mine.length > 0 && !results && !selected && !person && <MyRequests items={mine} onOpen={openFromCalendar} />}

      {alerts.length > 0 && !results && !selected && !person && (
        <Alerts items={alerts} onOpen={openFromCalendar} onDismiss={dismissAlert} onDismissAll={dismissAllAlerts} onGet={getAlert} busy={getting} />
      )}

      {newSeasons && !results && !selected && !person && (
        <NewSeasons data={newSeasons} site={site} canSearch={!noIndexer} onData={setNewSeasons} onOpen={openFromCalendar} onDone={sayDone} onFollowed={loadFollowed} />
      )}

      {msg && <div className={'banner ' + msg.type}>{msg.text}</div>}

      {person && (
        <PersonView person={person} presence={personPlex} PlexLink={PlexLink} onOpen={openFromPerson} onBack={() => goBack(() => setPerson(null))} />
      )}

      <div style={{ display: person ? 'none' : 'block' }}>
      {people.first && people.items.length > 0 && !selected && <PeopleRow items={people.items} onOpen={id => { setFromPerson(null); openPerson(id); }} />}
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
                {isGuest && !linked && (
                  <button className={'listbtn' + (inMyList(it) ? ' on' : '')} title={inMyList(it) ? t('Retirer de ma liste') : ''}
                    onClick={e => { e.stopPropagation(); toggleMyList(it); }} onKeyDown={e => e.stopPropagation()}>
                    {inMyList(it) ? t('★ Dans ma liste') : t('☆ Ma liste')}
                  </button>
                )}
              </div>
            ))}
          </div>
        </>
      )}
      {!people.first && people.items.length > 0 && !selected && <PeopleRow items={people.items} onOpen={id => { setFromPerson(null); openPerson(id); }} />}

      {selected && (
        <div className="card sel">
          {selected.poster && <img src={selected.poster} alt="" />}
          <div style={{ flex: 1 }}>
            <div><b>{selected.title}</b> <span className="small">({selected.year}) — {kindName(selected.type)}</span></div>
            <div className="small" style={{ marginTop: 6 }}>{selected.overview.slice(0, 220)}{selected.overview.length > 220 ? '…' : ''}</div>
          </div>
          <div className="selacts">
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
            {!isGuest && canGet && followed && (
              <button className={followed.includes(selected.type + selected.id) ? 'followed' : 'follow'} onClick={() => toggleFollow(selected)}
                title={t('Télécharger automatiquement dès que c\'est sur {site}', { site })}>
                {followed.includes(selected.type + selected.id) ? t('✓ Suivi') : t('＋ Suivre')}
              </button>
            )}
            {followErr && <span className="small graberr">{followErr}</span>}
            {askers.length > 0 && <span className="small">{t('🙋 Demandé par {names}', { names: askers.join(', ') })}</span>}
            {canAsk && (askedFor(selected)
              ? <span className="small">{t('⏳ Demande envoyée')}</span>
              : <button onClick={() => askNow(selected)}>{t('🙋 Faire une demande')}</button>)}
            {isGuest && account.available && !linked && (
              <>
                <button className="ghost" onClick={linkPlex}>{t('Relier mon compte Plex')}</button>
                {account.url && <a className="small" href={account.url} target="_blank" rel="noreferrer">{t('Ouvrir la page Plex ↗')}</a>}
                {account.error && <span className="small graberr">{account.error}</span>}
              </>
            )}
            {isGuest && !linked && (
              <button className={inMyList(selected) ? 'ghost' : ''} onClick={() => toggleMyList(selected)}
                title={inMyList(selected) ? t('Retirer de ma liste') : ''}>
                {inMyList(selected) ? t('★ Dans ma liste') : t('☆ Ajouter à ma liste')}
              </button>
            )}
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

      {selected && noIndexer && <div className="banner warn">{t('Pour voir les versions à télécharger, ajoutez un indexeur dans ⚙️ Réglages. Le reste marche sans.')} <Help to="indexer" /></div>}
      {selected?.type === 'tv' && overview === 'loading' && <Loader rows={3} text={canGet && !noIndexer ? t('Analyse des saisons sur {site} et {srv}…', { site }) : t('Analyse des saisons sur {srv}…')} />}

      {selected?.type === 'tv' && overview && overview !== 'loading' && !season && (
        <Seasons key={'saisons' + selected.id} seasons={overview.seasons} sent={sent} busy={bulk !== null} grabAll={grabAll} onOpen={openSeason} readOnly={!canGet || noIndexer} />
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

      {canAsk && <RequestBox key={'demande' + selected.id} item={selected} mine={mine} onSend={sendRequest}
        missing={selected.type === 'tv' ? overview.seasons.filter(s => s.status !== 'upcoming' && !s.plexComplete).map(s => s.number) : []} />}

      {plex && plex.versions && plex.versions.map((v, i) => (
        <div key={i} className="card owned">
          <b>{t('Votre version sur {srv}')}</b>{v.episodes ? <span className="small"> — {t('{n} épisode(s)', { n: v.episodes })}</span> : null}
          <div className="meta">
            <span className="badge">{v.quality}</span>
            <span className={'badge ' + v.codec.toLowerCase()}>{v.codec}</span>
            {v.hdr && <span className="badge">HDR</span>}
            <span className="badge">{t('{size} Go', { size: v.sizeGB })}</span>
            {v.audio.length > 0 && <span className="badge">{t('Audio : {list}', { list: v.audio.join(', ') })}</span>}
          </div>
        </div>
      ))}
      {/* D'abord ce qu'on possède déjà, puis les versions de l'indexeur : sans ça, l'écran a l'air fini alors qu'il cherche encore. */}
      {loading && selected && (selected.type === 'movie' || season) && (
        <Loader rows={canGet ? 3 : 0} text={plex ? t('Recherche des versions sur {site}…', { site }) : t('Vérification sur {srv}…')} />
      )}
      {mySwaps.map(o => (
        <div key={o.id} className="banner warn swap">
          <div>
            <b>{o.motif ? t('⚠️ Remplacement à finir vous-même') : t('🔁 Remplacement en cours')}</b>
            <div className="small name">{o.noms[0]}</div>
            <div className="small">{o.motif
              ? t('{why}. Votre version actuelle n\'a pas été touchée : décidez dans le Rangement.', { why: o.motif.charAt(0).toUpperCase() + o.motif.slice(1) })
              : t('Votre version actuelle est échangée dès que celle-ci est arrivée. Vous serez prévenu.')}</div>
          </div>
          <div className="row">
            {o.motif && <button onClick={() => openTab('rg')}>{t('Ouvrir le Rangement')}</button>}
            <button className="ghost" onClick={() => dropSwap(o)}>{o.motif ? t('OK, vu') : t('Annuler')}</button>
          </div>
        </div>
      ))}
      {!isGuest && hasRg && !canSwap && plex && (plex.available || summary?.all) && releases.length > 0 && (
        <div className="small" style={{ margin: '6px 2px' }}>{t('Pour remplacer : récupérez une version, puis choisissez « Remplacer » dans le Rangement. L\'ancienne est gardée 7 jours dans la corbeille.')}</div>
      )}

      {!isGuest && canGet && season && plex && !plex.available && !loading && plex.versions && plex.versions.length > 0 && !summary?.all && (
        <button className="ghost" style={{ marginTop: 8 }} onClick={() => findReleases(selected, season, episode, true)}>{t('Voir aussi les épisodes déjà présents (pour remplacer)')}</button>
      )}

      {summary && summary.onPlex && summary.onPlex.length > 0 && !summary.all && releases.length > 0 && (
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

      {releases.length > (bundle || plex?.available ? 0 : 1) && (
        <>
          <h2>{bundle ? t('Épisodes à l\'unité') : plex?.available ? t('Autres versions sur {site}', { site }) : t('Autres versions')}</h2>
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
                  {compare(r, plex?.versions, summary?.aired).map(c => <span key={c} className="badge cmp">{c}</span>)}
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
        {status?.version && (
          <div className="appversion">
            kesal-findarr <a href={`https://github.com/keketrial/kesal-findarr/releases/tag/v${status.version}`} target="_blank" rel="noreferrer">v{status.version}</a>
          </div>
        )}
      </footer>
    </div>
    </SiteContext.Provider>
  );
}

export default App;
