# Guide

🇫🇷 Français · [🇬🇧 English](guide.en.md) · [🇪🇸 Español](guide.es.md)

## 1. Premier lancement

1. `docker compose up -d --build`.
2. Ouvrez `http://localhost:3085` et choisissez un mot de passe (8 caractères minimum). Depuis un autre réseau que le vôtre (Internet, proxy), un **code d'installation** est demandé en plus : il s'affiche avec `docker compose logs app`.
3. Dans ⚙️ Réglages, renseignez :
   - **TMDB** : la clé API gratuite (themoviedb.org → Réglages → API) ;
   - **Indexeur** : son nom, son adresse Torznab et sa clé (Prowlarr : `http://prowlarr:9696/1/`, la clé est dans ses réglages) ;
   - **qBittorrent** : adresse, identifiants, et le dossier de destination *tel que qBittorrent le voit* ;
   - **Plex** ou **Jellyfin** (facultatif) : adresse et jeton (Jellyfin : clé API), pour repérer ce que vous avez déjà.

Les pastilles en haut de page passent au vert quand chaque service est renseigné. La **langue de l'interface** (français, English, Español) se choisit au même endroit ; par défaut, c'est celle du navigateur.

## 2. Récupérer un titre

- **Film** : cliquez sur l'affiche. La meilleure version est proposée (1080p d'abord, puis AV1 > H265 > H264, puis le plus de sources), les autres juste dessous. **Récupérer** l'envoie à qBittorrent.
- **Série** : toutes les saisons sont listées, celles qui manquent sur Plex sont cochées. Un seul bouton les envoie.
  - Pas de pack pour une saison ? Ses épisodes sont pris un par un, et les **épisodes introuvables sont signalés** en rouge.
  - **Versions ›** permet de choisir une autre version d'une saison, ou un seul épisode.
- **Acteur** : tapez son nom, ou cliquez sur un acteur dans la distribution, pour voir sa filmographie et ce qui est sur Plex.

## 3. Suivre les sorties (téléchargement automatique)

1. Onglet **📅 Calendrier** : choisissez À venir ou Récentes, une plateforme, films ou séries.
2. **＋ Suivre** sous une affiche. Une série est suivie à partir de la saison affichée.
3. Choisissez la **version exigée** (langue, codec) : rien ne part tant qu'elle n'existe pas.
4. Sur la page d'accueil (onglet Recherche), un bandeau **🔔 Nouveautés** annonce un nouvel épisode, une nouvelle saison ou un film sorti parmi vos titres suivis. Il reste 14 jours ; ✕ le masque. Un clic ouvre la fiche du titre.

Toutes les 30 minutes, l'application lit les derniers ajouts de l'indexeur (une seule demande) et ne cherche un titre que s'il y apparaît. Un titre déjà sur Plex n'est jamais repris, ni un titre déjà envoyé.

Garde-fous : CAM/TS ignorés, 48 h d'attente avant d'accepter du 720p, 6 envois au plus par passage. **Vérifier maintenant** force une recherche ; l'interrupteur **Activé / En pause** arrête tout.

L'onglet **🕘 Historique** liste tous les envois, manuels et automatiques.

## 4. En cas de problème

| Symptôme | Piste |
|---|---|
| « n'est pas configuré » | Le réglage correspondant est vide (⚙️ Réglages). |
| « Clé API … invalide » | La clé de l'indexeur est fausse ou expirée. |
| « trop de demandes » | L'indexeur limite le rythme : attendez une minute. |
| « Erreur login qBittorrent » | Adresse ou identifiants faux ; depuis Docker, `localhost` désigne le conteneur, pas votre machine (utilisez `host.docker.internal` ou le nom du conteneur). |
| « Déjà dans qBittorrent » | Normal : le torrent y est déjà, rien n'est ajouté en double. |
| Un titre suivi ne part pas | Sa ligne dans « Ma liste suivie » dit pourquoi (pas encore sorti, version exigée absente…). |
| Mot de passe oublié | Arrêtez l'application, supprimez `data/auth.json`, relancez : vous choisissez un nouveau mot de passe à l'ouverture. |

## 5. Sauvegarde

Le dossier `data/` contient vos réglages (et vos clés), la liste suivie et l'historique. Copiez-le pour sauvegarder ; ne le partagez pas.
