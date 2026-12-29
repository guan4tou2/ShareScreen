//! 協定測試：版本／長度／序號／base64 roundtrip／未知型別。

use serde::{Deserialize, Serialize};
use sharescreen_protocol::codec::*;
use sharescreen_protocol::error::ProtocolError;
use sharescreen_protocol::frames::*;
use sharescreen_protocol::seq::Seq;

fn hello_env(seq: u64) -> Envelope {
    Envelope {
        protocol: PROTOCOL_CURRENT,
        session_id: 1,
        generation: 1,
        seq,
        payload: ControlMsg::Hello {
            roles: None,
            input_target: None,
            network_diagnostics: false,
            public_id: "fp-secret".into(),
            app_version: "0.1.0".into(),
            platform: None,
            display_name: None,
            features: Vec::new(),
        },
    }
}

#[test]
fn encode_decode_roundtrip() {
    let frame = encode(&hello_env(3)).unwrap();
    let env = decode_wire(&frame).unwrap();
    assert_eq!(env.seq, 3);
    assert!(matches!(env.payload, ControlMsg::Hello { .. }));
}

#[test]
fn rejects_bad_protocol_version() {
    let mut env = hello_env(1);
    env.protocol = (1, 0);
    assert!(matches!(
        encode(&env),
        Err(ProtocolError::VersionMismatch { .. })
    ));
    // encode 後攔截：直接 decode 偽造協調幀
    let raw = br#"{"protocol":[9,9],"session_id":1,"generation":1,"seq":1,"type":"hello","body":{"public_id":"x","app_version":"0.1.0"}}"#;
    assert!(matches!(
        decode(raw),
        Err(ProtocolError::VersionMismatch { .. })
    ));
}

#[test]
fn rejects_oversized() {
    // 湊出帶錯誤大長度前綴的 frame
    let big: Vec<u8> = {
        let mut env = hello_env(1);
        env.payload = ControlMsg::Error {
            code: "big".into(),
            message: "z".repeat(30_000),
        };
        let b = serde_json::to_vec(&env).unwrap();
        assert!(b.len() > MAX_FRAME);
        let mut out = (b.len() as u32).to_le_bytes().to_vec();
        out.extend_from_slice(&b);
        out
    };
    let r = decode_wire(&big);
    assert!(matches!(r, Err(ProtocolError::TooLarge { .. })));
}

#[test]
fn seq_rejects_replay() {
    let mut s = Seq::new();
    assert!(s.accept(1).is_ok());
    assert!(s.accept(5).is_ok());
    // 重播 5
    assert!(matches!(
        s.accept(5),
        Err(ProtocolError::Sequence { got: 5, last: 5 })
    ));
    // 倒退
    assert!(matches!(s.accept(2), Err(ProtocolError::Sequence { .. })));
}

#[test]
fn base64_roundtrip() {
    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct T {
        #[serde(with = "sharescreen_protocol::frames::serde_bytes_base64")]
        data: Vec<u8>,
    }
    let payloads: Vec<Vec<u8>> = vec![
        vec![],
        vec![0u8],
        (0..255u8).cycle().take(1024).collect(),
        rand_bytes(67),
        rand_bytes(1024),
    ];
    for p in payloads {
        let t = T { data: p.clone() };
        let json = serde_json::to_string(&t).unwrap();
        let back: T = serde_json::from_str(&json).unwrap();
        assert_eq!(back.data, p);
    }
}

fn rand_bytes(n: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(n);
    let mut x: u64 = 0x8badf00d;
    for _ in 0..n {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.push((x >> 33) as u8);
    }
    out
}

#[test]
fn video_frame_roundtrip_and_limits() {
    let frame_data = rand_bytes(128);
    let msg = VideoMsg {
        protocol: PROTOCOL_CURRENT,
        session_id: 1,
        generation: 2,
        frame: VideoFrame {
            frame_id: 10,
            timestamp_ms: 12345,
            codec: CodecConfig::H264,
            keyframe: true,
            codec_configuration: Some(vec![0x67, 0x64, 0x00]),
            data: frame_data,
        },
    };
    let bytes = encode_video(&msg).unwrap();
    let back = decode_video(&bytes).unwrap();
    assert!(back.frame.keyframe);
    assert_eq!(back.frame.data, msg.frame.data);
}

