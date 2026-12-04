# Universal Wrapped - Stage 0

Records which app is in front, every 5 seconds, into a SQLite file.
Then shows your top apps today.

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

## Test
    cargo test

## Notes
- Time = until the next sample. A gap over 30 seconds (PC asleep, tracker off) is not counted.
- It does not detect idle time yet (if you walk away with a window open, it counts).
- It stores window titles too. Keep wrapped.db private.
