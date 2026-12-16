# kesal-findarr

[🇫🇷 Français](README.md) · 🇬🇧 English · [🇪🇸 Español](README.es.md)

**Search for a movie or a show, see what you already have on Plex, and send the best version to qBittorrent in one click.** Follow streaming releases: what comes out is grabbed automatically, in the version you asked for.

One small web app (one container, one port) that talks to **TMDB**, to your **Torznab indexer** (Prowlarr, Jackett or a compatible tracker), to **Plex** or **Jellyfin** (optional) and to **qBittorrent**. No third-party server, no telemetry, no update check.

> It does not rename or sort anything: files land in qBittorrent's download folder. For sorting, see [kesal-rangeur](https://github.com/keketrial/kesal-rangeur).

<p align="center">
  <img src="docs/saisons.jpg" alt="Saisons" width="49%">
  <img src="docs/mobile-saisons.jpg" alt="Mobile" width="22%">
</p>
<p align="center">
  <img src="docs/calendrier.jpg" alt="Calendrier" width="49%">
  <img src="docs/historique.jpg" alt="Historique" width="49%">
</p>

## Features

**Search**
- Movies, shows and actors, with suggestions as you type and typo tolerance ("frenshie shor" finds *Frenchie Shore*).
- Clickable cast: an actor's filmography, showing what you already have on Plex.
- What is already on Plex is detected **episode by episode**: a half-present season only offers what is missing.

**Grab**
- The best release is picked for you: 1080p has absolute priority (4K only if there is no 1080p), then AV1 > H265 > H264, then most seeders. Size, seeders, codec and estimated time are shown.
- **A whole season in one click.** No season pack? Episodes are taken one by one, and the app **tells you which ones are missing**.
- **Several seasons at once**: every season missing from Plex is ticked, one button sends them all.

**Follow releases**
- Release calendar (new movies, new shows, new seasons, upcoming episodes) for Netflix, Prime Video, Disney+, Apple TV+, Canal+ and Paramount+, from TMDB.
- Click "＋ Follow": the title is downloaded as soon as it shows up at your indexer, if it is not already on Plex.
- **Alerts on the home page**: a new episode, a new season or the release of a followed movie appears under the search box for 14 days (or until you hit ✕), with its status: already on Plex, sent to qBittorrent or not downloaded yet.
- You require the version you want: language (MULTI VFF, MULTI, French, any) and codec (H265, H265 or AV1, AV1, any). Nothing is sent until it exists.
- Safeguards: CAM/TS releases ignored, 48 h wait before accepting 720p, at most 6 downloads per pass, never the same title twice.

**Also**: send history (manual and automatic), password, configurable indexer / language / country, interface in **French, English and Spanish**.

User guide: [docs/guide.en.md](docs/guide.en.md)

## Install

You need Docker, a free **TMDB** API key ([themoviedb.org → Settings → API](https://www.themoviedb.org/settings/api)), a **qBittorrent** client with its web UI, and a Torznab indexer.

```bash
git clone https://github.com/keketrial/kesal-findarr.git
cd kesal-findarr
cp .env.example .env        # optional: everything can be set in the UI too
docker compose up -d --build
```

Open **http://localhost:3085**, choose your password, then fill in ⚙️ Settings: TMDB, indexer, qBittorrent, Plex or Jellyfin. Each connection is tested when you save. From outside your own network (Internet, proxy), a setup code shown by `docker compose logs app` is also required.

The image is also published with each release: `ghcr.io/keketrial/kesal-findarr:latest` (replace `build: .` with `image:` in `docker-compose.yml`).

### Settings

Everything is in ⚙️ Settings; environment variables are only starting values. Settings are kept in `./data` (back it up, it holds your keys).

| Variable | Purpose |
|---|---|
| `APP_PASSWORD` | Fixed password (otherwise: you choose it the first time you open the app) |
| `INDEXER_NAME`, `INDEXER_URL`, `INDEXER_KEY` | Your Torznab indexer (e.g. `http://prowlarr:9696/1/`) |
| `TMDB_KEY`, `TMDB_LANGUAGE`, `TMDB_REGION` | TMDB key, title language (`fr-FR`, `en-US`…), streaming country (`FR`, `US`…); by default they follow the interface language |
| `APP_LANG` | Language of server messages before the first visit (`fr`, `en`, `es`); afterwards it follows the interface language |
| `QBIT_URL`, `QBIT_USER`, `QBIT_PASS` | qBittorrent (web UI) |
| `QBIT_SAVEPATH`, `QBIT_CATEGORY` | Destination folder as seen by qBittorrent, category (`arr`) |
| `PLEX_URL`, `PLEX_TOKEN` | Plex, optional |
| `JELLYFIN_URL`, `JELLYFIN_KEY` | Jellyfin, optional (API key: Dashboard → API Keys) |
| `MEDIA_SERVER` | `plex` or `jellyfin`; empty = whichever is filled in |
| `DOWNLOAD_SPEED_MBPS`, `PROCESSING_TIME_SECONDS` | For the estimated time |
| `TRUST_PROXY` | `1` behind a reverse proxy |
| `AUTH=off` | Disables the password (only if an authenticating proxy is in front) |

Plex, Jellyfin or qBittorrent on the Docker host: use `http://host.docker.internal:PORT`. A `docker-compose.override.yml` file (git-ignored) lets you add your Docker networks or a DNS.

## Security

- A password protects the whole UI and API; five failed attempts lock the address for 15 minutes.
- **Do not expose the port directly to the Internet.** Use a VPN (Tailscale, WireGuard) or an HTTPS reverse proxy. See [SECURITY.md](SECURITY.md).

## Privacy

The app only contacts: TMDB (your searches and title IDs), and the indexer, Plex or Jellyfin and qBittorrent you configured. Your browser loads posters from `image.tmdb.org`. Nothing else: no install counter, no update check.

## Limitations

- The interface is available in French, English and Spanish (pick it in ⚙️ Settings; the browser language by default). Platform and release names stay as they are.
- The release language tags the filters know (MULTI, VFF…) are those of French-language releases. "Any" turns the filter off.
- Plex or Jellyfin, one at a time (no Emby); qBittorrent only. With Jellyfin, matching relies on the TMDB IDs of your items, so movies and shows must be identified there (Movies / Shows library types).
- The indexer should support search by TMDB id (`tmdbid`) for good results; otherwise search falls back to the title.
- Movie dates are TMDB's (theatrical release), not the date a title reaches a platform.
- No music, no multiple user accounts.

## Development

```bash
cd backend && npm ci && npm test          # server tests (Node 20)
cd frontend && npm ci && npm start        # UI in development (proxies to localhost:3085)
```

## Notices

This product uses the TMDB API but is not endorsed or certified by TMDB.

This tool automates searches and sends .torrent files to *your* client. It provides no indexer and no content. You are responsible for what you download, which must comply with the laws of your country.

## License

[MIT](LICENSE)