#[test]
fn unknown_frame_kind_is_rejected() {
    // 修改 payload 的 type 成未知字串
    let raw = br#"{"protocol":[0,1],"session_id":1,"generation":1,"seq":1,"type":"exploit","body":{"x":1}}"#;
    let r: Result<Envelope, _> = serde_json::from_slice(raw);
    assert!(r.is_err(), "未知 type 應在 serde 標籤層拒絕");
}

#[test]
fn all_documented_types_serialize() {
    let msg: Vec<ControlMsg> = vec![
        ControlMsg::Hello {
            roles: None,
            input_target: None,
            network_diagnostics: false,
            public_id: "a".into(),
            app_version: "b".into(),
            platform: None,
            display_name: None,
            features: Vec::new(),
        },
        ControlMsg::Capabilities(Capabilities {
            network_diagnostics: false,
            network: None,
            max_protocol: PROTOCOL_CURRENT,
            codecs: vec![CodecConfig::H264],
            fullscreen_receiver: true,
            virtual_display: true,
            accessibility_granted: true,
            screen_recording_granted: false,
            monitors: Vec::new(),
            clipboard_text: true,
            build: "1766563200-0123456789ab".into(),
            update_receiver: true,
            shared_input: true,
            video: Some(VideoCapabilities::legacy(true, false)),
        }),
        ControlMsg::PrepareMode(PrepareMode {
            width: 1920,
            height: 1080,
            fps: 60,
            receiver_fullscreen: true,
        }),
        ControlMsg::Ready { generation: 3 },
        ControlMsg::CommitMode(CommitMode { generation: 3 }),
        ControlMsg::Abort {
            generation: 3,
            reason: "user-abort".into(),
        },
        ControlMsg::Heartbeat { t_ms: 1000 },
        ControlMsg::Input(InputEvent {
            kind: InputKind::MouseMove { x: -300, y: 0 },
            generation: 3,
            monitor: Some("demo-latitude".into()),
        }),
        ControlMsg::ReleaseAll {
            generation: 3,
            returning_to_mac: false,
        },
        ControlMsg::Error {
            code: "bad".into(),
            message: "msg".into(),
        },
    ];
    for m in msg {
        let env = Envelope {
            protocol: PROTOCOL_CURRENT,
            session_id: 1,
            generation: 3,
            seq: 1,
            payload: m.clone(),
        };
        let bytes = encode(&env).unwrap();
        let back = decode_wire(&bytes).unwrap();
        assert_eq!(back.payload, m);
    }
}

#[test]
fn legacy_fields_default_and_inventory_is_bounded() {
    let raw=br#"{"protocol":[0,1],"session_id":1,"generation":1,"seq":1,"type":"hello","body":{"public_id":"peer","app_version":"old"}}"#;
    assert!(matches!(
        sharescreen_protocol::decode(raw).unwrap().payload,
        ControlMsg::Hello {
            roles: None,
            input_target: None,
            network_diagnostics: false,
            ..
        }
    ));
    let mut report = sharescreen_protocol::NetworkInventory::default();
    report.listeners.push("192.168.1.2:53001".into());
    assert!(report.valid());
    report.listeners.push("0.0.0.0:53001".into());
    assert!(!report.valid());
    report.listeners.pop();
    report.listeners.push("example.com:53001".into());
    assert!(!report.valid());
    report.listeners.pop();
    report.adapters = vec![
        sharescreen_protocol::NetworkAdapter {
            id: "x".into(),
            name: "n".into(),
            kind: "wifi".into(),
            up: true,
            addresses: vec!["192.168.1.2".into()],
            link_speed_bps: None
        };
        17
    ];
    assert!(!report.valid());
}

