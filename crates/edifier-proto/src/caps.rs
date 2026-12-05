//! Capability bitmap returned by `EC D8`, decoded like `lib_connect/model/D8Bean` in ConneX.
//!
//! The UI is meant to be capability-driven: a control is shown only if the speaker says it
//! supports the matching command.

/// Raw `D8` payload with typed accessors. Missing trailing bytes read as "unsupported".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Capabilities {
    raw: Vec<u8>,
}

impl Capabilities {
    pub fn from_payload(payload: &[u8]) -> Self {
        Self { raw: payload.to_vec() }
    }

    pub fn raw(&self) -> &[u8] {
        &self.raw
    }

    fn byte(&self, index: usize) -> u8 {
        self.raw.get(index).copied().unwrap_or(0)
    }

    fn bit(&self, index: usize, bit: u8) -> bool {
        (self.byte(index) >> bit) & 1 == 1
    }

    pub fn battery(&self) -> bool {
        self.byte(1) != 0
    }
    pub fn name_query(&self) -> bool {
        self.byte(2) == 1
    }
    /// Maximum UTF-8 bytes accepted by the rename command, `None` if renaming is unsupported.
    pub fn name_max_len(&self) -> Option<usize> {
        match self.byte(3) {
            1 => Some(24),
            2 => Some(30),
            3 => Some(29),
            4 => Some(35),
            _ => None,
        }
    }
    pub fn mac_query(&self) -> bool {
        self.byte(4) == 1
    }
    pub fn firmware_query(&self) -> bool {
        self.byte(5) == 1
    }
    pub fn a2dp_disconnect(&self) -> bool {
        self.byte(6) == 1
    }
    pub fn bluetooth_repair(&self) -> bool {
        self.byte(7) == 1
    }
    pub fn auto_off_without_audio(&self) -> bool {
        self.byte(8) == 1
    }
    pub fn timed_power_off(&self) -> bool {
        self.byte(9) > 0
    }
    pub fn power_off(&self) -> bool {
        self.byte(10) == 1
    }
    pub fn ble_ota(&self) -> bool {
        self.bit(12, 1) || self.bit(12, 3)
    }
    /// EQ profile id (`0x48` on the M90), which selects presets and the custom-EQ layout.
    pub fn eq_profile(&self) -> Option<u8> {
        Some(self.byte(13)).filter(|p| *p > 0)
    }
    pub fn led(&self) -> bool {
        self.bit(17, 0)
    }
    pub fn prompt_tone_switch(&self) -> bool {
        self.bit(17, 1)
    }
    pub fn prompt_tone_volume(&self) -> bool {
        self.bit(17, 4)
    }
    pub fn factory_reset(&self) -> bool {
        self.bit(17, 5)
    }
    pub fn ldac(&self) -> bool {
        self.bit(18, 2)
    }
    pub fn input_source(&self) -> bool {
        self.bit(19, 0)
    }
    pub fn volume(&self) -> bool {
        self.bit(19, 1)
    }
    pub fn prompt_tone_settings(&self) -> bool {
        self.bit(20, 1)
    }
    pub fn hi_res_status(&self) -> bool {
        self.bit(20, 2)
    }
    pub fn multipoint(&self) -> bool {
        self.bit(20, 7)
    }
    pub fn smart_light(&self) -> bool {
        self.bit(21, 4)
    }
    pub fn beep_set(&self) -> bool {
        self.bit(21, 5)
    }
    pub fn hd_audio_codec(&self) -> bool {
        self.bit(22, 0)
    }
    pub fn pairing_record(&self) -> bool {
        self.bit(22, 6)
    }
    pub fn power_saving(&self) -> bool {
        self.bit(23, 0)
    }
    pub fn line_hi_res(&self) -> bool {
        self.bit(23, 4)
    }
    pub fn channel_setting(&self) -> bool {
        self.bit(23, 7)
    }
    pub fn power_on_volume_memory(&self) -> bool {
        self.bit(26, 5)
    }
    pub fn device_blocklist(&self) -> bool {
        self.bit(28, 1)
    }
    pub fn sub_out(&self) -> bool {
        self.bit(28, 4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `EC D8` payload captured on an M90 running firmware 2.5.1.
    const M90: [u8; 29] = [
        0x00, 0x00, 0x01, 0x04, 0x01, 0x01, 0x00, 0x00, 0x00, 0x02, 0x01, 0x01, 0x0a, 0x48, 0x00, 0x00, 0x00, 0x20,
        0x00, 0x03, 0x84, 0x20, 0x41, 0x91, 0x00, 0x00, 0x20, 0x00, 0x10,
    ];

    #[test]
    fn decodes_m90() {
        let c = Capabilities::from_payload(&M90);
        assert!(!c.battery());
        assert_eq!(c.name_max_len(), Some(35));
        assert_eq!(c.eq_profile(), Some(0x48));
        assert!(c.input_source() && c.volume());
        assert!(c.multipoint() && c.hi_res_status());
        assert!(c.pairing_record() && c.channel_setting() && c.power_on_volume_memory());
        assert!(c.power_saving() && c.sub_out() && c.timed_power_off() && c.power_off());
        assert!(c.factory_reset() && c.hd_audio_codec());
        assert!(!c.led() && !c.ldac() && !c.auto_off_without_audio() && !c.bluetooth_repair());
        assert!(!c.device_blocklist() && !c.smart_light());
    }

    #[test]
    fn short_payload_means_unsupported() {
        let c = Capabilities::from_payload(&[0, 0, 1]);
        assert!(c.name_query());
        assert!(!c.sub_out());
        assert_eq!(c.eq_profile(), None);
    }
}
