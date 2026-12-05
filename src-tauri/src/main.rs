// Desktop shell: one app that
//  - serves the local dashboard (same server as `wrapped dashboard`) in a background thread,
//  - runs the tracker (active window + Spotify media session) in another background thread,
//  - lives in the system tray: closing the window hides it, the tracker keeps running,
//  - can start with Windows (tray menu), then it starts hidden in the tray.
// Database: WRAPPED_DB env var, else ./wrapped.db, else a wrapped.db found in a
// parent folder of the exe. The window footer shows the exact file in use.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

const PORT: u16 = 8787;
/// Second launches knock on this port to wake the first one, then exit.
const WAKE_PORT: u16 = 8788;

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn main() {
    // Only one copy: a second double-click just brings the first window back.
    let wake = match TcpListener::bind(("127.0.0.1", WAKE_PORT)) {
        Ok(l) => l,
        Err(_) => {
            let _ = TcpStream::connect(("127.0.0.1", WAKE_PORT));
            return;
        }
    };
    let minimized = std::env::args().any(|a| a == "--minimized");

    let db_path = wrapped::db::resolve_path_desktop();

    // Dashboard server.
    let p = db_path.clone();
    std::thread::spawn(move || {
        if let Err(e) = wrapped::dashboard::serve_path(&p, PORT) {
            eprintln!("{}", e);
        }
    });
    // Tracker: window samples + Spotify songs, every 5 s, no console output.
    let p = db_path.clone();
    std::thread::spawn(move || {
        if let Err(e) = wrapped::tracker::run(&p, 5, true, true) {
            eprintln!("{}", e);
        }
    });

    // Wait until the server accepts connections (max 5 s) before opening the window.
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", PORT)).is_err() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }

    tauri::Builder::default()
        .on_window_event(|window, event| {
            // Close button hides to the tray; use the tray menu "Quit" to stop tracking.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(move |app| {
            let url = format!("http://127.0.0.1:{}", PORT);
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse().unwrap()))
                .title("Universal Wrapped")
                .inner_size(1100.0, 760.0)
                .visible(!minimized)
                .build()?;

            let handle = app.handle().clone();
            std::thread::spawn(move || {
                for _ in wake.incoming().flatten() {
                    show_main(&handle);
                }
            });

            let open_i = MenuItem::with_id(app, "open", "Open Universal Wrapped", true, None::<&str>)?;
            let auto_i = CheckMenuItem::with_id(app, "autostart", "Start with Windows", true, wrapped::autostart::is_enabled(), None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit (stops tracking)", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_i, &auto_i, &quit_i])?;
            let auto_item = auto_i.clone();
            let mut tray = TrayIconBuilder::new();
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            let tray_icon = tray
                .tooltip("Universal Wrapped (starting)")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "open" => show_main(app),
                    "autostart" => {
                        let want = !wrapped::autostart::is_enabled();
                        let _ = wrapped::autostart::set(want);
                        let _ = auto_item.set_checked(wrapped::autostart::is_enabled());
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;
            // Keep the tooltip honest: shows idle, or the error if the tracker cannot write.
            std::thread::spawn(move || loop {
                let _ = tray_icon.set_tooltip(Some(wrapped::tracker::status_line()));
                std::thread::sleep(Duration::from_secs(10));
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the desktop app");
}