#[test]
fn return_cursor_flag_is_optional_and_diagnostics_are_bounded() {
    let legacy: ControlMsg =
        serde_json::from_str(r#"{"type":"release-all","body":{"generation":3}}"#).unwrap();
    assert!(matches!(
        legacy,
        ControlMsg::ReleaseAll {
            generation: 3,
            returning_to_mac: false
        }
    ));
    let value = serde_json::to_value(legacy).unwrap();
    assert!(value["body"].get("returning_to_mac").is_none());
    let new: ControlMsg = serde_json::from_str(
        r#"{"type":"release-all","body":{"generation":3,"returning_to_mac":true}}"#,
    )
    .unwrap();
    assert!(matches!(
        new,
        ControlMsg::ReleaseAll {
            returning_to_mac: true,
            ..
        }
    ));
    let sample = sharescreen_protocol::InputStats {
        samples: 120,
        mean_us: 300,
        max_us: 4000,
    };
    assert!(sample.valid());
    assert!(!sharescreen_protocol::InputStats {
        samples: 0,
        ..sample.clone()
    }
    .valid());
    assert!(!sharescreen_protocol::InputStats {
        mean_us: 5000,
        ..sample.clone()
    }
    .valid());
    assert!(!sharescreen_protocol::InputStats {
        max_us: 2_000_001,
        ..sample
    }
    .valid());
}

fn control_env(payload: ControlMsg) -> Envelope {
    Envelope {
        protocol: PROTOCOL_CURRENT,
        session_id: 1,
        generation: 1,
        seq: 9,
        payload,
    }
}

#[test]
fn stream_ready_without_cursor_overlay_is_the_legacy_wire_form() {
    // A receiver that cannot draw the cursor sends exactly what 0.6 receivers sent.
    let legacy = control_env(ControlMsg::StreamReady {
        inter: false,
        profile: None,
        stream_id: 7,
        grant: "aa".into(),
        cursor_overlay: false,
    });
    let frame = encode(&legacy).unwrap();
    let text = String::from_utf8_lossy(&frame[4..]).into_owned();
    assert!(!text.contains("cursor_overlay"), "{text}");
    assert_eq!(decode_wire(&frame).unwrap().payload, legacy.payload);
    // And a new sender reads an old receiver's message as "no overlay".
    let old = text.clone();
    let env: Envelope = serde_json::from_str(&old).unwrap();
    assert!(matches!(
        env.payload,
        ControlMsg::StreamReady {
            cursor_overlay: false,
            ..
        }
    ));
    let announced = control_env(ControlMsg::StreamReady {
        inter: false,
        profile: None,
        stream_id: 7,
        grant: "aa".into(),
        cursor_overlay: true,
    });
    assert_eq!(
        decode_wire(&encode(&announced).unwrap()).unwrap().payload,
        announced.payload
    );
}

#[test]
fn cursor_messages_roundtrip_and_the_largest_picture_fits_one_control_frame() {
    let position = control_env(ControlMsg::StreamCursor {
        stream_id: u64::MAX,
        x: -48,
        y: 1128,
        visible: true,
    });
    assert_eq!(
        decode_wire(&encode(&position).unwrap()).unwrap().payload,
        position.payload
    );
    let picture = control_env(ControlMsg::StreamCursorImage {
        stream_id: u64::MAX,
        width: 48,
        height: 48,
        hot_x: 47,
        hot_y: 47,
        bgra: (0..48 * 48 * 4).map(|i| (i % 251) as u8).collect(),
    });
    let frame = encode(&picture).unwrap();
    assert!(frame.len() <= MAX_FRAME + 4, "{}", frame.len());
    assert_eq!(decode_wire(&frame).unwrap().payload, picture.payload);
}

#[test]
fn clipboard_messages_roundtrip_and_old_agents_announce_no_clipboard() {
    let state = control_env(ControlMsg::ClipboardState { enabled: true });
    assert_eq!(
        decode_wire(&encode(&state).unwrap()).unwrap().payload,
        state.payload
    );
    // The largest chunk, of bytes that are not valid UTF-8 on their own, fits one frame.
    let chunk = control_env(ControlMsg::ClipboardChunk {
        transfer: u64::MAX,
        index: 31,
        count: 32,
        data: vec![0xe5; 8 * 1024],
    });
    let frame = encode(&chunk).unwrap();
    assert!(frame.len() <= MAX_FRAME + 4, "{}", frame.len());
    assert_eq!(decode_wire(&frame).unwrap().payload, chunk.payload);
    // Capabilities from an agent older than clipboard sharing.
    let old: Capabilities = serde_json::from_str(
        r#"{"max_protocol":[0,1],"codecs":[],"fullscreen_receiver":false,"virtual_display":false,"accessibility_granted":false,"screen_recording_granted":false}"#,
    )
    .unwrap();
    assert!(!old.clipboard_text);
}

#[test]
fn update_messages_keep_their_wire_form_and_a_chunk_fits_one_frame() {
    // A newer controller updates an older agent with these, so their JSON must not change.
    let offer = control_env(ControlMsg::UpdateOffer {
        version: "0.14.10".into(),
        build: "1766563200-0123456789ab".into(),
        size: 8_500_000,
        sha256: "ab".repeat(32),
    });
    let text = serde_json::to_string(&offer.payload).unwrap();
    assert!(
        text.starts_with(r#"{"type":"update-offer","body":{"version":"0.14.10","build":"#),
        "{text}"
    );
    assert_eq!(
        serde_json::to_string(&ControlMsg::UpdateRequest { build: "b".into() }).unwrap(),
        r#"{"type":"update-request","body":{"build":"b"}}"#
    );
    let chunk = control_env(ControlMsg::UpdateChunk {
        index: u32::MAX - 1,
        count: u32::MAX,
        data: vec![0xff; 8 * 1024],
    });
    let frame = encode(&chunk).unwrap();
    assert!(frame.len() <= MAX_FRAME + 4, "{}", frame.len());
    assert_eq!(decode_wire(&frame).unwrap().payload, chunk.payload);
    // Capabilities from an agent older than in-app updates.
    let old: Capabilities = serde_json::from_str(
        r#"{"max_protocol":[0,1],"codecs":[],"fullscreen_receiver":false,"virtual_display":false,"accessibility_granted":false,"screen_recording_granted":false}"#,
    )
    .unwrap();
    assert!(!old.update_receiver && old.build.is_empty());
    assert!(!old.shared_input);
}

#[test]
fn hello_platform_is_optional_and_only_known_names_are_accepted() {
    use sharescreen_protocol::frames::known_platform;
    let old = br#"{"protocol":[0,1],"session_id":1,"generation":1,"seq":1,"type":"hello","body":{"public_id":"peer","app_version":"0.14.9"}}"#;
    assert!(matches!(
        sharescreen_protocol::decode(old).unwrap().payload,
        ControlMsg::Hello { platform: None, .. }
    ));
    let new = br#"{"protocol":[0,1],"session_id":1,"generation":1,"seq":1,"type":"hello","body":{"public_id":"peer","app_version":"0.14.11","platform":"macos"}}"#;
    let ControlMsg::Hello { platform, .. } = sharescreen_protocol::decode(new).unwrap().payload
    else {
        panic!("hello expected");
    };
    assert_eq!(known_platform(platform.as_deref()), Some("macos"));
    assert_eq!(known_platform(Some("windows")), Some("windows"));
    assert_eq!(known_platform(Some("<script>")), None);
    assert_eq!(known_platform(None), None);
}

#[test]
fn shared_pointer_messages_keep_their_wire_form() {
    use sharescreen_protocol::SharedInput;
    assert_eq!(
        serde_json::to_string(&ControlMsg::SharedPointer {
            active: true,
            on_peer: false
        })
        .unwrap(),
        r#"{"type":"shared-pointer","body":{"active":true,"on_peer":false}}"#
    );
    assert_eq!(
        serde_json::to_string(&ControlMsg::SharedInput(SharedInput::Move {
            dx: -3,
            dy: 4
        }))
        .unwrap(),
        r#"{"type":"shared-input","body":{"kind":"move","dx":-3,"dy":4}}"#
    );
    let key: ControlMsg = serde_json::from_str(
        r#"{"type":"shared-input","body":{"kind":"key","vk":162,"down":true}}"#,
    )
    .unwrap();
    assert_eq!(
        key,
        ControlMsg::SharedInput(SharedInput::Key {
            vk: 162,
            down: true
        })
    );
}

#[test]
fn video_capabilities_are_optional_and_old_capabilities_still_parse() {
    // A 0.14 agent's Capabilities carry no `video`.
    let old = r#"{"max_protocol":[1,0],"codecs":["h264"],"fullscreen_receiver":true,
        "virtual_display":false,"accessibility_granted":false,"screen_recording_granted":false}"#;
    let caps: Capabilities = serde_json::from_str(old).unwrap();
    assert_eq!(caps.video, None);
    // A new agent's field round-trips, and an old reader ignores it.
    let declared = VideoCapabilities::new(
        &[VIDEO_H264_INTER, VIDEO_HEVC_444],
        (2560, 1440, 60),
        &[RANGE_STUDIO, RANGE_FULL],
    );
    let json = serde_json::to_value(Capabilities {
        video: Some(declared.clone()),
        ..caps.clone()
    })
    .unwrap();
    assert_eq!(json["video"]["codecs"][1], "hevc_444");
    let back: Capabilities = serde_json::from_value(json).unwrap();
    assert_eq!(back.video, Some(declared));
    assert!(serde_json::to_value(&caps).unwrap().get("video").is_none());
}

#[test]
fn video_capabilities_allow_only_declared_formats_within_limits() {
    let windows = VideoCapabilities::legacy(true, false);
    assert!(windows.allows(VIDEO_HEVC_INTER, 3840, 2160, 60));
    assert!(!windows.allows(VIDEO_HEVC_444, 1920, 1080, 30));
    assert!(!windows.allows(VIDEO_H264_INTER, 5120, 2880, 60));
    // A different release before 0.15 rejected ordered streams: only key frames are left.
    let other = VideoCapabilities::legacy(false, false);
    assert!(other.allows(VIDEO_H264_INTRA, 1920, 1080, 30));
    assert!(!other.allows(VIDEO_H264_INTER, 1920, 1080, 30));
    let mac = VideoCapabilities::legacy(true, true);
    assert!(mac.allows(VIDEO_H264_INTER, 1920, 1080, 30));
    assert!(!mac.allows(VIDEO_H264_INTER, 1920, 1080, 60));
    assert!(VideoCapabilities::legacy(false, true).allows(VIDEO_JPEG, 1920, 1080, 24));
    assert!(!mac.full_range());
}

#[test]
fn video_capability_intersection_keeps_the_shared_formats_and_smaller_limits() {
    let sender = VideoCapabilities::new(
        &[VIDEO_H264_INTER, VIDEO_HEVC_INTER, VIDEO_HEVC_444],
        (3840, 2160, 60),
        &[RANGE_STUDIO, RANGE_FULL],
    );
    let receiver = VideoCapabilities::new(
        &[VIDEO_H264_INTRA, VIDEO_H264_INTER, VIDEO_HEVC_INTER],
        (2560, 1440, 60),
        &[RANGE_STUDIO],
    );
    let both = sender.intersect(&receiver);
    assert_eq!(both.codecs, ["h264_inter", "hevc_inter"]);
    assert_eq!(
        (both.max_width, both.max_height, both.max_fps),
        (2560, 1440, 60)
    );
    assert_eq!(both.color_ranges, ["studio"]);
}

#[test]
fn hello_display_name_is_optional_and_filtered() {
    use sharescreen_protocol::frames::{display_name, MAX_DISPLAY_NAME};
    // A 0.14 peer sends no name; a 0.15 peer sends one. Both decode.
    let old = br#"{"protocol":[0,1],"session_id":1,"generation":1,"seq":1,"type":"hello","body":{"public_id":"peer","app_version":"0.14.11","platform":"windows"}}"#;
    let ControlMsg::Hello {
        display_name: none, ..
    } = sharescreen_protocol::decode(old).unwrap().payload
    else {
        panic!("hello")
    };
    assert_eq!(none, None);
    let new = br#"{"protocol":[0,1],"session_id":1,"generation":1,"seq":1,"type":"hello","body":{"public_id":"peer","app_version":"0.15.0","display_name":"MacBook Pro"}}"#;
    let ControlMsg::Hello {
        display_name: name, ..
    } = sharescreen_protocol::decode(new).unwrap().payload
    else {
        panic!("hello")
    };
    assert_eq!(name.as_deref(), Some("MacBook Pro"));
    // Encoding leaves the field out when there is no name, so 0.14 peers see the same Hello.
    let env = Envelope {
        protocol: PROTOCOL_CURRENT,
        session_id: 1,
        generation: 1,
        seq: 1,
        payload: ControlMsg::Hello {
            roles: None,
            input_target: None,
            network_diagnostics: false,
            public_id: "peer".into(),
            app_version: "0.15.0".into(),
            platform: None,
            display_name: None,
            features: Vec::new(),
        },
    };
    let bytes = sharescreen_protocol::encode(&env).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("display_name"));
    // Filtering: control, zero-width and bidi-override characters go; spaces collapse.
    assert_eq!(
        display_name("  Guan\u{202E}'s\tMac\n\u{200B} "),
        Some("Guan's Mac".into())
    );
    assert_eq!(display_name("\u{0007}\u{2066}\u{FEFF}  "), None);
    assert_eq!(
        display_name("書桌 Windows").as_deref(),
        Some("書桌 Windows")
    );
    assert_eq!(
        display_name(&"字".repeat(80)).unwrap().chars().count(),
        MAX_DISPLAY_NAME
    );
}

