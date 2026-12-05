//! Connection to `edifierd`, on a thread of its own so the UI never blocks on the socket.
//!
//! The thread reconnects forever: the GUI can start before the daemon, and survives a daemon
//! restart.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use edifier_core::Snapshot;
use edifier_core::ipc::{Client, Message, Request, Writer};

const RECONNECT_AFTER: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub enum Event {
    Snapshot(Snapshot),
    /// A change finished; `Some` carries the reason it failed.
    Done {
        error: Option<String>,
    },
    /// The daemon cannot be reached; the text says why.
    Offline(String),
    /// Another launch asked this window to come to the front.
    Raise,
}

/// Sends requests to the daemon. Cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct Bridge {
    writer: Arc<Mutex<Option<Writer>>>,
}

impl Bridge {
    /// Starts the connection thread. Events arrive on `events`.
    pub fn start(events: async_channel::Sender<Event>) -> Self {
        let bridge = Self::default();
        let writer = bridge.writer.clone();
        thread::Builder::new()
            .name("edifierd-client".into())
            .spawn(move || run(&writer, &events))
            .expect("spawning the client thread");
        bridge
    }

    /// Sends without waiting. Returns `false` when the daemon is not connected.
    pub fn send(&self, request: &Request) -> bool {
        let mut slot = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(writer) = slot.as_mut() else { return false };
        if writer.send(request).is_err() {
            *slot = None;
            return false;
        }
        true
    }
}

fn run(writer: &Mutex<Option<Writer>>, events: &async_channel::Sender<Event>) {
    let mut last_offline = None;
    loop {
        let error = match session(writer, events, &mut last_offline) {
            Ok(()) => return, // the UI is gone
            Err(e) => e.to_string(),
        };
        *writer.lock().unwrap_or_else(PoisonError::into_inner) = None;
        // Report once per distinct reason, not every second.
        if last_offline.as_ref() != Some(&error) {
            if events.send_blocking(Event::Offline(error.clone())).is_err() {
                return;
            }
            last_offline = Some(error);
        }
        thread::sleep(RECONNECT_AFTER);
    }
}

/// One daemon connection. `Ok` only when the UI dropped the receiver.
fn session(
    writer: &Mutex<Option<Writer>>,
    events: &async_channel::Sender<Event>,
    last_offline: &mut Option<String>,
) -> Result<(), edifier_core::ipc::ClientError> {
    let mut client = Client::connect()?;
    *last_offline = None;
    client.send(&Request::Subscribe)?;
    *writer.lock().unwrap_or_else(PoisonError::into_inner) = Some(client.writer()?);
    loop {
        let event = match client.recv()? {
            Message::Snapshot(s) => Event::Snapshot(s),
            Message::Done { error, .. } => Event::Done { error },
        };
        if events.send_blocking(event).is_err() {
            return Ok(());
        }
    }
}
