# kesal-findarr

🇫🇷 Français · [🇬🇧 English](README.en.md) · [🇪🇸 Español](README.es.md)

**Cherchez un film ou une série, voyez ce que vous avez déjà sur Plex, et envoyez la meilleure version à votre client de téléchargement en un clic.** Suivez les sorties des plateformes : ce qui paraît est récupéré tout seul, dans la version que vous avez choisie.

Une seule petite application web (un conteneur, un port), qui parle à **TMDB**, à votre **indexeur Torznab** (Prowlarr, Jackett ou un tracker compatible), à **Plex** ou **Jellyfin** (facultatif) et à votre **client de téléchargement** (qBittorrent, Transmission, Deluge, ou un dossier surveillé). Aucun serveur tiers, aucune télémétrie, aucune vérification de mise à jour.

Un **gestionnaire de demandes et de téléchargements** léger et auto-hébergé pour **Plex** et **Jellyfin**, écrit en **Rust** (image Docker de 10 Mo à télécharger, quelques dizaines de Mo de mémoire). Une petite alternative à Sonarr/Radarr et Overseerr pour une famille : téléchargement automatique des nouveaux épisodes, calendrier des sorties des plateformes, comptes invités qui peuvent faire des demandes.

**Et elle range.** Une fois le téléchargement fini, le fichier est reconnu et mis au bon endroit de votre bibliothèque : copié (l'original reste, pour continuer à partager) ou déplacé, avec son nom d'origine ou renommé, comme vous voulez. Rien n'est écrit tant que vous ne sortez pas du mode simulation.

<p align="center">
  <img src="docs/fr/recherche.jpg" alt="Recherche" width="49%">
  <img src="docs/fr/rangement.jpg" alt="Rangement" width="49%">
</p>
<p align="center">
  <img src="docs/fr/calendrier.jpg" alt="Calendrier" width="49%">
  <img src="docs/fr/versions.jpg" alt="Versions" width="49%">
</p>
<p align="center">
  <img src="docs/fr/premier-lancement.jpg" alt="Premier lancement" width="40%">
  <img src="docs/fr/mobile-saisons.jpg" alt="Saisons sur téléphone" width="22%">
</p>

## Ce que ça fait

**Chercher**
- Films, séries et acteurs, avec suggestions pendant la frappe et tolérance aux fautes de frappe (« frenshie shor » trouve *Frenchie Shore*).
- Distribution cliquable : la filmographie d'un acteur, avec ce que vous avez déjà sur Plex.
- Ce qui est déjà sur Plex est repéré **épisode par épisode** : une saison à moitié présente ne propose que ce qui manque.

**Récupérer**
- La meilleure version est choisie pour vous : 1080p en priorité absolue (4K seulement s'il n'y a pas de 1080p), puis la langue (français avant VOSTFR, réglable), puis AV1 > H265 > H264, puis le plus de sources. Taille, sources, codec et délai estimé sont affichés.
- **Une saison en un clic.** Pas de pack ? Les épisodes sont pris un par un, et l'application **signale ceux qui manquent**.
- **Plusieurs saisons d'un coup** : toutes les saisons absentes de Plex sont cochées, un seul bouton les envoie.
- **Remplacer une version** : la fiche d'un titre déjà sur Plex montre la vôtre (qualité, codec, poids) et celles de l'indexeur. « 🔁 Remplacer ma version » télécharge la nouvelle, l'échange à son arrivée et garde l'ancienne 7 jours.

**Suivre les sorties**
- Calendrier des sorties (nouveaux films, nouvelles séries, nouvelles saisons, prochains épisodes) de Netflix, Prime Video, Disney+, Apple TV+, Canal+ et Paramount+, d'après TMDB.
- Un clic sur « ＋ Suivre ». En **Auto**, le titre est téléchargé dès qu'il apparaît chez votre indexeur, s'il n'est pas déjà sur Plex. En **Manuel**, vous êtes prévenu et vous décidez.
- **Alertes sur la page d'accueil** : un nouvel épisode, une nouvelle saison ou la sortie d'un film suivi s'affiche sous la recherche pendant 14 jours (ou jusqu'au ✕), avec son état : déjà sur Plex, envoyé au client de téléchargement ou pas encore récupéré.
- **Nouvelles saisons de vos séries** : une fois par jour, toutes les séries de votre Plex ou Jellyfin sont comparées avec TMDB, sans avoir à les suivre. Les saisons sorties après votre dernière s'affichent sur l'accueil, avec ce qui est disponible chez votre indexeur, et vous êtes prévenu quand une nouvelle y arrive. Rien n'est téléchargé tout seul ; se coupe dans ⚙️ Réglages.
- Vous exigez la version voulue : langue (MULTI VFF, MULTI, français, peu importe) et codec (H265, H265 ou AV1, AV1, peu importe). Tant qu'elle n'existe pas, rien ne part.
- Garde-fous : versions CAM/TS ignorées, 48 h d'attente avant d'accepter du 720p, 6 téléchargements au plus par passage, jamais deux fois le même titre.

