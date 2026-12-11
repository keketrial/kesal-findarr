// Langue des messages du serveur (erreurs, notes du suivi automatique).
// Le texte français sert de clé ; sans traduction, c'est lui qui s'affiche.
const DICT = { en: require('./locales/en.json'), es: require('./locales/es.json') };
const SUPPORTED = ['fr', 'en', 'es'];
let lang = SUPPORTED.includes(process.env.APP_LANG) ? process.env.APP_LANG : 'en';

const getLang = () => lang;
const setLang = l => { if (SUPPORTED.includes(l)) lang = l; return lang; };
const t = (key, params) => {
  const s = (DICT[lang] && DICT[lang][key]) || key;
  return params ? s.replace(/\{(\w+)\}/g, (m, k) => (k in params ? params[k] : m)) : s;
};

module.exports = { t, getLang, setLang, SUPPORTED };
