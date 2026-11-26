//! Plain-text clipboard sharing over the authenticated control channel.
//!
//! Text travels as chunks small enough for one control frame. Nothing is sent
//! unless both ends agreed: the receiver of input (the agent) announces support
//! in Capabilities, and the controller switches sharing on with ClipboardState.
//! The controller can switch it off again at any time; the agent then stops
//! sending at once.
use sharescreen_protocol::ControlMsg;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Mutex,
};

/// Bytes of UTF-8 per chunk. As base64 this is 10.9 KiB, inside the 16 KiB control frame.
pub const CHUNK_BYTES: usize = 8 * 1024;
/// Largest text that is shared. Longer text is not sent at all, never truncated.
pub const MAX_TEXT_BYTES: usize = 256 * 1024;
pub const MAX_CHUNKS: usize = MAX_TEXT_BYTES / CHUNK_BYTES;

/// The platform clipboard of an agent. The controller side uses the slots in
/// [`Clipboard`] through the C ABI instead.
pub trait ClipboardBackend: Send + Sync + 'static {
    /// Text the local user copied since the previous call. Must not return
    /// text that `set_remote` put there, and must skip content marked private.
    fn take_local(&self) -> Option<String>;
    /// Puts text received from the peer on the local clipboard.
    fn set_remote(&self, text: &str);
}

#[derive(Default)]
struct Incoming {
    transfer: u64,
    count: u16,
    next: u16,
    data: Vec<u8>,
}

/// Per-session clipboard state, the same on both ends.
#[derive(Default)]
pub struct Clipboard {
    /// This end wants to share. The agent sets it when it has a backend; the
    /// controller sets it from the user's setting.
    pub enabled: AtomicBool,
    /// The agent announced support (controller side).
    pub peer_supported: AtomicBool,
    /// The controller switched sharing on (agent side).
    pub peer_enabled: AtomicBool,
    outgoing: Mutex<Option<String>>,
    received: Mutex<Option<String>>,
    incoming: Mutex<Incoming>,
    /// The last text that crossed in either direction; it is never sent back.
    last: Mutex<Option<String>>,
    transfer: AtomicU64,
}

impl Clipboard {
    /// Both ends agreed. `agent` is true on the input-receiving end.
    pub fn active(&self, agent: bool) -> bool {
        self.enabled.load(Ordering::SeqCst)
            && if agent {
                self.peer_enabled.load(Ordering::SeqCst)
            } else {
                self.peer_supported.load(Ordering::SeqCst)
            }
    }

    /// Controller side: text the local user copied. Returns false when it is
    /// empty, too long, or the same text that last crossed.
    pub fn offer(&self, text: &str) -> bool {
        if text.is_empty() || text.len() > MAX_TEXT_BYTES {
            return false;
        }
        if self.last.lock().unwrap().as_deref() == Some(text) {
            return false;
        }
        *self.outgoing.lock().unwrap() = Some(text.to_owned());
        true
    }

    /// Controller side: text received from the peer since the previous call.
    pub fn take_received(&self) -> Option<String> {
        self.received.lock().unwrap().take()
    }

    /// Messages for the text waiting to be sent, if sharing is active.
    /// Pulls from the agent backend when there is one.
    pub fn drain(&self, agent: bool, backend: Option<&dyn ClipboardBackend>) -> Vec<ControlMsg> {
        // Always consume the backend's change, so text copied while sharing is
        // off is not sent later when sharing is switched on.
        let local = backend.and_then(|backend| backend.take_local());
        let offered = self.outgoing.lock().unwrap().take();
        if !self.active(agent) {
            return Vec::new();
        }
        let Some(text) = local.or(offered) else {
            return Vec::new();
        };
        if text.is_empty() || text.len() > MAX_TEXT_BYTES {
            return Vec::new();
        }
        {
            let mut last = self.last.lock().unwrap();
            if last.as_deref() == Some(text.as_str()) {
                return Vec::new();
            }
            *last = Some(text.clone());
        }
        let transfer = self.transfer.fetch_add(1, Ordering::SeqCst) + 1;
        let pieces: Vec<&[u8]> = text.as_bytes().chunks(CHUNK_BYTES).collect();
        let count = pieces.len() as u16;
        pieces
            .into_iter()
            .enumerate()
            .map(|(index, data)| ControlMsg::ClipboardChunk {
                transfer,
                index: index as u16,
                count,
                data: data.to_vec(),
            })
            .collect()
    }

