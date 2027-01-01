import React, { useState, useEffect, useCallback } from 'react';
import axios from 'axios';
import { t } from './i18n';
import Modal from './Modal';
import { supported, isIos, installed, subscription, enroll } from './Notifications';

const WEEK = 7 * 24 * 3600 * 1000;
const TIMES = 3; // « Plus tard » trois fois : on n'insiste plus (le bouton reste sur la page d'accueil)

// L'appli installée sur un iPhone garde son propre compte : les étapes vues dans Safari ne cachent pas le bouton dans l'appli.
const keyOf = user => 'notif1:' + user + (installed() ? ':app' : '');
const past = user => { try { return JSON.parse(localStorage.getItem(keyOf(user))) || { n: 0, at: 0 }; } catch (e) { return { n: 0, at: 0 }; } };

// Explique à un invité comment être prévenu, selon son appareil : un bouton, ou les étapes d'installation sur iPhone et iPad.
// Ne s'affiche pas si c'est déjà fait, refusé, impossible ici (http, navigateur trop ancien) ou remis à plus tard.
export default function NotifyTip({ user, onClose }) {
  const [step, setStep] = useState(''); // '' (rien à montrer) | 'steps' (iPhone à installer) | 'ask' | 'done' | 'blocked'
  const [key, setKey] = useState('');
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState('');

  useEffect(() => {
    let stale = false;
    (async () => {
      const { n, at } = past(user);
      if (!window.isSecureContext || n >= TIMES || Date.now() - at < WEEK) return;
      if (isIos() && !installed()) { setStep('steps'); return; }
      if (!supported() || Notification.permission === 'denied') return;
      try {
        const [sub, r] = await Promise.all([subscription(), axios.get('/api/notify')]);
        if (stale || (sub && r.data.endpoints.includes(sub.endpoint))) return;
        setKey(r.data.key); setStep('ask');
      } catch (e) { /* le serveur ne répond pas : une autre fois */ }
    })();
    return () => { stale = true; };
  }, [user]);

  const close = useCallback(() => {
    if (step !== 'done') localStorage.setItem(keyOf(user), JSON.stringify({ n: past(user).n + 1, at: Date.now() }));
    onClose();
  }, [step, user, onClose]);

  if (!step) return null;
  const [before, after] = t('Dans Safari, touchez le bouton Partager {icon}. Vous ne le voyez pas ? Touchez d\'abord « ••• ».').split('{icon}');

  const enable = async () => {
    setBusy(true); setErr('');
    try {
      if (await enroll(key)) setStep('done');
      else if (Notification.permission === 'denied') setStep('blocked'); // question fermée sans répondre : on peut retoucher le bouton
    } catch (e) { setErr(e.response?.data?.error || e.message); }
    setBusy(false);
  };

  return (
    <Modal label={t('🔔 Être prévenu quand c\'est prêt')} onClose={close}>
      <h2 style={{ marginTop: 0 }}>{t('🔔 Être prévenu quand c\'est prêt')}</h2>
      {step === 'done' ? <p>{t('✅ C\'est fait : cet appareil vous préviendra dès qu\'une de vos demandes sera disponible.')}</p>
        : step === 'blocked' ? <p>{t('Les notifications sont bloquées pour ce site : autorisez-les dans les réglages du navigateur.')}</p>
          : <p>{t('Vous demandez un film ou une série ? Cet appareil peut vous avertir dès que c\'est disponible sur {srv}.')}</p>}
      {step === 'ask' && (
        <ol className="tuto">
          <li>{t('Touchez « Activer sur cet appareil ».')}</li>
          <li>{t('Votre navigateur demande la permission : touchez « Autoriser ».')}</li>
        </ol>
      )}
      {step === 'steps' && (
        <>
          <p>{t('Sur iPhone et iPad, ajoutez d\'abord l\'appli à votre écran d\'accueil :')}</p>
          <ol className="tuto">
            <li>{before}<ShareIcon />{after}</li>
            <li>{t('Choisissez « Sur l\'écran d\'accueil », puis « Ajouter ».')}</li>
            <li>{t('Ouvrez l\'appli depuis sa nouvelle icône : elle vous proposera d\'activer les notifications.')}</li>
          </ol>
        </>
      )}
      {err && <div className="banner err">{t('Erreur : {msg}', { msg: err })}</div>}
      <div className="tipact">
        {step === 'ask' && <button onClick={enable} disabled={busy}>{t('🔔 Activer sur cet appareil')}</button>}
        <button className={step === 'ask' ? 'ghost' : ''} onClick={close}>{step === 'ask' ? t('Plus tard') : t('C\'est compris')}</button>
      </div>
    </Modal>
  );
}

// Le bouton Partager d'iOS : un carré ouvert et une flèche vers le haut.
const ShareIcon = () => (
  <svg className="shareico" viewBox="0 0 20 24" width="15" height="18" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M6 9H3v13h14V9h-3M10 15V2M6 6l4-4 4 4" />
  </svg>
);
