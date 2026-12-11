// Langue des messages du serveur (erreurs, notes du suivi automatique).
// Le texte français sert de clé ; sans traduction, c'est lui qui s'affiche.
const DICT = { en: require('./locales/en.json'), es: require('./locales/es.json') };
const SUPPORTED = ['fr', 'en', 'es'];
let lang = SUPPORTED.includes(process.env.APP_LANG) ? process.env.APP_LANG : 'en';

// Valeurs par défaut des {variables} (ex. {srv} = Plex ou Jellyfin), valables pour tous les messages.
let vars = { srv: 'Plex' };
const setVars = v => { vars = { ...vars, ...v }; };
const getLang = () => lang;
const setLang = l => { if (SUPPORTED.includes(l)) lang = l; return lang; };
const t = (key, params) => {
  const s = (DICT[lang] && DICT[lang][key]) || key;
  const all = params ? { ...vars, ...params } : vars;
  return s.replace(/\{(\w+)\}/g, (m, k) => (k in all ? all[k] : m));
};

module.exports = { t, getLang, setLang, setVars, SUPPORTED };