    /// One received chunk. Returns the complete text after the last chunk.
    /// A malformed or out-of-order chunk abandons the transfer; an impossible
    /// one is a protocol error.
    pub fn accept(
        &self,
        agent: bool,
        transfer: u64,
        index: u16,
        count: u16,
        data: &[u8],
    ) -> Result<Option<String>, String> {
        if count == 0
            || count as usize > MAX_CHUNKS
            || index >= count
            || data.is_empty()
            || data.len() > CHUNK_BYTES
        {
            return Err("invalid clipboard chunk".into());
        }
        if !self.active(agent) {
            // Sharing was switched off while chunks were in flight.
            *self.incoming.lock().unwrap() = Incoming::default();
            return Ok(None);
        }
        let mut incoming = self.incoming.lock().unwrap();
        if index == 0 {
            *incoming = Incoming {
                transfer,
                count,
                next: 0,
                data: Vec::with_capacity(count as usize * CHUNK_BYTES),
            };
        }
        if incoming.transfer != transfer || incoming.count != count || incoming.next != index {
            *incoming = Incoming::default();
            return Ok(None);
        }
        incoming.data.extend_from_slice(data);
        incoming.next += 1;
        if incoming.next < count {
            return Ok(None);
        }
        let bytes = std::mem::take(&mut incoming.data);
        *incoming = Incoming::default();
        drop(incoming);
        // Chunks split bytes, not characters; only the whole must be valid UTF-8.
        let Ok(text) = String::from_utf8(bytes) else {
            return Ok(None);
        };
        *self.last.lock().unwrap() = Some(text.clone());
        Ok(Some(text))
    }

    /// Controller side: stores a completed text for the host application.
    pub fn deliver(&self, text: String) {
        *self.received.lock().unwrap() = Some(text);
    }

    /// Forget everything that is waiting. Used when sharing is switched off.
    pub fn clear(&self) {
        *self.outgoing.lock().unwrap() = None;
        *self.received.lock().unwrap() = None;
        *self.incoming.lock().unwrap() = Incoming::default();
    }
}

