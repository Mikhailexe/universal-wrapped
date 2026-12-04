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
The token is read from the GITHUB_TOKEN environment variable only. It is
never stored or written anywhere by the app. In PowerShell (one time per
session, before the sync):

    $env:GITHUB_TOKEN = "ghp_your_token_here"
    .\target\release\wrapped.exe github sync

Without a token, public data only:

    .\target\release\wrapped.exe github sync --user Mikhailexe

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

## Test
    cargo test

## Notes
- Time = until the next sample. A gap over 30 seconds (PC asleep, tracker off) is not counted.
- It does not detect idle time yet (if you walk away with a window open, it counts).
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

Starts a small server on `127.0.0.1:8787` (this machine only) and opens your browser on Windows. Use `--port N` to change the port and `--no-open` to skip opening the browser. Press Ctrl+C to stop. The page shows screen time, GitHub, Spotify and YouTube, with a This week / Last week / This month switch. It reads the same SQLite database as the other commands and needs no internet.

Verified on Linux: the endpoints respond, bad input gets 400, a foreign Host header gets 403, and a headless Chrome screenshot shows the page rendering. Not verified on Windows.
