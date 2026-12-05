//! Property tests: encoding never panics, decoding arbitrary bytes never panics, and frames
//! survive a round trip with or without payload obfuscation.

use edifier_proto::frame::MAX_PAYLOAD;
use edifier_proto::{AppCode, Frame, FrameDecoder, Header, Reply};
use proptest::prelude::*;

fn header() -> impl Strategy<Value = Header> {
    prop_oneof![Just(Header::Request), Just(Header::Reply), Just(Header::Ack)]
}

fn app() -> impl Strategy<Value = AppCode> {
    prop_oneof![Just(AppCode::Ec), Just(AppCode::Ed)]
}

fn frame() -> impl Strategy<Value = Frame> {
    (header(), app(), any::<u8>(), prop::collection::vec(any::<u8>(), 0..64))
        .prop_map(|(header, app, opcode, payload)| Frame { header, app, opcode, payload })
}

proptest! {
    #[test]
    fn frame_round_trip(f in frame(), xor in prop::option::of(any::<u8>())) {
        let wire = f.encode(xor).unwrap();
        prop_assert_eq!(Frame::decode(&wire, xor).unwrap(), f);
    }

    #[test]
    fn stream_of_frames_round_trips_in_any_chunking(
        frames in prop::collection::vec(frame(), 1..8),
        chunk in 1usize..16,
    ) {
        let wire: Vec<u8> = frames.iter().flat_map(|f| f.encode(None).unwrap()).collect();
        let mut decoder = FrameDecoder::default();
        let mut out = Vec::new();
        for part in wire.chunks(chunk) {
            decoder.push(part);
            while let Some(r) = decoder.next_frame() {
                out.push(r.unwrap());
            }
        }
        prop_assert_eq!(out, frames);
        prop_assert_eq!(decoder.pending(), 0);
    }

    #[test]
    fn arbitrary_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        let mut decoder = FrameDecoder::default();
        decoder.push(&bytes);
        for frame in decoder.by_ref().flatten() {
            let _ = Reply::parse(&frame);
        }
        prop_assert!(decoder.pending() < bytes.len().max(1) + MAX_PAYLOAD);
    }
}
