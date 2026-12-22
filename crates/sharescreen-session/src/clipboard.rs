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
    /// Discard pending writes and baseline the sequence without reading content.
    fn reset(&self, enabled: bool);
    fn take_attachment(&self) -> Option<String> {
        None
    }
    fn set_attachment(&self, _wire: String) {}
    fn allow_images(&self, _enabled: bool) {}
    fn images_enabled(&self) -> bool {
        false
    }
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
    pub images_enabled: AtomicBool,
    pub attachments: Attachments,
    outgoing: Mutex<Option<String>>,
    received: Mutex<Option<String>>,
    incoming: Mutex<Incoming>,
    /// The last text that crossed in either direction; it is never sent back.
    last: Mutex<Option<String>>,
    transfer: AtomicU64,
    send_epoch: AtomicU64,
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

    /// Identifies the lifetime of a pending send, including a quick off/on toggle.
    pub(crate) fn send_epoch(&self) -> u64 {
        self.send_epoch.load(Ordering::SeqCst)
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
        let epoch = self.send_epoch();
        let offered = self.outgoing.lock().unwrap().take();
        if !self.active(agent) {
            return Vec::new();
        }
        let local = backend.and_then(|backend| backend.take_local());
        if epoch != self.send_epoch() || !self.active(agent) {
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
        self.images_enabled.store(false, Ordering::SeqCst);
        self.attachments.clear();
        self.send_epoch.fetch_add(1, Ordering::SeqCst);
        *self.last.lock().unwrap() = None;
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
        // The peer must learn about a disable even when the socket is busy.
        // The session's regular queue failure path closes the connection if
        // the state cannot be queued, so sharing cannot silently stay on.
        let _ = inner.try_enqueue(ControlMsg::ClipboardState { enabled });
    }
    supported
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_cannot_displace_pending_file() {
        let slots = Attachments::default();
        slots.deliver("ShareScreen-File/1:YQ==:".into());
        slots.deliver("ShareScreen-PNG/1:iVBORw0KGgo".into());
        assert_eq!(slots.take().as_deref(), Some("ShareScreen-File/1:YQ==:"));
        assert_eq!(
            slots.take().as_deref(),
            Some("ShareScreen-PNG/1:iVBORw0KGgo")
        );
        slots.deliver("ShareScreen-PNG/1:iVBORw0KGgo".into());
        slots.clear();
        assert!(slots.take().is_none());
    }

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
            fn reset(&self, _: bool) {}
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
                panic!("disabled backend must not be read")
            }
            fn reset(&self, _: bool) {}
            fn set_remote(&self, _: &str) {}
        }
        assert!(
            agent.drain(true, Some(&Copied)).is_empty(),
            "agent sends nothing while off"
        );
    }

    #[test]
    fn cancelled_text_can_be_copied_again_after_reenable() {
        let (controller, _) = pair();
        assert!(controller.offer("copy again"));
        assert_eq!(controller.drain(false, None).len(), 1);
        controller.clear();
        assert!(controller.offer("copy again"));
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

pub const FILE_LIMIT: usize = 16 * 1024 * 1024;
pub const PNG_LIMIT: usize = 4 * 1024 * 1024;
const WIRE_LIMIT: usize = FILE_LIMIT.div_ceil(3) * 4 + 1536;
/// The peer understands files and images: ShareScreen 0.14.0 or later, any later minor or
/// major release included.
pub fn modern(inner: &crate::session::SessionInner) -> bool {
    inner
        .peer_app_version
        .read()
        .unwrap()
        .as_deref()
        .is_some_and(supports_attachments)
}
fn supports_attachments(version: &str) -> bool {
    let mut parts = version
        .trim_end_matches("-dev")
        .split('.')
        .map(|p| p.parse::<u32>());
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor)), Some(Ok(_)), None) => (major, minor) >= (0, 14),
        _ => false,
    }
}

