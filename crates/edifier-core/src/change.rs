//! User-level changes and how they become protocol commands.

use edifier_proto::Command;
use edifier_proto::model::{EqGain, Input, Mac, MasterSide, Playback, PowerOnVolume, Preset, SubOut, Volume};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::i18n::tr;
use crate::trf;

use crate::state::Speaker;

/// One thing a client asks the speaker to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Change {
    Volume(Volume),
    /// Relative step, clamped to `0..=50`.
    VolumeBy(i8),
    Input(Input),
    Preset(Preset),
    /// One custom-EQ band. Switches to the Custom preset first if needed.
    EqBand {
        band: usize,
        gain: EqGain,
    },
    /// All nine bands; only the bands that differ are written.
    EqBands([EqGain; 9]),
    SubOut(SubOut),
    Multipoint(bool),
    PowerSave(bool),
    PromptTone(bool),
    PowerOnVolume(PowerOnVolume),
    Channel(MasterSide),
    /// Minutes before power-off, `None` to cancel.
    AutoOff(Option<u16>),
    Name(String),
    Playback(Playback),
    PowerOff,
    ConnectPaired(Mac),
    DisconnectPaired(Mac),
    ForgetPaired(Mac),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PlanError {
    /// A relative change on a setting the speaker has not reported yet.
    #[error("{}", trf!("{0} encore inconnu : l'enceinte ne l'a pas encore indiqué", "{0} not known yet: the speaker has not reported it", .0))]
    Unknown(&'static str),
    #[error("{}", trf!("l'enceinte ne gère pas : {0}", "the speaker does not support: {0}", .0))]
    Unsupported(&'static str),
    #[error("{}", trf!("la bande d'égaliseur {0} n'existe pas (le M90 en a 9)", "EQ band {0} does not exist (the M90 has 9)", .0))]
    NoSuchBand(usize),
    #[error(
        "{}",
        tr(
            "l'arrêt programmé doit être entre 1 et 1440 minutes",
            "the timed power-off must be between 1 and 1440 minutes"
        )
    )]
    BadAutoOff,
}

impl Change {
    /// Commands that perform this change, given the current state. Read-backs are added by the
    /// daemon, not here.
    ///
    /// # Errors
    /// [`PlanError`] when the change cannot be applied to this state.
    pub fn plan(&self, now: &Speaker) -> Result<Vec<Command>, PlanError> {
        self.check_supported(now)?;
        Ok(match self {
            Self::Volume(v) => vec![Command::SetVolume(*v)],
            Self::VolumeBy(step) => {
                let current = now.volume.ok_or(PlanError::Unknown(tr("volume", "volume")))?;
                vec![Command::SetVolume(Volume::saturating(i32::from(current.get()) + i32::from(*step)))]
            }
            Self::Input(i) => vec![Command::SetInput(*i)],
            Self::Preset(p) => vec![Command::SetPreset(*p)],
            Self::EqBand { band, gain } => {
                if *band >= 9 {
                    return Err(PlanError::NoSuchBand(*band));
                }
                let mut out = custom_preset_first(now);
                out.push(Command::SetEqBand { band: *band, gain: *gain });
                out
            }
            Self::EqBands(gains) => {
                let current = now.custom_eq.as_ref().map(|eq| eq.gains);
                let mut out = custom_preset_first(now);
                out.extend(
                    gains
                        .iter()
                        .enumerate()
                        .filter(|(band, gain)| current.is_none_or(|c| c[*band] != **gain))
                        .map(|(band, gain)| Command::SetEqBand { band, gain: *gain }),
                );
                out
            }
            Self::SubOut(s) => vec![Command::SetSubOut(*s)],
            Self::Multipoint(on) => vec![Command::SetMultipoint(*on)],
            Self::PowerSave(on) => vec![Command::SetPowerSave(*on)],
            Self::PromptTone(on) => vec![Command::SetPromptTone(*on)],
            Self::PowerOnVolume(m) => vec![Command::SetPowerOnVolume(*m)],
            Self::Channel(side) => vec![Command::SetChannel(*side)],
            Self::AutoOff(None) => vec![Command::CancelAutoOff],
            Self::AutoOff(Some(minutes)) => {
                if !(1..=1440).contains(minutes) {
                    return Err(PlanError::BadAutoOff);
                }
                vec![Command::SetAutoOff(*minutes)]
            }
            Self::Name(name) => vec![Command::SetName(name.clone())],
            Self::Playback(action) => vec![Command::Playback(*action)],
            Self::PowerOff => vec![Command::PowerOff],
            Self::ConnectPaired(mac) => vec![Command::ConnectPaired(*mac)],
            Self::DisconnectPaired(mac) => vec![Command::DisconnectPaired(*mac)],
            Self::ForgetPaired(mac) => vec![Command::ForgetPaired(*mac)],
        })
    }

