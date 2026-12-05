//! Typed values of the M90 settings, with the exact wire encodings.

use std::fmt;

/// Master volume, `0..=50` on the M90.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "u8", into = "u8"))]
pub struct Volume(u8);

impl Volume {
    pub const MAX: u8 = 50;

    pub const fn new(level: u8) -> Option<Self> {
        if level <= Self::MAX { Some(Self(level)) } else { None }
    }

    /// Clamps instead of failing, for sliders and relative steps.
    pub const fn saturating(level: i32) -> Self {
        if level < 0 {
            Self(0)
        } else if level > Self::MAX as i32 {
            Self(Self::MAX)
        } else {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let level = level as u8;
            Self(level)
        }
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for Volume {
    type Error = String;
    fn try_from(level: u8) -> Result<Self, Self::Error> {
        Self::new(level).ok_or_else(|| format!("volume {level} is above {}", Self::MAX))
    }
}

impl From<Volume> for u8 {
    fn from(v: Volume) -> Self {
        v.0
    }
}

/// Input group byte sent with every M90 input command.
pub const INPUT_GROUP: u8 = 0x1D;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Input {
    Bluetooth,
    Usb,
    Hdmi,
    Optical,
    Aux,
}

impl Input {
    pub const ALL: [Self; 5] = [Self::Bluetooth, Self::Usb, Self::Hdmi, Self::Optical, Self::Aux];

    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Bluetooth => 0x01,
            Self::Usb => 0x02,
            Self::Hdmi => 0x03,
            Self::Optical => 0x04,
            Self::Aux => 0x05,
        }
    }

    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            0x01 => Some(Self::Bluetooth),
            0x02 => Some(Self::Usb),
            0x03 => Some(Self::Hdmi),
            0x04 => Some(Self::Optical),
            0x05 => Some(Self::Aux),
            _ => None,
        }
    }
}

/// Sound preset for EQ profile `0x48`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Preset {
    Classic,
    Monitor,
    Dynamic,
    Custom,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Classic, Self::Monitor, Self::Dynamic, Self::Custom];

    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Classic => 0,
            Self::Monitor => 1,
            Self::Dynamic => 2,
            Self::Custom => 3,
        }
    }

    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::Classic),
            1 => Some(Self::Monitor),
            2 => Some(Self::Dynamic),
            3 => Some(Self::Custom),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Monitor => "Monitor",
            Self::Dynamic => "Dynamic",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SubOut {
    Low,
    Medium,
    High,
}

impl SubOut {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
        }
    }

    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::Low),
            1 => Some(Self::Medium),
            2 => Some(Self::High),
            _ => None,
        }
    }
}

/// Centre frequencies of the nine fixed custom-EQ bands.
pub const EQ_BANDS_HZ: [u16; 9] = [62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// Custom-EQ format byte the M90 uses (`ProtocolConfigurations.getCustomEqConfig` group 16).
pub const CUSTOM_EQ_FORMAT: u8 = 0x10;

/// Gain of one custom-EQ band in half-decibel steps, `-3.0..=+3.0` dB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "i8", into = "i8"))]
pub struct EqGain(i8);

impl EqGain {
    pub const MIN_HALF_DB: i8 = -6;
    pub const MAX_HALF_DB: i8 = 6;
    pub const FLAT: Self = Self(0);

    pub const fn from_half_db(half_db: i8) -> Option<Self> {
        if half_db >= Self::MIN_HALF_DB && half_db <= Self::MAX_HALF_DB { Some(Self(half_db)) } else { None }
    }

    /// Wire code: `dB × 2 + 6`, so `0x06` is flat.
    pub const fn from_code(code: u8) -> Option<Self> {
        if code > 12 {
            return None;
        }
        #[allow(clippy::cast_possible_wrap)]
        let half_db = code as i8 - 6;
        Some(Self(half_db))
    }

    pub const fn to_code(self) -> u8 {
        #[allow(clippy::cast_sign_loss)]
        let code = (self.0 + 6) as u8;
        code
    }

    pub const fn half_db(self) -> i8 {
        self.0
    }

    pub fn db(self) -> f32 {
        f32::from(self.0) / 2.0
    }
}

impl TryFrom<i8> for EqGain {
    type Error = String;
    fn try_from(half_db: i8) -> Result<Self, Self::Error> {
        Self::from_half_db(half_db).ok_or_else(|| format!("EQ gain {half_db} half-dB is outside -6..=6"))
    }
}

impl From<EqGain> for i8 {
    fn from(g: EqGain) -> Self {
        g.0
    }
}

impl fmt::Display for EqGain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:+.1} dB", self.db())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CustomEq {
    pub gains: [EqGain; 9],
    /// Name and Unix timestamp saved by the app, absent until a name is written.
    pub label: Option<EqLabel>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EqLabel {
    pub saved_at: u32,
    pub name: String,
}

