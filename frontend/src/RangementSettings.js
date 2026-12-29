import React, { useState, useEffect, useImperativeHandle, forwardRef, useCallback, useRef } from 'react';
import axios from 'axios';
import { t } from './i18n';

// Réglages du Rangement, dans la page ⚙️ Réglages comme tout le reste (mêmes champs, même bouton Enregistrer).
// Ils suivent le trajet d'un fichier : dossier d'arrivée (celui du client de téléchargement) → dossier de destination (la bibliothèque).

const catName = c => ({ film: t('Film'), serie: t('Série'), dessin_anime: t('Dessin animé'), telerealite: t('Télé / téléréalité'), documentaire: t('Documentaire'), spectacle: t('Spectacle') }[c] || c);
const CATS = ['film', 'serie', 'dessin_anime', 'telerealite', 'documentaire', 'spectacle'];
const CLIENTS = { qbittorrent: 'qBittorrent', transmission: 'Transmission', deluge: 'Deluge' };
const NEW_INPUT = { path: '', mode: 'auto', action: 'copy', settle_minutes: 30, masquer_ranges: true };
const NAMING_PARTS = ['vf', 'source', 'vc', 'audio', 'hdr', 'lang', 'group'];
// Chemins : « /medias/films » ou, sous Windows, « D:\Medias\Films » et « \\nas\films » (mêmes règles que server/src/paths.rs).
const isWin = p => /^([A-Za-z]:|\\\\)/.test(p);
const clean = p => { const s = String(p || '').trim(); return s.length <= 1 || /^[A-Za-z]:[\\/]?$/.test(s) ? s : s.replace(isWin(s) ? /[\\/]+$/ : /\/+$/, '').replace(/^([A-Za-z]:)$/, '$1\\') || '/'; };
const isAbs = p => p.startsWith('/') || /^([A-Za-z]:([\\/]|$)|\\\\)/.test(p);
const join = (dir, d) => (!dir ? d : /[\\/]$/.test(dir) ? dir + d : dir + (isWin(dir) ? '\\' : '/') + d);
const errText = e => (typeof e.response?.data === 'string' && e.response.data) || e.response?.data?.error || e.message;

// Catégorie probable d'une bibliothèque Plex / Jellyfin, d'après son genre et son nom.
export function guessCategory(lib) {
  const n = (lib.titre || '').toLowerCase();
  if (/anim|dessin|cartoon|kids|enfant|jeunesse|infantil/.test(n)) return 'dessin_anime';
  if (/docu/.test(n)) return 'documentaire';
  if (/spectacle|concert|humour|stand|th[eé][aâ]tre|espect/.test(n)) return 'spectacle';
  // « TV Shows » (nom par défaut de Plex en anglais), « Séries télé », « Series de televisión » sont des séries, pas de la téléréalité
  if (/r[eé]alit|reality|[eé]mission/.test(n) && lib.type !== 'movie') return 'telerealite';
  if (lib.type === 'movie') return 'film';
  if (lib.type === 'show') return 'serie';
  return null;
}

