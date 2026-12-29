# Guide

🇫🇷 Français · [🇬🇧 English](guide.en.md) · [🇪🇸 Español](guide.es.md)

## 1. Premier lancement

1. Docker : `docker compose up -d` (voir l'[installation](../README.md#installation)). Windows : lancez `Findarr-Setup.exe`.
2. Ouvrez `http://localhost:3085`, choisissez la langue, votre nom d'utilisateur et un mot de passe (8 caractères minimum) ; sous Windows, le port aussi. Depuis un autre réseau que le vôtre (Internet, proxy), un **code d'installation** est demandé en plus : il s'affiche avec `docker compose logs app`.
3. Dans ⚙️ Réglages, renseignez :
   - **TMDB** : la clé API gratuite (themoviedb.org → Réglages → API) ;
   - **Indexeur** : son nom, son adresse Torznab et sa clé (Prowlarr : `http://prowlarr:9696/1/`, la clé est dans ses réglages) ;
   - **Client de téléchargement** (qBittorrent, Transmission, Deluge ou dossier surveillé) : adresse et identifiants. Le dossier de téléchargement peut rester vide : l'appli demande au client son dossier par défaut et l'affiche ;
   - **Plex** ou **Jellyfin** (facultatif) : adresse et jeton (Jellyfin : clé API), pour repérer ce que vous avez déjà ;
   - **Rangement** (facultatif, à régler après un premier Enregistrer) : « Surveiller ce dossier » ajoute le dossier de téléchargement du client comme dossier d'arrivée (choisissez-le avec « Parcourir… » si l'appli le voit à une autre adresse, cas de Docker), puis un dossier de destination par catégorie, proposés d'après les bibliothèques de Plex ou Jellyfin. Tant que le mode est « Simulation », rien n'est copié.

Les pastilles en haut de page passent au vert quand chaque service est renseigné. La **langue de l'interface** (français, English, Español) se choisit au même endroit ; par défaut, c'est celle du navigateur.

## 2. Récupérer un titre

- **Film** : cliquez sur l'affiche. La meilleure version est proposée (1080p d'abord, puis AV1 > H265 > H264, puis le plus de sources), les autres juste dessous. **Récupérer** l'envoie à qBittorrent.
- **Série** : toutes les saisons sont listées, celles qui manquent sur Plex sont cochées. Un seul bouton les envoie.
  - Pas de pack pour une saison ? Ses épisodes sont pris un par un, et les **épisodes introuvables sont signalés** en rouge.
  - **Versions ›** permet de choisir une autre version d'une saison, ou un seul épisode.
- **Acteur** : tapez son nom, ou cliquez sur un acteur dans la distribution, pour voir sa filmographie et ce qui est sur Plex.

## 3. Suivre les sorties (téléchargement automatique)

1. Onglet **📅 Calendrier** : choisissez vos pays (la France seule, la France et les États-Unis… chacun a les siens), À venir ou Récentes, une plateforme, films ou séries.
2. **＋ Suivre** sous une affiche. Une série est suivie à partir de la saison affichée.
3. Choisissez la **version exigée** (langue, codec) : rien ne part tant qu'elle n'existe pas.
4. Sur la page d'accueil (onglet Recherche), un bandeau **🔔 Nouveautés** annonce un nouvel épisode, une nouvelle saison ou un film sorti parmi vos titres suivis. Il reste 14 jours ; ✕ le masque. Un clic ouvre la fiche du titre.

Toutes les 15 minutes (réglable de 15 minutes à 2 heures, dans les réglages du téléchargement automatique), l'application lit les derniers ajouts de l'indexeur (une seule demande) et ne cherche un titre que s'il y apparaît. Un titre déjà sur Plex n'est jamais repris, ni un titre déjà envoyé.

Garde-fous : CAM/TS ignorés, 48 h d'attente avant d'accepter du 720p, 6 envois au plus par passage. **Vérifier maintenant** force une recherche ; l'interrupteur **Activé / En pause** arrête tout.

L'onglet **🕘 Historique** liste tous les envois, manuels et automatiques.

## 4. Partager avec votre entourage

1. ⚙️ Réglages → **👥 Invités**, « Ajouter un invité » : un nom d'utilisateur (ex. « Sophie ») et un mot de passe (8 caractères minimum, différent du vôtre). Un compte par personne.
2. Dès la création, l'appli affiche un **message prêt à envoyer** (adresse, nom, mot de passe) : touchez **📋 Copier le message**, puis collez-le dans WhatsApp, un SMS ou un mail. Le mot de passe n'est plus affichable ensuite. Le bouton 🎲 en propose un. Renseignez d'abord « Adresse du site à donner aux invités » (puis Enregistrer) si vos invités n'ouvrent pas l'appli de chez vous. À la connexion, l'invité remplit « Nom d'utilisateur » (vous, propriétaire, laissez-le vide) ; son nom s'affiche ensuite en haut de page (« 👥 Sophie »). À sa première connexion, un petit tutoriel lui explique l'appli (bouton ❓ pour le revoir). Il peut garder un titre pour plus tard avec **☆ Ma liste** (recherche, fiche, calendrier) : sa liste apparaît sur son accueil avec l'état de chaque titre, et lui seul la voit. Avec Plex, il peut aussi toucher **Relier mon compte Plex** : il a alors « Ajouter à ma watchlist Plex » comme vous, dans sa propre watchlist, et « Ma liste » y est recopiée.
3. Un invité cherche des films, séries et acteurs, voit ce qui est déjà sur Plex ou Jellyfin et le calendrier des sorties. Il n'a ni réglages, ni historique, ni titres suivis, ni téléchargements.
4. Pour qu'il puisse aussi récupérer des titres, cochez « Peut télécharger » sur son compte : il voit alors les versions disponibles et le bouton 📥 Récupérer, et ses envois sont marqués à son nom dans l'historique.
5. Sans le droit de télécharger, l'invité voit **🙋 Faire une demande** sur un titre absent de Plex. Vous la recevez dans l'onglet **🙋 Demandes** : « Ouvrir la fiche » pour choisir une version et la récupérer, puis « ✓ Traitée » (ou « ✕ Refuser »). L'invité suit l'état dans « Mes demandes » sur son accueil.
6. « Changer le mot de passe » ou « Supprimer » déconnecte cet invité, et lui seul (un nouveau message d'invitation est proposé après un changement).

## 5. En cas de problème

| Symptôme | Piste |
|---|---|
| « n'est pas configuré » | Le réglage correspondant est vide (⚙️ Réglages). |
| « Clé API … invalide » | La clé de l'indexeur est fausse ou expirée. |
| « trop de demandes » | L'indexeur limite le rythme : attendez une minute. |
| « Erreur login qBittorrent » | Adresse ou identifiants faux ; depuis Docker, `localhost` désigne le conteneur, pas votre machine (utilisez `host.docker.internal` ou le nom du conteneur). |
| « Déjà dans qBittorrent » | Normal : le torrent y est déjà, rien n'est ajouté en double. |
| Un titre suivi ne part pas | Sa ligne dans « Ma liste suivie » dit pourquoi (pas encore sorti, version exigée absente…). |
| Mot de passe oublié | Arrêtez l'application, supprimez `data/auth.json`, relancez : vous choisissez un nouveau mot de passe à l'ouverture (les comptes invités sont supprimés avec ce fichier : à recréer). |

## 6. Sauvegarde

Le dossier `data/` contient vos réglages (et vos clés), la liste suivie et l'historique. Copiez-le pour sauvegarder ; ne le partagez pas.