**Et aussi** : historique des envois (manuels et automatiques), mot de passe, indexeur / langue / pays réglables, interface en **français, anglais et espagnol**.

Guide d'utilisation : [docs/guide.md](docs/guide.md)

## Installation

Pour commencer, il suffit d'une clé **TMDB** gratuite. Pour télécharger, il faut aussi un client (**qBittorrent**, **Transmission** ou **Deluge** avec leur interface web ; tout autre via un *dossier surveillé*) et un indexeur Torznab (Prowlarr, Jackett ou un tracker compatible).

**Première fois ? [Tout est expliqué pas à pas](docs/setup.md)** : la clé TMDB, qBittorrent, l'indexeur, quelle adresse mettre, que faire quand ça reste rouge.

### Docker (NAS, Linux, Mac)

L'image est toute prête, pour PC et pour ARM 64 bits : rien à compiler.

```bash
mkdir findarr && cd findarr
curl -O https://raw.githubusercontent.com/keketrial/kesal-findarr/main/docker-compose.yml
docker compose up -d
```

Ouvrez **http://localhost:3085**. Au premier lancement, choisissez la langue, votre nom d'utilisateur et votre mot de passe, puis renseignez ⚙️ Réglages (TMDB, indexeur, client de téléchargement, Plex ou Jellyfin) : chaque connexion est testée dès l'enregistrement. Depuis un autre réseau que le vôtre (Internet, proxy), un code d'installation affiché par `docker compose logs app` est demandé en plus.

À régler ensuite, puis `docker compose up -d` pour appliquer. Le port et le compte s'écrivent dans un fichier `.env` à côté de `docker-compose.yml` ([modèle](.env.example)), les dossiers dans `docker-compose.yml` :

- **Le port** : `APP_PORT=8080` pour ouvrir l'appli sur le port 8080.
- **Vos dossiers**, pour que l'appli range les fichiers : montez **un seul dossier** qui contient les téléchargements et la bibliothèque (`- /chemin/vers/medias:/media`). La copie est alors instantanée et ne prend pas de place en plus, sauf si le disque ne le permet pas (exFAT, certains dossiers réseau). Avec deux volumes séparés, chaque fichier est recopié en entier.
- **Votre compte** : `PUID` et `PGID` (tapez `id` pour les connaître ; 1000 par défaut), pour que les fichiers rangés vous appartiennent. `0` = root.

Mise à jour : `docker compose pull && docker compose up -d`.

### Windows

