"use strict";
const $ = (s, r = document) => r.querySelector(s);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const CATS = ["film", "serie", "dessin_anime", "telerealite", "documentaire", "spectacle"];
const catName = (c) => t("cat_" + c);
let S = { status: null, items: [], settings: null, view: "accueil", filter: "ranger" };

async function api(path, opts) {
  const o = Object.assign({ headers: { "Content-Type": "application/json", "X-Findarr": "1" } }, opts || {});
  if (o.body && typeof o.body !== "string") o.body = JSON.stringify(o.body);
  const r = await fetch(path, o);
  if (!r.ok) throw Object.assign(new Error((await r.text()) || r.statusText), { status: r.status });
  return r.json();
}
let toastT;
function toast(msg) {
  note(`message « ${msg} »`);
  const el = $("#toast"); el.textContent = msg; el.classList.add("show");
  clearTimeout(toastT); toastT = setTimeout(() => el.classList.remove("show"), 3200);
}
const poster = (p, w = 154) => p ? `<img class="poster" loading="lazy" alt="" src="https://image.tmdb.org/t/p/w${w}${esc(p)}">` : `<div class="poster"></div>`;
const TIPS = {
  tmdb: tr("Clé gratuite TMDB : donne les titres dans votre langue, les affiches et les genres."),
  langue: tr("Langue des titres (fr-FR, es-ES…). TMDB renvoie l'original s'il n'a pas de traduction."),
  arrivee: tr("Dossier où arrivent vos téléchargements : celui de votre client de téléchargement, ou tout autre dossier (Resilio, copie à la main…). Il se règle dans ⚙️ Réglages de l'appli, partie Rangement."),
  modes: tr("Automatique : l'appli devine la catégorie. « Tout va dans… » : tout ce dossier part dans une destination fixe."),
  action: tr("Copier : l'original reste dans ce dossier (pour continuer à le partager avec qBittorrent ou Resilio). Déplacer : l'original est supprimé de ce dossier après vérification de la copie."),
  masquer: tr("Un élément que l'appli a déjà rangé n'est plus affiché à chaque analyse, même si l'original est resté dans ce dossier (action Copier). Il reste visible dans l'Historique, et revient si le rangement est annulé ou si la copie disparaît de la bibliothèque."),
  calme: tr("Un élément n'est rangé que si aucun fichier temporaire n'est présent et si rien de nouveau n'est arrivé depuis ce nombre de minutes."),
  destinations: tr("Un dossier par catégorie. Une série existante reçoit la nouvelle saison ; sinon un dossier est créé."),
  regles: tr("Forcer la catégorie d'un titre (ex. « Pékin Express » → télé). Prioritaire sur TMDB."),
  doublons: tr("Ce qui est déjà dans la bibliothèque n'est pas recopié. Une meilleure version peut le remplacer (l'ancien est gardé 7 jours)."),
  nommage: tr("Par défaut, noms d'origine gardés. Vous pouvez cocher les éléments à garder dans le nom (année, résolution, codec…)."),
  methode: tr("Reflink (instantané, sans place en plus), sinon lien physique, sinon copie normale."),
  fonctionnement: tr("Mode (simulation / manuel / automatique), méthode de copie et analyse automatique."),
  essai: tr("Simulation : l'appli analyse et propose, mais ne copie, ne déplace et ne supprime rien."),
  simulation: tr("Tout ce qui serait fait : fichiers, volume, dossiers créés, renommages, doublons. Rien n'est écrit."),
  auto: tr("Analyse seule toutes les N minutes, range ce qui est sûr et remplace les versions nettement moins bonnes. Les doutes attendent votre choix."),
  services: tr("Après un rangement, Plex / Jellyfin rafraîchissent seulement le dossier concerné. Facultatif."),
  qbittorrent: tr("Facultatif. L'appli demande à votre client de téléchargement (réglé dans ⚙️ Réglages de l'appli) si le téléchargement est terminé (100 %) au lieu de deviner avec un délai. Il faut l'adresse de son interface Web, l'identifiant, le mot de passe, et la correspondance entre ses dossiers et les vôtres."),
  attente: tr("Chaque élément arrivé et ce que l'appli en ferait. Rien n'est exécuté en simulation."),
  trier: tr("Quand l'appli hésite, elle ne range pas : vous choisissez la bonne fiche, elle s'en souvient."),
  historique: tr("Les rangements effectués. Chacun peut être annulé : seuls les fichiers créés sont retirés."),
  bibliotheque: tr("Ce que l'appli a compris de vos dossiers existants. Sert à retrouver le bon dossier et repérer les doublons."),
  docker: tr("Un seul montage pour tout, afin que la copie soit instantanée."),
};
const helpBtn = (a) => `<button class="help-btn" type="button" data-tip-for="${a}" aria-label="${tr`Aide`}${C} ${esc(TIPS[a] || a)}">?</button>`;
const short = (p, n = 70) => { p = String(p); return p.length > n ? "…" + p.slice(-n) : p; };

// ---------- navigation ----------
const Q = new URLSearchParams(location.search);
const EMBED = Q.has("embed");
const toParent = (m) => { try { parent.postMessage(Object.assign({ kesalRangement: true }, m), location.origin); } catch (e) {} };
// Journal des sessions : l'appli qui nous affiche le note s'il est activé, sinon elle l'ignore. Jamais ce qui est tapé au clavier.
const note = (d) => { if (EMBED) toParent({ journal: String(d).slice(0, 300) }); };
document.addEventListener("click", (e) => {
  const el = e.target.closest && e.target.closest("button, a, summary, select"); if (!el) return;
  const nom = ["run", "replace", "fix", "ignore", "test", "delete"].map((k) => el.dataset[k]).find(Boolean);
  note(`clic « ${el.tagName === "SELECT" ? "…" : (el.getAttribute("aria-label") || el.innerText || el.title || "").replace(/\s+/g, " ").trim().slice(0, 80)} »${nom ? " · " + nom : ""}`);
}, true);
addEventListener("error", (e) => note(`erreur ${e.message} (${e.lineno})`));
addEventListener("unhandledrejection", (e) => note(`erreur ${(e.reason && e.reason.message) || e.reason}`));
// Les réglages du Rangement ne sont pas un onglet d'ici : ils sont dans ⚙️ Réglages de l'appli, avec tous les autres (un seul endroit).
const TABS = [
  ["accueil", "tab_home"], ["simulation", "tab_sim"], ["plan", "tab_plan"], ["trier", "tab_sort"], ["historique", "tab_history"],
  ["bibliotheque", "tab_library"], ["regroupement", "tab_regroup"], ["journal", "tab_log"], ["apropos", "tab_about"],
];
const VIEWS = {}; // rempli plus bas : id → fonction qui dessine l'onglet
const dirty = new Set(); // onglets à redessiner la prochaine fois qu'on les ouvre
const scrollOf = {};
function invalidate(...ids) { (ids.length ? ids : Object.keys(VIEWS)).forEach((i) => dirty.add(i)); if (!ids.length || ids.includes("plan")) dirty.add("simulation"); }
function route() {
  scrollOf[S.view] = window.scrollY;
  const v = (location.hash || "#/accueil").replace("#/", "").split("?")[0];
  S.view = TABS.some((x) => x[0] === v) ? v : "accueil";
  render();
}
// ---------- sélecteur de mode (en haut) ----------
const MODES = [["simulation", "🛡️", tr("Simulation"), tr("Rien n'est écrit : l'appli montre ce qu'elle ferait.")],
  ["manuel", "✋", tr("Manuel"), tr("Vous validez et rangez chaque élément vous-même (sauf les titres suivis en Auto dans le calendrier).")],
  ["auto", "⚡", tr("Auto"), tr("L'appli surveille le dossier d'arrivée et range seule ce qui est sûr.")]];
