use chrono::{Local, TimeZone};
use clap::{Parser, Subcommand};
use wrapped::{dashboard, db, github, nowplaying, recap, report, spotify, tracker, youtube};

#[derive(Parser)]
#[command(name = "wrapped", about = "Universal Wrapped, Stage 0: window tracker + GitHub connector")]
struct Cli {
    /// Path to the SQLite file (default: WRAPPED_DB env var, else ./wrapped.db)
    #[arg(long, global = true)]
    db: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Record the active window every few seconds (Ctrl+C to stop)
    Track {
        #[arg(long, default_value_t = 5)]
        interval: u64,
        /// Do not record Spotify songs from the Windows media session
        #[arg(long)]
        no_music: bool,
    },
    /// Print what the Windows media session reports right now (check live capture before trusting it)
    #[command(name = "nowplaying")]
    NowPlaying {
        /// Also print what the tracker would record from that session
        #[arg(long)]
        debug: bool,
    },
    /// Show the top apps by time today
    Top {
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Seconds. Gaps longer than this are not counted.
        #[arg(long, default_value_t = 30)]
        max_gap: i64,
    },
    /// Recap of a week or month: screen time + GitHub activity together
    Recap {
        /// Previous full week instead of this week so far
        #[arg(long)]
        last_week: bool,
        /// Recap a month: no value = this month so far, or a month like 2026-11
        #[arg(long, value_name = "YYYY-MM", num_args = 0..=1, default_missing_value = "")]
        month: Option<String>,
        #[arg(long, default_value_t = 5)]
        limit: usize,
        /// Seconds. Gaps longer than this are not counted.
        #[arg(long, default_value_t = 30)]
        max_gap: i64,
    },
    /// GitHub activity: import and summarize
    #[command(subcommand)]
    Github(GithubCmd),
    /// YouTube watch history from a Google Takeout export
    #[command(subcommand)]
    Youtube(YoutubeCmd),
    /// Spotify listening history from the privacy-data export
    #[command(subcommand)]
    Spotify(SpotifyCmd),
    /// Open the local dashboard in your browser (served on 127.0.0.1 only)
    Dashboard {
        #[arg(long, default_value_t = 8787)]
        port: u16,
        /// Do not open the browser automatically
        #[arg(long)]
        no_open: bool,
    },
}

