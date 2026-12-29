import React, { useState, useEffect } from 'react';
import axios from 'axios';
import { t } from './i18n';
import { followPort } from './port';

const why = e => t('Erreur : {msg}', { msg: e.response?.data?.error || e.message });

// Nom du propriétaire (⚙️ Réglages → Mon compte). Les installations d'avant la 2.4 n'en ont pas.
export function OwnerName() {
  const [st, setSt] = useState(null);
  const [name, setName] = useState('');
  const [current, setCurrent] = useState('');
  const [msg, setMsg] = useState(null);
  useEffect(() => { axios.get('/api/auth/status').then(r => { setSt(r.data); setName(r.data.owner || ''); }).catch(() => {}); }, []);
  if (!st || st.disabled || st.fixedUser) return null;
  const save = async () => {
    try {
      const { data } = await axios.post('/api/owner', { user: name, current });
      setName(data.owner || ''); setCurrent('');
      setMsg({ type: 'ok', text: data.owner ? t('Nom enregistré : il vous sera demandé à la connexion.') : t('Nom retiré : à la connexion, laissez le champ vide.') });
    } catch (e) { setMsg({ type: 'err', text: why(e) }); }
  };
  return (
    <div style={{ marginBottom: 18 }}>
      <div className="grid" style={{ marginTop: 10 }}>
        <div><label htmlFor="own-name">{t('Nom d\'utilisateur')}</label><input id="own-name" value={name} maxLength={30} autoComplete="off" autoCapitalize="none" onChange={e => setName(e.target.value)} /></div>
        <div><label htmlFor="own-pw">{t('Mot de passe actuel')}</label><input id="own-pw" type="password" value={current} autoComplete="current-password" onChange={e => setCurrent(e.target.value)} /></div>
      </div>
      <button type="button" style={{ marginTop: 10 }} disabled={!current} onClick={save}>{t('Changer le nom')}</button>
      {msg && <div className={'banner ' + msg.type} style={{ margin: '12px 0 0' }}>{msg.text}</div>}
    </div>
  );
}

// Port de l'appli : seulement hors Docker (sous Docker, il se règle dans docker-compose.yml ou .env).
export function PortField({ current }) {
  const [port, setPort] = useState(String(current));
  const [msg, setMsg] = useState(null);
  const save = async () => {
    try {
      await axios.post('/api/port', { port: port.trim() });
      if (!followPort(current, port.trim())) setMsg({ type: 'ok', text: t('Port enregistré.') });
    } catch (e) { setMsg({ type: 'err', text: why(e) }); }
  };
  return (
    <div>
      <label htmlFor="app-port">{t('Port de l\'appli')}</label>
      <div className="row" style={{ flexWrap: 'nowrap', gap: 8 }}>
        <input id="app-port" type="number" min="1" max="65535" value={port} onChange={e => setPort(e.target.value)} style={{ flex: 1, minWidth: 0 }} />
        <button type="button" className="ghost" disabled={!port.trim() || port.trim() === String(current)} onClick={save}>{t('Changer')}</button>
      </div>
      {msg && <div className={'banner ' + msg.type} style={{ margin: '8px 0 0' }}>{msg.text}</div>}
    </div>
  );
}
