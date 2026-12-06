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
use tauri_plugin_updater::UpdaterExt;

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn main() {
    let mut guard: Option<wrapped::instance::Guard> = None;
    let minimized = std::env::args().any(|a| a == "--minimized");

    let db_path = wrapped::db::resolve_path_desktop();

    // One copy per database, decided by the database itself rather than by a port. The guard is
    // held for the life of the process; a copy that does not own the database never opens it.
    let owner: Option<u32> = match wrapped::instance::acquire(&db_path) {
        Ok(g) => {
            guard = Some(g);
            None
        }
        Err(wrapped::instance::Busy::Running(pid)) => Some(pid),
        Err(wrapped::instance::Busy::Unreadable) => None,
    };

    // A launch knock is only believed when the copy that owns the window answers as one of ours.
    // A port held by another program, or by an older build that never answers, used to look like a
    // running copy: the new launch raised that window and exited without a word, which is how a
    // person ends up looking at an old version while a second tracker fights for the database.
    let wake = match TcpListener::bind(("127.0.0.1", wrapped::wake::PORT)) {
        Ok(l) => Some(l),
        Err(_) => {
            if owner.is_none() && wrapped::wake::knock() {
                return;
            }
            None
        }
    };
    let notice = owner.map(|pid| (pid, db_path.clone()));

    // Dashboard server. The browser extension finds this app by probing 127.0.0.1:8787-8800, so the
    // app takes the first free port in that range and the OS picks one only when all of them are
    // taken. The socket is handed to the server, so the window can only ever show our own server: a
    // bind that succeeds is ours, and one that fails moves on to the next port. A failure is kept
    // for the tray tooltip, because a Windows app has no console to print it to.
    let mut note = String::new();
    let notice_html = notice.as_ref().map(|(pid, dbp)| wrapped::dashboard::notice_page(*pid, dbp));
    if notice.is_none() {
        if let Err(e) = wrapped::db::open(&db_path) {
            note = format!("database: {}", e);
        }
    }
    let mut listener = None;
    for _ in 0..5 {
        match wrapped::dashboard::bind_extension_visible() {
            Ok(l) => {
                listener = Some(l);
                break;
            }
            Err(e) => {
                note = format!("local server: {}", e);
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    let port = listener.as_ref().and_then(|l| l.local_addr().ok()).map(|a| a.port());
    if let Some(l) = listener.take() {
        if let Some(html) = notice_html {
            // This copy does not own the database: it shows who does, and records nothing.
            std::thread::spawn(move || {
                if let Err(e) = wrapped::dashboard::serve_notice(l, html) {
                    eprintln!("{}", e);
                }
            });
        } else {
            let p = db_path.clone();
            std::thread::spawn(move || {
                if let Err(e) = wrapped::dashboard::serve_listener(l, &p) {
                    eprintln!("{}", e);
                }
            });
        }
    }

    // Tracker: window samples + Spotify songs, every 5 s, no console output. Only the copy that
    // owns the database runs one.
    if notice.is_none() {
        let p = db_path.clone();
        std::thread::spawn(move || {
            if let Err(e) = wrapped::tracker::run(&p, 5, true, true) {
                eprintln!("{}", e);
            }
        });
    }

    // Wait until the server accepts connections (max 5 s) before opening the window.
    if let Some(port) = port {
        let start = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    let tooltip_note = note.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(|window, event| {
            // Close button hides to the tray; use the tray menu "Quit" to stop tracking.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(move |app| {
            // No port means no server of ours: show no window rather than someone else's page.
            if let Some(port) = port {
                let url = format!("http://127.0.0.1:{}", port);
                WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse().unwrap()))
                    .title("Universal Wrapped")
                    .inner_size(1100.0, 760.0)
                    .visible(!minimized)
                    .build()?;
            }

            // The window chrome follows the sheet. The page reports which theme it is showing over
            // the local channel; the shell reads it here and asks Windows for the matching title
            // bar. This is the native title bar, not one we draw, so snap, drag, double-click to
            // maximise and the window menu stay exactly as Windows makes them.
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let mut last: Option<&'static str> = None;
                    loop {
                        let want = wrapped::dashboard::ui_theme();
                        if want != last {
                            last = want;
                            if let Some(w) = handle.get_webview_window("main") {
                                let theme = match want {
                                    Some("dark") => Some(tauri::Theme::Dark),
                                    Some("light") => Some(tauri::Theme::Light),
                                    _ => None,
                                };
                                let _ = w.set_theme(theme);
                            }
                        }
                        std::thread::sleep(Duration::from_millis(700));
                    }
                });
            }

            // Update check: once per launch, quiet. Finding an update does not install it. The tray
            // gets an item that names the version, and nothing replaces the program until that item
            // is clicked: an install restarts the app, so it is never something that just happens.
            // Anything that fails here (offline, no release yet) is ignored and the next launch
            // tries again.
            let update_i = MenuItem::with_id(app, "update", "No update found", false, None::<&str>)?;
            {
                let updater_handle = app.handle().clone();
                let update_item = update_i.clone();
                std::thread::spawn(move || {
                    let Ok(updater) = updater_handle.updater() else { return };
                    let Ok(Some(update)) = tauri::async_runtime::block_on(updater.check()) else { return };
                    wrapped::update::set_available(Some(update.version.clone()));
                    let _ = update_item.set_text(format!("Install update {}", update.version));
                    let _ = update_item.set_enabled(true);
                    // The click is the approval; without it this waits for the next launch.
                    while !wrapped::update::install_requested() {
                        std::thread::sleep(Duration::from_secs(2));
                    }
                    let _ = tauri::async_runtime::block_on(update.download_and_install(|_, _| {}, || {}));
                });
            }

            // Only a real second launch raises the window: the knock carries a marker, and every
            // other connection (a browser extension probing for the app, a port scanner) is closed
            // without touching the window.
            if let Some(wake) = wake {
                let handle = app.handle().clone();
                std::thread::spawn(move || wrapped::wake::serve(wake, move || show_main(&handle)));
            }

            let open_i = MenuItem::with_id(app, "open", "Open Universal Wrapped", true, None::<&str>)?;
            let auto_i = CheckMenuItem::with_id(app, "autostart", "Start with Windows", true, wrapped::autostart::is_enabled(), None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit (stops tracking)", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_i, &auto_i, &update_i, &quit_i])?;
            let auto_item = auto_i.clone();
            let mut tray = TrayIconBuilder::new();
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            let first_tip = if tooltip_note.is_empty() {
                "Universal Wrapped (starting)".to_string()
            } else {
                clip(format!("Universal Wrapped ({})", tooltip_note))
            };
            let tray_icon = tray
                .tooltip(&first_tip)
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "open" => show_main(app),
                    "autostart" => {
                        let want = !wrapped::autostart::is_enabled();
                        let _ = wrapped::autostart::set(want);
                        let _ = auto_item.set_checked(wrapped::autostart::is_enabled());
                    }
                    // The one deliberate action that installs an update: the item names the
                    // version, so clicking it is a decision, not a surprise.
                    "update" => wrapped::update::request_install(),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;
            // Keep the tooltip honest: the tracker state (idle, or the error if it cannot write),
            // or the reason the dashboard server did not start.
            std::thread::spawn(move || loop {
                let line = if tooltip_note.is_empty() {
                    wrapped::tracker::status_line()
                } else {
                    clip(format!("Universal Wrapped ({})", tooltip_note))
                };
                let _ = tray_icon.set_tooltip(Some(line));
                std::thread::sleep(Duration::from_secs(10));
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the desktop app");
    drop(guard);
}

/// Windows tooltips stop being readable after about 127 characters.
fn clip(s: String) -> String {
    s.chars().take(120).collect()
}
