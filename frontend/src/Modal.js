import React, { useEffect, useRef } from 'react';

// Fenêtre par-dessus la page : Échap ou un clic à côté la ferme.
export default function Modal({ label, onClose, children }) {
  const box = useRef(null);
  // le clavier va à la fenêtre sans la faire défiler
  useEffect(() => { box.current?.focus({ preventScroll: true }); }, []);
  useEffect(() => {
    const onKey = e => { if (e.key === 'Escape') onClose(); };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);
  return (
    <div className="modal-bg" onClick={onClose}>
      <div className="modal card" ref={box} tabIndex={-1} role="dialog" aria-modal="true" aria-label={label} onClick={e => e.stopPropagation()}>
        {children}
      </div>
    </div>
  );
}
