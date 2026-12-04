// Desktop shell: runs the same local dashboard server as `wrapped dashboard`
// in a background thread and shows it in a native window.
// Database: WRAPPED_DB env var, else ./wrapped.db, else a wrapped.db found in a
// parent folder of the exe (so src-tauri/target/release/ finds the project one).
// The window footer shows the exact file in use.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::TcpStream;
use std::time::{Duration, Instant};
use tauri::{WebviewUrl, WebviewWindowBuilder};

const PORT: u16 = 8787;

fn main() {
    let db_path = wrapped::db::resolve_path(None);
    std::thread::spawn(move || {
        let conn = match wrapped::db::open(&db_path) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("cannot open database {}: {}", db_path, e);
                return;
            }
        };
        if let Err(e) = wrapped::dashboard::serve(&conn, PORT, None) {
            eprintln!("{}", e);
        }
    });

    // Wait until the server accepts connections (max 5 s) before opening the window.
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", PORT)).is_err() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }

    tauri::Builder::default()
        .setup(|app| {
            let url = format!("http://127.0.0.1:{}", PORT);
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse().unwrap()))
                .title("Universal Wrapped")
                .inner_size(1100.0, 760.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the desktop app");
}
