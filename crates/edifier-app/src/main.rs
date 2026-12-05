//! `edifier`: desktop window for the speaker. A client of `edifierd`, which owns the BLE link and
//! the notification-area icon.

// GPUI is designed to be glob-imported (`use gpui_kit::*` is its prelude).
#![allow(clippy::wildcard_imports)]

mod bridge;
mod eq_curve;
mod instance;
mod widgets;
mod window;

use gpui_kit::component::{Root, Theme};
use gpui_kit::*;

use crate::bridge::Bridge;
use crate::window::SpeakerWindow;

fn main() {
    if instance::raise_existing() {
        return;
    }
    let (events_tx, events) = async_channel::unbounded();
    instance::listen(events_tx.clone());
    let bridge = Bridge::start(events_tx);

    application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(480.), px(820.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(440.), px(520.))),
            titlebar: Some(TitlebarOptions { title: Some("Edifier".into()), ..TitlebarOptions::default() }),
            app_id: Some("edifier".into()),
            ..WindowOptions::default()
        };
        cx.spawn(async move |cx| {
            cx.open_window(options, |window, cx| {
                Theme::sync_system_appearance(Some(window), cx);
                let view = cx.new(|cx| SpeakerWindow::new(bridge, events, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .expect("opening the window");
        })
        .detach();
    });
}
