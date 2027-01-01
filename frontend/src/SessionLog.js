import React, { useState } from 'react';
import axios from 'axios';
import { t } from './i18n';
import { setJournal } from './journal';

// Réglages : garder, ou non, un journal de ses propres sessions pour comprendre un bug.
export default function SessionLog({ on, onChange }) {
  const [msg, setMsg] = useState(null);
  const run = async (act, text) => {
    try { await act(); setMsg(text && { type: 'ok', text }); } catch (e) { setMsg({ type: 'err', text: t('Erreur : {msg}', { msg: e.response?.data?.error || e.message }) }); }
  };
  const turn = want => run(async () => { await axios.post('/api/journal', { on: want }); setJournal(want); onChange(want); });
  return (
    <section className="group">
      <details open={on || undefined}>
        <summary style={{ cursor: 'pointer' }}><b>{t('🩺 Journal de mes sessions (pour comprendre un bug)')}</b></summary>
        <label className="check" style={{ marginTop: 10 }}><input type="checkbox" checked={on} onChange={e => turn(e.target.checked)} />
          <span><b>{t('Noter ce que je fais dans l\'appli')}</b>
            <span className="small" style={{ display: 'block' }}>{t('Boutons touchés, écrans ouverts, messages et erreurs, avec l\'heure. Ni ce que vous tapez, ni les mots de passe, ni les invités. Le journal reste sur votre serveur ; il contient des titres : relisez-le avant de l\'envoyer à quelqu\'un.')}</span></span>
        </label>
        <div className="row" style={{ marginTop: 10 }}>
          <a className="ghost btnlink" href="/api/journal" download="findarr-sessions.txt">{t('Télécharger le journal')}</a>
          <button className="ghost" onClick={() => run(() => axios.delete('/api/journal'), t('Journal effacé.'))}>{t('Effacer le journal')}</button>
        </div>
        {msg && <div className={'banner ' + msg.type} style={{ margin: '12px 0 0' }}>{msg.text}</div>}
      </details>
    </section>
  );
}
