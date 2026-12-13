import React, { useState, useEffect } from 'react';
import axios from 'axios';
import { t } from './i18n';

const MIN = 8;

// Écran de connexion (ou de création du mot de passe au premier lancement) devant toute l'application.
export default function Gate({ children }) {
  const [st, setSt] = useState(null); // { disabled, setup, authed }
  const [code, setCode] = useState('');
  const [pw, setPw] = useState('');
  const [pw2, setPw2] = useState('');
  const [err, setErr] = useState('');
  const [busy, setBusy] = useState(false);

  const load = () => axios.get('/api/auth/status').then(r => setSt(r.data)).catch(() => setSt({ error: true }));
  useEffect(() => {
    load();
    // Session expirée en cours d'utilisation : retour à l'écran de connexion.
    const id = axios.interceptors.response.use(r => r, e => {
      if (e.response && e.response.status === 401 && !String(e.config?.url || '').startsWith('/api/auth/')) load();
      return Promise.reject(e);
    });
    return () => axios.interceptors.response.eject(id);
  }, []);

  if (!st) return <div className="wrap"><div className="banner">{t('⏳ Chargement…')}</div></div>;
  if (st.error) return <div className="wrap"><div className="banner err">{t('Serveur injoignable.')}</div></div>;
  if (st.disabled || st.authed) return children;

  const submit = async e => {
    e.preventDefault();
    setErr('');
    if (st.setup) {
      if (pw.length < MIN) return setErr(t('Mot de passe trop court ({n} caractères minimum).', { n: MIN }));
      if (pw !== pw2) return setErr(t('Les deux mots de passe sont différents.'));
    }
    setBusy(true);
    try {
      await axios.post(st.setup ? '/api/auth/setup' : '/api/auth/login', st.setup ? { code: st.needCode ? code : undefined, password: pw } : { password: pw });
      await load();
    } catch (x) { setErr(x.response?.data?.error || x.message); }
    setBusy(false);
  };

  return (
    <div className="wrap" style={{ maxWidth: 420 }}>
      <h1>{t('🎬 Films et séries')}</h1>
      <form className="card" onSubmit={submit}>
        {st.setup ? (
          <>
            <b>{t('Premier lancement : créez votre mot de passe')}</b>
            {st.needCode ? <>
              <div className="small" style={{ margin: '6px 0 12px' }}>{t('Le code d\'installation est affiché dans les journaux du conteneur :')} <code>docker compose logs app</code></div>
              <label htmlFor="code">{t('Code d\'installation')}</label>
              <input id="code" value={code} onChange={e => setCode(e.target.value)} autoComplete="off" autoFocus />
            </> : <div className="small" style={{ margin: '6px 0 12px' }}>{t('Bienvenue ! Choisissez le mot de passe qui protégera l\'application.')}</div>}
            <label htmlFor="pw">{t('Mot de passe ({n} caractères minimum)', { n: MIN })}</label>
            <input id="pw" type="password" value={pw} onChange={e => setPw(e.target.value)} autoComplete="new-password" autoFocus={!st.needCode} />
            <label htmlFor="pw2">{t('Confirmer le mot de passe')}</label>
            <input id="pw2" type="password" value={pw2} onChange={e => setPw2(e.target.value)} autoComplete="new-password" />
          </>
        ) : (
          <>
            <b>{t('Connexion')}</b>
            <label htmlFor="pw">{t('Mot de passe')}</label>
            <input id="pw" type="password" value={pw} onChange={e => setPw(e.target.value)} autoComplete="current-password" autoFocus />
          </>
        )}
        {err && <div className="banner err" style={{ marginTop: 12 }}>{err}</div>}
        <button type="submit" disabled={busy} style={{ marginTop: 14, width: '100%' }}>{st.setup ? t('Créer le mot de passe') : t('Se connecter')}</button>
      </form>
    </div>
  );
}
