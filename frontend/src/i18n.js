import en from './locales/en.json';
import es from './locales/es.json';

// Le texte français sert de clé : s'il manque une traduction, le français s'affiche.
const DICT = { en, es };
export const LANGS = [['fr', 'Français'], ['en', 'English'], ['es', 'Español']];
const LOCALES = { fr: 'fr-FR', en: 'en-GB', es: 'es-ES' };

const initial = () => {
  const saved = localStorage.getItem('lang');
  if (LOCALES[saved]) return saved;
  const nav = (navigator.language || 'en').slice(0, 2).toLowerCase();
  return LOCALES[nav] ? nav : 'en';
};
let current = initial();
document.documentElement.lang = current;

export const getLang = () => current;
export const locale = () => LOCALES[current];
// Le changement de langue recharge la page : tous les textes sont relus d'un coup.
export const setLang = lang => { localStorage.setItem('lang', lang); };

// Valeurs par défaut des {variables} (ex. {srv} = Plex ou Jellyfin), valables pour tous les textes.
// Le dernier serveur connu est gardé pour éviter un « Plex » furtif au chargement chez un utilisateur Jellyfin.
const vars = { srv: localStorage.getItem('srv') || 'Plex', client: localStorage.getItem('client') || 'qBittorrent' };
export const setVars = v => { Object.assign(vars, v); if (v.srv) localStorage.setItem('srv', v.srv); if (v.client) localStorage.setItem('client', v.client); };

export function t(key, params) {
  const s = (DICT[current] && DICT[current][key]) || key;
  const all = params ? { ...vars, ...params } : vars;
  return s.replace(/\{(\w+)\}/g, (m, k) => (k in all ? all[k] : m));
}

// Date courte (« 2026-12-18 » → 18/12/2026, 18/12/2026 ou 18/12/2026 selon la langue).
export const date = iso => (iso ? new Date(iso + 'T12:00:00').toLocaleDateString(locale()) : '');

document.title = t('Films et séries');
