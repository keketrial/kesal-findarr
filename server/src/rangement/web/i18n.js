// Textes de l'écran du Rangement. Le français sert de clé ; les traductions (PHRASES, servies par /rangement/phrases.js) sont dans
// server/locales/rangement.en.json et rangement.es.json, les mêmes que pour les messages du serveur.
const LANG = (() => {
  const saved = localStorage.getItem("lang"), nav = (navigator.language || "en").slice(0, 2).toLowerCase();
  return ["fr", "en", "es"].includes(saved) ? saved : ["fr", "en", "es"].includes(nav) ? nav : "en";
})();
document.documentElement.lang = LANG;
/** Fonction (texte) ou gabarit (texte ${valeur}, clé « texte {0} »). */
function tr(s, ...v) {
  const k = Array.isArray(s) ? s.reduce((a, x, i) => a + (i ? `{${i - 1}}` : "") + x, "") : String(s);
  return ((PHRASES[LANG] || {})[k] || k).replace(/\{(\d)\}/g, (m, i) => (i < v.length ? v[i] : m));
}
const C = LANG === "fr" ? " :" : ":"; // deux-points
const TEXTS = {
  scan: "Analyser maintenant", scanning: "Analyse en cours…",
  tab_home: "Accueil", tab_sim: "Simulation", tab_plan: "Détail", tab_sort: "À trier", tab_history: "Historique",
  tab_library: "Bibliothèque", tab_regroup: "Mise en ordre", tab_settings: "Réglages", tab_log: "Journal", tab_about: "À propos",
  pill_busy: "Analyse…",
  dry_banner: "Simulation : l'appli analyse et propose, mais ne copie, ne déplace et ne supprime rien. Pour ranger vraiment, choisissez Manuel (vous validez chaque élément) ou Auto, en haut.",
  cat_film: "Film", cat_serie: "Série", cat_dessin_anime: "Dessin animé", cat_telerealite: "Télé / téléréalité",
  cat_documentaire: "Documentaire", cat_spectacle: "Spectacle",
  d_ranger: "À ranger", d_doublon: "Doublons", d_a_trier: "À trier", d_attendre: "Transfert en cours", d_ignorer: "Ignorés",
  help_title: "Aide et mode d'emploi",
};
const t = (k) => tr(TEXTS[k] || k);
// Textes de la page elle-même.
document.title = tr("Rangement") + " · Findarr";
document.querySelectorAll("[data-tr]").forEach((e) => { e.textContent = tr(e.dataset.tr); });
for (const a of ["title", "aria-label", "placeholder"]) document.querySelectorAll(`[${a}]`).forEach((e) => e.setAttribute(a, tr(e.getAttribute(a))));
