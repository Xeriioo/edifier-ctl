//! The tr("Appareil", "Device") tab: power, connection, advanced actions and the about line.

use edifier_core::i18n::tr;
use edifier_core::proto::caps::Capabilities;
use edifier_core::proto::model::{MasterSide, PowerOnVolume};
use edifier_core::trf;
use edifier_core::{AutoOff, Change};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, v_flex};
use gpui_kit::*;

use super::{SpeakerWindow, segmented};
use crate::widgets::{group, row, row_owned};

/// Timed power-off choices, in minutes.
fn auto_off_choices() -> [(Option<u16>, &'static str); 4] {
    [(None, tr("Désactivé", "Off")), (Some(30), "30 min"), (Some(60), "1 h"), (Some(120), "2 h")]
}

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
                tr("Économie d'énergie", "Power saving"),
                tr("Veille automatique quand aucun son n'arrive", "Standby when no sound comes in"),
                s.power_save,
                Change::PowerSave,
                cx,
            ));
        }
        if self.has(Capabilities::power_on_volume_memory) {
            let modes =
                [(PowerOnVolume::Range, tr("Limité", "Capped")), (PowerOnVolume::Restore, tr("Dernier", "Last"))];
            let control =
                segmented("power-on-volume", &modes, s.power_on_volume, enabled, cx, |m| Change::PowerOnVolume(*m));
            power.push(row(
                tr("Volume à l'allumage", "Power-on volume"),
                Some(tr("Niveau sûr, ou dernier volume utilisé", "A safe level, or the last volume used")),
                control,
                cx,
            ));
        }
        if self.has(Capabilities::timed_power_off) {
            let (current, description) = match s.auto_off {
                Some(AutoOff::Disabled) => (
                    Some(None),
                    tr("Éteint l'enceinte après un délai", "Powers the speaker off after a delay").to_owned(),
                ),
                Some(AutoOff::In(m)) => {
                    let exact = auto_off_choices().iter().find(|(c, _)| *c == Some(m)).map(|(c, _)| *c);
                    (exact, trf!("Extinction dans {m} min", "Powering off in {m} min"))
                }
                None => {
                    (None, tr("Éteint l'enceinte après un délai", "Powers the speaker off after a delay").to_owned())
                }
            };
            let control = segmented("auto-off", &auto_off_choices(), current, enabled, cx, |m| Change::AutoOff(*m));
            power.push(row_owned(tr("Arrêt programmé", "Timed power-off"), description, control, cx));
        }
        (!power.is_empty()).then(|| group(Some(tr("Alimentation", "Power")), power, cx))
    }

    pub(super) fn render_connection(&self, cx: &mut Context<Self>) -> Option<Div> {
        let s = &self.snapshot.speaker;
        let mut connection = Vec::new();
        if self.has(Capabilities::multipoint) {
            connection.push(self.switch_row(
                "multipoint",
                tr("Multipoint", "Multipoint"),
                tr("Deux sources Bluetooth connectées à la fois", "Two Bluetooth sources connected at once"),
                s.multipoint,
                Change::Multipoint,
                cx,
            ));
        }
        if let Some(record) = &s.pairing {
            let names: Vec<_> = record.devices.iter().map(|d| d.name.clone()).collect();
            let summary = if names.is_empty() {
                tr("Aucun appareil mémorisé", "No paired device").to_owned()
            } else {
                names.join(", ")
            };
            connection.push(row_owned(
                tr("Appareils mémorisés", "Paired devices"),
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
                tr("Bips", "Prompt tones"),
                tr("Sons de connexion et de changement d'entrée", "Sounds on connection and input change"),
                s.prompt_tone,
                Change::PromptTone,
                cx,
            ));
        }
        (!connection.is_empty()).then(|| group(Some(tr("Connexion et sons", "Connection and sounds")), connection, cx))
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
                .child(
                    Button::new("master-left").label(tr("Gauche", "Left")).selected(master == Some(MasterSide::Left)),
                )
                .child(
                    Button::new("master-right")
                        .label(tr("Droite", "Right"))
                        .selected(master == Some(MasterSide::Right)),
                )
                .on_click(cx.listener(move |_, selected: &Vec<usize>, window, cx| {
                    let side = if selected.first() == Some(&0) { MasterSide::Left } else { MasterSide::Right };
                    if Some(side) != master {
                        Self::confirm(
                            tr("Changer le côté de l'enceinte active ?", "Move the active speaker to the other side?"),
                            tr(
                                "Les canaux gauche et droit s'inversent. À faire seulement si l'enceinte active \
                                 (celle qui a les branchements) est placée de l'autre côté.",
                                "Left and right channels swap. Only do this if the active speaker (the one \
                                 with the inputs) stands on the other side.",
                            ),
                            tr("Changer", "Switch"),
                            Change::Channel(side),
                            window,
                            cx,
                        );
                    }
                }));
            advanced.push(row(
                tr("Enceinte active", "Active speaker"),
                Some(tr("Côté où est placée celle qui a les branchements", "Side of the speaker with the inputs")),
                control,
                cx,
            ));
        }
        if self.has(Capabilities::power_off) {
            let control = Button::new("power-off")
                .outline()
                .small()
                .icon(IconName::PowerOff)
                .label(tr("Éteindre", "Power off"))
                .disabled(!enabled)
                .on_click(cx.listener(|_, _, window, cx| {
                    Self::confirm(
                        tr("Éteindre l'enceinte ?", "Power off the speaker?"),
                        tr(
                            "Elle ne pourra être rallumée qu'à la télécommande ou au bouton.",
                            "It can then only be powered on with the remote or its button.",
                        ),
                        tr("Éteindre", "Power off"),
                        Change::PowerOff,
                        window,
                        cx,
                    );
                }));
            advanced.push(row(
                tr("Extinction", "Power off"),
                Some(tr("Coupe l'enceinte et sa connexion", "Turns the speaker and its connection off")),
                control,
                cx,
            ));
        }
        (!advanced.is_empty()).then(|| group(Some(tr("Avancé", "Advanced")), advanced, cx))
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
