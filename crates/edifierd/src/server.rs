//! Unix-socket server: one task per client, JSON lines both ways (see `edifier_core::ipc`).

use std::path::Path;

use anyhow::{Context as _, Result, bail};
use edifier_core::Snapshot;
use edifier_core::i18n::tr;
use edifier_core::ipc::{Message, Request};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{debug, warn};

use crate::link::Job;

/// Binds the socket, replacing a stale file left by a crashed daemon but never a live one.
pub async fn bind(path: &Path) -> Result<UnixListener> {
    if path.exists() {
        if UnixStream::connect(path).await.is_ok() {
            bail!("another edifierd is already listening on {}", path.display());
        }
        std::fs::remove_file(path).with_context(|| format!("removing stale {}", path.display()))?;
    }
    UnixListener::bind(path).with_context(|| format!("binding {}", path.display()))
}

pub async fn serve(listener: UnixListener, state: watch::Receiver<Snapshot>, jobs: mpsc::Sender<Job>) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(client(stream, state.clone(), jobs.clone()));
            }
            Err(e) => warn!("accept: {e}"),
        }
    }
}

async fn client(stream: UnixStream, state: watch::Receiver<Snapshot>, jobs: mpsc::Sender<Job>) {
    let (read, mut write) = stream.into_split();
    let (out, mut outbox) = mpsc::channel::<Message>(64);
    let writer = tokio::spawn(async move {
        while let Some(message) = outbox.recv().await {
            let Ok(mut line) = serde_json::to_vec(&message) else { continue };
            line.push(b'\n');
            if write.write_all(&line).await.is_err() {
                break;
            }
        }
    });

    let mut lines = BufReader::new(read).lines();
    let mut subscription = None;
    while let Ok(Some(line)) = lines.next_line().await {
        let request: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                warn!("bad request {line:?}: {e}");
                break;
            }
        };
        debug!(?request);
        match request {
            Request::Get => {
                let snapshot = state.borrow().clone();
                if out.send(Message::Snapshot(snapshot)).await.is_err() {
                    break;
                }
            }
            Request::Subscribe => {
                if subscription.is_none() {
                    subscription = Some(tokio::spawn(forward(state.clone(), out.clone())));
                }
            }
            Request::Apply { id, change } => submit(id, Some(change), &jobs, &out).await,
            Request::Refresh { id } => submit(id, None, &jobs, &out).await,
        }
    }
    if let Some(task) = subscription {
        task.abort();
    }
    drop(out);
    let _ = writer.await;
}

/// Sends the current snapshot, then one per change.
async fn forward(mut state: watch::Receiver<Snapshot>, out: mpsc::Sender<Message>) {
    loop {
        let snapshot = state.borrow_and_update().clone();
        if out.send(Message::Snapshot(snapshot)).await.is_err() || state.changed().await.is_err() {
            return;
        }
    }
}

/// Queues a job and answers `Done` when it finishes, without blocking this client's reads.
async fn submit(id: u64, change: Option<edifier_core::Change>, jobs: &mpsc::Sender<Job>, out: &mpsc::Sender<Message>) {
    let (done, result) = oneshot::channel();
    if jobs.send(Job { change, done }).await.is_err() {
        let _ = out
            .send(Message::Done { id, error: Some(tr("edifierd s'arrête", "edifierd is shutting down").into()) })
            .await;
        return;
    }
    let out = out.clone();
    tokio::spawn(async move {
        let error = match result.await {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e),
            Err(_) => Some(tr("tâche abandonnée", "task dropped").into()),
        };
        let _ = out.send(Message::Done { id, error }).await;
    });
}
