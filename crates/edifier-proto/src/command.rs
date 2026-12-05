//! Host → speaker commands for the M90.
//!
//! Commands the M90 does not support, or that can brick or wipe it (factory reset `07`, clear
//! pairing `C7`, codec writes `92`), are deliberately absent.

use thiserror::Error;

use crate::frame::{AppCode, Frame};
use crate::model::{
    CHANNEL_GROUP, EQ_BANDS_HZ, EqGain, INPUT_GROUP, Input, Mac, MasterSide, POWER_ON_VOLUME_GROUP, Playback,
    PowerOnVolume, Preset, SubOut, Volume,
};

/// Opcodes, named after `lib_connect/constant/CommandIndex` in ConneX.
pub mod op {
    pub const POWER_ON_VOLUME_QUERY: u8 = 0x1B;
    pub const POWER_ON_VOLUME_SET: u8 = 0x1C;
    pub const SUB_OUT_QUERY: u8 = 0x13; // app ED
    pub const SUB_OUT_SET: u8 = 0x14; // app ED
    pub const CUSTOM_EQ_QUERY: u8 = 0x43;
    pub const CUSTOM_EQ_SET: u8 = 0x44;
    pub const CUSTOM_EQ_NAME_SET: u8 = 0x47;
    pub const INPUT_QUERY: u8 = 0x61;
    pub const INPUT_SET: u8 = 0x62;
    pub const VOLUME_QUERY: u8 = 0x66;
    pub const VOLUME_SET: u8 = 0x67;
    pub const DECODING_QUERY: u8 = 0x68;
    pub const MULTIPOINT_QUERY: u8 = 0x7C;
    pub const MULTIPOINT_SET: u8 = 0x7D;
    pub const PROMPT_TONE_QUERY: u8 = 0x86;
    pub const PROMPT_TONE_SET: u8 = 0x87;
    pub const CODEC_QUERY: u8 = 0x91;
    pub const PAIRING_RECORD_QUERY: u8 = 0xAD;
    pub const PAIRED_CONNECT: u8 = 0xAE;
    pub const PAIRED_DISCONNECT: u8 = 0xAF;
    pub const PAIRED_FORGET: u8 = 0xB0;
    pub const POWER_SAVE_QUERY: u8 = 0xB1;
    pub const POWER_SAVE_SET: u8 = 0xB2;
    pub const CHANNEL_QUERY: u8 = 0xBB;
    pub const CHANNEL_SET: u8 = 0xBC;
    pub const AVRCP: u8 = 0xC2;
    pub const A2DP_QUERY: u8 = 0xC3;
    pub const PRESET_SET: u8 = 0xC4;
    pub const FIRMWARE_QUERY: u8 = 0xC6;
    pub const MAC_QUERY: u8 = 0xC8;
    pub const NAME_QUERY: u8 = 0xC9;
    pub const NAME_SET: u8 = 0xCA;
    pub const POWER_OFF: u8 = 0xCE;
    pub const AUTO_OFF_SET: u8 = 0xD1;
    pub const AUTO_OFF_CANCEL: u8 = 0xD2;
    pub const AUTO_OFF_QUERY: u8 = 0xD3;
    pub const PRESET_QUERY: u8 = 0xD5;
    pub const CAPABILITIES_QUERY: u8 = 0xD8;
}