/// Which physical speaker plays the master role (`EC BB` group 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MasterSide {
    /// Factory layout: right speaker is the master, left is passive.
    Right,
    Left,
}

/// Channel-config group the M90 reports.
pub const CHANNEL_GROUP: u8 = 0x04;

impl MasterSide {
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Right => 1,
            Self::Left => 2,
        }
    }

    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            1 => Some(Self::Right),
            2 => Some(Self::Left),
            _ => None,
        }
    }
}

/// What the speaker does with the volume at power-on (`EC 1B`, group 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PowerOnVolume {
    /// Start inside a safe range (factory default).
    Range,
    /// Restore the last volume.
    Restore,
}

pub const POWER_ON_VOLUME_GROUP: u8 = 0x00;

impl PowerOnVolume {
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Range => 0,
            Self::Restore => 1,
        }
    }

    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::Range),
            1 => Some(Self::Restore),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Playback {
    Play,
    Pause,
    Next,
    Previous,
}

impl Playback {
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Play => 0x00,
            Self::Pause => 0x01,
            Self::Next => 0x04,
            Self::Previous => 0x05,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Decoding {
    Standard,
    WirelessHiRes,
    WiredHiRes,
    Other(u8),
}

impl Decoding {
    pub const fn from_byte(b: u8) -> Self {
        match b {
            0x00 => Self::Standard,
            0x04 => Self::WirelessHiRes,
            0x05 => Self::WiredHiRes,
            other => Self::Other(other),
        }
    }

    pub const fn is_hi_res(self) -> bool {
        matches!(self, Self::WirelessHiRes | Self::WiredHiRes)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Firmware {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

impl fmt::Display for Firmware {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A 6-byte Bluetooth address, kept in wire order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Mac(pub [u8; 6]);

impl fmt::Display for Mac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, byte) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(":")?;
            }
            write!(f, "{byte:02X}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PairedDevice {
    pub name: String,
    /// Wire order. Whether it is reversed relative to the usual notation is still unverified.
    pub mac: Mac,
}

/// Pairing record (`EC AD`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PairingRecord {
    /// How many sources can be connected at once.
    pub max_connections: u8,
    /// Second header byte. Observed as 0 with one entry listed, so probably the connected count.
    pub connected: u8,
    pub devices: Vec<PairedDevice>,
}

/// Status in the reply to a connect or disconnect request (`EC AE` / `EC AF`). The meanings
/// come from the ConneX app's pairing screen; `Pending` is followed by a second reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PairedStatus {
    Failed,
    Done,
    Pending,
    /// The HD audio codec must be turned off first.
    HdCodecActive,
    /// Another device is connected and multipoint is off.
    MultipointOff,
    Other(u8),
}

impl PairedStatus {
    pub const fn from_byte(b: u8) -> Self {
        match b {
            0 => Self::Failed,
            1 => Self::Done,
            2 => Self::Pending,
            3 => Self::HdCodecActive,
            4 => Self::MultipointOff,
            other => Self::Other(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_codes_match_protocol() {
        assert_eq!(EqGain::FLAT.to_code(), 0x06);
        assert_eq!(EqGain::from_code(0x00).unwrap().db(), -3.0);
        assert_eq!(EqGain::from_code(0x0C).unwrap().db(), 3.0);
        assert_eq!(EqGain::from_code(0x0D), None);
        assert_eq!(EqGain::from_half_db(7), None);
        assert_eq!(EqGain::from_half_db(-1).unwrap().to_string(), "-0.5 dB");
    }

    #[test]
    fn volume_bounds() {
        assert_eq!(Volume::new(50).map(Volume::get), Some(50));
        assert_eq!(Volume::new(51), None);
        assert_eq!(Volume::saturating(-4).get(), 0);
        assert_eq!(Volume::saturating(99).get(), 50);
    }

    #[test]
    fn enums_round_trip() {
        for i in Input::ALL {
            assert_eq!(Input::from_byte(i.to_byte()), Some(i));
        }
        for p in Preset::ALL {
            assert_eq!(Preset::from_byte(p.to_byte()), Some(p));
        }
        for s in SubOut::ALL {
            assert_eq!(SubOut::from_byte(s.to_byte()), Some(s));
        }
    }
}
