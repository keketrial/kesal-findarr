const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');

// Le vrai serveur : ce qu'un invité voit, et ce qui lui reste fermé tant que le propriétaire ne l'autorise pas.
test('serveur : droits d\'un invité, avec et sans le droit de télécharger', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'guest-'));
  Object.assign(process.env, {
    CONFIG_FILE: path.join(dir, 'config.json'), AUTH_FILE: path.join(dir, 'auth.json'),
    WATCH_FILE: path.join(dir, 'watch.json'), HISTORY_FILE: path.join(dir, 'history.json'), ALERTS_FILE: path.join(dir, 'alerts.json'), REQUESTS_FILE: path.join(dir, 'requests.json'), MYLIST_FILE: path.join(dir, 'mylist.json'), STATIC_DIR: dir,
    INDEXER_URL: 'http://indexeur.invalide/', INDEXER_KEY: 'secret-indexeur', QBIT_URL: 'http://qbit.invalide:8080'
  });
  delete process.env.AUTH; delete process.env.APP_PASSWORD;
  const app = require('../server');
  const server = await new Promise(r => { const s = app.listen(0, () => r(s)); });
  const base = `http://127.0.0.1:${server.address().port}`;
  const call = async (method, p, body, cookie) => {
    const r = await fetch(base + p, { method, headers: { 'Content-Type': 'application/json', ...(cookie ? { Cookie: cookie } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) });
    return { status: r.status, json: await r.json().catch(() => ({})), cookie: (r.headers.get('set-cookie') || '').split(';')[0] };
  };
  try {
    const owner = (await call('POST', '/api/auth/setup', { password: 'motdepasse1' })).cookie;
    const created = await call('POST', '/api/auth/guests', { name: 'Sophie', password: 'invites-2026' }, owner);
    assert.strictEqual(created.status, 200);
    const sophie = created.json.guests[0];
    await call('POST', '/api/auth/guests', { name: 'Marc', password: 'marc-mdp-2026' }, owner);
    const login = async (user, password) => (await call('POST', '/api/auth/login', { user, password })).cookie;
    const guest = await login('Sophie', 'invites-2026'), marc = await login('Marc', 'marc-mdp-2026');

    // Le propriétaire voit ses réglages ; l'invité n'en reçoit qu'une version réduite, sans adresse ni clé.
    const full = (await call('GET', '/api/config', undefined, owner)).json;
    assert.strictEqual(full.indexerKeySet, true);
    const lite = (await call('GET', '/api/config', undefined, guest)).json;
    assert.strictEqual(lite.guest, true);
    assert.strictEqual(lite.canDownload, false);
    assert.ok(!('indexerUrl' in lite) && !('qbitUrl' in lite) && !('indexerKeySet' in lite) && !('plexUrl' in lite));
    assert.ok(!JSON.stringify(lite).includes('indexeur') && !JSON.stringify(lite).includes('qbit'));

    // Fermé aux invités : réglages, comptes, historique, suivi, alertes, état des connexions, watchlist, langue, téléchargement.
    for (const [m, p, b] of [
      ['POST', '/api/config', { tmdb: { key: 'x' } }], ['POST', '/api/lang', { lang: 'en' }], ['GET', '/api/health'], ['GET', '/api/history'],
      ['GET', '/api/watch'], ['POST', '/api/watch', {}], ['DELETE', '/api/watch/movie1'], ['POST', '/api/watch/run'], ['POST', '/api/watch/prefs', {}], ['POST', '/api/watch/enabled', {}],
      ['GET', '/api/alerts'], ['POST', '/api/alerts/dismiss', { all: true }], ['GET', '/api/watchlist'], ['POST', '/api/watchlist', {}],
      ['GET', '/api/search?title=x'], ['POST', '/api/download', { releaseId: '1' }], ['GET', '/api/qbit/status'],
      ['POST', '/api/password', { current: 'a', password: 'b' }],
      ['GET', '/api/auth/guests'], ['POST', '/api/auth/guests', { name: 'Intrus', password: 'pirate-2026' }], ['PATCH', `/api/auth/guests/${sophie.id}`, { download: true }], ['DELETE', `/api/auth/guests/${sophie.id}`]
    ]) {
      const r = await call(m, p, b, guest);
      assert.strictEqual(r.status, 403, `${m} ${p}`);
    }
    assert.strictEqual((await call('GET', '/api/search?title=x', undefined, guest)).json.access, true);
    // Ouvert aux invités : on arrive jusqu'à la route (400 = « paramètre manquant »), pas au 403.
    assert.strictEqual((await call('GET', '/api/tmdb/search', undefined, guest)).status, 400);
    assert.strictEqual((await call('GET', '/api/media/check', undefined, guest)).status, 400);
    assert.strictEqual((await call('GET', '/api/series/overview', undefined, guest)).status, 400);
    assert.strictEqual((await call('POST', '/api/media/presence', { items: [] }, guest)).status, 200);
    assert.strictEqual((await call('POST', '/api/media/batch', { items: [] }, guest)).status, 200);
    assert.strictEqual((await call('GET', '/api/media/info', undefined, guest)).status, 200);

    // Le propriétaire autorise Sophie à télécharger : la recherche et l'envoi s'ouvrent pour elle, tout de suite ; pas pour Marc.
    assert.strictEqual((await call('PATCH', `/api/auth/guests/${sophie.id}`, { download: true }, owner)).status, 200);
    assert.strictEqual((await call('GET', '/api/config', undefined, guest)).json.canDownload, true);
    assert.strictEqual((await call('GET', '/api/search', undefined, guest)).status, 400);   // « titre requis »
    assert.strictEqual((await call('POST', '/api/download', {}, guest)).status, 400);       // « releaseId requis »
    assert.strictEqual((await call('GET', '/api/search', undefined, marc)).status, 403);
    assert.strictEqual((await call('GET', '/api/config', undefined, marc)).json.canDownload, false);
    for (const p of ['/api/history', '/api/watch', '/api/alerts', '/api/health', '/api/auth/guests']) assert.strictEqual((await call('GET', p, undefined, guest)).status, 403, p);
    assert.strictEqual((await call('POST', '/api/config', { tmdb: { key: 'x' } }, guest)).status, 403);

    // Une valeur qui n'est pas un booléen ne change rien ; retirer le droit ferme la route aussitôt.
    assert.strictEqual((await call('PATCH', `/api/auth/guests/${sophie.id}`, { download: 'non' }, owner)).json.guests.find(g => g.name === 'Sophie').download, true);
    assert.strictEqual((await call('PATCH', `/api/auth/guests/${sophie.id}`, { download: false }, owner)).status, 200);
    assert.strictEqual((await call('GET', '/api/search', undefined, guest)).status, 403);

    // ── Demandes ──
    const POST = (p, b, c) => call('POST', p, b, c);
    const ask = { type: 'movie', id: 438631, title: 'Dune', year: 2021, poster: 'https://image.tmdb.org/t/p/w185/abc.jpg', note: 'en VF si possible' };
    assert.strictEqual((await POST('/api/requests', ask, owner)).status, 400, 'le propriétaire ne fait pas de demande');
    assert.strictEqual((await POST('/api/requests', { ...ask, type: 'musique' }, guest)).status, 400);
    assert.strictEqual((await POST('/api/requests', { ...ask, id: 'abc' }, guest)).status, 400);
    assert.strictEqual((await POST('/api/requests', { ...ask, title: '   ' }, guest)).status, 400);
    assert.strictEqual((await POST('/api/requests', ask, guest)).status, 200);
    assert.strictEqual((await POST('/api/requests', ask, guest)).json.duplicate, true);
    // Une adresse d'image qui n'est pas celle de TMDB n'est pas gardée (le propriétaire afficherait l'image d'un inconnu) ; texte limité.
    assert.strictEqual((await POST('/api/requests', { ...ask, id: 7, title: 'x'.repeat(500), poster: 'https://pirate.example/pixel.gif', note: 'y'.repeat(500) }, marc)).status, 200);
    const all = (await call('GET', '/api/requests', undefined, owner)).json.items;
    assert.strictEqual(all.length, 2);
    const odd = all.find(r => r.tmdbId === '7');
    assert.deepStrictEqual([odd.poster, odd.title.length, odd.by[0].note.length, odd.by[0].name], ['', 200, 200, 'Marc']);
    assert.strictEqual(all.find(r => r.tmdbId === '438631').poster, ask.poster);
    // Chaque invité ne voit que ses demandes.
    const mine = (await call('GET', '/api/requests/mine', undefined, guest)).json.items;
    assert.deepStrictEqual(mine.map(r => [r.title, r.status, r.note]), [['Dune', 'pending', 'en VF si possible']]);
    assert.ok(!JSON.stringify(mine).includes('Marc'));
    assert.deepStrictEqual((await call('GET', '/api/requests/mine', undefined, owner)).json.items, []);
    // Fermé aux invités : la liste complète et le traitement des demandes.
    const id = all[0].id;
    for (const [m, p, b] of [['GET', '/api/requests'], ['POST', `/api/requests/${id}`, { status: 'done' }], ['DELETE', `/api/requests/${id}`]]) assert.strictEqual((await call(m, p, b, guest)).status, 403, `${m} ${p}`);
    // Le propriétaire traite.
    assert.strictEqual((await POST(`/api/requests/${id}`, { status: 'inconnu' }, owner)).status, 404);
    assert.strictEqual((await POST(`/api/requests/${id}`, { status: 'done' }, owner)).json.items.find(r => r.id === id).status, 'done');
    assert.strictEqual((await call('GET', '/api/requests/mine', undefined, marc)).json.items[0].status, 'done', 'l\'invité voit l\'état de sa demande');
    assert.strictEqual((await call('DELETE', `/api/requests/${id}`, undefined, owner)).status, 200);
    assert.strictEqual((await call('DELETE', `/api/requests/${id}`, undefined, owner)).status, 404);

    // Adresse publique (message d'invitation) : http(s) seulement, sans « / » final.
    assert.strictEqual((await call('POST', '/api/config', { publicUrl: 'javascript:alert(1)' }, owner)).status, 400);
    assert.strictEqual((await call('POST', '/api/config', { publicUrl: 'dl.kesal.fr' }, owner)).status, 400);
    assert.strictEqual((await call('POST', '/api/config', { publicUrl: ' https://dl.kesal.fr/ ' }, owner)).status, 200);
    assert.strictEqual((await call('GET', '/api/config', undefined, owner)).json.publicUrl, 'https://dl.kesal.fr');
    assert.ok(!('publicUrl' in (await call('GET', '/api/config', undefined, guest)).json), 'l\'invité n\'a pas besoin de cette valeur');

    // ── Ma liste (invités) ──
    const film = { type: 'movie', id: 438631, title: 'Dune', year: 2021, poster: 'https://image.tmdb.org/t/p/w185/abc.jpg' };
    assert.strictEqual((await call('POST', '/api/mylist', film, owner)).status, 400, 'le propriétaire a la watchlist Plex');
    assert.deepStrictEqual((await call('GET', '/api/mylist', undefined, owner)).json.items, []);
    assert.strictEqual((await call('DELETE', '/api/mylist/movie/438631', undefined, owner)).status, 400);
    for (const bad of [{ ...film, type: 'musique' }, { ...film, id: 'abc' }, { ...film, title: '  ' }]) assert.strictEqual((await call('POST', '/api/mylist', bad, guest)).status, 400);
    assert.strictEqual((await call('POST', '/api/mylist', film, guest)).status, 200);
    assert.strictEqual((await call('POST', '/api/mylist', film, guest)).json.duplicate, true);
    assert.strictEqual((await call('POST', '/api/mylist', { ...film, id: 7, title: 'x'.repeat(500), poster: 'https://pirate.example/p.gif', year: 'abc' }, guest)).status, 200);
    const saved = (await call('GET', '/api/mylist', undefined, guest)).json.items;
    assert.deepStrictEqual(saved.map(x => [x.tmdbId, x.title.length, x.poster ? 'p' : '', x.year]), [['7', 200, '', ''], ['438631', 4, 'p', '2021']]);
    assert.deepStrictEqual((await call('GET', '/api/mylist', undefined, marc)).json.items, [], 'Marc ne voit pas la liste de Sophie');
    assert.strictEqual((await call('DELETE', '/api/mylist/movie/438631', undefined, marc)).json.removed, false, 'Marc ne retire pas chez Sophie');
    assert.strictEqual((await call('GET', '/api/mylist', undefined, guest)).json.items.length, 2);
    assert.strictEqual((await call('DELETE', '/api/mylist/film/438631', undefined, guest)).status, 403, 'adresse hors liste blanche');
    assert.strictEqual((await call('DELETE', '/api/mylist/movie/438631', undefined, guest)).json.removed, true);
    assert.strictEqual((await call('GET', '/api/mylist', undefined, guest)).json.items.length, 1);
    assert.strictEqual((await call('POST', '/api/mylist', film, guest)).status, 200);

    // Supprimé : la session tombe.
    assert.strictEqual((await call('DELETE', `/api/auth/guests/${sophie.id}`, undefined, owner)).status, 200);
    assert.strictEqual((await call('GET', '/api/tmdb/search', undefined, guest)).status, 401);
    assert.ok(!(sophie.id in JSON.parse(fs.readFileSync(path.join(dir, 'mylist.json'), 'utf8'))), 'sa liste est effacée avec lui');
  } finally { server.close(); setTimeout(() => process.exit(0), 100).unref(); }
});
