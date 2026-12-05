//! The window. Reading order follows frequency of use:
//! 1. identity and link state (header);
//! 2. volume, the primary task, with the source right under it;
//! 3. two tabs: tr("Son", "Sound") (preset, EQ, Sub Out) and tr("Appareil", "Device") (power, connection, advanced).
//!
//! Every control mirrors the daemon's snapshot. A change is sent to the daemon and the control
//! settles on what the speaker reports back; sliders keep the user's position while dragged.

use std::time::{Duration, Instant};

use edifier_core::i18n::tr;
use edifier_core::ipc::Request;
use edifier_core::proto::caps::Capabilities;
use edifier_core::proto::model::{EqGain, Volume};
use edifier_core::{Change, Link, Snapshot};
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariant};
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Root, Selectable as _, Sizable as _, Theme, WindowExt as _, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::bridge::{Bridge, Event};
use crate::eq_curve::{BANDS, CurveMotion};
use crate::widgets::{enter, round, saturate_i8};

mod controls;
mod device;
mod header;
mod sound;

/// A slider the user touched keeps its position for this long, so the replies to values sent
/// while dragging do not pull the thumb back.
const TOUCH_GRACE: Duration = Duration::from_millis(900);

enum Daemon {
    Starting,
    Online,
    Offline(SharedString),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Sound,
    Device,
}

#[derive(Clone, Copy)]
enum Tone {
    Neutral,
    Success,
    Warning,
    Danger,
}

pub struct SpeakerWindow {
    bridge: Bridge,
    daemon: Daemon,
    snapshot: Snapshot,
    page: Page,
    volume: Entity<SliderState>,
    volume_touched: Option<Instant>,
    last_volume_sent: Option<u8>,
    eq: Vec<Entity<SliderState>>,
    eq_touched: Option<Instant>,
    curve: CurveMotion,
    next_id: u64,
    _subscriptions: Vec<Subscription>,
    _events: Task<()>,
}

impl SpeakerWindow {
    pub fn new(
        bridge: Bridge,
        events: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let volume = cx.new(|_| SliderState::new().min(0.).max(f32::from(Volume::MAX)).step(1.));
        let mut subscriptions = vec![cx.subscribe_in(&volume, window, |this, _, event: &SliderEvent, window, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            this.volume_touched = Some(Instant::now());
            let level = Volume::saturating(round(value.start()));
            if this.last_volume_sent != Some(level.get()) {
                this.last_volume_sent = Some(level.get());
                this.apply(Change::Volume(level), window, cx);
            }
        })];

        let eq: Vec<_> = (0..BANDS)
            .map(|_| {
                cx.new(|_| {
                    SliderState::new()
                        .min(f32::from(EqGain::MIN_HALF_DB) / 2.)
                        .max(f32::from(EqGain::MAX_HALF_DB) / 2.)
                        .step(0.5)
                })
            })
            .collect();
        for (band, slider) in eq.iter().enumerate() {
            subscriptions.push(cx.subscribe_in(slider, window, move |this, _, event: &SliderEvent, window, cx| {
                this.eq_touched = Some(Instant::now());
                if let SliderEvent::Release(value) = event
                    && let Some(gain) = EqGain::from_half_db(saturate_i8(round(value.start() * 2.)))
                {
                    this.apply(Change::EqBand { band, gain }, window, cx);
                }
                cx.notify();
            }));
        }

        // On Wayland the colour scheme arrives from the XDG portal shortly after the window
        // opens, so a one-off read at startup can still see the default light theme. Follow it
        // instead: this also tracks live theme switches.
        subscriptions.push(cx.observe_window_appearance(window, |_, window, cx| {
            Theme::sync_system_appearance(Some(window), cx);
        }));

