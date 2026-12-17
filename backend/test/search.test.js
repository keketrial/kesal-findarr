const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');

// La recherche après « Chercher » : les titres ET les acteurs (ceux que les suggestions proposent déjà pendant la frappe).
test('serveur : /api/tmdb/search renvoie aussi les personnes, et survit à un échec de leur recherche', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'search-'));
  Object.assign(process.env, {
    CONFIG_FILE: path.join(dir, 'config.json'), AUTH_FILE: path.join(dir, 'auth.json'),
    WATCH_FILE: path.join(dir, 'watch.json'), HISTORY_FILE: path.join(dir, 'history.json'), ALERTS_FILE: path.join(dir, 'alerts.json'),
    REQUESTS_FILE: path.join(dir, 'requests.json'), MYLIST_FILE: path.join(dir, 'mylist.json'), STATIC_DIR: dir, TMDB_KEY: 'cle-test'
  });
  process.env.AUTH = 'off';
  const axios = require('axios');
  const calls = [];
  let personFails = false;
  axios.get = async (url, opts) => {
    calls.push(url.replace('https://api.themoviedb.org/3', ''));
    if (url.endsWith('/search/multi')) return { data: { results: [{ id: 5, media_type: 'movie', title: 'Tom Hanks : le documentaire', release_date: '2020-01-01', poster_path: '/a.jpg' }] } };
    if (url.endsWith('/search/person')) {
      if (personFails) throw new Error('TMDB en panne');
      return { data: { results: [{ id: 31, name: 'Tom Hanks', popularity: 10, profile_path: '/h.jpg', known_for: [{ title: 'Forrest Gump' }, { title: 'Big' }] }, { id: 32, name: 'Sans photo', popularity: 9, profile_path: null, known_for: [{ title: 'X' }] }] } };
    }
    throw new Error('appel inattendu ' + url);
  };
  const app = require('../server');
  const server = await new Promise(r => { const s = app.listen(0, () => r(s)); });
  const get = async q => (await fetch(`http://127.0.0.1:${server.address().port}/api/tmdb/search?q=${encodeURIComponent(q)}`)).json();
  try {
    const r = await get('Tom Hanks');
    assert.deepStrictEqual(r.results.map(x => x.title), ['Tom Hanks : le documentaire']);
    assert.deepStrictEqual(r.people.map(x => [x.id, x.name, x.known]), [[31, 'Tom Hanks', 'Forrest Gump, Big']]);
    assert.strictEqual(r.peopleFirst, true);
    assert.ok(calls.includes('/search/person'));
    personFails = true;
    const r2 = await get('Tom Hanks');
    assert.strictEqual(r2.results.length, 1, 'les titres restent même si la recherche de personnes échoue');
    assert.deepStrictEqual([r2.people, r2.peopleFirst], [[], false]);
    assert.strictEqual((await fetch(`http://127.0.0.1:${server.address().port}/api/tmdb/search`)).status, 400);
  } finally { server.close(); setTimeout(() => process.exit(0), 100).unref(); }
});
