//! Pure encoding of `SendInput` keyboard events.
//!
//! Remote Shift failed to toggle Microsoft Bopomofo while a physical Windows
//! Shift worked. The old backend supplied no scan code; the revised backend
//! supplies physical key information via `KEYEVENTF_SCANCODE` built from
//! `MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX)`, and this module owns the
//! dependency-free encoding so it can be regression-tested on any host. The
//! backend only supplies the mapping result: low byte = Set-1 scan code, high
//! byte = `0x00`/`0xE0`/`0xE1` prefix.
//!
//! The `KEYEVENTF_*` values mirror winuser.h; the Windows backend
//! const-checks them against the windows-sys bindings at compile time.

/// Mirror of `KEYEVENTF_EXTENDEDKEY` (0x0001).
pub const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
/// Mirror of `KEYEVENTF_KEYUP` (0x0002).
pub const KEYEVENTF_KEYUP: u32 = 0x0002;
/// Mirror of `KEYEVENTF_SCANCODE` (0x0008).
pub const KEYEVENTF_SCANCODE: u32 = 0x0008;

/// High byte of a `MAPVK_VK_TO_VSC_EX` result: `0x00`, `0xE0`, or `0xE1`.
const PREFIX_MASK: u32 = 0xFF00;
/// E0 prefix: right-hand modifiers, navigation cluster, numpad Enter/Divide.
const PREFIX_E0: u32 = 0xE000;

/// Ready-to-send `KEYBDINPUT` fields for one keyboard event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyInput {
    /// Virtual-key code; always zero in scan-code mode, as SendInput requires.
    pub wvk: u16,
    /// Hardware scan code; zero in virtual-key fallback mode.
    pub wscan: u16,
    /// `KEYEVENTF_*` flag combination.
    pub dw_flags: u32,
}

/// Virtual keys whose virtual-key events need `KEYEVENTF_EXTENDEDKEY` because
/// the physical key shares a base scan code with another key (navigation
/// cluster vs. numpad, left vs. right Ctrl/Alt).
fn vk_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B..=0x5D | 0x6F | 0xA3 | 0xA5)
}

