//! Task 6.1: structured malformed input. Every decoder answers with an error, never a panic,
//! and never allocates from a length it has not checked. A fixed-seed generator keeps the
//! cases reproducible without a fuzzing dependency.

use sharescreen_protocol::codec::*;
use sharescreen_protocol::error::ProtocolError;
use sharescreen_protocol::frames::*;

/// xorshift64*: small, deterministic and good enough to vary inputs.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

fn hello() -> Envelope {
    Envelope {
        protocol: PROTOCOL_CURRENT,
        session_id: 7,
        generation: 2,
        seq: 9,
        payload: ControlMsg::Hello {
            roles: None,
            input_target: None,
            network_diagnostics: false,
            public_id: "fp".into(),
            app_version: "0.15.0".into(),
            platform: Some("macos".into()),
            display_name: Some("書房 Mac".into()),
            features: vec!["large-files".into()],
        },
    }
}

#[test]
fn length_prefix_is_checked_before_anything_is_read() {
    for len in [MAX_FRAME as u32 + 1, u32::MAX, 0x8000_0000] {
        let mut wire = len.to_le_bytes().to_vec();
        wire.extend_from_slice(b"{}");
        assert!(matches!(
            split_frame(&wire),
            Err(ProtocolError::TooLarge { .. })
        ));
        assert!(decode_wire(&wire).is_err());
    }
    // Short buffers wait for more bytes; a frame cut short is reported as truncated.
    for n in 0..LEN_PREFIX {
        assert!(matches!(split_frame(&vec![1; n]), Ok(None)));
    }
    let wire = encode(&hello()).unwrap();
    for cut in 0..wire.len() {
        assert!(matches!(split_frame(&wire[..cut]), Ok(None)));
        assert!(matches!(
            decode_wire(&wire[..cut]),
            Err(ProtocolError::Truncated)
        ));
    }
    assert!(matches!(split_frame(&wire), Ok(Some(_))));
}

#[test]
fn random_and_mutated_frames_never_panic() {
    let mut rng = Rng(0x5EED_0015);
    let good = encode(&hello()).unwrap();
    let body = good[LEN_PREFIX..].to_vec();
    for round in 0..20_000 {
        let mut wire = match round % 4 {
            0 => {
                let n = rng.below(64);
                rng.bytes(n)
            }
            1 => {
                // Bit flips in a valid frame.
                let mut w = good.clone();
                for _ in 0..1 + rng.below(4) {
                    let at = rng.below(w.len());
                    w[at] ^= 1 << rng.below(8);
                }
                w
            }
            2 => {
                // A valid prefix with random bytes after it.
                let mut w = good[..rng.below(good.len())].to_vec();
                let n = rng.below(32);
                w.extend(rng.bytes(n));
                w
            }
            _ => {
                // A body spliced from itself: duplicated or dropped spans.
                let mut b = body.clone();
                let at = rng.below(b.len());
                let span = rng.below(b.len() - at).min(16);
                if rng.below(2) == 0 {
                    b.drain(at..at + span);
                } else {
                    let copy = b[at..at + span].to_vec();
                    b.splice(at..at, copy);
                }
                let mut w = (b.len() as u32).to_le_bytes().to_vec();
                w.extend(b);
                w
            }
        };
        if let Ok(Some(frame)) = split_frame(&wire) {
            assert!(frame.len() <= MAX_FRAME);
        }
        let _ = decode_wire(&wire);
        wire.truncate(wire.len().min(MAX_FRAME));
        let _ = decode(&wire);
        let _ = decode_video(&wire);
    }
}

#[test]
fn invalid_utf8_deep_nesting_and_extreme_numbers_are_errors() {
    // Invalid UTF-8 inside a string value.
    let mut bad = br#"{"protocol":[1,0],"session_id":1,"generation":1,"seq":1,"payload":{"type":"Hello","public_id":""#.to_vec();
    bad.extend_from_slice(&[0xC3, 0x28, 0xFF, 0xFE]);
    bad.extend_from_slice(br#""}}"#);
    assert!(decode(&bad).is_err());
    assert!(decode_video(&bad).is_err());
    // Nesting past serde_json's recursion limit fails cleanly instead of overflowing the stack.
    let deep = format!(
        "{}{}",
        "[".repeat(MAX_FRAME / 2 - 1),
        "]".repeat(MAX_FRAME / 2 - 1)
    );
    assert!(decode(deep.as_bytes()).is_err());
    let deep_object = "{\"a\":".repeat(3000) + "1" + &"}".repeat(3000);
    assert!(decode(deep_object.as_bytes()).is_err());
    // Numbers out of range for their fields.
    for number in ["18446744073709551616", "-1", "1e400", "NaN"] {
        let text = format!(
            r#"{{"protocol":[1,0],"session_id":{number},"generation":1,"seq":1,"payload":{{"type":"Heartbeat"}}}}"#
        );
        assert!(decode(text.as_bytes()).is_err(), "{number}");
    }
    // A body over the limit is refused before parsing.
    assert!(matches!(
        decode(&vec![b' '; MAX_FRAME + 1]),
        Err(ProtocolError::TooLarge { .. })
    ));
    assert!(matches!(
        decode_video(&vec![b' '; MAX_FRAME_VIDEO + 1]),
        Err(ProtocolError::TooLarge { .. })
    ));
}

#[test]
fn extreme_video_sizes_and_rates_are_refused() {
    let caps = VideoCapabilities::new(&["h264"], (3840, 2160, 60), &["full"]).with_any_aspect();
    let mut rng = Rng(0x51CE);
    let edges = [
        0,
        1,
        479,
        480,
        4096,
        4097,
        3840,
        2160,
        65_535,
        65_536,
        u32::MAX,
    ];
    for _ in 0..20_000 {
        let pick = |rng: &mut Rng| {
            if rng.below(2) == 0 {
                edges[rng.below(edges.len())]
            } else {
                rng.next() as u32 % 8192
            }
        };
        let (w, h, fps) = (
            pick(&mut rng),
            pick(&mut rng),
            [0, 1, 30, 60, 61, 240, u32::MAX][rng.below(7)],
        );
        if caps.allows("h264", w, h, fps) {
            assert!(w <= 3840 && h <= 2160 && fps <= 60 && w > 0 && h > 0);
            assert!(u64::from(w) * u64::from(h) <= 3840 * 2160);
        }
        if free_size(w, h) {
            assert!((480..=4096).contains(&w) && (480..=4096).contains(&h));
        }
        assert!(!caps.allows("h265", w, h, fps));
    }
}

#[test]
fn display_names_and_platforms_reject_garbage() {
    let mut rng = Rng(0xD15F);
    for _ in 0..5_000 {
        let raw: String = (0..rng.below(200))
            .map(|_| char::from_u32(rng.next() as u32 % 0x11_0000).unwrap_or('\u{FFFD}'))
            .collect();
        if let Some(name) = display_name(&raw) {
            assert!(name.chars().count() <= MAX_DISPLAY_NAME);
            assert!(!name
                .chars()
                .any(|c| c.is_control() || ('\u{202A}'..='\u{202E}').contains(&c)));
            assert_eq!(name, name.trim());
        }
        assert!(
            known_platform(Some(&raw)).is_none() || ["macos", "windows"].contains(&raw.as_str())
        );
    }
}
