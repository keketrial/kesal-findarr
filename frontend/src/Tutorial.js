import React, { useEffect, useRef } from 'react';
import { t } from './i18n';

// Aide affichée à la première connexion d'un invité (puis à la demande, avec le bouton ❓).
export default function Tutorial({ name, canDownload, plex, onClose }) {
  const box = useRef(null);
  // le clavier va à la fenêtre sans la faire défiler
  useEffect(() => { box.current?.focus({ preventScroll: true }); }, []);
  useEffect(() => {
    const onKey = e => { if (e.key === 'Escape') onClose(); };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);
  return (
    <div className="modal-bg" onClick={onClose}>
      <div className="modal card" ref={box} tabIndex={-1} role="dialog" aria-modal="true" aria-label={t('Comment ça marche ?')} onClick={e => e.stopPropagation()}>
        <h2 style={{ marginTop: 0 }}>{name ? t('👋 Bienvenue {name} !', { name }) : t('👋 Bienvenue !')}</h2>
        <ol className="tuto">
          <li>{t('🔎 Tapez le nom d\'un film, d\'une série ou d\'un acteur dans la barre de recherche.')}</li>
          <li>{t('✅ Un badge vert « Sur {srv} » veut dire que le titre est déjà disponible : touchez « Ouvrir dans {srv} » pour le regarder.')}</li>
          <li>{canDownload
            ? t('📥 Pas encore dessus ? Ouvrez la fiche, choisissez une version et touchez « Récupérer » : elle est ajoutée toute seule.')
            : t('🙋 Pas encore dessus ? Ouvrez la fiche et touchez « Faire une demande » : le propriétaire la reçoit. Vous suivez son état dans « Mes demandes », sur la page d\'accueil.')}</li>
          <li>{t('⭐ Un titre vous tente ? « Ajouter à ma liste » le garde sur votre page d\'accueil, avec son état : vous voyez quand il arrive sur {srv}.')}</li>
          {plex && <li>{t('🍿 « Relier mon compte Plex » (page d\'accueil) remplace « Ma liste » par votre watchlist Plex.')}</li>}
          <li>{t('📅 L\'onglet Calendrier montre les prochaines sorties. Le bouton ❓ en haut de la page rouvre cette aide.')}</li>
        </ol>
        <button className="tutook" onClick={onClose}>{t('C\'est compris')}</button>
      </div>
    </div>
  );
}
