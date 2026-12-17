// Demandes des invités : « j'aimerais voir ce titre ». Un invité qui ne peut pas télécharger envoie une demande ; le propriétaire
// la voit dans l'onglet Demandes et la traite. Une demande en attente par titre : si un deuxième invité demande le même titre,
// il s'ajoute à la demande au lieu d'en créer une autre. Conservé dans /data/requests.json.
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');

const MAX = 500;            // demandes gardées (les plus récentes)
const MAX_PENDING = 20;     // demandes en attente par invité
const STATUS = ['pending', 'done', 'declined'];

function createRequests({ file = process.env.REQUESTS_FILE || '/data/requests.json' } = {}) {
  let items = [];
  try { items = JSON.parse(fs.readFileSync(file, 'utf8')); } catch (e) { /* première fois */ }
  if (!Array.isArray(items)) items = [];

  const save = () => {
    try {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, JSON.stringify(items));
    } catch (e) { console.error('demandes : écriture impossible', e.message); }
  };
  const pendingOf = guestId => items.filter(r => r.status === 'pending' && r.by.some(b => b.id === guestId)).length;

  return {
    STATUS, MAX_PENDING,
    list: () => items,
    pendingCount: () => items.filter(r => r.status === 'pending').length,
    // Les demandes d'un invité, avec ce qu'il a écrit et l'état actuel.
    mine: guestId => items.filter(r => r.by.some(b => b.id === guestId)).map(r => {
      const b = r.by.find(x => x.id === guestId);
      return { id: r.id, type: r.type, tmdbId: r.tmdbId, title: r.title, year: r.year, poster: r.poster, status: r.status, note: b.note, at: b.at };
    }),
    // it : { type, tmdbId, title, year, poster, note } déjà validés ; guest : { id, name }.
    // → { request, duplicate } ou { full: true } si l'invité a déjà trop de demandes en attente.
    add(it, guest) {
      const at = new Date().toISOString();
      const mine = { id: guest.id, name: guest.name, note: it.note || '', at };
      const open = items.find(r => r.status === 'pending' && r.type === it.type && r.tmdbId === it.tmdbId);
      if (open && open.by.some(b => b.id === guest.id)) return { request: open, duplicate: true };
      if (pendingOf(guest.id) >= MAX_PENDING) return { full: true };
      let request = open;
      if (open) { open.by.push(mine); open.updated = at; }
      else {
        request = { id: crypto.randomBytes(6).toString('hex'), type: it.type, tmdbId: it.tmdbId, title: it.title, year: it.year, poster: it.poster, status: 'pending', at, updated: at, by: [mine] };
        items.unshift(request);
        items = items.slice(0, MAX);
      }
      save();
      return { request, duplicate: false };
    },
    setStatus(id, status) {
      const r = items.find(x => x.id === id);
      if (!r || !STATUS.includes(status)) return null;
      r.status = status; r.updated = new Date().toISOString();
      save();
      return r;
    },
    remove(id) {
      const n = items.length;
      items = items.filter(x => x.id !== id);
      if (items.length !== n) save();
      return items.length !== n;
    }
  };
}

module.exports = { createRequests };
