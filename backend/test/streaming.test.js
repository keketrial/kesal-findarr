const test = require('node:test');
const assert = require('node:assert');
const { _test: { seriesEpisodes, PLATFORMS } } = require('../tmdb');

const day = n => new Date(Date.now() + n * 864e5).toISOString().slice(0, 10);

// Faux TMDB : `lists` = résultats de /discover/tv selon les chaînes demandées, `shows` = fiches /tv/:id.
function fakeTmdb(lists, shows) {
  const calls = [];
  const get = async (path, params = {}) => {
    calls.push({ path, params });
    if (path === '/discover/tv') return { data: { results: params.page === 1 ? lists(params) : [] } };
    const d = shows[path.split('/').pop()];
    if (!d) throw new Error('404');
    return { data: d };
  };
  return { get, calls };
}
const row = (id, extra = {}) => ({ id, name: 'S' + id, poster_path: '/p.jpg', popularity: 100 - id, ...extra });
const show = (id, { lang = 'en', ep = 3, season = 2, when = 'new', first = '2015-01-01' } = {}) => {
  const e = { air_date: when === 'new' ? day(-3) : day(5), season_number: season, episode_number: ep };
  return { id, original_language: lang, first_air_date: first, [when === 'new' ? 'last_episode_to_air' : 'next_episode_to_air']: e };
};

test('séries récentes : une seule requête, au catalogue en France et de la chaîne de la plateforme ou de ses partenaires', async () => {
  const { get, calls } = fakeTmdb(() => [row(1)], { 1: show(1) });
  await seriesEpisodes(get, PLATFORMS.netflix, 'new');
  const q = calls.filter(c => c.path === '/discover/tv');
  assert.strictEqual(q.length, 2, 'deux pages, une seule recherche');
  assert.strictEqual(q[0].params.with_networks, '213');
  assert.strictEqual(q[0].params.with_watch_providers, 8);
  assert.strictEqual(q[0].params.with_watch_monetization_types, 'flatrate');
  const d = fakeTmdb(() => [], {});
  await seriesEpisodes(d.get, PLATFORMS.disney, 'new');
  assert.strictEqual(d.calls[0].params.with_networks, '2739|453|2|88|19|1267|43', 'Disney+ : sa chaîne + Hulu, ABC, FX…');
  assert.ok(!d.calls[0].params.with_networks.includes('16'), 'pas CBS sur Disney+');
  assert.match(d.calls[0].params.without_genres, /10766/, 'feuilletons écartés');
});

test('séries à venir : annonces de la chaîne sans pays + partenaires déjà au catalogue en France', async () => {
  const disney = fakeTmdb(p => (String(p.with_networks) === '2739' ? [row(1)] : [row(2)]), { 1: show(1, { when: 'soon' }), 2: show(2, { when: 'soon' }) });
  const out = await seriesEpisodes(disney.get, PLATFORMS.disney, 'soon');
  const q = disney.calls.filter(c => c.path === '/discover/tv' && c.params.page === 1);
  assert.strictEqual(q.length, 2);
  const own = q.find(c => String(c.params.with_networks) === '2739'), partners = q.find(c => String(c.params.with_networks) !== '2739');
  assert.ok(!own.params.with_watch_providers, 'les annonces d\'une chaîne n\'ont pas encore de catalogue');
  assert.strictEqual(partners.params.with_watch_providers, 337);
  assert.strictEqual(partners.params.with_networks, '453|2|88|19|1267|43');
  assert.deepStrictEqual(out.map(x => x.id).sort(), [1, 2]);
  // Netflix n'a pas de partenaire : une seule recherche.
  const nf = fakeTmdb(() => [], {});
  await seriesEpisodes(nf.get, PLATFORMS.netflix, 'soon');
  assert.strictEqual(nf.calls.filter(c => c.path === '/discover/tv' && c.params.page === 1).length, 1);
});

test('annonces : feuilletons et langues sans rapport écartés, mais pas pour une série déjà au catalogue en France', async () => {
  const { get } = fakeTmdb(p => (String(p.with_networks) === '213'
    ? [row(1), row(2), row(3), row(4), row(5)] : []), {
    1: show(1, { when: 'soon', lang: 'en' }),
    2: show(2, { when: 'soon', lang: 'pt' }),            // novela brésilienne
    3: show(3, { when: 'soon', lang: 'es', ep: 231 }),    // feuilleton quotidien
    4: show(4, { when: 'soon', lang: 'hi' }),
    5: show(5, { when: 'soon', lang: 'ko' })
  });
  const out = await seriesEpisodes(get, PLATFORMS.netflix, 'soon');
  assert.deepStrictEqual(out.map(x => x.id).sort(), [1, 5]);
  // Récentes : la langue n'est pas un critère (le catalogue français fait foi), les épisodes à rallonge si.
  const rec = fakeTmdb(() => [row(1), row(2), row(3)], {
    1: show(1, { lang: 'pt' }), 2: show(2, { ep: 51 }), 3: show(3, { lang: 'hi', ep: 12 })
  });
  const r = await seriesEpisodes(rec.get, PLATFORMS.netflix, 'new');
  assert.deepStrictEqual(r.map(x => x.id).sort(), [1, 3]);
});

test('séries : sans affiche ou sans épisode daté, ignorées ; un titre trouvé deux fois n\'apparaît qu\'une fois', async () => {
  const { get } = fakeTmdb(() => [row(1), row(1), row(2, { poster_path: null }), row(3)], {
    1: show(1, { when: 'soon' }), 2: show(2, { when: 'soon' }), 3: { id: 3, original_language: 'en' }
  });
  const out = await seriesEpisodes(get, PLATFORMS.apple, 'soon');
  assert.deepStrictEqual(out.map(x => x.id), [1]);
  assert.match(out[0].tag, /épisode 3/);
});

test('un partenaire vu aussi dans les annonces brutes garde le droit à la langue du catalogue', async () => {
  // Série coréenne de Hulu : annoncée par la recherche de la chaîne (sans pays) ET par celle du catalogue français.
  const both = fakeTmdb(() => [row(1)], { 1: show(1, { when: 'soon', lang: 'pt' }) });
  const out = await seriesEpisodes(both.get, PLATFORMS.disney, 'soon');
  assert.deepStrictEqual(out.map(x => x.id), [1], 'présente dans le catalogue français : gardée malgré la langue');
});