/// Encode one keyboard event.
///
/// * `vk` is the Windows virtual-key code from the remote side.
/// * `scan` is the `MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX)` result.
/// * Plain and `E0`-prefixed scan codes are injected as physical scan-code
///   events (`wVk = 0`, `KEYEVENTF_SCANCODE`);
///   the extended flag carries the physical `E0` prefix. Navigation keys also
///   require it when a keyboard layout returns only the base scan code: the
///   same base code without E0 identifies a numeric-keypad key under Num Lock.
/// * A zero mapping or an `E1`-prefixed result (the Pause key's six-byte
///   make/break sequence has no single-event scan-code encoding) falls back to
///   virtual-key injection, preserving the keyup flag and the pre-existing
///   extended-key heuristic.
pub fn encode_key_input(vk: u16, scan: u32, down: bool) -> KeyInput {
    let scan = scan & 0xFFFF;
    let prefix = scan & PREFIX_MASK;
    let keyup = if down { 0 } else { KEYEVENTF_KEYUP };
    if scan & 0xFF != 0 && (prefix == 0 || prefix == PREFIX_E0) {
        KeyInput {
            wvk: 0,
            wscan: (scan & 0xFF) as u16,
            dw_flags: KEYEVENTF_SCANCODE
                | if prefix == PREFIX_E0 || vk_extended(vk) {
                    KEYEVENTF_EXTENDEDKEY
                } else {
                    0
                }
                | keyup,
        }
    } else {
        KeyInput {
            wvk: vk,
            wscan: 0,
            dw_flags: if vk_extended(vk) {
                KEYEVENTF_EXTENDEDKEY
            } else {
                0
            } | keyup,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Virtual-key codes from winuser.h.
    const VK_NUMPAD_ENTER: u16 = 0x0D;
    const VK_PAUSE: u16 = 0x13;
    const VK_PRIOR: u16 = 0x21;
    const VK_NEXT: u16 = 0x22;
    const VK_HOME: u16 = 0x24;
    const VK_END: u16 = 0x23;
    const VK_LEFT: u16 = 0x25;
    const VK_UP: u16 = 0x26;
    const VK_RIGHT: u16 = 0x27;
    const VK_DOWN: u16 = 0x28;
    const VK_INSERT: u16 = 0x2D;
    const VK_DELETE: u16 = 0x2E;
    const VK_LWIN: u16 = 0x5B;
    const VK_RWIN: u16 = 0x5C;
    const VK_NUMPAD8: u16 = 0x68;
    const VK_MULTIPLY: u16 = 0x6A;
    const VK_ADD: u16 = 0x6B;
    const VK_LSHIFT: u16 = 0xA0;
    const VK_RSHIFT: u16 = 0xA1;
    const VK_RCONTROL: u16 = 0xA3;
    const VK_RMENU: u16 = 0xA5;

    #[test]
    fn both_shifts_encode_physical_scan_codes() {
        // Physical scan codes: left Shift = 0x2A, right Shift = 0x36 (not
        // E0-prefixed). Injection must be scan-code mode with wVk = 0.
        assert_eq!(
            encode_key_input(VK_LSHIFT, 0x2A, true),
            KeyInput {
                wvk: 0,
                wscan: 0x2A,
                dw_flags: KEYEVENTF_SCANCODE
            }
        );
        assert_eq!(
            encode_key_input(VK_RSHIFT, 0x36, true),
            KeyInput {
                wvk: 0,
                wscan: 0x36,
                dw_flags: KEYEVENTF_SCANCODE
            }
        );
        assert_eq!(
            encode_key_input(VK_LSHIFT, 0x2A, false),
            KeyInput {
                wvk: 0,
                wscan: 0x2A,
                dw_flags: KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP
            }
        );
        assert_eq!(
            encode_key_input(VK_RSHIFT, 0x36, false),
            KeyInput {
                wvk: 0,
                wscan: 0x36,
                dw_flags: KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP
            }
        );
    }

    #[test]
    fn e0_prefixed_right_and_navigation_keys_set_extended_flag() {
        for (vk, low) in [
            (VK_RCONTROL, 0x1D),
            (VK_RMENU, 0x38),
            (VK_LWIN, 0x5B),
            (VK_RWIN, 0x5C),
            (VK_INSERT, 0x52),
            (VK_DELETE, 0x53),
            (VK_HOME, 0x47),
            (VK_END, 0x4F),
            (VK_PRIOR, 0x49),
            (VK_NEXT, 0x51),
            (VK_LEFT, 0x4B),
            (VK_UP, 0x48),
            (VK_RIGHT, 0x4D),
            (VK_DOWN, 0x50),
        ] {
            assert_eq!(
                encode_key_input(vk, 0xE000 | low, true),
                KeyInput {
                    wvk: 0,
                    wscan: low as u16,
                    dw_flags: KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY
                }
            );
        }
        // keyup keeps both flags.
        assert_eq!(
            encode_key_input(VK_DELETE, 0xE053, false),
            KeyInput {
                wvk: 0,
                wscan: 0x53,
                dw_flags: KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
            }
        );
        // Anything above the 16-bit scan-code field is ignored.
        assert_eq!(
            encode_key_input(VK_RCONTROL, 0x1234_E01D, true),
            KeyInput {
                wvk: 0,
                wscan: 0x1D,
                dw_flags: KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY
            }
        );
    }

    #[test]
    fn numpad_keys_inject_without_extended_flag() {
        for (vk, low) in [(VK_NUMPAD8, 0x48), (VK_MULTIPLY, 0x37), (VK_ADD, 0x4E)] {
            assert_eq!(
                encode_key_input(vk, low, true),
                KeyInput {
                    wvk: 0,
                    wscan: low as u16,
                    dw_flags: KEYEVENTF_SCANCODE
                }
            );
        }
        // Numpad Enter and Divide are the two E0-prefixed keypad exceptions.
        assert_eq!(
            encode_key_input(VK_NUMPAD_ENTER, 0xE01C, true).dw_flags,
            KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY
        );
    }

    #[test]
    fn navigation_without_scan_prefix_keeps_its_extended_physical_identity() {
        for (vk, scan) in [
            (VK_UP, 0x48),
            (VK_DOWN, 0x50),
            (VK_LEFT, 0x4B),
            (VK_RIGHT, 0x4D),
            (VK_HOME, 0x47),
            (VK_END, 0x4F),
            (VK_PRIOR, 0x49),
            (VK_NEXT, 0x51),
            (VK_INSERT, 0x52),
            (VK_DELETE, 0x53),
        ] {
            for down in [true, false] {
                let encoded = encode_key_input(vk, scan, down);
                assert_eq!(encoded.wvk, 0);
                assert_eq!(encoded.wscan, scan as u16);
                assert_eq!(
                    encoded.dw_flags,
                    KEYEVENTF_SCANCODE
                        | KEYEVENTF_EXTENDEDKEY
                        | if down { 0 } else { KEYEVENTF_KEYUP }
                );
            }
        }
        // Identical base scan codes must remain numeric keypad identities.
        for (vk, scan) in [(VK_NUMPAD8, 0x48), (0x62, 0x50), (0x64, 0x4B), (0x66, 0x4D)] {
            for down in [true, false] {
                let encoded = encode_key_input(vk, scan, down);
                assert_eq!(encoded.dw_flags & KEYEVENTF_EXTENDEDKEY, 0);
            }
        }
    }

    #[test]
    fn zero_mapping_and_e1_pause_fall_back_to_virtual_key() {
        // Pause is E1-prefixed; its make/break sequence cannot be synthesized
        // as a single scan-code event, so virtual-key injection is kept.
        assert_eq!(
            encode_key_input(VK_PAUSE, 0xE11D, true),
            KeyInput {
                wvk: VK_PAUSE,
                wscan: 0,
                dw_flags: 0
            }
        );
        assert_eq!(
            encode_key_input(VK_PAUSE, 0xE11D, false),
            KeyInput {
                wvk: VK_PAUSE,
                wscan: 0,
                dw_flags: KEYEVENTF_KEYUP
            }
        );
        // Zero mapping: a plain VK falls back without extra flags...
        assert_eq!(
            encode_key_input(0x41, 0, true),
            KeyInput {
                wvk: 0x41,
                wscan: 0,
                dw_flags: 0
            }
        );
        // ...and the pre-existing VK extended-key heuristic is preserved.
        assert_eq!(
            encode_key_input(VK_RCONTROL, 0, false),
            KeyInput {
                wvk: VK_RCONTROL,
                wscan: 0,
                dw_flags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
            }
        );
    }

    #[test]
    fn ime_chords_and_key_release_keep_the_same_physical_identity() {
        for (vk, scan) in [(0xA0, 0x2A), (0xA2, 0x1D), (0x5B, 0xE05B), (0x20, 0x39)] {
            let down = encode_key_input(vk, scan, true);
            let up = encode_key_input(vk, scan, false);
            assert_eq!((down.wvk, down.wscan), (up.wvk, up.wscan));
            assert_eq!(up.dw_flags, down.dw_flags | KEYEVENTF_KEYUP);
        }
        // No usable low scan byte, or an unknown prefix, must not inject scan 0.
        assert_eq!(
            encode_key_input(0x5B, 0xE000, false),
            KeyInput {
                wvk: 0x5B,
                wscan: 0,
                dw_flags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
            }
        );
        assert_eq!(encode_key_input(0x41, 0xAB1E, true).wvk, 0x41);
    }
}
