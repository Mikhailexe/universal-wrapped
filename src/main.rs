use chrono::{Local, TimeZone};
use clap::{Parser, Subcommand};
use std::{thread, time::Duration};
use wrapped::{db, report, tracker};

#[derive(Parser)]
#[command(name = "wrapped", about = "Universal Wrapped, Stage 0: window tracker")]
struct Cli {
    /// Path to the SQLite file
    #[arg(long, default_value = "wrapped.db", global = true)]
    db: String,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Record the active window every few seconds (Ctrl+C to stop)
    Track {
        #[arg(long, default_value_t = 5)]
        interval: u64,
    },
    /// Show the top apps by time today
    Top {
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Seconds. Gaps longer than this are not counted.
        #[arg(long, default_value_t = 30)]
        max_gap: i64,
    },
}

fn main() {
    let cli = Cli::parse();
    let conn = match db::open(&cli.db) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Cannot open database {}: {}", cli.db, e);
            std::process::exit(1);
        }
    };
    match cli.cmd {
        Cmd::Track { interval } => {
            if !cfg!(windows) {
                eprintln!("Tracking only works on Windows.");
                std::process::exit(1);
            }
            println!("Tracking every {}s into {}. Press Ctrl+C to stop.", interval, cli.db);
            loop {
                if let Some((app, title)) = tracker::foreground() {
                    let ts = Local::now().timestamp();
                    if let Err(e) = db::insert_sample(&conn, ts, &app, &title) {
                        eprintln!("write failed: {}", e);
                    }
                }
                thread::sleep(Duration::from_secs(interval.max(1)));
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
    }
}
