# Guide

🇫🇷 Français · [🇬🇧 English](guide.en.md) · [🇪🇸 Español](guide.es.md)

## 1. Premier lancement

1. Docker : `docker compose up -d` (voir l'[installation](../README.md#installation)). Windows : lancez `Findarr-Setup.exe`.
2. Ouvrez `http://localhost:3085`, choisissez la langue, votre nom d'utilisateur et un mot de passe (8 caractères minimum) ; sous Windows, le port aussi. Depuis un autre réseau que le vôtre (Internet, proxy), un **code d'installation** est demandé en plus : il s'affiche avec `docker compose logs app` (Windows : dans `%LOCALAPPDATA%\Findarr\findarr.log`).
3. Dans ⚙️ Réglages, renseignez ce qui suit ([explications pas à pas](setup.md)) :
   - **TMDB** : la clé API gratuite (themoviedb.org → Réglages → API) ;
   - **Indexeur** : son nom, son adresse Torznab et sa clé (Prowlarr : `http://prowlarr:9696/1/`, la clé est dans ses réglages) ;
   - **Client de téléchargement** (qBittorrent, Transmission, Deluge ou dossier surveillé) : adresse et identifiants. Le dossier de téléchargement peut rester vide : l'appli demande au client son dossier par défaut et l'affiche ;
   - **Plex** ou **Jellyfin** (facultatif) : adresse et jeton (Jellyfin : clé API), pour repérer ce que vous avez déjà ;
   - **Rangement** (facultatif, à régler après un premier Enregistrer) : « Surveiller ce dossier » ajoute le dossier de téléchargement du client comme dossier d'arrivée (choisissez-le avec « Parcourir… » si l'appli le voit à une autre adresse, cas de Docker), puis un dossier de destination par catégorie, proposés d'après les bibliothèques de Plex ou Jellyfin. Tant que le mode est « Simulation », rien n'est copié.

En haut de page, la pastille de chaque service est verte quand la connexion marche, rouge quand elle échoue, grise s'il n'est pas réglé. La **langue de l'interface** (français, English, Español), choisie au premier lancement, se change dans ⚙️ Réglages.

## 2. Récupérer un titre

- **Film** : cliquez sur l'affiche. La meilleure version est proposée (1080p d'abord, puis la langue, puis AV1 > H265 > H264, puis le plus de sources), les autres juste dessous. **Récupérer** l'envoie à votre client de téléchargement.
- **Série** : toutes les saisons sont listées, celles qui manquent sur Plex sont cochées. Un seul bouton les envoie.
  - Pas de pack pour une saison ? Ses épisodes sont pris un par un, et les **épisodes introuvables sont signalés** en rouge.
  - **Versions ›** permet de choisir une autre version d'une saison, ou un seul épisode.
- **Déjà sur Plex ou Jellyfin** : la fiche montre votre version et celles de l'indexeur. **🔁 Remplacer ma version** télécharge la version choisie, puis l'échange à son arrivée ; l'ancienne reste 7 jours dans la corbeille. Il faut pour cela que le Rangement soit réglé, hors Simulation, et garde les noms d'origine.
- **Acteur** : tapez son nom, ou cliquez sur un acteur dans la distribution, pour voir sa filmographie et ce qui est sur Plex.

## 3. Suivre les sorties (téléchargement automatique)

1. Onglet **📅 Calendrier** : choisissez vos pays (la France seule, la France et les États-Unis… chacun a les siens), À venir ou Récentes, une plateforme, films ou séries.
2. **＋ Suivre** sous une affiche. Une série est suivie à partir de la saison affichée.
3. Choisissez la **version exigée** (langue, codec) : rien ne part tant qu'elle n'existe pas.
4. Pour chaque titre suivi, choisissez **Auto : télécharger et ranger** ou **Manuel : me prévenir** (un bouton « Télécharger » apparaît alors quand il est disponible). Sans rien toucher, c'est Auto.
5. Sur la page d'accueil (onglet Recherche), un bandeau **🔔 Nouveautés** annonce un nouvel épisode, une nouvelle saison ou un film sorti parmi vos titres suivis. Il reste 14 jours ; ✕ le masque. Un clic ouvre la fiche du titre.

**Et les séries que vous ne suivez pas ?** Si Plex ou Jellyfin est réglé, l'accueil affiche aussi **📺 Nouvelles saisons de vos séries** : une fois par jour, toute votre bibliothèque est comparée avec TMDB. Pour chaque saison qui vous manque, l'appli dit si elle est disponible chez votre indexeur, avec trois boutons : **📥 Télécharger** (pour une saison en cours, la suite est suivie en même temps), **＋ Suivre**, ou **Ça ne m'intéresse pas** pour les séries que vous avez arrêtées (on peut les remettre, en bas de la liste). Vous êtes prévenu quand une nouvelle saison devient disponible dans la langue et le codec exigés. Une saison que vous avez eue puis effacée n'est pas proposée. Pour tout couper : ⚙️ Réglages → Serveur de médias.

