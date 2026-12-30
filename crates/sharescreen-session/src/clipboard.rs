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
    /// A file on disk to send, taken before [`ClipboardBackend::take_attachment`].
    fn take_file(&self) -> Option<crate::files::Outgoing> {
        None
    }
    /// Sending a file from [`ClipboardBackend::take_file`] failed before it started.
    fn file_failed(&self, _why: &str) {}
    /// A received file. Returning it leaves it in the session's queue.
    fn receive_file(
        &self,
        file: crate::files::ReceivedFile,
    ) -> Result<(), crate::files::ReceivedFile> {
        Err(file)
    }
    /// Files the local user copied since the previous call (0.15): `Some(files)` when the
    /// clipboard changed to files, `Some(vec![])` when it changed from files to something
    /// else. Must not report files that `paste_files` put there.
    fn take_local_files(&self) -> Option<Vec<crate::files::Outgoing>> {
        None
    }
    /// Puts received files on the local clipboard for a paste. The files stay where they are
    /// until the next paste.
    fn paste_files(&self, _paths: &[std::path::PathBuf]) -> Result<(), String> {
        Err("這台電腦無法貼上檔案".into())
    }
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
    /// A file: its bytes go to [`Attachments::file_in`], not `data`.
    file: bool,
    /// A file that cannot be kept (full queue, no temporary folder): chunks are read and dropped.
    skip: bool,
    /// A file of the paste that was receiving when it started.
    paste: bool,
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
                ..Default::default()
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
    fn received_images_wait_in_their_own_slot() {
        let slots = Attachments::default();
        slots.deliver("ShareScreen-PNG/1:iVBORw0KGgo".into());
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

/// Largest file for a peer before 0.15; see [`crate::files::LARGE_LIMIT`] for later ones.
pub const FILE_LIMIT: usize = 16 * 1024 * 1024;
pub const PNG_LIMIT: usize = 4 * 1024 * 1024;
const PNG_WIRE_LIMIT: usize = PNG_LIMIT.div_ceil(3) * 4 + 64;
const WIRE_LIMIT: u64 = crate::files::LARGE_LIMIT.div_ceil(3) * 4 + 1536;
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
/// Largest file the peer accepts.
pub fn file_limit(inner: &crate::session::SessionInner) -> u64 {
    if inner.peer_large_files.load(Ordering::SeqCst) {
        crate::files::LARGE_LIMIT
    } else {
        crate::files::LEGACY_LIMIT
    }
}
/// A peer of this app version exchanges files and images.
pub fn supports_attachments(version: &str) -> bool {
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
/// A whole attachment held in memory: a PNG, or a small file from a platform backend.
pub fn valid_wire(wire: &str) -> bool {
    if wire.len() > FILE_LIMIT.div_ceil(3) * 4 + 1536 || !wire.is_ascii() || wire.contains('\0') {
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
enum Outgoing {
    Wire(String),
    File(crate::files::Outgoing),
}
#[derive(Default)]
pub struct Attachments {
    sending: Mutex<Option<Outgoing>>,
    received_image: Mutex<Option<String>>,
    files: Mutex<std::collections::VecDeque<crate::files::ReceivedFile>>,
    incoming: Mutex<Incoming>,
    file_in: Mutex<Option<crate::files::Writer>>,
    seq: AtomicU64,
    received_ids: AtomicU64,
    pub progress: std::sync::Arc<crate::files::Progress>,
    notice: Mutex<Option<String>>,
    /// Copy and paste of files (0.15).
    pub paste: crate::paste::Paste,
    /// The attachment being sent is a file of a paste.
    sending_paste: std::sync::atomic::AtomicBool,
}
impl Attachments {
    /// Drops what waits to be sent or saved and removes received temporary files.
    fn clear(&self) {
        self.sending.lock().unwrap().take();
        self.received_image.lock().unwrap().take();
        for file in self.files.lock().unwrap().drain(..) {
            file.discard();
        }
        *self.incoming.lock().unwrap() = Incoming::default();
        self.file_in.lock().unwrap().take();
        self.progress.reset();
        self.paste.clear();
        self.sending_paste.store(false, Ordering::SeqCst);
    }
    /// A paste ended before its files arrived: the file arriving for it is dropped now, and
    /// its remaining chunks are read and ignored.
    pub(crate) fn drop_paste_file(&self) {
        let mut state = self.incoming.lock().unwrap();
        if state.paste && !state.skip {
            state.skip = true;
            self.file_in.lock().unwrap().take();
        }
    }
    pub fn offer(&self, wire: String) -> bool {
        if !valid_wire(&wire) {
            return false;
        }
        let mut pending = self.sending.lock().unwrap();
        if pending.is_some() {
            return false;
        }
        *pending = Some(Outgoing::Wire(wire));
        true
    }
    /// Queues a file on disk; it is read only while it is sent.
    pub fn offer_file(&self, file: crate::files::Outgoing) -> Result<(), String> {
        if !crate::files::valid_name(&file.name) {
            return Err("檔名無效".into());
        }
        let mut pending = self.sending.lock().unwrap();
        if pending.is_some() || self.sending_now() {
            return Err("上一個檔案仍在傳送".into());
        }
        *pending = Some(Outgoing::File(file));
        Ok(())
    }
    fn sending_now(&self) -> bool {
        let total = self.progress.send_total.load(Ordering::Relaxed);
        total != 0 && self.progress.sent.load(Ordering::Relaxed) < total
    }
    pub fn deliver(&self, wire: String) {
        *self.received_image.lock().unwrap() = Some(wire)
    }
    /// A received PNG, or a small file wire delivered by [`Attachments::deliver`].
    pub fn take(&self) -> Option<String> {
        self.received_image.lock().unwrap().take()
    }
    /// Received files, oldest first.
    pub fn files(&self) -> Vec<crate::files::ReceivedFile> {
        self.files.lock().unwrap().iter().cloned().collect()
    }
    /// Removes a received file from the queue; the caller saves or discards it.
    pub fn take_file(&self, id: u64) -> Option<crate::files::ReceivedFile> {
        let mut files = self.files.lock().unwrap();
        let at = files.iter().position(|f| f.id == id)?;
        files.remove(at)
    }
    /// Puts back a file whose save failed, at its old place by id.
    pub fn restore_file(&self, file: crate::files::ReceivedFile) {
        let mut files = self.files.lock().unwrap();
        let at = files
            .iter()
            .position(|f| f.id > file.id)
            .unwrap_or(files.len());
        files.insert(at, file);
    }
    /// The latest problem with a transfer, once.
    pub fn take_notice(&self) -> Option<String> {
        self.notice.lock().unwrap().take()
    }
    pub(crate) fn note(&self, text: impl Into<String>) {
        *self.notice.lock().unwrap() = Some(text.into());
    }
    pub fn start(
        &self,
        backend: Option<&dyn ClipboardBackend>,
        limit: u64,
    ) -> Option<Box<dyn Iterator<Item = ControlMsg> + Send>> {
        if self.sending_paste.swap(false, Ordering::SeqCst) {
            self.paste.sent_one();
        }
        if let Some(file) = self.paste.take_outgoing() {
            self.sending_paste.store(true, Ordering::SeqCst);
            let transfer = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
            return match crate::files::chunks(&file, limit, transfer, self.progress.clone()) {
                // A cancelled paste stops in the middle of its file.
                Ok(chunks) => Some(self.paste.until_stopped(chunks)),
                Err(e) => {
                    self.sending_paste.store(false, Ordering::SeqCst);
                    self.paste.send_failed(e);
                    None
                }
            };
        }
        let next = self
            .sending
            .lock()
            .unwrap()
            .take()
            .or_else(|| backend?.take_file().map(Outgoing::File))
            .or_else(|| backend?.take_attachment().map(Outgoing::Wire))?;
        let transfer = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        match next {
            Outgoing::File(file) => {
                match crate::files::chunks(&file, limit, transfer, self.progress.clone()) {
                    Ok(chunks) => Some(chunks),
                    Err(e) => {
                        if let Some(backend) = backend {
                            backend.file_failed(&e);
                        }
                        self.note(e);
                        None
                    }
                }
            }
            Outgoing::Wire(wire) => {
                if !valid_wire(&wire) {
                    return None;
                }
                let count = wire.len().div_ceil(CHUNK_BYTES) as u16;
                Some(Box::new((0..count).map(move |index| {
                    let offset = index as usize * CHUNK_BYTES;
                    ControlMsg::AttachmentChunk {
                        transfer,
                        index,
                        count,
                        data: wire.as_bytes()[offset..wire.len().min(offset + CHUNK_BYTES)]
                            .to_vec(),
                    }
                })))
            }
        }
    }
    /// Takes one chunk. Returns a completed in-memory attachment (a PNG); a completed file
    /// joins the queue, or goes to `backend` when it takes files.
    pub fn accept(
        &self,
        transfer: u64,
        index: u16,
        count: u16,
        data: Vec<u8>,
        backend: Option<&dyn ClipboardBackend>,
    ) -> Result<Option<String>, String> {
        if count == 0
            || index >= count
            || count as u64 > WIRE_LIMIT.div_ceil(CHUNK_BYTES as u64)
            || data.is_empty()
            || data.len() > CHUNK_BYTES
            || (index + 1 < count && data.len() != CHUNK_BYTES)
        {
            return Err("invalid attachment chunk".into());
        }
        let mut state = self.incoming.lock().unwrap();
        let mut file_in = self.file_in.lock().unwrap();
        if index == 0 {
            *state = Incoming {
                transfer,
                count,
                ..Default::default()
            };
            file_in.take();
            if data.starts_with(crate::files::PREFIX.as_bytes()) {
                state.file = true;
                state.paste = self.paste.receiving();
                if !state.paste && self.files.lock().unwrap().len() >= crate::files::QUEUE_LIMIT {
                    state.skip = true;
                    self.note("待收檔案已滿，請先另存或略過");
                } else {
                    match crate::files::Writer::create(transfer) {
                        Ok(writer) => *file_in = Some(writer),
                        Err(e) => {
                            state.skip = true;
                            self.note(e);
                        }
                    }
                }
                self.progress.received.store(0, Ordering::Relaxed);
                self.progress
                    .receive_total
                    .store(count as u32, Ordering::Relaxed);
            } else if count as usize > PNG_WIRE_LIMIT.div_ceil(CHUNK_BYTES) {
                *state = Incoming::default();
                return Err("attachment too large".into());
            }
        }
        if transfer != state.transfer || count != state.count || index != state.next {
            *state = Incoming::default();
            file_in.take();
            return Ok(None);
        }
        state.next += 1;
        let done = state.next == count;
        if state.file {
            self.progress
                .received
                .store(state.next as u32, Ordering::Relaxed);
            if state.skip {
                if done {
                    *state = Incoming::default();
                }
                return Ok(None);
            }
            let writer = file_in.as_mut().ok_or("attachment closed")?;
            if let Err(e) = writer.push(&data) {
                file_in.take();
                *state = Incoming::default();
                return if e.starts_with("invalid") || e.contains("large") {
                    Err(e)
                } else {
                    self.note(e);
                    Ok(None)
                };
            }
            if !done {
                return Ok(None);
            }
            let of_paste = state.paste;
            *state = Incoming::default();
            let id = self.received_ids.fetch_add(1, Ordering::Relaxed) + 1;
            let received = file_in.take().ok_or("attachment closed")?.finish(id);
            let file = match received {
                Ok(file) => file,
                Err(e) if e.starts_with("invalid") => return Err(e),
                Err(e) => {
                    self.note(e);
                    return Ok(None);
                }
            };
            let file = match self.paste.receive(file) {
                Ok(()) => return Ok(None),
                Err(file) if of_paste => {
                    // The rest of a paste that ended while this file arrived.
                    file.discard();
                    return Ok(None);
                }
                Err(file) => file,
            };
            let file = match backend {
                Some(backend) => match backend.receive_file(file) {
                    Ok(()) => return Ok(None),
                    Err(file) => file,
                },
                None => file,
            };
            self.files.lock().unwrap().push_back(file);
            return Ok(None);
        }
        if state.data.len() + data.len() > PNG_WIRE_LIMIT {
            *state = Incoming::default();
            return Err("attachment too large".into());
        }
        state.data.extend(data);
        if !done {
            return Ok(None);
        }
        let wire = String::from_utf8(std::mem::take(&mut *state).data)
            .map_err(|_| "invalid attachment")?;
        Ok(valid_wire(&wire).then_some(wire))
    }
}

#[test]
fn an_interrupted_or_refused_file_leaves_no_temporary_copy() {
    let a = Attachments::default();
    let wire = format!("{}YQ==:{}", crate::files::PREFIX, "QUJD".repeat(4096));
    let bytes = wire.as_bytes();
    let count = bytes.len().div_ceil(CHUNK_BYTES) as u16;
    a.accept(5, 0, count, bytes[..CHUNK_BYTES].to_vec(), None)
        .unwrap();
    let partial = a
        .file_in
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .temp_path()
        .to_owned();
    assert!(partial.exists());
    a.clear();
    assert!(!partial.exists(), "switching off removes a partial file");
    // A new transfer replaces an unfinished one.
    a.accept(6, 0, count, bytes[..CHUNK_BYTES].to_vec(), None)
        .unwrap();
    let partial = a
        .file_in
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .temp_path()
        .to_owned();
    a.accept(7, 0, count, bytes[..CHUNK_BYTES].to_vec(), None)
        .unwrap();
    assert!(!partial.exists());
    a.clear();
    // A full queue reads and drops a ninth file without failing the session.
    for transfer in 0..(crate::files::QUEUE_LIMIT as u64 + 1) {
        for index in 0..count {
            let at = index as usize * CHUNK_BYTES;
            let piece = bytes[at..bytes.len().min(at + CHUNK_BYTES)].to_vec();
            a.accept(10 + transfer, index, count, piece, None).unwrap();
        }
    }
    assert_eq!(a.files().len(), crate::files::QUEUE_LIMIT);
    assert!(a.take_notice().unwrap().contains("已滿"));
    let kept: Vec<_> = a.files().iter().map(|f| f.temp_path().to_owned()).collect();
    a.clear();
    assert!(kept.iter().all(|p| !p.exists()));
}
#[test]
fn attachment_stops_and_bounds_reassembly() {
    let a = Attachments::default();
    assert!(a
        .accept(1, 0, u16::MAX, vec![0; CHUNK_BYTES], None)
        .is_err());
    assert!(a
        .accept(1, 0, 2, vec![0; CHUNK_BYTES], None)
        .unwrap()
        .is_none());
    a.clear();
    assert!(a.accept(1, 1, 2, vec![0], None).unwrap().is_none());
    assert!(
        a.accept(1, 0, 700, vec![0; CHUNK_BYTES], None).is_err(),
        "only files may be larger than a PNG"
    );
    assert!(!a.offer("plain text".to_string()));
    assert!(a.offer("ShareScreen-File/1:eA==:YWJj".to_string()));
    assert!(!a.offer("ShareScreen-File/1:eA==:YWJj".to_string()));
    a.clear();
    assert!(a.start(None, crate::files::LARGE_LIMIT).is_none());
}
