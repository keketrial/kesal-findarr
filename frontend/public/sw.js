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

// Toucher la notification : revient sur l'appli déjà ouverte, sinon l'ouvre.
self.addEventListener('notificationclick', e => {
  e.notification.close();
  const url = new URL((e.notification.data && e.notification.data.url) || '/', self.location.origin).href;
  e.waitUntil(self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then(list => {
    const open = list.find(c => 'focus' in c);
    if (!open) return self.clients.openWindow(url);
    return open.focus().then(c => (c && c.navigate && c.url !== url ? c.navigate(url).catch(() => c) : c));
  }));
});