    /// Refuses features the capability bitmap says are absent. Unknown capabilities are allowed,
    /// so the CLI still works if the bitmap could not be read.
    fn check_supported(&self, now: &Speaker) -> Result<(), PlanError> {
        let Some(caps) = &now.capabilities else { return Ok(()) };
        let (supported, what) = match self {
            Self::Volume(_) | Self::VolumeBy(_) => (caps.volume(), tr("réglage du volume", "volume control")),
            Self::Input(_) => (caps.input_source(), tr("choix de l'entrée", "input selection")),
            Self::Preset(_) | Self::EqBand { .. } | Self::EqBands(_) => {
                (caps.eq_profile().is_some(), tr("égaliseur", "equaliser"))
            }
            Self::SubOut(_) => (caps.sub_out(), tr("sortie caisson", "Sub Out")),
            Self::Multipoint(_) => (caps.multipoint(), "multipoint"),
            Self::PowerSave(_) => (caps.power_saving(), tr("économie d'énergie", "power saving")),
            // The M90 leaves both prompt-tone bits clear in D8 yet answers and obeys 86/87.
            Self::PromptTone(_) => (
                caps.prompt_tone_switch() || caps.prompt_tone_settings() || now.prompt_tone.is_some(),
                tr("bips", "prompt tones"),
            ),
            Self::PowerOnVolume(_) => (caps.power_on_volume_memory(), tr("volume à l'allumage", "power-on volume")),
            Self::Channel(_) => (caps.channel_setting(), tr("réglage des canaux", "channel setting")),
            Self::AutoOff(_) => (caps.timed_power_off(), tr("arrêt programmé", "timed power-off")),
            Self::Name(_) => (caps.name_max_len().is_some(), tr("renommage", "renaming")),
            Self::PowerOff => (caps.power_off(), tr("extinction", "power-off")),
            Self::ConnectPaired(_) | Self::DisconnectPaired(_) | Self::ForgetPaired(_) => {
                (caps.pairing_record(), tr("appareils mémorisés", "paired devices"))
            }
            Self::Playback(_) => (true, ""),
        };
        if supported { Ok(()) } else { Err(PlanError::Unsupported(what)) }
    }
}

fn custom_preset_first(now: &Speaker) -> Vec<Command> {
    if now.preset == Some(Preset::Custom) { vec![] } else { vec![Command::SetPreset(Preset::Custom)] }
}

#[cfg(test)]
mod tests {
    use edifier_proto::caps::Capabilities;
    use edifier_proto::model::CustomEq;

    use super::*;

    fn gain(half_db: i8) -> EqGain {
        EqGain::from_half_db(half_db).unwrap()
    }

    #[test]
    fn relative_volume_clamps() {
        let now = Speaker { volume: Volume::new(49), ..Speaker::default() };
        assert_eq!(Change::VolumeBy(5).plan(&now).unwrap(), [Command::SetVolume(Volume::new(50).unwrap())]);
        assert_eq!(Change::VolumeBy(5).plan(&Speaker::default()), Err(PlanError::Unknown("volume")));
    }

    #[test]
    fn eq_switches_to_custom_and_writes_only_changed_bands() {
        let now = Speaker { preset: Some(Preset::Classic), custom_eq: Some(CustomEq::default()), ..Speaker::default() };
        let mut target = [EqGain::FLAT; 9];
        target[2] = gain(3);
        target[8] = gain(-6);
        assert_eq!(
            Change::EqBands(target).plan(&now).unwrap(),
            [
                Command::SetPreset(Preset::Custom),
                Command::SetEqBand { band: 2, gain: gain(3) },
                Command::SetEqBand { band: 8, gain: gain(-6) },
            ]
        );
        let custom = Speaker { preset: Some(Preset::Custom), ..now };
        assert_eq!(
            Change::EqBand { band: 0, gain: gain(1) }.plan(&custom).unwrap(),
            [Command::SetEqBand { band: 0, gain: gain(1) }]
        );
        assert_eq!(Change::EqBand { band: 9, gain: gain(1) }.plan(&custom), Err(PlanError::NoSuchBand(9)));
    }

    #[test]
    fn capabilities_gate_changes() {
        let now = Speaker { capabilities: Some(Capabilities::from_payload(&[0; 29])), ..Speaker::default() };
        assert_eq!(
            Change::SubOut(SubOut::High).plan(&now),
            Err(PlanError::Unsupported(tr("sortie caisson", "Sub Out")))
        );
        assert!(Change::Playback(Playback::Play).plan(&now).is_ok());
    }

    #[test]
    fn auto_off_range() {
        assert_eq!(Change::AutoOff(Some(0)).plan(&Speaker::default()), Err(PlanError::BadAutoOff));
        assert_eq!(Change::AutoOff(None).plan(&Speaker::default()).unwrap(), [Command::CancelAutoOff]);
    }

    #[test]
    fn change_json_is_readable() {
        let json = serde_json::to_string(&Change::Input(Input::Optical)).unwrap();
        assert_eq!(json, r#"{"kind":"input","value":"Optical"}"#);
    }
}
