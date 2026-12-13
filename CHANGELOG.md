# Changelog

## 1.2.0

- Première connexion simplifiée : depuis le réseau local, on choisit directement son mot de passe, sans code d'installation. Depuis Internet ou derrière un proxy, le code reste exigé.
- Test des connexions (TMDB, indexeur, qBittorrent, Plex ou Jellyfin) : au moment d'enregistrer, avec un bouton « Tester les connexions », et dans les pastilles de l'en-tête (verte = répond, rouge = erreur avec la raison au survol).
- Réglages regroupés par service, avec la catégorie qBittorrent modifiable et le dossier de téléchargement mieux nommé.
- Bouton « ☆ Ajouter à ma watchlist Plex » sur la fiche d'un titre (Plex seulement) : il indique si le titre y est déjà, et permet de l'ajouter ou de le retirer. Il faut le token du compte Plex.
- Messages d'erreur plus clairs quand qBittorrent, Plex ou Jellyfin sont injoignables ; en-têtes de sécurité de base.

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
