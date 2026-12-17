// « Ma liste » des invités : les titres qu'ils veulent garder pour plus tard. Un invité n'a pas de compte Plex dans l'appli
// (la watchlist Plex est celle du propriétaire) : chacun a donc sa liste ici, qu'il est seul à voir. Conservé dans /data/mylist.json,
// rangé par identifiant d'invité ; la liste d'un invité supprimé est effacée avec lui.
const fs = require('fs');
const path = require('path');

const MAX = 200; // titres par invité

function createMyList({ file = process.env.MYLIST_FILE || '/data/mylist.json' } = {}) {
  let data = {};
  try { data = JSON.parse(fs.readFileSync(file, 'utf8')); } catch (e) { /* première fois */ }
  if (!data || typeof data !== 'object' || Array.isArray(data)) data = {};

  const save = () => {
    try {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, JSON.stringify(data));
    } catch (e) { console.error('ma liste : écriture impossible', e.message); }
  };
  const same = (a, b) => a.type === b.type && a.tmdbId === b.tmdbId;

  return {
    MAX,
    list: guestId => (Object.prototype.hasOwnProperty.call(data, guestId) ? data[guestId] : []),
    // it : { type, tmdbId, title, year, poster } déjà validés → { ok } | { duplicate } | { full }
    add(guestId, it) {
      const list = this.list(guestId);
      if (list.some(x => same(x, it))) return { duplicate: true };
      if (list.length >= MAX) return { full: true };
      data[guestId] = [{ type: it.type, tmdbId: it.tmdbId, title: it.title, year: it.year, poster: it.poster, at: new Date().toISOString() }, ...list];
      save();
      return { ok: true };
    },
    remove(guestId, type, tmdbId) {
      const list = this.list(guestId);
      const next = list.filter(x => !same(x, { type, tmdbId }));
      if (next.length === list.length) return false;
      data[guestId] = next;
      save();
      return true;
    },
    // Invité supprimé : sa liste part avec lui.
    forget(guestId) { if (Object.prototype.hasOwnProperty.call(data, guestId)) { delete data[guestId]; save(); } },
    // Au démarrage : listes d'invités qui n'existent plus (fichier d'accès recréé…).
    prune(validIds) {
      const ok = new Set(validIds);
      const gone = Object.keys(data).filter(id => !ok.has(id));
      gone.forEach(id => delete data[id]);
      if (gone.length) save();
    }
  };
}

module.exports = { createMyList };
