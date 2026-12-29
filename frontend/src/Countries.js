import React, { useState, useEffect } from 'react';
import axios from 'axios';
import { t, locale } from './i18n';

const names = (() => { try { return new Intl.DisplayNames([locale()], { type: 'region' }); } catch (e) { return null; } })();
export const countryName = c => { try { return (names && names.of(c)) || c; } catch (e) { return c; } };
// Windows n'a pas les drapeaux : il affiche les deux lettres du pays, ce qui reste lisible.
export const flag = c => (/^[A-Z]{2}$/.test(c) ? String.fromCodePoint(...[...c].map(x => 0x1f1a5 + x.charCodeAt(0))) : c);

// Les pays dont on veut voir les sorties dans le calendrier : chacun les siens (enregistrés avec le compte, sur tous ses appareils).
export default function Countries({ onChange }) {
  const [state, setState] = useState(null); // { countries, chosen, known, max }
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState(null);
  useEffect(() => { axios.get('/api/countries').then(r => setState(r.data)).catch(() => {}); }, []);
  if (!state) return null;

  const save = async countries => {
    setBusy(true); setErr(null);
    try {
      setState((await axios.post('/api/countries', { countries })).data);
      if (onChange) onChange();
    } catch (e) { setErr(e.response?.data?.error || e.message); }
    setBusy(false);
  };
  const { countries, known, max } = state;
  const others = known.filter(c => !countries.includes(c)).map(c => [c, countryName(c)]);
  const quick = others.slice(0, 2); // les plus demandés, en un clic
  const rest = others.slice(2).sort((a, b) => a[1].localeCompare(b[1], locale()));

  return (
    <div className="countries">
      <div className="row filters" style={{ gap: 8 }}>
        <span className="small">{t('Sorties de :')}</span>
        {countries.map(c => (
          <button key={c} type="button" className="chipbtn on" disabled={busy || countries.length === 1} onClick={() => save(countries.filter(x => x !== c))}
            title={countries.length === 1 ? undefined : t('Retirer {country}', { country: countryName(c) })}>
            {flag(c)} {countryName(c)}{countries.length > 1 && ' ✕'}
          </button>
        ))}
        {countries.length < max && quick.map(([c, n]) => <button key={c} type="button" className="chipbtn" disabled={busy} onClick={() => save([...countries, c])}>＋ {flag(c)} {n}</button>)}
        {countries.length < max && (
          <select aria-label={t('Ajouter un pays')} value="" disabled={busy} onChange={e => e.target.value && save([...countries, e.target.value])}>
            <option value="">{t('＋ Autre pays')}</option>
            {rest.map(([c, n]) => <option key={c} value={c}>{flag(c)} {n}</option>)}
          </select>
        )}
      </div>
      {err && <div className="banner err">{err}</div>}
    </div>
  );
}
