import React, { useState } from 'react';
import { t } from './i18n';

// Copie dans le presse-papiers. navigator.clipboard exige HTTPS (ou localhost) : sur une adresse http:// du réseau local,
// on retombe sur l'ancienne méthode.
export async function copyText(text) {
  try { if (navigator.clipboard && window.isSecureContext) { await navigator.clipboard.writeText(text); return true; } } catch (e) { /* repli ci-dessous */ }
  try {
    const ta = document.createElement('textarea');
    ta.value = text; ta.setAttribute('readonly', ''); ta.style.position = 'fixed'; ta.style.opacity = '0';
    document.body.appendChild(ta); ta.select(); ta.setSelectionRange(0, text.length);
    const ok = document.execCommand('copy');
    document.body.removeChild(ta);
    return ok;
  } catch (e) { return false; }
}

// Mot de passe lisible à dicter ou à taper sur un téléphone : sans 0/O, 1/l/i.
export function genPassword(n = 10) {
  const A = 'abcdefghjkmnpqrstuvwxyz23456789';
  const b = new Uint32Array(n);
  window.crypto.getRandomValues(b);
  return Array.from(b, x => A[x % A.length]).join('');
}

// Adresse qui ne marche que chez soi (localhost, 192.168.x.x, nom sans point, .local…).
export function isLanUrl(url) {
  try {
    const h = new URL(url).hostname;
    return h === 'localhost' || !h.includes('.') || h.endsWith('.local') || /^(10\.|127\.|192\.168\.|169\.254\.|172\.(1[6-9]|2\d|3[01])\.)/.test(h);
  } catch (e) { return false; }
}

// Message prêt à envoyer à l'invité : adresse, nom et mot de passe. Le mot de passe n'est connu que maintenant (il n'est gardé que haché).
export default function Invite({ inv, url, onClose }) {
  const [copied, setCopied] = useState(null); // null | true | false
  const text = [
    inv.changed
      ? t('Salut ! Ton mot de passe pour « Films et séries » a changé.')
      : t('Salut ! Voici ton accès à « Films et séries » : tu peux chercher un film ou une série, voir ce qui est déjà sur {srv} et demander ce que tu aimerais voir.'),
    '',
    t('Site : {url}', { url }),
    t('Nom d\'utilisateur : {name}', { name: inv.name }),
    t('Mot de passe : {password}', { password: inv.password })
  ].join('\n');
  const copy = async () => { setCopied(await copyText(text)); setTimeout(() => setCopied(null), 4000); };
  const share = () => navigator.share({ text }).catch(() => {});
  return (
    <div className="card invite">
      <b>{inv.changed ? t('✅ Mot de passe changé pour {name}', { name: inv.name }) : t('✅ Compte créé pour {name}', { name: inv.name })}</b>
      <div className="small">{t('Le mot de passe ne sera plus affichable ensuite : copiez le message maintenant et envoyez-le.')}</div>
      <textarea readOnly rows={6} value={text} onFocus={e => e.target.select()} aria-label={t('Message à envoyer')} />
      {isLanUrl(url) && <div className="banner warn" style={{ margin: '0 0 10px' }}>{t('Cette adresse ne marche que depuis votre réseau. Pour des invités chez eux, renseignez l\'adresse publique du site (champ ci-dessus), puis refaites le message.')}</div>}
      <div className="row" style={{ flexWrap: 'wrap' }}>
        <button onClick={copy}>{copied === true ? t('✅ Copié !') : t('📋 Copier le message')}</button>
        {typeof navigator.share === 'function' && <button className="ghost" onClick={share}>{t('📤 Partager')}</button>}
        <button className="ghost" onClick={onClose}>{t('Fermer')}</button>
      </div>
      {copied === false && <div className="small graberr" style={{ maxWidth: 'none' }}>{t('Copie impossible ici : sélectionnez le texte ci-dessus et copiez-le.')}</div>}
    </div>
  );
}
