import React, { useState, useEffect } from 'react';
import axios from 'axios';
import { t, locale } from './i18n';

const when = ts => new Date(ts).toLocaleString(locale(), { day: '2-digit', month: '2-digit', year: '2-digit', hour: '2-digit', minute: '2-digit' });
const size = b => (b > 0 ? t('{size} Go', { size: (b / 1024 ** 3).toFixed(2) }) : '');

// Tout ce qui a été envoyé au client de téléchargement, à la main ou automatiquement.
export default function History() {
  const [items, setItems] = useState(null);
  const [err, setErr] = useState(null);
  useEffect(() => {
    axios.get('/api/history').then(r => setItems(r.data.items || [])).catch(e => setErr(e.response?.data?.error || e.message));
  }, []);

  return (
    <div style={{ marginTop: 16 }}>
      <h2>{t('Historique des envois')}</h2>
      {err && <div className="banner err">{err}</div>}
      {!items && !err && <div className="banner">{t('⏳ Chargement…')}</div>}
      {items && items.length === 0 && <div className="small">{t('Rien d\'envoyé pour l\'instant.')}</div>}
      {items && items.map((h, i) => (
        <div key={i} className="card hrow">
          <div style={{ minWidth: 0, flex: 1 }}>
            <div className="name">{h.name}</div>
            <div className="small">
              {when(h.t)} · <span className={'badge ' + (h.source === 'auto' ? 'h265' : '')}>{h.source === 'auto' ? t('🤖 Automatique') : h.source === 'invité' ? (h.by ? t('👥 {name}', { name: h.by }) : t('👥 Invité')) : t('👆 Manuel')}</span>
              {size(h.size) && ` · ${size(h.size)}`}
              {h.status === 'duplicate' && t(' · déjà dans {client}')}
            </div>
          </div>
        </div>
      ))}
    </div>
  );
}
