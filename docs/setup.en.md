# First setup, step by step

[🇫🇷 Français](setup.md) · 🇬🇧 English · [🇪🇸 Español](setup.es.md)

<a id="debut"></a>
## What do you need?

| | Required? | What it is for |
|---|---|---|
| [TMDB key](#tmdb) | **Yes** (free) | Searching movies and shows, posters, the calendar |
| [Indexer](#indexer) | To download | Finding the available versions |
| [Download client](#client) | To download | Downloading the files (qBittorrent, Transmission, Deluge…) |
| [Plex or Jellyfin](#plex) | No | Seeing what you already have |

**Without an indexer the app still works**: search, calendar, guest requests, organizing your files. You can add one later.

Everything is in **⚙️ Settings**. Do one block at a time, then **💾 Save**: a ✅ or ❌ line next to the title tells you whether the connection works. If you get ❌, see [A connection stays red](#rouge).

<a id="adresse"></a>
## Which address should I use?

This is the most common stumbling block. It depends on where Findarr and the other program run:

| Findarr | The other program | Address |
|---|---|---|
| Windows | On the same PC | `http://localhost:PORT` |
| Docker | On the same machine | `http://host.docker.internal:PORT` |
| Docker | In the same `docker-compose.yml` file | `http://service-name:PORT` |
| Anywhere | On another device at home | `http://IP-ADDRESS:PORT`, for example `http://192.168.1.20:8080` |

With Docker, **`localhost` does not work**: it means the Findarr container, not your machine.

Usual ports: qBittorrent `8080`, Transmission `9091`, Deluge `8112`, Prowlarr `9696`, Jackett `9117`, Plex `32400`, Jellyfin `8096`.

<a id="tmdb"></a>
## 1. The TMDB key

TMDB is the movie and show database. The key is free for personal use. Preferably use a computer: the page is not made for phones.

1. Create an account on [themoviedb.org](https://www.themoviedb.org/signup) and confirm your address with the email you receive.
2. Open [Settings → API](https://www.themoviedb.org/settings/api) and request a key, for personal use.
3. Fill in the form. One sentence is enough to describe the use, for example “Personal app for my movie collection”. If a website address is requested, use your Findarr's, for example `http://localhost:3085`.
4. Copy the **API key** and paste it in ⚙️ Settings → TMDB. The page also shows a long “API Read Access Token”: that works too.
5. **💾 Save**: “✅ TMDB key is valid” appears. You can already search for a movie.

<a id="client"></a>
## 2. The download client

Pick yours in the list. Findarr talks to it through its **web interface**, which often has to be turned on. Leave the download folder empty: Findarr asks the program where it saves files.

<a id="qbittorrent"></a>
### qBittorrent

**Installed on a PC**

1. In qBittorrent: **Tools → Options**, then the **WebUI** page.
2. Tick **Web User Interface (Remote control)**.
3. Further down, under **Authentication**, choose a username and a password. Confirm.
4. In Findarr: the [address](#adresse) with port `8080`, that username and that password.

**With Docker**

1. The web interface is already on. On first start, the username is `admin` and a temporary password is shown in the log: `docker logs qbittorrent` (use your container's name; `docker ps` shows it).
2. Open `http://localhost:8080`, sign in and choose your own password in the options, **WebUI** page. The temporary password changes at every restart.
3. In Findarr: the [address](#adresse), the username and the password.

<a id="transmission"></a>
### Transmission

1. **Edit → Preferences**, **Remote** tab.
2. Tick **Allow remote access**. The port is `9091`.
3. If Findarr runs in Docker or on another device, untick **Only allow these IP addresses**, or add Findarr's address. In that case keep a username and a password (**Use authentication**).
4. In Findarr: the [address](#adresse), plus the username and password if you set them.

On a NAS or a server (`transmission-daemon`), these settings are in `settings.json`: `rpc-enabled`, `rpc-whitelist`, `rpc-username`, `rpc-password`. Stop Transmission before editing that file.

<a id="deluge"></a>
### Deluge

1. **Preferences → Plugins**: enable **WebUi**, then, on the **WebUi** page that appears, tick **Enable web interface**. On a server, it is the `deluge-web` service.
2. Open `http://localhost:8112`. The initial password is `deluge`: change it.
3. If a connection window opens, select your Deluge and click **Connect**.
4. In Findarr: the [address](#adresse) and the web interface password (no username).

To find what Findarr sent more easily, also enable the **Label** plugin.

<a id="folder"></a>
### Another program: the watched folder

rTorrent, Synology Download Station and others can watch a folder. Choose **Watched folder** and enter that folder: Findarr drops the `.torrent` file there, your program does the rest. With Docker, the folder must be mounted in the container.

<a id="indexer"></a>
## 3. The indexer

The indexer is the search engine that finds the versions to download. **Findarr does not provide any**: you connect the one you use, and you must respect the laws of your country. The easiest way is Prowlarr or Jackett, which can talk to many sites. You only need one of the two.

### Prowlarr

1. Install [Prowlarr](https://prowlarr.com) and open it: `http://localhost:9696`.
2. **Indexers → Add Indexer**, then choose yours and fill in what it asks for.
3. Click the name of the indexer you added and copy the **Torznab Url**. It looks like `http://localhost:9696/1/api`: the digit is the indexer's number.
4. Copy the **API Key**: **Settings → General**, **Security** section.
5. In Findarr, **Indexer** block: paste the URL and the key. Replace `localhost` if needed, see [Which address should I use?](#adresse).

### Jackett

1. Install [Jackett](https://github.com/Jackett/Jackett) and open it: `http://localhost:9117`.
2. **Add indexer**, then choose yours.
3. On its line, click **Copy Torznab Feed**. The **API Key** is at the top right of the page.
4. In Findarr, **Indexer** block: paste the URL and the key. Replace `localhost` if needed, see [Which address should I use?](#adresse).

Jackett installed on Windows, and Findarr in Docker or on another device: tick **External access** at the bottom of Jackett's page, then **Apply server settings**. Otherwise it only answers its own PC. Give it a password too (**Admin password**).

### Your site gives you a Torznab address

Some sites have their own: paste its address and your key, no Prowlarr or Jackett needed.

**Several indexers?** Use the best one as the main indexer, then **＋ Add a backup indexer** (three at most). With Jackett, the address `http://localhost:9117/api/v2.0/indexers/all/results/torznab/` queries all the ones you added.

<a id="plex"></a>
## 4. Plex or Jellyfin (optional)

**Plex**: the [address](#adresse) with port `32400`, and your token. Plex explains where to find it: [Finding an authentication token](https://support.plex.tv/articles/204059436-finding-an-authentication-token-x-plex-token/). In short: open a movie in Plex in your browser, menu **⋯ → Get Info → View XML**; the token is at the end of the address, after `X-Plex-Token=`.

<a id="jellyfin"></a>
**Jellyfin**: the [address](#adresse) with port `8096`, and a key: **Dashboard → API Keys → New API Key**.

These keys give access to your server: do not share them, not even in a screenshot.

## 5. First try

1. Search for a public domain movie, for example *Nosferatu* (1922).
2. Open its page: the versions found by your indexer are listed.
3. **📥 Grab**: the download shows up in your program and on Findarr's home page.

Nothing found? If the indexer line is ✅, it simply does not have that title. Try another one.

Then, to put finished files into your library, see the [Library organizer](../README.en.md#organizing-downloads-optional).

<a id="rouge"></a>
## A connection stays red

| Message | What to do |
|---|---|
| With Docker, “localhost” means the app's container… | Replace `localhost` with `host.docker.internal`, or with the machine's IP address |
| … unreachable | Is the program running? Is its web interface on? Open the same address in your browser (with Docker, `localhost` instead of `host.docker.internal`). If it opens there but not in Findarr, it is often the machine's firewall (for Jackett, also see **External access** [above](#indexer)) |
| qBittorrent rejects the username or password | Check them in your browser. After several failures qBittorrent blocks the device for a while: restart it |
| Deluge: no daemon is connected | Open Deluge's web interface and click **Connect** |
| Invalid TMDB key | Copy it again in full, without spaces, and check that you confirmed your TMDB email |
| Wrong address. With Prowlarr… | The indexer's number is missing: `http://…:9696/1/`, not `http://…:9696` |
| API key invalid or expired | For Prowlarr and Jackett, use **their** key, not the site's |

Still stuck? [Open an issue](https://github.com/keketrial/kesal-findarr/issues) with the message shown, your installation (Windows or Docker) and the program concerned. **Never** include your keys or passwords.
