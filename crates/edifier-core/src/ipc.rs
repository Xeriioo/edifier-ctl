//! JSON-lines protocol on the daemon's Unix socket, and a blocking client for the CLI and GUI.
//!
//! Each line is one [`Request`] (client → daemon) or one [`Message`] (daemon → client).
//! A client that sent [`Request::Subscribe`] receives a [`Message::Snapshot`] at once and after
//! every state change.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::i18n::tr;
use crate::trf;

use crate::change::Change;
use crate::state::Snapshot;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// One snapshot, then nothing.
    Get,
    /// A snapshot now and after every change, until the client disconnects.
    Subscribe,
    /// Applies a change; answered by [`Message::Done`] with the same id once the speaker
    /// confirmed it (or did not).
    Apply { id: u64, change: Change },
    /// Re-reads the whole state from the speaker.
    Refresh { id: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Snapshot(Snapshot),
    Done { id: u64, error: Option<String> },
}

/// `$XDG_RUNTIME_DIR/edifier.sock`, or a per-user path in `/tmp` without a runtime dir.
pub fn socket_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        return PathBuf::from(dir).join("edifier.sock");
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "default".into());
    PathBuf::from(format!("/tmp/edifier-{user}.sock"))
}

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("{}", trf!(
        "edifierd injoignable sur {} (service arrêté ? `systemctl --user start edifierd`)",
        "edifierd unreachable at {} (service stopped? `systemctl --user start edifierd`)",
        path.display()
    ))]
    Connect { path: PathBuf, source: io::Error },
    #[error("{}", tr("connexion à edifierd", "connection to edifierd"))]
    Io(#[from] io::Error),
    #[error("{}", tr("edifierd a fermé la connexion", "edifierd closed the connection"))]
    Closed,
    #[error("{}", tr("message illisible d'edifierd", "unreadable message from edifierd"))]
    Protocol(#[from] serde_json::Error),
    #[error("{0}")]
    Rejected(String),
}

/// Blocking client. One request at a time, which is all the CLI needs; the GUI runs it on a
/// thread of its own.
#[derive(Debug)]
pub struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
    next_id: u64,
    line: String,
}

impl Client {
    /// # Errors
    /// [`ClientError::Connect`] when the daemon is not listening.
    pub fn connect() -> Result<Self, ClientError> {
        let path = socket_path();
        let stream = UnixStream::connect(&path).map_err(|source| ClientError::Connect { path, source })?;
        let writer = stream.try_clone()?;
        Ok(Self { reader: BufReader::new(stream), writer, next_id: 1, line: String::new() })
    }

    /// A second handle on the socket, for writing from another thread while this one reads.
    ///
    /// # Errors
    /// Socket duplication failure.
    pub fn writer(&self) -> Result<Writer, ClientError> {
        Ok(Writer { stream: self.writer.try_clone()? })
    }

    /// # Errors
    /// Socket or encoding failure.
    pub fn send(&mut self, request: &Request) -> Result<(), ClientError> {
        write_line(&mut self.writer, request)
    }

    /// Next message, blocking. `Err(Closed)` when the daemon went away.
    ///
    /// # Errors
    /// Socket failure, closed socket, or an unreadable line.
    pub fn recv(&mut self) -> Result<Message, ClientError> {
        self.line.clear();
        if self.reader.read_line(&mut self.line)? == 0 {
            return Err(ClientError::Closed);
        }
        Ok(serde_json::from_str(&self.line)?)
    }

    /// # Errors
    /// See [`Self::recv`].
    pub fn get(&mut self) -> Result<Snapshot, ClientError> {
        self.send(&Request::Get)?;
        loop {
            if let Message::Snapshot(s) = self.recv()? {
                return Ok(s);
            }
        }
    }

    /// Applies a change and waits for the speaker's confirmation.
    ///
    /// # Errors
    /// [`ClientError::Rejected`] with the daemon's reason, or a transport error.
    pub fn apply(&mut self, change: Change) -> Result<(), ClientError> {
        let id = self.take_id();
        self.send(&Request::Apply { id, change })?;
        self.wait_done(id)
    }

    /// # Errors
    /// Same as [`Self::apply`].
    pub fn refresh(&mut self) -> Result<(), ClientError> {
        let id = self.take_id();
        self.send(&Request::Refresh { id })?;
        self.wait_done(id)
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn wait_done(&mut self, id: u64) -> Result<(), ClientError> {
        loop {
            if let Message::Done { id: done, error } = self.recv()?
                && done == id
            {
                return error.map_or(Ok(()), |e| Err(ClientError::Rejected(e)));
            }
        }
    }
}

/// Write half of a [`Client`].
#[derive(Debug)]
pub struct Writer {
    stream: UnixStream,
}

impl Writer {
    /// # Errors
    /// Socket or encoding failure.
    pub fn send(&mut self, request: &Request) -> Result<(), ClientError> {
        write_line(&mut self.stream, request)
    }
}

fn write_line(out: &mut impl Write, value: &impl Serialize) -> Result<(), ClientError> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    out.write_all(&line)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_one_json_line() {
        let req = Request::Apply { id: 7, change: Change::VolumeBy(-2) };
        let json = serde_json::to_string(&req).unwrap();
        assert_eq!(json, r#"{"type":"apply","id":7,"change":{"kind":"volume_by","value":-2}}"#);
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), req);
    }

    #[test]
    fn client_talks_to_a_fake_daemon() {
        let (a, b) = UnixStream::pair().unwrap();
        let daemon = std::thread::spawn(move || {
            let mut reader = BufReader::new(b.try_clone().unwrap());
            let mut out = b;
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let Request::Apply { id, .. } = serde_json::from_str(&line).unwrap() else { panic!("{line}") };
            write_line(&mut out, &Message::Snapshot(Snapshot::default())).unwrap();
            write_line(&mut out, &Message::Done { id, error: Some("speaker not connected".into()) }).unwrap();
        });
        let writer = a.try_clone().unwrap();
        let mut client = Client { reader: BufReader::new(a), writer, next_id: 1, line: String::new() };
        let err = client.apply(Change::PowerSave(true)).unwrap_err();
        assert_eq!(err.to_string(), "speaker not connected"); // daemon text passes through verbatim
        daemon.join().unwrap();
    }
}
