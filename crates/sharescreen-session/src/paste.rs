//! Copy and paste of files (0.15). A copy only announces names and sizes; the files move
//! when someone pastes, through the same streamed file chunks as the older send button.
//!
//! - Paste on the controller (the Mac) of files the agent copied: the controller asks with
//!   `FilePasteRequest`, the agent sends the files, and the controller puts them on its
//!   clipboard before it pastes ([`request`], then [`Status`] turns `ready`).
//! - Paste on the agent (Windows) of files the controller copied: the controller pushes them
//!   (`ClipboardFiles` with `push`), the agent puts them on its clipboard and answers
//!   `FilePasteReady`; only then does the controller send the paste key ([`push`]).
//!
//! Used only when both Hellos list `FEATURE_FILE_PASTE`. Nothing here sends a key: the
//! application decides when to paste, and pastes nothing after a failure or a cancel.
use crate::files::{Outgoing, ReceivedFile};
use crate::session::SessionInner;
use sharescreen_protocol::{frames::PasteFile, ControlMsg};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};

/// Most files in one copy.
pub const MAX_FILES: usize = 32;
/// Most bytes of names in one announcement, inside one control frame.
const NAME_BYTES: usize = 8 * 1024;
/// The reason a person's cancel sends in `FilePasteFailed`; either end shows it as `cancelled`.
pub const CANCELLED: &str = "已取消貼上";

/// What a paste is doing, for the interface.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Status {
    /// `idle`, `receiving`, `ready`, `sending`, `delivered`, `failed` or `cancelled`.
    pub phase: &'static str,
    pub transfer: u64,
    /// Files of this paste, and how many have arrived or left.
    pub names: Vec<String>,
    pub done: usize,
    /// Where the received files are, once `ready` on the controller.
    pub paths: Vec<String>,
    pub error: Option<String>,
}

struct Incoming {
    transfer: u64,
    expected: Vec<PasteFile>,
    dir: PathBuf,
    got: Vec<PathBuf>,
}

#[derive(Default)]
pub struct Paste {
    /// This end's copied files, as announced.
    local: Mutex<Option<(u64, Vec<Outgoing>)>>,
    /// The peer's copied files, as it announced them.
    remote: Mutex<Option<(u64, Vec<PasteFile>)>>,
    incoming: Mutex<Option<Incoming>>,
    outgoing: Mutex<VecDeque<Outgoing>>,
    /// The transfer whose files are being sent, for counting.
    sending: Mutex<Option<(u64, usize)>>,
    /// The files being sent were pushed, and the peer's `FilePasteReady` ends the paste; files
    /// it asked for end the paste when the last one leaves.
    awaits_ready: AtomicBool,
    status: Mutex<Status>,
    seq: AtomicU64,
    /// Every expected file arrived; [`after_accept`] finishes the paste.
    complete: AtomicBool,
    /// A file of an outgoing paste could not be read; the writer tells the peer.
    send_failure: Mutex<Option<(u64, String)>>,
    /// Counts pastes that ended early; a file being sent stops when it changes.
    stopped: Arc<AtomicU64>,
    /// The folder of the files last put on the clipboard, removed by the next paste.
    delivered: Mutex<Option<PathBuf>>,
}

