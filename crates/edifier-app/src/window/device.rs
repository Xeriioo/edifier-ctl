//! The "Appareil" tab: power, connection, advanced actions and the about line.

use edifier_core::proto::caps::Capabilities;
use edifier_core::proto::model::{MasterSide, PowerOnVolume};
use edifier_core::{AutoOff, Change};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, v_flex};
use gpui_kit::*;

use super::{SpeakerWindow, segmented};
use crate::widgets::{group, row, row_owned};

/// Timed power-off choices, in minutes.
const AUTO_OFF_CHOICES: [(Option<u16>, &str); 4] =
    [(None, "Désactivé"), (Some(30), "30 min"), (Some(60), "1 h"), (Some(120), "2 h")];

impl SpeakerWindow {
    pub(super) fn render_device(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_5()
            .children(self.render_power(cx))
            .children(self.render_connection(cx))
            .children(self.render_advanced(cx))
            .children(self.render_about(cx))
    }

    pub(super) fn render_power(&self, cx: &mut Context<Self>) -> Option<Div> {
        let s = &self.snapshot.speaker;
        let enabled = self.connected();
        let mut power = Vec::new();
        if self.has(Capabilities::power_saving) {
            power.push(self.switch_row(
                "power-save",
                "Économie d'énergie",
                "Veille automatique quand aucun son n'arrive",
                s.power_save,
                Change::PowerSave,
                cx,
            ));
        }
        if self.has(Capabilities::power_on_volume_memory) {
            let modes = [(PowerOnVolume::Range, "Limité"), (PowerOnVolume::Restore, "Dernier")];
            let control =
                segmented("power-on-volume", &modes, s.power_on_volume, enabled, cx, |m| Change::PowerOnVolume(*m));
            power.push(row("Volume à l'allumage", Some("Niveau sûr, ou dernier volume utilisé"), control, cx));
        }
        if self.has(Capabilities::timed_power_off) {
            let (current, description) = match s.auto_off {
                Some(AutoOff::Disabled) => (Some(None), "Éteint l'enceinte après un délai".to_owned()),
                Some(AutoOff::In(m)) => {
                    let exact = AUTO_OFF_CHOICES.iter().find(|(c, _)| *c == Some(m)).map(|(c, _)| *c);
                    (exact, format!("Extinction dans {m} min"))
                }
                None => (None, "Éteint l'enceinte après un délai".to_owned()),
            };
            let control = segmented("auto-off", &AUTO_OFF_CHOICES, current, enabled, cx, |m| Change::AutoOff(*m));
            power.push(row_owned("Arrêt programmé", description, control, cx));
        }
        (!power.is_empty()).then(|| group(Some("Alimentation"), power, cx))
    }

    pub(super) fn render_connection(&self, cx: &mut Context<Self>) -> Option<Div> {
        let s = &self.snapshot.speaker;
        let mut connection = Vec::new();
        if self.has(Capabilities::multipoint) {
            connection.push(self.switch_row(
                "multipoint",
                "Multipoint",
                "Deux sources Bluetooth connectées à la fois",
                s.multipoint,
                Change::Multipoint,
                cx,
            ));
        }
        if let Some(record) = &s.pairing {
            let names: Vec<_> = record.devices.iter().map(|d| d.name.clone()).collect();
            let summary = if names.is_empty() { "Aucun appareil mémorisé".to_owned() } else { names.join(", ") };
            connection.push(row_owned(
                "Appareils mémorisés",
                summary,
                div().text_sm().text_color(cx.theme().muted_foreground).child(format!(
                    "{} / {}",
                    record.devices.len(),
                    record.max_connections
                )),
                cx,
            ));
        }
        if s.prompt_tone.is_some() || self.has(|c| c.prompt_tone_switch() || c.prompt_tone_settings()) {
            connection.push(self.switch_row(
                "prompt-tone",
                "Bips",
                "Sons de connexion et de changement d'entrée",
                s.prompt_tone,
                Change::PromptTone,
                cx,
            ));
        }
        (!connection.is_empty()).then(|| group(Some("Connexion et sons"), connection, cx))
    }

    pub(super) fn render_advanced(&self, cx: &mut Context<Self>) -> Option<Div> {
        let s = &self.snapshot.speaker;
        let enabled = self.connected();
        let mut advanced = Vec::new();
        if self.has(Capabilities::channel_setting) {
            let master = s.channel;
            let control = ButtonGroup::new("channel")
                .outline()
                .small()
                .disabled(!enabled || master.is_none())
                .child(Button::new("master-left").label("Gauche").selected(master == Some(MasterSide::Left)))
                .child(Button::new("master-right").label("Droite").selected(master == Some(MasterSide::Right)))
                .on_click(cx.listener(move |_, selected: &Vec<usize>, window, cx| {
                    let side = if selected.first() == Some(&0) { MasterSide::Left } else { MasterSide::Right };
                    if Some(side) != master {
                        Self::confirm(
                            "Changer le côté de l'enceinte active ?",
                            "Les canaux gauche et droit s'inversent. À faire seulement si l'enceinte active \
                             (celle qui a les branchements) est placée de l'autre côté.",
                            "Changer",
                            Change::Channel(side),
                            window,
                            cx,
                        );
                    }
                }));
            advanced.push(row("Enceinte active", Some("Côté où est placée celle qui a les branchements"), control, cx));
        }
        if self.has(Capabilities::power_off) {
            let control = Button::new("power-off")
                .outline()
                .small()
                .icon(IconName::PowerOff)
                .label("Éteindre")
                .disabled(!enabled)
                .on_click(cx.listener(|_, _, window, cx| {
                    Self::confirm(
                        "Éteindre l'enceinte ?",
                        "Elle ne pourra être rallumée qu'à la télécommande ou au bouton.",
                        "Éteindre",
                        Change::PowerOff,
                        window,
                        cx,
                    );
                }));
            advanced.push(row("Extinction", Some("Coupe l'enceinte et sa connexion"), control, cx));
        }
        (!advanced.is_empty()).then(|| group(Some("Avancé"), advanced, cx))
    }

    fn switch_row(
        &self,
        id: &'static str,
        title: &'static str,
        description: &'static str,
        value: Option<bool>,
        make: fn(bool) -> Change,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control = Switch::new(id)
            .checked(value.unwrap_or(false))
            .disabled(!self.connected() || value.is_none())
            .on_change(cx.listener(move |this, on: &bool, window, cx| this.apply(make(*on), window, cx)));
        row(title, Some(description), control, cx)
    }

    pub(super) fn render_about(&self, cx: &App) -> Option<impl IntoElement> {
        let s = &self.snapshot.speaker;
        let mut parts = Vec::new();
        if let Some(f) = s.firmware {
            parts.push(format!("Firmware {f}"));
        }
        if let Some(a) = &self.snapshot.address {
            parts.push(a.clone());
        }
        (!parts.is_empty())
            .then(|| div().px_1().text_xs().text_color(cx.theme().muted_foreground).child(parts.join(" · ")))
    }
}
