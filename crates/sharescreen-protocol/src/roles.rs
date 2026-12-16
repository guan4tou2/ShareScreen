//! Capabilities are independent of who opened the TLS socket.
//! Callers must only offer installed backends. No grant starts control.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offer {
    pub send_input: bool,
    pub receive_input: bool,
    pub send_video: bool,
    pub receive_video: bool,
    pub text: bool,
}

impl Offer {
    pub fn controller(clipboard_only: bool) -> Self {
        Self {
            send_input: !clipboard_only,
            send_video: !clipboard_only,
            text: true,
            ..Self::default()
        }
    }
    pub fn receiver(input: bool, video: bool, text: bool) -> Self {
        Self {
            receive_input: input,
            receive_video: video,
            text,
            ..Self::default()
        }
    }
    /// Return local directions. Mutual capacity requires complementary
    /// preferences; without them, neither side silently takes control.
    pub fn resolve(self, peer: Self) -> Self {
        let input = self.send_input && peer.receive_input;
        let reverse = peer.send_input && self.receive_input;
        let video = self.send_video && peer.receive_video;
        let reverse_video = peer.send_video && self.receive_video;
        Self {
            send_input: input && !reverse,
            receive_input: reverse && !input,
            send_video: video && !reverse_video,
            receive_video: reverse_video && !video,
            text: self.text && peer.text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_offers_are_symmetric_and_require_both_ends() {
        let offer = |n: u8| Offer {
            send_input: n & 1 != 0,
            receive_input: n & 2 != 0,
            send_video: n & 4 != 0,
            receive_video: n & 8 != 0,
            text: n & 16 != 0,
        };
        for a in (0..32).map(offer) {
            for b in (0..32).map(offer) {
                let x = a.resolve(b);
                let y = b.resolve(a);
                assert_eq!(x.send_input, y.receive_input);
                assert_eq!(x.send_video, y.receive_video);
                assert_eq!(x.text, a.text && b.text);
                assert!(!x.send_input || (a.send_input && b.receive_input && !x.receive_input));
                assert!(!x.send_video || (a.send_video && b.receive_video && !x.receive_video));
            }
        }
    }
    #[test]
    fn mixed_direction_and_text_only() {
        let a = Offer {
            send_input: true,
            receive_video: true,
            ..Default::default()
        };
        let b = Offer {
            receive_input: true,
            send_video: true,
            ..Default::default()
        };
        assert_eq!(a.resolve(b), a);
        assert_eq!(
            Offer::controller(true).resolve(Offer::receiver(true, true, true)),
            Offer {
                text: true,
                ..Default::default()
            }
        );
        assert_eq!(
            Offer::controller(false).resolve(Offer::receiver(true, true, true)),
            Offer::controller(false)
        );
    }
}