function renderModeSwitch(st) {
  const cur = st.essai ? "simulation" : st.auto_range ? "auto" : "manuel";
  $("#modeSw").innerHTML = MODES.map(([k, ico, n, d]) => `<button type="button" class="m-${k} ${k === cur ? "on" : ""}" data-mode="${k}" title="${esc(d)}" aria-pressed="${k === cur}"><span class="dot-s"></span>${ico} ${n}</button>`).join("");
}
async function setMode(m) {
  const st = S.status || {}; const cur = st.essai ? "simulation" : st.auto_range ? "auto" : "manuel";
  if (m === cur) return;
  if (m !== "simulation") {
    if (!st.dernier_scan) { toast(tr("Lancez d'abord une analyse et regardez la Simulation.")); return; }
    const msg = m === "auto"
      ? tr`Passer en mode AUTO ?\n\nL'appli analysera le dossier d'arrivée toutes les ${st.intervalle_min || 2} min et rangera seule ce qui est sûr (action choisie pour chaque dossier : copier ou déplacer).\n\nUn doublon de MEILLEURE qualité REMPLACE l'ancien : celui-ci part dans une corbeille, vidée après 7 jours.\n\nLes doutes ne sont jamais traités seuls. Chaque action reste annulable.`
      : tr`Passer en mode MANUEL ?\n\nVous validez chaque élément avec « Valider et ranger ». Seule exception : les titres que vous suivez en Auto dans le calendrier sont rangés tout seuls. Chaque rangement reste annulable.`;
    if (!confirm(msg)) return;
  }
  try { await api("/api/rangement/mode", { method: "POST", body: { mode: m, confirm: true } }); toast(m === "simulation" ? tr("Retour en simulation") : m === "auto" ? tr("Mode Auto activé") : tr("Mode Manuel activé")); invalidate(); await refreshStatus(); render(); }
  catch (e) { toast(e.message); }
}
function counts() { return (S.status && S.status.compteurs) || {}; }
function renderTabs() {
  const c = counts();
  // Seulement ce qui attend un geste : un doublon ou un transfert en cours ne demande rien (et la pastille ne partirait jamais).
  const badge = { plan: c.ranger || 0, trier: c.a_trier || 0 };
  $("#tabs").innerHTML = TABS.map(([id, k]) =>
    `<a href="#/${id}" class="${S.view === id ? "on" : ""}">${t(k)}${badge[id] ? `<span class="n">${badge[id]}</span>` : ""}</a>`).join("")
    + `<a href="#/reglages" data-app-settings>⚙️ ${t("tab_settings")}</a>`;
}
async function refreshStatus() {
  let fresh; try { fresh = await api("/api/rangement/status"); } catch (e) { return; }
  const sig = (x) => x && JSON.stringify([x.compteurs, x.essai, x.auto_range, x.tmdb_ok, x.entrees, x.destinations, x.plex, x.jellyfin, x.dernier_scan, x.erreur, x.films_connus, x.choix_retenus]);
  let changed = sig(fresh) !== sig(S.status);
  const before = S.status; S.status = fresh;
  if (before && JSON.stringify([before.compteurs, before.en_cours]) !== JSON.stringify([fresh.compteurs, fresh.en_cours])) {
    toParent({ changed: true });
    note(`compteurs ${JSON.stringify(fresh.compteurs)} · en cours ${fresh.en_cours}`);
  }
  // Une copie lancée avant l'ouverture de cette page (ou par le mode Auto) vient de finir : la liste est relue.
  if (before && fresh.en_cours < before.en_cours && !S.pending.size) { await loadPlan(); invalidate("historique"); changed = true; }
  if (changed) { invalidate("accueil", "plan", "trier"); if (S.status && document.getElementById("v-" + S.view) && ["accueil", "plan", "trier"].includes(S.view) && !S._busyRender) { S._busyRender = true; render().finally(() => { S._busyRender = false; }); } }
  const st = S.status;
  if (st.version) { const v = $("#ver"); v.textContent = "v" + st.version; v.hidden = false; }
  $("#pill").textContent = st.scanning ? t("pill_busy") : (st.en_cours ? tr("Rangement…") : "");
  $("#pill").hidden = !(st.scanning || st.en_cours); $("#pill").className = "pill busy";
  renderModeSwitch(st);
  $("#btnScan").disabled = st.scanning;
  $("#btnScan").innerHTML = st.scanning ? `<span class="spin"></span>${t("scanning")}` : t("scan");
  renderTabs();
}
let wasScanning = false;
async function tick() {
  await refreshStatus();
  const sc = S.status && S.status.scanning;
  if (wasScanning && !sc) { await loadPlan(); invalidate("accueil", "plan", "trier", "bibliotheque", "historique"); toast(S.status.erreur ? tr("Analyse impossible : ") + S.status.erreur : tr("Analyse terminée")); render(); }
  wasScanning = !!sc;
}
async function loadPlan() {
  try { S.items = (await api("/api/rangement/plan")).items; } catch (e) { S.items = []; }
  try { const d = (await api("/api/rangement/settings")).destinations || {}; S.dests = Object.keys(d).filter((k) => d[k]); } catch (e) { S.dests = S.dests || []; }
}

function pane(id) {
  let el = document.getElementById("v-" + id);
  if (!el) { el = document.createElement("section"); el.id = "v-" + id; el.hidden = true; $("#view").appendChild(el); }
  return el;
}
/** Affiche l'onglet courant. Les autres restent en mémoire (cachés) : pas de reconstruction, pas de flash des affiches. */
async function render() {
  renderTabs();
  const id = S.view, el = pane(id);
  if (dirty.has(id) || !el.dataset.done) {
    dirty.delete(id);
    el.dataset.done = "1";
    await VIEWS[id](el);
  }
  document.querySelectorAll("#view > section").forEach((x) => { x.hidden = x !== el; });
  window.scrollTo(0, scrollOf[id] || 0);
  if (id === "journal") vLog(el); // le journal se rafraîchit à chaque visite
}
/** Prépare les autres onglets en arrière-plan pour que le changement d'onglet soit instantané. */
async function prewarm() {
  for (const id of Object.keys(VIEWS)) {
    if (id === S.view) continue;
    const el = pane(id);
    if (!el.dataset.done) { el.dataset.done = "1"; dirty.delete(id); try { await VIEWS[id](el); } catch (e) {} }
    await new Promise((r) => setTimeout(r, 60));
  }
}

