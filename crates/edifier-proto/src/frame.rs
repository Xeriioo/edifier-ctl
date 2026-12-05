//! Framing: `<header> <app> <opcode> <len:u16 BE> <payload…> <checksum>`.

use thiserror::Error;

/// Header + app + opcode + length + checksum.
pub const OVERHEAD: usize = 6;

/// Largest payload the decoder accepts before treating the length field as garbage.
/// Real M90 replies stay under 64 bytes; this leaves room without letting a corrupt
/// length stall the stream.
pub const MAX_PAYLOAD: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Header {
    /// `AA`: host → speaker.
    Request,
    /// `BB`: speaker → host, query reply or unsolicited state change.
    Reply,
    /// `CC`: speaker → host, acknowledgement of some setters.
    Ack,
}

impl Header {
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Request => 0xAA,
            Self::Reply => 0xBB,
            Self::Ack => 0xCC,
        }
    }

    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            0xAA => Some(Self::Request),
            0xBB => Some(Self::Reply),
            0xCC => Some(Self::Ack),
            _ => None,
        }
    }
}

/// Command set selector ("application code").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppCode {
    /// `EC`: main command set.
    Ec,
    /// `ED`: extended set (Sub Out, …).
    Ed,
}

impl AppCode {
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Ec => 0xEC,
            Self::Ed => 0xED,
        }
    }

    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            0xEC => Some(Self::Ec),
            0xED => Some(Self::Ed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub header: Header,
    pub app: AppCode,
    pub opcode: u8,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FrameError {
    #[error("frame too short: {len} bytes")]
    TooShort { len: usize },
    #[error("unknown header byte {0:#04x}")]
    BadHeader(u8),
    #[error("unknown application code {0:#04x}")]
    BadAppCode(u8),
    #[error("declared payload length {declared} does not match the {actual} bytes received")]
    LengthMismatch { declared: usize, actual: usize },
    #[error("payload of {0} bytes exceeds the protocol limit")]
    PayloadTooLarge(usize),
    #[error("checksum mismatch: computed {computed:#04x}, frame says {found:#04x}")]
    BadChecksum { computed: u8, found: u8 },
}

/// Low byte of the sum of every byte.
pub fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, b| acc.wrapping_add(*b))
}

fn xor_in_place(payload: &mut [u8], key: Option<u8>) {
    if let Some(key) = key {
        for b in payload {
            *b ^= key;
        }
    }
}

impl Frame {
    pub fn request(app: AppCode, opcode: u8, payload: impl Into<Vec<u8>>) -> Self {
        Self { header: Header::Request, app, opcode, payload: payload.into() }
    }

    /// Key used to match a reply to the request that caused it.
    pub const fn key(&self) -> (AppCode, u8) {
        (self.app, self.opcode)
    }

    /// Serialises the frame. `xor` obfuscates the payload when the speaker asked for it.
    ///
    /// # Errors
    /// [`FrameError::PayloadTooLarge`] if the payload cannot be described by the length field.
    pub fn encode(&self, xor: Option<u8>) -> Result<Vec<u8>, FrameError> {
        let len = self.payload.len();
        if len > MAX_PAYLOAD {
            return Err(FrameError::PayloadTooLarge(len));
        }
        let len16 = u16::try_from(len).map_err(|_| FrameError::PayloadTooLarge(len))?;
        let mut out = Vec::with_capacity(len + OVERHEAD);
        out.extend_from_slice(&[self.header.to_byte(), self.app.to_byte(), self.opcode]);
        out.extend_from_slice(&len16.to_be_bytes());
        let start = out.len();
        out.extend_from_slice(&self.payload);
        xor_in_place(&mut out[start..], xor);
        out.push(checksum(&out));
        Ok(out)
    }

    /// Parses exactly one complete frame.
    ///
    /// # Errors
    /// Any [`FrameError`] describing why the bytes are not a valid frame.
    pub fn decode(bytes: &[u8], xor: Option<u8>) -> Result<Self, FrameError> {
        if bytes.len() < OVERHEAD {
            return Err(FrameError::TooShort { len: bytes.len() });
        }
        let header = Header::from_byte(bytes[0]).ok_or(FrameError::BadHeader(bytes[0]))?;
        let app = AppCode::from_byte(bytes[1]).ok_or(FrameError::BadAppCode(bytes[1]))?;
        let declared = usize::from(u16::from_be_bytes([bytes[3], bytes[4]]));
        if declared > MAX_PAYLOAD {
            return Err(FrameError::PayloadTooLarge(declared));
        }
        let actual = bytes.len() - OVERHEAD;
        if declared != actual {
            return Err(FrameError::LengthMismatch { declared, actual });
        }
        let (body, found) = bytes.split_at(bytes.len() - 1);
        let computed = checksum(body);
        if computed != found[0] {
            return Err(FrameError::BadChecksum { computed, found: found[0] });
        }
        let mut payload = body[5..].to_vec();
        xor_in_place(&mut payload, xor);
        Ok(Self { header, app, opcode: bytes[2], payload })
    }
}