/// Index of the "connection tone" in the prompt-tone commands.
const PROMPT_TONE_CONNECTION: u8 = 0x02;
/// Longest name the M90 accepts (`D8` b3 = 4).
pub const NAME_MAX_BYTES: usize = 35;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    QueryCapabilities,
    QueryFirmware,
    QueryMac,
    QueryName,
    SetName(String),

    QueryVolume,
    SetVolume(Volume),
    QueryInput,
    SetInput(Input),

    QueryPreset,
    SetPreset(Preset),
    QueryCustomEq,
    /// Writes one band. The speaker must be on [`Preset::Custom`] for this to take effect.
    SetEqBand {
        band: usize,
        gain: EqGain,
    },
    SetCustomEqName {
        saved_at: u32,
        name: String,
    },

    QuerySubOut,
    SetSubOut(SubOut),
    QueryChannel,
    SetChannel(MasterSide),

    QueryMultipoint,
    SetMultipoint(bool),
    QueryPairingRecord,
    ConnectPaired(Mac),
    DisconnectPaired(Mac),
    ForgetPaired(Mac),

    QueryPowerSave,
    SetPowerSave(bool),
    QueryPowerOnVolume,
    SetPowerOnVolume(PowerOnVolume),
    QueryAutoOff,
    /// Minutes until power-off.
    SetAutoOff(u16),
    CancelAutoOff,
    QueryPromptTone,
    SetPromptTone(bool),

    QueryA2dp,
    QueryDecoding,
    QueryCodec,
    Playback(Playback),
    /// Turns the speaker off. It cannot be woken over BLE afterwards.
    PowerOff,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CommandError {
    #[error("EQ band {0} does not exist (the M90 has 9 bands)")]
    NoSuchBand(usize),
    #[error("name is {len} bytes, the speaker accepts at most {NAME_MAX_BYTES}")]
    NameTooLong { len: usize },
    #[error("name is empty")]
    EmptyName,
}

impl Command {
    /// The reads that rebuild the full M90 state, in a sensible order.
    pub const SYNC: [Self; 16] = [
        Self::QueryCapabilities,
        Self::QueryFirmware,
        Self::QueryName,
        Self::QueryVolume,
        Self::QueryInput,
        Self::QueryPreset,
        Self::QueryCustomEq,
        Self::QuerySubOut,
        Self::QueryChannel,
        Self::QueryMultipoint,
        Self::QueryPairingRecord,
        Self::QueryPowerSave,
        Self::QueryPowerOnVolume,
        Self::QueryAutoOff,
        Self::QueryPromptTone,
        Self::QueryDecoding,
    ];

