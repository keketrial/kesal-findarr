# MCP server (AI assistant)

`kesal-findarr mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server that lets an AI assistant
(Claude Code, Claude Desktop, any MCP client) use kesal-findarr for you: look a title up, check what is already on
Plex/Jellyfin, pick a release and send it to the download client (qBittorrent, Transmission, Deluge…), manage the automatic follow-up, the alerts and the guests'
requests, and run the **Library organizer** tab (identify, simulate, file, undo). That tab is called *Rangement* in French, hence
the `rangement_*` tool names and the word used below.

It speaks MCP over **stdio** (newline-delimited JSON-RPC 2.0) and relays to the HTTP API of a kesal-findarr instance
that is **already running**. Nothing but JSON-RPC is ever written to stdout (logs go to stderr). It is the same program
as the app: `kesal-findarr mcp` instead of `kesal-findarr`.

## 1. Give the assistant a token

The MCP server has no password prompt: it uses an access token that you create and keep.

```sh
openssl rand -hex 24        # 48 characters; 32 are the minimum
```

Put it in the app's environment (`.env` next to `docker-compose.yml`, or the `environment:` block), then run `docker compose up -d` to apply it:

```
MCP_TOKEN=...the 48 characters...
```

On Windows, write that line in `%LOCALAPPDATA%\Findarr\findarr.env`, then quit Findarr (icon near the clock) and start it again.

Without `MCP_TOKEN` (or with fewer than 32 characters) the MCP door stays closed. Removing the line and applying
again revokes the access.

**What the token opens.** It acts as the owner, but only on a fixed list of routes: search, library check, releases,
download, follow-up, alerts, guest requests, download history, connection status and the Rangement API. It does **not**
open the settings (keys, URLs, passwords), the guest accounts, the owner password or the language. A leaked token cannot
read your TMDB/Plex/download-client secrets or create accounts, but it can start downloads and (with the confirmation
phrase) real file operations: keep it as private as a password, and never put it in a shared file.

## 2. Register it

```sh
# Docker (the MCP process runs inside the container, which already knows PORT and MCP_TOKEN)
claude mcp add kesal-findarr -- docker exec -i findarr-app-1 kesal-findarr mcp

# kesal-findarr binary on the same machine as the app
claude mcp add kesal-findarr -e MCP_TOKEN=... -- kesal-findarr mcp

# Windows, in a Command Prompt (the token is read from findarr.env)
claude mcp add kesal-findarr -- "%LOCALAPPDATA%\Programs\Findarr\kesal-findarr.exe" mcp

# app running elsewhere
claude mcp add kesal-findarr -e FINDARR_URL=https://dl.example.org -e MCP_TOKEN=... -- kesal-findarr mcp
```

For Claude Desktop, add the same command to `claude_desktop_config.json`:

```json
{ "mcpServers": { "kesal-findarr": { "command": "docker", "args": ["exec", "-i", "findarr-app-1", "kesal-findarr", "mcp"] } } }
```

`findarr-app-1` is the container's name when you follow the README; `docker ps` shows yours.

`FINDARR_URL` defaults to `http://127.0.0.1:<PORT>` (3085). If the app is not reachable, or the token is wrong, every tool
answers with an error that explains what to fix.

## Safety model

* **Downloads only on request.** `findarr_download` starts a real download. Its description tells the assistant to use it
  only for a title you asked for. Following a title (`findarr_watch_add`) or running the follow-up
  (`findarr_watch_run`) can also start downloads, now or later.
* **Rangement stays in simulation** until you say otherwise. `rangement_configure` can never change it.
  `rangement_set_dry_run(enabled=false)` is refused unless `confirm` is exactly `I understand real copies will start`;
  the tool description tells the assistant to get your explicit agreement first. Turning simulation back on needs no
  confirmation. Even with simulation off, `rangement_run` only files items planned as `ranger`, one copy at a time, and
  every filing can be undone (`rangement_undo`).
* **Secrets are write-only.** The app only reports whether a TMDB key, a Plex token… is set. The assistant is told not
  to ask you to paste secrets in the chat; type them in the web UI.
* The token is checked on every request, in constant time, and only a closed list of routes answers to it.

## Tools

### Search, download, follow-up (`findarr_*`)

| Tool | What it does |
|---|---|
| `findarr_status` | Connections (TMDB, indexer, download client, Plex/Jellyfin), Rangement on/off, follow-up, alerts, pending requests, active downloads, hints. |
| `findarr_search_title` | TMDB search (movies and series): tmdb_id, type, title, year, overview. |
| `findarr_check_library` | Is it already on Plex/Jellyfin? Which episodes of a season? |
| `findarr_series_overview` | Per season: what the indexer offers (pack / episodes), what is on the server, what is upcoming. |
| `findarr_find_releases` | Releases for a movie, a season or an episode, ranked like the web UI. Read-only. |
| `findarr_download` | Send one release to the download client. |
| `findarr_downloads`, `findarr_download_history` | Active downloads; what the app sent (newest first). |
| `findarr_watch_list`, `_add`, `_remove`, `_configure`, `_run` | Automatic follow-up: list, follow a title, stop, switch/quality preferences, run now. |
| `findarr_alerts`, `findarr_dismiss_alert` | Pending alerts; dismiss one or all. |
| `findarr_requests`, `findarr_request_set`, `findarr_request_remove` | Guests' requests: list, mark pending/follow/done/declined (follow = download automatically once released), delete. |

### Rangement (`rangement_*`)

| Tool | What it does |
|---|---|
| `rangement_status` | State, simulation flag, counters, missing folders, next-step hints. |
| `rangement_get_settings` | Current settings (secrets masked). |
| `rangement_configure` | Partial update (language, inputs, destinations, film_libraries, rules, naming, copy method, scan interval, auto_range). Never touches simulation. |
| `rangement_set_dry_run` | Enable/disable simulation (disabling needs the confirmation phrase). |
| `rangement_test_tmdb`, `rangement_test_services` | Read-only connectivity tests. |
| `rangement_browse_folders` | List sub-folders to pick arrival/destination folders. |
| `rangement_scan` | Analyse the arrival folders, wait up to ~60 s, return counters. |
| `rangement_plan` | Summarize the analysis (`filter`: ranger, doublon, a_trier, attendre, ignorer, fait; `limit`). |
| `rangement_search_tmdb`, `rangement_choose` | Look up a title and tell the app which TMDB entry an item really is. |
| `rangement_preview_naming` | Example movie/episode paths for a naming preset or custom formats. |
| `rangement_history`, `rangement_undo` | Recent real filings; revert one. |
| `rangement_run` | File the planned items (refused with HTTP 403 while simulation is on). |

`rangement_configure` semantics: `inputs`, `film_libraries` and `rules` replace the whole list; `destinations` is merged
per category (an empty string removes one); `naming` is merged field by field (a preset name is accepted as a shortcut).
Unknown fields are rejected so typos do not pass silently.

## Resources and prompts

* `kesal://rangement-help`: the Rangement user guide (French) as markdown.
* `kesal://rangement-settings`: current Rangement settings as JSON.
* Prompt `setup_rangement` (optional `language` argument): the guided first-run checklist for Rangement (TMDB key,
  folders, naming, a simulation review, and only then, with your agreement, real copies).

## Tests

```sh
cargo test mcp               # JSON-RPC layer, tools, configure merge logic, and the end-to-end MCP tests (tests/mcp.rs)
```