#[derive(Subcommand)]
enum SpotifyCmd {
    /// Import Streaming_History_Audio_*.json or StreamingHistory*.json (file or unzipped folder)
    Import { path: String },
    /// Summarize imported listening (plays under 30s count as skips and are left out)
    Summary {
        #[arg(long, default_value_t = 8)]
        weeks: usize,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
}

#[derive(Subcommand)]
enum YoutubeCmd {
    /// Import watch-history.json or .html (a file, or the unzipped Takeout folder)
    Import {
        path: String,
    },
    /// Summarize imported watch history
    Summary {
        #[arg(long, default_value_t = 8)]
        weeks: usize,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Re-classify the rows already in the database: searches and ads stop counting as videos,
    /// YouTube Music plays move to the songs, and YouTube rows the tracker filed under other media
    /// move back. Nothing is deleted, and the file is backed up first.
    Reclassify,
}

#[derive(Subcommand)]
enum GithubCmd {
    /// Import events, repos and languages from the GitHub API.
    /// Reads the token from the GITHUB_TOKEN env var; without it, public data only.
    Sync {
        /// GitHub username. Defaults to the token's owner.
        #[arg(long)]
        user: Option<String>,
        /// How many of the most recently pushed repos get language stats
        /// (one API request per repo; without a token you only have 60/hour)
        #[arg(long, default_value_t = 30)]
        lang_limit: usize,
        /// How many of the most recently pushed repos get scanned for your commits
        #[arg(long, default_value_t = 30)]
        commit_repos: usize,
        /// How far back the commit scan looks, in days
        #[arg(long, default_value_t = 365)]
        days: u32,
        /// Only the cheap refresh the app runs in the background (newest events, repo list, recent commits)
        #[arg(long)]
        light: bool,
    },
    /// Summarize the imported GitHub activity
    Summary {
        /// How many recent weeks to list
        #[arg(long, default_value_t = 12)]
        weeks: usize,
        /// Max repos and languages to list
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
}

fn plural(n: i64, word: &str) -> String {
    if n == 1 {
        format!("{} {}", n, word)
    } else {
        format!("{} {}s", n, word)
    }
}

fn main() {
    let cli = Cli::parse();
    let db_path = db::resolve_path(cli.db.as_deref());
    // A reader must not invent the file it is about to read. A typo in a path used to leave a
    // brand-new empty database behind and a page of honest-looking zeroes; now it stops and says
    // the file is not there. Only the commands that write data may create one.
    let writer = matches!(
        &cli.cmd,
        Cmd::Track { .. }
            | Cmd::Github(GithubCmd::Sync { .. })
            | Cmd::Youtube(YoutubeCmd::Import { .. })
            | Cmd::Youtube(YoutubeCmd::Reclassify)
            | Cmd::Spotify(SpotifyCmd::Import { .. })
    );
    if !writer && !std::path::Path::new(&db_path).exists() {
        eprintln!(
            "There is no database at {}.\nPoint --db (or WRAPPED_DB) at the file the tracker writes. Nothing was created.",
            db_path
        );
        std::process::exit(2);
    }
    let conn = match db::open(&db_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Cannot open database {}: {}", db_path, e);
            std::process::exit(1);
        }
    };
    match cli.cmd {
        Cmd::NowPlaying { debug } => match nowplaying::probe() {
            Ok(lines) => {
                for l in lines {
                    println!("{}", l);
                }
                if debug {
                    match nowplaying::read_media() {
                        Ok(Some(s)) => println!(
                            "would record: source={} artist={:?} title={:?} playing={} pos_ms={}",
                            s.source, s.artist, s.title, s.playing, s.pos_ms
                        ),
                        Ok(None) => println!("would record: nothing recognised"),
                        Err(e) => println!("would record: error: {}", e),
                    }
                }
            }
            Err(e) => eprintln!("nowplaying: {}", e),
        },
        Cmd::Track { interval, no_music } => {
            if !cfg!(windows) {
                eprintln!("Tracking only works on Windows.");
                std::process::exit(1);
            }
            // One recorder per database. The desktop app and this command share the file, and two
            // writers behind one SQLite file is what produces "database is locked".
            let _owner = match wrapped::instance::acquire(&db_path) {
                Ok(g) => Some(g),
                Err(wrapped::instance::Busy::Running(pid)) => {
                    eprintln!(
                        "Another copy of Universal Wrapped (process {}) is already recording into {}.\nQuit it first, then start this one.",
                        pid, db_path
                    );
                    std::process::exit(3);
                }
                Err(wrapped::instance::Busy::Unreadable) => None,
            };
            println!("Tracking every {}s into {}. Press Ctrl+C to stop.", interval, db_path);
            if !no_music {
                println!("Also recording Spotify songs (Windows media session). Use --no-music to turn off.");
            }
            if let Err(e) = tracker::run(&db_path, interval, !no_music, false) {
                eprintln!("{}", e);
                std::process::exit(1);
            }
        }
        Cmd::Top { limit, max_gap } => {
            let now = Local::now();
            let start = Local
                .from_local_datetime(&now.date_naive().and_hms_opt(0, 0, 0).unwrap())
                .earliest()
                .map(|d| d.timestamp())
                .unwrap_or(now.timestamp() - 86_400);
            let rows = report::top_apps(&conn, start, now.timestamp() + 1, max_gap, limit)
                .unwrap_or_else(|e| {
                    eprintln!("query failed: {}", e);
                    std::process::exit(1);
                });
            if rows.is_empty() {
                println!("No data for today yet. Run: wrapped track");
                return;
            }
            println!("Top apps today:");
            for (i, (app, secs)) in rows.iter().enumerate() {
                println!("{:>2}. {:<30} {}", i + 1, app, report::fmt_duration(*secs));
            }
        }
        Cmd::Recap { last_week, month, limit, max_gap } => {
            let scope = if let Some(m) = month {
                let parsed = if m.is_empty() {
                    None
                } else {
                    let parts: Vec<&str> = m.split('-').collect();
                    match (parts.first().and_then(|y| y.parse::<i32>().ok()), parts.get(1).and_then(|mo| mo.parse::<u32>().ok())) {
                        (Some(y), Some(mo)) if (1..=12).contains(&mo) && (2000..=2100).contains(&y) => Some((y, mo)),
                        _ => {
                            eprintln!("Bad --month value \"{}\". Use YYYY-MM, for example 2026-11.", m);
                            std::process::exit(1);
                        }
                    }
                };
                recap::Scope::Month(parsed)
            } else if last_week {
                recap::Scope::LastWeek
            } else {
                recap::Scope::ThisWeek
            };
            let r = recap::recap(&conn, scope, max_gap, limit).unwrap_or_else(|e| {
                eprintln!("query failed: {}", e);
                std::process::exit(1);
            });
            println!("{}", r.label);
            println!();
            println!("Screen time tracked: {}", report::fmt_duration(r.tracked_secs));
            if r.top_apps.is_empty() {
                println!("No app data in this period. Is the tracker running? (wrapped track)");
            } else {
                println!("Top apps:");
                for (i, (app, secs)) in r.top_apps.iter().enumerate() {
                    println!("{:>2}. {:<30} {}", i + 1, app, report::fmt_duration(*secs));
                }
            }
            println!();
            if r.github_synced {
                println!("GitHub: {}, {} ({} of them pushes)", plural(r.commits, "commit"), plural(r.events, "event"), r.pushes);
                if !r.top_repos.is_empty() {
                    println!("Top repos this period:");
                    for (i, (repo, n)) in r.top_repos.iter().enumerate() {
                        println!("{:>2}. {:<40} {}", i + 1, repo, plural(*n, "commit"));
                    }
                }
                if !r.languages.is_empty() {
                    print!("Languages (overall): ");
                    let parts: Vec<String> = r.languages.iter().take(3).map(|(l, _)| l.clone()).collect();
                    println!("{}", parts.join(", "));
                }
            } else {
                println!("GitHub: not synced yet. Run: wrapped github sync");
            }
            println!();
            if r.sp_plays > 0 {
                println!("Spotify: {}, {} listened", plural(r.sp_plays, "play"), report::fmt_duration(r.sp_ms / 1000));
                for (i, (a, ms)) in r.sp_top_artists.iter().enumerate() {
                    println!("{:>2}. {:<30} {}", i + 1, a, report::fmt_duration(ms / 1000));
                }
            } else {
                println!("Spotify: nothing in this period (import with: wrapped spotify import <path>)");
            }
            println!();
            if r.yt_videos > 0 {
                println!("YouTube: {} watched", plural(r.yt_videos, "video"));
                for (i, (c, n)) in r.yt_top_channels.iter().enumerate() {
                    println!("{:>2}. {:<30} {}", i + 1, c, plural(*n, "video"));
                }
            } else {
                println!("YouTube: nothing in this period (import with: wrapped youtube import <path>)");
            }
        }
        Cmd::Dashboard { port, no_open } => {
            // Bind before opening the browser: if another program already holds the port, the
            // browser must not open that program's page. A busy port moves to the next free one
            // and the address actually used is printed.
            let mut listener = None;
            let mut used = port;
            for candidate in [port, port.saturating_add(1), port.saturating_add(2), port.saturating_add(3), 0] {
                match std::net::TcpListener::bind(("127.0.0.1", candidate)) {
                    Ok(l) => {
                        used = l.local_addr().map(|a| a.port()).unwrap_or(candidate);
                        listener = Some(l);
                        break;
                    }
                    Err(e) => {
                        if candidate == port {
                            println!("Port {} is busy ({}).", port, e);
                        }
                    }
                }
            }
            let Some(listener) = listener else {
                eprintln!("Cannot start the dashboard server on 127.0.0.1:{}.", port);
                std::process::exit(1);
            };
            let url = format!("http://127.0.0.1:{}", used);
            println!("Dashboard: {}  (Ctrl+C to stop)", url);
            if !no_open && cfg!(windows) {
                let _ = std::process::Command::new("cmd").args(["/C", "start", "", &url]).spawn();
            }
            if let Err(e) = dashboard::serve_listener(listener, &db_path) {
                eprintln!("{}", e);
                std::process::exit(1);
            }
        }
        Cmd::Spotify(SpotifyCmd::Import { path }) => match spotify::import_path(&conn, &path) {
            Ok(s) => {
                println!("Imported Spotify history from {} file(s).", s.files);
                println!("  {} entries read, {} new, {} skipped (podcasts or unreadable)", s.rows_seen, s.inserted, s.skipped);
                if let (Some(a), Some(b)) = (&s.first, &s.last) {
                    println!("  range: {} .. {}", a, b);
                }
            }
            Err(e) => {
                eprintln!("import failed: {}", e);
                std::process::exit(1);
            }
        },
        Cmd::Spotify(SpotifyCmd::Summary { weeks, limit }) => match spotify::summary(&conn, weeks, limit) {
            Ok(s) if s.plays == 0 => println!("No Spotify data yet. Run: wrapped spotify import <path>"),
            Ok(s) => {
                println!("Spotify: {} plays, {} listened", s.plays, report::fmt_duration(s.total_ms / 1000));
                println!();
                println!("Top artists (by time):");
                for (i, (a, ms)) in s.top_artists.iter().enumerate() {
                    println!("{:>2}. {:<30} {}", i + 1, a, report::fmt_duration(ms / 1000));
                }
                println!();
                println!("Top tracks (by plays):");
                for (i, (t, a, n)) in s.top_tracks.iter().enumerate() {
                    println!("{:>2}. {} - {} ({})", i + 1, t, a, plural(*n, "play"));
                }
                println!();
                println!("By week:");
                for (w, ms) in &s.weeks {
                    println!("  {}  {}", w, report::fmt_duration(ms / 1000));
                }
            }
            Err(e) => {
                eprintln!("query failed: {}", e);
                std::process::exit(1);
            }
        },
        Cmd::Youtube(YoutubeCmd::Reclassify) => {
            // A backup first. VACUUM INTO writes a complete copy even though the live database runs
            // in WAL mode, where the main file on its own can be missing the newest writes.
            let stamp = Local::now().format("%Y%m%d-%H%M%S");
            let backup = format!("{}.bak-{}", db_path, stamp);
            match conn.execute("VACUUM INTO ?1", [&backup]) {
                Ok(_) => println!("Backed up to {}", backup),
                Err(e) => {
                    eprintln!("Could not back up {}: {}. Nothing was changed.", db_path, e);
                    std::process::exit(1);
                }
            }
            match youtube::reclassify(&conn) {
                Ok(r) => {
                    println!("Looked at {} stored rows.", r.scanned);
                    println!(
                        "  {} videos, {} songs, {} ads, {} searches and other activity",
                        r.videos, r.songs, r.ads, r.activity
                    );
                    if r.moved_from_other > 0 {
                        println!("  {} YouTube plays moved out of other media", r.moved_from_other);
                    }
                    println!("Nothing was deleted. The backup is {}", backup);
                }
                Err(e) => {
                    eprintln!("Could not re-classify: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Cmd::Youtube(YoutubeCmd::Import { path }) => match youtube::import_path(&conn, &path) {
            Ok(s) => {
                println!("Read {} as {} ({} file(s)).", s.source, s.format, s.files);
                println!("  {} rows read: {} new, {} already here, {} unreadable, {} ads left out, {} searches and other activity left out",
                    s.rows_seen, s.inserted, s.present, s.skipped_bad, s.filtered, s.not_watch);
                if s.songs > 0 {
                    println!("  {} of the new rows are YouTube Music songs, counted with the songs", s.songs);
                }
                if s.unlinked > 0 {
                    println!("  {} of the videos have no link left (removed since) and were kept", s.unlinked);
                }
                if let Some(ex) = &s.bad_example {
                    println!("  first row that could not be read: {}", ex);
                }
                if let (Some(a), Some(b)) = (&s.first, &s.last) {
                    println!("  range: {} .. {}", a, b);
                }
            }
            Err(e) => {
                eprintln!("import failed: {}", e);
                std::process::exit(1);
            }
        },
        Cmd::Youtube(YoutubeCmd::Summary { weeks, limit }) => match youtube::summary(&conn, weeks, limit) {
            Ok(s) if s.total == 0 => println!("No YouTube data yet. Run: wrapped youtube import <path>"),
            Ok(s) => {
                println!("YouTube: {} videos watched", s.total);
                println!();
                println!("Top channels:");
                for (i, (c, n)) in s.top_channels.iter().enumerate() {
                    println!("{:>2}. {:<35} {}", i + 1, c, plural(*n, "video"));
                }
                println!();
                println!("By week:");
                for (w, n) in &s.weeks {
                    println!("  {}  {}", w, plural(*n, "video"));
                }
            }
            Err(e) => {
                eprintln!("query failed: {}", e);
                std::process::exit(1);
            }
        },
        Cmd::Github(GithubCmd::Sync { user, lang_limit, commit_repos, days, light }) => {
            let client = github::Client::from_env();
            if !client.has_token() {
                println!("No GITHUB_TOKEN set: importing public data only (60 requests/hour limit).");
            }
            if light {
                // The refresh the background loop runs, forced from the command line.
                let Some(u) = user.as_deref() else {
                    eprintln!("--light needs --user (there is no token to read the owner from).");
                    std::process::exit(2);
                };
                match github::sync_light(&conn, &client, u, 8, 30) {
                    Ok(s) => println!(
                        "Light refresh for @{}: {} new events, {} new commits, {} repos listed.",
                        u, s.events_stored, s.commits_stored, s.repos
                    ),
                    Err(e) => {
                        eprintln!("refresh failed: {}", e);
                        std::process::exit(1);
                    }
                }
            } else {
            match github::sync(&conn, &client, user.as_deref(), lang_limit, commit_repos, days) {
                Ok(s) => {
                    println!("Synced GitHub activity for @{} ({}).", s.username, if s.own_account {
                        "with token, private repos included"
                    } else if s.used_token {
                        "with token"
                    } else {
                        "public data only"
                    });
                    println!(
                        "  events: {} new, {} total in db (GitHub only serves the last ~90 days)",
                        s.events_stored, s.events_total
                    );
                    if let (Some(o), Some(n)) = (&s.oldest_event, &s.newest_event) {
                        println!("  event range: {} .. {}", o, n);
                    }
                    println!(
                        "  commits: {} new, {} total in db (last {} days, {} repos scanned)",
                        s.commits_stored, s.commits_total, s.days, s.commit_repos_scanned
                    );
                    println!(
                        "  repos: {} listed, language stats for {} ({} rows)",
                        s.repos, s.repos_with_languages, s.language_rows
                    );
                }
                Err(e) => {
                    eprintln!("sync failed: {}", e);
                    std::process::exit(1);
                }
            }
            }
        }
        Cmd::Github(GithubCmd::Summary { weeks, limit }) => {
            match github::summary(&conn, weeks, limit) {
                Ok(None) => {
                    println!("No GitHub data yet. Run: wrapped github sync");
                }
                Ok(Some(s)) => {
                    println!("GitHub activity for @{} ({})", s.username, s.mode);
                    println!("Synced: {}. Events cover at most the last ~90 days (GitHub limit).", s.synced_at);
                    println!();
                    println!(
                        "Total: {} commits across {} repos (last year); {} activity events, {} of them pushes (last ~90 days)",
                        s.total_commits, s.repos_with_commits, s.total_events, s.pushes
                    );
                    if !s.top_repos.is_empty() {
                        println!();
                        println!("Top repos by commits:");
                        for (i, (repo, n)) in s.top_repos.iter().enumerate() {
                            println!("{:>2}. {:<40} {}", i + 1, repo, plural(*n, "commit"));
                        }
                    }
                    if !s.languages.is_empty() {
                        println!();
                        println!("Languages (by bytes of code):");
                        for (i, (lang, bytes)) in s.languages.iter().enumerate() {
                            println!("{:>2}. {:<20} {}", i + 1, lang, github::fmt_bytes(*bytes));
                        }
                        if s.repos_without_languages > 0 {
                            println!(
                                "   ({} repos with no language data: empty repos, or over the --lang-limit)",
                                s.repos_without_languages
                            );
                        }
                    }
                    if !s.weeks.is_empty() {
                        println!();
                        println!("By week:");
                        for (week, commits, events) in &s.weeks {
                            println!("  {}  {:>8}, {:>8}", week, plural(*commits, "commit"), plural(*events, "event"));
                        }
                        if s.total_commits == 0 && s.total_events == 0 {
                            println!();
                            println!("Nothing found. If you expected commits: they are matched by your GitHub username, so commits whose email is not linked to your account are missed.");
                        }
                    }
                }
                Err(e) => {
                    eprintln!("query failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
    }
}
