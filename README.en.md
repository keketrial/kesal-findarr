# kesal-findarr

[🇫🇷 Français](README.md) · 🇬🇧 English · [🇪🇸 Español](README.es.md)

**Search for a movie or a show, see what you already have on Plex, and send the best version to your download client in one click.** Follow streaming releases: what comes out is grabbed automatically, in the version you asked for.

One small web app (one container, one port) that talks to **TMDB**, to your **Torznab indexer** (Prowlarr, Jackett or a compatible tracker), to **Plex** or **Jellyfin** (optional) and to your **download client** (qBittorrent, Transmission, Deluge, or a watched folder). No third-party server, no telemetry, no update check.

A lightweight, self-hosted **media request and download manager** for **Plex** and **Jellyfin**, written in **Rust** (a ~24 MB Docker image, ~2 MB of RAM at rest). Think of it as a small alternative to Sonarr/Radarr plus Overseerr for a household: automatic download of new episodes, a calendar of streaming releases, and guest accounts that can request titles.

**And it organizes.** Once a download is finished, the file is recognized, named and put in the right place in your library: copied (the original stays, so you keep sharing) or moved, as you prefer. Nothing is written until you leave simulation mode.

<p align="center">
  <img src="docs/en/recherche.jpg" alt="Search" width="49%">
  <img src="docs/en/rangement.jpg" alt="Library organizer" width="49%">
</p>
<p align="center">
  <img src="docs/en/calendrier.jpg" alt="Calendar" width="49%">
  <img src="docs/en/versions.jpg" alt="Versions" width="49%">
</p>
<p align="center">
  <img src="docs/en/premier-lancement.jpg" alt="First launch" width="40%">
  <img src="docs/en/mobile-saisons.jpg" alt="Seasons on a phone" width="22%">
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
- **Alerts on the home page**: a new episode, a new season or the release of a followed movie appears under the search box for 14 days (or until you hit ✕), with its status: already on Plex, sent to the download client or not downloaded yet.
- You require the version you want: language (MULTI VFF, MULTI, French, any) and codec (H265, H265 or AV1, AV1, any). Nothing is sent until it exists.
- Safeguards: CAM/TS releases ignored, 48 h wait before accepting 720p, at most 6 downloads per pass, never the same title twice.

**Also**: send history (manual and automatic), password, configurable indexer / language / country, interface in **French, English and Spanish**.

User guide: [docs/guide.en.md](docs/guide.en.md)

## Install

