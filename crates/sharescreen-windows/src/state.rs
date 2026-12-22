//! Receiver state shared by the receiver process and the manager.
//!
//! The receiver writes `state` (a stable code) next to `state_label` (text for people).
//! The manager decides on the code only, so the wording can change without breaking it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Starting,
    Waiting,
    ClipboardWaiting,
    Changing,
    Windows,
    MacExtended,
    Reverse,
    TextOnly,
}

const CODES: [(State, &str); 8] = [
    (State::Starting, "starting"),
    (State::Waiting, "waiting"),
    (State::ClipboardWaiting, "clipboard_waiting"),
    (State::Changing, "changing"),
    (State::Windows, "windows"),
    (State::MacExtended, "mac_extended"),
    (State::Reverse, "reverse"),
    (State::TextOnly, "text_only"),
];

impl State {
    /// The state of a running receiver, from what it knows about the session.
    pub fn live(
        paired: bool,
        changing: bool,
        reverse: bool,
        text_only: bool,
        mac_mode: bool,
        clipboard_only: bool,
    ) -> State {
        if !paired {
            return if clipboard_only {
                State::ClipboardWaiting
            } else {
                State::Waiting
            };
        }
        if changing {
            State::Changing
        } else if reverse {
            State::Reverse
        } else if text_only {
            State::TextOnly
        } else if mac_mode {
            State::MacExtended
        } else {
            State::Windows
        }
    }

    pub fn code(self) -> &'static str {
        CODES
            .iter()
            .find(|(s, _)| *s == self)
            .map(|(_, c)| *c)
            .unwrap_or("")
    }

    pub fn from_code(code: &str) -> Option<State> {
        CODES.iter().find(|(_, c)| *c == code).map(|(s, _)| *s)
    }

    /// Text for people. `dual` adds that two-way input is on.
    pub fn label(self, dual: bool) -> &'static str {
        match (self, dual) {
            (State::Starting, _) => "正在啟動…",
            (State::Changing, _) => "已連線，正在切換顯示模式…",
            (State::MacExtended, true) => "已連線，延伸桌面，雙向鍵鼠",
            (State::Windows, true) => "已連線，各自顯示，雙向鍵鼠",
            (State::Reverse, _) => "已連線，本機主控",
            (State::TextOnly, _) => "已連線，僅剪貼簿",
            (State::MacExtended, false) => "已連線，延伸桌面",
            (State::Windows, false) => "已連線，各自顯示",
            (State::ClipboardWaiting, _) => "僅剪貼簿，等待對方",
            (State::Waiting, _) => "已啟動，等待已配對 Mac",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::State;

    #[test]
    fn codes_round_trip() {
        for state in [
            State::Starting,
            State::Waiting,
            State::ClipboardWaiting,
            State::Changing,
            State::Windows,
            State::MacExtended,
            State::Reverse,
            State::TextOnly,
        ] {
            assert!(!state.code().is_empty());
            assert_eq!(State::from_code(state.code()), Some(state));
        }
        assert_eq!(State::from_code("已連線 · 各自顯示"), None);
    }

    #[test]
    fn live_state_follows_the_session() {
        assert_eq!(
            State::live(false, false, false, false, false, false),
            State::Waiting
        );
        assert_eq!(
            State::live(false, false, false, false, false, true),
            State::ClipboardWaiting
        );
        assert_eq!(
            State::live(true, true, true, false, true, false),
            State::Changing
        );
        assert_eq!(
            State::live(true, false, true, false, false, false),
            State::Reverse
        );
        assert_eq!(
            State::live(true, false, false, true, false, false),
            State::TextOnly
        );
        assert_eq!(
            State::live(true, false, false, false, true, false),
            State::MacExtended
        );
        assert_eq!(
            State::live(true, false, false, false, false, false),
            State::Windows
        );
    }

    #[test]
    fn labels_use_no_dot_separators() {
        for dual in [false, true] {
            for state in [
                State::Waiting,
                State::Windows,
                State::MacExtended,
                State::Reverse,
            ] {
                assert!(!state.label(dual).contains('·'));
            }
        }
    }
}
