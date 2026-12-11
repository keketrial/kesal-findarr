// Historique des envois à qBittorrent (manuels et automatiques), conservé dans /data.
const fs = require('fs');
const path = require('path');

const MAX = 500;

function createHistory(file = process.env.HISTORY_FILE || '/data/history.json') {
  let items = [];
  try { items = JSON.parse(fs.readFileSync(file, 'utf8')); } catch (e) { /* première fois */ }
  if (!Array.isArray(items)) items = [];

  const save = () => {
    try {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, JSON.stringify(items));
    } catch (e) { console.error('historique : écriture impossible', e.message); }
  };

  return {
    // { name, source: 'manuel' | 'auto', status: 'added' | 'duplicate', size, label }
    add(entry) {
      items.unshift({ t: new Date().toISOString(), ...entry });
      items = items.slice(0, MAX);
      save();
    },
    list: () => items
  };
}

module.exports = { createHistory };
