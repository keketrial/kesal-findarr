// Après un changement de port, l'adresse ouverte ne sera plus la bonne : on suit. Derrière un proxy ou un nom de domaine, elle ne change pas.
export function followPort(before, after) {
  if (window.location.port !== String(before) || String(before) === String(after)) return false;
  window.location.href = `${window.location.protocol}//${window.location.hostname}:${after}/`;
  return true;
}
