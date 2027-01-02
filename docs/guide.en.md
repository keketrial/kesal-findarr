# Guide

[🇫🇷 Français](guide.md) · 🇬🇧 English · [🇪🇸 Español](guide.es.md)

## 1. First launch

1. Docker: `docker compose up -d` (see [Install](../README.en.md#install)). Windows: run `Findarr-Setup.exe`.
2. Open `http://localhost:3085`, choose the language, your username and a password (8 characters minimum); on Windows, the port too. From outside your own network (Internet, proxy) a **setup code** is also required: it is shown by `docker compose logs app` (Windows: in `%LOCALAPPDATA%\Findarr\findarr.log`).
3. In ⚙️ Settings, fill in the following ([step-by-step explanations](setup.en.md)):
   - **TMDB**: the free API key (themoviedb.org → Settings → API);
   - **Indexer**: its name, Torznab URL and key (Prowlarr: `http://prowlarr:9696/1/`, the key is in its settings);
   - **Download client** (qBittorrent, Transmission, Deluge or watched folder): URL and credentials. The download folder can stay empty: the app asks the client for its default folder and shows it;
   - **Plex** or **Jellyfin** (optional): URL and token (Jellyfin: API key), to spot what you already have;
   - **Library organizer** (optional, set it after a first Save): “Watch this folder” adds the client's download folder as the arrival folder (pick it with “Browse…” if the app sees it at a different path, as with Docker), then one destination folder per category, offered from your Plex or Jellyfin libraries. As long as the mode is “Simulation”, nothing is copied.

At the top, each service's dot is green when the connection works, red when it fails, grey when it is not set. The **interface language** (Français, English, Español), chosen on first launch, can be changed in ⚙️ Settings.

## 2. Grab a title

- **Movie**: click the poster. The best release is offered (1080p first, then the language, then AV1 > H265 > H264, then most seeders), others just below. **Grab** sends it to your download client.
- **Show**: all seasons are listed, those missing from Plex are ticked. One button sends them.
  - No pack for a season? Its episodes are taken one by one and **missing episodes are flagged** in red.
  - **Versions ›** lets you pick another release of a season, or a single episode.
- **Already on Plex or Jellyfin**: the page shows your version next to the indexer's. **🔁 Replace my version** downloads the one you pick, then swaps it on arrival; the old one stays in the trash for 7 days. The Library organizer must be set up, out of Simulation, and keep the original names.
- **Actor**: type a name, or click an actor in the cast, to see their filmography and what is on Plex.

## 3. Follow releases (automatic download)

1. **📅 Calendar** tab: pick your countries (just the US, the US and the UK… everyone has their own), upcoming or recent, a platform, movies or shows.
2. **＋ Follow** under a poster. A show is followed from the season displayed.
3. Choose the **required version** (language, codec): nothing is sent until it exists.
4. For each followed title, choose **Auto: download and file** or **Manual: notify me** (a “Download” button then appears once it is available). If you change nothing, it is Auto.
5. On the home page (Search tab), a **🔔 News** banner announces a new episode, a new season or a released movie among the titles you follow. It stays for 14 days; ✕ hides it. Click it to open the title.

**What about shows you do not follow?** If Plex or Jellyfin is set up, the home page also shows **📺 New seasons of your shows**: once a day, your whole library is compared with TMDB. For each season you are missing, the app says whether your indexer has it, with three buttons: **📥 Download** (for a season still airing, the rest is followed at the same time), **＋ Follow**, or **Not interested** for shows you have given up on (they can be put back, at the bottom of the list). You are told when a new season becomes available in the required language and codec. A season you once had and then deleted is not offered. To turn it all off: ⚙️ Settings → Media server.

Every 15 minutes (adjustable from 15 minutes to 2 hours in the automatic download settings) the app reads the indexer's latest additions (a single request) and only searches a title if it shows up there, plus one real search a day. A title already on Plex is never taken again, nor one already sent.

Safeguards: CAM/TS ignored, 48 h wait before accepting 720p, at most 6 sends per pass. **Check now** forces a search; the **On / Paused** switch stops everything.

The **🕘 History** tab lists every send, manual and automatic.

## 4. Share with the people around you

1. ⚙️ Settings → **👥 Guests**, “Add a guest”: a username (e.g. “Sophie”) and a password (8 characters minimum, different from yours). One account per person.
2. As soon as the account is created, the app shows a **ready-to-send message** (address, name, password): tap **📋 Copy the message**, then paste it into WhatsApp, a text or an email. The password cannot be shown again afterwards. The 🎲 button suggests one. First fill in “Site address to give to guests” (then Save) if your guests do not open the app from your home. On the login page everyone fills in “Username” (you: the one chosen on first launch; leave it empty if your install predates 2.4 and has no name); the guest's name then shows at the top (“👥 Sophie”). On their first login, a short tutorial explains the app (❓ button to see it again). They can keep a title for later with **☆ My list** (search, title page, calendar): their list shows on their home page with each title's status, and only they can see it. With Plex, they can also tap **Link my Plex account**: they then get “Add to my Plex watchlist” like you, in their own watchlist, and “My list” is copied there.
3. A guest searches movies, shows and actors, sees what is already on Plex or Jellyfin and the release calendar. They get no settings, no history, no followed titles and no downloads.
4. To let them also grab titles, tick “Can download” on their account: they then see the available versions and the 📥 Grab button, and their sends are marked with their name in the history.
5. Without download rights, a guest sees **🙋 Make a request** on a title that is not on Plex. You receive it in the **🙋 Requests** tab: the app says whether the title is available, and one button downloads it, or lets it download on its own once it is out. The answer is kept for 30 minutes: “🔄 Check now” refreshes it right away. “See the versions” lets you pick another one, “✕ Decline” says no. The guest follows the status in “My requests” on their home page. A window also offers to notify them on their device when it is ready (https address needed; on iPhone, it explains how to add the app to the Home Screen).
6. “Change password” or “Delete” signs that guest out, and only them (a new invitation message is offered after a change).

## 5. Troubleshooting

| Symptom | Hint |
|---|---|
| “… is not configured” | The matching setting is empty (⚙️ Settings). |
| “… API key invalid or expired” | The indexer key is wrong or expired. |
| “… is rate-limiting requests” | The indexer limits the pace: wait a minute. |
| “… unreachable”, “… rejects the username or password” | See [A connection stays red](setup.en.md#rouge). |
| “Already in qBittorrent” | Normal: the torrent is already there, nothing is added twice. |
| A followed title does not start | Its line in "My followed list" says why (not out yet, required version missing…). |
| Odd behaviour that is hard to explain | Turn on “🩺 Log of my sessions” in ⚙️ Settings, do it again, then “Download the log”. It contains titles: read it before sending it. |
| Forgot the password | Stop the app, delete `auth.json` in the [settings folder](#6-backup), restart: you choose a new username and password when you open it (guest accounts are deleted with this file: create them again). |

## 6. Backup

Your settings (and keys), the followed list and the history are in a single folder: `data/`, next to `docker-compose.yml`, or `%LOCALAPPDATA%\Findarr` on Windows. Copy it to back up; never share it.
