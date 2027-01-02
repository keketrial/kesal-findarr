import React, { useState, useEffect, useCallback } from 'react';
import axios from 'axios';
import { t } from './i18n';

export const supported = () => 'serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window;
export const isIos = () => /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
export const installed = () => window.matchMedia('(display-mode: standalone)').matches || navigator.standalone === true;

const bytes = b64 => Uint8Array.from(atob(b64.replace(/-/g, '+').replace(/_/g, '/')), c => c.charCodeAt(0));

export async function subscription() {
  if (!supported()) return null;
  const reg = await navigator.serviceWorker.getRegistration('/');
  return reg ? reg.pushManager.getSubscription() : null;
}

// Demande la permission et inscrit cet appareil. Renvoie { data, endpoint }, ou null si la permission est refusée.
export async function enroll(publicKey) {
  if (await Notification.requestPermission() !== 'granted') return null;
  await navigator.serviceWorker.register('/sw.js');
  const reg = await navigator.serviceWorker.ready;
  const key = bytes(publicKey);
  let sub = await reg.pushManager.getSubscription();
  // inscription faite avec une autre clé (serveur réinstallé) : on repart de zéro
  const old = sub && new Uint8Array(sub.options.applicationServerKey || []);
  if (old && old.length && old.join() !== key.join()) { await sub.unsubscribe(); sub = null; }
  sub = sub || await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
  const data = (await axios.post('/api/notify/subscribe', { subscription: sub.toJSON() })).data;
  window.dispatchEvent(new Event('notify-on')); // les autres boutons « Activer » de la page le voient
  return { data, endpoint: sub.endpoint };
}

// Appelé à la déconnexion : un appareil partagé ne doit pas continuer à recevoir les notifications du compte quitté.
export async function leaveDevice() {
  try {
    const sub = await subscription();
    if (sub) await axios.post('/api/notify/unsubscribe', { endpoint: sub.endpoint });
  } catch (e) { /* la déconnexion continue */ }
}