        let events = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update_in(cx, |this, window, cx| this.on_event(event, window, cx)).is_err() {
                    break;
                }
            }
        });

        Self {
            bridge,
            daemon: Daemon::Starting,
            snapshot: Snapshot::default(),
            page: Page::Sound,
            volume,
            volume_touched: None,
            last_volume_sent: None,
            eq,
            eq_touched: None,
            curve: CurveMotion::default(),
            next_id: 1,
            _subscriptions: subscriptions,
            _events: events,
        }
    }

    fn on_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Snapshot(snapshot) => {
                self.daemon = Daemon::Online;
                self.sync_sliders(&snapshot, window, cx);
                self.snapshot = snapshot;
            }
            Event::Done { error: Some(error) } => {
                window.push_notification(
                    Notification::error(error).title(tr("Réglage non appliqué", "Setting not applied")),
                    cx,
                );
            }
            Event::Done { error: None } => {}
            Event::Offline(reason) => {
                self.daemon = Daemon::Offline(reason.into());
                self.snapshot.link = Link::Searching;
            }
            Event::Raise => window.activate_window(),
        }
        cx.notify();
    }

    fn sync_sliders(&mut self, snapshot: &Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        let recently = |t: Option<Instant>| t.is_some_and(|t| t.elapsed() < TOUCH_GRACE);
        if let Some(volume) = snapshot.speaker.volume
            && !recently(self.volume_touched)
        {
            self.last_volume_sent = Some(volume.get());
            self.volume.update(cx, |s, cx| s.set_value(f32::from(volume.get()), window, cx));
        }
        if let Some(eq) = &snapshot.speaker.custom_eq
            && !recently(self.eq_touched)
        {
            for (slider, gain) in self.eq.iter().zip(eq.gains) {
                slider.update(cx, |s, cx| s.set_value(gain.db(), window, cx));
            }
        }
    }

    fn apply(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_id;
        self.next_id += 1;
        if !self.bridge.send(&Request::Apply { id, change }) {
            window.push_notification(
                Notification::error(tr(
                    "Le service edifierd ne répond pas.",
                    "The edifierd service is not responding.",
                )),
                cx,
            );
        }
    }

    /// Opens a confirmation, then applies `change` if the user accepts.
    fn confirm(
        title: &'static str,
        body: &'static str,
        action: &'static str,
        change: Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            let change = change.clone();
            dialog
                .title(title)
                .description(body)
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(action)
                        .ok_variant(ButtonVariant::Danger)
                        .cancel_text(tr("Annuler", "Cancel"))
                        .show_cancel(true),
                )
                .on_ok(move |_, window, cx| {
                    let change = change.clone();
                    this.update(cx, |this, cx| this.apply(change, window, cx)).is_ok()
                })
        });
    }

    fn connected(&self) -> bool {
        matches!(self.daemon, Daemon::Online) && self.snapshot.link.is_connected()
    }

    /// Whether the speaker supports a feature. Unknown capabilities count as supported.
    fn has(&self, feature: impl Fn(&Capabilities) -> bool) -> bool {
        self.snapshot.speaker.capabilities.as_ref().is_none_or(feature)
    }

    fn status(&self) -> (&'static str, Tone, bool) {
        match (&self.daemon, self.snapshot.link) {
            (Daemon::Starting, _) => (tr("Démarrage", "Starting"), Tone::Neutral, true),
            (Daemon::Offline(_), _) => (tr("Service arrêté", "Service stopped"), Tone::Danger, false),
            (Daemon::Online, Link::Connected) => (tr("Connectée", "Connected"), Tone::Success, false),
            (Daemon::Online, Link::Connecting) => (tr("Connexion", "Connecting"), Tone::Warning, true),
            (Daemon::Online, Link::Searching) => (tr("Recherche", "Searching"), Tone::Warning, true),
            (Daemon::Online, Link::AdapterOff) => (tr("Bluetooth coupé", "Bluetooth off"), Tone::Danger, false),
            (Daemon::Online, Link::NoAdapter) => (tr("Sans Bluetooth", "No Bluetooth"), Tone::Danger, false),
        }
    }

    fn animate(cx: &App) -> bool {
        !cx.reduce_motion()
    }
}

impl Render for SpeakerWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (bg, fg) = (cx.theme().background, cx.theme().foreground);
        let page = self.page;
        let body = match page {
            Page::Sound => self.render_sound(window, cx).into_any_element(),
            Page::Device => self.render_device(cx).into_any_element(),
        };
        let page_id = match page {
            Page::Sound => "page-sound",
            Page::Device => "page-device",
        };
        let tabs = TabBar::new("pages")
            .underline()
            .selected_index(usize::from(page == Page::Device))
            .child(Tab::new().label(tr("Son", "Sound")))
            .child(Tab::new().label(tr("Appareil", "Device")))
            .on_click(cx.listener(|this, index: &usize, _, cx| {
                this.page = if *index == 1 { Page::Device } else { Page::Sound };
                cx.notify();
            }));

        v_flex()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .child(self.render_header(cx))
            .child(
                div().id("content").flex_1().min_h_0().overflow_y_scroll().child(
                    v_flex().pb_5().children(self.render_notice(cx)).child(
                        v_flex()
                            .gap_5()
                            .px_5()
                            .pt_5()
                            .when(!self.connected(), |el| el.opacity(0.5))
                            .child(self.render_volume(cx))
                            .child(self.render_source(cx))
                            .child(tabs)
                            .child(enter(body, page_id.into(), cx)),
                    ),
                ),
            )
            .children(Root::render_dialog_layer(window, cx))
            .children(Root::render_notification_layer(window, cx))
    }
}

/// A small segmented choice bound to one setting.
fn segmented<T: Copy + PartialEq + 'static>(
    id: &'static str,
    choices: &[(T, &'static str)],
    current: Option<T>,
    enabled: bool,
    cx: &mut Context<SpeakerWindow>,
    make: impl Fn(&T) -> Change + 'static,
) -> ButtonGroup {
    let values: Vec<T> = choices.iter().map(|(v, _)| *v).collect();
    ButtonGroup::new(id)
        .outline()
        .small()
        .disabled(!enabled || current.is_none())
        .children(choices.iter().map(|(v, text)| {
            Button::new(SharedString::from(format!("{id}-{text}"))).label(*text).selected(current == Some(*v))
        }))
        .on_click(cx.listener(move |this, selected: &Vec<usize>, window, cx| {
            if let Some(v) = selected.first().and_then(|i| values.get(*i)) {
                this.apply(make(v), window, cx);
            }
        }))
}