    /// Builds the request frame.
    ///
    /// # Errors
    /// [`CommandError`] when an argument is outside what the speaker accepts.
    pub fn to_frame(&self) -> Result<Frame, CommandError> {
        #[allow(clippy::wildcard_imports)] // opcode table, read like a spec
        use op::*;
        let ec = |opcode: u8, payload: Vec<u8>| Frame::request(AppCode::Ec, opcode, payload);
        let frame = match self {
            Self::QueryCapabilities => ec(CAPABILITIES_QUERY, vec![]),
            Self::QueryFirmware => ec(FIRMWARE_QUERY, vec![]),
            Self::QueryMac => ec(MAC_QUERY, vec![]),
            Self::QueryName => ec(NAME_QUERY, vec![]),
            Self::SetName(name) => ec(NAME_SET, checked_name(name)?.to_vec()),
            Self::QueryVolume => ec(VOLUME_QUERY, vec![]),
            Self::SetVolume(v) => ec(VOLUME_SET, vec![v.get()]),
            Self::QueryInput => ec(INPUT_QUERY, vec![]),
            Self::SetInput(i) => ec(INPUT_SET, vec![INPUT_GROUP, i.to_byte()]),
            Self::QueryPreset => ec(PRESET_QUERY, vec![]),
            Self::SetPreset(p) => ec(PRESET_SET, vec![p.to_byte()]),
            Self::QueryCustomEq => ec(CUSTOM_EQ_QUERY, vec![]),
            Self::SetEqBand { band, gain } => {
                let freq = EQ_BANDS_HZ.get(*band).ok_or(CommandError::NoSuchBand(*band))?;
                let [hi, lo] = freq.to_be_bytes();
                #[allow(clippy::cast_possible_truncation)]
                let index = *band as u8;
                ec(CUSTOM_EQ_SET, vec![index, hi, lo, gain.to_code()])
            }
            Self::SetCustomEqName { saved_at, name } => {
                let mut payload = saved_at.to_le_bytes().to_vec();
                payload.extend_from_slice(checked_name(name)?);
                ec(CUSTOM_EQ_NAME_SET, payload)
            }
            Self::QuerySubOut => Frame::request(AppCode::Ed, SUB_OUT_QUERY, vec![]),
            Self::SetSubOut(s) => Frame::request(AppCode::Ed, SUB_OUT_SET, vec![0x00, s.to_byte()]),
            Self::QueryChannel => ec(CHANNEL_QUERY, vec![]),
            Self::SetChannel(side) => ec(CHANNEL_SET, vec![CHANNEL_GROUP, side.to_byte()]),
            Self::QueryMultipoint => ec(MULTIPOINT_QUERY, vec![]),
            Self::SetMultipoint(on) => ec(MULTIPOINT_SET, vec![0x00, u8::from(*on)]),
            Self::QueryPairingRecord => ec(PAIRING_RECORD_QUERY, vec![]),
            Self::ConnectPaired(mac) => ec(PAIRED_CONNECT, mac.0.to_vec()),
            Self::DisconnectPaired(mac) => ec(PAIRED_DISCONNECT, mac.0.to_vec()),
            Self::ForgetPaired(mac) => ec(PAIRED_FORGET, mac.0.to_vec()),
            Self::QueryPowerSave => ec(POWER_SAVE_QUERY, vec![]),
            Self::SetPowerSave(on) => ec(POWER_SAVE_SET, vec![u8::from(*on)]),
            Self::QueryPowerOnVolume => ec(POWER_ON_VOLUME_QUERY, vec![]),
            Self::SetPowerOnVolume(mode) => ec(POWER_ON_VOLUME_SET, vec![POWER_ON_VOLUME_GROUP, mode.to_byte()]),
            Self::QueryAutoOff => ec(AUTO_OFF_QUERY, vec![]),
            Self::SetAutoOff(minutes) => ec(AUTO_OFF_SET, minutes.to_be_bytes().to_vec()),
            Self::CancelAutoOff => ec(AUTO_OFF_CANCEL, vec![]),
            Self::QueryPromptTone => ec(PROMPT_TONE_QUERY, vec![]),
            Self::SetPromptTone(on) => ec(PROMPT_TONE_SET, vec![PROMPT_TONE_CONNECTION, 0x01, u8::from(*on)]),
            Self::QueryA2dp => ec(A2DP_QUERY, vec![]),
            Self::QueryDecoding => ec(DECODING_QUERY, vec![]),
            Self::QueryCodec => ec(CODEC_QUERY, vec![]),
            Self::Playback(action) => ec(AVRCP, vec![action.to_byte()]),
            Self::PowerOff => ec(POWER_OFF, vec![]),
        };
        Ok(frame)
    }

    /// Whether the speaker answers at all. Fire-and-forget commands must not wait for a reply.
    pub const fn expects_reply(&self) -> bool {
        !matches!(self, Self::Playback(_) | Self::PowerOff)
    }

    /// The query that reads back what this setter changed, used to confirm writes.
    pub const fn read_back(&self) -> Option<Self> {
        Some(match self {
            Self::SetName(_) => Self::QueryName,
            Self::SetVolume(_) => Self::QueryVolume,
            Self::SetInput(_) => Self::QueryInput,
            Self::SetPreset(_) => Self::QueryPreset,
            Self::SetEqBand { .. } | Self::SetCustomEqName { .. } => Self::QueryCustomEq,
            Self::SetSubOut(_) => Self::QuerySubOut,
            Self::SetChannel(_) => Self::QueryChannel,
            Self::SetMultipoint(_) => Self::QueryMultipoint,
            Self::ConnectPaired(_) | Self::DisconnectPaired(_) | Self::ForgetPaired(_) => Self::QueryPairingRecord,
            Self::SetPowerSave(_) => Self::QueryPowerSave,
            Self::SetPowerOnVolume(_) => Self::QueryPowerOnVolume,
            Self::SetAutoOff(_) | Self::CancelAutoOff => Self::QueryAutoOff,
            Self::SetPromptTone(_) => Self::QueryPromptTone,
            _ => return None,
        })
    }
}

