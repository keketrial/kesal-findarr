# Changelog

## 2.8.0

**Une série, un seul dossier.** L'appli créait parfois un nouveau dossier pour une saison alors que la série était déjà dans votre bibliothèque.

- **Rangement : la nouvelle saison va dans le dossier que vous avez déjà**, même s'il porte un nom de téléchargement (« Titre.S01-S17.MULTI.1080p… »), un titre anglais ou un titre abrégé. Plex ou Jellyfin, s'il est branché, dit où est la série ; l'appli ne le croit que si le nom du dossier ressemble à l'un des titres de la fiche.
- **Une saison 1 posée seule rejoint la saison 2** au moment du rangement : les deux vont dans « Titre (Année) ». La fiche de l'élément l'annonce avant, et un dossier encore partagé par votre client de téléchargement n'est pas touché.
- **Un épisode qui manquait** à une saison posée seule va avec les autres, au lieu de créer un dossier à part.
- **Nouvel onglet « Mise en ordre »** (il remplace « Regroupement ») : toutes vos séries sont comparées à TMDB, sans rien modifier. Il propose de réunir les séries éparpillées, de donner un vrai dossier aux saisons posées seules, et de renommer les dossiers comme Plex et Jellyfin les préfèrent. Vous acceptez une série ou tout un groupe.
- **Ce qui est douteux est à part**, avec la raison, et n'est jamais compris dans « Tout corriger ». Pour une série non reconnue, « Choisir la série… » donne la bonne fiche.
- Les dossiers de saison et les fichiers gardent leur nom, rien n'est supprimé, et chaque série s'annule d'un clic. L'historique du Rangement suit les déplacements.

**Sécurité.** L'appli a été attaquée exprès, sur des copies jetables. Cinq faiblesses ont été trouvées et corrigées, chacune avec son test. Mise à jour conseillée à tous, surtout si votre appli est accessible depuis Internet.

- **Essais de mots de passe** : envoyés tous en même temps, ils dépassaient la limite de cinq et occupaient beaucoup de mémoire. Ils sont maintenant comptés avant d'être vérifiés, et vérifiés deux par deux. Un invité ne peut plus remettre le compteur à zéro en se connectant à son propre compte.
- **Page piégée** : une page ouverte sur un autre port de la même machine, ou sur un sous-domaine voisin, pouvait agir avec votre session. Les actions ne sont plus acceptées que depuis la page de l'appli.
- **Premier lancement et `AUTH=off`** : un site quelconque pouvait choisir le mot de passe à votre place, ou utiliser l'appli sans mot de passe. Ce n'est plus possible. Avec `AUTH=off`, si vous ouvrez l'appli par un nom de domaine, réglez `TRUST_PROXY` ou la nouvelle variable `ALLOWED_HOSTS`.
- **`TRUST_PROXY=true`** laissait un visiteur écrire lui-même son adresse. Il vaut maintenant `1` ; avec deux proxys à la suite, mettez `2`.
- **`APP_PASSWORD`** : le changer déconnecte bien tous les appareils, comme annoncé.
- **Déconnexion** : « Se déconnecter » ferme aussi la session sur le serveur ; une copie du cookie ne sert plus.
- Les pages n'exécutent que les scripts de l'appli, et un invité ne voit plus l'adresse de vos services dans un message d'erreur.
- L'appli ne s'affiche plus dans le cadre d'une autre page. Si vous l'affichez dans un tableau de bord (Organizr…), donnez son adresse dans la nouvelle variable `FRAME_ANCESTORS`.
- Image Docker : systèmes de base à jour (Alpine 3.25, Node 24 pour la fabrication).

## 2.7.0

**Ne plus rater une nouvelle saison.** Jusqu'ici, l'appli ne surveillait que les séries que vous aviez choisi de suivre.

- **📺 Nouvelles saisons de vos séries**, sur l'accueil : une fois par jour, toutes les séries de votre Plex ou Jellyfin sont comparées avec TMDB. Les saisons sorties après votre dernière s'affichent, avec ce qui est disponible chez votre indexeur (version, taille, sources).
- **Trois boutons** : « 📥 Télécharger » (pour une saison en cours, la suite est suivie en même temps), « ＋ Suivre », et « Ça ne m'intéresse pas » pour les séries que vous avez arrêtées. On peut les remettre.
- **Une notification** quand une nouvelle saison devient disponible dans la langue et le codec que vous voulez. Ce qui manquait déjà le premier jour est dans la liste, sans notification.
- Les saisons sorties depuis plus d'un an sont à part, et ne sont cherchées chez l'indexeur que si vous le demandez.
- Une saison que vous avez eue puis effacée n'est pas proposée.
- **Rien n'est téléchargé tout seul.** Tout se coupe dans ⚙️ Réglages → Serveur de médias.

## 2.6.0