#[test]
fn any_aspect_sizes_need_the_declaration_and_stay_inside_the_limits() {
    use sharescreen_protocol::frames::*;
    let old = VideoCapabilities::new(&[VIDEO_H264_INTER], (3840, 2160, 60), &[RANGE_STUDIO]);
    assert!(old.allows(VIDEO_H264_INTER, 2560, 1440, 60));
    assert!(!old.allows(VIDEO_H264_INTER, 1920, 1200, 60));
    let new = old.clone().with_any_aspect();
    for (w, h) in [
        (1920, 1200),
        (2560, 1080),
        (1072, 1920),
        (3440, 1440),
        (1920, 1080),
    ] {
        assert!(new.allows(VIDEO_H264_INTER, w, h, 60), "{w}x{h}");
    }
    // Over the box, height not a multiple of 8, too small, too many pixels, or width not a
    // multiple of 16.
    for (w, h) in [
        (4096, 2160),
        (1920, 1201),
        (472, 1080),
        (3840, 2168),
        (1080, 1920),
    ] {
        assert!(!new.allows(VIDEO_H264_INTER, w, h, 60), "{w}x{h}");
    }
    assert!(!free_size(4096, 4096));
    // Both ends must declare it; a 0.14 receiver's JSON has no field and means false.
    assert!(!new.intersect(&old).any_aspect);
    assert!(new.intersect(&new).any_aspect);
    let parsed: VideoCapabilities = serde_json::from_str(r#"{"codecs":["h264_inter"]}"#).unwrap();
    assert!(!parsed.any_aspect);
    assert!(!serde_json::to_string(&old).unwrap().contains("any_aspect"));
}

#[test]
fn stream_prepare_color_range_is_optional() {
    let old = r#"{"type":"stream-prepare","body":{"inter":true,"stream_id":1,"monitor":"m"}}"#;
    let msg: ControlMsg = serde_json::from_str(old).unwrap();
    assert!(matches!(
        msg,
        ControlMsg::StreamPrepare {
            color_range: None,
            ..
        }
    ));
    let full = ControlMsg::StreamPrepare {
        inter: true,
        profile: None,
        stream_id: 1,
        monitor: "m".into(),
        color_range: Some("full".into()),
        chroma: None,
    };
    let text = serde_json::to_string(&full).unwrap();
    assert!(text.contains(r#""color_range":"full""#));
    // 4:2:0 streams send no chroma field, so older receivers see the message they know.
    assert!(!text.contains("chroma"));
    let sharp = ControlMsg::StreamPrepare {
        inter: true,
        profile: None,
        stream_id: 1,
        monitor: "m".into(),
        color_range: None,
        chroma: Some(CHROMA_444.into()),
    };
    let text = serde_json::to_string(&sharp).unwrap();
    assert!(text.contains(r#""chroma":"444""#));
    assert!(matches!(
        serde_json::from_str::<ControlMsg>(&text).unwrap(),
        ControlMsg::StreamPrepare { chroma: Some(c), .. } if c == CHROMA_444
    ));
}
