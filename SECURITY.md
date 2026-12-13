# Sécurité

## Signaler une faille

Ouvrez un signalement privé : onglet **Security → Report a vulnerability** du dépôt GitHub. Merci de ne pas publier la faille avant qu'elle soit corrigée.

## Ce que protège l'application

- Un mot de passe unique protège toute l'interface et toute l'API (`APP_PASSWORD`, ou création au premier lancement : depuis le réseau local, on choisit son mot de passe directement ; depuis Internet ou derrière un proxy, un code affiché dans les journaux du conteneur est exigé, pour que le premier venu ne s'approprie pas l'application).
- Le mot de passe est stocké haché (scrypt). La session est un cookie `HttpOnly`, `SameSite=Lax` (et `Secure` derrière HTTPS), valable 30 jours ; changer le mot de passe déconnecte tous les appareils.
- Cinq essais ratés bloquent l'adresse pendant 15 minutes.
- Les clés (indexeur, TMDB, Plex, Jellyfin, qBittorrent) ne ressortent jamais par l'API : l'interface sait seulement si elles sont renseignées.

## Ce qu'il ne faut pas faire

- **N'exposez pas le port directement sur Internet.** Passez par un VPN (Tailscale, WireGuard) ou par un proxy inverse en HTTPS (Caddy, Traefik, nginx) avec `TRUST_PROXY=1`.
- `AUTH=off` retire toute protection : seulement si un proxy d'authentification est déjà devant l'application.
- Le fichier `data/` contient vos clés : ne le publiez pas, ne le sauvegardez pas dans un endroit partagé.