#[test]
fn attachments_need_0_14_or_any_later_release() {
    for yes in ["0.14.0", "0.14.10", "0.14.10-dev", "0.15.0", "1.0.0"] {
        assert!(supports_attachments(yes), "{yes}");
    }
    for no in ["0.13.9", "0.14", "0.14.x", "", "0.14.1.2"] {
        assert!(!supports_attachments(no), "{no}");
    }
}
pub fn valid_wire(wire: &str) -> bool {
    if wire.len() > WIRE_LIMIT || !wire.is_ascii() || wire.contains('\0') {
        return false;
    }
    if let Some(data) = wire.strip_prefix("ShareScreen-PNG/1:") {
        return data.len() <= PNG_LIMIT.div_ceil(3) * 4 && data.starts_with("iVBORw0KGgo");
    }
    wire.strip_prefix("ShareScreen-File/1:")
        .and_then(|v| v.split_once(':'))
        .is_some_and(|(name, data)| {
            !name.is_empty() && name.len() <= 1368 && data.len() <= FILE_LIMIT.div_ceil(3) * 4
        })
}
#[derive(Default)]
pub struct Attachments {
    sending: Mutex<Option<String>>,
    received: Mutex<Option<String>>,
    received_image: Mutex<Option<String>>,
    incoming: Mutex<Incoming>,
    seq: AtomicU64,
}
impl Attachments {
    fn clear(&self) {
        self.sending.lock().unwrap().take();
        self.received.lock().unwrap().take();
        self.received_image.lock().unwrap().take();
        *self.incoming.lock().unwrap() = Incoming::default();
    }
    pub fn offer(&self, wire: String) -> bool {
        if !valid_wire(&wire) {
            return false;
        }
        let mut pending = self.sending.lock().unwrap();
        if pending.is_some() {
            return false;
        }
        *pending = Some(wire);
        true
    }
    pub fn deliver(&self, wire: String) {
        let slot = if wire.starts_with("ShareScreen-PNG/1:") {
            &self.received_image
        } else {
            &self.received
        };
        *slot.lock().unwrap() = Some(wire)
    }
    pub fn take(&self) -> Option<String> {
        self.received
            .lock()
            .unwrap()
            .take()
            .or_else(|| self.received_image.lock().unwrap().take())
    }
    pub fn start(
        &self,
        backend: Option<&dyn ClipboardBackend>,
    ) -> Option<impl Iterator<Item = ControlMsg> + use<>> {
        let wire = self
            .sending
            .lock()
            .unwrap()
            .take()
            .or_else(|| backend?.take_attachment())?;
        if !valid_wire(&wire) {
            return None;
        }
        let transfer = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let count = wire.len().div_ceil(CHUNK_BYTES) as u16;
        Some((0..count).map(move |index| {
            let offset = index as usize * CHUNK_BYTES;
            ControlMsg::AttachmentChunk {
                transfer,
                index,
                count,
                data: wire.as_bytes()[offset..wire.len().min(offset + CHUNK_BYTES)].to_vec(),
            }
        }))
    }
    pub fn accept(
        &self,
        transfer: u64,
        index: u16,
        count: u16,
        data: Vec<u8>,
    ) -> Result<Option<String>, String> {
        if count == 0
            || index >= count
            || count as usize > WIRE_LIMIT.div_ceil(CHUNK_BYTES)
            || data.is_empty()
            || data.len() > CHUNK_BYTES
            || (index + 1 < count && data.len() != CHUNK_BYTES)
        {
            return Err("invalid attachment chunk".into());
        }
        let mut state = self.incoming.lock().unwrap();
        if index == 0 {
            *state = Incoming {
                transfer,
                count,
                ..Default::default()
            }
        }
        if transfer != state.transfer || count != state.count || index != state.next {
            *state = Incoming::default();
            return Ok(None);
        }
        if state.data.len() + data.len() > WIRE_LIMIT {
            return Err("attachment too large".into());
        }
        state.data.extend(data);
        state.next += 1;
        if state.next != count {
            return Ok(None);
        }
        let wire = String::from_utf8(std::mem::take(&mut *state).data)
            .map_err(|_| "invalid attachment")?;
        Ok(valid_wire(&wire).then_some(wire))
    }
}

#[test]
fn attachment_stops_and_bounds_reassembly() {
    let a = Attachments::default();
    assert!(a.accept(1, 0, u16::MAX, vec![0; CHUNK_BYTES]).is_err());
    assert!(a.accept(1, 0, 2, vec![0; CHUNK_BYTES]).unwrap().is_none());
    a.clear();
    assert!(a.accept(1, 1, 2, vec![0]).unwrap().is_none());
    assert!(!a.offer("plain text".to_string()));
    assert!(a.offer("ShareScreen-File/1:eA==:YWJj".to_string()));
    assert!(!a.offer("ShareScreen-File/1:eA==:YWJj".to_string()));
    a.clear();
    assert!(a.start(None).is_none());
}