- **Rangement : la pastille part dès que vous cliquez sur « Ranger »**, sans attendre la fin de la copie. Un élément en cours de copie est marqué « Copie en cours… » et n'a plus de bouton.
- **Rangement : la pastille de l'onglet « Détail » ne compte plus que ce qui est à ranger.** Elle comptait aussi les doublons et les transferts, et ne retombait donc jamais à zéro.
- **Un téléchargement sans vidéo** (logiciel, dossier vide depuis un jour) n'est plus affiché comme un transfert en cours.
- **Journal de mes sessions** (⚙️ Réglages, désactivé par défaut) : boutons touchés, écrans, messages et erreurs, avec l'heure, pour comprendre un bug après coup. Il reste sur votre serveur, et ne contient ni ce qui est tapé, ni les mots de passe, ni les invités.
- **Demandes : fini la recherche à chaque rechargement de la page.** La réponse de l'indexeur est gardée 30 minutes et s'affiche tout de suite, avec l'heure de la vérification. « 🔄 Vérifier maintenant » la refait quand vous voulez.
- **Invités prévenus dès que leur demande est rangée** : le message « C'est disponible ! » part dès que Plex ou Jellyfin montre le titre, et non plus jusqu'à 10 minutes après. Sans Plex ni Jellyfin, il part au rangement (avant, il ne partait jamais).
- **Invités : une fenêtre explique comment activer les notifications**, selon l'appareil : un seul bouton sur Android et ordinateur, les étapes à suivre sur iPhone et iPad. Elle s'affiche à l'ouverture de l'appli ou après une demande, jamais si c'est déjà fait ; « Plus tard » la repousse d'une semaine, trois fois au plus. Le bouton est aussi sous la demande envoyée.
- Quand un téléchargement part, seule la demande de ce titre est revérifiée, et non toute la liste. Changer les réglages ou les préférences de téléchargement automatique relance bien la vérification.

## 2.5.0

**Demandes : la bonne réponse en un clic.** Avant, chaque demande d'invité proposait « Pas dispo : télécharger dès la sortie », même quand le titre était déjà en ligne : il fallait ouvrir la fiche pour le savoir.

- **L'appli vérifie elle-même** chaque demande chez votre indexeur, et l'affiche : disponible (avec la version, la taille et le nombre de sources), disponible mais pas dans la langue ou le codec que vous voulez, pas encore sorti (avec la date), ou déjà parti au téléchargement.
- **Seuls les boutons utiles s'affichent** : « 📥 Télécharger » si c'est là, « 🤖 Attendre la bonne version » ou « 🤖 Télécharger dès que possible » sinon.
- **Séries** : tout ce qui est déjà sorti part en un clic (la taille est annoncée, et confirmée au-delà de 100 Go), et la suite d'une série en cours est suivie automatiquement, sans rien prendre deux fois.
- **Récupérer un titre depuis sa fiche ferme aussi la demande** : plus besoin de revenir cliquer sur « Traitée ». La fiche indique qui l'a demandé.
- **Un film suivi que vous téléchargez vous-même** n'est plus repris une deuxième fois par le téléchargement automatique avant son arrivée.
- **Invités** : les messages disent si le titre est en cours de téléchargement ou s'il partira tout seul.
- **Une copie filmée au cinéma** ou un autre film au nom proche ne sont jamais proposés en un clic.

## 2.4.1

Plus facile à régler la première fois.

- **Guide « Première configuration »** en français, anglais et espagnol : obtenir la clé TMDB, activer l'interface web de qBittorrent, Transmission ou Deluge, brancher Prowlarr ou Jackett, quelle adresse mettre, que faire quand une connexion reste rouge. Chaque bloc des Réglages a un lien « Comment faire ? » qui ouvre la bonne partie.
- **Collez les adresses telles quelles** : celle copiée de Prowlarr (`…/1/api`), celle de Plex ou Jellyfin copiée du navigateur, ou une adresse sans `http://` sont remises au propre toutes seules.
- **Les deux clés TMDB marchent** : la courte et le long « jeton d'accès en lecture ».
- **Messages plus clairs** : avec Docker, « localhost » est expliqué au lieu d'un simple « injoignable » ; une adresse Prowlarr sans le numéro de l'indexeur est signalée.
- **L'indexeur est vraiment facultatif** : sans lui, l'appli n'ouvre plus les Réglages à chaque visite, et la fiche d'un titre s'affiche normalement (avec les saisons d'une série) au lieu d'une erreur. Seule la clé TMDB est nécessaire pour commencer.
- **Modèle `.env.example` corrigé** : copié tel quel, il donnait à qBittorrent un dossier de téléchargement qui n'existe pas, et des adresses que vous n'utilisez pas. Si vous l'avez copié, videz la ligne `QBIT_SAVEPATH`.
- **Documentation relue** en entier, dans les trois langues, face à ce que fait vraiment l'appli.

## 2.4.0

Plus simple à installer, pour tout le monde.

- **Windows** : un installateur (`Findarr-Setup.exe`), sans Docker et sans être administrateur. L'appli s'ouvre dans le navigateur et reste près de l'horloge. Les dossiers Windows (`D:\Films`, `\\nas\films`) sont acceptés partout.
- **Docker** : `docker-compose.yml` prend maintenant l'image toute prête (PC et ARM) au lieu de la fabriquer. Les fichiers rangés appartiennent à votre compte (`PUID`, `PGID`), plus à root. Un seul volume est conseillé pour les téléchargements et la bibliothèque : la copie ne prend alors pas de place en plus.
- **Premier lancement** : vous choisissez la langue, votre nom d'utilisateur, votre mot de passe et, sous Windows, le port. Le nom se change dans ⚙️ Réglages → Mon compte. Les installations existantes ne changent pas : sans nom choisi, laissez toujours le champ vide.
- **Anglais et espagnol complets** : tout l'onglet Rangement (écran, aide, messages, journal) était resté en français.
- **Hors de France** : une nouvelle installation en anglais ou en espagnol ne préfère plus les versions françaises et ne les exige plus pour le téléchargement automatique.
- **Copier ou déplacer** : le choix est maintenant visible directement sous chaque dossier d'arrivée, avec ce qu'il change pour le partage.
- **Client de téléchargement sous Windows** : son dossier par défaut est reconnu, même si Findarr tourne ailleurs.