impl Paste {
    /// The chunks of a paste file, cut short when the paste ends early.
    pub(crate) fn until_stopped(
        &self,
        chunks: Box<dyn Iterator<Item = ControlMsg> + Send>,
    ) -> Box<dyn Iterator<Item = ControlMsg> + Send> {
        let stopped = self.stopped.clone();
        let now = stopped.load(Ordering::SeqCst);
        Box::new(chunks.take_while(move |_| stopped.load(Ordering::SeqCst) == now))
    }
    /// Ends the files of a paste on their way: the one being sent stops, the one arriving is
    /// dropped.
    fn stop_files(&self, attachments: &crate::clipboard::Attachments) {
        self.stopped.fetch_add(1, Ordering::SeqCst);
        attachments.drop_paste_file();
    }
    /// The next file to send for a paste, before any other attachment.
    pub(crate) fn take_outgoing(&self) -> Option<Outgoing> {
        self.outgoing.lock().unwrap().pop_front()
    }
    /// A file of an outgoing paste left completely.
    /// An outgoing paste file could not be read: the paste stops here and on the peer.
    pub(crate) fn send_failed(&self, reason: String) {
        let Some((transfer, _)) = self.sending.lock().unwrap().take() else {
            return;
        };
        self.outgoing.lock().unwrap().clear();
        self.fail(transfer, reason.clone());
        *self.send_failure.lock().unwrap() = Some((transfer, reason));
    }
    /// The failure [`Paste::send_failed`] recorded, as the message for the peer.
    pub(crate) fn take_send_failure(&self) -> Option<ControlMsg> {
        let (transfer, reason) = self.send_failure.lock().unwrap().take()?;
        Some(ControlMsg::FilePasteFailed { transfer, reason })
    }
    pub(crate) fn sent_one(&self) {
        let mut sending = self.sending.lock().unwrap();
        let Some((transfer, left)) = sending.as_mut() else {
            return;
        };
        *left = left.saturating_sub(1);
        let mut status = self.status.lock().unwrap();
        if status.transfer == *transfer && status.phase == "sending" {
            status.done += 1;
        }
        if *left == 0 {
            *sending = None;
            if status.phase == "sending" && !self.awaits_ready.load(Ordering::SeqCst) {
                status.phase = "delivered";
            }
        }
    }
    pub(crate) fn receiving(&self) -> bool {
        self.incoming.lock().unwrap().is_some()
    }
    /// Takes a received file for the paste in progress. A file other than the next one
    /// announced fails the paste. Returns the file when no paste is receiving.
    pub(crate) fn receive(&self, file: ReceivedFile) -> Result<(), ReceivedFile> {
        let mut incoming = self.incoming.lock().unwrap();
        let Some(paste) = incoming.as_mut() else {
            return Err(file);
        };
        let transfer = paste.transfer;
        let failure = match paste.expected.get(paste.got.len()) {
            Some(next) if next.name == file.name && next.size == file.size => {
                let target = unique(&paste.dir, &file.display_name());
                match file.move_to(&target) {
                    Ok(()) => {
                        paste.got.push(target);
                        None
                    }
                    Err(e) => Some(e),
                }
            }
            _ => {
                file.discard();
                Some("收到的檔案與複製的不同".to_string())
            }
        };
        if let Some(e) = failure {
            *incoming = None;
            drop(incoming);
            self.fail(transfer, e);
            return Ok(());
        }
        let mut status = self.status.lock().unwrap();
        if status.transfer == transfer {
            status.done = paste.got.len();
        }
        if paste.got.len() == paste.expected.len() {
            self.complete.store(true, Ordering::SeqCst);
        }
        Ok(())
    }
    fn fail(&self, transfer: u64, reason: String) {
        let mut status = self.status.lock().unwrap();
        if status.transfer == transfer && !matches!(status.phase, "failed" | "cancelled") {
            status.phase = if reason == CANCELLED {
                "cancelled"
            } else {
                "failed"
            };
            status.error = Some(reason);
        }
    }
    /// Forgets everything: sharing stopped or the session ended. Files already handed to a
    /// clipboard stay; a paste half received is removed.
    pub(crate) fn clear(&self) {
        self.local.lock().unwrap().take();
        self.remote.lock().unwrap().take();
        if let Some(paste) = self.incoming.lock().unwrap().take() {
            let _ = std::fs::remove_dir_all(paste.dir);
        }
        self.outgoing.lock().unwrap().clear();
        self.sending.lock().unwrap().take();
        self.stopped.fetch_add(1, Ordering::SeqCst);
        self.complete.store(false, Ordering::SeqCst);
        self.send_failure.lock().unwrap().take();
        *self.status.lock().unwrap() = Status {
            phase: "idle",
            ..Default::default()
        };
    }
    /// The peer copied text or a picture: its earlier files are gone, and this end's copied
    /// files are older than the peer's copy, so a paste on the peer is its own paste.
    pub(crate) fn remote_replaced(&self) {
        self.remote.lock().unwrap().take();
        self.local.lock().unwrap().take();
    }
    pub fn status(&self) -> Status {
        let mut status = self.status.lock().unwrap().clone();
        if status.phase.is_empty() {
            status.phase = "idle";
        }
        status
    }
    /// The peer's copied files, if its clipboard holds files now.
    pub fn remote_files(&self) -> Option<Vec<PasteFile>> {
        self.remote.lock().unwrap().as_ref().map(|(_, f)| f.clone())
    }
    /// The id of the peer's copy of files, which changes with each copy.
    pub fn remote_transfer(&self) -> Option<u64> {
        self.remote.lock().unwrap().as_ref().map(|(t, _)| *t)
    }
    /// This end announced copied files that a paste on the peer would use.
    pub fn has_local(&self) -> bool {
        self.local.lock().unwrap().is_some()
    }
    fn begin_incoming(&self, transfer: u64, expected: Vec<PasteFile>) -> Result<(), String> {
        let dir = crate::files::paste_dir(transfer)?;
        if let Some(old) = self.incoming.lock().unwrap().replace(Incoming {
            transfer,
            expected: expected.clone(),
            dir,
            got: Vec::new(),
        }) {
            let _ = std::fs::remove_dir_all(old.dir);
        }
        self.complete.store(false, Ordering::SeqCst);
        *self.status.lock().unwrap() = Status {
            phase: "receiving",
            transfer,
            names: expected.into_iter().map(|f| f.name).collect(),
            ..Default::default()
        };
        Ok(())
    }
}