// Fenêtre « Parcourir » : les dossiers tels que cette appli les voit.
function FolderPicker({ start, title, onPick, onClose }) {
  const [cur, setCur] = useState(null);
  const [typed, setTyped] = useState(start || '');
  const go = useCallback(async p => {
    try { const { data } = await axios.get('/api/rangement/fs', { params: { path: p } }); setCur(data); setTyped(data.path); } catch (e) { setCur(c => ({ ...(c || { dirs: [], path: '' }), error: true })); }
  }, []);
  useEffect(() => { go(start || ''); }, [go, start]);
  useEffect(() => {
    const onKey = e => { if (e.key === 'Escape') onClose(); };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);
  return (
    <div className="modal-bg" onClick={onClose}>
      <div className="modal card picker" role="dialog" aria-modal="true" aria-label={title} onClick={e => e.stopPropagation()}>
        <div className="ghead" style={{ justifyContent: 'space-between' }}><h3>{title}</h3><button type="button" className="ghost" aria-label={t('Fermer')} onClick={onClose}>✕</button></div>
        <div className="small">{t('Les dossiers tels que cette appli les voit (sous Docker : les volumes montés dans son conteneur).')}</div>
        <div className="row" style={{ marginTop: 10 }}>
          <input value={typed} spellCheck="false" onChange={e => setTyped(e.target.value)} onKeyDown={e => { if (e.key === 'Enter') go(typed); }} style={{ flex: 1, minWidth: 0 }} />
          <button type="button" className="ghost" onClick={() => go(typed)}>{t('Aller')}</button>
        </div>
        <ul className="folders">
          {typeof cur?.parent === 'string' && <li><button type="button" onClick={() => go(cur.parent)}>⬆️ ..</button></li>}
          {(cur?.dirs || []).map(d => <li key={d}><button type="button" onClick={() => go(join(clean(cur.path), d))}>📁 {d}</button></li>)}
          {cur && !cur.dirs.length && <li className="small" style={{ padding: 8 }}>{t('Aucun sous-dossier ici.')}</li>}
        </ul>
        <div className="row" style={{ justifyContent: 'space-between', flexWrap: 'wrap' }}>
          <span className="small">{cur ? (cur.error ? t('Dossier illisible') : t('{d} dossier(s), {v} vidéo(s) ici', { d: cur.dirs.length, v: cur.videos })) : ''}</span>
          <button type="button" disabled={!cur?.path} onClick={() => { onPick(clean(cur.path)); onClose(); }}>{t('Choisir ce dossier')}</button>
        </div>
      </div>
    </div>
  );
}

// Un champ « dossier » : saisie, bouton Parcourir, et vérification que le dossier existe bien dans cette appli.
function FolderField({ value, onChange, title, placeholder, showOk, extra, id }) {
  const [state, setState] = useState(null); // null | { ok, dirs, videos }
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const p = clean(value);
    if (!p || !isAbs(p)) { setState(p ? { ok: false } : null); return undefined; }
    let alive = true;
    const timer = setTimeout(async () => {
      try { const { data } = await axios.get('/api/rangement/fs', { params: { path: p } }); if (alive) setState({ ok: clean(data.path) === p, dirs: data.dirs.length, videos: data.videos }); }
      catch (e) { if (alive) setState(null); }
    }, 350);
    return () => { alive = false; clearTimeout(timer); };
  }, [value]);
  return (
    <div className="folderfield">
      <div className="row">
        <input id={id} value={value} spellCheck="false" placeholder={placeholder} onChange={e => onChange(e.target.value)} autoComplete="off" style={{ flex: 1, minWidth: 0 }} />
        <button type="button" className="ghost duo" title={t('Parcourir…')} aria-label={t('Parcourir…')} onClick={() => setOpen(true)}><span className="lbl">{t('Parcourir…')}</span><span className="ico" aria-hidden="true">📁</span></button>
        {extra}
      </div>
      {state && !state.ok && <div className="small pathbad">{t('⚠️ Dossier introuvable dans cette appli. Sous Docker, il doit être monté en volume dans son conteneur : choisissez-le avec « Parcourir… ».')}</div>}
      {state && state.ok && showOk && <div className="small pathok">{t('✅ Dossier trouvé ({d} dossier(s), {v} vidéo(s)).', { d: state.dirs, v: state.videos })}</div>}
      {open && <FolderPicker start={state && state.ok ? clean(value) : ''} title={title} onPick={onChange} onClose={() => setOpen(false)} />}
    </div>
  );
}

