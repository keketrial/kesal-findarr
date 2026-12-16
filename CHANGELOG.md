# Changelog

## 1.3.0

- **Alertes sur la page d'accueil** : un bandeau « 🔔 Nouveautés de vos titres suivis » annonce un nouvel épisode, une nouvelle saison ou la sortie d'un film suivi (14 jours, ou jusqu'au ✕ ; « Tout masquer »). Chaque alerte dit si le titre est déjà sur Plex, envoyé à qBittorrent ou pas encore récupéré ; un clic ouvre la fiche.
- Une série suivie qui était « à jour » est de nouveau surveillée quand un nouvel épisode ou une nouvelle saison sort (avant, elle n'était plus vérifiée).
- « En cours de récupération » : un téléchargement terminé reste affiché 15 minutes (« ✅ Terminé »), puis disparaît de la liste au lieu de s'y empiler indéfiniment (réglable avec `FINISHED_VISIBLE_MIN`).
- Navigation refaite : chaque écran (onglet, réglages, fiche d'un titre, saison, acteur) a sa place dans l'historique du navigateur. Le bouton Retour (ou le balayage sur mobile) revient à l'écran précédent, tel qu'on l'a laissé, au lieu de quitter l'appli ; Avancer fonctionne aussi. Les boutons « ← Retour », « ← Autre résultat » et « ← Toutes les saisons » font la même chose.
- Les réglages sont une page à part (sans les onglets Recherche, Calendrier et Historique), avec un bloc par service et une barre « Enregistrer » toujours visible. Après l'enregistrement, on revient à l'écran d'avant.
- Chaque écran a une adresse (#search, #calendar, #history, #settings) : recharger la page ou la mettre en favori ramène au même écran.
- Une réponse du serveur qui arrive après qu'on a changé d'écran n'affiche plus rien par erreur.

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
