//! One copy at a time: a second launch knocks on a local port so the copy already running can show
//! its window, and then exits.
//!
//! The knock carries a marker and only that marker raises the window. Any other connection, such as
//! a browser extension probing nearby ports to find the app, is closed without touching the window:
//! an app that lives in the tray must never pull itself in front of whatever the person is doing.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use crate::dashboard::EXT_PORT_FIRST;

/// Where a second launch knocks. Kept just below the range the browser extension probes
/// (`EXT_PORT_FIRST..=EXT_PORT_LAST`), so a probe never lands on this socket.
pub const PORT: u16 = EXT_PORT_FIRST - 1;

/// What a second launch sends. Anything else is not a launch.
pub const KNOCK: &[u8] = b"UW-WAKE\n";

/// What a copy that heard a launch knock answers. A knock is only believed when this comes back:
/// a port held by another program, or by an older build that never learned to answer, must not be
/// mistaken for the copy that is already recording, because the new launch would then hand the
/// window to it and exit without saying anything.
pub const OK: &[u8] = b"UW-OK\n";

/// True when what a client sent is a launch knock, and not some other connection.
pub fn is_knock(bytes: &[u8]) -> bool {
    bytes.starts_with(KNOCK)
}

/// Knocks on a copy that is already running. True only when a copy answered as one.
pub fn knock() -> bool {
    knock_at(PORT)
}

/// The same knock on a given port, so it can be tested without taking the real one.
pub fn knock_at(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    match TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
        Ok(mut s) => {
            let _ = s.set_read_timeout(Some(Duration::from_millis(400)));
            if s.write_all(KNOCK).is_err() || s.flush().is_err() {
                return false;
            }
            let mut buf = [0u8; 16];
            match s.read(&mut buf) {
                Ok(n) => buf[..n].starts_with(OK),
                Err(_) => false,
            }
        }
        Err(_) => false,
    }
}

/// Answers knocks forever, calling `on_knock` only for a real launch. Every other connection is
/// read for a moment and dropped, so a probe can never bring the window forward.
pub fn serve<F: Fn() + Send + 'static>(listener: TcpListener, on_knock: F) {
    for stream in listener.incoming().flatten() {
        let mut c = stream;
        let _ = c.set_read_timeout(Some(Duration::from_millis(500)));
        let mut buf = [0u8; 16];
        let n = c.read(&mut buf).unwrap_or(0);
        if is_knock(&buf[..n]) {
            // Answer first, then raise the window: the knock is only believed when this comes back.
            let _ = c.write_all(OK);
            let _ = c.flush();
            on_knock();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// The wake port must sit outside the range the extension probes, or a probe looks like a
    /// second launch and the window jumps in front of the browser.
    #[test]
    fn the_knock_port_is_outside_the_extension_probe_range() {
        assert!(
            !(crate::dashboard::EXT_PORT_FIRST..=crate::dashboard::EXT_PORT_LAST).contains(&PORT),
            "wake port {} is inside the range the extension probes",
            PORT
        );
    }

    fn spawn_server() -> (u16, Arc<AtomicUsize>) {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        std::thread::spawn(move || serve(l, move || {
            h.fetch_add(1, Ordering::SeqCst);
        }));
        (port, hits)
    }

    fn settle() {
        std::thread::sleep(Duration::from_millis(250));
    }

    #[test]
    fn a_port_probe_does_not_raise_the_window() {
        let (port, hits) = spawn_server();
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(b"GET /api/info HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let _ = c.flush();
        settle();
        assert_eq!(hits.load(Ordering::SeqCst), 0, "a probe was treated as a second launch");
    }

    /// A port that accepts and says nothing is not our copy. Believing it is what made a launch
    /// hand the window to something else and disappear.
    #[test]
    fn a_port_that_does_not_answer_as_us_is_not_a_running_copy() {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                std::thread::sleep(Duration::from_millis(600));
                drop(s);
            }
        });
        assert!(!knock_at(port), "a silent listener must not be taken for a running copy");
        assert!(!knock_at(port + 1), "nothing listening must not be taken for one either");
    }

    #[test]
    fn a_launch_knock_raises_the_window_once() {
        let (port, hits) = spawn_server();
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(KNOCK).unwrap();
        let _ = c.flush();
        settle();
        assert_eq!(hits.load(Ordering::SeqCst), 1, "the knock did not raise the window");
    }
}