**Mise à jour avec Docker** : si vous reprenez le nouveau `docker-compose.yml`, l'appli tourne avec le compte 1000 au lieu de root. Si vos dossiers appartiennent à un autre compte, indiquez-le avec `PUID` et `PGID` (`PUID=0` : comme avant).

## 2.3.20

- **Calendrier : chacun choisit ses pays.** En haut du calendrier (et dans ⚙️ Réglages pour le propriétaire), choisissez un ou plusieurs pays : par exemple la France seule, ou la France et les États-Unis. Le choix est gardé avec le compte, sur tous vos appareils, et ne change rien pour les autres. Avec plusieurs pays, la carte d'un film montre la date de chacun.
- **Pays du calendrier dans les Réglages** : il sert désormais à ceux qui n'ont rien choisi.
- **Plateformes par pays** : Prime Video et Paramount+ sont maintenant reconnus aussi là où ils portent un autre numéro (États-Unis, Royaume-Uni, Allemagne…), et Canal+ n'apparaît que dans les pays où elle existe.

## 2.3.19

- **Que des vidéos dans les résultats** : quand un film n'est pas encore disponible, l'appli le cherche par son titre, et certains indexeurs renvoient alors la bande originale ou le livre du même nom. Musique, livres, jeux et logiciels ne sont plus jamais proposés : seulement les films, séries, documentaires, dessins animés, émissions et spectacles.
- **Annuler un rangement ne peut plus effacer la seule copie** : si le téléchargement d'origine a été supprimé depuis, l'appli vous prévient avant. Si vous confirmez, la copie est gardée 7 jours dans la corbeille au lieu d'être effacée.
- **Remplacer une saison incomplète** : les épisodes présents sont échangés et ceux qui manquaient sont ajoutés, en une seule fois. Avant, le remplacement s'arrêtait et les anciens épisodes ne pouvaient plus être échangés.
- **Annuler un remplacement** est respecté même s'il attendait derrière une autre copie. Si l'échange a déjà commencé, l'appli le dit.
- **Suivi des séries** : si Plex ou l'indexeur ne répond plus au milieu d'une vérification, un épisode déjà envoyé n'est plus renvoyé au passage suivant.
- **Copie interrompue** (coupure de courant) : le dossier provisoire laissé dans un dossier de saison est maintenant nettoyé lui aussi.

## 2.3.18

- **Remplacer ma version, en un clic** : sur la fiche d'un film ou d'une saison déjà dans votre bibliothèque, le bouton « 🔁 Remplacer ma version » télécharge la version choisie, puis l'échange toute seule à son arrivée, même avec le Rangement en Manuel (jamais en Simulation). La fiche montre le remplacement en cours et permet de l'annuler ; une notification prévient quand c'est fait.
- **Sans risque pour l'ancienne version** : elle reste en place tant que la nouvelle n'est pas entièrement copiée, puis elle est gardée 7 jours dans la corbeille, et tout s'annule depuis l'historique du Rangement. Au moindre doute sur le titre (plusieurs exemplaires, autre film, ancienne version introuvable), rien n'est touché et l'appli vous laisse décider.
- **Calendrier « Toutes »** : une plateforme qui ne répond pas n'empêche plus d'afficher les autres. L'écran indique laquelle manque.

## 2.3.17

Corrections trouvées en relisant tout le code des deux versions précédentes.

- **Épisodes oubliés** : après une intégrale (S01-S02), les épisodes à venir d'une saison en cours étaient notés comme déjà pris et n'étaient jamais cherchés.
- **Annuler un rangement** : l'appli ne le refait plus toute seule à l'analyse suivante. L'élément reste proposé, à vous de le ranger.
- **Télécharger (mode Manuel)** : fermer l'appli juste après n'interrompt plus l'envoi. Si rien n'a pu partir, la raison s'affiche. Les saisons en pack au-delà de six par clic restent proposées, et un film trouvé avant sa date garde sa mention « Disponible ».
- **Changer le mode ou la langue** d'un titre pendant une vérification est pris en compte dès le passage suivant.
- **« Tout masquer »** masque aussi les titres disponibles.
- **Notification « arrivé dans la bibliothèque »** : envoyée seulement si la copie a réussi. Un élément supprimé ou mis de côté pendant qu'il attendait n'est plus copié.
- **Demandes des invités** : les réponses d'avant la 2.3.16 ne sont plus annoncées comme des nouveautés, et une demande acceptée une deuxième fois est bien annoncée.
- **Votre version** : l'image plus petite est signalée aussi pour le 720p et le SD, une intégrale n'est plus comparée au poids d'une seule saison, Plex indique le HDR et les langues des séries, et un fichier de deux épisodes compte pour deux.
- **Disque démonté** : une bibliothèque soudain vide (il ne reste que le point de montage) est refusée au lieu de remplir le disque système.
- **Rangement en Manuel** : l'écran et l'assistant IA précisent que les titres suivis en Auto sont rangés tout seuls.

## 2.3.16

- **Chargement visible** : pendant que les versions, les saisons ou une filmographie arrivent, un rond tourne avec l'étape en cours (« Vérification sur Plex », puis « Recherche des versions »). Avant, la fiche d'un film ou d'une saison avait l'air terminée alors que la recherche continuait.
- **Pastille sur l'onglet Rangement** : le nombre d'éléments qui attendent un geste (prêts à ranger ou à trier), comme pour les demandes.
- **Réponse aux demandes** : à sa visite suivante, un invité voit une pastille et un encadré qui lui disent si sa demande est traitée, disponible, acceptée pour plus tard ou refusée, même sans notifications. L'annonce reste jusqu'à ce qu'il touche « OK, vu ».

