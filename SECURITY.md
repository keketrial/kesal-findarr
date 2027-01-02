# Sécurité / Security

## Signaler une faille

Ouvrez un signalement privé : onglet **Security → Report a vulnerability** du dépôt GitHub. Si le bouton n'apparaît pas, ouvrez un signalement public qui demande un contact, **sans décrire la faille**. Merci de ne pas la publier avant qu'elle soit corrigée. Seule la dernière version est corrigée.

## Reporting a vulnerability

Open a private report: **Security → Report a vulnerability** tab of the GitHub repository. If the button is missing, open a public issue asking for a contact, **without describing the flaw**. Please do not disclose it before it is fixed. Only the latest version gets fixes.

In short: do not expose the port directly to the Internet (use a VPN, or an HTTPS reverse proxy with `TRUST_PROXY=1`), never use `AUTH=off` without an authenticating proxy in front, and keep the settings folder private, it holds your keys. The details below are in French.

## Ce que protège l'application

- Un nom et un mot de passe protègent toute l'interface et toute l'API (`APP_USER` et `APP_PASSWORD`, ou création au premier lancement : depuis le réseau local, on choisit son mot de passe directement ; depuis Internet ou derrière un proxy, un code affiché dans le journal de l'application est exigé, pour que le premier venu ne s'approprie pas l'application).
- Le mot de passe est stocké haché (scrypt). La session est un cookie `HttpOnly`, `SameSite=Lax` (et `Secure` derrière HTTPS), valable 30 jours quand « Connexion automatique » est cochée (c'est le cas par défaut), sinon cookie de session effacé à la fermeture du navigateur et valable 12 h au plus côté serveur ; changer le mot de passe déconnecte tous les appareils, dans l'interface comme avec `APP_PASSWORD` (au redémarrage).
- Cinq essais ratés bloquent l'adresse pendant 15 minutes (en IPv6, tout le réseau /64). Un essai est compté avant la vérification du mot de passe : en envoyer beaucoup en même temps ne change rien. Deux mots de passe au plus sont vérifiés à la fois, tous visiteurs compris, avec une pause après chaque refus.
- Le cookie de session ne suffit pas pour agir : toute action doit venir de la page de l'application elle-même (`Sec-Fetch-Site`, `Origin`). Une page ouverte sur un autre port de la même machine, ou sur un sous-domaine voisin, est refusée.
- Le premier mot de passe ne se choisit sans code que depuis le réseau local **et** sous un nom du réseau local (adresse IP, `localhost`, `nas.local`…) : un site dont le nom est dirigé vers votre réseau (« DNS rebinding ») doit donner le code. Avec `AUTH=off`, l'API ne répond sous un nom de domaine que si `TRUST_PROXY` ou `ALLOWED_HOSTS` l'autorise.
- « Se déconnecter » ferme la session sur le serveur : une copie du cookie ne sert plus.
- Les pages n'exécutent que les scripts de l'application et ne s'affichent pas dans le cadre d'une autre page, sauf celles de `FRAME_ANCESTORS` (`Content-Security-Policy`). Les messages d'erreur montrés aux invités ne contiennent pas les adresses de vos services.
- Comptes « invités » (facultatifs) : un nom d'utilisateur et un mot de passe par personne, hachés comme celui du propriétaire (scrypt). Le serveur n'ouvre aux invités qu'une liste précise de routes (recherche TMDB, présence sur Plex ou Jellyfin, calendrier) ; toute autre route, présente ou future, leur répond 403. La recherche de versions et l'envoi au client de téléchargement ne sont ouverts qu'aux comptes à qui le propriétaire a coché « Peut télécharger ». Changer le mot de passe d'un invité ou le supprimer déconnecte cet invité seulement. Un nom inconnu et un mauvais mot de passe donnent la même réponse. Les demandes d'invités (`POST /api/requests`) sont validées côté serveur (types, longueurs, adresse d'affiche limitée à `image.tmdb.org`, 20 en attente au plus par invité) ; la liste complète et leur traitement sont réservés au propriétaire. La liste « à voir » d'un invité (`/api/mylist`) est liée à son compte : il ne lit, n'ajoute ni ne retire que ses propres titres, avec les mêmes validations (type, longueurs, affiche limitée à `image.tmdb.org`).
- Les clés (indexeur, TMDB, Plex, Jellyfin, client de téléchargement) ne ressortent jamais par l'API : l'interface sait seulement si elles sont renseignées.
- **Jeton MCP** (facultatif, `MCP_TOKEN`, 32 caractères au moins) : permet à un assistant IA d'utiliser l'API en `Authorization: Bearer`. Fermé tant que la variable n'est pas définie. Le jeton agit comme le propriétaire mais seulement sur une liste blanche de routes (recherche, versions, téléchargement, suivi, alertes, demandes, historique, rangement) ; réglages, comptes invités, mot de passe et langue lui répondent 403, de sorte qu'un jeton volé ne révèle aucune clé. Il est comparé en temps constant. Il peut en revanche lancer des téléchargements : gardez-le aussi secret qu'un mot de passe et changez-le (puis redémarrez) en cas de doute. Le rangement reste en simulation tant que le propriétaire n'en a pas décidé autrement ; le MCP exige une phrase de confirmation pour en sortir.

## Ce qu'il ne faut pas faire

- **N'exposez pas le port directement sur Internet.** Passez par un VPN (Tailscale, WireGuard) ou par un proxy inverse en HTTPS (Caddy, Traefik, nginx) avec `TRUST_PROXY=1`. Ce nombre est celui des proxys réellement devant l'application : trop grand, il laisse un visiteur écrire lui-même son adresse et contourner la limite d'essais.
- `AUTH=off` retire toute protection : seulement si un proxy d'authentification est déjà devant l'application.
- Le dossier `data/` (Windows : `%LOCALAPPDATA%\Findarr`) contient vos clés : ne le publiez pas, ne le sauvegardez pas dans un endroit partagé.
