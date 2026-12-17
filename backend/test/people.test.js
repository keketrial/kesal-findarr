const test = require('node:test');
const assert = require('node:assert');
const { _test: { pickPeople } } = require('../tmdb');

const known = [{ title: 'Forrest Gump' }];
const p = (name, popularity, extra = {}) => ({ id: name.length, name, popularity, profile_path: '/x.jpg', known_for: known, ...extra });

test('recherche d\'une personne : le nom entier tapé la met en tête, même peu connue', () => {
  const r = pickPeople([p('Jean Dujardin', 2.0), p('Jean Dujardin Jr', 0.1)], 'jean dujardin');
  assert.strictEqual(r.first, true);
  assert.strictEqual(r.items[0].name, 'Jean Dujardin');
  assert.strictEqual(r.items[0].kind, 'person');
  assert.match(r.items[0].photo, /^https:\/\/image\.tmdb\.org\//);
  assert.strictEqual(r.items[0].known, 'Forrest Gump');
  assert.strictEqual(pickPeople([p('Zendaya', 17)], 'Zendaïa').items.length, 1, 'accents et petite faute tolérés');
  assert.strictEqual(pickPeople([p('Tom Hanks', 10)], 'tom hank').first, true);
});

test('recherche d\'une personne : une partie du nom ne la met pas en tête, et seules les personnes connues restent', () => {
  const r = pickPeople([p('Timothée Chalamet', 13.4), p('Pauline Chalamet', 1.0)], 'Chalamet');
  assert.strictEqual(r.first, false, 'un nom de famille seul : les titres d\'abord');
  assert.deepStrictEqual(r.items.map(x => x.name), ['Timothée Chalamet'], 'Pauline (1,0) est trop peu connue pour un nom partiel');
  // Une recherche de titre ne doit pas ramener des inconnus qui portent le mot.
  const noise = pickPeople([p('Aggy Dune', 0.5), p('Nicky Dune', 0.2), p('Ida Lupino', 1.2)], 'Dune');
  assert.deepStrictEqual(noise.items, []);
  assert.strictEqual(noise.first, false);
  assert.deepStrictEqual(pickPeople([p('Brad Pitt', 10.8), p('Brad Bird', 2.2), p('Brad Carter', 1.7)], 'Brad').items.map(x => x.name), ['Brad Pitt', 'Brad Bird']);
});

test('recherche d\'une personne : sans photo ni titre connu, écartée ; six au plus ; réponse vide sans plantage', () => {
  assert.deepStrictEqual(pickPeople([p('Tom Hanks', 10, { profile_path: null }), p('Tom Hanks', 10, { known_for: [] })], 'Tom Hanks').items, []);
  const many = Array.from({ length: 10 }, (_, i) => p('Tom Nom' + 'abcdefghij'[i], 5));
  assert.strictEqual(pickPeople(many, 'Tom').items.length, 6);
  assert.deepStrictEqual(pickPeople(undefined, 'x'), { items: [], first: false });
  assert.deepStrictEqual(pickPeople([], 'Tom Hanks'), { items: [], first: false });
  // known_for avec des séries (name) et des entrées vides
  assert.strictEqual(pickPeople([p('Tom Hanks', 10, { known_for: [{ name: 'Band of Brothers' }, {}, { title: 'Big' }, { title: 'Cast Away' }] })], 'Tom Hanks').items[0].known, 'Band of Brothers, Big');
});