## 2.3.15

- **Titres suivis : Auto ou Manuel.** En Auto, le titre est téléchargé puis rangé tout seul dans la bibliothèque, même si le Rangement est en mode Manuel (pas en Simulation). En Manuel, vous êtes prévenu et un bouton « Télécharger » apparaît sur l'accueil et le calendrier. Les titres déjà suivis sont en Auto.
- **Épisodes en Manuel** : ils s'affichent en plages (« S01 E1-E21 ») et le bouton « Télécharger » en envoie six par clic, les autres restent proposés. Sur la fiche, le bouton s'appelle désormais « Suivre ».
- **Langue par titre** : chaque titre suivi peut avoir sa propre langue, par exemple « en français » pour une série française.
- **Notifications** : nouveau choix « titre suivi disponible ou arrivé dans la bibliothèque », activé par défaut.
- **Déjà sur Plex ou Jellyfin** (film ou saison de série) : la fiche montre votre version (qualité, codec, poids, pistes audio) et liste quand même les versions de l'indexeur, avec ce qu'elles changeraient. Pour remplacer, le Rangement garde l'ancienne 7 jours.
- **Intégrales** : suivre une saison ne télécharge plus l'intégrale quand le pack de la saison existe ou que d'autres saisons sont déjà là.
- **Disque démonté** : une bibliothèque introuvable n'est plus recréée ailleurs.
- **Longues copies** : le ménage ne supprime plus une copie en cours.
- **VOF et VF2** sont reconnus comme du français.

## 2.3.14

- **Double clic sur une affiche** : le deuxième clic tombait sur ce qui venait d'apparaître sous le doigt. Il pouvait ouvrir l'onglet Rangement ou le calendrier, et même lancer un téléchargement. Il est maintenant ignoré.
- **Réseau lent** : une réponse en retard ne remplace plus l'écran que vous venez d'ouvrir, une fiche quittée avant la fin du chargement se complète quand on y revient, et le bouton « Chercher » ne reste plus bloqué.
- **Calendrier** : la fiche s'ouvre tout de suite, sans attendre Plex ou Jellyfin. Les filtres et la position dans la page sont gardés au retour.
- **Notifications** : les toucher ouvre le bon écran, même quand l'appli est sur l'onglet Rangement.
- **Navigation** : un seul « Retour » suffit pour quitter le Rangement, la touche Entrée lance la recherche même si la souris est posée sur une suggestion, et les onglets ne se décalent plus pendant le chargement.
- **Changement de compte** dans un autre onglet du navigateur : l'appli repart proprement au lieu de rester vide.

## 2.3.13

- **Demandes des invités** : un titre qui n'est pas encore sorti se confie au téléchargement automatique d'un clic (« 🤖 Pas dispo : télécharger dès la sortie »). L'invité est prévenu, voit où en est sa demande, et reçoit un message quand le titre est disponible. Refuser la demande ou la remettre en attente arrête le téléchargement automatique, sauf si le propriétaire suivait déjà le titre.
- **Nom** : l'interface s'appelle « Findarr » partout (en-tête, connexion, onglet du navigateur, invitation).

## 2.3.12

- **Accueil** : l'icône de l'appli est en haut à gauche. Un clic dessus (ou sur le titre) ramène à l'accueil depuis n'importe quel écran ; « Retour » ramène à l'écran quitté. Elle est aussi sur l'écran de connexion.

## 2.3.11

- **Téléchargement automatique** : le rythme de lecture des nouveautés de l'indexeur se règle (15 minutes, 30 minutes, 1 heure ou 2 heures), à côté de la langue et du codec. Il passe de 30 à 15 minutes par défaut et s'applique sans redémarrer.
- **Après une longue coupure** : quelques ajouts à vieille date suffisaient à arrêter trop tôt la lecture des nouveautés. Elle remonte maintenant jusqu'au dernier passage.

## 2.3.10

- **Séries suivies** : une série « à jour » repart toute seule quand un nouvel épisode sort. Avant, il fallait que le propriétaire ouvre la page d'accueil dans les 14 jours.
- **Demandes des invités** : pour une série déjà en partie sur Plex ou Jellyfin, la demande est fermée (et l'invité prévenu) quand les saisons manquantes sont arrivées en entier, plus dès que la série existe. S'il en manque plusieurs, l'invité peut n'en demander qu'une ; l'onglet Demandes l'affiche.
- **Versions sans source** : elles passent après celles qui en ont, sans jamais remplacer une version française par une VOSTFR. Un téléchargement du suivi automatique qui n'est pas fini un jour après est signalé dans la liste de suivi.
- **Coupure de courant ou disque plein** : les fichiers de `/data` sont remplacés d'un coup, ils ne peuvent plus rester vides. Si le fichier des comptes est abîmé, l'appli refuse de démarrer et dit pourquoi, au lieu de repartir sans mot de passe.
- **Arrêt** : `docker stop` arrête l'appli proprement au lieu de la couper.
- **Sécurité** : la clé de l'indexeur ou de TMDB pouvait apparaître dans un message d'erreur, quand le serveur coupait la connexion.

## 2.3.9

- **Téléphone** : en-tête compact et onglets sur une seule ligne, l'iPhone ne zoome plus sur les champs, boutons plus grands, filtres du calendrier qu'on fait glisser, « Ma liste » et l'aide des invités lisibles sur petit écran, et le mode « Auto » du Rangement n'est plus coupé.
- **Calendrier** : un vieux film qui ressort pouvait s'afficher à sa toute première date (*La Guerre des étoiles* au 19 octobre 1977). Il apparaît à la date de sa ressortie, avec l'année du film.

## 2.3.8

- **Image Docker publique** : sa construction pour les processeurs ARM restait bloquée. Les images 2.3.6 et 2.3.7 n’ont pas été publiées ; la 2.3.8 reprend tout ce qu’elles contenaient. Rien d’autre ne change dans l’application.

## 2.3.7

- **Notifications** sur téléphone et ordinateur, sans application à installer : le propriétaire est prévenu d'une demande ou d'un téléchargement lancé, l'invité quand sa demande est disponible, acceptée ou refusée. Le propriétaire peut aussi les recevoir par Home Assistant, ntfy ou Discord.
- **Icône** et installation sur l'écran d'accueil (nécessaire pour les notifications sur iPhone).
- **Mode jour et nuit** : l'appli (et l'onglet Rangement) est claire ou sombre selon le réglage du téléphone ou de l'ordinateur. Rien à choisir.
- **Fiche d'un titre sur téléphone** : les boutons passent sous le résumé, qui n'est plus écrasé dans une colonne étroite.
- Affiches aux coins arrondis.

