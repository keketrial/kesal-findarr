# Guide

[🇫🇷 Français](guide.md) · 🇬🇧 English · [🇪🇸 Español](guide.es.md)

## 1. First launch

1. `docker compose up -d --build`.
2. Open `http://localhost:3085` and choose a password (8 characters minimum). From outside your own network (Internet, proxy) a **setup code** is also required: it is shown by `docker compose logs app`.
3. In ⚙️ Settings, fill in:
   - **TMDB**: the free API key (themoviedb.org → Settings → API);
   - **Indexer**: its name, Torznab URL and key (Prowlarr: `http://prowlarr:9696/1/`, the key is in its settings);
   - **qBittorrent**: URL, credentials, and the destination folder *as qBittorrent sees it*;
   - **Plex** or **Jellyfin** (optional): URL and token (Jellyfin: API key), to spot what you already have.

The dots at the top turn green once each service is set. The **interface language** (Français, English, Español) is chosen in the same place; by default it is your browser's.

## 2. Grab a title

- **Movie**: click the poster. The best release is offered (1080p first, then AV1 > H265 > H264, then most seeders), others just below. **Grab** sends it to qBittorrent.
- **Show**: all seasons are listed, those missing from Plex are ticked. One button sends them.
  - No pack for a season? Its episodes are taken one by one and **missing episodes are flagged** in red.
  - **Versions ›** lets you pick another release of a season, or a single episode.
- **Actor**: type a name, or click an actor in the cast, to see their filmography and what is on Plex.

## 3. Follow releases (automatic download)

1. **📅 Calendar** tab: pick upcoming or recent, a platform, movies or shows.
2. **＋ Follow** under a poster. A show is followed from the season displayed.
3. Choose the **required version** (language, codec): nothing is sent until it exists.
4. On the home page (Search tab), a **🔔 News** banner announces a new episode, a new season or a released movie among the titles you follow. It stays for 14 days; ✕ hides it. Click it to open the title.

Every 30 minutes the app reads the indexer's latest additions (a single request) and only searches a title if it shows up there. A title already on Plex is never taken again, nor one already sent.

Safeguards: CAM/TS ignored, 48 h wait before accepting 720p, at most 6 sends per pass. **Check now** forces a search; the **On / Paused** switch stops everything.

The **🕘 History** tab lists every send, manual and automatic.

## 4. Troubleshooting

| Symptom | Hint |
|---|---|
| "… is not configured" | The matching setting is empty (⚙️ Settings). |
| "… API key invalid or expired" | The indexer key is wrong or expired. |
| "… is rate-limiting requests" | The indexer limits the pace: wait a minute. |
| "qBittorrent login error" | Wrong URL or credentials; inside Docker, `localhost` is the container, not your machine (use `host.docker.internal` or the container name). |
| "Already in qBittorrent" | Normal: the torrent is already there, nothing is added twice. |
| A followed title does not start | Its line in "My followed list" says why (not out yet, required version missing…). |
| Forgot the password | Stop the app, delete `data/auth.json`, restart: you choose a new password when you open it. |

## 5. Backup

The `data/` folder holds your settings (and keys), the followed list and the history. Copy it to back up; never share it.
