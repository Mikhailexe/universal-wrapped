# Universal Wrapped

Records which app is in front, every 5 seconds, into a SQLite file.
Imports your GitHub activity into the same file. Then shows you the numbers.

## Install once (Windows)
1. Install Rust from https://rustup.rs (choose the default options).
   If it asks for "Visual Studio C++ Build Tools", install them too.
2. Open a new PowerShell window.

## Build
    cd path\to\wrapped
    cargo build --release

The first build takes a few minutes (it compiles SQLite).

## Run
Start the tracker and leave the window open (Ctrl+C stops it):

    .\target\release\wrapped.exe track

In a second PowerShell window, in the same folder:

    .\target\release\wrapped.exe top

Options: `track --interval 10`, `top --limit 5`, `--db other.db`.
The data is in `wrapped.db` in the folder where you run it. Always run from the same folder.

## GitHub connector
Import your GitHub activity into the same `wrapped.db`, then summarize it.

### Sync

    .\target\release\wrapped.exe github sync

With a token you get your private repos and a much higher request limit.
`wrapped github sync` reads the token from the GITHUB_TOKEN environment variable and keeps it
for that one run; the command never writes it anywhere. In PowerShell (one time per session,
before the sync):

    $env:GITHUB_TOKEN = "ghp_your_token_here"
    .\target\release\wrapped.exe github sync

Without a token, public data only:

    .\target\release\wrapped.exe github sync --user Mikhailexe

### Saving the token in the app
The desktop app can keep the token so you do not have to type it again: Data page > GitHub >
Save token (Forget token removes it). It is encrypted with Windows DPAPI before it is written,
in the app's own settings table, and Windows only lets the same account on the same machine
decrypt it: another Windows account, a new Windows install or a reset user profile shows
"token saved but unreadable" and you save it again. It never leaves the machine, it is not in
the JSON export, it is never written to the log, and "delete everything" on the Data page
removes it.

### Summary

    .\target\release\wrapped.exe github summary
    .\target\release\wrapped.exe github summary --weeks 8 --limit 5

### What gets imported
- Repos you own. Forks are listed but skipped for languages and commits
  (their data mirrors the upstream repo).
- Language bytes per repo (30 most recently pushed repos; `--lang-limit` to change).
- Your commits per repo (author = your GitHub username, last 365 days,
  30 most recently pushed repos; `--commit-repos` and `--days` to change).
  Commits whose email is not linked to your GitHub account are missed.
- Activity events (pushes, pull requests, issues): GitHub only serves the
  last ~90 days, at most 300 events.

### API limits (from GitHub docs, checked Dec 2026)
- Without a token: 60 requests/hour, shared per IP address.
- With a personal access token: 5,000 requests/hour.
- One sync costs about 2 + 2 x (repos scanned) requests: languages and
  commits are one request per repo. With the default 30 repos that is ~65
  requests, fine with a token but just over the free hourly limit without
  one. Without a token, lower the limits: `--lang-limit 10 --commit-repos 10`.
- If you hit the limit, the app tells you when it resets.
Source: https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api

## GitHub stays live (no button)
While the app is open (desktop app or `wrapped dashboard`), GitHub keeps itself up to date. This is a poll, not a push: webhooks need a public address, which a desktop app does not have.
- Every 5 minutes with a token, every 15 minutes without one. Without a token only public data is refreshed, which is what GitHub's 60 requests/hour allows.
- The frequent refresh is the cheap one: the newest events, the repo list, and the commits of the 8 most recently pushed repos. A full sync (every repo, languages, the whole period) runs every 6 hours and on the Sync button.
- A rate limit is respected: when GitHub says to wait, the loop waits that long instead of hammering it, and the app shows the message.
- The token comes from the app (Data page: paste it, Save token) or, on the command line, from `GITHUB_TOKEN`. Saved tokens are encrypted with Windows DPAPI for the current Windows account and stored in the app database; the app never shows the token again and only ever sends it to GitHub. "Forget token" deletes it and the refresh drops back to public data every 15 minutes.
- Data page > GitHub shows which mode is running and when it last synced. `wrapped github sync --user <name>` still works for a one-off.
- If the app is closed, nothing is polled. On the next start it syncs once, then follows the cadence.

## Test
    cargo test

