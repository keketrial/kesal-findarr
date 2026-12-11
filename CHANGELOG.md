# Changelog

## 1.1.0

- Jellyfin en plus de Plex : choix du serveur de médias dans les réglages (ou `MEDIA_SERVER`), présence repérée épisode par épisode, lien « Ouvrir dans Jellyfin ». Les textes affichent le nom du serveur choisi.
- La route `/api/plex/*` devient `/api/media/*`.

## 1.0.0

Première version publique.

- Recherche de films, séries et acteurs (TMDB), suggestions pendant la frappe, tolérance aux fautes de frappe.
- Présence sur Plex, épisode par épisode.
- Choix de la meilleure version (1080p, AV1 > H265 > H264, sources), saison en un clic (pack, ou épisode par épisode si pas de pack), plusieurs saisons d'un coup.
- Calendrier des sorties des plateformes (Netflix, Prime Video, Disney+, Apple TV+, Canal+, Paramount+) et suivi : téléchargement automatique via le flux des derniers ajouts de l'indexeur.
- Version exigée pour le suivi (langue, codec).
- Historique des envois.
- Interface et messages du serveur en français, anglais et espagnol (langue du navigateur par défaut, réglable) ; documentation en trois langues.
- Mot de passe, indexeur Torznab quelconque, langue et pays réglables, une seule image Docker.
