//! Wire protocol of Edifier speakers driven by the EDIFIER ConneX app, starting with the M90.
//!
//! This crate is pure: it turns typed [`Command`]s into bytes and bytes into typed [`Reply`]s.
//! Transport (BLE), timing and state live in other crates.
//!
//! The protocol reference with sources and hardware status is `docs/PROTOCOL-M90.md`.

pub mod caps;
pub mod command;
pub mod frame;
pub mod model;
pub mod reply;

pub use caps::Capabilities;
pub use command::{Command, CommandError};
pub use frame::{AppCode, Frame, FrameDecoder, FrameError, Header};
pub use reply::{Reply, ReplyError};

/// GATT UUIDs and advertising constants for the M90.
pub mod gatt {
    /// 16-bit UUID advertised by the speaker, used to find it while scanning.
    pub const M90_ADVERTISED_SERVICE: &str = "00004503-0000-1000-8000-00805f9b34fb";
    /// Control service.
    pub const M90_SERVICE: &str = "48094503-1a48-11e9-ab14-d663bd873d93";
    /// Speaker → host notifications.
    pub const NOTIFY_CHARACTERISTIC: &str = "48090001-1a48-11e9-ab14-d663bd873d93";
    /// Host → speaker writes (write-without-response supported).
    pub const WRITE_CHARACTERISTIC: &str = "48090002-1a48-11e9-ab14-d663bd873d93";
    /// Bluetooth SIG company identifier used in Edifier manufacturer data.
    pub const EDIFIER_COMPANY_ID: u16 = 0x07E0;
}

/// Payload obfuscation key used when the advertisement announces encryption code `0x10`.
pub const XOR_KEY: u8 = 0xA5;

/// What the speaker announces in its manufacturer-specific advertising data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvertisedInfo {
    /// Bluetooth Classic address of the audio side.
    pub classic_mac: [u8; 6],
    pub protocol_version: u8,
    /// `Some(key)` when payloads are XOR-obfuscated.
    pub xor_key: Option<u8>,
}

impl AdvertisedInfo {
    /// Parses the manufacturer data value (company ID already stripped), for example
    /// `00 11 22 33 44 55 02 00`. The last byte is the encryption code and the one before it the
    /// protocol version, as in the ConneX app.
    pub fn parse(data: &[u8]) -> Option<Self> {
        let [mac @ .., version, encryption] = data else { return None };
        let classic_mac: [u8; 6] = mac.get(..6)?.try_into().ok()?;
        Some(Self { classic_mac, protocol_version: *version, xor_key: (*encryption == 0x10).then_some(XOR_KEY) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_m90_advertisement() {
        let info = AdvertisedInfo::parse(&[0x6c, 0x16, 0x29, 0x82, 0x63, 0xb6, 0x02, 0x00]).unwrap();
        assert_eq!(info.classic_mac, [0x6c, 0x16, 0x29, 0x82, 0x63, 0xb6]);
        assert_eq!(info.protocol_version, 2);
        assert_eq!(info.xor_key, None);
    }

    #[test]
    fn encryption_code_enables_xor() {
        let info = AdvertisedInfo::parse(&[0, 0, 0, 0, 0, 0, 0x02, 0x10]).unwrap();
        assert_eq!(info.xor_key, Some(XOR_KEY));
    }

    #[test]
    fn short_advertisement_is_rejected() {
        assert_eq!(AdvertisedInfo::parse(&[1, 2, 3]), None);
    }
}
