// Ce qu'une vérification propose de télécharger : le résumé en une ligne, et l'envoi (onglet Demandes, nouvelles saisons de l'accueil).
import axios from 'axios';
import { t } from './i18n';

const uniq = l => [...new Set(l.filter(Boolean))].join('/');
const BIG_GB = 100; // au-delà, on redemande avant de tout télécharger

// « S01 E1-E8 · 1080p · H265 · MULTI · 12.40 Go · 34 sources »
export const summary = a => {
  const { items } = a;
  return [
    a.episodes, uniq(items.map(x => x.quality)), uniq(items.map(x => x.codec)), uniq(items.map(x => x.lang)), t('{size} Go', { size: a.sizeGB }),
    t('🌱 {n} sources', { n: Math.min(...items.map(x => x.seeders)) }), items.length > 1 && t('{n} fichiers', { n: items.length })
  ].filter(Boolean).join(' · ');
};

export const confirmBig = (title, a) => Number(a.sizeGB) < BIG_GB
  || window.confirm(t('« {title} » : {size} Go à télécharger ({what}). Continuer ?', { title, size: a.sizeGB, what: a.episodes || a.items[0].title }));

// Un fichier après l'autre : les indexeurs refusent les demandes en rafale. Renvoie la dernière erreur, ou null si tout est parti.
export const sendAll = async (items, body, onStep) => {
  let error = null;
  for (let i = 0; i < items.length; i++) {
    onStep(i + 1, items.length);
    try { await axios.post('/api/download', { releaseId: items[i].id, ...body }); } catch (e) { error = e.response?.data?.error || e.message; }
    if (i + 1 < items.length) await new Promise(done => setTimeout(done, 1500));
  }
  return error;
};
