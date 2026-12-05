//! Single instance: a second launch (from the tray or the launcher) raises the running window
//! and exits, instead of opening a second window that would fight over the same state.

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::thread;

use crate::bridge::Event;

fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    dir.join("edifier-gui.sock")
}

/// Asks a running instance to show itself. `true` if one answered.
pub fn raise_existing() -> bool {
    UnixStream::connect(socket_path()).and_then(|mut s| s.write_all(b"raise\n")).is_ok()
}

/// Listens for later launches. Failing to listen only loses the single-instance behaviour.
pub fn listen(events: async_channel::Sender<Event>) {
    let path = socket_path();
    // Not reachable (checked by `raise_existing`), so any file there is stale.
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else { return };
    thread::Builder::new()
        .name("single-instance".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                if BufReader::new(stream).read_line(&mut line).is_ok()
                    && line.trim() == "raise"
                    && events.send_blocking(Event::Raise).is_err()
                {
                    return;
                }
            }
        })
        .ok();
}