// Réglages propres à un dossier d'arrivée (repliés : les valeurs par défaut conviennent à la plupart des installations).
function InputOptions({ inp, set, linked, client, id }) {
  const sum = [inp.mode === 'auto' ? t('catégorie automatique') : catName(inp.mode), linked ? null : t('attendre {n} min', { n: inp.settle_minutes })].filter(Boolean).join(' · ');
  return (<>
    {/* Le choix que tout le monde veut voir : pas dans les options repliées. */}
    <div className="afterfile">
      <label htmlFor={'act-' + id}>{t('Une fois rangé')}</label>
      <select id={'act-' + id} value={inp.action} onChange={e => set({ action: e.target.value })}>
        <option value="copy">{t('Copier (l\'original reste)')}</option>
        <option value="move">{t('Déplacer')}</option>
      </select>
      <span className="small">{inp.action === 'move' ? t('L\'original est supprimé de ce dossier une fois la copie vérifiée : le partage du torrent s\'arrête.') : t('L\'original reste dans ce dossier : le partage du torrent continue.')}</span>
    </div>
    <details className="sub">
      <summary>{t('Options de ce dossier')} <span className="small">— {sum}</span></summary>
      <div className="grid">
        <div>
          <label>{t('Catégorie')}</label>
          <select value={inp.mode} onChange={e => set({ mode: e.target.value })}>
            <option value="auto">{t('Automatique (d\'après TMDB)')}</option>
            {CATS.map(c => <option key={c} value={c}>{t('Tout va dans : {cat}', { cat: catName(c) })}</option>)}
          </select>
        </div>
        <div>
          <label>{t('Attendre avant de ranger (min)')}</label>
          <input type="number" min="0" value={inp.settle_minutes} onChange={e => set({ settle_minutes: Math.max(0, parseInt(e.target.value, 10) || 0) })} />
        </div>
        <label className="check">
          <input type="checkbox" checked={inp.masquer_ranges !== false} onChange={e => set({ masquer_ranges: e.target.checked })} />
          <span>{t('Ne plus afficher ce qui est déjà rangé')}
            <span className="small" style={{ display: 'block' }}>{t('Avec « Copier », l\'original reste dans ce dossier : il n\'est plus proposé à chaque analyse (il reste visible dans l\'Historique).')}</span>
          </span>
        </label>
      </div>
      <div className="small" style={{ marginTop: 8 }}>{t('Copier laisse l\'original dans ce dossier (le partage continue) ; sur un même disque, la copie est instantanée et ne prend pas de place en plus.')}{linked ? ' ' + t('{client} dit lui-même quand un téléchargement est terminé : le délai d\'attente ne sert que s\'il ne répond pas.', { client }) : ''}</div>
    </details>
  </>);
}

