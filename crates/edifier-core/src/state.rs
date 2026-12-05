//! Last known speaker state. Every field is `None` until the speaker reported it.

use edifier_proto::Reply;
use edifier_proto::caps::Capabilities;
use edifier_proto::model::{
    CustomEq, Decoding, Firmware, Input, MasterSide, PairingRecord, PowerOnVolume, Preset, SubOut, Volume,
};
use serde::{Deserialize, Serialize};

/// State of the daemon's BLE link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    /// BlueZ has no adapter, or the daemon cannot reach BlueZ.
    NoAdapter,
    /// The adapter is powered off or rfkill-blocked.
    AdapterOff,
    /// Scanning. The speaker does not advertise while in standby.
    #[default]
    Searching,
    Connecting,
    /// Connected and the initial read finished.
    Connected,
}

impl Link {
    pub const fn is_connected(self) -> bool {
        matches!(self, Self::Connected)
    }
}

/// Timed power-off. A plain `Option<Option<u16>>` would not survive JSON: both "unknown" and
/// "disabled" serialise to `null`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoOff {
    Disabled,
    /// Minutes left before the speaker turns itself off.
    In(u16),
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Speaker {
    pub name: Option<String>,
    pub firmware: Option<Firmware>,
    pub capabilities: Option<Capabilities>,
    pub volume: Option<Volume>,
    pub input: Option<Input>,
    pub preset: Option<Preset>,
    pub custom_eq: Option<CustomEq>,
    pub sub_out: Option<SubOut>,
    pub channel: Option<MasterSide>,
    pub multipoint: Option<bool>,
    pub pairing: Option<PairingRecord>,
    pub power_save: Option<bool>,
    pub power_on_volume: Option<PowerOnVolume>,
    pub auto_off: Option<AutoOff>,
    pub prompt_tone: Option<bool>,
    pub decoding: Option<Decoding>,
}

fn set<T: PartialEq>(slot: &mut Option<T>, value: T) -> bool {
    if slot.as_ref() == Some(&value) {
        return false;
    }
    *slot = Some(value);
    true
}

impl Speaker {
    /// Applies a reply or an unsolicited notification. Returns whether anything changed, so that
    /// the duplicated volume notifications the M90 sends are not re-broadcast.
    pub fn apply(&mut self, reply: &Reply) -> bool {
        match reply {
            Reply::Volume { current, .. } => Volume::new(*current).is_some_and(|v| set(&mut self.volume, v)),
            Reply::Input(i) => set(&mut self.input, *i),
            Reply::Preset(p) => set(&mut self.preset, *p),
            Reply::CustomEq(eq) => set(&mut self.custom_eq, eq.clone()),
            Reply::SubOut(s) => set(&mut self.sub_out, *s),
            Reply::Channel(c) => set(&mut self.channel, *c),
            Reply::Multipoint(on) => set(&mut self.multipoint, *on),
            Reply::PairingRecord(r) => set(&mut self.pairing, r.clone()),
            Reply::PowerSave(on) => set(&mut self.power_save, *on),
            Reply::PowerOnVolume(m) => set(&mut self.power_on_volume, *m),
            Reply::AutoOff(minutes) => set(&mut self.auto_off, minutes.map_or(AutoOff::Disabled, AutoOff::In)),
            Reply::PromptTone(on) => set(&mut self.prompt_tone, *on),
            Reply::Name(n) => set(&mut self.name, n.clone()),
            Reply::Firmware(f) => set(&mut self.firmware, *f),
            Reply::Capabilities(c) => set(&mut self.capabilities, c.clone()),
            Reply::Decoding(d) => set(&mut self.decoding, *d),
            Reply::PairedDeviceResult { .. }
            | Reply::Mac(_)
            | Reply::A2dp(_)
            | Reply::Codec { .. }
            | Reply::Ack { .. }
            | Reply::Unknown(_) => false,
        }
    }
}

/// What the daemon publishes to its clients.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub link: Link,
    /// BLE address of the speaker, once found.
    pub address: Option<String>,
    /// Kept after a disconnection so clients can still show the last values (greyed out).
    pub speaker: Speaker,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_volume_is_not_a_change() {
        let mut s = Speaker::default();
        assert!(s.apply(&Reply::Volume { max: 50, current: 20 }));
        assert!(!s.apply(&Reply::Volume { max: 50, current: 20 }));
        assert!(s.apply(&Reply::Volume { max: 50, current: 21 }));
        assert_eq!(s.volume.map(Volume::get), Some(21));
    }

    #[test]
    fn out_of_range_volume_is_ignored() {
        let mut s = Speaker::default();
        assert!(!s.apply(&Reply::Volume { max: 50, current: 99 }));
        assert_eq!(s.volume, None);
    }

    #[test]
    fn disabled_auto_off_is_known() {
        let mut s = Speaker::default();
        assert!(s.apply(&Reply::AutoOff(None)));
        assert_eq!(s.auto_off, Some(AutoOff::Disabled));
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Speaker>(&json).unwrap().auto_off, Some(AutoOff::Disabled));
    }

    #[test]
    fn snapshot_round_trips_through_json() {
        let mut snap =
            Snapshot { link: Link::Connected, address: Some("00:11:22:33:44:55".into()), ..Snapshot::default() };
        snap.speaker.apply(&Reply::Input(Input::Optical));
        snap.speaker.apply(&Reply::CustomEq(CustomEq::default()));
        let json = serde_json::to_string(&snap).unwrap();
        assert_eq!(serde_json::from_str::<Snapshot>(&json).unwrap(), snap);
    }
}