## Notes
- Time = until the next sample. A gap over 30 seconds (PC asleep, tracker off) is not counted.
- After 5 minutes with no keyboard or mouse input it stops recording screen time (Spotify keeps being recorded while a song plays). It starts again as soon as you touch the keyboard or mouse.
- It stores window titles too. Keep wrapped.db private.

## YouTube watch history (Google Takeout)
1. Go to https://takeout.google.com, deselect all, select only "YouTube and YouTube Music",
   click "All YouTube data included", keep only "history", choose format JSON if offered
   (HTML also works), then export and download the ZIP. Unzip it.
2. Import (a file or the whole unzipped folder):

       .\target\release\wrapped.exe youtube import C:\path\to\Takeout

3. Summary:

       .\target\release\wrapped.exe youtube summary

Notes: re-importing is safe (duplicates are skipped). Removed videos are skipped.
HTML files only parse with English dates; the clock is read as your PC's local time.

## Spotify listening history
1. Request your data at https://www.spotify.com/account/privacy/ . Choose "Extended
   streaming history" for the full history (can take up to 30 days), or the basic
   "Account data" (usually a few days, last year only). Unzip the file when it arrives.
2. Import (a file or the unzipped folder):

       .\target\release\wrapped.exe spotify import C:\path\to\Spotify

3. Summary:

       .\target\release\wrapped.exe spotify summary

Plays under 30 seconds count as skips and are left out. Podcasts are skipped.
Both file shapes (Streaming_History_Audio_*.json and StreamingHistory*.json) are read.
The sample files in tests/fixtures are approximations, not real exports.

`wrapped recap` now includes Spotify and YouTube for the period too.

## Dashboard

```powershell
cargo run --release -- dashboard
```

Starts a small server on `127.0.0.1:8787` (this machine only) and opens your browser on Windows. Use `--port N` to change the port and `--no-open` to skip opening the browser. It takes the first free port in 8787-8800, the range the browser extension looks at, and opens the browser at the address it really uses. If every port in that range is taken it says so and falls back to a port the OS picks; the extension then needs that number typed on its options page. Press Ctrl+C to stop. The page shows screen time, GitHub, Spotify and YouTube, with a This week / Last week / This month switch. It reads the same SQLite database as the other commands and needs no internet.

Verified on Linux: the endpoints respond, bad input gets 400, a foreign Host header gets 403, and a headless Chrome screenshot shows the page rendering. Not verified on Windows.

### Dashboard source (React)

The dashboard is a React + TypeScript app in `ui/`. The built result is committed as `assets/index.html` (one self-contained file) and embedded in `wrapped.exe`, so you do NOT need Node to build or run `wrapped dashboard`.

To change the UI (needs Node 18+):

```powershell
cd ui
npm install
npm run build     # writes ../assets/index.html; then rebuild with cargo
```

For live editing: run `wrapped dashboard --no-open --port 8787` in one terminal and `npm run dev` in `ui/` in another. The dev server proxies `/api` to port 8787 exactly, so while you edit, the dashboard has to be the program holding 8787 (stop whatever else has it).

## Desktop app (Tauri 2) - NOT TESTED after the tray change
One app instead of PowerShell windows. It shows the dashboard (opens on Stats), runs the tracker in the background (active window every 5 s, plus Spotify songs and YouTube videos from the Windows media session) and lives in the system tray.
- Closing the window hides it to the tray. Tracking keeps running. Tray icon: left click opens the window; right click menu: Open, "Start with Windows" (tick box), "Quit (stops tracking)".
- "Start with Windows" writes a per-user entry in HKCU\Software\Microsoft\Windows\CurrentVersion\Run (no admin). After a Windows start the app opens hidden in the tray. Untick it to remove the entry.
- Only one copy runs: starting it again brings the first window back.
- The window loads the page from the app's own local server: at each start the app takes the first free port in 8787-8800 (the range the extension looks at), and only when all of them are busy does it use a port the OS picks, which the Data page then shows so it can be typed into the extension. The page's security headers, including the `Content-Security-Policy`, come from that server. `tauri.conf.json` keeps `csp: null` because Tauri's own CSP setting only covers pages Tauri serves itself, not this one.
- Do NOT also run `wrapped track` in PowerShell while the app is open: samples would be written twice.
- The folder with the database: see "Which database file is used" below. Autostart starts the app from Windows' own folder, so set `setx WRAPPED_DB "C:\full\path\wrapped.db"` once (then reopen PowerShell), otherwise the app may pick a different wrapped.db than the one you use now.