You need a free **TMDB** API key ([themoviedb.org → Settings → API](https://www.themoviedb.org/settings/api)), a download client (**qBittorrent**, **Transmission** or **Deluge** with their web UI; any other client through a *watched folder*), and a Torznab indexer.

### Docker (NAS, Linux, Mac)

The image is ready to use, for PC and ARM: nothing to compile.

```bash
mkdir findarr && cd findarr
curl -O https://raw.githubusercontent.com/keketrial/kesal-findarr/main/docker-compose.yml
docker compose up -d
```

Open **http://localhost:3085**. On first launch, choose the language, your username and your password, then fill in ⚙️ Settings: TMDB, indexer, download client, Plex or Jellyfin. Each connection is tested when you save. From outside your own network (Internet, proxy), a setup code shown by `docker compose logs app` is also required.

To set in `docker-compose.yml`, or in a `.env` file next to it:

- **The port**: `APP_PORT=8080` to open the app on port 8080.
- **Your folders**, so the app can organize files: mount **a single folder** that contains both the downloads and the library (`- /path/to/media:/media`). Copies are then instant and take no extra space. With two separate volumes, every file is copied in full.
- **Your account**: `PUID` and `PGID` (type `id` to find them; 1000 by default), so that organized files belong to you. `0` = root.

Update: `docker compose pull && docker compose up -d`.

### Windows

Download **[Findarr-Setup.exe](https://github.com/keketrial/kesal-findarr/releases/latest/download/Findarr-Setup.exe)** and run it: no Docker, no administrator rights needed. Findarr opens in your browser and stays near the clock (right-click → Quit). On first launch you choose the language, your username, your password and the port.

- The program is not signed (certificates are paid for): Windows may show “Windows protected your PC”. Click *More info*, then *Run anyway*.
- To open it from another device at home, accept the Windows firewall prompt.
- Settings and log: `%LOCALAPPDATA%\Findarr`. The variables below can be written in a `findarr.env` file in that folder.
- Update: run the new installer, your settings are kept.

### From source

```bash
git clone https://github.com/keketrial/kesal-findarr.git && cd kesal-findarr
docker compose -f docker-compose.yml -f docker-compose.build.yml up -d --build
```

### Settings

Everything is in ⚙️ Settings; environment variables are only starting values. Settings are kept in `./data` (back it up, it holds your keys).

| Variable | Purpose |
|---|---|
| `APP_PORT` | Docker: the app's port on the machine (`3085`). Windows: chosen on first launch and in ⚙️ Settings |
| `PUID`, `PGID`, `UMASK` | Docker: account that owns the organized files (`1000`), permissions of created files (`022`) |
| `APP_USER`, `APP_PASSWORD` | Fixed username and password (otherwise: you choose them the first time you open the app) |
| `INDEXER_NAME`, `INDEXER_URL`, `INDEXER_KEY` | Your Torznab indexer (e.g. `http://prowlarr:9696/1/`) |
| `TMDB_KEY`, `TMDB_LANGUAGE`, `TMDB_REGION` | TMDB key, title language (`fr-FR`, `en-US`…), streaming country (`FR`, `US`…); by default they follow the interface language |
| `APP_LANG` | Language of server messages before the first visit (`fr`, `en`, `es`); afterwards it follows the interface language |
| `DOWNLOADER` | Download client: `qbittorrent` (default), `transmission`, `deluge` or `folder` (drops the .torrent files in `DOWNLOAD_FOLDER`) |
| `QBIT_URL`, `QBIT_USER`, `QBIT_PASS` | Address and credentials of the chosen client (the `QBIT_*` name is kept for existing installs; Deluge only has a password) |
| `QBIT_SAVEPATH`, `QBIT_CATEGORY` | Download folder as seen by the client (empty = its default folder, detected), category or label (`arr`) |
| `DOWNLOAD_PATHS` | Advanced, rarely needed: “path seen by the client = path here” mapping, one per line, for client folders other than its download folder (that one is set in Library organizer, with “Browse…”) |
| `PLEX_URL`, `PLEX_TOKEN` | Plex, optional |
| `JELLYFIN_URL`, `JELLYFIN_KEY` | Jellyfin, optional (API key: Dashboard → API Keys) |
| `MEDIA_SERVER` | `plex` or `jellyfin`; empty = whichever is filled in |
| `DOWNLOAD_SPEED_MBPS`, `PROCESSING_TIME_SECONDS` | For the estimated time |
| `TRUST_PROXY` | `1` behind a reverse proxy |
| `PUBLIC_URL` | Public address written in the guests' invitation message |
| `RELEASE_LANG` | `fr` (default: French first, VOSTFR last), `vostfr` or `any` (codec and seeders only); also in ⚙️ Settings |
| `AUTH=off` | Disables the password (only if an authenticating proxy is in front) |

**Backup indexers.** In ⚙️ Settings → Indexer, add up to 3: they are queried when the main one is down (and, optionally, when it finds nothing). Automatic follow-up only accepts their results carrying the title's TMDB number.

Plex, Jellyfin or your download client on the Docker host: use `http://host.docker.internal:PORT`. A `docker-compose.override.yml` file (git-ignored) lets you add your Docker networks or a DNS.

### Organizing downloads (optional)

The **🗂️ Library organizer** tab (owner only) files what your download client downloaded into your library: it identifies each title with TMDB, picks the right folder (movies, shows, cartoons, reality TV, documentaries, stand-up), names the files cleanly, copies or moves them (your choice; a copy does not double the disk usage when the file system allows it), then tells Plex or Jellyfin. It spots duplicates, replaces a version with a better one, groups a show's seasons into one folder, and everything can be undone from the history. This is the former kesal-rangeur application, now built in.

- **Nothing is written at first**: it starts in *simulation* (it proposes, it touches nothing). Switch to *Manual* (you approve each item) or *Auto* once you like the result.
- **Everything is set in one place: ⚙️ Settings.** The connections (TMDB, Plex/Jellyfin, download client) are entered once, and the “🗂️ Library organizer” block on the same page (same fields, same Save button) follows the path of a file: the **arrival folder** is the client's download folder, detected and offered in one click; the **destination folders** are offered from your Plex or Jellyfin libraries; file names and advanced options have defaults. The mode (Simulation, Manual, Auto) is chosen at the top of the Library organizer tab. You only need to give it access to the folders: uncomment the volume in `docker-compose.yml` (a single folder that contains downloads and library; nothing to do on Windows). Paths are the ones **seen from inside the container**.
- **Delete** (on "To file" and "To sort"): the item leaves the list and the arrival folder, but goes to a trash (`.kesal-corbeille`, inside that folder) first and is only erased after 7 days. The download folder must be mounted **writable** for this; the library is never touched.
- Settings are kept in `data/rangement/`. `RANGEMENT=off` disables the tab.

### AI assistant (MCP, optional)

`kesal-findarr mcp` is an [MCP](https://modelcontextprotocol.io) server: Claude Code, Claude Desktop or any MCP client can, **when you ask**, look a title up, check whether it is already on Plex or Jellyfin, pick a release and send it to your download client, manage the automatic follow-up, the alerts and the guests' requests, and run Rangement. It is off by default: set the `MCP_TOKEN` variable (32 characters minimum, for example `openssl rand -hex 24`) to turn it on. The token acts as the owner but only on a fixed list of routes: it does not open the settings (keys, URLs), the guest accounts or the password. Rangement stays in simulation until you explicitly say otherwise. Setup and the list of tools: [docs/mcp.md](docs/mcp.md).

```sh
claude mcp add kesal-findarr -- docker exec -i <container-name> kesal-findarr mcp
```

### Guests (family, friends)

In ⚙️ Settings → **Guests**, create **one account per person**: a username and a password. They sign in on the same page as you. A guest can search movies, shows and actors, see what is already on Plex or Jellyfin and browse the release calendar. Settings, history, followed titles, your watchlist, alerts and running downloads are closed to them **on the server** (not just hidden), and the indexer is not queried for them.

By default, **a guest cannot download**. Tick “Can download” on their account to let them look for a version and send it to your download client; their sends are marked with their name in the history. The right applies immediately. Changing a guest's password or deleting the account signs that guest out, without touching the others.

**Invitation message.** After you create an account (or change its password), the app shows a ready-to-send message — site address, username, password — with a **📋 Copy the message** button (and **📤 Share** on a phone). The password is only stored hashed: this is the one moment it can be copied. The 🎲 button suggests a readable password. The “Site address to give to guests” field (or `PUBLIC_URL`) sets the address written in the message; without it, the address you are browsing from is used, and a warning tells you that a local-network address will not work for guests at home.

**Stay signed in.** On the login screen, the **Stay signed in** box is ticked by default (30-day session on that device); unticked, the session ends when the browser is closed. **First-login help.** On their first login, a guest sees a short 5-step tutorial (reopen it with the ❓ button).

**Guests' Plex watchlist.** With Plex, a guest can tap **Link my Plex account** (home page or a title's page): they sign in on Plex's page, then **☆ Add to my Plex watchlist** writes to *their* watchlist, never the owner's. Titles from “My list” are copied there. The app keeps their Plex token in `/data/plexlinks.json` (access to their account) until they unlink, Plex rejects it, or the guest is deleted.

**My list.** Until a Plex account is linked, or with Jellyfin, a guest has their own “to watch” list — a **☆ My list** button on search results, on a title's page and on calendar cards. It shows on their home page with each title's status (“✅ Available on Plex” or “Not on Plex yet”), also works with Jellyfin, and nobody else sees it. 200 titles at most; deleting the guest erases their list.

**Requests.** A guest without download rights sees a **🙋 Make a request** button (with an optional note) on the page of a title that is not on Plex or Jellyfin. You receive them in the **🙋 Requests** tab (count badge, banner on the home page): one entry per title even when several guests ask for it, flagged “now on Plex” if it arrived in the meantime. For a series that is already partly on the server, the request covers the missing seasons (or just one, if the guest picks it) and closes once they are complete. “Open the page” leads to the available versions; “🤖 Not out yet: download on release” hands the title to the automatic download and tells the guest; “✓ Handled” or “✕ Decline” informs the guest, who follows the status in “My requests” on their home page. At most twenty pending requests per guest.
**Notifications.** The owner (⚙️ Settings → **🔔 Notifications**) and each guest (on their home page) can turn them on for their phone or computer, with no app to install. The owner is told about a new request and about a download being started (auto-follow or a guest); a guest is told when their request is available, accepted or declined. The owner can also receive these messages through **Home Assistant**, **ntfy** or **Discord**. Device notifications need an **https** address; on iPhone and iPad, first add the app to the Home Screen (Share button) and open it from that icon.

## Security

- A password protects the whole UI and API; five failed attempts lock the address for 15 minutes. Optional “guest” accounts give limited access (see above).
- **Do not expose the port directly to the Internet.** Use a VPN (Tailscale, WireGuard) or an HTTPS reverse proxy. See [SECURITY.md](SECURITY.md).

## Privacy

The app only contacts: TMDB (your searches and title IDs), and the indexer, Plex or Jellyfin and download client you configured. Your browser loads posters from `image.tmdb.org`. Nothing else: no install counter, no update check.

If you turn notifications on: on a device they go through the browser's push service (Google, Mozilla, Apple or Microsoft), end-to-end **encrypted**; through Home Assistant, ntfy or Discord, the text (requested title, guest name) is sent to the service you chose. Tokens and registered devices are kept in `/data/notify.json`.

## Limitations

- The interface is available in French, English and Spanish (pick it in ⚙️ Settings; the browser language by default). Platform and release names stay as they are.
- The release language tags the filters know (MULTI, VFF…) are those of French-language releases. "Any" turns the filter off.
- Plex or Jellyfin, one at a time (no Emby); qBittorrent, Transmission, Deluge or a watched folder for downloading (Library organizer knows a download is finished with the first three). With Jellyfin, matching relies on the TMDB IDs of your items, so movies and shows must be identified there (Movies / Shows library types).
- The indexer should support search by TMDB id (`tmdbid`) for good results; otherwise search falls back to the title.
- Movie dates are TMDB's (theatrical release), not the date a title reaches a platform.
- For shows, TMDB knows what is in a platform's catalogue but not which episode is there: the calendar only lists shows from the platform's own network or its direct partners (Hulu/ABC/FX for Disney+, CBS for Paramount+…). A show licensed from another network can therefore be missing.
- No music. A single owner; everyone else is a guest account (limited access).

## Development

```bash
cd server && cargo test                   # server tests (Rust)
cd server && cargo run                    # server on http://localhost:3085 (STATIC_DIR=../frontend/build for the UI)
cd frontend && npm ci && npm start        # UI in development (proxies to localhost:3085)
```

## Notices

This product uses the TMDB API but is not endorsed or certified by TMDB.

This tool automates searches and sends .torrent files to *your* client. It provides no indexer and no content. You are responsible for what you download, which must comply with the laws of your country.

## License

[GPL v3](LICENSE) since 2.1.0 (the organizer comes from kesal-rangeur, which is GPL). Versions up to 2.0.1 remain under the MIT license.