## 2.3.6

- **Indexeurs de secours** (⚙️ Réglages → Indexeur, 3 au plus) : si le principal est en panne, l'appli interroge les suivants, chacun avec sa propre clé. Option pour les interroger aussi quand le principal ne trouve rien. « Tester les connexions » dit l'état de chacun.
- Pour le suivi automatique, seuls les résultats d'un indexeur de secours **portant le numéro TMDB du titre** sont acceptés, pour ne jamais télécharger le mauvais film : un site qui ne fournit pas ce numéro sert surtout à la recherche à la main.

## 2.3.5

- **Invités avec Plex : leur propre watchlist.** « Relier mon compte Plex » (accueil ou fiche) : l'invité s'identifie sur la page de Plex, puis « Ajouter à ma watchlist Plex » écrit dans sa watchlist, jamais dans celle du propriétaire. « Ma liste » y est recopiée. L'appli garde son jeton dans `/data/plexlinks.json` jusqu'à ce qu'il le délie, que Plex le refuse ou que l'invité soit supprimé.
- **Faire une demande plus facilement** : bouton en haut de la fiche, et « Demander » directement dans « Ma liste » pour les titres absents.
- **Téléchargement automatique depuis la fiche** d'un titre trouvé par la recherche (propriétaire).
- **Suivi automatique : option « Si l'AV1 tarde »** : avec « AV1 de préférence, sinon H265 » (nouveau nom de « H265 ou AV1 »), attendre l'AV1 1 à 7 jours avant de prendre le H265. Par défaut le H265 est pris tout de suite, comme avant. Réglable par l'assistant IA (`av1_after_days`).
- Correctif : sur la fiche d'une série, la liste des saisons s'affichait deux fois chez les invités qui ne peuvent pas télécharger.

## 2.3.4

- **Sorties selon votre pays** (onglets « Récentes » et « À venir » des plateformes) : les films sont cherchés et datés d'après leur sortie dans votre pays (salles ou numérique, d'après TMDB), plus d'après leur première sortie mondiale. Un film sorti aux États-Unis en mars et chez vous en mai apparaît en mai, avec la date française. Les films pour lesquels TMDB n'a aucune date dans votre pays gardent leur date mondiale ; les rediffusions télé et sorties en DVD ne comptent pas.
- **Séries : le jour se compte dans le fuseau de votre pays** (Paris, Madrid, New York…) et plus à New York. La date de l'épisode reste celle de TMDB (première diffusion), qui ne connaît pas de date par pays.

## 2.3.3

- **Demandes : un titre déjà sur Plex (ou Jellyfin) sort de la liste.** L'appli vérifie les demandes en attente à l'ouverture de l'onglet (au plus une fois par minute) et toutes les 10 minutes en arrière-plan ; celles dont le titre est arrivé sont fermées toutes seules et rangées sous « Traitées et refusées » (« Retirée : déjà sur Plex »), le compteur de l'onglet baisse. Rien n'est fermé si le serveur est injoignable. On peut les remettre en attente à la main.
- **Suivi automatique : option « Si la version française tarde »** (dans le calendrier, à côté de « Langue exigée »). Par défaut rien ne change : seules les versions françaises sont prises, la VOSTFR est ignorée et le titre attend la VF. Si on choisit « Prendre la VOSTFR après N jours » (2, 3, 5, 7 ou 14), l'appli laisse ce délai à la version française (compté depuis la première fois où elle voit une VOSTFR pour ce film ou cet épisode), puis prend la VOSTFR ; si la VF sort pendant l'attente, c'est elle qui est prise. Épisode par épisode pour les séries, la date limite est écrite dans la note du titre. Réglable aussi par l'assistant IA (`vostfr_after_days`).

## 2.3.2