Téléchargez **[Findarr-Setup.exe](https://github.com/keketrial/kesal-findarr/releases/latest/download/Findarr-Setup.exe)** et lancez-le (Windows 10 ou 11, 64 bits) : pas besoin de Docker ni d'être administrateur. Findarr s'ouvre dans votre navigateur et reste près de l'horloge (clic droit → Quitter). Au premier lancement, vous choisissez la langue, votre nom d'utilisateur, votre mot de passe et le port.

- Le programme n'est pas signé (un certificat est payant) : Windows peut afficher « Windows a protégé votre ordinateur ». Cliquez sur *Informations complémentaires*, puis *Exécuter quand même*.
- Pour l'ouvrir depuis un autre appareil de la maison, acceptez la demande du pare-feu Windows.
- Réglages et journal : `%LOCALAPPDATA%\Findarr`. Les variables ci-dessous peuvent s'écrire dans un fichier `findarr.env` de ce dossier.
- Mise à jour : relancez le nouvel installateur, vos réglages sont gardés.

### À partir du code

```bash
git clone https://github.com/keketrial/kesal-findarr.git && cd kesal-findarr
docker compose -f docker-compose.yml -f docker-compose.build.yml up -d --build
```

### Réglages

Tout l'essentiel est dans ⚙️ Réglages, et ce que vous y enregistrez passe avant les variables d'environnement. Vous n'avez donc besoin d'aucune variable pour commencer. Les réglages sont conservés dans `./data` (Windows : `%LOCALAPPDATA%\Findarr`) : à sauvegarder, ce dossier contient vos clés.

| Variable | Rôle |
|---|---|
| `APP_PORT` | Docker : port de l'appli sur la machine (`3085`). Windows : il se choisit au premier lancement et dans ⚙️ Réglages |
| `PUID`, `PGID`, `UMASK` | Docker : compte à qui appartiennent les fichiers rangés (`1000`), droits des fichiers créés (`022`) |
| `APP_USER`, `APP_PASSWORD` | Nom et mot de passe fixés (sinon : vous les choisissez à la première ouverture) |
| `INDEXER_NAME`, `INDEXER_URL`, `INDEXER_KEY` | Votre indexeur Torznab (ex. `http://prowlarr:9696/1/`) |
| `TMDB_KEY`, `TMDB_LANGUAGE`, `TMDB_REGION` | Clé TMDB, langue des titres (`fr-FR`), pays des plateformes (`FR`) ; par défaut ils suivent la langue de l'interface |
| `APP_LANG` | Langue des messages du serveur avant la première visite (`fr`, `en`, `es`) ; ensuite elle suit celle de l'interface |
| `DOWNLOADER` | Client de téléchargement : `qbittorrent` (défaut), `transmission`, `deluge` ou `folder` (dépose les .torrent dans `DOWNLOAD_FOLDER`) |
| `QBIT_URL`, `QBIT_USER`, `QBIT_PASS` | Adresse et identifiants du client choisi (le nom `QBIT_*` est gardé pour les installations existantes ; Deluge n'a que le mot de passe) |
| `QBIT_SAVEPATH`, `QBIT_CATEGORY` | Dossier de téléchargement vu par le client (vide = son dossier par défaut, détecté), catégorie ou étiquette (`arr`) |
| `DOWNLOAD_PATHS` | Avancé, rarement utile : correspondance « chemin vu par le client = chemin ici », une par ligne, pour les dossiers du client autres que son dossier de téléchargement (celui-ci se règle dans le Rangement, avec « Parcourir… ») |
| `PLEX_URL`, `PLEX_TOKEN` | Plex, facultatif |
| `JELLYFIN_URL`, `JELLYFIN_KEY` | Jellyfin, facultatif (clé API : Tableau de bord → Clés API) |
| `MEDIA_SERVER` | `plex` ou `jellyfin` ; vide = celui qui est renseigné |
| `DOWNLOAD_SPEED_MBPS`, `PROCESSING_TIME_SECONDS` | Pour le délai estimé |
| `TRUST_PROXY` | Nombre de proxys devant l'appli : `1` derrière un proxy inverse, `2` s'il y en a un autre devant (`true` vaut `1`) |
| `FRAME_ANCESTORS` | Adresses des tableaux de bord (Organizr…) autorisés à afficher l'appli dans un cadre, par exemple `http://192.168.1.5:7575`. Vide : aucun |
| `PUBLIC_URL` | Adresse publique à mettre dans le message d'invitation des invités |
| `RELEASE_LANG` | `fr` (défaut : français d'abord, VOSTFR en dernier), `vostfr` ou `any` (seulement codec et sources) ; réglable aussi dans ⚙️ Réglages |
| `AUTH=off` | Désactive le mot de passe (seulement si un proxy d'authentification est devant, avec `TRUST_PROXY`) |
| `ALLOWED_HOSTS` | Avec `AUTH=off` et sans `TRUST_PROXY` : noms de domaine sous lesquels l'appli accepte d'être ouverte, séparés par des virgules. Les adresses IP et les noms du réseau local (`nas.local`…) le sont toujours |
| `RANGEMENT=off` | Retire l'onglet Rangement |
| `MCP_TOKEN` | Ouvre l'appli à un assistant IA ([voir plus bas](#assistant-ia-mcp-facultatif)) |

**Indexeurs de secours.** Dans ⚙️ Réglages → Indexeur, ajoutez-en jusqu'à 3 : ils sont interrogés quand le principal est en panne (et, en option, quand il ne trouve rien). Le suivi automatique n'accepte d'eux que les résultats portant le numéro TMDB du titre.

Plex, Jellyfin ou votre client de téléchargement sur la machine hôte : utilisez `http://host.docker.internal:PORT`. Un fichier `docker-compose.override.yml` (ignoré par git) permet d'ajouter vos réseaux Docker ou un DNS.

### Rangement des téléchargements (facultatif)

L'onglet **🗂️ Rangement** (propriétaire seulement) range ce que votre client a téléchargé dans votre bibliothèque : il reconnaît chaque titre avec TMDB, choisit le bon dossier (films, séries, dessins animés, téléréalité, documentaires, spectacles), garde le nom d'origine ou renomme proprement, copie ou déplace (au choix ; la copie ne double pas l'espace quand le système de fichiers le permet), puis prévient Plex ou Jellyfin. Il repère les doublons, remplace une version par une meilleure, met vos séries en ordre (un seul dossier par série, nommé comme sur TMDB), et tout se défait depuis l'historique (une version remplacée reste 7 jours dans la corbeille). C'est l'ancienne application kesal-rangeur, désormais intégrée.

- **Rien n'est écrit au départ** : il démarre en *simulation* (il propose, il ne touche à rien). Passez en *Manuel* (vous validez chaque élément) ou *Auto* quand le résultat vous convient.
- **Tout se règle au même endroit : ⚙️ Réglages.** Les connexions (TMDB, Plex/Jellyfin, client de téléchargement) y sont saisies une seule fois, et le bloc « 🗂️ Rangement » de la même page (mêmes champs, même bouton Enregistrer) suit le trajet d'un fichier : le **dossier d'arrivée** est le dossier de téléchargement du client, détecté et proposé en un clic ; les **dossiers de destination** sont proposés d'après vos bibliothèques Plex ou Jellyfin ; les noms de fichiers et les options avancées ont des valeurs par défaut. Le mode (Simulation, Manuel, Auto) se choisit en haut de l'onglet Rangement. Il faut seulement lui donner accès aux dossiers : décommentez le volume dans `docker-compose.yml` (un seul dossier qui contient téléchargements et bibliothèque ; sous Windows, rien à faire). Avec Docker, les chemins sont ceux **vus depuis le conteneur**.
- **Supprimer** (sur « À ranger » et « À trier ») : l'élément quitte la liste et le dossier d'arrivée, mais il va d'abord dans une corbeille (`.kesal-corbeille`, dans ce dossier) et n'est effacé qu'après 7 jours. Il faut pour cela monter le dossier de téléchargement **en écriture** ; la bibliothèque n'est jamais touchée.
- Ses réglages sont gardés dans le dossier `rangement/`, à côté des autres. `RANGEMENT=off` désactive l'onglet.

### Assistant IA (MCP, facultatif)

`kesal-findarr mcp` est un serveur [MCP](https://modelcontextprotocol.io) : Claude Code, Claude Desktop ou tout client MCP peut, **à votre demande**, chercher un titre, voir s'il est déjà sur Plex ou Jellyfin, choisir une version et l'envoyer à votre client de téléchargement, gérer le suivi automatique, les alertes et les demandes des invités, et piloter le Rangement. Fermé par défaut : il s'active avec la variable `MCP_TOKEN` (32 caractères au moins, par exemple `openssl rand -hex 24`). Le jeton agit comme le propriétaire mais seulement sur une liste de routes : il n'ouvre ni les réglages (clés, adresses), ni les comptes invités, ni le mot de passe. Le rangement reste en simulation tant que vous n'avez pas explicitement dit le contraire. Installation et liste des outils : [docs/mcp.md](docs/mcp.md) (en anglais).

```sh
claude mcp add kesal-findarr -- docker exec -i findarr-app-1 kesal-findarr mcp
```

`findarr-app-1` est le nom du conteneur avec l'installation ci-dessus ; `docker ps` affiche le vôtre.

### Invités (famille, amis)

Dans ⚙️ Réglages → **Invités**, créez **un compte par personne** : un nom d'utilisateur et un mot de passe. Ils se connectent sur la même page que vous. Un invité peut chercher films, séries et acteurs, voir ce qui est déjà sur Plex ou Jellyfin et consulter le calendrier des sorties. Les réglages, l'historique, les titres suivis, votre watchlist et les alertes lui sont fermés **côté serveur** (pas seulement masqués).

Par défaut, **un invité ne peut pas télécharger** : l'indexeur n'est pas interrogé pour lui et il ne voit pas les téléchargements en cours. Cochez « Peut télécharger » sur son compte pour qu'il puisse chercher une version et l'envoyer au client de téléchargement ; ses envois sont marqués à son nom dans l'historique. Le droit s'applique tout de suite. Changer le mot de passe d'un invité ou le supprimer le déconnecte, sans toucher aux autres.

**Message d'invitation.** Après la création d'un compte (ou le changement de son mot de passe), l'appli affiche un message prêt à envoyer — adresse du site, nom d'utilisateur, mot de passe — avec un bouton **📋 Copier le message** (et **📤 Partager** sur téléphone). Le mot de passe n'est conservé que haché : c'est le seul moment où on peut le copier. Le bouton 🎲 propose un mot de passe lisible. Le champ « Adresse du site à donner aux invités » (ou `PUBLIC_URL`) fixe l'adresse écrite dans le message ; sans lui, c'est l'adresse où vous consultez l'appli, et un avertissement signale qu'une adresse du réseau local ne marchera pas chez eux.

**Aide de première connexion.** Sur l'écran de connexion, la case **Connexion automatique** est cochée d'office (session de 30 jours sur l'appareil) ; décochée, la session s'efface à la fermeture du navigateur. À sa première connexion, un invité voit un petit tutoriel en 5 étapes (rouvrable avec le bouton ❓).

**Watchlist Plex des invités.** Avec Plex, un invité peut toucher **Relier mon compte Plex** (sur son accueil ou sur une fiche) : il s'identifie sur la page de Plex, puis **☆ Ajouter à ma watchlist Plex** écrit dans *sa* watchlist, jamais dans celle du propriétaire. Les titres de « Ma liste » y sont recopiés. L'appli conserve son jeton Plex (accès à son compte) dans le fichier `plexlinks.json` de ses réglages jusqu'à ce qu'il le délie, que Plex le refuse ou que l'invité soit supprimé.

**Ma liste.** Tant qu'il n'a pas relié de compte Plex, ou avec Jellyfin, un invité dispose de sa propre liste « à voir » — bouton **☆ Ma liste** sur les résultats de recherche, sur la fiche d'un titre et sur les cartes du calendrier. Elle s'affiche sur son accueil avec l'état de chaque titre (« ✅ Disponible sur Plex » ou « Pas encore sur Plex »), fonctionne aussi avec Jellyfin, et personne d'autre ne la voit. 200 titres au plus ; supprimer l'invité efface sa liste.

**Demandes.** Un invité sans droit de téléchargement voit, sur la fiche d'un titre absent de Plex ou Jellyfin, un bouton **🙋 Faire une demande** (avec une précision facultative). Vous les recevez dans l'onglet **🙋 Demandes** (pastille du nombre, bandeau sur l'accueil) : un seul dossier par titre même si plusieurs invités le demandent. Pour une série déjà en partie sur le serveur, la demande porte sur les saisons manquantes (ou sur une seule, au choix de l'invité) et se ferme quand elles sont complètes. L'appli vérifie elle-même chaque demande chez votre indexeur et propose le bouton qui convient : « 📥 Télécharger » si une bonne version est en ligne (pour une série en cours, la suite est ensuite suivie) ; « 🤖 Attendre la bonne version » s'il n'en existe pas dans la langue et le codec choisis pour le téléchargement automatique ; « 🤖 Télécharger dès que possible » si le titre n'est pas encore sorti. L'invité est prévenu et suit l'état dans « Mes demandes » sur son accueil. Un film ou une saison récupérés depuis leur fiche ferment aussi la demande. Vingt demandes en attente au plus par invité.

**Notifications.** Le propriétaire (⚙️ Réglages → **🔔 Notifications**) et chaque invité (sur son accueil) peuvent les activer sur leur téléphone ou leur ordinateur, sans application à installer. Le propriétaire est prévenu d'une nouvelle demande, d'un téléchargement lancé (suivi automatique ou invité), d'un titre suivi disponible ou arrivé dans la bibliothèque et d'une nouvelle saison disponible pour une de ses séries, au choix ; l'invité, quand sa demande est acceptée, refusée ou disponible (juste après son rangement, dès que Plex ou Jellyfin montre le titre). Le propriétaire peut aussi recevoir ces messages par **Home Assistant**, **ntfy** ou **Discord**. Les notifications sur l'appareil demandent une adresse en **https** ; sur iPhone et iPad, il faut d'abord ajouter l'appli à l'écran d'accueil (bouton Partager) et l'ouvrir depuis cette icône.

## Sécurité

- Un mot de passe protège toute l'interface et toute l'API ; cinq essais ratés bloquent l'adresse 15 minutes. Des comptes « invités » facultatifs ouvrent un accès limité (voir plus haut).
- **N'exposez pas le port directement sur Internet.** Passez par un VPN (Tailscale, WireGuard) ou un proxy inverse en HTTPS. Voir [SECURITY.md](SECURITY.md).

## Vie privée

L'application contacte seulement : TMDB (vos recherches et les identifiants des titres), votre indexeur, Plex ou Jellyfin et le client de téléchargement que vous avez configurés. Avec Plex, elle contacte aussi plex.tv pour votre watchlist et pour les invités qui relient leur compte. Votre navigateur charge les affiches depuis `image.tmdb.org`. Rien d'autre : pas de compteur d'installations, pas de vérification de mise à jour.

Si vous activez les notifications : sur un appareil, elles passent par le service du navigateur (Google, Mozilla, Apple ou Microsoft), **chiffrées** de bout en bout ; par Home Assistant, ntfy ou Discord, le texte (titre demandé, nom de l'invité) est envoyé au service que vous avez choisi. Les jetons et les appareils inscrits sont dans le fichier `notify.json` de ses réglages.

## Limites

- Interface en français, anglais et espagnol (choix dans ⚙️ Réglages ; par défaut, la langue du navigateur). Les noms de plateformes et de versions restent ceux des releases.
- Les noms de version exigés (MULTI, VFF…) sont ceux des releases francophones. « Peu importe » désactive le filtre.
- Plex ou Jellyfin, un seul à la fois (pas Emby) ; qBittorrent, Transmission, Deluge ou un dossier surveillé pour le téléchargement (le Rangement sait qu'un téléchargement est fini avec ces trois clients). Jellyfin : la reconnaissance se fait par l'identifiant TMDB des fiches, donc les films et séries doivent y être identifiés (bibliothèques de type Films / Séries).
- L'indexeur doit gérer la recherche par identifiant TMDB (`tmdbid`) pour de bons résultats ; sinon la recherche retombe sur le titre.
- Les dates de sortie des films sont celles de TMDB (sortie en salle), pas la date d'arrivée sur la plateforme.
- Pour les séries, TMDB sait ce qui est au catalogue d'une plateforme mais pas quel épisode y est : le calendrier ne liste que les séries de la chaîne de la plateforme ou de ses partenaires directs (Hulu/ABC/FX pour Disney+, CBS pour Paramount+…). Une série sous licence d'une autre chaîne peut donc manquer.
- Pas de gestion de la musique. Un seul propriétaire ; les autres personnes sont des comptes invités (accès limité).

## Développement

```bash
cd server && cargo test                   # tests du serveur (Rust)
cd server && cargo run                    # serveur sur http://localhost:3085 (STATIC_DIR=../frontend/build pour l'interface)
cd frontend && npm ci && npm start        # interface en développement (proxy vers localhost:3085)
```

## Mentions

Ce produit utilise l'API TMDB mais n'est ni approuvé ni certifié par TMDB.

Cet outil automatise des recherches et l'envoi de fichiers .torrent à *votre* client. Il ne fournit ni indexeur ni contenu. Vous êtes responsable de ce que vous téléchargez, qui doit respecter les lois de votre pays.

## Licence

[GPL v3](LICENSE) depuis la 2.1.0 (le rangement vient de kesal-rangeur, sous GPL). Les versions jusqu'à la 2.0.1 restent sous licence MIT.