/// `dir/name`, or `dir/name 2.ext` and so on when two copied files share a name.
fn unique(dir: &std::path::Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let path = std::path::Path::new(name);
    let stem = path
        .file_stem()
        .map_or(name.into(), |s| s.to_string_lossy());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem} {n}{ext}")))
        .find(|p| !p.exists())
        .expect("a free name")
}

/// Both ends paste files and clipboard sharing is on.
pub fn available(inner: &SessionInner, agent: bool) -> bool {
    inner.peer_file_paste.load(Ordering::SeqCst)
        && inner.clipboard.active(agent)
        && crate::clipboard::modern(inner)
}

fn checked(inner: &SessionInner, files: &[Outgoing]) -> Result<Vec<PasteFile>, String> {
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(format!("一次最多貼上 {MAX_FILES} 個檔案"));
    }
    let limit = crate::clipboard::file_limit(inner);
    let mut names = 0;
    let mut list = Vec::with_capacity(files.len());
    for file in files {
        if !crate::files::valid_name(&file.name) {
            return Err("檔名無效".into());
        }
        let meta = std::fs::symlink_metadata(&file.path).map_err(|_| "找不到複製的檔案")?;
        if meta.is_dir() {
            return Err("資料夾無法貼上，請複製其中的檔案".into());
        }
        if !meta.is_file() {
            return Err("只能貼上一般檔案".into());
        }
        if meta.len() > limit {
            return Err(format!("單一檔案最多 {} MiB", limit >> 20));
        }
        names += file.name.len();
        list.push(PasteFile {
            name: file.name.clone(),
            size: meta.len(),
        });
    }
    if names > NAME_BYTES {
        return Err("檔名太長，請少選幾個檔案".into());
    }
    Ok(list)
}

