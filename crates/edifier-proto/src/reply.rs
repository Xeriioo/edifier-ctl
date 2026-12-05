//! Speaker → host frames, turned into typed state.
//!
//! The M90 uses the same layout for query replies and for unsolicited state changes (remote,
//! front panel), so one parser serves both.

use thiserror::Error;

use crate::caps::Capabilities;
use crate::command::op;
use crate::frame::{AppCode, Frame, Header};
use crate::model::{
    CUSTOM_EQ_FORMAT, CustomEq, Decoding, EQ_BANDS_HZ, EqGain, EqLabel, Firmware, INPUT_GROUP, Input, Mac, MasterSide,
    POWER_ON_VOLUME_GROUP, PairedDevice, PairedStatus, PairingRecord, PowerOnVolume, Preset, SubOut,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Volume {
        max: u8,
        current: u8,
    },
    Input(Input),
    Preset(Preset),
    CustomEq(CustomEq),
    SubOut(SubOut),
    Channel(MasterSide),
    Multipoint(bool),
    PairingRecord(PairingRecord),
    /// Result of connect/disconnect by MAC: the speaker echoes the address when it can.
    PairedDeviceResult {
        mac: Option<Mac>,
        status: PairedStatus,
    },
    PowerSave(bool),
    PowerOnVolume(PowerOnVolume),
    /// Minutes left before the timed power-off, `None` when disabled.
    AutoOff(Option<u16>),
    PromptTone(bool),
    Name(String),
    Firmware(Firmware),
    Mac(Mac),
    Capabilities(Capabilities),
    A2dp(u8),
    Decoding(Decoding),
    Codec {
        feature: u8,
        mode: u8,
    },
    /// Plain acknowledgement of a setter.
    Ack {
        app: AppCode,
        opcode: u8,
        ok: bool,
    },
    /// Valid frame this crate does not model yet. Kept whole for the frame log.
    Unknown(Frame),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ReplyError {
    #[error("{what}: expected {expected}, got {got} payload bytes")]
    BadLength { what: &'static str, expected: &'static str, got: usize },
    #[error("{what}: unexpected value {value:#04x}")]
    UnknownValue { what: &'static str, value: u8 },
    #[error("{what}: invalid UTF-8")]
    InvalidUtf8 { what: &'static str },
    #[error("frame is a request, not a reply")]
    NotAReply,
}

fn exact<'a, const N: usize>(
    what: &'static str,
    expected: &'static str,
    p: &'a [u8],
) -> Result<&'a [u8; N], ReplyError> {
    p.try_into().map_err(|_| ReplyError::BadLength { what, expected, got: p.len() })
}

fn flag(what: &'static str, b: u8) -> Result<bool, ReplyError> {
    match b {
        0 => Ok(false),
        1 => Ok(true),
        value => Err(ReplyError::UnknownValue { what, value }),
    }
}

fn utf8(what: &'static str, bytes: &[u8]) -> Result<String, ReplyError> {
    String::from_utf8(bytes.to_vec()).map_err(|_| ReplyError::InvalidUtf8 { what })
}

impl Reply {
    /// Parses a frame received from the speaker.
    ///
    /// # Errors
    /// [`ReplyError`] when a known opcode carries a payload that does not match the protocol.
    pub fn parse(frame: &Frame) -> Result<Self, ReplyError> {
        #[allow(clippy::wildcard_imports)] // opcode table, read like a spec
        use op::*;
        let p = frame.payload.as_slice();
        let ack = || Self::Ack { app: frame.app, opcode: frame.opcode, ok: p.first() == Some(&1) };

        match frame.header {
            Header::Request => return Err(ReplyError::NotAReply),
            Header::Ack => return Ok(ack()),
            Header::Reply => {}
        }

        if frame.app == AppCode::Ed {
            return match frame.opcode {
                SUB_OUT_QUERY | SUB_OUT_SET if p.len() == 2 => {
                    let level =
                        SubOut::from_byte(p[1]).ok_or(ReplyError::UnknownValue { what: "sub out", value: p[1] })?;
                    Ok(Self::SubOut(level))
                }
                SUB_OUT_SET => Ok(ack()),
                _ => Ok(Self::Unknown(frame.clone())),
            };
        }

        Ok(match frame.opcode {
            VOLUME_QUERY | VOLUME_SET => {
                let [max, current] = *exact::<2>("volume", "2", p)?;
                Self::Volume { max, current }
            }
            INPUT_QUERY => {
                let [group, source] = *exact::<2>("input", "2", p)?;
                if group != INPUT_GROUP {
                    return Err(ReplyError::UnknownValue { what: "input group", value: group });
                }
                Self::Input(Input::from_byte(source).ok_or(ReplyError::UnknownValue { what: "input", value: source })?)
            }
            PRESET_QUERY => {
                let [b] = *exact::<1>("preset", "1", p)?;
                Self::Preset(Preset::from_byte(b).ok_or(ReplyError::UnknownValue { what: "preset", value: b })?)
            }
            CUSTOM_EQ_QUERY => Self::CustomEq(parse_custom_eq(p)?),
            CHANNEL_QUERY => {
                let [group, value] = *exact::<2>("channel", "2", p)?;
                if group != crate::model::CHANNEL_GROUP {
                    return Err(ReplyError::UnknownValue { what: "channel group", value: group });
                }
                Self::Channel(MasterSide::from_byte(value).ok_or(ReplyError::UnknownValue { what: "channel", value })?)
            }
            MULTIPOINT_QUERY => {
                let [_, state] = *exact::<2>("multipoint", "2", p)?;
                Self::Multipoint(flag("multipoint", state)?)
            }
            PAIRING_RECORD_QUERY => Self::PairingRecord(parse_pairing_record(p)?),
            PAIRED_CONNECT | PAIRED_DISCONNECT => match p.len() {
                7 => Self::PairedDeviceResult {
                    mac: Some(Mac(p[..6].try_into().unwrap_or_default())),
                    status: PairedStatus::from_byte(p[6]),
                },
                1 => Self::PairedDeviceResult { mac: None, status: PairedStatus::from_byte(p[0]) },
                got => return Err(ReplyError::BadLength { what: "paired device result", expected: "1 or 7", got }),
            },
            POWER_SAVE_QUERY => {
                let [b] = *exact::<1>("power save", "1", p)?;
                Self::PowerSave(flag("power save", b)?)
            }
            // The M90 answers the setter with an echo of `<group> <mode>`, not a one-byte ack.
            POWER_ON_VOLUME_QUERY | POWER_ON_VOLUME_SET if p.len() == 2 => {
                let [group, mode] = *exact::<2>("power-on volume", "2", p)?;
                if group != POWER_ON_VOLUME_GROUP {
                    return Err(ReplyError::UnknownValue { what: "power-on volume group", value: group });
                }
                let mode = PowerOnVolume::from_byte(mode)
                    .ok_or(ReplyError::UnknownValue { what: "power-on volume", value: mode })?;
                Self::PowerOnVolume(mode)
            }
            AUTO_OFF_QUERY => {
                let minutes = u16::from_be_bytes(*exact::<2>("auto off", "2", p)?);
                Self::AutoOff((minutes > 0).then_some(minutes))
            }
            PROMPT_TONE_QUERY | PROMPT_TONE_SET if p.len() == 2 => Self::PromptTone(flag("prompt tone", p[1])?),
            NAME_QUERY => Self::Name(utf8("name", p)?),
            FIRMWARE_QUERY => {
                let [major, minor, patch] = *exact::<3>("firmware", "3", p)?;
                Self::Firmware(Firmware { major, minor, patch })
            }
            MAC_QUERY => Self::Mac(Mac(*exact::<6>("mac", "6", p)?)),
            CAPABILITIES_QUERY => Self::Capabilities(Capabilities::from_payload(p)),
            A2DP_QUERY => {
                let [b] = *exact::<1>("a2dp", "1", p)?;
                Self::A2dp(b)
            }
            DECODING_QUERY => {
                let [b] = *exact::<1>("decoding", "1", p)?;
                Self::Decoding(Decoding::from_byte(b))
            }
            CODEC_QUERY => {
                let [feature, mode] = *exact::<2>("codec", "2", p)?;
                Self::Codec { feature, mode }
            }
            INPUT_SET | PRESET_SET | CUSTOM_EQ_SET | CUSTOM_EQ_NAME_SET | CHANNEL_SET | MULTIPOINT_SET
            | PAIRED_FORGET | POWER_SAVE_SET | POWER_ON_VOLUME_SET | AUTO_OFF_SET | AUTO_OFF_CANCEL
            | PROMPT_TONE_SET | NAME_SET => ack(),
            _ => Self::Unknown(frame.clone()),
        })
    }
}

fn parse_custom_eq(p: &[u8]) -> Result<CustomEq, ReplyError> {
    const WHAT: &str = "custom EQ";
    const RECORD: usize = 4;
    let bands = EQ_BANDS_HZ.len();
    let header_and_bands = 2 + bands * RECORD;
    if p.len() < header_and_bands {
        return Err(ReplyError::BadLength { what: WHAT, expected: "at least 38", got: p.len() });
    }
    if p[0] != CUSTOM_EQ_FORMAT {
        return Err(ReplyError::UnknownValue { what: "custom EQ format", value: p[0] });
    }
    if usize::from(p[1]) != bands {
        return Err(ReplyError::UnknownValue { what: "custom EQ band count", value: p[1] });
    }
    let mut eq = CustomEq::default();
    for record in p[2..header_and_bands].as_chunks::<RECORD>().0 {
        let index = usize::from(record[0]);
        let slot = eq
            .gains
            .get_mut(index)
            .ok_or(ReplyError::UnknownValue { what: "custom EQ band index", value: record[0] })?;
        *slot = EqGain::from_code(record[3])
            .ok_or(ReplyError::UnknownValue { what: "custom EQ gain", value: record[3] })?;
    }
    let trailer = &p[header_and_bands..];
    if trailer.len() >= 4 {
        let saved_at = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
        eq.label = Some(EqLabel { saved_at, name: utf8("custom EQ name", &trailer[4..])? });
    }
    Ok(eq)
}

fn parse_pairing_record(p: &[u8]) -> Result<PairingRecord, ReplyError> {
    const WHAT: &str = "pairing record";
    let [max_connections, connected, rest @ ..] = p else {
        return Err(ReplyError::BadLength { what: WHAT, expected: "at least 2", got: p.len() });
    };
    let mut devices = Vec::new();
    let mut cursor = rest;
    // Each entry: <len> <name: len-6 bytes> <mac: 6 bytes>, as in ConneX `BluetoothPairLogViewModel`.
    while let [len, tail @ ..] = cursor {
        let len = usize::from(*len);
        if len < 6 || tail.len() < len {
            return Err(ReplyError::BadLength {
                what: "pairing record entry",
                expected: "len ≥ 6 and present",
                got: tail.len(),
            });
        }
        let (entry, next) = tail.split_at(len);
        let (name, mac) = entry.split_at(len - 6);
        devices.push(PairedDevice {
            name: utf8("paired device name", name)?,
            mac: Mac(mac.try_into().unwrap_or_default()),
        });
        cursor = next;
    }
    Ok(PairingRecord { max_connections: *max_connections, connected: *connected, devices })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_hex(s: &str) -> Reply {
        let bytes: Vec<u8> = s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        Reply::parse(&Frame::decode(&bytes, None).unwrap()).unwrap()
    }

    #[test]
    fn hardware_session_2026_12_03() {
        assert_eq!(parse_hex("bb ec 66 00 02 32 14 55"), Reply::Volume { max: 50, current: 20 });
        assert_eq!(parse_hex("bb ec 61 00 02 1d 01 28"), Reply::Input(Input::Bluetooth));
        assert_eq!(parse_hex("bb ec 61 00 02 1d 04 2b"), Reply::Input(Input::Optical));
        assert_eq!(parse_hex("bb ec 61 00 02 1d 03 2a"), Reply::Input(Input::Hdmi));
        assert_eq!(parse_hex("bb ec d5 00 01 00 7d"), Reply::Preset(Preset::Classic));
        assert_eq!(parse_hex("bb ec d5 00 01 02 7f"), Reply::Preset(Preset::Dynamic));
        assert_eq!(parse_hex("bb ec 86 00 02 02 01 32"), Reply::PromptTone(true));
        assert_eq!(parse_hex("bb ec c9 00 0b 45 44 49 46 49 45 52 20 4d 39 30 49"), Reply::Name("EDIFIER M90".into()));
        assert_eq!(parse_hex("bb ec c6 00 03 02 05 01 78"), Reply::Firmware(Firmware { major: 2, minor: 5, patch: 1 }));
        assert_eq!(
            parse_hex("bb ec c8 00 06 00 11 22 33 44 55 74"),
            Reply::Mac(Mac([0x00, 0x11, 0x22, 0x33, 0x44, 0x55]))
        );
        assert_eq!(parse_hex("bb ec c3 00 01 03 6e"), Reply::A2dp(3));
        assert_eq!(parse_hex("bb ec 68 00 01 00 10"), Reply::Decoding(Decoding::Standard));
        assert_eq!(parse_hex("bb ed 13 00 02 00 01 be"), Reply::SubOut(SubOut::Medium));
        assert_eq!(parse_hex("bb ec 7c 00 02 00 00 25"), Reply::Multipoint(false));
        assert_eq!(parse_hex("bb ec 91 00 02 0e 01 49"), Reply::Codec { feature: 0x0e, mode: 1 });
        assert_eq!(parse_hex("bb ec b1 00 01 01 5a"), Reply::PowerSave(true));
        assert_eq!(parse_hex("bb ec d3 00 02 00 00 7c"), Reply::AutoOff(None));
        assert_eq!(parse_hex("bb ec bb 00 02 04 01 69"), Reply::Channel(MasterSide::Right));
        assert_eq!(parse_hex("bb ec 1b 00 02 00 00 c4"), Reply::PowerOnVolume(PowerOnVolume::Range));
    }

    #[test]
    fn custom_eq_from_hardware() {
        let Reply::CustomEq(eq) = parse_hex(
            "bb ec 43 00 26 10 09 00 00 3e 06 01 00 7d 06 02 00 fa 06 03 01 f4 06 04 03 e8 06 \
             05 07 d0 06 06 0f a0 06 07 1f 40 06 08 3e 80 06 bb",
        ) else {
            panic!("not a custom EQ reply")
        };
        assert!(eq.gains.iter().all(|g| *g == EqGain::FLAT));
        assert_eq!(eq.label, None);
    }

    #[test]
    fn power_on_volume_setter_echoes_the_value() {
        // Hardware 2026-12-05: `aa ec 1c 00 02 00 01` is answered with this echo.
        assert_eq!(parse_hex("bb ec 1c 00 02 00 01 c6"), Reply::PowerOnVolume(PowerOnVolume::Restore));
        assert_eq!(parse_hex("bb ec 1c 00 02 00 00 c5"), Reply::PowerOnVolume(PowerOnVolume::Range));
    }

    #[test]
    fn paired_device_results_from_hardware() {
        let status = |hex| match parse_hex(hex) {
            Reply::PairedDeviceResult { mac: None, status } => status,
            other => panic!("{other:?}"),
        };
        assert_eq!(status("bb ec ae 00 01 02 58"), PairedStatus::Pending);
        assert_eq!(status("bb ec ae 00 01 01 57"), PairedStatus::Done);
        assert_eq!(status("bb ec ae 00 01 04 5a"), PairedStatus::MultipointOff);
        assert_eq!(status("bb ec af 00 01 01 58"), PairedStatus::Done);
    }

    #[test]
    fn pairing_record_from_hardware() {
        let Reply::PairingRecord(record) = parse_hex("bb ec ad 00 0d 02 00 0a 54 65 73 74 66 55 44 33 22 11 72") else {
            panic!("not a pairing record")
        };
        assert_eq!(record.max_connections, 2);
        assert_eq!(record.devices.len(), 1);
        assert_eq!(record.devices[0].name, "Test");
        assert_eq!(record.devices[0].mac, Mac([0x66, 0x55, 0x44, 0x33, 0x22, 0x11]));
    }

    #[test]
    fn capabilities_reply() {
        let r = parse_hex(
            "bb ec d8 00 1d 00 00 01 04 01 01 00 00 00 02 01 01 0a 48 00 00 00 20 00 03 84 20 41 91 00 00 20 00 10 c2",
        );
        let Reply::Capabilities(c) = r else { panic!("not capabilities") };
        assert!(c.channel_setting());
    }

    #[test]
    fn acks() {
        let f = Frame { header: Header::Ack, app: AppCode::Ec, opcode: 0xD1, payload: vec![1] };
        assert_eq!(Reply::parse(&f), Ok(Reply::Ack { app: AppCode::Ec, opcode: 0xD1, ok: true }));
        let f = Frame { header: Header::Reply, app: AppCode::Ec, opcode: 0x62, payload: vec![1] };
        assert_eq!(Reply::parse(&f), Ok(Reply::Ack { app: AppCode::Ec, opcode: 0x62, ok: true }));
    }

    #[test]
    fn malformed_payloads_are_errors_not_panics() {
        let f = Frame { header: Header::Reply, app: AppCode::Ec, opcode: 0x66, payload: vec![1] };
        assert!(matches!(Reply::parse(&f), Err(ReplyError::BadLength { .. })));
        let f = Frame { header: Header::Reply, app: AppCode::Ec, opcode: 0x61, payload: vec![0x1d, 0x09] };
        assert!(matches!(Reply::parse(&f), Err(ReplyError::UnknownValue { .. })));
        let f = Frame { header: Header::Reply, app: AppCode::Ec, opcode: 0xAD, payload: vec![2, 0, 0x0a, 0x41] };
        assert!(Reply::parse(&f).is_err());
    }

    #[test]
    fn unknown_opcode_is_preserved() {
        let f = Frame { header: Header::Reply, app: AppCode::Ec, opcode: 0xF2, payload: vec![] };
        assert_eq!(Reply::parse(&f), Ok(Reply::Unknown(f)));
    }
}
