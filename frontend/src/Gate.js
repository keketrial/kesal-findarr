import React, { useState, useEffect } from 'react';
import axios from 'axios';
import { t } from './i18n';
import { AccessContext } from './site';

const MIN = 8;

// Écran de connexion (ou de création du mot de passe au premier lancement) devant toute l'application.
export default function Gate({ children }) {
  const [st, setSt] = useState(null); // { disabled, setup, authed }
  const [code, setCode] = useState('');
  const [user, setUser] = useState('');
  const [pw, setPw] = useState('');
  const [pw2, setPw2] = useState('');
  const [remember, setRemember] = useState(true); // « Connexion automatique » cochée d'office
  const [err, setErr] = useState('');
  const [busy, setBusy] = useState(false);

  const load = () => axios.get('/api/auth/status').then(r => setSt(r.data)).catch(() => setSt({ error: true }));
  useEffect(() => {
    load();
    // Session expirée en cours d'utilisation : retour à l'écran de connexion.
    const id = axios.interceptors.response.use(r => r, e => {
      if (e.response && e.response.status === 401 && !String(e.config?.url || '').startsWith('/api/auth/')) load();
      // Droits changés par le propriétaire pendant la visite : on relit son accès.
      if (e.response && e.response.status === 403 && e.response.data && e.response.data.access) load();
      return Promise.reject(e);
    });
    return () => axios.interceptors.response.eject(id);
  }, []);

  if (!st) return <div className="wrap"><div className="banner">{t('⏳ Chargement…')}</div></div>;
  if (st.error) return <div className="wrap"><div className="banner err">{t('Serveur injoignable.')}</div></div>;
  if (st.disabled || st.authed) return <AccessContext.Provider value={{ role: st.role || 'admin', user: st.user || null, canDownload: st.canDownload !== false, noAuth: !!st.disabled }}>
    {/* key : si le compte change (autre onglet du navigateur), l'appli repart de zéro au lieu de garder l'écran de l'ancien. */}
    <React.Fragment key={(st.role || 'admin') + ':' + (st.user || '')}>{children}</React.Fragment>
  </AccessContext.Provider>;

  const submit = async e => {
    e.preventDefault();
    setErr('');
    if (st.setup) {
      if (pw.length < MIN) return setErr(t('Mot de passe trop court ({n} caractères minimum).', { n: MIN }));
      if (pw !== pw2) return setErr(t('Les deux mots de passe sont différents.'));
    }
    setBusy(true);
    try {
      await axios.post(st.setup ? '/api/auth/setup' : '/api/auth/login', st.setup ? { code: st.needCode ? code : undefined, password: pw } : { user: st.guests ? user : undefined, password: pw, remember });
      await load();
    } catch (x) { setErr(x.response?.data?.error || x.message); }
    setBusy(false);
  };

  return (
    <div className="wrap" style={{ maxWidth: 420 }}>
      <h1 className="brand"><img src="/icon.svg" alt="" />Findarr</h1>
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
            {/* Le champ n'apparaît que s'il existe des comptes invités ; le propriétaire le laisse vide. */}
            {st.guests && <>
              <label htmlFor="user">{t('Nom d\'utilisateur')}</label>
              <input id="user" name="username" value={user} onChange={e => setUser(e.target.value)} autoComplete="username" autoCapitalize="none" autoCorrect="off" placeholder={t('Propriétaire : laissez vide')} autoFocus />
            </>}
            <label htmlFor="pw">{t('Mot de passe')}</label>
            <input id="pw" type="password" value={pw} onChange={e => setPw(e.target.value)} autoComplete="current-password" autoFocus={!st.guests} />
            <label className="check" style={{ marginTop: 14 }}>
              <input type="checkbox" checked={remember} onChange={e => setRemember(e.target.checked)} />
              <span>
                <b>{t('Connexion automatique')}</b>
                <span className="small" style={{ display: 'block' }}>{remember ? t('Vous restez connecté 30 jours sur cet appareil.') : t('Vous serez déconnecté en fermant le navigateur.')}</span>
              </span>
            </label>
          </>
        )}
        {err && <div className="banner err" style={{ marginTop: 12 }}>{err}</div>}
        <button type="submit" disabled={busy} style={{ marginTop: 14, width: '100%' }}>{st.setup ? t('Créer le mot de passe') : t('Se connecter')}</button>
      </form>
    </div>
  );
}
