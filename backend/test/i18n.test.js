const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const path = require('path');
const i18n = require('../i18n');

const read = f => JSON.parse(fs.readFileSync(f, 'utf8'));
const keysIn = src => {
  const keys = new Set();
  for (const m of src.matchAll(/\bt\(\s*(?:[^'`]*?\?\s*)?'((?:[^'\\\n]|\\.)*)'(?:\s*:\s*'((?:[^'\\\n]|\\.)*)')?/g)) {
    for (const k of [m[1], m[2]]) if (k) keys.add(k.replace(/\\'/g, "'"));
  }
  return keys;
};

test('serveur : traduction, paramètres et repli sur le français', () => {
  i18n.setLang('en');
  assert.strictEqual(i18n.t('Mot de passe incorrect.'), 'Wrong password.');
  assert.strictEqual(i18n.t('Mot de passe trop court ({n} caractères minimum).', { n: 8 }), 'Password too short (8 characters minimum).');
  assert.strictEqual(i18n.t('texte sans traduction'), 'texte sans traduction');
  i18n.setLang('es');
  assert.strictEqual(i18n.t('Mot de passe incorrect.'), 'Contraseña incorrecta.');
  i18n.setLang('fr');
  assert.strictEqual(i18n.t('Mot de passe incorrect.'), 'Mot de passe incorrect.');
  assert.strictEqual(i18n.setLang('de'), 'fr', 'langue inconnue ignorée');
});

test('serveur : tous les textes du code sont traduits en anglais et en espagnol', () => {
  const dir = path.join(__dirname, '..');
  const en = read(path.join(dir, 'locales/en.json'));
  const es = read(path.join(dir, 'locales/es.json'));
  assert.deepStrictEqual(Object.keys(en).sort(), Object.keys(es).sort());
  for (const f of fs.readdirSync(dir).filter(n => n.endsWith('.js') && n !== 'i18n.js')) {
    for (const k of keysIn(fs.readFileSync(path.join(dir, f), 'utf8'))) {
      assert.ok(k in en, `${f} : « ${k} » manque en anglais`);
      assert.ok(k in es, `${f} : « ${k} » manque en espagnol`);
    }
  }
});

test('interface : tous les textes sont traduits et les {paramètres} sont conservés', { skip: !fs.existsSync(path.join(__dirname, '../../frontend/src/locales')) }, () => {
  const dir = path.join(__dirname, '../../frontend/src');
  const en = read(path.join(dir, 'locales/en.json'));
  const es = read(path.join(dir, 'locales/es.json'));
  assert.deepStrictEqual(Object.keys(en).sort(), Object.keys(es).sort());
  const params = s => (s.match(/\{\w+\}/g) || []).sort().join();
  for (const f of fs.readdirSync(dir).filter(n => n.endsWith('.js') && n !== 'i18n.js')) {
    for (const k of keysIn(fs.readFileSync(path.join(dir, f), 'utf8'))) {
      assert.ok(k in en, `${f} : « ${k} » manque en anglais`);
      assert.ok(k in es, `${f} : « ${k} » manque en espagnol`);
    }
  }
  for (const k of Object.keys(en)) {
    assert.strictEqual(params(en[k]), params(k), `anglais : paramètres différents pour « ${k} »`);
    assert.strictEqual(params(es[k]), params(k), `espagnol : paramètres différents pour « ${k} »`);
  }
});