// Activation sur cet appareil, et pour le propriétaire les autres canaux (Home Assistant, ntfy, Discord).
// guest : carte de l'accueil ; ask : sous la demande qu'un invité vient d'envoyer, tant que l'appareil n'est pas inscrit.
export default function Notifications({ guest, ask }) {
  const [state, setState] = useState(null); // { key, endpoints, settings? }
  const [endpoint, setEndpoint] = useState('');
  const [msg, setMsg] = useState(null);
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState(null);

  const fail = e => setMsg({ type: 'err', text: t('Erreur : {msg}', { msg: e.response?.data?.error || e.message }) });
  const fill = data => {
    setState(data);
    if (data.settings) setForm({ ...data.settings, haToken: '', discordUrl: '', discordRemove: false });
  };
  const load = useCallback(async () => {
    try {
      const sub = await subscription();
      setEndpoint(sub ? sub.endpoint : '');
      fill((await axios.get('/api/notify')).data);
    } catch (e) { /* pas de carte si le serveur ne répond pas */ }
  }, []);
  useEffect(() => { load(); window.addEventListener('notify-on', load); return () => window.removeEventListener('notify-on', load); }, [load]);

  if (!state) return null;
  const on = !!endpoint && state.endpoints.includes(endpoint);

  const enable = async () => {
    setBusy(true); setMsg(null);
    try {
      const r = await enroll(state.key);
      if (r) { fill(r.data); setEndpoint(r.endpoint); } else setMsg({ type: 'warn', text: t('Les notifications sont bloquées pour ce site : autorisez-les dans les réglages du navigateur.') });
    } catch (e) { fail(e); }
    setBusy(false);
  };

  const disable = async () => {
    setBusy(true); setMsg(null);
    try {
      const sub = await subscription();
      fill((await axios.post('/api/notify/unsubscribe', { endpoint })).data);
      if (sub) await sub.unsubscribe();
      setEndpoint('');
    } catch (e) { fail(e); }
    setBusy(false);
  };

  const test = async () => {
    setBusy(true); setMsg(null);
    try {
      const r = (await axios.post('/api/notify/test')).data;
      const lines = [];
      if (r.devices) lines.push(t('Envoyée à vos appareils : {n}', { n: r.devices }));
      if (r.failed) lines.push(t('Appareils en échec : {n}', { n: r.failed }));
      (r.channels || []).forEach(c => lines.push(c.ok ? `✅ ${c.name}` : `❌ ${c.name} : ${c.error}`));
      setMsg(lines.length
        ? { type: r.failed || (r.channels || []).some(c => !c.ok) ? 'warn' : 'ok', text: lines.join(' · ') }
        : { type: 'warn', text: t('Rien à essayer : activez cet appareil ou réglez un canal.') });
    } catch (e) { fail(e); }
    setBusy(false);
  };

  const save = async () => {
    setBusy(true); setMsg(null);
    try {
      fill((await axios.post('/api/notify/settings', form)).data);
      setMsg({ type: 'ok', text: t('Notifications enregistrées.') });
    } catch (e) { fail(e); }
    setBusy(false);
  };

  const set = k => v => setForm(f => ({ ...f, [k]: v }));
  const channels = form && (state.settings.haTokenSet || state.settings.ntfyUrl || state.settings.discordSet);

  let device;
  if (!window.isSecureContext) device = <div className="small">{t('Sur cet appareil : ouvrez l\'appli par son adresse en https pour recevoir des notifications.')}</div>;
  else if (isIos() && !installed()) device = <div className="small">{t('Sur iPhone et iPad : touchez le bouton Partager, puis « Sur l\'écran d\'accueil ». Ouvrez l\'appli depuis cette icône et revenez ici.')}</div>;
  else if (!supported()) device = <div className="small">{t('Ce navigateur ne permet pas les notifications.')}</div>;
  else if (on) device = <div className="row"><span className="conn ok">✅ {t('Activées sur cet appareil')}</span><button type="button" className="ghost" onClick={disable} disabled={busy}>{t('Désactiver')}</button></div>;
  else device = <button type="button" onClick={enable} disabled={busy}>{t('🔔 Activer sur cet appareil')}</button>;

  if (ask) {
    return on ? null : (
      <div className="notifs askn">
        <div className="small">{t('Soyez prévenu quand votre demande est disponible.')}</div>
        {device}
        {msg && <div className={'banner ' + msg.type}>{msg.text}</div>}
      </div>
    );
  }

  // Invité : une ligne discrète une fois activé.
  if (guest) {
    return (
      <div className={on ? 'small plexacc notifs' : 'card plexacc notifs'}>
        {!on && <div><b>{t('Notifications')}</b></div>}
        {!on && <div className="small">{t('Soyez prévenu quand votre demande est disponible.')}</div>}
        {device}
        {msg && <div className={'banner ' + msg.type}>{msg.text}</div>}
      </div>
    );
  }

  return (
    <section className="group notifs">
      <div className="ghead"><h3>{t('🔔 Notifications')}</h3></div>
      <div className="small">{t('Chaque invité active les siennes depuis sa page d\'accueil : il est prévenu quand sa demande est disponible ou refusée.')}</div>
      {device}
      {form && (
        <>
          <div className="small">{t('Vous prévenir, sur vos appareils et par les canaux ci-dessous :')}</div>
          <label className="check"><input type="checkbox" checked={form.onRequest} onChange={e => set('onRequest')(e.target.checked)} /><span>{t('Quand un invité fait une demande')}</span></label>
          <label className="check"><input type="checkbox" checked={form.onDownload} onChange={e => set('onDownload')(e.target.checked)} /><span>{t('Quand un téléchargement est lancé par le suivi automatique ou un invité')}</span></label>
          <label className="check"><input type="checkbox" checked={form.onFollow} onChange={e => set('onFollow')(e.target.checked)} /><span>{t('Quand un titre suivi est disponible ou arrive dans la bibliothèque')}</span></label>
          <label className="check"><input type="checkbox" checked={form.onSeason} onChange={e => set('onSeason')(e.target.checked)} /><span>{t('Quand une nouvelle saison d\'une série de votre bibliothèque est disponible')}</span></label>
          <details>
            <summary>{t('Autres canaux (facultatif) : Home Assistant, ntfy, Discord')}</summary>
            <div className="grid">
              <div><label>{t('Adresse de Home Assistant')}</label><input value={form.haUrl} onChange={e => set('haUrl')(e.target.value)} placeholder="http://homeassistant.local:8123" autoComplete="off" /></div>
              <div><label>{t('Jeton d\'accès longue durée') + (state.settings.haTokenSet ? t(' (déjà enregistré)') : '')}</label><input type="password" value={form.haToken} onChange={e => set('haToken')(e.target.value)} placeholder={state.settings.haTokenSet ? t('•••••• (laisser vide pour garder)') : ''} autoComplete="new-password" /></div>
              <div><label>{t('Service de notification')}</label><input value={form.haService} onChange={e => set('haService')(e.target.value)} placeholder="notify.mobile_app_telephone" autoComplete="off" /></div>
              <div><label>{t('Sujet ntfy (adresse complète)')}</label><input value={form.ntfyUrl} onChange={e => set('ntfyUrl')(e.target.value)} placeholder="https://ntfy.sh/un-nom-difficile-a-deviner" autoComplete="off" /></div>
              <div>
                <label>{t('Lien webhook Discord') + (state.settings.discordSet ? t(' (déjà enregistré)') : '')}</label>
                <input type="password" value={form.discordUrl} onChange={e => set('discordUrl')(e.target.value)} placeholder={state.settings.discordSet ? t('•••••• (laisser vide pour garder)') : 'https://discord.com/api/webhooks/…'} autoComplete="new-password" />
              </div>
              {state.settings.discordSet && <label className="check"><input type="checkbox" checked={form.discordRemove} onChange={e => set('discordRemove')(e.target.checked)} /><span>{t('Retirer le lien Discord')}</span></label>}
            </div>
          </details>
          <div className="row">
            <button type="button" onClick={save} disabled={busy}>{t('Enregistrer les notifications')}</button>
            <button type="button" className="ghost" onClick={test} disabled={busy || (!on && !channels)}>{t('Envoyer un essai')}</button>
          </div>
        </>
      )}
      {msg && <div className={'banner ' + msg.type}>{msg.text}</div>}
    </section>
  );
}
