//! Header (identity and link state) and the notice explaining why controls are disabled.

use std::time::Duration;

use edifier_core::i18n::tr;
use edifier_core::proto::model::{Decoding, Preset};
use edifier_core::trf;
use edifier_core::{Link, text};
use gpui_kit::assets::IconName;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::{ActiveTheme as _, Icon, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;

use super::{Daemon, SpeakerWindow, Tone};
use crate::widgets::enter;

const PULSE: Duration = Duration::from_millis(1400);

impl SpeakerWindow {
    pub(super) fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (status, tone, busy) = self.status();
        let dot_color = match tone {
            Tone::Success => theme.success,
            Tone::Warning => theme.warning,
            Tone::Danger => theme.danger,
            Tone::Neutral => theme.muted_foreground,
        };
        let s = &self.snapshot.speaker;
        let name: SharedString =
            s.name.clone().unwrap_or_else(|| tr("Enceinte Edifier", "Edifier speaker").into()).into();
        let detail: SharedString = if self.connected() {
            let mut parts = vec![s.input.map_or("?", text::input), s.preset.map_or("?", Preset::label)];
            if s.decoding.is_some_and(Decoding::is_hi_res) {
                parts.push("Hi-Res");
            }
            parts.join(" · ").into()
        } else {
            tr("Hors ligne", "Offline").into()
        };

        let dot = div().size_2().rounded_full().bg(dot_color);
        let dot = if busy && Self::animate(cx) {
            dot.with_animation(
                "status-pulse",
                Animation::new(PULSE).repeat().with_easing(pulsating_between(0.25, 1.)),
                Styled::opacity,
            )
            .into_any_element()
        } else {
            dot.into_any_element()
        };

        h_flex()
            .px_5()
            .py_4()
            .gap_3()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size_10()
                    .rounded(theme.radius_lg)
                    .bg(theme.secondary)
                    .text_color(theme.secondary_foreground)
                    .child(Icon::new(IconName::Speaker).size_5()),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_base().font_semibold().truncate().child(name))
                    .child(div().text_xs().text_color(theme.muted_foreground).truncate().child(detail)),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1p5()
                    .px_2p5()
                    .py_1()
                    .rounded_full()
                    .border_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(dot)
                    .child(status),
            )
    }

    /// Explains why the controls are disabled, and what to do about it.
    pub(super) fn render_notice(&self, cx: &App) -> Option<AnyElement> {
        let (key, title, body): (&str, &str, String) = match (&self.daemon, self.snapshot.link) {
            (Daemon::Offline(reason), _) => (
                "offline",
                tr("Le service edifierd ne répond pas", "The edifierd service is not responding"),
                trf!(
                    "Démarrez-le avec « systemctl --user start edifierd ». ({reason})",
                    "Start it with `systemctl --user start edifierd`. ({reason})"
                ),
            ),
            (Daemon::Online, Link::Searching) => (
                "searching",
                tr("Enceinte introuvable", "Speaker not found"),
                tr(
                    "En veille, son Bluetooth est coupé. Réveillez-la à la télécommande : la connexion se fera seule.",
                    "In standby its Bluetooth is off. Wake it with the remote: it will reconnect by itself.",
                )
                .into(),
            ),
            (Daemon::Online, Link::AdapterOff) => (
                "adapter-off",
                tr("Bluetooth du PC désactivé", "Bluetooth is off on this PC"),
                tr(
                    "Activez-le, par exemple avec « rfkill unblock bluetooth ».",
                    "Turn it on, e.g. with `rfkill unblock bluetooth`.",
                )
                .into(),
            ),
            (Daemon::Online, Link::NoAdapter) => (
                "no-adapter",
                tr("Aucun adaptateur Bluetooth", "No Bluetooth adapter"),
                tr("BlueZ ne voit aucun adaptateur sur ce PC.", "BlueZ sees no adapter on this PC.").into(),
            ),
            _ => return None,
        };
        let alert = div().px_5().pt_4().child(Alert::warning(key, body).title(title));
        Some(enter(alert, SharedString::from(format!("notice-{key}")), cx))
    }
}