/// Announces files this end just copied. Replaces an earlier announcement.
pub fn announce(inner: &SessionInner, agent: bool, files: Vec<Outgoing>) -> Result<u64, String> {
    if !available(inner, agent) {
        return Err("請先連線並啟用共用剪貼簿".into());
    }
    let paste = &inner.clipboard.attachments.paste;
    let list = match checked(inner, &files) {
        Ok(list) => list,
        Err(e) => {
            // The peer must not paste what was copied before.
            withdraw(inner, agent);
            return Err(e);
        }
    };
    let transfer = paste.seq.fetch_add(1, Ordering::Relaxed) + 1;
    *paste.local.lock().unwrap() = Some((transfer, files));
    inner
        .try_enqueue(ControlMsg::ClipboardFiles {
            transfer,
            files: list,
            push: false,
        })
        .map_err(|e| e.to_string())?;
    Ok(transfer)
}

/// This end's clipboard no longer holds the announced files.
pub fn withdraw(inner: &SessionInner, agent: bool) {
    let paste = &inner.clipboard.attachments.paste;
    let Some((transfer, _)) = paste.local.lock().unwrap().take() else {
        return;
    };
    if available(inner, agent) {
        let _ = inner.try_enqueue(ControlMsg::ClipboardFiles {
            transfer,
            files: Vec::new(),
            push: false,
        });
    }
}

/// Controller: asks for the peer's copied files to paste them here. Watch [`Status`].
pub fn request(inner: &SessionInner) -> Result<u64, String> {
    if !available(inner, false) {
        return Err("請先連線並啟用共用剪貼簿".into());
    }
    let paste = &inner.clipboard.attachments.paste;
    let (transfer, files) = paste
        .remote
        .lock()
        .unwrap()
        .clone()
        .ok_or("對方剪貼簿沒有檔案")?;
    paste.begin_incoming(transfer, files)?;
    inner
        .try_enqueue(ControlMsg::FilePasteRequest { transfer })
        .map_err(|e| e.to_string())?;
    Ok(transfer)
}

/// Controller: sends this end's copied files for a paste on the peer. Watch [`Status`] for
/// `delivered` before sending the paste key.
pub fn push(inner: &SessionInner) -> Result<u64, String> {
    if !available(inner, false) {
        return Err("請先連線並啟用共用剪貼簿".into());
    }
    let paste = &inner.clipboard.attachments.paste;
    let (transfer, files) = paste
        .local
        .lock()
        .unwrap()
        .clone()
        .ok_or("剪貼簿沒有檔案")?;
    let list = checked(inner, &files)?;
    start_sending(paste, transfer, files, true);
    inner
        .try_enqueue(ControlMsg::ClipboardFiles {
            transfer,
            files: list,
            push: true,
        })
        .map_err(|e| e.to_string())?;
    Ok(transfer)
}

fn start_sending(paste: &Paste, transfer: u64, files: Vec<Outgoing>, pushed: bool) {
    paste.awaits_ready.store(pushed, Ordering::SeqCst);
    *paste.status.lock().unwrap() = Status {
        phase: "sending",
        transfer,
        names: files.iter().map(|f| f.name.clone()).collect(),
        ..Default::default()
    };
    *paste.sending.lock().unwrap() = Some((transfer, files.len()));
    let mut queue = paste.outgoing.lock().unwrap();
    queue.clear();
    queue.extend(files);
}

/// Gives up on the paste in progress, on both ends.
pub fn cancel(inner: &SessionInner, reason: &str) {
    let paste = &inner.clipboard.attachments.paste;
    let transfer = paste.status.lock().unwrap().transfer;
    if let Some(old) = paste.incoming.lock().unwrap().take() {
        let _ = std::fs::remove_dir_all(old.dir);
    }
    paste.outgoing.lock().unwrap().clear();
    paste.sending.lock().unwrap().take();
    paste.stop_files(&inner.clipboard.attachments);
    paste.fail(transfer, reason.into());
    if transfer != 0 && inner.peer_file_paste.load(Ordering::SeqCst) {
        let _ = inner.try_enqueue(ControlMsg::FilePasteFailed {
            transfer,
            reason: reason.into(),
        });
    }
}

