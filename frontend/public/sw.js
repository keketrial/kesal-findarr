/* Reçoit les notifications, même quand l'appli est fermée. Il ne garde aucune page en cache. */
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', e => e.waitUntil(self.clients.claim()));

self.addEventListener('push', e => {
  let n = {};
  try { n = e.data ? e.data.json() : {}; } catch (x) { n = { body: e.data.text() }; }
  e.waitUntil(self.registration.showNotification(n.title || 'kesal-findarr', {
    body: n.body || '', icon: '/icon-192.png', badge: '/badge.png', data: { url: n.url || '/' },
  }));
});

// Demande à l'appli ouverte de montrer un écran ; faux si elle ne répond pas (page d'une ancienne version).
const show = (client, hash) => new Promise(done => {
  const ch = new MessageChannel();
  const late = setTimeout(() => done(false), 1500);
  ch.port1.onmessage = () => { clearTimeout(late); done(true); };
  client.postMessage({ findarrOpen: hash }, [ch.port2]);
});

// Toucher la notification : revient sur l'appli déjà ouverte, sinon l'ouvre. L'adresse d'une page ne dit pas l'écran affiché
// (elle reste celle de l'ouverture), et le Rangement est un cadre dans la page : on parle donc à l'appli elle-même.
self.addEventListener('notificationclick', e => {
  e.notification.close();
  const url = new URL((e.notification.data && e.notification.data.url) || '/', self.location.origin);
  e.waitUntil(self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then(async list => {
    const open = list.find(c => c.frameType !== 'nested' && new URL(c.url).pathname === '/');
    if (!open) return self.clients.openWindow(url.href);
    const c = (await open.focus().catch(() => null)) || open;
    if (await show(c, url.hash || '#search')) return c;
    return c.navigate ? c.navigate(url.href).catch(() => c) : c;
  }));
});