/// Controller side: switch sharing on or off for this session and tell the
/// agent. Returns true when the agent supports sharing.
pub fn set_enabled(inner: &crate::session::SessionInner, enabled: bool) -> bool {
    let supported = inner.clipboard.peer_supported.load(Ordering::SeqCst);
    inner.clipboard.enabled.store(enabled, Ordering::SeqCst);
    if !enabled {
        inner.clipboard.clear();
    }
    if supported {
        inner.enqueue_droppable(ControlMsg::ClipboardState { enabled });
    }
    supported
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Clipboard, Clipboard) {
        let controller = Clipboard::default();
        let agent = Clipboard::default();
        controller.enabled.store(true, Ordering::SeqCst);
        controller.peer_supported.store(true, Ordering::SeqCst);
        agent.enabled.store(true, Ordering::SeqCst);
        agent.peer_enabled.store(true, Ordering::SeqCst);
        (controller, agent)
    }

    fn carry(messages: Vec<ControlMsg>, to: &Clipboard, agent: bool) -> Option<String> {
        let mut result = None;
        for message in messages {
            let ControlMsg::ClipboardChunk {
                transfer,
                index,
                count,
                data,
            } = message
            else {
                panic!("unexpected message");
            };
            result = to.accept(agent, transfer, index, count, &data).unwrap();
        }
        result
    }

    #[test]
    fn short_and_multi_chunk_text_cross_intact() {
        let (controller, agent) = pair();
        assert!(controller.offer("複製 paste ✓"));
        let messages = controller.drain(false, None);
        assert_eq!(messages.len(), 1);
        assert_eq!(
            carry(messages, &agent, true).as_deref(),
            Some("複製 paste ✓")
        );

        // Three-byte characters straddle chunk boundaries.
        let long: String = "字".repeat(CHUNK_BYTES);
        assert!(controller.offer(&long));
        let messages = controller.drain(false, None);
        assert_eq!(messages.len(), 3);
        assert_eq!(
            carry(messages, &agent, true).as_deref(),
            Some(long.as_str())
        );
    }

    #[test]
    fn text_that_just_arrived_is_never_sent_back() {
        let (controller, agent) = pair();
        assert!(controller.offer("hello"));
        let text = carry(controller.drain(false, None), &agent, true).unwrap();
        // The agent's clipboard watcher reports the text it was just given.
        struct Echo(Mutex<Option<String>>);
        impl ClipboardBackend for Echo {
            fn take_local(&self) -> Option<String> {
                self.0.lock().unwrap().take()
            }
            fn set_remote(&self, _: &str) {}
        }
        let echo = Echo(Mutex::new(Some(text)));
        assert!(agent.drain(true, Some(&echo)).is_empty());
        // And the controller refuses to offer what it sent or received last.
        assert!(!controller.offer("hello"));
        assert!(controller.offer("different"));
    }

    #[test]
    fn nothing_moves_until_both_ends_agree_and_stops_when_switched_off() {
        let controller = Clipboard::default();
        controller.enabled.store(true, Ordering::SeqCst);
        assert!(controller.offer("secret"));
        assert!(
            controller.drain(false, None).is_empty(),
            "peer never announced support"
        );
        // The text offered while inactive is gone, not queued for later.
        controller.peer_supported.store(true, Ordering::SeqCst);
        assert!(controller.drain(false, None).is_empty());

        let (controller, agent) = pair();
        assert!(controller.offer("first"));
        let messages = controller.drain(false, None);
        agent.peer_enabled.store(false, Ordering::SeqCst);
        assert_eq!(
            carry(messages, &agent, true),
            None,
            "switched off mid-transfer"
        );
        struct Copied;
        impl ClipboardBackend for Copied {
            fn take_local(&self) -> Option<String> {
                Some("windows text".into())
            }
            fn set_remote(&self, _: &str) {}
        }
        assert!(
            agent.drain(true, Some(&Copied)).is_empty(),
            "agent sends nothing while off"
        );
    }

    #[test]
    fn oversized_empty_and_malformed_input_is_refused() {
        let (controller, agent) = pair();
        assert!(!controller.offer(""));
        assert!(!controller.offer(&"x".repeat(MAX_TEXT_BYTES + 1)));
        assert!(controller.offer(&"x".repeat(MAX_TEXT_BYTES)));
        assert_eq!(controller.drain(false, None).len(), MAX_CHUNKS);

        assert!(agent.accept(true, 1, 0, 0, b"a").is_err());
        assert!(agent
            .accept(true, 1, 0, (MAX_CHUNKS + 1) as u16, b"a")
            .is_err());
        assert!(agent.accept(true, 1, 2, 2, b"a").is_err());
        assert!(agent.accept(true, 1, 0, 1, &[]).is_err());
        assert!(agent
            .accept(true, 1, 0, 1, &vec![0; CHUNK_BYTES + 1])
            .is_err());
        // Out of order, a different transfer, or invalid UTF-8 abandons quietly.
        assert_eq!(agent.accept(true, 7, 1, 2, b"b").unwrap(), None);
        assert_eq!(agent.accept(true, 7, 0, 2, b"a").unwrap(), None);
        assert_eq!(agent.accept(true, 8, 1, 2, b"b").unwrap(), None);
        assert_eq!(agent.accept(true, 9, 0, 1, &[0xff, 0xfe]).unwrap(), None);
        // A clean transfer still works afterwards.
        assert_eq!(
            agent.accept(true, 10, 0, 1, b"ok").unwrap().as_deref(),
            Some("ok")
        );
    }
}