Toutes les 15 minutes (réglable de 15 minutes à 2 heures, dans les réglages du téléchargement automatique), l'application lit les derniers ajouts de l'indexeur (une seule demande) et ne cherche un titre que s'il y apparaît, plus une vraie recherche par jour. Un titre déjà sur Plex n'est jamais repris, ni un titre déjà envoyé.

Garde-fous : CAM/TS ignorés, 48 h d'attente avant d'accepter du 720p, 6 envois au plus par passage. **Vérifier maintenant** force une recherche ; l'interrupteur **Activé / En pause** arrête tout.

L'onglet **🕘 Historique** liste tous les envois, manuels et automatiques.

## 4. Partager avec votre entourage

1. ⚙️ Réglages → **👥 Invités**, « Ajouter un invité » : un nom d'utilisateur (ex. « Sophie ») et un mot de passe (8 caractères minimum, différent du vôtre). Un compte par personne.
2. Dès la création, l'appli affiche un **message prêt à envoyer** (adresse, nom, mot de passe) : touchez **📋 Copier le message**, puis collez-le dans WhatsApp, un SMS ou un mail. Le mot de passe n'est plus affichable ensuite. Le bouton 🎲 en propose un. Renseignez d'abord « Adresse du site à donner aux invités » (puis Enregistrer) si vos invités n'ouvrent pas l'appli de chez vous. À la connexion, chacun remplit « Nom d'utilisateur » (vous : celui choisi au premier lancement ; laissez vide si votre installation date d'avant la 2.4 et n'a pas de nom) ; le nom de l'invité s'affiche ensuite en haut de page (« 👥 Sophie »). À sa première connexion, un petit tutoriel lui explique l'appli (bouton ❓ pour le revoir). Il peut garder un titre pour plus tard avec **☆ Ma liste** (recherche, fiche, calendrier) : sa liste apparaît sur son accueil avec l'état de chaque titre, et lui seul la voit. Avec Plex, il peut aussi toucher **Relier mon compte Plex** : il a alors « Ajouter à ma watchlist Plex » comme vous, dans sa propre watchlist, et « Ma liste » y est recopiée.
3. Un invité cherche des films, séries et acteurs, voit ce qui est déjà sur Plex ou Jellyfin et le calendrier des sorties. Il n'a ni réglages, ni historique, ni titres suivis, ni téléchargements.
4. Pour qu'il puisse aussi récupérer des titres, cochez « Peut télécharger » sur son compte : il voit alors les versions disponibles et le bouton 📥 Récupérer, et ses envois sont marqués à son nom dans l'historique.
5. Sans le droit de télécharger, l'invité voit **🙋 Faire une demande** sur un titre absent de Plex. Vous la recevez dans l'onglet **🙋 Demandes** : l'appli dit si le titre est disponible, et un bouton suffit pour le télécharger, ou pour qu'il parte tout seul dès sa sortie. La réponse est gardée 30 minutes : « 🔄 Vérifier maintenant » la refait tout de suite. « Voir les versions » permet d'en choisir une autre, « ✕ Refuser » de dire non. L'invité suit l'état dans « Mes demandes » sur son accueil. Une fenêtre lui propose aussi d'être prévenu sur son appareil quand c'est prêt (adresse en https ; sur iPhone, elle explique comment ajouter l'appli à l'écran d'accueil).
6. « Changer le mot de passe » ou « Supprimer » déconnecte cet invité, et lui seul (un nouveau message d'invitation est proposé après un changement).

## 5. En cas de problème

| Symptôme | Piste |
|---|---|
| « n'est pas configuré » | Le réglage correspondant est vide (⚙️ Réglages). |
| « Clé API … invalide » | La clé de l'indexeur est fausse ou expirée. |
| « … limite les demandes » | L'indexeur limite le rythme : attendez une minute. |
| « … injoignable », « … refuse l'identifiant ou le mot de passe » | Voir [Une connexion reste rouge](setup.md#rouge). |
| « Déjà dans qBittorrent » | Normal : le torrent y est déjà, rien n'est ajouté en double. |
| Un titre suivi ne part pas | Sa ligne dans « Ma liste suivie » dit pourquoi (pas encore sorti, version exigée absente…). |
| Un comportement bizarre, difficile à expliquer | Activez « 🩺 Journal de mes sessions » dans ⚙️ Réglages, refaites le geste, puis « Télécharger le journal ». Il contient des titres : relisez-le avant de l'envoyer. |
| Mot de passe oublié | Arrêtez l'application, supprimez `auth.json` dans le [dossier des réglages](#6-sauvegarde), relancez : vous choisissez un nouveau nom et un nouveau mot de passe à l'ouverture (les comptes invités sont supprimés avec ce fichier : à recréer). |

## 6. Sauvegarde

Vos réglages (et vos clés), la liste suivie et l'historique sont dans un seul dossier : `data/`, à côté de `docker-compose.yml`, ou `%LOCALAPPDATA%\Findarr` sous Windows. Copiez-le pour sauvegarder ; ne le partagez pas.
