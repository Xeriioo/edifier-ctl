//! Notification-area icon (StatusNotifierItem), shown by any SNI host: Noctalia, Waybar, KDE…
//!
//! It lives in the daemon so it is there for the whole session, even with the window closed.
//! Left click opens the window, the wheel changes the volume, the menu covers the quick actions.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use edifier_core::i18n::tr;
use edifier_core::proto::model::{Input, Preset};
use edifier_core::{Change, Link, Snapshot, text, trf};
use ksni::menu::{RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Category, MenuItem, Orientation, ToolTip, Tray, TrayMethods as _};
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{info, warn};

use crate::link::Job;

pub struct SpeakerTray {
    snapshot: Snapshot,
    jobs: mpsc::Sender<Job>,
}

impl SpeakerTray {
    fn submit(&self, change: Change) {
        // The menu cannot wait; a failure is logged by the link and the next snapshot shows the
        // real state anyway.
        let (done, _) = oneshot::channel();
        if self.jobs.try_send(Job { change: Some(change), done }).is_err() {
            warn!("tray: job queue full or closed");
        }
    }

    fn connected(&self) -> bool {
        self.snapshot.link.is_connected()
    }

    fn summary(&self) -> String {
        let s = &self.snapshot.speaker;
        match self.snapshot.link {
            Link::Connected => {
                let volume = s.volume.map_or("?".into(), |v| v.get().to_string());
                let input = s.input.map_or("?", text::input);
                let preset = s.preset.map_or("?", Preset::label);
                format!("Volume {volume} · {input} · {preset}")
            }
            other => text::link(other).into(),
        }
    }
}

/// The GUI next to this binary, so a development build opens the matching window.
fn gui_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("edifier")))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("edifier"))
}

fn open_window() {
    // The GUI is single-instance: a second launch raises the existing window and exits.
    match Command::new(gui_path()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(mut child) => {
            // Reap it in the background so it does not linger as a zombie.
            std::thread::spawn(move || child.wait());
        }
        Err(e) => warn!("tray: cannot start the window: {e}"),
    }
}

impl Tray for SpeakerTray {
    fn id(&self) -> String {
        "edifier".into()
    }

    /// Kept constant: hosts such as Noctalia pin tray items by title.
    fn title(&self) -> String {
        "Edifier".into()
    }

    fn category(&self) -> Category {
        Category::Hardware
    }

    fn icon_name(&self) -> String {
        "audio-speakers".into()
    }

    fn tool_tip(&self) -> ToolTip {
        let name =
            self.snapshot.speaker.name.clone().unwrap_or_else(|| tr("Enceinte Edifier", "Edifier speaker").into());
        ToolTip { title: name, description: self.summary(), ..ToolTip::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        open_window();
    }

    fn scroll(&mut self, delta: i32, orientation: Orientation) {
        if orientation == Orientation::Vertical && delta != 0 && self.connected() {
            // Hosts report wheel notches as ±1 or as ±120; either way one notch is one step.
            // Positive delta is "wheel down" in the SNI spec.
            self.submit(Change::VolumeBy(if delta > 0 { -1 } else { 1 }));
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> =
            vec![StandardItem { label: self.summary(), enabled: false, ..StandardItem::default() }.into()];
        let s = &self.snapshot.speaker;
        if self.connected() {
            items.push(MenuItem::Separator);
            items.push(
                SubMenu {
                    label: trf!("Entrée : {}", "Input: {}", s.input.map_or("?", text::input)),
                    submenu: vec![
                        RadioGroup {
                            selected: s
                                .input
                                .and_then(|i| Input::ALL.iter().position(|x| *x == i))
                                .unwrap_or(usize::MAX),
                            select: Box::new(|tray: &mut Self, i| {
                                if let Some(input) = Input::ALL.get(i) {
                                    tray.submit(Change::Input(*input));
                                }
                            }),
                            options: Input::ALL
                                .iter()
                                .map(|i| RadioItem { label: text::input(*i).into(), ..RadioItem::default() })
                                .collect(),
                        }
                        .into(),
                    ],
                    ..SubMenu::default()
                }
                .into(),
            );
            items.push(
                SubMenu {
                    label: trf!("Préréglage : {}", "Preset: {}", s.preset.map_or("?", Preset::label)),
                    submenu: vec![
                        RadioGroup {
                            selected: s
                                .preset
                                .and_then(|p| Preset::ALL.iter().position(|x| *x == p))
                                .unwrap_or(usize::MAX),
                            select: Box::new(|tray: &mut Self, i| {
                                if let Some(preset) = Preset::ALL.get(i) {
                                    tray.submit(Change::Preset(*preset));
                                }
                            }),
                            options: Preset::ALL
                                .iter()
                                .map(|p| RadioItem { label: p.label().into(), ..RadioItem::default() })
                                .collect(),
                        }
                        .into(),
                    ],
                    ..SubMenu::default()
                }
                .into(),
            );
        }
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: tr("Ouvrir Edifier", "Open Edifier").into(),
                icon_name: "audio-speakers".into(),
                activate: Box::new(|_: &mut Self| open_window()),
                ..StandardItem::default()
            }
            .into(),
        );
        items
    }
}

/// Publishes the tray and keeps it in step with the state. Returns quietly when there is no
/// session bus or no tray host: the daemon works the same without its icon.
pub async fn run(mut state: watch::Receiver<Snapshot>, jobs: mpsc::Sender<Job>) {
    let snapshot = state.borrow_and_update().clone();
    let handle = match (SpeakerTray { snapshot, jobs }).spawn().await {
        Ok(h) => h,
        Err(e) => {
            warn!("tray disabled: {e}");
            return std::future::pending().await;
        }
    };
    info!("tray icon published");
    while state.changed().await.is_ok() {
        let snapshot = state.borrow_and_update().clone();
        if handle.update(|tray| tray.snapshot = snapshot).await.is_none() {
            break;
        }
    }
    std::future::pending::<()>().await;
}
