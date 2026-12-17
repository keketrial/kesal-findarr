import { createContext } from 'react';

// Nom de l'indexeur configuré (« Prowlarr », « Jackett »…), pour les textes de l'interface.
export const SiteContext = createContext('Indexeur');
// Qui est connecté : 'admin' (propriétaire) ou 'guest' (invité), s'il peut télécharger, et si l'appli n'a pas de mot de passe (AUTH=off).
export const AccessContext = createContext({ role: 'admin', user: null, canDownload: true, noAuth: false });