/// Reassembles frames from a byte stream.
///
/// BLE notifications usually carry one frame each, but nothing guarantees it: a notification can
/// hold several frames, or a frame can be split across notifications. Corrupt input is reported
/// once and skipped byte by byte until the stream is back in sync.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
    xor: Option<u8>,
}

impl FrameDecoder {
    pub fn new(xor: Option<u8>) -> Self {
        Self { buf: Vec::new(), xor }
    }

    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// Bytes waiting for the rest of a frame.
    pub fn pending(&self) -> usize {
        self.buf.len()
    }

    /// Returns the next frame, an error for skipped garbage, or `None` when more bytes are needed.
    pub fn next_frame(&mut self) -> Option<Result<Frame, FrameError>> {
        let first = *self.buf.first()?;
        if Header::from_byte(first).is_none() {
            // Drop everything up to the next plausible header in one go.
            let skip = self.buf.iter().position(|b| Header::from_byte(*b).is_some()).unwrap_or(self.buf.len());
            self.buf.drain(..skip);
            return Some(Err(FrameError::BadHeader(first)));
        }
        if self.buf.len() < OVERHEAD {
            return None;
        }
        if AppCode::from_byte(self.buf[1]).is_none() {
            let bad = self.buf[1];
            self.buf.remove(0);
            return Some(Err(FrameError::BadAppCode(bad)));
        }
        let declared = usize::from(u16::from_be_bytes([self.buf[3], self.buf[4]]));
        if declared > MAX_PAYLOAD {
            self.buf.remove(0);
            return Some(Err(FrameError::PayloadTooLarge(declared)));
        }
        let total = declared + OVERHEAD;
        if self.buf.len() < total {
            return None;
        }
        let result = Frame::decode(&self.buf[..total], self.xor);
        if result.is_ok() {
            self.buf.drain(..total);
        } else {
            self.buf.remove(0);
        }
        Some(result)
    }
}

impl Iterator for FrameDecoder {
    type Item = Result<Frame, FrameError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_frame()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    #[test]
    fn encodes_documented_requests() {
        let q = Frame::request(AppCode::Ec, 0x66, []);
        assert_eq!(q.encode(None).unwrap(), hex("aa ec 66 00 00 fc"));
        let off = Frame::request(AppCode::Ec, 0xD1, [0x00, 0x0F]);
        assert_eq!(off.encode(None).unwrap(), hex("aa ec d1 00 02 00 0f 78"));
        let sub = Frame::request(AppCode::Ed, 0x13, []);
        assert_eq!(sub.encode(None).unwrap(), hex("aa ed 13 00 00 aa"));
    }

    #[test]
    fn decodes_captured_reply() {
        let f = Frame::decode(&hex("bb ec 66 00 02 32 14 55"), None).unwrap();
        assert_eq!(f.header, Header::Reply);
        assert_eq!(f.key(), (AppCode::Ec, 0x66));
        assert_eq!(f.payload, [0x32, 0x14]);
    }

    #[test]
    fn rejects_bad_checksum() {
        let err = Frame::decode(&hex("bb ec 66 00 02 32 14 56"), None).unwrap_err();
        assert_eq!(err, FrameError::BadChecksum { computed: 0x55, found: 0x56 });
    }

    #[test]
    fn xor_round_trip_changes_wire_bytes_only() {
        let f = Frame::request(AppCode::Ec, 0x67, [0x14]);
        let wire = f.encode(Some(0xA5)).unwrap();
        assert_eq!(wire[5], 0x14 ^ 0xA5);
        let mut back = Frame::decode(&wire, Some(0xA5)).unwrap();
        back.header = Header::Request;
        assert_eq!(back, f);
    }

    #[test]
    fn decoder_handles_split_and_concatenated_frames() {
        let mut d = FrameDecoder::default();
        let stream = hex("bb ec 66 00 02 32 15 56 bb ec 61 00 02 1d 04 2b");
        d.push(&stream[..3]);
        assert!(d.next_frame().is_none());
        d.push(&stream[3..]);
        assert_eq!(d.next_frame().unwrap().unwrap().opcode, 0x66);
        assert_eq!(d.next_frame().unwrap().unwrap().payload, [0x1d, 0x04]);
        assert!(d.next_frame().is_none());
        assert_eq!(d.pending(), 0);
    }

    #[test]
    fn decoder_resyncs_after_garbage() {
        let mut d = FrameDecoder::default();
        d.push(&hex("00 11 22 bb ec 68 00 01 00 10"));
        assert!(matches!(d.next_frame(), Some(Err(FrameError::BadHeader(0x00)))));
        assert_eq!(d.next_frame().unwrap().unwrap().opcode, 0x68);
    }

    #[test]
    fn decoder_resyncs_after_corrupt_frame() {
        let mut d = FrameDecoder::default();
        // Corrupt checksum, then a good frame.
        d.push(&hex("bb ec 68 00 01 00 11 bb ec d5 00 01 00 7d"));
        let results: Vec<_> = d.by_ref().collect();
        assert!(results.iter().any(Result::is_err));
        assert_eq!(results.last().unwrap().as_ref().unwrap().opcode, 0xD5);
    }
}