- **Réglages du Rangement refaits dans la page ⚙️ Réglages elle-même** : ce n'est plus la page d'une autre appli affichée dans un cadre. Mêmes champs, mêmes aides, même langue (français, English, Español) et même bouton Enregistrer que le reste ; plus de second « Tester les connexions », plus de bandeau expliquant ce qui ne se règle pas là.
- **La page suit le trajet d'un fichier** : 1 Chercher (TMDB, indexeur) → 2 Télécharger (client) → 3 Votre bibliothèque (Plex ou Jellyfin) → 4 Ranger dans la bibliothèque (Rangement), puis les préférences et les comptes. Tant que le Rangement n'a jamais été réglé, son bloc tient en une ligne (« Régler le Rangement »).
- **Dossier de téléchargement : plus rien à deviner.**
  - Le champ peut rester vide : l'appli demande au client (qBittorrent, Transmission, Deluge) son dossier par défaut et l'affiche. Une nouvelle installation n'impose plus « /downloads » ; les installations existantes gardent leur réglage.
  - Dans le Rangement, « Surveiller ce dossier » ajoute ce dossier comme dossier d'arrivée, **lié au client** : si l'appli le voit à une autre adresse (Docker), on le choisit avec « Parcourir… » et l'appli vérifie tout de suite qu'il existe. La correspondance des chemins s'en déduit : le champ « Correspondance des dossiers » et sa syntaxe « a = b » ont quitté les réglages du client (il reste, dans les options avancées du Rangement, pour les *autres* dossiers du client ; une ligne devenue inutile est retirée toute seule).
  - Le dossier d'arrivée lié suit un changement du dossier de téléchargement.
- **Dossiers de destination proposés d'après les bibliothèques Plex ou Jellyfin** (un clic par bibliothèque quand l'appli voit le dossier à la même adresse ; sinon elle le dit et « Parcourir… » sert à le choisir).
- Détection et propositions vérifiées avec de vrais qBittorrent 5.3, Deluge 2.2 et Jellyfin 12.4. Deluge : si « Déplacer les téléchargements terminés vers » est coché, c'est ce dossier (là où arrivent les fichiers finis) qui est détecté. Une bibliothèque nommée « TV Shows », « Séries télé » ou « Series de televisión » est proposée comme Série, et plus comme téléréalité.
- Noms de fichiers, règles, doublons, méthode de copie et notifications Home Assistant sont repliés (valeurs par défaut) ; les options propres à un dossier d'arrivée aussi.
- Après le premier enregistrement des connexions, la page reste ouverte sur le Rangement, prêt à être réglé (une seule fois, et seulement s'il ne l'est pas).
- Onglet Rangement : « ⚙️ Réglages » ouvre les réglages de l'appli à la bonne partie ; l'ancienne page de réglages du Rangement n'existe plus (un seul endroit).
- Correctif : un dossier de téléchargement vidé dans les réglages revenait à « /downloads » au redémarrage suivant ; il reste maintenant vide.
- Téléphone et tablette : rien ne déborde, boutons « Parcourir… » et « Retirer » réduits à une icône sur téléphone.

## 2.3.1

- **Réglages remis à plat : chaque réglage n'existe qu'à un seul endroit.**
  - La **langue des titres** est celle de l'appli (carte TMDB) ; le Rangement la reprend, il n'a plus son propre sélecteur.
  - Le **dossier de téléchargement** du client (avec la correspondance des dossiers) donne le dossier d'arrivée du Rangement : il est proposé tel que l'appli le voit, un clic sur « Surveiller ce dossier » suffit.
  - Le **mode** (Simulation, Manuel, Auto) ne se change plus qu'en haut de l'onglet Rangement ; les cases en double dans les réglages ont disparu.
  - **Un seul bouton Enregistrer** pour toute la page : il enregistre les réglages de l'appli, puis ceux du Rangement, et dit si l'un des deux a échoué.
  - Le bloc Rangement est après les préférences de l'appli (connexions → préférences → Rangement → invités).
- Un nom d'hôte `transmission` (service docker-compose) n'est plus pris pour un chemin ; une erreur de tracker ne bloque plus le rangement ; un secret ne suit plus une adresse qui change (avertissement affiché) ; le Rangement ne reprend un service que complet ; pas de mode réel sans simulation vue ; les invités ne voient plus les torrents des autres sans étiquettes ; suivi automatique plus robuste (`grabbed` conservé, plantage sans blocage) ; fichier .torrent piégé refusé.
- Téléphone et tablette : fenêtres « Parcourir » et messages placés dans la partie visible du cadre, sélecteur de mode non coupé sur téléphone.

## 2.3.0