const RangementSettings = forwardRef(function RangementSettings({ clientKind, dlPaths, onDlPaths, srv, onOpenTab }, ref) {
  const [s, setS] = useState(null);         // réglages en cours de modification
  const [meta, setMeta] = useState(null);   // ce que le serveur sait : dossier du client, mode
  const [err, setErr] = useState(null);
  const [libs, setLibs] = useState(null);   // bibliothèques Plex / Jellyfin (propositions de destination)
  const [preview, setPreview] = useState(null);
  const [ha, setHa] = useState(null);       // résultat du test Home Assistant
  const [haToken, setHaToken] = useState('');
  const touched = useRef(false);            // le chemin du dossier lié au client a été modifié ici
  const [opened, setOpened] = useState(false); // jamais réglé : le bloc reste replié tant qu'on ne demande pas à le régler

  const load = useCallback(async () => {
    try {
      const { data } = await axios.get('/api/rangement/settings');
      touched.current = false;
      setMeta({ clientDir: data.download_client_dir || '', local: data.download_local || '', client: data.download_client || 'qbittorrent', essai: data.essai, auto: data.auto_range, haSet: !!data.secrets?.ha?.ok });
      setS({ inputs: data.inputs.map(i => ({ ...NEW_INPUT, ...i })), destinations: { ...data.destinations }, film_libraries: [...data.film_libraries], rules: data.rules.map(r => ({ ...r })), naming: { ...data.naming }, copy_method: data.copy_method, scan_interval_min: data.scan_interval_min, ha_url: data.ha_url || '', ha_service: data.ha_service || '' });
      setErr(null);
    } catch (e) { setErr(errText(e)); }
    axios.get('/api/rangement/media-libraries').then(r => setLibs(r.data)).catch(() => setLibs(null));
  }, []);
  useEffect(() => { load(); }, [load]);

  const upd = patch => { setS(x => ({ ...x, ...(typeof patch === 'function' ? patch(x) : patch) })); };
  const setInput = (n, patch) => upd(x => ({ inputs: x.inputs.map((i, k) => (k === n ? { ...i, ...patch } : i)) }));

  // Aperçu des noms : recalculé à chaque changement de format.
  const naming = s?.naming;
  useEffect(() => {
    if (!naming) return undefined;
    let alive = true;
    const id = setTimeout(() => axios.post('/api/rangement/naming/preview', { naming }).then(r => { if (alive) setPreview(r.data); }).catch(() => {}), 200);
    return () => { alive = false; clearTimeout(id); };
  }, [naming]);

  useImperativeHandle(ref, () => ({
    // Appelé par le bouton Enregistrer de la page, APRÈS l'enregistrement des réglages de l'appli (le dossier du client peut avoir changé).
    save: async () => {
      if (!s) return { ok: true };
      const body = {
        ...s, language: '',
        // dossier lié au client non modifié ici : on laisse le serveur le faire suivre le dossier de téléchargement
        inputs: s.inputs.map(i => (i.suit_client && !touched.current ? { ...i, path: '' } : { ...i, path: clean(i.path) })).filter(i => i.path || i.suit_client),
        destinations: Object.fromEntries(Object.entries(s.destinations).map(([k, v]) => [k, clean(v)]).filter(([, v]) => v)),
        film_libraries: s.film_libraries.map(clean).filter(Boolean),
        rules: s.rules.filter(r => r.title.trim()).map(r => ({ title: r.title.trim(), category: r.category })),
        ha_token: haToken
      };
      try {
        const { data } = await axios.post('/api/rangement/settings', body);
        setHaToken('');
        await load();
        return { ok: true, cleared: data.jetons_effaces || [] };
      } catch (e) { return { ok: false, error: errText(e) }; }
    },
    isEmpty: () => !s || (s.inputs.length === 0 && Object.keys(s.destinations).length === 0),
    open: () => setOpened(true),
    // Test des connexions de la page : Home Assistant en fait partie quand il est renseigné.
    test: async () => {
      if (!s || !s.ha_url) { setHa(null); return; }
      try { const { data } = await axios.post('/api/rangement/services/test'); setHa(data.ha && data.ha.ok !== null ? { ok: data.ha.ok, msg: data.ha.message } : null); } catch (e) { setHa(null); }
    }
  }), [s, haToken, load]);

  if (err) return <div className="banner err">{t('Réglages du Rangement illisibles : {msg}', { msg: err })}</div>;
  if (!s || !meta) return <div className="small" style={{ marginTop: 10 }}>{t('Chargement…')}</div>;

  const client = CLIENTS[meta.client] || 'qBittorrent';
  const isFolderClient = (clientKind || meta.client) === 'folder';
  const linkedIdx = s.inputs.findIndex(i => i.suit_client);
  const others = s.inputs.map((i, n) => [i, n]).filter(([i]) => !i.suit_client);
  const mode = meta.essai ? t('🛡️ Simulation') : meta.auto ? t('⚡ Auto') : t('✋ Manuel');
  const destUsed = Object.values(s.destinations).map(clean);
  const proposals = (libs?.bibliotheques || []).flatMap(l => l.dossiers.map(d => ({ ...d, titre: l.titre, cat: guessCategory(l) })));
  const usable = proposals.filter(p => p.ici && p.cat);
  const unseen = proposals.filter(p => !p.ici);
  const nm = s.naming;
  const setNaming = patch => upd(x => ({ naming: { ...x.naming, ...patch } }));
  // cases à cocher ⇄ formats (les formats restent modifiables à la main dans « Formats avancés »)
  const has = k => (nm.movie + ' ' + nm.episode).includes('{' + k + '}');
  const parts = { y: has('y') || has('ny'), t: nm.episode.includes('{t}'), folder: nm.movie.includes('/'), season: (nm.season_folder || '').trim() !== '', ...Object.fromEntries(NAMING_PARTS.map(k => [k, has(k)])) };
  const build = p => {
    const tech = NAMING_PARTS.filter(k => p[k]).map(k => '{' + k + '}').join(' ');
    const base = p.y ? '{n} ({y})' : '{n}';
    const film = base + (tech ? ' - ' + tech : '');
    setNaming({ movie: p.folder ? base + '/' + film : film, episode: '{n} - {s00e00}' + (p.t ? ' - {t}' : '') + (tech ? ' - ' + tech : ''), season_folder: p.season ? 'auto' : '', series_folder: base });
  };
  const PARTS = [['y', t('Année')], ['vf', t('Résolution (1080p)')], ['source', t('Source (WEB, BluRay)')], ['vc', t('Codec vidéo (H.265)')], ['audio', t('Audio (EAC3, DTS)')], ['hdr', 'HDR'], ['lang', t('Langue')], ['group', t('Groupe')], ['t', t('Titre de l\'épisode')], ['folder', t('Un dossier par film')], ['season', t('Dossiers de saison')]];
  const PRESETS = [['keep', t('Garder les noms d\'origine (par défaut)')], ['simple', t('Simple : Titre (année) · Série - S01E01 - Titre de l\'épisode')], ['plex', t('Style Plex : un dossier par film, dossiers de saison')], ['custom', t('Je choisis ce qui apparaît dans le nom (année, résolution, codec…)')]];
  const advCount = s.rules.length + s.film_libraries.length + (s.copy_method !== 'auto' ? 1 : 0) + ((dlPaths || '').trim() ? 1 : 0);

  if (!opened && s.inputs.length === 0 && Object.values(s.destinations).filter(Boolean).length === 0) {
    return (
      <div className="rg">
        <div className="card sub propose">
          <span>{meta.clientDir && !isFolderClient
            ? t('Pas encore réglé. {client} enregistre dans {dir} : il reste à dire où ranger.', { client, dir: meta.clientDir })
            : t('Pas encore réglé. Renseignez d\'abord le client de téléchargement ci-dessus et enregistrez : son dossier sera proposé ici.')}</span>
          <button type="button" className={meta.clientDir ? '' : 'ghost'} onClick={() => setOpened(true)}>{t('Régler le Rangement')}</button>
        </div>
      </div>
    );
  }

  return (
    <div className="rg">
      <div className="rgmode">
        <span>{t('Mode actuel :')} <b>{mode}</b></span>
        <span className="small">{meta.essai ? t('rien n\'est copié ni déplacé tant que vous ne changez pas de mode, en haut de l\'onglet Rangement.') : t('se change en haut de l\'onglet Rangement.')}</span>
        {onOpenTab && <button type="button" className="ghost" onClick={onOpenTab}>{t('Ouvrir le Rangement')}</button>}
      </div>

      <h4 className="rgstep"><span>1</span>{t('Dossiers d\'arrivée : ce que l\'appli surveille')}</h4>
      {linkedIdx >= 0 && meta.clientDir && (
        <div className="card sub">
          <div className="ghead"><b>{t('📥 Téléchargements de {client}', { client })}</b>
            <button type="button" className="ghost mini" onClick={() => upd(x => ({ inputs: x.inputs.filter(i => !i.suit_client) }))}>{t('Ne plus surveiller')}</button></div>
          <div className="small">{t('{client} enregistre dans {dir} (son réglage, à l\'étape « Client de téléchargement »). Indiquez où se trouve ce même dossier dans cette appli : c\'est le même chemin, sauf si {client} ou cette appli tourne dans Docker avec un autre montage.', { client, dir: meta.clientDir })}</div>
          <label htmlFor="rg-linked" style={{ marginTop: 10 }}>{t('Ce dossier, vu par cette appli')}</label>
          <FolderField id="rg-linked" value={s.inputs[linkedIdx].path} showOk title={t('Téléchargements de {client}', { client })} onChange={v => { touched.current = true; setInput(linkedIdx, { path: v }); }} />
          <InputOptions inp={s.inputs[linkedIdx]} set={p => setInput(linkedIdx, p)} linked client={client} id="client" />
        </div>
      )}
      {linkedIdx < 0 && meta.clientDir && !isFolderClient && (
        <div className="card sub propose">
          <span>{t('📥 {client} enregistre ses téléchargements dans {dir}.', { client, dir: meta.clientDir })}</span>
          <button type="button" onClick={() => { touched.current = true; upd(x => ({ inputs: [{ ...NEW_INPUT, path: meta.local || meta.clientDir, suit_client: true }, ...x.inputs] })); }}>{t('Surveiller ce dossier')}</button>
        </div>
      )}
      {!meta.clientDir && !isFolderClient && <div className="small">{t('Le dossier de téléchargement de votre client sera proposé ici dès que sa connexion fonctionne (étape « Client de téléchargement », puis Enregistrer).')}</div>}
      {isFolderClient && <div className="small">{t('Avec « Dossier surveillé », ajoutez ici le dossier où votre client range les téléchargements terminés.')}</div>}
      {others.map(([inp, n]) => (
        <div key={n} className="card sub">
          <label>{t('Dossier à surveiller')}</label>
          <FolderField value={inp.path} title={t('Dossier à surveiller')} placeholder="/downloads" onChange={v => setInput(n, { path: v })}
            extra={<button type="button" className="ghost duo" title={t('Retirer')} aria-label={t('Retirer')} onClick={() => upd(x => ({ inputs: x.inputs.filter((_, k) => k !== n) }))}><span className="lbl">{t('Retirer')}</span><span className="ico" aria-hidden="true">✕</span></button>} />
          <InputOptions inp={inp} set={p => setInput(n, p)} client={client} id={n} />
        </div>
      ))}
      <button type="button" className="ghost mini" style={{ marginTop: 10 }} onClick={() => upd(x => ({ inputs: [...x.inputs, { ...NEW_INPUT }] }))}>{meta.clientDir && !isFolderClient ? t('+ Ajouter un autre dossier (Resilio, copie à la main…)') : t('+ Ajouter un dossier')}</button>

      <h4 className="rgstep"><span>2</span>{t('Dossiers de destination : où ranger')}</h4>
      <div className="small">{t('Un dossier par catégorie, en général ceux de vos bibliothèques {srv}. Laissez vide ce que vous n\'utilisez pas : au minimum Film et Série.', { srv })}</div>
      {usable.length > 0 && (
        <div className="libs">
          <span className="small">{t('Bibliothèques de {server} :', { server: libs.serveur })}</span>
          {usable.map(p => {
            const done = destUsed.includes(clean(p.chemin));
            return <button key={p.titre + p.chemin} type="button" className="ghost mini" disabled={done} title={p.chemin} onClick={() => upd(x => ({ destinations: { ...x.destinations, [p.cat]: p.chemin } }))}>
              {done ? '✓ ' : '＋ '}{t('{lib} → {cat}', { lib: p.titre, cat: catName(p.cat) })}</button>;
          })}
        </div>
      )}
      {unseen.length > 0 && (
        <div className="small" style={{ marginTop: 8 }}>{t('{server} range ses bibliothèques dans des dossiers que cette appli ne voit pas à la même adresse ({list}) : choisissez les dossiers correspondants avec « Parcourir… ».', { server: libs.serveur, list: unseen.slice(0, 4).map(p => p.titre + ' : ' + p.chemin).join(' ; ') })}</div>
      )}
      <div className="dests">
        {CATS.map(c => (
          <div key={c} className="dest">
            <label htmlFor={'rg-dest-' + c}>{catName(c)}</label>
            <FolderField id={'rg-dest-' + c} value={s.destinations[c] || ''} title={catName(c)} placeholder={t('(non utilisé)')} onChange={v => upd(x => ({ destinations: { ...x.destinations, [c]: v } }))} />
          </div>
        ))}
      </div>

      <details className="sub block" open={nm.preset !== 'keep' ? true : undefined}>
        <summary><b>{t('Noms des fichiers rangés')}</b> <span className="small">— {(PRESETS.find(p => p[0] === nm.preset) || PRESETS[0])[1]}</span></summary>
        <div className="grid">
          <div style={{ gridColumn: '1 / -1' }}>
            <label htmlFor="rg-preset">{t('Que mettre dans le nom des fichiers rangés ?')}</label>
            <select id="rg-preset" value={nm.preset} onChange={e => setNaming({ preset: e.target.value })}>{PRESETS.map(([k, n]) => <option key={k} value={k}>{n}</option>)}</select>
          </div>
        </div>
        {nm.preset === 'custom' && <>
          <div className="checks">
            {PARTS.map(([k, n]) => <label key={k} className="check"><input type="checkbox" checked={!!parts[k]} onChange={e => build({ ...parts, [k]: e.target.checked })} /><span>{n}</span></label>)}
          </div>
          <div className="small">{t('Ce qui n\'est pas trouvé dans le nom d\'origine est simplement omis.')}</div>
          <details className="sub">
            <summary>{t('Formats avancés')}</summary>
            <div className="grid">
              <div><label>{t('Film')}</label><input className="mono" value={nm.movie} spellCheck="false" onChange={e => setNaming({ movie: e.target.value })} /></div>
              <div><label>{t('Épisode')}</label><input className="mono" value={nm.episode} spellCheck="false" onChange={e => setNaming({ episode: e.target.value })} /></div>
              <div><label>{t('Dossier de saison (« auto » = style déjà présent ; vide = aucun)')}</label><input className="mono" value={nm.season_folder} spellCheck="false" onChange={e => setNaming({ season_folder: e.target.value })} /></div>
              <div><label>{t('Nouveau dossier de série')}</label><input className="mono" value={nm.series_folder} spellCheck="false" onChange={e => setNaming({ series_folder: e.target.value })} /></div>
            </div>
            <div className="small">{t('Variables : {n} titre, {y} année, {ny} titre (année), {s00e00} S01E01, {sxe} 1x01, {t} titre de l\'épisode, {vf} 1080p, {source}, {vc} codec vidéo, {audio}, {hdr}, {lang}, {group}. Un « / » crée un dossier.')}</div>
          </details>
        </>}
        {preview && (
          <div className="card sub mono preview">
            {preview.garde ? <span className="small">{t('Les fichiers gardent leur nom d\'origine.')}</span>
              : preview.ok ? <><div>🎬 {preview.film}</div><div>📺 {preview.serie}</div></>
                : <span className="pathbad">⚠️ {preview.erreur}</span>}
          </div>
        )}
      </details>

      <details className="sub block">
        <summary><b>{t('Options avancées')}</b> <span className="small">— {advCount ? t('{n} réglage(s) personnalisé(s)', { n: advCount }) : t('règles, doublons, méthode de copie')}</span></summary>
        <div className="grid">
          <div>
            <label htmlFor="rg-method">{t('Méthode de copie')}</label>
            <select id="rg-method" value={s.copy_method} onChange={e => upd({ copy_method: e.target.value })}>
              <option value="auto">{t('Automatique (reflink, puis lien physique, puis copie)')}</option>
              <option value="reflink">{t('Reflink seulement')}</option>
              <option value="hardlink">{t('Lien physique seulement')}</option>
              <option value="copy">{t('Copie normale seulement')}</option>
            </select>
          </div>
          <div>
            <label htmlFor="rg-interval">{t('Analyse automatique toutes les (minutes ; 0 = à la demande)')}</label>
            <input id="rg-interval" type="number" min="0" value={s.scan_interval_min} onChange={e => upd({ scan_interval_min: Math.max(0, parseInt(e.target.value, 10) || 0) })} />
          </div>
        </div>
        <div className="small">{t('Reflink et lien physique sont instantanés et ne prennent pas de place en plus, si le dossier d\'arrivée et la destination sont sur le même disque.')}</div>

        <h5>{t('Règles personnelles')}</h5>
        <div className="small">{t('Forcer la catégorie d\'un titre, par exemple « Pékin Express » → Télé / téléréalité. Une règle l\'emporte sur TMDB.')}</div>
        {s.rules.map((r, n) => (
          <div key={n} className="row rule">
            <input value={r.title} placeholder={t('Titre (ex. Pékin Express)')} onChange={e => upd(x => ({ rules: x.rules.map((y, k) => (k === n ? { ...y, title: e.target.value } : y)) }))} style={{ flex: 2, minWidth: 0 }} />
            <select value={r.category} onChange={e => upd(x => ({ rules: x.rules.map((y, k) => (k === n ? { ...y, category: e.target.value } : y)) }))} style={{ flex: 1, minWidth: 0 }}>{CATS.map(c => <option key={c} value={c}>{catName(c)}</option>)}</select>
            <button type="button" className="ghost" onClick={() => upd(x => ({ rules: x.rules.filter((_, k) => k !== n) }))}>{t('Retirer')}</button>
          </div>
        ))}
        <button type="button" className="ghost mini" onClick={() => upd(x => ({ rules: [...x.rules, { title: '', category: 'telerealite' }] }))}>{t('+ Ajouter une règle')}</button>

        <h5>{t('Films rangés ailleurs (pour repérer les doublons)')}</h5>
        <div className="small">{t('D\'autres dossiers de films, en plus de la destination « Film » : ce qui s\'y trouve déjà n\'est pas recopié.')}</div>
        {s.film_libraries.map((p, n) => (
          <div key={n} style={{ marginTop: 8 }}>
            <FolderField value={p} title={t('Dossier de films')} onChange={v => upd(x => ({ film_libraries: x.film_libraries.map((y, k) => (k === n ? v : y)) }))}
              extra={<button type="button" className="ghost duo" title={t('Retirer')} aria-label={t('Retirer')} onClick={() => upd(x => ({ film_libraries: x.film_libraries.filter((_, k) => k !== n) }))}><span className="lbl">{t('Retirer')}</span><span className="ico" aria-hidden="true">✕</span></button>} />
          </div>
        ))}
        <button type="button" className="ghost mini" onClick={() => upd(x => ({ film_libraries: [...x.film_libraries, ''] }))}>{t('+ Ajouter un dossier de films')}</button>

        {!isFolderClient && <>
          <h5>{t('Autres dossiers du client de téléchargement')}</h5>
          <label htmlFor="dl-paths">{t('Seulement si {client} enregistre aussi ailleurs que dans son dossier de téléchargement (une catégorie avec son propre dossier…) et que cette appli voit ces dossiers à une autre adresse : une ligne « chemin vu par {client} = chemin ici ».', { client })}</label>
          <textarea id="dl-paths" rows="2" spellCheck="false" value={dlPaths} onChange={e => onDlPaths(e.target.value)} placeholder="/films-4k = /mnt/disque2/films-4k" />
        </>}
      </details>

      <details className="sub block" open={s.ha_url ? true : undefined}>
        <summary><b>{t('Notifications Home Assistant')}</b> <span className="small">— {s.ha_url ? (ha ? (ha.ok ? '✅ ' : '❌ ') + ha.msg : t('activées')) : t('facultatif')}</span></summary>
        <div className="small">{t('Un message sur votre téléphone après chaque rangement.')}</div>
        <div className="grid">
          <div><label>{t('Adresse de Home Assistant')}</label><input value={s.ha_url} placeholder="http://192.168.1.20:8123" onChange={e => upd({ ha_url: e.target.value })} autoComplete="off" /></div>
          <div><label>{t('Jeton d\'accès longue durée') + (meta.haSet ? t(' (déjà enregistré)') : '')}</label><input type="password" value={haToken} placeholder={meta.haSet ? t('•••••• (laisser vide pour garder)') : ''} onChange={e => setHaToken(e.target.value)} autoComplete="off" /></div>
          <div><label>{t('Service de notification')}</label><input value={s.ha_service} placeholder="notify.mobile_app_mon_telephone" onChange={e => upd({ ha_service: e.target.value })} autoComplete="off" /></div>
        </div>
      </details>
    </div>
  );
});

export default RangementSettings;