fn checked_name(name: &str) -> Result<&[u8], CommandError> {
    let bytes = name.as_bytes();
    if bytes.is_empty() {
        return Err(CommandError::EmptyName);
    }
    if bytes.len() > NAME_MAX_BYTES {
        return Err(CommandError::NameTooLong { len: bytes.len() });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(cmd: &Command) -> String {
        let bytes = cmd.to_frame().unwrap().encode(None).unwrap();
        bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
    }

    /// Requests sent to the real M90 on 2026-12-03 (see `docs/PROTOCOL-M90.md`).
    #[test]
    fn queries_match_hardware_session() {
        let cases = [
            (Command::QueryVolume, "aa ec 66 00 00 fc"),
            (Command::QueryInput, "aa ec 61 00 00 f7"),
            (Command::QueryPreset, "aa ec d5 00 00 6b"),
            (Command::QueryCustomEq, "aa ec 43 00 00 d9"),
            (Command::QueryPromptTone, "aa ec 86 00 00 1c"),
            (Command::QueryName, "aa ec c9 00 00 5f"),
            (Command::QueryFirmware, "aa ec c6 00 00 5c"),
            (Command::QueryMac, "aa ec c8 00 00 5e"),
            (Command::QueryCapabilities, "aa ec d8 00 00 6e"),
            (Command::QuerySubOut, "aa ed 13 00 00 aa"),
            (Command::QueryMultipoint, "aa ec 7c 00 00 12"),
            (Command::QueryPowerSave, "aa ec b1 00 00 47"),
            (Command::QueryAutoOff, "aa ec d3 00 00 69"),
            (Command::QueryPairingRecord, "aa ec ad 00 00 43"),
            (Command::QueryChannel, "aa ec bb 00 00 51"),
            (Command::QueryPowerOnVolume, "aa ec 1b 00 00 b1"),
        ];
        for (cmd, expected) in cases {
            assert_eq!(wire(&cmd), expected, "{cmd:?}");
        }
    }

    #[test]
    fn setters_encode_documented_payloads() {
        assert_eq!(wire(&Command::SetAutoOff(15)), "aa ec d1 00 02 00 0f 78");
        assert_eq!(wire(&Command::SetInput(Input::Optical)), "aa ec 62 00 02 1d 04 1b");
        assert_eq!(wire(&Command::SetVolume(Volume::new(20).unwrap())), "aa ec 67 00 01 14 12");
        assert_eq!(wire(&Command::SetSubOut(SubOut::High)), "aa ed 14 00 02 00 02 af");
        let band = Command::SetEqBand { band: 8, gain: EqGain::from_half_db(3).unwrap() };
        assert_eq!(wire(&band), "aa ec 44 00 04 08 3e 80 09 ad");
    }

    #[test]
    fn rejects_invalid_arguments() {
        let band = Command::SetEqBand { band: 9, gain: EqGain::FLAT };
        assert_eq!(band.to_frame(), Err(CommandError::NoSuchBand(9)));
        assert_eq!(Command::SetName(String::new()).to_frame(), Err(CommandError::EmptyName));
        let long = Command::SetName("x".repeat(36));
        assert_eq!(long.to_frame(), Err(CommandError::NameTooLong { len: 36 }));
    }

    #[test]
    fn every_setter_has_a_read_back() {
        let setters = [
            Command::SetVolume(Volume::default()),
            Command::SetInput(Input::Optical),
            Command::SetPreset(Preset::Custom),
            Command::SetChannel(MasterSide::Left),
            Command::SetPowerOnVolume(PowerOnVolume::Restore),
        ];
        assert!(setters.iter().all(|c| c.read_back().is_some()));
        assert!(Command::PowerOff.read_back().is_none());
        assert!(!Command::PowerOff.expects_reply());
    }
}