/// Agent: reports files the person copied here.
pub fn poll(inner: &SessionInner) {
    let Some(backend) = &inner.limits.clipboard else {
        return;
    };
    if !available(inner, true) {
        return;
    }
    match backend.take_local_files() {
        Some(files) if files.is_empty() => withdraw(inner, true),
        Some(files) => {
            if let Err(e) = announce(inner, true, files) {
                inner.clipboard.attachments.note(e);
            }
        }
        None => {}
    }
}

/// Handles the paste messages from the peer.
pub fn handle(inner: &SessionInner, agent: bool, msg: ControlMsg) -> Result<(), String> {
    let paste = &inner.clipboard.attachments.paste;
    if !inner.peer_file_paste.load(Ordering::SeqCst) {
        return Err("unexpected-file-paste".into());
    }
    if !available(inner, agent) {
        return Ok(());
    }
    match msg {
        ControlMsg::ClipboardFiles {
            transfer,
            files,
            push,
        } => {
            if files.len() > MAX_FILES
                || files.iter().map(|f| f.name.len()).sum::<usize>() > NAME_BYTES
                || files.iter().any(|f| {
                    !crate::files::valid_name(&f.name) || f.size > crate::files::LARGE_LIMIT
                })
            {
                return Err("invalid clipboard files".into());
            }
            if push && (files.is_empty() || !agent) {
                return Err("unexpected file push".into());
            }
            *paste.remote.lock().unwrap() = (!files.is_empty()).then(|| (transfer, files.clone()));
            if !push && !files.is_empty() {
                // The peer copied files after this end did.
                paste.local.lock().unwrap().take();
            }
            if push {
                if let Err(e) = paste.begin_incoming(transfer, files) {
                    let _ = inner.try_enqueue(ControlMsg::FilePasteFailed {
                        transfer,
                        reason: e,
                    });
                }
            }
            Ok(())
        }
        ControlMsg::FilePasteRequest { transfer } => {
            let files = paste
                .local
                .lock()
                .unwrap()
                .clone()
                .filter(|(t, _)| *t == transfer)
                .map(|(_, f)| f);
            match files {
                Some(files) => {
                    start_sending(paste, transfer, files, false);
                    Ok(())
                }
                None => inner
                    .try_enqueue(ControlMsg::FilePasteFailed {
                        transfer,
                        reason: "複製的檔案已不在剪貼簿".into(),
                    })
                    .map_err(|e| e.to_string()),
            }
        }
        ControlMsg::FilePasteReady { transfer } => {
            let mut status = paste.status.lock().unwrap();
            if status.transfer == transfer && status.phase == "sending" {
                status.phase = "delivered";
            }
            Ok(())
        }
        ControlMsg::FilePasteFailed { transfer, reason } => {
            let ours = paste.status.lock().unwrap().transfer == transfer;
            if ours {
                if let Some(old) = paste.incoming.lock().unwrap().take() {
                    let _ = std::fs::remove_dir_all(old.dir);
                }
                paste.outgoing.lock().unwrap().clear();
                paste.sending.lock().unwrap().take();
                paste.stop_files(&inner.clipboard.attachments);
                paste.fail(transfer, reason.chars().take(200).collect());
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// After a received chunk: finishes a paste whose files all arrived. The agent puts them on
/// its clipboard and answers; the controller marks them `ready` for the application.
pub fn after_accept(inner: &SessionInner, agent: bool) {
    let paste = &inner.clipboard.attachments.paste;
    if !paste.complete.swap(false, Ordering::SeqCst) {
        return;
    }
    let Some(done) = paste.incoming.lock().unwrap().take() else {
        return;
    };
    let transfer = done.transfer;
    let backend = inner.limits.clipboard.as_ref().filter(|_| agent);
    let result = match backend {
        Some(backend) => backend.paste_files(&done.got),
        None => Ok(()),
    };
    let mut status = paste.status.lock().unwrap();
    if status.transfer != transfer {
        return;
    }
    match result {
        Ok(()) => {
            // Those files were pasted by now; these replace them on the clipboard.
            if let Some(old) = paste.delivered.lock().unwrap().replace(done.dir.clone()) {
                let _ = std::fs::remove_dir_all(old);
            }
            status.phase = "ready";
            status.paths = done
                .got
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            drop(status);
            if agent {
                let _ = inner.try_enqueue(ControlMsg::FilePasteReady { transfer });
            }
        }
        Err(e) => {
            status.phase = "failed";
            status.error = Some(e.clone());
            drop(status);
            let _ = std::fs::remove_dir_all(&done.dir);
            let _ = inner.try_enqueue(ControlMsg::FilePasteFailed {
                transfer,
                reason: e,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_names_get_numbered() {
        let dir = std::env::temp_dir().join(format!("ss-paste-unique-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"1").unwrap();
        assert_eq!(unique(&dir, "a.txt"), dir.join("a 2.txt"));
        assert_eq!(unique(&dir, "b"), dir.join("b"));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn chunks_of(name: &str, bytes: &[u8]) -> Vec<ControlMsg> {
        let dir = std::env::temp_dir().join(format!("ss-paste-chunks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let file = Outgoing {
            path,
            name: name.into(),
        };
        let progress = std::sync::Arc::default();
        let chunks: Vec<_> = crate::files::chunks(&file, crate::files::LARGE_LIMIT, 1, progress)
            .unwrap()
            .collect();
        let _ = std::fs::remove_dir_all(dir);
        chunks
    }
    fn feed(a: &crate::clipboard::Attachments, chunk: ControlMsg) {
        let ControlMsg::AttachmentChunk {
            transfer,
            index,
            count,
            data,
        } = chunk
        else {
            panic!("not a chunk")
        };
        a.accept(transfer, index, count, data, None).unwrap();
    }

    #[test]
    fn a_file_arriving_when_its_paste_ends_is_dropped() {
        let bytes = vec![7u8; 300_000];
        let chunks = chunks_of("x.bin", &bytes);
        assert!(chunks.len() > 2);
        let a = crate::clipboard::Attachments::default();
        let expected = vec![PasteFile {
            name: "x.bin".into(),
            size: bytes.len() as u64,
        }];
        a.paste.begin_incoming(9, expected.clone()).unwrap();
        let mut rest = chunks.clone().into_iter();
        feed(&a, rest.next().unwrap());
        // Cancelled here: the paste is gone and the file stops.
        a.paste.incoming.lock().unwrap().take();
        a.paste.stop_files(&a);
        rest.for_each(|c| feed(&a, c));
        assert!(a.files().is_empty(), "not the save queue");

        // Without the early stop, the finished file is still not offered for saving.
        a.paste.begin_incoming(10, expected).unwrap();
        let mut rest = chunks.into_iter();
        feed(&a, rest.next().unwrap());
        a.paste.incoming.lock().unwrap().take();
        rest.for_each(|c| feed(&a, c));
        assert!(a.files().is_empty());
    }

    #[test]
    fn files_asked_for_end_when_the_last_leaves_and_pushed_ones_wait_for_ready() {
        let paste = Paste::default();
        let file = Outgoing {
            path: "/nowhere".into(),
            name: "a".into(),
        };
        start_sending(&paste, 3, vec![file.clone(), file.clone()], false);
        paste.sent_one();
        assert_eq!(paste.status().phase, "sending");
        paste.sent_one();
        assert_eq!(paste.status().phase, "delivered");
        start_sending(&paste, 4, vec![file], true);
        paste.sent_one();
        assert_eq!(
            paste.status().phase,
            "sending",
            "FilePasteReady ends a push"
        );
    }

    #[test]
    fn a_file_being_sent_stops_when_its_paste_ends() {
        let paste = Paste::default();
        let a = crate::clipboard::Attachments::default();
        let mut chunks =
            paste.until_stopped(Box::new(chunks_of("y.bin", &[1u8; 300_000]).into_iter()));
        assert!(chunks.next().is_some());
        paste.stop_files(&a);
        assert!(chunks.next().is_none());
    }
}
