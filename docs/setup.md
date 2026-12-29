# Première configuration, pas à pas

🇫🇷 Français · [🇬🇧 English](setup.en.md) · [🇪🇸 Español](setup.es.md)

<a id="debut"></a>
## De quoi avez-vous besoin ?

| | Obligatoire ? | À quoi ça sert |
|---|---|---|
| [Clé TMDB](#tmdb) | **Oui** (gratuite) | Chercher les films et séries, les affiches, le calendrier |
| [Indexeur](#indexer) | Pour télécharger | Trouver les versions disponibles |
| [Client de téléchargement](#client) | Pour télécharger | Télécharger les fichiers (qBittorrent, Transmission, Deluge…) |
| [Plex ou Jellyfin](#plex) | Non | Voir ce que vous avez déjà |

**Sans indexeur, l'appli marche quand même** : recherche, calendrier, demandes des invités, rangement de vos fichiers. Vous pourrez l'ajouter plus tard.

Tout se règle dans **⚙️ Réglages**. Faites un bloc à la fois, puis **💾 Enregistrer** : une ligne ✅ ou ❌ à côté du titre dit si la connexion marche. En cas de ❌, voir [Une connexion reste rouge](#rouge).

<a id="adresse"></a>
## Quelle adresse mettre ?

C'est ce qui bloque le plus souvent. Elle dépend de l'endroit où tournent Findarr et l'autre logiciel :

| Findarr | L'autre logiciel | Adresse |
|---|---|---|
| Windows | Sur le même PC | `http://localhost:PORT` |
| Docker | Sur la même machine | `http://host.docker.internal:PORT` |
| Docker | Dans le même fichier `docker-compose.yml` | `http://nom-du-service:PORT` |
| N'importe où | Sur un autre appareil de la maison | `http://ADRESSE-IP:PORT`, par exemple `http://192.168.1.20:8080` |

Avec Docker, **`localhost` ne marche pas** : il désigne le conteneur de Findarr, pas votre machine.

Ports habituels : qBittorrent `8080`, Transmission `9091`, Deluge `8112`, Prowlarr `9696`, Jackett `9117`, Plex `32400`, Jellyfin `8096`.

<a id="tmdb"></a>
## 1. La clé TMDB

TMDB est la base de données des films et séries. La clé est gratuite pour un usage personnel. Faites-le de préférence sur un ordinateur : la page n'est pas prévue pour les téléphones.

1. Créez un compte sur [themoviedb.org](https://www.themoviedb.org/signup) et confirmez votre adresse avec l'e-mail reçu.
2. Ouvrez [Réglages → API](https://www.themoviedb.org/settings/api) et demandez une clé, pour un usage personnel.
3. Remplissez le formulaire. Pour décrire l'usage, une phrase suffit, par exemple « Application personnelle pour ma collection de films ». Si une adresse de site est demandée, mettez celle de votre Findarr, par exemple `http://localhost:3085`.
4. Copiez la **clé API** et collez-la dans ⚙️ Réglages → TMDB. La page donne aussi un long « jeton d'accès en lecture » : il marche également.
5. **💾 Enregistrer** : « ✅ Clé TMDB valide » s'affiche. Vous pouvez déjà chercher un film.

<a id="client"></a>
## 2. Le client de téléchargement

Choisissez le vôtre dans la liste. Findarr lui parle par son **interface web**, qu'il faut souvent activer. Laissez le dossier de téléchargement vide : Findarr demande au logiciel où il enregistre.

<a id="qbittorrent"></a>
### qBittorrent

**Installé sur un PC**

1. Dans qBittorrent : **Outils → Options**, puis la page **IU Web** (« WebUI » en anglais).
2. Cochez **Activer l'Interface Utilisateur Web (contrôle distant)**.
3. Plus bas, dans **Authentification**, choisissez un nom d'utilisateur et un mot de passe. Validez.
4. Dans Findarr : l'[adresse](#adresse) avec le port `8080`, ce nom et ce mot de passe.

**Avec Docker**

1. L'interface web est déjà activée. Au premier démarrage, le nom est `admin` et un mot de passe provisoire s'affiche dans le journal : `docker logs qbittorrent` (mettez le nom de votre conteneur ; `docker ps` l'affiche).
2. Ouvrez `http://localhost:8080`, connectez-vous et choisissez votre propre mot de passe dans les options, page **IU Web**. Le mot de passe provisoire change à chaque redémarrage.
3. Dans Findarr : l'[adresse](#adresse), le nom et le mot de passe.

<a id="transmission"></a>
### Transmission

1. **Modifier → Préférences**, onglet **À distance**.
2. Cochez **Autoriser l'accès à distance**. Le port est `9091`.
3. Si Findarr est dans Docker ou sur un autre appareil, décochez **N'autoriser que ces adresses IP**, ou ajoutez l'adresse de Findarr. Gardez alors un nom et un mot de passe (**Utiliser l'authentification**).
4. Dans Findarr : l'[adresse](#adresse), plus le nom et le mot de passe si vous en avez mis.

Sur un NAS ou un serveur (`transmission-daemon`), ces réglages sont dans `settings.json` : `rpc-enabled`, `rpc-whitelist`, `rpc-username`, `rpc-password`. Arrêtez Transmission avant de modifier ce fichier.

<a id="deluge"></a>
### Deluge

1. **Préférences → Modules** : activez **WebUi**, puis, dans la page **WebUi** qui apparaît, cochez **Activer l'interface web**. Sur un serveur, c'est le service `deluge-web`.
2. Ouvrez `http://localhost:8112`. Le mot de passe de départ est `deluge` : changez-le.
3. Si une fenêtre de connexion s'ouvre, choisissez votre Deluge et cliquez sur **Connecter**.
4. Dans Findarr : l'[adresse](#adresse) et le mot de passe de l'interface web (pas de nom d'utilisateur).

Pour retrouver facilement les envois de Findarr, activez aussi le module **Label**.

<a id="folder"></a>
### Un autre logiciel : le dossier surveillé

rTorrent, Download Station de Synology et d'autres savent surveiller un dossier. Choisissez **Dossier surveillé** et indiquez ce dossier : Findarr y dépose le fichier `.torrent`, votre logiciel fait le reste. Avec Docker, ce dossier doit être monté dans le conteneur.

<a id="indexer"></a>
## 3. L'indexeur

L'indexeur est le moteur de recherche qui trouve les versions à télécharger. **Findarr n'en fournit aucun** : c'est à vous de brancher celui que vous utilisez, et de respecter les lois de votre pays. Le plus simple est de passer par Prowlarr ou Jackett, qui savent parler à beaucoup de sites. Il en faut un seul des deux.

### Prowlarr

1. Installez [Prowlarr](https://prowlarr.com) et ouvrez-le : `http://localhost:9696`.
2. **Indexeurs → Ajouter un indexeur**, puis choisissez le vôtre et remplissez ce qu'il demande.
3. Cliquez sur le nom de l'indexeur ajouté et copiez l'**URL Torznab**. Elle ressemble à `http://localhost:9696/1/api` : le chiffre est le numéro de l'indexeur.
4. Copiez la **clé API** : **Paramètres → Général**, partie **Sécurité**.
5. Dans Findarr, bloc **Indexeur** : collez l'URL et la clé. Remplacez `localhost` si besoin, voir [Quelle adresse mettre ?](#adresse).

### Jackett

1. Installez [Jackett](https://github.com/Jackett/Jackett) et ouvrez-le : `http://localhost:9117`.
2. **Add indexer**, puis choisissez le vôtre.
3. Sur sa ligne, cliquez sur **Copy Torznab Feed**. La **clé API** est en haut à droite de la page.
4. Dans Findarr, bloc **Indexeur** : collez l'URL et la clé. Remplacez `localhost` si besoin, voir [Quelle adresse mettre ?](#adresse).

Jackett installé sur Windows, et Findarr dans Docker ou sur un autre appareil : cochez **External access** en bas de la page de Jackett, puis **Apply server settings**. Sinon il ne répond qu'à son propre PC. Mettez-lui aussi un mot de passe (**Admin password**).

### Votre site donne une adresse Torznab

Certains sites en ont une directement : collez son adresse et votre clé, sans Prowlarr ni Jackett.

**Plusieurs indexeurs ?** Mettez le meilleur en principal, puis **＋ Ajouter un indexeur de secours** (trois au plus). Avec Jackett, l'adresse `http://localhost:9117/api/v2.0/indexers/all/results/torznab/` interroge tous ceux que vous avez ajoutés.

<a id="plex"></a>
## 4. Plex ou Jellyfin (facultatif)

**Plex** : l'[adresse](#adresse) avec le port `32400`, et votre jeton (« token »). Plex explique où le trouver : [Finding an authentication token](https://support.plex.tv/articles/204059436-finding-an-authentication-token-x-plex-token/) (en anglais). En bref : ouvrez un film dans Plex sur le navigateur, menu **⋯**, informations du film (« Get Info »), puis **Voir le XML** (« View XML ») ; le jeton est à la fin de l'adresse, après `X-Plex-Token=`.

<a id="jellyfin"></a>
**Jellyfin** : l'[adresse](#adresse) avec le port `8096`, et une clé : **Tableau de bord → Clés API → Nouvelle clé API**.

Ces clés donnent accès à votre serveur : ne les partagez pas, même dans une capture d'écran.

## 5. Le premier essai

1. Cherchez un film libre de droits, par exemple *Nosferatu* (1922).
2. Ouvrez sa fiche : les versions trouvées par votre indexeur s'affichent.
3. **📥 Récupérer** : le téléchargement apparaît dans votre logiciel et sur l'accueil de Findarr.

Il ne trouve rien ? Si la ligne de l'indexeur est ✅, c'est que ce titre n'est pas chez lui. Essayez-en un autre.

Ensuite, pour ranger les fichiers terminés dans votre bibliothèque, voir le [Rangement](../README.md#rangement-des-téléchargements-facultatif).

<a id="rouge"></a>
## Une connexion reste rouge

| Message | Que faire |
|---|---|
| Avec Docker, « localhost » désigne le conteneur… | Remplacez `localhost` par `host.docker.internal`, ou par l'adresse IP de la machine |
| … injoignable | Le logiciel est-il allumé ? Son interface web est-elle activée ? Ouvrez la même adresse dans votre navigateur (avec Docker, `localhost` à la place de `host.docker.internal`). Si elle s'ouvre là mais pas dans Findarr, c'est souvent le pare-feu de la machine (pour Jackett, voir aussi **External access** [plus haut](#indexer)) |
| qBittorrent refuse l'identifiant ou le mot de passe | Vérifiez-les dans votre navigateur. Après plusieurs erreurs, qBittorrent bloque l'appareil un moment : redémarrez-le |
| Deluge : aucun démon connecté | Ouvrez l'interface web de Deluge et cliquez sur **Connecter** |
| Clé TMDB invalide | Recopiez-la en entier, sans espace, et vérifiez que vous avez confirmé votre e-mail TMDB |
| Adresse incorrecte. Avec Prowlarr… | Il manque le numéro de l'indexeur : `http://…:9696/1/`, pas `http://…:9696` |
| Clé API invalide ou expirée | Pour Prowlarr et Jackett, c'est **leur** clé qu'il faut, pas celle du site |

Toujours bloqué ? [Ouvrez un signalement](https://github.com/keketrial/kesal-findarr/issues) avec le message affiché, votre installation (Windows ou Docker) et le logiciel concerné. N'y mettez **jamais** vos clés ni vos mots de passe.
