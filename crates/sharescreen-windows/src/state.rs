//! Receiver state shared by the receiver process and the manager.
//!
//! The receiver writes `state` (a stable code) next to `state_label` (text for people).
//! The manager decides on the code only, so the wording can change without breaking it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Starting,
    Waiting,
    Changing,
    Windows,
    MacExtended,
    Reverse,
    TextOnly,
}

const CODES: [(State, &str); 7] = [
    (State::Starting, "starting"),
    (State::Waiting, "waiting"),
    (State::Changing, "changing"),
    (State::Windows, "windows"),
    (State::MacExtended, "mac_extended"),
    (State::Reverse, "reverse"),
    (State::TextOnly, "text_only"),
];

impl State {
    /// The state of a running receiver, from what it knows about the session. `text_only`: an
    /// older Mac (0.14) opened a clipboard-only connection; this app no longer starts one.
    pub fn live(
        paired: bool,
        changing: bool,
        reverse: bool,
        text_only: bool,
        mac_mode: bool,
    ) -> State {
        if !paired {
            return State::Waiting;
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

    /// Text for people.
    pub fn label(self) -> &'static str {
        match self {
            State::Starting => "正在啟動…",
            State::Changing => "已連線，正在切換顯示模式…",
            State::Reverse => "已連線，本機主控",
            State::TextOnly => "已連線，對方只開放剪貼簿",
            State::MacExtended => "已連線，延伸桌面",
            State::Windows => "已連線，各自顯示",
            State::Waiting => "已啟動，等待已配對 Mac",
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
            State::live(false, false, false, false, false),
            State::Waiting
        );
        assert_eq!(State::live(true, true, true, false, true), State::Changing);
        assert_eq!(State::live(true, false, true, false, false), State::Reverse);
        assert_eq!(
            State::live(true, false, false, true, false),
            State::TextOnly
        );
        assert_eq!(
            State::live(true, false, false, false, true),
            State::MacExtended
        );
        assert_eq!(
            State::live(true, false, false, false, false),
            State::Windows
        );
    }

    #[test]
    fn labels_use_no_dot_separators() {
        for state in [
            State::Waiting,
            State::Windows,
            State::MacExtended,
            State::Reverse,
        ] {
            assert!(!state.label().contains('·'));
        }
    }
}
