# Guide

[🇫🇷 Français](guide.md) · 🇬🇧 English · [🇪🇸 Español](guide.es.md)

## 1. First launch

1. Docker: `docker compose up -d` (see [Install](../README.en.md#install)). Windows: run `Findarr-Setup.exe`.
2. Open `http://localhost:3085`, choose the language, your username and a password (8 characters minimum); on Windows, the port too. From outside your own network (Internet, proxy) a **setup code** is also required: it is shown by `docker compose logs app`.
3. In ⚙️ Settings, fill in:
   - **TMDB**: the free API key (themoviedb.org → Settings → API);
   - **Indexer**: its name, Torznab URL and key (Prowlarr: `http://prowlarr:9696/1/`, the key is in its settings);
   - **Download client** (qBittorrent, Transmission, Deluge or watched folder): URL and credentials. The download folder can stay empty: the app asks the client for its default folder and shows it;
   - **Plex** or **Jellyfin** (optional): URL and token (Jellyfin: API key), to spot what you already have;
   - **Library organizer** (optional, set it after a first Save): “Watch this folder” adds the client's download folder as the arrival folder (pick it with “Browse…” if the app sees it at a different path, as with Docker), then one destination folder per category, offered from your Plex or Jellyfin libraries. As long as the mode is “Simulation”, nothing is copied.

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

Every 15 minutes (adjustable from 15 minutes to 2 hours in the automatic download settings) the app reads the indexer's latest additions (a single request) and only searches a title if it shows up there. A title already on Plex is never taken again, nor one already sent.

Safeguards: CAM/TS ignored, 48 h wait before accepting 720p, at most 6 sends per pass. **Check now** forces a search; the **On / Paused** switch stops everything.

The **🕘 History** tab lists every send, manual and automatic.

## 4. Share with the people around you

1. ⚙️ Settings → **👥 Guests**, “Add a guest”: a username (e.g. “Sophie”) and a password (8 characters minimum, different from yours). One account per person.
2. As soon as the account is created, the app shows a **ready-to-send message** (address, name, password): tap **📋 Copy the message**, then paste it into WhatsApp, a text or an email. The password cannot be shown again afterwards. The 🎲 button suggests one. First fill in “Site address to give to guests” (then Save) if your guests do not open the app from your home. On the login page they fill in “Username” (you, the owner, leave it empty); their name then shows at the top (“👥 Sophie”). On their first login, a short tutorial explains the app (❓ button to see it again). They can keep a title for later with **☆ My list** (search, title page, calendar): their list shows on their home page with each title's status, and only they can see it.
3. A guest searches movies, shows and actors, sees what is already on Plex or Jellyfin and the release calendar. They get no settings, no history, no followed titles and no downloads.
4. To let them also grab titles, tick “Can download” on their account: they then see the available versions and the 📥 Grab button, and their sends are marked with their name in the history.
5. Without download rights, a guest sees **🙋 Make a request** on a title that is not on Plex. You receive it in the **🙋 Requests** tab: “Open the page” to pick a version and grab it, then “✓ Handled” (or “✕ Decline”). The guest follows the status in “My requests” on their home page.
6. “Change the password” or “Delete” signs that guest out, and only them (a new invitation message is offered after a change).

## 5. Troubleshooting

| Symptom | Hint |
|---|---|
| "… is not configured" | The matching setting is empty (⚙️ Settings). |
| "… API key invalid or expired" | The indexer key is wrong or expired. |
| "… is rate-limiting requests" | The indexer limits the pace: wait a minute. |
| "qBittorrent login error" | Wrong URL or credentials; inside Docker, `localhost` is the container, not your machine (use `host.docker.internal` or the container name). |
| "Already in qBittorrent" | Normal: the torrent is already there, nothing is added twice. |
| A followed title does not start | Its line in "My followed list" says why (not out yet, required version missing…). |
| Forgot the password | Stop the app, delete `data/auth.json`, restart: you choose a new password when you open it (guest accounts are deleted with this file: create them again). |

## 6. Backup

The `data/` folder holds your settings (and keys), the followed list and the history. Copy it to back up; never share it.