// ---------- Accueil ----------
function transfers() {
  const l = S.items.filter((i) => decisionOf(i) === "attendre");
  if (!l.length) return "";
  return `<div class="card transfers"><b><span class="spin"></span>${tr`Transferts en cours`} (${l.length})</b>
    <p class="muted" style="margin:4px 0 8px">${tr`Ces éléments ne sont pas rangés tant qu'ils ne sont pas complets. L'appli surveille et les rangera ensuite.`}</p>
    ${l.map((i) => `<div class="tr-row"><div class="mono" style="font-size:12px">${esc(short(i.nom, 70))}</div><div class="muted" style="font-size:13px">${esc(i.decision.raison)}</div></div>`).join("")}</div>`;
}
function vHome(v) {
  const st = S.status || {}; const c = counts();
  const ready = st.tmdb_ok && st.entrees > 0 && st.destinations > 0;
  const step = (ok, txt, anchor, link) => `<li><span class="dot ${ok ? "ok" : ""}">${ok ? "✓" : "·"}</span><span style="flex:1">${txt}</span>${helpBtn(anchor)}${ok ? "" : `<a class="btn small" href="${link}">${tr`Régler`}</a>`}</li>`;
  const stat = (n, label, f) => `<a class="stat" href="#/plan" data-filter="${f}"><b>${n || 0}</b><span>${label}</span></a>`;
  v.innerHTML = `
    <h2>${tr`Accueil`}</h2><p class="lead">${tr`Ce que l'appli a compris des dossiers d'arrivée.`}</p>
    ${st.essai ? `<div class="banner"><span>🛡️</span><span>${t("dry_banner")} ${helpBtn("essai")}</span></div>` : `<div class="banner bad"><span>⚡</span><span><b>${tr`Mode réel`}${C}</b> ${tr`les éléments « À ranger » peuvent être copiés dans votre bibliothèque (bouton « Ranger »). Chaque rangement est annulable depuis l'Historique.`} ${helpBtn("essai")}</span></div>`}
    ${st.erreur ? `<div class="banner bad"><span>⚠️</span><span>${esc(st.erreur)}</span></div>` : ""}
    ${ready ? "" : `<div class="card"><b>${tr`Pour démarrer`}</b><ul class="steps">
      ${step(st.tmdb_ok, tr("Clé TMDB (pour les titres en français)"), "tmdb", "#/reglages")}
      ${step(st.entrees > 0, tr("Un dossier d'arrivée (là où arrivent vos téléchargements)"), "arrivee", "#/reglages")}
      ${step(st.destinations > 0, tr("Les dossiers de destination (films, séries…)"), "destinations", "#/reglages")}
    </ul></div>`}
    <div class="grid">
      ${stat(c.ranger, t("d_ranger"), "ranger")}${stat(c.doublon, t("d_doublon"), "doublon")}${stat(c.a_trier, t("d_a_trier"), "a_trier")}
      ${stat(c.attendre, t("d_attendre"), "attendre")}${stat(c.ignorer, t("d_ignorer"), "ignorer")}${c.fait ? stat(c.fait, tr("Rangés"), "fait") : ""}
    </div>
    ${transfers()}
    <p class="muted" style="margin-top:14px">${st.dernier_scan ? tr("Dernière analyse : ") + new Date(st.dernier_scan * 1000).toLocaleString(LANG) : tr`Aucune analyse pour l'instant — cliquez sur « ${t("scan")} ».`}
    ${st.films_connus != null ? tr` · ${st.films_connus} films connus · ${st.choix_retenus || 0} choix retenu(s)` : ""}</p>
    <h3>${tr`Services`}</h3>
    <div class="chips"><span class="tag ${st.tmdb_ok ? "ok" : "warn"}">TMDB ${st.tmdb_ok ? tr("connecté") : tr("non configuré")}</span>
      <span class="tag ${st.plex ? "ok" : ""}">Plex ${st.plex ? tr("configuré") : tr("non configuré")}</span>
      <span class="tag ${st.jellyfin ? "ok" : ""}">Jellyfin ${st.jellyfin ? tr("configuré") : tr("non configuré")}</span></div>`;
  v.querySelectorAll("[data-filter]").forEach((a) => a.addEventListener("click", () => { if (S.filter !== a.dataset.filter) { S.filter = a.dataset.filter; invalidate("plan"); } }));
}

// ---------- Simulation complète + choix du mode ----------
const GO = (n) => n >= 1e9 ? (n / 1e9).toFixed(1) + tr(" Go") : n >= 1e6 ? Math.round(n / 1e6) + tr(" Mo") : n + tr(" o");
function rapportTexte(r) {
  const T = r.totaux, c = T.compte || {}, L = [];
  L.push(tr`SIMULATION kesal-findarr — ${new Date().toLocaleString(LANG)}`, tr`Rien n'a été copié, déplacé ni supprimé.`, "");
  L.push(tr`À ranger : ${c.ranger || 0} élément(s) · ${T.fichiers} fichier(s) · ${GO(T.octets)} · ${T.nouveaux_dossiers} nouveau(x) dossier(s) · ${T.renommes} fichier(s) renommé(s)`);
  L.push(tr`Doublons : ${c.doublon || 0} · À trier : ${c.a_trier || 0} · En attente : ${c.attendre || 0} · Ignorés : ${c.ignorer || 0}`, "");
  const sec = (k, titre, f) => { const l = r.lignes.filter((x) => x.decision === k); if (!l.length) return; L.push(`== ${titre} (${l.length}) ==`); l.forEach((x) => L.push(...f(x))); L.push(""); };
  sec("ranger", tr("À RANGER"), (x) => [`• ${x.nom}`, tr`    → ${x.vers}  [${x.raison}, ${x.fichiers} fichier(s), ${GO(x.octets)}]`, ...x.changements.map((m) => `      ${m.de}  →  ${m.vers}`)]);
  sec("doublon", tr("DOUBLONS (déjà présents)"), (x) => [`• ${x.nom}`, tr`    déjà : ${x.vers} — ${x.raison}`, ...(x.remplaces_auto ? [tr`    serait remplacé en mode Auto : ${x.remplaces_auto} version(s)`] : [])]);
  sec("a_trier", tr("À TRIER (vous devrez choisir)"), (x) => [`• ${x.nom} — ${x.raison}`]);
  sec("attendre", tr("EN ATTENTE"), (x) => [`• ${x.nom} — ${x.raison}`]);
  sec("ignorer", tr("IGNORÉS"), (x) => [`• ${x.nom} — ${x.raison}`]);
  return L.join("\n");
}
async function vSim(v) {
  const r = await api("/api/rangement/report"); S.report = r;
  const T = r.totaux, c = T.compte || {}; const mode = r.essai ? "simulation" : r.auto_range ? "auto" : "manuel";
  const none = !r.dernier_scan;
  const stat = (n, l) => `<div class="stat"><b>${n}</b><span>${l}</span></div>`;
  const lst = (k, titre, f, open) => { const l = r.lignes.filter((x) => x.decision === k); if (!l.length) return "";
    return `<details class="card" ${open ? "open" : ""}><summary><b>${titre}</b> <span class="muted">(${l.length})</span></summary>${l.slice(0, 80).map(f).join("")}${l.length > 80 ? `<p class="muted">… ${tr`et ${l.length - 80} autres : voir le rapport texte.`}</p>` : ""}</details>`; };
  const row = (x, extra) => `<div style="margin:8px 0"><div class="mono" style="font-size:12px;color:var(--muted)">${esc(x.nom)}</div>${x.titre ? `<b>${esc(x.titre)}</b> ` : ""}${extra}</div>`;
  v.innerHTML = `<h2>${tr`Simulation`} ${helpBtn("simulation")}</h2>
    <p class="lead">${tr`Tout ce que l'appli ferait si vous la laissiez travailler.`} <b>${tr`Rien n'est écrit`}</b> ${tr`tant que vous ne changez pas de mode.`}</p>
    ${none ? `<div class="empty"><b>${tr`Pas encore d'analyse`}</b>${tr`Cliquez sur « ${t("scan")} » en haut à droite.`}</div>` : `
    <div class="grid">${stat(c.ranger || 0, tr("à ranger"))}${stat(T.fichiers, tr("fichiers à transférer"))}${stat(GO(T.octets), tr("volume concerné"))}${stat(T.nouveaux_dossiers, tr("nouveaux dossiers"))}
      ${stat(T.renommes, tr("fichiers renommés"))}${stat(c.doublon || 0, tr("doublons"))}${stat(c.a_trier || 0, tr("à trier"))}</div>
    <p class="muted" style="margin-top:8px">${tr`Méthode de copie`}${C} <b>${esc(r.methode)}</b>. ${tr`Avec reflink ou lien physique, le volume concerné n'occupe pas de place en plus.`}</p>
    <div class="chips" style="margin:10px 0"><button class="btn small" id="simDl">${tr`Télécharger le rapport (.txt)`}</button><button class="btn small" id="simCopy">${tr`Copier`}</button></div>
    ${lst("ranger", tr("À ranger"), (x) => row(x, `<span class="tag ${x.raison === tr("nouveau dossier") ? "ok" : "info"}">${esc(x.raison)}</span><div class="path mono" style="font-size:12px">→ ${esc(x.vers)}</div><div class="muted" style="font-size:12px">${x.fichiers} ${tr`fichier(s)`} · ${GO(x.octets)}</div>${r.essai ? `<button class="btn small" data-test="${esc(x.nom)}" style="margin-top:4px">${tr`Essayer sur cet élément`}</button>` : ""}${x.changements.length ? `<details class="ren"><summary>${x.changements.length} ${tr`renommage(s)`}</summary>${x.changements.slice(0, 10).map((m) => `<div class="mono">${esc(m.de)} → ${esc(m.vers)}</div>`).join("")}</details>` : ""}`), true)}
    ${lst("doublon", tr("Doublons : déjà dans la bibliothèque"), (x) => row(x, `<span class="tag dup">${tr`Doublon`}</span><div class="path mono" style="font-size:12px">${tr`déjà`}${C} ${esc(x.vers)}</div>${x.remplacables ? `<div class="muted" style="font-size:12px">${x.remplaces_auto} ${tr`version(s) de meilleure qualité seraient remplacées en mode Auto, sur ${x.remplacables} comparée(s) (détail dans « En attente »).`}</div>` : ""}`), false)}
    ${lst("a_trier", tr("À trier : l'appli hésite, vous choisirez"), (x) => row(x, `<span class="tag warn">${esc(x.raison)}</span>`), false)}
    ${lst("attendre", tr("Transfert en cours (pas fini)"), (x) => row(x, `<span class="tag warn">${esc(x.raison)}</span>`), false)}`}
    ${none ? "" : `<div class="banner info" style="margin-top:14px"><span>👆</span><span>${tr`Le résultat vous convient ? Choisissez le mode en haut`}${C} <b>${tr`Manuel`}</b> (${tr`vous validez chaque élément) ou`} <b>${tr`Auto`}</b> (${tr`l'appli surveille et range seule). Vous pouvez aussi`} <b>${tr`essayer sur un seul élément`}</b> ${tr`ci-dessus, sans toucher au reste de la bibliothèque.`}</span></div>`}`;
  const dl = $("#simDl"); if (dl) {
    dl.onclick = () => { const a = document.createElement("a"); a.href = URL.createObjectURL(new Blob([rapportTexte(r)], { type: "text/plain;charset=utf-8" })); a.download = "simulation-findarr.txt"; a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 2000); };
    $("#simCopy").onclick = async () => { try { await navigator.clipboard.writeText(rapportTexte(r)); toast(tr("Rapport copié")); } catch (e) { toast(tr("Copie impossible ici : utilisez « Télécharger »")); } };
  }
  bindTest(v);
}

// ---------- En attente (plan) ----------
function decisionOf(it) { return it.decision.decision; }
const quality = (v) => [v.resolution || tr("résolution ?"), v.source, v.codec, v.hdr ? "HDR" : "", v.langs.join(" + ") || tr("langue ?"), GO(v.taille)].filter(Boolean).join(" · ");
// Comparaison ancien / nouveau d'un doublon, avec le bouton « Remplacer » (hors simulation).
function replaceBox(it) {
  const rep = it.remplacement; if (!rep) return "";
  const real = S.status && !S.status.essai; const autoMode = S.status && S.status.auto_range;
  const n = rep.paires.length, na = rep.paires.filter((p) => p.auto).length;
  const line = (p) => `<div style="margin:6px 0"><b>${esc(tr(p.libelle))}</b> <span class="tag ${p.auto ? "ok" : "warn"}">${p.auto ? tr("meilleure qualité") : tr("pas automatique")}${C} ${esc(p.motif)}</span>
    <div>${tr`Actuel`}${C} ${esc(quality(p.ancien))}<br><span class="mono muted">${esc(p.ancien.chemin)}</span></div>
    <div>${tr`Nouveau`}${C} ${esc(quality(p.nouveau))}<br><span class="mono muted">${esc(p.nouveau.nom)}</span></div></div>`;
  return `<details class="ren" ${n <= 2 ? "open" : ""}><summary>${tr`Comparer les versions`} (${n})${na ? tr` · ${na} de meilleure qualité` : ""}</summary>${rep.paires.map(line).join("")}</details>
    ${na && autoMode && real ? `<span class="muted">${tr`Mode Auto : les versions marquées « meilleure qualité » sont remplacées seules.`}</span>` : ""}
    ${real ? `<div class="actions"><button class="btn small ${na === n ? "primary" : ""}" data-replace="${esc(it.nom)}">${tr`Remplacer`} ${n > 1 ? tr`les ${n} versions` : tr("l'ancien")}…</button></div>` : `<span class="muted">${tr`Passez en Manuel ou Auto pour pouvoir remplacer.`}</span>`}`;
}
function bindReplace(root) {
  root.querySelectorAll("[data-replace]").forEach((b) => b.addEventListener("click", async () => {
    const it = S.items.find((i) => i.nom === b.dataset.replace); if (!it || !it.remplacement) return;
    const pairs = it.remplacement.paires; const doubtful = pairs.filter((p) => !p.auto);
    const lines = pairs.slice(0, 8).map((p) => trtr`${tr(p.libelle)}\n  actuel : ${quality(p.ancien)}\n  nouveau : ${quality(p.nouveau)}`).join("\n");
    const warn = doubtful.length ? tr`\n\n⚠️ ATTENTION : ${doubtful.length} version(s) ne sont PAS sûrement meilleures (${[...new Set(doubtful.map((p) => p.motif))].join(" ; ")}).` : "";
    if (!confirm(tr`Remplacer par la nouvelle version ?\n\n${it.nom}\n\n${lines}${pairs.length > 8 ? tr`\n… et ${pairs.length - 8} autres` : ""}${warn}\n\nL'ancien part dans une corbeille gardée 7 jours (annulable depuis l'Historique).`)) return;
    b.disabled = true;
    try { await api("/api/rangement/replace", { method: "POST", body: { nom: b.dataset.replace } }); launched(b, b.dataset.replace, tr("Remplacement lancé…"), []); }
    catch (e) { toast(e.message); b.disabled = false; }
  }));
}
/** Arbre des dossiers (noms exacts) : bibliothèque → dossier de la série → dossier reçu. */
function treeOf(vers, source, nouveau) {
  const parts = String(vers).split(/[\\/]/).filter(Boolean);
  if (parts.length < 3) return "";
  const [root, show, rel] = [parts[parts.length - 3], parts[parts.length - 2], parts[parts.length - 1]];
  const isDir = !/\.(mkv|mp4|avi|m4v|mov|ts|wmv)$/i.test(rel);
  if (!isDir) return "";
  return `<details class="ren"><summary>${tr`Voir l'arborescence`}</summary><pre class="mono tree">${/^[A-Za-z]:/.test(vers) ? "" : "/"}${esc(parts.slice(0, -3).join("/"))}/${esc(root)}/\n└── ${esc(show)}/${nouveau ? tr("   (nouveau dossier)") : ""}\n    └── ${esc(rel)}/   ← ${tr`copié depuis`} ${esc(String(source).split(/[\\/]/).slice(0, -1).pop() || "")}/</pre></details>`;
}
function itemCard(it, opts = {}) {
  const d = it.decision, r = it.reconnu;
  const title = r ? `${esc(r.titre)}${r.annee ? ` <span class="muted">(${r.annee})</span>` : ""}` : `<span class="muted">${esc(it.release.title || "—")}</span>`;
  const tags = [];
  if (r) tags.push(`<span class="tag info">${catName(r.categorie)}</span>`);
  if (r && r.titre_original && r.titre_original !== r.titre) tags.push(`<span class="tag">${esc(r.titre_original)}</span>`);
  if (it.release.resolution) tags.push(`<span class="tag">${esc(it.release.resolution)}</span>`);
  const swap = ((S.status || {}).remplacements || []).find((o) => !o.motif && o.noms.some((n) => n === it.nom || n.replace(/\.[a-z0-9]{2,4}$/i, "") === it.nom));
  if (swap) tags.push(`<span class="tag info">${tr`Remplacement demandé : fait tout seul`}</span>`);
  let detail = "";
  switch (d.decision) {
    case "ranger":
      tags.unshift(r && r.media === "movie" ? `<span class="tag ok">${tr`Sera rangé`}</span>` : `<span class="tag ok">${(it.reunir || []).length ? tr("Réunie avec vos autres saisons") : d.nouveau_dossier ? tr("Nouveau dossier") : tr("Dossier de la série existant")}</span>`);
      detail = `<span class="path mono" title="${esc(d.vers)}">→ ${esc(short(d.vers, 90))}</span>` + treeOf(d.vers, it.source, d.nouveau_dossier)
        + (it.reunir || []).map((p) => `<div class="muted" style="font-size:13px">${tr`Déjà chez vous, et déplacé dans ce même dossier`}${C} <span class="mono">${esc(p.de.split(/[\\/]/).pop())}</span></div>`).join("");
      if (d.renommages.length) {
        const renum = d.renumerotation ? tr`Renumérotation S${String(d.renumerotation[0]).padStart(2, "0")} → S${String(d.renumerotation[1]).padStart(2, "0")} · ` : "";
        const named = d.fichiers && d.fichiers.length;
        detail += `<details class="ren"><summary>${renum}${d.renommages.length} ${tr`fichier(s) ${named ? tr("renommé(s)") : tr("modifié(s)")} — voir l'aperçu`}</summary>${d.renommages.map((x) => `<div class="mono">${esc(named ? x.ancien : x.ancien.split(/[\\/]/).pop())}<br>→ ${esc(named ? x.nouveau : x.nouveau.split(/[\\/]/).pop())}</div>`).join("")}</details>`;
      }
      break;
    case "doublon": tags.unshift(`<span class="tag dup">${tr`Doublon`}</span>`); detail = `<span class="path">${esc(d.raison)} — <span class="mono">${esc(short(d.existant, 80))}</span></span>` + replaceBox(it); break;
    case "a_trier": tags.unshift(`<span class="tag warn">${tr`À trier`}</span>`); detail = `<span class="path">${esc(d.raison)}</span>`; break;
    case "attendre": tags.unshift(`<span class="tag warn">${tr`En attente`}</span>`); detail = `<span class="path">${esc(d.raison)}</span>`; break;
    case "ignorer": tags.unshift(`<span class="tag">${tr`Ignoré`}</span>`); detail = `<span class="path">${esc(d.raison)}</span>`; break;
    case "fait": tags.unshift(`<span class="tag ok">✓ ${tr`Rangé`}</span>`); detail = `<span class="path mono">→ ${esc(short(d.vers, 90))}</span>`; break;
  }
  const real = S.status && !S.status.essai;
  if (it.en_cours) { tags.unshift(`<span class="tag info"><span class="spin"></span>${tr`Copie en cours…`}</span>`); opts = Object.assign({}, opts, { noActions: true }); }
  const canRun = d.decision === "ranger";
  const canDelete = d.decision === "ranger" || d.decision === "a_trier";
  const dest = canRun && r && (S.dests || []).length > 1 ? `<label class="dest-pick">${tr`Ranger dans`}${C}
      <select data-dest="${esc(it.nom)}" data-id="${r.tmdb_id}" data-media="${r.media}" data-cur="${r.categorie}">${S.dests.map((c) => `<option value="${c}" ${c === r.categorie ? "selected" : ""}>${catName(c)}</option>`).join("")}</select></label>` : "";
  const actions = opts.noActions || d.decision === "fait" ? "" : `<div class="actions">
      <button class="btn small" data-fix="${esc(it.nom)}">${tr`Corriger la fiche…`}</button>${dest}
      ${d.decision === "doublon" ? `<button class="btn small" data-ignore="${esc(it.nom)}" title="${tr`Ne plus proposer cet élément (il reste où il est, rien n'est déplacé ni supprimé). Utile pour ce qu'on remet dans le dossier d'arrivée seulement pour le partager.`}">${tr`Ignorer`}</button>` : ""}
      ${canDelete ? deleteBtn(it.nom, real) : ""}
      ${canRun ? (real ? `<button class="btn small primary" data-run="${esc(it.nom)}">${tr`Valider et ranger`}</button>` : `<button class="btn small" data-test="${esc(it.nom)}" title="${tr`Copie ce seul élément pour voir le résultat. L'original reste, annulable depuis l'Historique.`}">${tr`Essayer sur cet élément`}</button>`) : ""}</div>`;
  return `<div class="item">${poster(r && r.affiche)}<div class="body">
    <div class="orig mono">${esc(it.nom)}</div><div class="title">${title}</div>
    <div class="row">${tags.join("")}</div>${detail}${actions}</div></div>`;
}
// Après un clic « Ranger » / « Essayer » : la carte disparaît tout de suite (la suivante vient sous la souris, plus de curseur bloqué),
// puis on attend la fin réelle du travail avant de relire la liste.
// `nom` : un élément, ou plusieurs (« Tout ranger »).
S.pending = new Set();
function launched(b, nom, msg, extra) {
  const noms = [].concat(nom);
  noms.forEach((x) => S.pending.add(x));
  const card = b.closest(".item, .card"); if (card && S.view === "plan") card.remove();
  if (noms.length > 1) { invalidate("plan"); render(); }
  toast(msg);
  setTimeout(refreshStatus, 250); // la pastille baisse tout de suite, pas à la fin de la copie
  const finish = async () => { noms.forEach((x) => S.pending.delete(x)); await loadPlan(); invalidate("accueil", "plan", "trier", "historique", ...extra); await refreshStatus(); render(); };
  let n = 0;
  const poll = async () => {
    n++;
    try { await refreshStatus(); } catch (e) { /* on réessaie */ }
    if ((S.status && S.status.en_cours === 0 && n >= 2) || n > 10800) return finish(); // une grosse série peut prendre des heures
    setTimeout(poll, 2000);
  };
  setTimeout(poll, 1500);
}
function bindRun(root) {
  root.querySelectorAll("[data-run]").forEach((b) => b.addEventListener("click", async () => {
    b.disabled = true;
    try { await api("/api/rangement/run", { method: "POST", body: { nom: b.dataset.run } }); launched(b, b.dataset.run, tr("Rangement lancé…"), []); }
    catch (e) { toast(e.message); b.disabled = false; }
  }));
}
function bindTest(root) {
  root.querySelectorAll("[data-test]").forEach((b) => b.addEventListener("click", async () => {
    const it = S.items.find((i) => i.nom === b.dataset.test); if (!it || !it.decision.vers) return;
    if (!confirm(tr`ESSAI sur UN seul élément (le reste de la bibliothèque n'est pas touché)\n\n${it.nom}\n→ ${it.decision.vers}\n\nL'appli va COPIER ce seul élément (l'original reste en place), même si le dossier d'arrivée est réglé sur « Déplacer ». Vous pourrez l'annuler depuis l'Historique.\n\nContinuer ?`)) return;
    b.disabled = true;
    try { await api("/api/rangement/run", { method: "POST", body: { nom: b.dataset.test, test: true } }); launched(b, b.dataset.test, tr("Essai lancé : voir l'Historique"), ["simulation"]); }
    catch (e) { toast(e.message); b.disabled = false; }
  }));
}
function bindDest(root) {
  root.querySelectorAll("[data-dest]").forEach((sel) => sel.addEventListener("change", async () => {
    if (sel.value === sel.dataset.cur) return;
    try { await api("/api/rangement/choice", { method: "POST", body: { nom: sel.dataset.dest, tmdb_id: +sel.dataset.id, media: sel.dataset.media, category: sel.value } });
      toast(tr("Destination changée : l'appli s'en souviendra")); await loadPlan(); invalidate("accueil", "plan", "trier", "simulation"); await refreshStatus(); render(); }
    catch (e) { toast(e.message); sel.value = sel.dataset.cur; }
  }));
}
function bindFix(root) { root.querySelectorAll("[data-fix]").forEach((b) => b.addEventListener("click", () => openSearch(b.dataset.fix))); }

async function vPlan(v) {
  if (!S.items.length) await loadPlan();
  const c = counts(); const order = ["ranger", "doublon", "a_trier", "attendre", "ignorer", ...(c.fait ? ["fait"] : [])];
  const real = S.status && !S.status.essai;
  try { S.ignores = (await api("/api/rangement/ignores")).ignores || []; } catch (e) { S.ignores = S.ignores || []; }
  const cote = S.ignores.length;
  if (S.filter === "cote") return vAside(v, c, order, cote);
  const list = S.items.filter((i) => decisionOf(i) === S.filter && !S.pending.has(i.nom));
  const todo = list.filter((i) => !i.en_cours);
  v.innerHTML = `<h2>${tr`Détail`} ${helpBtn("attente")}</h2><p class="lead">${tr`Ce que l'appli ferait de chaque élément arrivé. Rien n'est exécuté.`}</p>
    <div class="chips">${order.map((k) => `<button class="chip ${S.filter === k ? "on" : ""}" data-f="${k}">${k === "fait" ? tr("Rangés") : t("d_" + k)} (${c[k] || 0})</button>`).join("")}${cote ? `<button class="chip" data-f="cote">${tr`Mis de côté`} (${cote})</button>` : ""}
      ${real && S.filter === "ranger" && todo.length ? `<button class="btn small primary" id="runAll" style="margin-left:auto">${tr`Tout ranger`} (${todo.length})</button>` : ""}
      ${S.filter === "doublon" && list.length ? `<button class="btn small" id="ignAll" style="margin-left:auto" title="${tr`Ne plus proposer les doublons actuels. Rien n'est déplacé ni supprimé.`}">${tr`Ignorer tous les doublons`} (${list.length})</button>` : ""}</div>
    ${S.items.length === 0 ? `<div class="empty"><b>${tr`Rien à afficher`}</b>${tr`Lancez une analyse avec le bouton en haut à droite.`}</div>` :
      list.length === 0 ? `<div class="empty"><b>${tr`Aucun élément dans cette catégorie`}</b></div>` : list.map((i) => itemCard(i)).join("")}`;
  v.querySelectorAll("[data-f]").forEach((b) => b.addEventListener("click", () => { S.filter = b.dataset.f; vPlan(v); }));
  bindFix(v); bindRun(v); bindTest(v); bindDest(v); bindReplace(v); bindIgnore(v); bindDelete(v);
  const ia = $("#ignAll");
  if (ia) ia.onclick = async () => {
    if (!confirm(tr`Ne plus proposer ces ${list.length} doublon(s) ?\n\nRien n'est déplacé, copié ni supprimé : ils disparaissent simplement de la liste, et vous pouvez les remettre depuis « Mis de côté ».`)) return;
    ia.disabled = true;
    try { await api("/api/rangement/ignore", { method: "POST", body: { tous_les_doublons: true } }); toast(tr("Mis de côté")); await loadPlan(); invalidate("accueil", "plan"); await refreshStatus(); render(); } catch (e) { toast(e.message); ia.disabled = false; }
  };
  const ra = $("#runAll");
  if (ra) ra.onclick = async () => {
    if (!confirm(tr`Ranger les ${todo.length} élément(s) « À ranger » ? Chaque rangement pourra être annulé depuis l'Historique.`)) return;
    ra.disabled = true;
    try { await api("/api/rangement/run", { method: "POST", body: {} }); launched(ra, todo.map((i) => i.nom), tr("Rangement lancé…"), []); } catch (e) { toast(e.message); ra.disabled = false; }
  };
}

// « Supprimer » : l'élément quitte la liste ET le dossier d'arrivée. Il va dans une corbeille gardée 7 jours (rien n'est effacé tout de suite).
function deleteBtn(nom, real) {
  return real
    ? `<button class="btn small danger" data-delete="${esc(nom)}" title="${tr`Retire cet élément du dossier d'arrivée (gardé 7 jours dans une corbeille). Rien n'est touché dans la bibliothèque.`}">${tr`Supprimer`}</button>`
    : `<button class="btn small danger" disabled title="${tr`Disponible en mode Manuel ou Auto : en simulation, rien n'est supprimé.`}">${tr`Supprimer`}</button>`;
}
function bindDelete(root) {
  root.querySelectorAll("[data-delete]").forEach((b) => b.addEventListener("click", async () => {
    const nom = b.dataset.delete;
    if (!confirm(tr`Supprimer cet élément du dossier d'arrivée ?\n\n${nom}\n\nIl quitte la liste et le dossier d'arrivée : il est déplacé dans une corbeille (.kesal-corbeille) et définitivement effacé après 7 jours. Rien n'est touché dans la bibliothèque.\n\nSi le téléchargement est encore dans qBittorrent, il n'y retrouvera plus ses fichiers : retirez-le aussi de qBittorrent.`)) return;
    b.disabled = true;
    try {
      const r = await api("/api/rangement/delete", { method: "POST", body: { noms: [nom] } });
      toast(tr`Supprimé : gardé ${r.corbeille_jours} jours dans la corbeille du dossier d'arrivée`);
      await loadPlan(); invalidate("accueil", "plan", "trier"); await refreshStatus(); render();
    } catch (e) { toast(e.message); b.disabled = false; }
  }));
}

// « Ignorer » : l'élément n'est plus proposé (il reste où il est).
function bindIgnore(root) {
  root.querySelectorAll("[data-ignore]").forEach((b) => b.addEventListener("click", async () => {
    b.disabled = true;
    try { await api("/api/rangement/ignore", { method: "POST", body: { noms: [b.dataset.ignore] } }); toast(tr("Mis de côté : il ne sera plus proposé")); await loadPlan(); invalidate("accueil", "plan"); await refreshStatus(); render(); } catch (e) { toast(e.message); b.disabled = false; }
  }));
}
// Liste de ce qui a été mis de côté, avec le moyen de le remettre.
function vAside(v, c, order, cote) {
  v.innerHTML = `<h2>${tr`Détail`} ${helpBtn("attente")}</h2><p class="lead">${tr`Éléments que vous avez demandé de ne plus proposer. Ils restent où ils sont, rien n'est touché.`}</p>
    <div class="chips">${order.map((k) => `<button class="chip" data-f="${k}">${k === "fait" ? tr("Rangés") : t("d_" + k)} (${c[k] || 0})</button>`).join("")}<button class="chip on" data-f="cote">${tr`Mis de côté`} (${cote})</button></div>
    ${S.ignores.map((i) => `<div class="item"><div class="body"><div class="orig mono">${esc(i.nom)}</div>
      <div class="actions"><button class="btn small" data-unign="${esc(i.nom)}" data-entree="${esc(i.entree)}">${tr`Remettre dans la liste`}</button></div></div></div>`).join("")}`;
  v.querySelectorAll("[data-f]").forEach((b) => b.addEventListener("click", () => { S.filter = b.dataset.f; vPlan(v); }));
  v.querySelectorAll("[data-unign]").forEach((b) => b.addEventListener("click", async () => {
    b.disabled = true;
    try { await api("/api/rangement/unignore", { method: "POST", body: { nom: b.dataset.unign, entree: b.dataset.entree } }); toast(tr("Il reviendra à la prochaine analyse")); S.ignores = S.ignores.filter((x) => !(x.nom === b.dataset.unign && x.entree === b.dataset.entree)); if (!S.ignores.length) S.filter = "doublon"; vPlan(v); } catch (e) { toast(e.message); b.disabled = false; }
  }));
}

// ---------- À trier ----------
async function vSort(v) {
  if (!S.items.length) await loadPlan();
  const list = S.items.filter((i) => decisionOf(i) === "a_trier");
  v.innerHTML = `<h2>${tr`À trier`} ${helpBtn("trier")}</h2><p class="lead">${tr`Quand l'appli hésite, elle ne range pas : vous choisissez, elle retient.`}</p>
    ${list.length === 0 ? `<div class="empty"><b>${tr`Rien à trier`} 🎉</b>${tr`Tous les éléments reconnus sont sûrs.`}</div>` : ""}
    ${list.map((it) => `<div class="card"><div class="orig mono">${esc(it.nom)}</div><p style="margin:6px 0"><span class="tag warn">${esc(it.decision.raison)}</span></p>
      <div class="cands" style="padding:0">${it.candidats.slice(0, 4).map((c) => candCard(c, it.nom)).join("") || `<span class="muted">${tr`Aucune fiche proposée.`}</span>`}</div>
      <div class="actions"><button class="btn small" data-fix="${esc(it.nom)}">${tr`Chercher autre chose…`}</button>${deleteBtn(it.nom, S.status && !S.status.essai)}</div></div>`).join("")}`;
  bindFix(v); bindPick(v); bindDelete(v);
}
function candCard(c, nom) {
  const cat = c.genres.includes(10764) || c.genres.includes(10767) ? "telerealite" : c.genres.includes(99) ? "documentaire" : c.genres.includes(16) ? "dessin_anime" : c.media === "tv" ? "serie" : "film";
  return `<div class="cand">${poster(c.poster, 154)}<div style="min-width:0;flex:1"><b>${esc(c.title)}</b> <span class="muted">(${c.year || "?"})</span>
    <div><span class="tag">${c.media === "tv" ? tr("Série") : tr("Film")}</span> <span class="tag info">${catName(cat)}</span>${c.original_title && c.original_title !== c.title ? ` <span class="tag">${esc(c.original_title)}</span>` : ""}</div>
    <p>${esc(c.overview || tr("Pas de résumé."))}</p>
    <button class="btn small primary" data-pick="${esc(nom)}" data-id="${c.id}" data-media="${c.media}" data-cat="${cat}">${tr`C'est celui-ci`}</button></div></div>`;
}
function bindPick(root) {
  root.querySelectorAll("[data-pick]").forEach((b) => b.addEventListener("click", async () => {
    b.disabled = true;
    try {
      await api("/api/rangement/choice", { method: "POST", body: { nom: b.dataset.pick, tmdb_id: +b.dataset.id, media: b.dataset.media, category: b.dataset.cat } });
      toast(tr("Choix retenu : l'appli s'en souviendra")); $("#dlgSearch").close();
      await loadPlan(); invalidate("accueil", "plan", "trier"); await refreshStatus(); render();
    } catch (e) { toast(tr("Erreur : ") + e.message); b.disabled = false; }
  }));
}
function openSearch(nom) {
  const it = S.items.find((i) => i.nom === nom); if (!it) return;
  searchDialog(tr("Corriger la fiche"), it.release.title, it.release.seasons.length ? "tv" : "all", bindPick, nom);
}
/** Fenêtre de recherche TMDB ; `bind` branche les boutons « C'est celui-ci ». */
function searchDialog(titre, q, kind, bind, nom = "") {
  $("#searchTitle").textContent = titre;
  $("#searchQ").value = q;
  $("#searchKind").innerHTML = `<option value="all">${tr`Films et séries`}</option><option value="tv">${tr`Séries`}</option><option value="movie">${tr`Films`}</option>`;
  $("#searchKind").value = kind;
  $("#searchForm button").textContent = tr("Chercher");
  const run = async () => {
    $("#searchRes").innerHTML = `<p class="muted"><span class="spin"></span>${tr`Recherche…`}</p>`;
    try {
      const res = await api(`/api/rangement/tmdb/search?q=${encodeURIComponent($("#searchQ").value)}&kind=${$("#searchKind").value}`);
      $("#searchRes").innerHTML = res.length ? res.map((c) => candCard(c, nom)).join("") : `<p class="muted">${tr`Aucun résultat.`}</p>`;
      bind($("#searchRes"));
    } catch (e) { $("#searchRes").innerHTML = `<p class="muted">${tr`Erreur`}${C} ${esc(e.message)}</p>`; }
  };
  $("#searchForm").onsubmit = (e) => { e.preventDefault(); run(); };
  $("#dlgSearch").showModal(); run();
}

// ---------- Historique ----------
const fmtSize = (n) => n > 1e9 ? (n / 1e9).toFixed(2) + tr(" Go") : n > 1e6 ? (n / 1e6).toFixed(1) + tr(" Mo") : n + tr(" o");
async function vHistory(v) {
  const h = (await api("/api/rangement/history")).entrees;
  const real = S.status && !S.status.essai;
  const okNoms = new Set(h.filter((e) => e.statut === "fait").map((e) => e.nom));
  const resolved = (e) => e.statut === "erreur" && okNoms.has(e.nom);
  v.innerHTML = `<h2>${tr`Historique`} ${helpBtn("historique")}</h2><p class="lead">${tr`Chaque rangement : avant → après, avec un bouton pour l'annuler.`}</p>
  ${h.length === 0 ? `<div class="empty"><b>${tr`Aucun rangement pour l'instant`}</b>${tr`En mode essai à blanc, rien n'est exécuté, donc rien n'est écrit ici.`}</div>` :
    h.map((e) => `<div class="card"><div class="row" style="display:flex;gap:6px;align-items:center;flex-wrap:wrap">
      <span class="tag ${e.statut === "fait" || resolved(e) ? "ok" : e.statut === "erreur" ? "bad" : ""}">${e.statut === "fait" ? ((e.remplaces || []).length ? tr("Remplacé") : tr("Rangé")) : resolved(e) ? tr("Erreur résolue") : e.statut === "erreur" ? tr("Erreur") : tr("Annulé")}</span>
      <b>${esc(e.titre)}</b>${e.categorie ? `<span class="tag info">${catName(e.categorie)}</span>` : ""}
      <span class="muted">${new Date(e.t * 1000).toLocaleString(LANG)}</span>${e.taille_totale ? `<span class="muted">· ${fmtSize(e.taille_totale)}</span>` : ""}
      ${e.fichiers[0] ? `<span class="tag">${esc(e.fichiers[0].methode)}</span>` : ""}</div>
      <div class="mono muted" style="margin-top:6px">${esc(e.nom)}</div><div class="mono" style="margin-top:2px">→ ${esc(e.vers)}</div>
      ${e.motif ? `<div class="path">${esc(e.motif)}</div>` : ""}
      ${e.statut === "fait" && (e.remplaces || []).length ? `<details class="ren"><summary>${tr`Ancienne version gardée en corbeille jusqu'au`} ${new Date((e.t + 7 * 86400) * 1000).toLocaleDateString(LANG)}</summary>${e.remplaces.map((x) => `<div class="mono">${esc(x.origine)}</div>`).join("")}</details>` : ""}
      <div class="actions">${e.statut === "fait" ? `<button class="btn small danger" data-undo="${esc(e.id)}">${tr`Annuler ce rangement`}</button>` : ""}
      ${e.statut === "erreur" && real && !resolved(e) ? `<button class="btn small" data-run="${esc(e.nom)}">${tr`Réessayer`}</button>` : ""}</div></div>`).join("")}`;
  v.querySelectorAll("[data-undo]").forEach((b) => b.addEventListener("click", async () => {
    const entry = h.find((e) => e.id === b.dataset.undo) || {};
    if (!confirm((entry.remplaces || []).length ? tr("Annuler ce remplacement ? La nouvelle version est retirée de la bibliothèque et l'ancienne revient à sa place. En mode Auto, l'appli ne refera pas ce remplacement toute seule.") : tr("Annuler ce rangement ? Les fichiers rangés par l'appli seront retirés de la bibliothèque. L'original dans le dossier d'arrivée n'est pas touché (s'il n'y est plus, l'appli vous préviendra avant de retirer quoi que ce soit)."))) return;
    const undo = async (corbeille) => {
      await api("/api/rangement/undo", { method: "POST", body: { id: b.dataset.undo, corbeille } });
      toast(corbeille ? tr("Rangement annulé, copie gardée 7 jours dans la corbeille") : tr("Rangement annulé")); invalidate("accueil", "plan"); vHistory(v);
    };
    try {
      try { await undo(false); } catch (e) {
        // 409 : l'original a été supprimé depuis, la bibliothèque a la seule copie
        if (e.status !== 409) throw e;
        if (confirm(tr("Attention : l'original n'est plus dans le dossier d'arrivée (téléchargement supprimé ?). La copie de la bibliothèque est la seule qui reste.\n\nLa retirer quand même ? Elle sera gardée 7 jours dans la corbeille de la bibliothèque (dossier .kesal-corbeille), puis effacée pour de bon."))) await undo(true);
      }
    } catch (e) { toast(tr("Annulation refusée : ") + e.message); }
  }));
  bindRun(v);
}

// ---------- Mise en ordre : une série = un dossier, nommé comme sur TMDB ----------
const base = (p) => String(p).split(/[\\/]/).pop();
const RG = [
  ["double", tr("Plusieurs dossiers pour la même série"), tr("Ils sont réunis en un seul.")],
  ["saison", tr("Saisons posées seules"), tr("Chacune va dans le dossier de sa série, où la prochaine saison la rejoindra.")],
  ["nom", tr("Dossiers à renommer"), tr("Le dossier prend le titre et l'année de TMDB. Ce qu'il contient ne change pas.")],
  ["doute", tr("À regarder de plus près"), tr("Une proposition, mais quelque chose ne colle pas : à accepter une par une.")],
];
function rgRow(g, real) {
  const x = g.groupe, d = x.deplacements;
  const mot = { nom: tr("Renommer"), double: tr("Réunir"), saison: tr("Ranger"), doute: tr("Accepter") };
  const go = real ? `<button class="btn small" data-rg="${esc(x.id)}">${mot[x.genre]}</button>` : "";
  const simple = d.length === 1 && !x.raison;
  const head = simple ? `<span class="mono muted">${esc(base(d[0].de))}</span><br>→ <b>${esc(base(x.dossier))}</b>${x.genre === "saison" ? `<span class="muted">/</span>` : ""}` : `<b>${esc(base(x.dossier))}</b>`;
  return `<div class="rgrow"><div style="min-width:0;flex:1">${head}${x.raison ? `<div style="margin:4px 0"><span class="tag warn" style="white-space:normal">${esc(x.raison)}</span></div>` : ""}${simple ? "" : `<pre class="mono tree">${esc(g.arbre)}</pre>`}</div>${go}</div>`;
}
async function vRegroup(v) {
  const r = await api("/api/rangement/regroup");
  const real = !r.essai;
  const of = (k) => r.groupes.filter((g) => g.groupe.genre === k);
  const ouverts = new Set([...v.querySelectorAll("details[data-rgk][open]")].map((e) => e.dataset.rgk));
  const section = ([k, titre, aide]) => {
    const l = of(k); if (!l.length) return "";
    return `<details class="card" data-rgk="${k}" ${ouverts.has(k) || (!ouverts.size && k === "double") ? "open" : ""}><summary><b>${titre}</b> <span class="tag info">${l.length}</span></summary>
      <p class="muted">${aide}</p>
      ${real && k !== "doute" && l.length > 1 ? `<div class="actions" style="margin-bottom:10px"><button class="btn small primary" data-rgall="${k}">${tr`Tout corriger`} (${l.length})</button></div>` : ""}
      ${l.map((g) => rgRow(g, real)).join("")}</details>`;
  };
  const journal = r.journal || [], faits = journal.filter((t) => t.statut === "fait").map((t) => t.id);
  v.innerHTML = `<h2>${tr`Mettre mes séries en ordre`} ${helpBtn("regroupement")}</h2>
    <p class="lead">${tr`Une série, un seul dossier, nommé comme sur TMDB`}${C} <span class="mono">${tr`Les Griffin`} (1999)/</span>. ${tr`C'est ce que Plex et Jellyfin reconnaissent le mieux, et l'appli y range ensuite les nouvelles saisons. L'analyse ne change rien : vous acceptez ce que vous voulez, et tout s'annule.`}</p>
    <div class="actions" style="margin-bottom:12px"><input id="rgF" placeholder="${tr`Une seule série (facultatif)…`}" value="${esc(r.filtre || "")}" style="flex:1;width:auto;min-width:200px">
      <button class="btn primary" id="rgGo" type="button" ${r.en_cours ? "disabled" : ""}>${r.en_cours ? `<span class="spin"></span>${r.total ? tr`Analyse… ${r.fait}/${r.total}` : tr("Analyse…")}` : tr("Analyser mes séries")}</button></div>
    ${!real ? `<p class="muted">${tr`Mode simulation : on peut analyser et regarder, mais rien ne sera déplacé. Passez en Manuel pour corriger.`}</p>` : ""}
    ${r.pret ? `<p>${r.groupes.length ? `<b>${r.groupes.length}</b> ${tr`série(s) à corriger`} · ` : `<b>${tr`Rien à corriger`}</b> · `}${tr`${r.en_ordre} déjà en ordre`}${r.ecartes.length ? ` · ${tr`${r.ecartes.length} non reconnue(s)`}` : ""}</p>
    ${RG.map(section).join("")}
    ${r.ecartes.length ? `<details class="card" data-rgk="ecartes" ${ouverts.has("ecartes") ? "open" : ""}><summary><b>${tr`Non reconnues`}</b> <span class="tag">${r.ecartes.length}</span></summary>${r.ecartes.map((e) => `<div class="rgrow"><div style="min-width:0;flex:1"><span class="mono">${esc(base(e.chemin))}</span><br><span class="muted">${esc(e.raison)}</span></div>${e.titre ? `<button class="btn small" data-rgfix="${esc(base(e.chemin))}" data-q="${esc(e.titre)}">${tr`Choisir la série…`}</button>` : ""}</div>`).join("")}</details>` : ""}` : ""}
    ${journal.length ? `<details class="card" data-rgk="fait" ${ouverts.has("fait") ? "open" : ""}><summary><b>${tr`Déjà fait`}</b> <span class="tag">${journal.length}</span></summary>${faits.length > 1 ? `<div class="actions" style="margin:10px 0"><button class="btn small danger" data-rgundoall>${tr`Tout annuler`} (${faits.length})</button></div>` : ""}${journal.map((t) => `<div class="rgrow"><div style="min-width:0;flex:1"><b>${esc(t.titre)}</b> <span class="muted">${new Date(t.t * 1000).toLocaleString(LANG)}${t.statut === "fait" ? "" : " · " + tr("Annulé")}</span>
      <details class="ren"><summary>${tr`Détail`}</summary>${t.paires.map((p) => `<div class="mono">${esc(p.de)}<br>→ ${esc(p.vers)}</div>`).join("")}</details></div>
      ${t.statut === "fait" ? `<button class="btn small danger" data-rgundo="${esc(t.id)}">${tr`Annuler`}</button>` : ""}</div>`).join("")}</details>` : ""}`;
  const changed = () => { invalidate("accueil", "bibliotheque", "plan", "historique"); vRegroup(v); };
  $("#rgGo", v).addEventListener("click", async () => {
    try { await api("/api/rangement/regroup/scan", { method: "POST", body: { filtre: $("#rgF", v).value } }); } catch (e) { toast(e.message); return; }
    vRegroup(v);
  });
  if (r.en_cours) setTimeout(() => { if (S.view === "regroupement") vRegroup(v); else dirty.add("regroupement"); }, 1500);
  const avis = tr("Rien n'est supprimé, et chaque série s'annule d'un clic. Plex ou Jellyfin reliront ces dossiers : l'historique de lecture peut être perdu pour certains épisodes.");
  const go = async (b, ids, question) => {
    if (!confirm(question + "\n\n" + avis)) return;
    b.disabled = true; b.textContent = tr("En cours…");
    try {
      const x = await api("/api/rangement/regroup/apply", { method: "POST", body: { ids } });
      toast(x.erreurs.length ? tr`${x.faits} corrigée(s), ${x.erreurs.length} refusée(s) : voir le Journal` : tr`${x.faits} série(s) en ordre`);
    } catch (e) { toast(tr("Refusé : ") + e.message); }
    changed();
  };
  v.querySelectorAll("[data-rg]").forEach((b) => b.addEventListener("click", () => {
    const g = r.groupes.find((x) => x.groupe.id === b.dataset.rg);
    go(b, [b.dataset.rg], tr`Mettre « ${base(g.groupe.dossier)} » en ordre ?`);
  }));
  v.querySelectorAll("[data-rgall]").forEach((b) => b.addEventListener("click", () => {
    const ids = of(b.dataset.rgall).map((g) => g.groupe.id);
    go(b, ids, tr`Mettre ${ids.length} séries en ordre d'un coup ? Mieux vaut d'abord en essayer une seule, et regarder le résultat dans votre serveur de médias.`);
  }));
  v.querySelectorAll("[data-rgfix]").forEach((b) => b.addEventListener("click", () => searchDialog(tr("Choisir la série"), b.dataset.q, "tv", (root) => {
    root.querySelectorAll("[data-pick]").forEach((p) => p.addEventListener("click", async () => {
      p.disabled = true;
      try { await api("/api/rangement/regroup/choice", { method: "POST", body: { nom: b.dataset.rgfix, tmdb_id: +p.dataset.id } }); toast(tr("Choix retenu : l'appli s'en souviendra")); $("#dlgSearch").close(); changed(); }
      catch (e) { toast(tr("Erreur : ") + e.message); p.disabled = false; }
    }));
  })));
  const undo = async (b, ids) => {
    if (!confirm(tr("Remettre les dossiers à leur place et à leur nom d'origine ?") + (ids.length > 1 ? ` (${ids.length})` : ""))) return;
    b.disabled = true;
    try {
      const x = await api("/api/rangement/regroup/undo", { method: "POST", body: { ids } });
      toast(x.erreurs.length ? tr`${x.faits} annulée(s), ${x.erreurs.length} refusée(s) : voir le Journal` : tr("Annulé"));
    } catch (e) { toast(tr("Annulation refusée : ") + e.message); }
    changed();
  };
  v.querySelectorAll("[data-rgundo]").forEach((b) => b.addEventListener("click", () => undo(b, [b.dataset.rgundo])));
  v.querySelectorAll("[data-rgundoall]").forEach((b) => b.addEventListener("click", () => undo(b, faits)));
}

// ---------- Bibliothèque ----------
async function vLibrary(v, cached) {
  let lib; if (cached && S.lib) lib = S.lib; else { try { lib = await api("/api/rangement/library"); } catch (e) { lib = { pret: false }; } S.lib = lib; }
  if (!lib.pret) { v.innerHTML = `<h2>${tr`Bibliothèque`}</h2><div class="empty"><b>${tr`Pas encore lue`}</b>${tr`La bibliothèque est lue pendant l'analyse. Lancez-en une.`}</div>`; return; }
  const q = (S.libq || "").toLowerCase();
  let html = `<h2>${tr`Bibliothèque`} ${helpBtn("bibliotheque")}</h2><p class="lead">${tr`Ce que l'appli a compris de vos dossiers existants (${lib.films} films connus pour les doublons).`}</p>
    <label class="field"><input id="libq" placeholder="${tr`Filtrer par titre…`}" value="${esc(S.libq || "")}"></label>`;
  const films = (lib.liste_films || []).filter((f) => !q || (f.nom + f.titre).toLowerCase().includes(q));
  const MAXF = 300;
  html += `<h3>${tr`Films`} <span class="muted">(${q ? films.length + " sur " + lib.films : lib.films})</span></h3>` + (lib.films === 0
    ? `<p class="muted">${tr`Aucun film trouvé (dossiers de films non montés sur cette machine ?).`}</p>`
    : `<div class="card" style="padding:0;overflow:auto"><table><thead><tr><th>${tr`Fichier ou dossier`}</th><th>${tr`Titre lu`}</th><th>${tr`Année`}</th><th>${tr`Dans`}</th></tr></thead><tbody>
      ${films.slice(0, MAXF).map((f) => `<tr><td class="mono">${esc(f.nom)}</td><td>${esc(f.titre)}</td><td>${f.annee || `<span class="muted">?</span>`}</td><td class="muted">${esc(f.dossier)}</td></tr>`).join("")}</tbody></table></div>
      ${films.length > MAXF ? `<p class="muted">… ${films.length - MAXF} ${tr`autres. Tapez dans « Filtrer par titre » pour les trouver.`}</p>` : ""}`);
  for (const [cat, rows] of Object.entries(lib.categories)) {
    const f = rows.filter((r) => !q || (r.nom + r.titre).toLowerCase().includes(q));
    if (!rows.length) { html += `<h3>${esc(tr(cat))} <span class="muted">— ${tr`vide ou non montée sur cette machine`}</span></h3>`; continue; }
    const sus = f.filter((r) => r.suspect && !r.integrale).length;
    html += `<h3>${esc(tr(cat))} <span class="muted">(${f.length})</span> ${sus ? `<span class="tag warn">${sus} ${tr`sans saison détectée`}</span>` : ""}</h3>
      <div class="card" style="padding:0;overflow:auto"><table><thead><tr><th>${tr`Dossier`}</th><th>${tr`Titre lu`}</th><th>${tr`Saisons`}</th><th>${tr`Vidéos`}</th></tr></thead><tbody>
      ${f.map((r) => `<tr><td class="mono">${esc(r.nom)}</td><td>${esc(r.titre)}${r.annee ? ` <span class="muted">(${r.annee})</span>` : ""}</td>
      <td>${r.saisons.length ? r.saisons.join(", ") : (r.integrale ? tr("intégrale") : `<span class="tag warn">?</span>`)}</td><td>${r.videos}</td></tr>`).join("")}</tbody></table></div>`;
  }
  v.innerHTML = html;
  const box = $("#libq");
  if (S.libFocus) { box.focus(); box.setSelectionRange(box.value.length, box.value.length); }
  box.addEventListener("input", (e) => { S.libq = e.target.value; S.libFocus = true; clearTimeout(S.lt); S.lt = setTimeout(() => vLibrary(v, true), 150); });
  box.addEventListener("blur", () => { S.libFocus = false; });
}

// ---------- Journal / À propos ----------
async function vLog(v) {
  const l = (await api("/api/rangement/log")).lignes;
  v.innerHTML = `<h2>${tr`Journal`}</h2><p class="lead">${tr`Ce que fait l'appli, en détail (pour comprendre un souci).`}</p><div class="card log">${l.length ? l.map((x) => `<div class="${x.niveau}">${new Date(x.t * 1000).toLocaleTimeString(LANG)} · ${esc(x.msg)}</div>`).join("") : `<span class='muted'>${tr`Vide`}.</span>`}</div>`;
}
function vAbout(v) {
  v.innerHTML = `<h2>${tr`À propos`}</h2><div class="card"><b>kesal-findarr</b> ${S.status ? "v" + esc(S.status.version) : ""}<p>${tr`Range automatiquement ce que vous téléchargez (films, séries, dessins animés, émissions, documentaires, spectacles) au bon endroit de votre bibliothèque, avec les titres de TMDB dans votre langue. Logiciel libre.`}</p></div>
  <div class="card"><a href="https://www.themoviedb.org" target="_blank" rel="noopener"><img class="tmdb-about" src="/tmdb-logo.svg" alt="TMDB"></a><p>This application uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB.<br><i>${tr`Cette application utilise TMDB et les API TMDB, mais n'est ni approuvée, ni certifiée, ni validée par TMDB.`}</i></p>
  <p class="muted">${tr`Les titres, résumés et affiches viennent de`} <a href="https://www.themoviedb.org" target="_blank" rel="noopener">themoviedb.org</a>. ${tr`L'API TMDB est gratuite pour un usage non commercial : cette appli doit rester gratuite et ne pas servir à faire de l'argent.`}</p></div>`;
}

// ---------- aide ----------
let helpLoaded = false;
async function openHelp(anchor) {
  $("#helpTitle").textContent = t("help_title");
  if (!helpLoaded) {
    const html = await (await fetch("/api/rangement/help?lang=" + LANG)).text();
    $("#helpBody").innerHTML = html;
    const toc = [...$("#helpBody").querySelectorAll("h3[id]")];
    $("#helpToc").innerHTML = toc.map((h) => `<a href="#" data-a="${h.id}">${esc(h.textContent)}</a>`).join("");
    $("#helpToc").querySelectorAll("a").forEach((a) => a.onclick = (e) => { e.preventDefault(); scrollHelp(a.dataset.a); });
    helpLoaded = true;
  }
  if (!$("#dlgHelp").open) $("#dlgHelp").showModal();
  scrollHelp(anchor || "debut");
}
function scrollHelp(id) { const el = $("#helpBody").querySelector("#" + CSS.escape(id)); if (el) $("#helpBody").scrollTo({ top: el.offsetTop - 8 }); }

Object.assign(VIEWS, { accueil: vHome, simulation: vSim, plan: vPlan, trier: vSort, historique: vHistory, bibliotheque: vLibrary, regroupement: vRegroup, journal: vLog, apropos: vAbout });

// ---------- démarrage ----------
// Bulle d'aide des « ? » : au survol, au clavier ou au toucher ; aucun changement de page.
const tipEl = document.createElement("div"); tipEl.id = "tip"; tipEl.setAttribute("role", "tooltip"); tipEl.hidden = true; document.body.appendChild(tipEl);
let tipPin = null;
function showTip(btn, pinned) {
  const a = btn.dataset.tipFor; tipEl.innerHTML = esc(TIPS[a] || tr("Pas d'aide pour ce réglage.")) + `<a href="#" data-help="${esc(a)}" class="tip-more">${tr`En savoir plus`}</a>`;
  tipEl.hidden = false; const r = btn.getBoundingClientRect(), tw = tipEl.offsetWidth, th = tipEl.offsetHeight;
  let x = Math.min(Math.max(8, r.left + r.width / 2 - tw / 2), window.innerWidth - tw - 8), y = r.bottom + 8;
  if (y + th > window.innerHeight - 8) y = Math.max(8, r.top - th - 8);
  tipEl.style.left = x + "px"; tipEl.style.top = y + "px"; tipPin = pinned ? btn : null;
}
function hideTip() { tipEl.hidden = true; tipPin = null; }
document.addEventListener("mouseover", (e) => { const b = e.target.closest && e.target.closest("[data-tip-for]"); if (b && !tipPin) showTip(b, false); else if (!b && !tipPin && !e.target.closest("#tip")) hideTip(); });
document.addEventListener("focusin", (e) => { const b = e.target.closest && e.target.closest("[data-tip-for]"); if (b) showTip(b, false); });
document.addEventListener("focusout", () => { if (!tipPin) hideTip(); });
document.addEventListener("keydown", (e) => { if (e.key === "Escape") hideTip(); });
document.addEventListener("scroll", () => { if (!tipEl.hidden && !tipPin) hideTip(); }, true);
document.addEventListener("click", (e) => {
  const tb = e.target.closest("[data-tip-for]");
  if (tb) { e.preventDefault(); if (tipPin === tb) hideTip(); else showTip(tb, true); return; }
  if (tipPin && !e.target.closest("#tip")) hideTip();
  const more = e.target.closest(".tip-more"); if (more) { hideTip(); }
});
document.addEventListener("click", (e) => {
  const h = e.target.closest("[data-help]"); if (h) { e.preventDefault(); openHelp(h.dataset.help); }
  const c = e.target.closest("[data-close]"); if (c) c.closest("dialog").close();
});
$("#btnHelp").onclick = () => openHelp("debut");
$("#modeSw").addEventListener("click", (e) => { const b = e.target.closest("[data-mode]"); if (b) setMode(b.dataset.mode); });
$("#btnScan").onclick = async () => {
  try { await api("/api/rangement/scan", { method: "POST" }); wasScanning = true; await refreshStatus(); } catch (e) { toast(tr("Erreur : ") + e.message); }
};
window.addEventListener("hashchange", route);
// Dans l'appli, changer d'onglet ici n'ajoute rien à l'historique du navigateur : un seul « Retour » suffit pour quitter le Rangement.
if (EMBED) document.addEventListener("click", (e) => {
  const a = e.target.closest && e.target.closest('a[href^="#/"]');
  if (!a || e.defaultPrevented || a.hasAttribute("data-app-settings") || a.getAttribute("href") === "#/reglages") return;
  e.preventDefault();
  location.replace(a.getAttribute("href"));
});
// « Réglages » ouvre les réglages de l'appli, à la partie Rangement (un seul endroit pour tout régler).
document.addEventListener("click", (e) => {
  const a = e.target.closest && e.target.closest('a[href="#/reglages"]');
  if (!a) return;
  e.preventDefault();
  if (EMBED) toParent({ goto: "settings" }); else location.href = "/#settings";
});
(async () => { await refreshStatus(); await loadPlan(); route(); setInterval(tick, 2000); setTimeout(prewarm, 400); })();
