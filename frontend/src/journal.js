// Journal des sessions (⚙️ Réglages, désactivé par défaut) : les boutons touchés, les écrans ouverts, les messages et les erreurs.
// Gardé sur le serveur de l'appli. Ce qui est tapé au clavier n'est jamais noté.
import axios from 'axios';

let on = false, started = false, queue = [], timer = null;

const flush = () => {
  clearTimeout(timer); timer = null;
  if (!queue.length) return;
  const now = Date.now(), events = queue.map(e => ({ ago: now - e.at, k: e.k, d: e.d }));
  queue = [];
  // keepalive : part même si la page se ferme
  fetch('/api/journal', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ events }), keepalive: true }).catch(() => {});
};

export const log = (k, d) => {
  if (!on) return;
  queue.push({ at: Date.now(), k, d: String(d).slice(0, 300) });
  if (queue.length >= 100) flush(); else if (!timer) timer = setTimeout(flush, 2000);
};

const text = el => (el.getAttribute('aria-label') || el.innerText || el.title || '').replace(/\s+/g, ' ').trim().slice(0, 80);
const onClick = e => {
  const el = e.target.closest && e.target.closest('button, a, summary, label, select, [role="button"]');
  if (el) log('clic', `« ${el.tagName === 'SELECT' ? 'liste' : text(el) || el.className || el.tagName} »`);
};

// Appelé à chaque lecture des réglages : ne s'installe qu'une fois, et se tait dès que c'est coupé.
export const setJournal = want => {
  if (on && !want) flush();
  const begins = want && !on;
  on = want;
  if (begins && !started) {
    started = true;
    document.addEventListener('click', onClick, true);
    window.addEventListener('error', e => log('erreur page', `${e.message} (${String(e.filename || '').split('/').pop()}:${e.lineno})`));
    window.addEventListener('unhandledrejection', e => log('erreur page', (e.reason && e.reason.message) || e.reason));
    document.addEventListener('visibilitychange', () => { log('page', document.hidden ? 'cachée' : 'visible'); if (document.hidden) flush(); });
    window.addEventListener('pagehide', flush);
    axios.interceptors.response.use(r => r, e => {
      log('erreur serveur', `${(e.config?.method || '').toUpperCase()} ${String(e.config?.url || '').split('?')[0]} → ${e.response?.status || 'pas de réponse'} ${e.response?.data?.error || e.message}`);
      return Promise.reject(e);
    });
  }
  if (begins) log('page', `ouverte ${window.location.hash || '#'} · ${window.innerWidth}×${window.innerHeight}${window.matchMedia('(display-mode: standalone)').matches ? ' · appli installée' : ''}`);
};
