//! `edifierd`: owns the BLE link to the speaker and serves clients on a Unix socket.
//!
//! Logs go to stderr (the journal under systemd). `RUST_LOG=edifierd=debug` shows every frame.

mod ble;
mod link;
mod server;
mod tray;

use anyhow::Result;
use edifier_core::Snapshot;
use edifier_core::ipc::socket_path;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{mpsc, watch};
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("edifierd {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("edifierd=info")))
        .with_target(false)
        .init();

    let path = socket_path();
    let listener = server::bind(&path).await?;
    let ours = socket_inode(&path);
    info!(socket = %path.display(), "listening");

    let (state, state_rx) = watch::channel(Snapshot::default());
    let (jobs_tx, jobs_rx) = mpsc::channel(64);
    let mut term = signal(SignalKind::terminate())?;

    tokio::select! {
        () = link::run(state, jobs_rx) => {}
        () = server::serve(listener, state_rx.clone(), jobs_tx.clone()) => {}
        () = tray::run(state_rx, jobs_tx) => {}
        _ = tokio::signal::ctrl_c() => info!("interrupted"),
        _ = term.recv() => info!("terminated"),
    }
    // A daemon started while this one shuts down may already own a new socket at this path:
    // only remove the file this process created.
    if ours.is_some() && socket_inode(&path) == ours {
        let _ = std::fs::remove_file(&path);
    }
    // Dropping the link task does not close BlueZ's connection, so release it explicitly
    // to let the phone app connect.
    disconnect_speaker().await;
    Ok(())
}

fn socket_inode(path: &std::path::Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata(path).ok().map(|m| m.ino())
}

async fn disconnect_speaker() {
    let Ok(session) = bluer::Session::new().await else { return };
    let Ok(adapter) = session.default_adapter().await else { return };
    let Ok(addresses) = adapter.device_addresses().await else { return };
    let advertised = edifier_core::proto::gatt::M90_ADVERTISED_SERVICE.parse().ok();
    for address in addresses {
        let Ok(device) = adapter.device(address) else { continue };
        let is_speaker =
            device.uuids().await.ok().flatten().is_some_and(|u| advertised.is_some_and(|a| u.contains(&a)));
        if is_speaker && device.is_connected().await.unwrap_or(false) {
            let _ = device.disconnect().await;
            info!(%address, "disconnected");
        }
    }
}