- **Le client de téléchargement se choisit** : qBittorrent (comme avant, par défaut), **Transmission**, **Deluge**, ou un **dossier surveillé** (le .torrent y est déposé ; rTorrent, aria2, Synology Download Station… le prennent de là). Choix dans ⚙️ Réglages ou par `DOWNLOADER` ; le test de connexion, l'envoi, la détection des doublons et le suivi des téléchargements en cours marchent avec chacun (testés contre de vrais Transmission 4 et Deluge 2). Rien à changer pour une installation existante : sans choix, c'est qBittorrent.
- **Un seul endroit pour les réglages** : les connexions (TMDB, Plex/Jellyfin, client de téléchargement) ne se saisissent plus qu'une fois, dans ⚙️ Réglages ; le Rangement les reprend à chaque enregistrement (avant, il en gardait une copie qu'il fallait régler à part). Les réglages propres au rangement (dossiers d'arrivée et de destination, règles, noms de fichiers, mode Simulation/Manuel/Auto) sont dans un bloc « 🗂️ Rangement » de la même page ; l'onglet Rangement ne garde que le travail (accueil, plan, à trier, historique…) et renvoie vers ⚙️ Réglages.
- Le Rangement sait qu'un téléchargement est fini avec qBittorrent, Transmission et Deluge. La correspondance des dossiers (« chemin vu par le client = chemin ici ») passe dans ⚙️ Réglages ; une correspondance déjà réglée dans le Rangement y est reprise toute seule.
- Les textes qui disaient « qBittorrent » nomment maintenant le client choisi.
- Corrections trouvées à la relecture : le cadre Rangement ne renvoie plus d'anciennes adresses de connexion ; une adresse qui change n'emporte plus l'ancien jeton vers un autre hôte ; sans étiquettes (Transmission 3, Deluge sans module Label) la liste des téléchargements montre tout au lieu de rien ; un refus d'ajout par Deluge n'est plus compté comme « déjà présent » ; la correspondance des dossiers peut être vidée et est vérifiée à l'enregistrement ; un invité autorisé à télécharger voit le bon nom de client.

## 2.2.1

- **La version du serveur s'affiche en bas de l'interface** (« kesal-findarr v2.2.1 », avec un lien vers les notes de version), pour le propriétaire comme pour les invités. Elle vient du serveur (`version` dans `/api/config`) : c'est bien celle du programme qui tourne, pas celle de la page restée en cache.

## 2.2.0

- **Serveur MCP pour assistant IA** (`kesal-findarr mcp`, même programme que l'appli) : Claude Code, Claude Desktop ou tout client MCP peut chercher un titre, voir s'il est déjà sur Plex/Jellyfin, choisir une version et l'envoyer à qBittorrent, gérer le suivi automatique, les alertes et les demandes des invités, et piloter l'onglet Rangement (analyse, plan, choix TMDB, copie, annulation). 33 outils (`findarr_*` et `rangement_*`), le guide de rangement en ressource, et un assistant de première configuration. Reprend le serveur MCP de l'ancien kesal-rangeur, adapté au rangement intégré. Voir [docs/mcp.md](docs/mcp.md).
- **Accès par jeton, fermé par défaut** : le MCP s'active avec la variable `MCP_TOKEN` (32 caractères au moins). Le jeton agit comme le propriétaire mais seulement sur une liste blanche de routes : il n'ouvre ni les réglages (clés, adresses), ni les comptes invités, ni le mot de passe. Retirer la variable et redémarrer le révoque.
- **Rangement : bouton « Supprimer »** sur les éléments « À ranger » et « À trier » (Détail et onglet À trier), pour se débarrasser de ce qu'on ne veut pas ranger. L'élément quitte la liste **et le dossier d'arrivée**, mais rien n'est effacé tout de suite : il est déplacé dans `.kesal-corbeille` (dans le dossier d'arrivée) et effacé pour de bon après 7 jours. Une confirmation est demandée ; refusé en simulation ; réservé au propriétaire ; ne touche jamais la bibliothèque ni rien hors du dossier d'arrivée. Le dossier d'arrivée doit donc être monté **en écriture** dans le conteneur. Un torrent encore dans qBittorrent n'y retrouvera plus ses fichiers : le retirer aussi de qBittorrent. (Le MCP ne peut pas supprimer.)
- Garde-fous : un téléchargement ne part que sur demande ; le rangement reste en simulation, et en sortir exige une phrase de confirmation exacte, après accord explicite de l'utilisateur.

## 2.1.0

- **Nouvel onglet « 🗂️ Rangement »** : l'ancienne application kesal-rangeur est intégrée. Elle range ce que qBittorrent a téléchargé dans la bibliothèque (reconnaissance TMDB, dossier par type, noms propres, copie sans doubler l'espace, doublons, meilleure version, saisons regroupées, annulation depuis l'historique) et prévient Plex ou Jellyfin. **Simulation par défaut : rien n'est écrit tant qu'on n'est pas passé en Manuel ou Auto.** Reprend les connexions TMDB, Plex/Jellyfin et qBittorrent de findarr ; réservé au propriétaire (les invités n'y ont pas accès) ; réglages dans `data/rangement/` ; `RANGEMENT=off` pour le désactiver. Les dossiers de téléchargement et de bibliothèque doivent être montés dans le conteneur (voir `docker-compose.yml`).
- **Licence : GPL v3** à partir de cette version (le moteur de rangement vient de kesal-rangeur, sous GPL v3). Les versions jusqu'à la 2.0.1 restent sous licence MIT.

## 2.0.1

- **Le français passe avant le VOSTFR dans les versions proposées.** Avant, « ★ MEILLEURE VERSION » ne regardait que le codec (AV1 > H265 > H264) : un film en VOSTFR H265 était proposé avant sa version française en H264. Désormais, à résolution égale, l'ordre est : version en français (MULTI, VF, FRENCH…), puis sans mention de langue, puis VOSTFR seul ; le codec et les sources ne départagent qu'ensuite. La version VOSTFR reste dans la liste, et reste choisie s'il n'y en a pas d'autre. Même règle pour le téléchargement automatique des titres suivis.
- **Nouveau réglage « Langue préférée des versions »** (⚙️ Réglages → Versions proposées, ou `RELEASE_LANG`) : « Français d'abord » (par défaut), « VOSTFR d'abord » (VOSTFR et MULTI avant les versions sans mention, puis le français seul) ou « Peu importe » (seuls le codec et les sources comptent, comme avant la 2.0.1).

## 2.0.0

- **Le serveur est réécrit en Rust.** Même interface, mêmes adresses d'API, mêmes fichiers dans `data/` : on remplace simplement l'image, sans rien reconfigurer. Les mots de passe, les sessions ouvertes, les comptes invités, les demandes, les listes et les titres suivis sont conservés tels quels. Un seul programme (l'interface est dedans), une image de 24 Mo au lieu de 211 Mo, et environ 2 Mo de mémoire au repos au lieu de 28 Mo. Les tests du serveur sont portés (84, dont l'authentification, les comptes invités, le suivi automatique, les alertes, Plex et Jellyfin simulés).
- **Correctif : le téléchargement automatique des titres suivis ne marchait plus.** Le suivi cherchait la clé de l'indexeur sous un mauvais nom et répondait « n'est pas configuré » à chaque passage, alors que la recherche manuelle fonctionnait. Les épisodes des séries suivies sont de nouveau récupérés tout seuls.

## 1.4.0

- **Connexion automatique** : l'écran de connexion propose une case « Connexion automatique », cochée par défaut (30 jours sur l'appareil, comme avant). Décochée, la session s'efface à la fermeture du navigateur (12 h au plus), pratique sur un appareil partagé.
- **Comptes invités** pour la famille et les amis : le propriétaire crée un compte par personne (nom d'utilisateur + mot de passe) dans ⚙️ Réglages → Invités. À la connexion, un champ « Nom d'utilisateur » apparaît (le propriétaire le laisse vide). Un invité cherche des films, séries et acteurs, voit ce qui est déjà sur Plex ou Jellyfin (avec « Ouvrir dans Plex ») et le calendrier des sorties. Les réglages, l'historique, les titres suivis, la watchlist, les alertes et les téléchargements en cours lui sont fermés côté serveur ; l'indexeur n'est pas interrogé pour lui. Son nom s'affiche en haut de page.
- **Droit de télécharger, compte par compte** (refusé par défaut) : l'invité voit alors les versions disponibles et peut les envoyer à qBittorrent. Ses envois sont marqués à son nom dans l'historique. Le droit s'applique tout de suite, sans reconnexion.
- Changer le mot de passe d'un invité ou supprimer son compte le déconnecte, lui seul. Le mot de passe d'un invité doit différer de celui du propriétaire ; un nom inconnu et un mauvais mot de passe donnent la même réponse.
- **Message d'invitation à copier** : à la création d'un compte invité (ou au changement de son mot de passe), l'appli propose un message prêt à envoyer (adresse du site, nom d'utilisateur, mot de passe) avec « 📋 Copier le message » et « 📤 Partager » sur téléphone. Bouton 🎲 pour générer un mot de passe lisible. Nouveau réglage « Adresse du site à donner aux invités » (ou variable `PUBLIC_URL`), avec un avertissement si l'adresse n'est valable que sur le réseau local.
- **« Ma liste » pour les invités** (leur « watchlist ») : bouton « ☆ Ma liste » sur les résultats, la fiche d'un titre et le calendrier ; la liste s'affiche sur leur accueil avec l'état de chaque titre (déjà sur Plex ou Jellyfin, ou pas encore). Un invité n'a pas de compte Plex dans l'appli (la watchlist Plex est celle du propriétaire), donc chaque liste est propre à l'invité, privée, enregistrée dans `data/mylist.json` (200 titres au plus) et effacée avec son compte.
- **Tutoriel de première connexion** pour les invités (5 étapes, adapté à leur droit de télécharger), rouvrable avec le bouton ❓.
- **Demandes des invités** : sans droit de téléchargement, un invité voit « 🙋 Faire une demande » (précision facultative) sur un film ou une série absents de Plex ou Jellyfin. Le propriétaire les reçoit dans l'onglet « 🙋 Demandes » (pastille, bandeau sur l'accueil, vérification de présence), les ouvre, les marque traitées ou refusées ; l'invité suit l'état dans « Mes demandes ». Un seul dossier par titre, 20 demandes en attente au plus par invité, adresse d'affiche limitée à TMDB. Les onglets passent à la ligne sur petit écran.
- Correction du Calendrier (séries) : les « sorties récentes » d'une plateforme ne reprenaient que des séries dont les anciennes saisons sont à son catalogue, même si le dernier épisode était passé ailleurs (New York Unité Spéciale sur NBC apparaissait chez Netflix, Prime et Disney+ à la fois ; 25 séries sur 40 chez Netflix, 34 sur 40 chez Disney+). Désormais une série n'apparaît que si elle est au catalogue français ET vient de la chaîne de la plateforme ou d'un partenaire qui lui livre les épisodes (Hulu, ABC, FX, FOX… pour Disney+ ; CBS, Showtime… pour Paramount+ ; HBO pour Canal+). Les annonces à venir écartent les feuilletons quotidiens, les saisons à plus de 40 épisodes et les langues sans rapport (la chaîne d'une plateforme n'a pas de pays dans TMDB : on y trouvait des novelas brésiliennes ou des jeux polonais). Les films ne changent pas.
- Correction de la recherche : un nom d'acteur proposé pendant la frappe disparaissait après Entrée ou « Chercher » (on ne gardait que des films et séries, souvent des documentaires). Les acteurs et réalisateurs trouvés s'affichent maintenant dans une rangée « 👤 Acteurs et réalisateurs » ; un clic ouvre leur filmographie, et Retour revient aux résultats. Si on a tapé le nom entier, la rangée passe avant les titres ; avec un nom partiel (« Chalamet »), elle reste sous les titres. Pour un mot qui est aussi un titre (« Dune », « Lupin »), seules les personnes connues restent : pas d'inconnus parasites. Le message « faute de frappe corrigée » n'apparaît plus quand on cherchait un acteur.
- Correction : le changement de mot de passe (`/api/password`) vérifie désormais la connexion avant de tester l'ancien mot de passe.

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
