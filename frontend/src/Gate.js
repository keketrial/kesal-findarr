import React, { useState, useEffect } from 'react';
import axios from 'axios';
import { t, getLang, setLang, LANGS } from './i18n';
import { followPort } from './port';
import { AccessContext } from './site';

const MIN = 8;

// Écran de connexion (ou de création du mot de passe au premier lancement) devant toute l'application.
export default function Gate({ children }) {
  const [st, setSt] = useState(null); // { disabled, setup, authed }
  const [code, setCode] = useState('');
  const [user, setUser] = useState('');
  const [pw, setPw] = useState('');
  const [pw2, setPw2] = useState('');
  const [port, setPort] = useState(''); // premier lancement sans Docker : le port se choisit ici
  const [remember, setRemember] = useState(true); // « Connexion automatique » cochée d'office
  const [err, setErr] = useState('');
  const [busy, setBusy] = useState(false);

  const load = () => axios.get('/api/auth/status').then(r => { setSt(r.data); setPort(p => p || String(r.data.port || '')); }).catch(e => setSt({ error: e.response?.data?.error || t('Serveur injoignable.') }));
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
  if (st.error) return <div className="wrap"><div className="banner err">{st.error}</div></div>;
  if (st.disabled || st.authed) return <AccessContext.Provider value={{ role: st.role || 'admin', user: st.user || null, canDownload: st.canDownload !== false, noAuth: !!st.disabled }}>
    {/* key : si le compte change (autre onglet du navigateur), l'appli repart de zéro au lieu de garder l'écran de l'ancien. */}
    <React.Fragment key={(st.role || 'admin') + ':' + (st.user || '')}>{children}</React.Fragment>
  </AccessContext.Provider>;

  const submit = async e => {
    e.preventDefault();
    setErr('');
    if (st.setup) {
      if (user.trim().length < 2) return setErr(t('Choisissez un nom d\'utilisateur (2 caractères minimum).'));
      if (pw.length < MIN) return setErr(t('Mot de passe trop court ({n} caractères minimum).', { n: MIN }));
      if (pw !== pw2) return setErr(t('Les deux mots de passe sont différents.'));
    }
    setBusy(true);
    try {
      await axios.post(st.setup ? '/api/auth/setup' : '/api/auth/login', st.setup ? { code: st.needCode ? code : undefined, user, password: pw, lang: getLang() } : { user: st.guests ? user : undefined, password: pw, remember });
      if (st.setup && st.port && String(st.port) !== port.trim()) {
        // Le compte est créé : si le port est refusé, on le dit et on continue sur l'actuel (il se change aussi dans les réglages).
        try { await axios.post('/api/port', { port: port.trim() }); if (followPort(st.port, port.trim())) return; }
        catch (x) { window.alert(x.response?.data?.error || x.message); }
      }
      await load();
    } catch (x) { setErr(x.response?.data?.error || x.message); }
    setBusy(false);
  };

  return (
    <div className="wrap" style={{ maxWidth: 420 }}>
      <h1 className="brand"><img src="/icon.svg" alt="" />Findarr</h1>
      <form className="card" onSubmit={submit}>
        <div className="gatelang">
          <select aria-label={t('Langue de l\'interface')} value={getLang()} onChange={e => { setLang(e.target.value); window.location.reload(); }}>
            {LANGS.map(([k, l]) => <option key={k} value={k}>{l}</option>)}
          </select>
        </div>
        {st.setup ? (
          <>
            <b>{t('Premier lancement : créez votre compte')}</b>
            {st.needCode ? <>
              <div className="small" style={{ margin: '6px 0 12px' }}>{st.port ? <>{t('Le code d\'installation est affiché dans le journal de l\'appli :')} <code>findarr.log</code></> : <>{t('Le code d\'installation est affiché dans les journaux du conteneur :')} <code>docker compose logs app</code></>}</div>
              <label htmlFor="code">{t('Code d\'installation')}</label>
              <input id="code" value={code} onChange={e => setCode(e.target.value)} autoComplete="off" autoFocus />
            </> : <div className="small" style={{ margin: '6px 0 12px' }}>{t('Bienvenue ! Ce compte est celui du propriétaire : il protège l\'application et ses réglages.')}</div>}
            <label htmlFor="user">{t('Nom d\'utilisateur')}</label>
            <input id="user" name="username" value={user} maxLength={30} onChange={e => setUser(e.target.value)} autoComplete="username" autoCapitalize="none" autoCorrect="off" autoFocus={!st.needCode} />
            <label htmlFor="pw">{t('Mot de passe ({n} caractères minimum)', { n: MIN })}</label>
            <input id="pw" type="password" value={pw} onChange={e => setPw(e.target.value)} autoComplete="new-password" />
            <label htmlFor="pw2">{t('Confirmer le mot de passe')}</label>
            <input id="pw2" type="password" value={pw2} onChange={e => setPw2(e.target.value)} autoComplete="new-password" />
            {st.port && <>
              <label htmlFor="port">{t('Port de l\'appli')}</label>
              <input id="port" type="number" min="1" max="65535" value={port} onChange={e => setPort(e.target.value)} autoComplete="off" />
              <div className="small" style={{ marginTop: 4 }}>{t('Le numéro à la fin de l\'adresse. Gardez celui-ci si vous ne savez pas ; il se change aussi dans les réglages.')}</div>
            </>}
          </>
        ) : (
          <>
            <b>{t('Connexion')}</b>
            {/* Le champ apparaît si le propriétaire a un nom ou s'il existe des comptes invités ; sans nom, le propriétaire le laisse vide. */}
            {st.guests && <>
              <label htmlFor="user">{t('Nom d\'utilisateur')}</label>
              <input id="user" name="username" value={user} onChange={e => setUser(e.target.value)} autoComplete="username" autoCapitalize="none" autoCorrect="off" placeholder={st.named ? '' : t('Propriétaire : laissez vide')} autoFocus />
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
        <button type="submit" disabled={busy} style={{ marginTop: 14, width: '100%' }}>{st.setup ? t('Créer mon compte') : t('Se connecter')}</button>
      </form>
    </div>
  );
}