Build (once, in PowerShell, in the project folder):
```
cd src-tauri
cargo install tauri-cli --version "^2" --locked
cargo tauri build
```
Result: `src-tauri\target\release\wrapped-desktop.exe`, and installers in `src-tauri\target\release\bundle\` (msi and nsis). Run the installer once, then start "Universal Wrapped" from the Start menu. The app binds its own port (the first free one in 8787-8800), so it cannot collide with another program and the window always shows the app's own server.

The installers and the exe are unsigned (no code-signing certificate). Windows SmartScreen shows "Windows protected your PC" the first time: click **More info**, then **Run anyway**. Some antivirus tools also flag unsigned installers that came from a browser download.

## Which database file is used

All commands, the dashboard and the desktop app pick the file in this order: `--db PATH`, the `WRAPPED_DB` environment variable, `wrapped.db` in the current folder if it exists, a `wrapped.db` in a parent folder of the program (so `src-tauri\target\release\wrapped-desktop.exe` finds the one in the project folder), else a new `wrapped.db` in the current folder. The dashboard and desktop app show the exact file and its row counts in the footer. If every card is empty, check that footer first: a wrong or empty file path is the usual reason. To force one file for good: `setx WRAPPED_DB "C:\full\path\wrapped.db"` (then open a new PowerShell).

## Wrapped slideshow

`wrapped dashboard` and the desktop app now open on a full-screen "Wrapped" slideshow (click right/left side, arrow keys or Space, swipe; the top bar picks This week / Last week / This month / This year; "Dashboard" opens the card view, Esc too). Slides: intro, screen time, top apps, Spotify minutes, top artist, top track, YouTube, GitHub, summary. A source with no data in the period gets no slide, and the last slide says which ones were skipped. Honesty notes are on the slides: screen time is sampled (measured), Spotify minutes are measured from the export, YouTube is a video count only (Takeout has no watch time).

To rebuild after pulling: `cargo build --release` (the slideshow is already built into `assets/index.html`). For the desktop app: `cd src-tauri` then `cargo tauri build`.

## Stats pages

The Stats view (button in the slideshow and dashboard headers) has one page per source: Spotify, YouTube, GitHub and Screen time, each in its own palette. Same layout on each: period chips (Today to All time), KPI strip, ranked table with tabs, by-hour and by-weekday panels, a 26-week heatmap, a recent rail, and the same period in the other sources. Only real data is shown. Missing data is never shown as zero: a source with nothing imported, or a period outside the stored range, shows `-` with the reason and the real date range of the data, and the screen-time page adds a tracker coverage block (minutes recorded, days recorded, percent of the time that has passed, one bar per day) so a week where the tracker was off does not look like a quiet week. The tracker pill in the header polls `/api/status` every 30 seconds and turns amber or red when the tracker is idle, stopped, or has not written for a while. Each page lists what its source cannot provide (for example YouTube has no watch time, Spotify's export has no genre). API: `/api/stats?source=spotify|youtube|github|screen&period=today|week|month|lastmonth|4weeks|6months|year|all`.

## Updates

The desktop app reads the manifest of the newest release (`https://github.com/Mikhailexe/universal-wrapped/releases/latest/download/latest.json`), so a new release is found without the address changing. Finding one does not install it: the tray menu gets an item that names the version ("Install update 0.1.6"), and nothing is downloaded or replaced until that item is clicked, because an install restarts the app while it is running. A check that finds nothing, an offline machine, or a signature that does not match the public key in `tauri.conf.json` leaves the app exactly as it is, and the next start checks again.

Building a release needs the signing key: `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in the repository secrets. Without them the Windows build still runs and still produces the installers, but it has no updater bundle and no `latest.json`, and a build that is meant to be a release fails on purpose rather than publishing one that cannot update itself.

## Your data: export and delete
Everything the app collected is in the one `wrapped.db` file (path shown in the footer of every page). The Data page has a section for it:
- **Export my data (JSON)** downloads every row of every table the app fills as one JSON file, with the app name, format number, export time and the database path at the top. That includes the browsing history, the site names and colours you set, the app names and the hidden sites, not only screen time, Spotify, YouTube and GitHub. The file is written straight to the download as it is read, so a big database does not have to fit in memory.
- **What the export never contains:** the app's settings table, which holds the GitHub token encrypted for this Windows account. A JSON file is plain text, and a token in one would hand over the account. The export says so in a `not_included` field, so the difference between the file and the app is a stated decision rather than a missing table.
- **Delete** empties one source or everything. It asks you to type `DELETE` first, then removes the rows, vacuums the file and folds the write-ahead log back in, so the deleted pages are not left behind in the log. Deleting everything also clears the app's settings, the saved GitHub token included: the point of the button is to leave nothing about you in the file. Deleting one source leaves the settings alone. If the vacuum or the log checkpoint fails, the page says so instead of claiming a clean purge. By default the raw copies the importers kept in the `imports` folder next to the database are deleted too (untick it to keep them). Deleting cannot be undone, so export first if you want a copy.
- **Merging an older `wrapped.db`** checks the file first (`PRAGMA quick_check`) and refuses a damaged one without touching yours. The copy of all history runs in one transaction, so a merge that fails leaves nothing half-written. The settings table is never merged: a token from another file is encrypted for whatever Windows account wrote it, so copying it here would break the token that works.

## Why no Spotify / YouTube API sync
- Spotify: the Web API only returns the last 50 plays, and since Feb 2026 a new developer app only works if its owner has Spotify Premium. The export import is the supported route (checked Dec 2026: https://developer.spotify.com/documentation/web-api/reference/get-recently-played and https://developer.spotify.com/documentation/web-api/concepts/quota-modes).
- YouTube: Google removed watch history from the Data API in 2016. Takeout is the only route (https://developers.google.com/youtube/data/revision_history).

## Spotify songs going forward (no Premium, no API)
`wrapped track` now also reads the Windows media session (SMTC, the same thing that drives the volume pop-up) every interval. If Spotify (desktop app, also when it is not the focused window) is playing, the song is stored in the same `spotify_plays` table as the export, so the Spotify stats page shows both. Rules: a play is stored once it reached 30 s of real playback (same rule as the export), the row keeps updating while the song plays, pauses are not counted, gaps over 15 s (sleep) are not counted, ads and tracks without an artist are ignored. Only sessions whose app id contains "spotify" are recorded, so YouTube in a browser is not mixed in (it is recorded separately, see below). Turn off with `wrapped track --no-music`. It only sees songs from the day you start tracking. Overlap warning: if you later import a Spotify export that covers the same days, the same song can appear twice (timestamps differ by a few seconds). Import the export first, then track.
NOT TESTED on a real Windows PC: the Windows part type-checks against the Windows API but I could not run it. The counting logic has unit tests.

## YouTube videos going forward (live capture)
The same media session carries what a browser plays, so `wrapped track` (and the desktop app) now records YouTube videos too, into the same `youtube_watches` table as the Takeout import, marked `source = 'live'`.

This is Windows-only: it reads the Windows media session (SMTC), so it does nothing on another system, and it has only ever been exercised on Windows. What decides that a session is YouTube is the page title the session itself carries: the site's name at the end of it ("Video - YouTube", "Song - YouTube Music", in English or Arabic). A page that merely mentions the word in the middle ("YouTube strategy - Google Docs") is not counted. When the title carries no site name, the browser extension's report of the tab in front is the second signal, and no window has to be in front for either. Rules:
- A browser's session is only recorded as YouTube when the window in front is a YouTube page (its title contains `- YouTube`, which also covers YouTube Music, whatever the browser appends to the title). Other browser video is ignored, so a Netflix tab is not filed as YouTube.
- A video is stored once it reached 30 s of real playback, the row keeps updating while it plays, pauses and gaps over 15 s (sleep) are not counted, and ads (`Advertisement`) are skipped.
- The media session gives no video id, so the row's id is a hash of the channel and title. Two different videos with the same title on the same channel look like one.
- If you import a Takeout history later, a live row for the same video within 2 minutes of an imported watch is deleted, so the watch is counted once (the import wins).
- Known limit: a video playing in a background tab, or in a window that is not in front, is not recorded. YouTube also does not report a position for every video, so a video on repeat may be stored as one long watch instead of two.

To see what this PC actually reports before trusting any of it:
```
.\target\release\wrapped.exe nowplaying --debug
```
It prints the window in front, then every media session with its app id, play state, position and title, and finally the row the tracker would store. If a YouTube video is playing and nothing shows up there, the media session is the reason, not the parser.

## Start view and motion
The app now opens on Stats (Wrapped is one click away; `#view=wrapped` in the address opens it directly). Stats has count-up numbers, staggered cards and rows, growing bars, a fading heatmap and hover lift. Wrapped slides slide in from the direction you move. Everything is off when Windows "Animation effects" / reduced motion is on (prefers-reduced-motion).

## Data page (no command line)

In the desktop app, Stats > "Add data" opens the Data page: pick your Spotify export ZIP, a YouTube Takeout file (ZIP/JSON/HTML), sync GitHub by username (an optional token can be saved once, encrypted for this Windows account: see "Saving the token in the app"), or merge an older `wrapped.db`. Files are chosen with a file picker; drag-and-drop is not supported. The desktop app uses `wrapped.db` next to the exe if one exists, otherwise `%APPDATA%\UniversalWrapped\wrapped.db`, so `WRAPPED_DB` is not needed.

## Websites the extension reports

The extension in `extension/` sends the address of the browser tab you have in front to the local server, so a site can be counted like an app. Page contents are never read. Data page > Websites lists what it has seen and lets you name, colour, track or remove a site.

What is kept is the site, not the page: the host (`github.com`), the minute it was in front, and nothing else. The path, the query string and the page title are dropped before the row is written, because the statistics only ever use the site. One exception, and it is on purpose: a YouTube Short is counted as its own kind, so a Short keeps a `/shorts` marker and nothing more (no video id, no query string). Rows collected by older versions are reduced to the same thing once, on the first start after updating, without touching the minute or the host, so every site-minute total and every count stays exactly as it was.

Each tracked site shows its own icon. The app asks that site for `/favicon.ico` (https first, then http) and, if that fails, reads the `<link rel="icon">` address from the site's own page. It never uses a third-party icon service, so the list of sites you follow is not sent anywhere. Fetching an icon means the app contacts that domain once; the bytes are then stored in the app database (`web_icons` table) and served from the local server, so opening the dashboard does not contact the site again. When a site has no icon or could not be reached, its coloured letter tile stays, and a backfill pass retries at start and every 6 hours (20 sites per pass). `POST /api/sites/icon` with `{"host":"example.com"}` fetches one immediately.

## Known limits and data rules

- Imports run in one transaction each and the database uses WAL, so a failed import leaves nothing half-written and the tracker keeps writing during an import.
- The original Spotify/YouTube file you pick is copied to an `imports` folder next to `wrapped.db`, so it can be re-imported if parsing improves. The copy is made only after the import has worked: a file that failed to parse leaves nothing behind, so the folder holds only files that were actually read. Each copy carries the second and the nanosecond it was made, and a counter if that name is somehow taken, so two imports in the same second cannot replace each other. Copies do not expire on their own: they stay until you delete them, and "delete everything" on the Data page removes the whole folder along with the rows.
- Imports have size limits a real export does not reach: a file picked on the Data page may be up to 2 GB, and a ZIP may unpack to at most 4 GB of history files. That unpacking limit counts the bytes actually written out, not the sizes the ZIP declares, and only `.json` and `.html` entries are unpacked at all, so a Takeout full of video files is not unpacked.
- The GitHub token saved in the app is encrypted for this Windows account only (see "Saving the token in the app"); the environment variable the command line reads is never written anywhere.
- Spotify: a play recorded by the tracker and then found in an export (same song, end times within 2 minutes) is counted once; the export row wins. A song on repeat (same track back to back) is stored as two listens when the player reports a playback position and it jumps back to the start; players that report no position give one long listen instead.
- YouTube live capture: see "YouTube videos going forward" above for what is and is not recorded.
- YouTube: ads and YouTube Music entries are left out. Titles are read in any language; HTML dates need an English month name ("Dec 4, 2026, 3:04:15 PM EET"), other languages are reported as unreadable. A zone name that is not recognised is read as this PC's time.
- GitHub: commits are read from each repo's default branch only. Repos listed: owned, collaborator and organization repos (with a token; without one only the user's public repos).
- Screen time: the tracker (desktop app and `wrapped track`) stops recording after 5 minutes without keyboard/mouse input and the tray tooltip says `idle, not recording`; Spotify plays are still recorded. Windows from some apps (UWP) show as `ApplicationFrameHost.exe`; processes that cannot be inspected show as `(protected process)`.
- The local server answers only for Host `127.0.0.1`/`localhost`, POST requests need a custom header, and every page is sent with a `Content-Security-Policy` that allows only this server (`default-src 'self'`, no remote scripts, images or connections).
- The weekly `week` column in the CLI summaries uses UTC; the dashboard uses local days.
