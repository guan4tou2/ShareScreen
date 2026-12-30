//! Files shared during a session (0.15): streamed from disk on the sending end and into a
//! private temporary file on the receiving end, so neither holds a whole file in memory.
//!
//! The wire format is unchanged from 0.14 (`ShareScreen-File/1:<name>:<data>`, both base64,
//! cut into [`CHUNK_BYTES`] pieces), so a 0.14 peer still exchanges files up to
//! [`LEGACY_LIMIT`]. Larger files go only to a peer whose Hello lists
//! [`sharescreen_protocol::frames::FEATURE_LARGE_FILES`].
use crate::clipboard::CHUNK_BYTES;
use base64::{engine::general_purpose::STANDARD, Engine};
use sharescreen_protocol::ControlMsg;
use std::{
    fs::File,
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, AtomicU64, Ordering},
        Arc,
    },
};

pub const PREFIX: &str = "ShareScreen-File/1:";
/// Largest file sent to or accepted from a 0.15 peer.
pub const LARGE_LIMIT: u64 = 256 * 1024 * 1024;
/// Largest file a peer before 0.15 accepts.
pub const LEGACY_LIMIT: u64 = crate::clipboard::FILE_LIMIT as u64;
/// Received files waiting for a person to save or skip.
pub const QUEUE_LIMIT: usize = 8;
/// Longest file name, in UTF-8 bytes.
pub const NAME_LIMIT: usize = 1024;
/// Raw bytes read per step: a multiple of 3, so the pieces' base64 joins into the whole's.
const READ_STEP: usize = CHUNK_BYTES / 4 * 3;

/// Chunks of a wire carrying `size` bytes under a name of `name_bytes` bytes.
pub fn chunk_count(name_bytes: usize, size: u64) -> u64 {
    let wire = (PREFIX.len() + name_bytes.div_ceil(3) * 4 + 1) as u64 + size.div_ceil(3) * 4;
    wire.div_ceil(CHUNK_BYTES as u64)
}

/// Transfer progress in chunks, for the interface.
#[derive(Default)]
pub struct Progress {
    pub sent: AtomicU32,
    pub send_total: AtomicU32,
    pub received: AtomicU32,
    pub receive_total: AtomicU32,
}
impl Progress {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "sent": self.sent.load(Ordering::Relaxed),
            "send_total": self.send_total.load(Ordering::Relaxed),
            "received": self.received.load(Ordering::Relaxed),
            "receive_total": self.receive_total.load(Ordering::Relaxed),
        })
    }
    pub(crate) fn reset(&self) {
        for value in [
            &self.sent,
            &self.send_total,
            &self.received,
            &self.receive_total,
        ] {
            value.store(0, Ordering::Relaxed);
        }
    }
}

/// A file someone chose to send: read from disk only while it is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    pub path: PathBuf,
    pub name: String,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= NAME_LIMIT && !name.contains('\0')
}

/// The chunks of `file`, read lazily. Refuses what is not a regular file, a file over
/// `limit`, or a bad name. A file that shrinks while it is sent ends the transfer early; the
/// receiver then drops the partial copy.
pub(crate) fn chunks(
    file: &Outgoing,
    limit: u64,
    transfer: u64,
    progress: Arc<Progress>,
) -> Result<Box<dyn Iterator<Item = ControlMsg> + Send>, String> {
    if !valid_name(&file.name) {
        return Err("檔名無效".into());
    }
    let info = file
        .path
        .symlink_metadata()
        .map_err(|_| "無法讀取檔案".to_string())?;
    if !info.is_file() {
        return Err("只接受一般檔案".into());
    }
    let size = info.len();
    if size > limit {
        return Err(format!("對方只接受 {} MiB 內的檔案", limit >> 20));
    }
    let count = chunk_count(file.name.len(), size);
    let count = u16::try_from(count).map_err(|_| "檔案過大".to_string())?;
    let reader = File::open(&file.path).map_err(|_| "無法開啟檔案".to_string())?;
    progress.sent.store(0, Ordering::Relaxed);
    progress.send_total.store(count as u32, Ordering::Relaxed);
    let pending = format!("{PREFIX}{}:", STANDARD.encode(&file.name)).into_bytes();
    Ok(Box::new(Stream {
        reader,
        pending,
        left: size,
        index: 0,
        count,
        transfer,
        progress,
    }))
}

struct Stream {
    reader: File,
    pending: Vec<u8>,
    left: u64,
    index: u16,
    count: u16,
    transfer: u64,
    progress: Arc<Progress>,
}
impl Iterator for Stream {
    type Item = ControlMsg;
    fn next(&mut self) -> Option<ControlMsg> {
        if self.index >= self.count {
            return None;
        }
        let mut raw = vec![0; READ_STEP];
        while self.pending.len() < CHUNK_BYTES && self.left > 0 {
            let want = self.left.min(READ_STEP as u64) as usize;
            if self.reader.read_exact(&mut raw[..want]).is_err() {
                // The file changed under us: stop; the receiver drops the partial copy.
                self.index = self.count;
                return None;
            }
            self.left -= want as u64;
            self.pending
                .extend_from_slice(STANDARD.encode(&raw[..want]).as_bytes());
        }
        let take = self.pending.len().min(CHUNK_BYTES);
        if take == 0 {
            self.index = self.count;
            return None;
        }
        let data: Vec<u8> = self.pending.drain(..take).collect();
        let index = self.index;
        self.index += 1;
        self.progress
            .sent
            .store(self.index as u32, Ordering::Relaxed);
        Some(ControlMsg::AttachmentChunk {
            transfer: self.transfer,
            index,
            count: self.count,
            data,
        })
    }
}

/// A received file in this process's private temporary folder.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ReceivedFile {
    pub id: u64,
    pub name: String,
    pub size: u64,
    #[serde(skip)]
    path: PathBuf,
}
impl ReceivedFile {
    /// Copies the file to `target`, which must not exist yet, then removes the temporary copy.
    pub fn save_to(&self, target: &Path) -> Result<(), String> {
        let mut from = File::open(&self.path).map_err(|_| "暫存檔已不存在".to_string())?;
        let mut to = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .map_err(|_| "無法建立檔案，請使用新檔名或檢查資料夾權限".to_string())?;
        if std::io::copy(&mut from, &mut to).is_err() || to.sync_all().is_err() {
            drop(to);
            let _ = std::fs::remove_file(target);
            return Err("寫入失敗，請檢查磁碟空間".into());
        }
        self.discard();
        Ok(())
    }
    /// Moves the file to `target`, which must not exist yet: renamed when it can be, copied
    /// otherwise.
    pub(crate) fn move_to(&self, target: &Path) -> Result<(), String> {
        if target.exists() {
            return Err("檔案已存在".into());
        }
        if std::fs::rename(&self.path, target).is_ok() {
            return Ok(());
        }
        self.save_to(target)
    }
    /// Where the unsaved copy is, for tests and diagnostics.
    pub fn temp_path(&self) -> &Path {
        &self.path
    }
    pub fn discard(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
    /// The name without path separators, control or format characters, at most 100 characters.
    pub fn display_name(&self) -> String {
        let safe: String = self
            .name
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':'))
            .filter(|c| !matches!(*c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069 | 0xFEFF))
            .take(100)
            .collect();
        if safe.is_empty() {
            "ShareScreen.bin".into()
        } else {
            safe
        }
    }
}

/// This process's folder for received files, readable only by the user. Folders that crashed
/// processes left behind are removed after a day.
fn spool() -> Result<PathBuf, String> {
    static SWEPT: std::sync::Once = std::sync::Once::new();
    let base = std::env::temp_dir();
    let dir = base.join(format!("ShareScreen-files-{}", std::process::id()));
    SWEPT.call_once(|| {
        let Ok(entries) = std::fs::read_dir(&base) else {
            return;
        };
        for entry in entries.flatten() {
            let stale = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 24 * 3600);
            if stale
                && entry.path() != dir
                && entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("ShareScreen-files-")
            {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    });
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&dir)
        .map_err(|_| "無法建立暫存資料夾".to_string())?;
    Ok(dir)
}
/// A new folder for the files of one paste (0.15), in this process's private folder. An older
/// paste's folder stays until the process ends: the application it was pasted into may still
/// be copying from it.
pub(crate) fn paste_dir(transfer: u64) -> Result<PathBuf, String> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let dir = spool()?.join(format!(
        "paste-{transfer}-{}",
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&dir)
        .map_err(|_| "無法建立暫存資料夾".to_string())?;
    Ok(dir)
}
fn private_file(path: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Decodes a file wire as it arrives, straight into a private temporary file. Dropping it
/// before [`Writer::finish`] removes the partial file.
pub(crate) struct Writer {
    file: Option<BufWriter<File>>,
    path: PathBuf,
    header: Vec<u8>,
    name: Option<String>,
    carry: Vec<u8>,
    size: u64,
    padded: bool,
}
impl Writer {
    pub(crate) fn create(id: u64) -> Result<Self, String> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let path = spool()?.join(format!(
            "{id}-{}.part",
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let file = private_file(&path).map_err(|_| "無法建立暫存檔".to_string())?;
        Ok(Self {
            file: Some(BufWriter::new(file)),
            path,
            header: Vec::new(),
            name: None,
            carry: Vec::new(),
            size: 0,
            padded: false,
        })
    }
    #[cfg(test)]
    pub(crate) fn temp_path(&self) -> &Path {
        &self.path
    }
    pub(crate) fn push(&mut self, data: &[u8]) -> Result<(), String> {
        if self.name.is_some() {
            return self.decode(data);
        }
        self.header.extend_from_slice(data);
        let prefix = PREFIX.as_bytes();
        let seen = self.header.len().min(prefix.len());
        if self.header[..seen] != prefix[..seen] {
            return Err("invalid attachment".into());
        }
        let Some(end) = self.header[seen..].iter().position(|&b| b == b':') else {
            if self.header.len() > prefix.len() + NAME_LIMIT.div_ceil(3) * 4 + 1 {
                return Err("invalid attachment".into());
            }
            return Ok(());
        };
        let name = STANDARD
            .decode(&self.header[seen..seen + end])
            .ok()
            .and_then(|raw| String::from_utf8(raw).ok())
            .filter(|n| valid_name(n))
            .ok_or("invalid attachment name")?;
        self.name = Some(name);
        let rest = self.header.split_off(seen + end + 1);
        self.header.clear();
        self.decode(&rest)
    }
    fn decode(&mut self, data: &[u8]) -> Result<(), String> {
        self.carry.extend_from_slice(data);
        let whole = self.carry.len() / 4 * 4;
        if whole == 0 {
            return Ok(());
        }
        if self.padded {
            return Err("invalid attachment data".into());
        }
        let bytes = STANDARD
            .decode(&self.carry[..whole])
            .map_err(|_| "invalid attachment data")?;
        self.padded = self.carry[whole - 1] == b'=';
        self.size += bytes.len() as u64;
        if self.size > LARGE_LIMIT {
            return Err("attachment too large".into());
        }
        self.file
            .as_mut()
            .ok_or("attachment closed")?
            .write_all(&bytes)
            .map_err(|_| "寫入暫存檔失敗，請檢查磁碟空間")?;
        self.carry.drain(..whole);
        Ok(())
    }
    pub(crate) fn finish(mut self, id: u64) -> Result<ReceivedFile, String> {
        let name = self.name.take().ok_or("invalid attachment")?;
        if !self.carry.is_empty() {
            return Err("invalid attachment data".into());
        }
        let file = self.file.take().ok_or("attachment closed")?;
        file.into_inner()
            .map_err(|_| "寫入暫存檔失敗，請檢查磁碟空間")?
            .sync_all()
            .map_err(|_| "寫入暫存檔失敗，請檢查磁碟空間")?;
        Ok(ReceivedFile {
            id,
            name,
            size: self.size,
            path: std::mem::take(&mut self.path),
        })
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            self.file.take();
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(name: &str, bytes: &[u8]) -> Vec<u8> {
        format!(
            "{PREFIX}{}:{}",
            STANDARD.encode(name),
            STANDARD.encode(bytes)
        )
        .into_bytes()
    }
    fn sample(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 % 251) as u8).collect()
    }
    fn send(path: &Path, name: &str, limit: u64) -> Result<Vec<Vec<u8>>, String> {
        let file = Outgoing {
            path: path.into(),
            name: name.into(),
        };
        Ok(chunks(&file, limit, 7, Arc::default())?
            .map(|m| match m {
                ControlMsg::AttachmentChunk { data, .. } => data,
                _ => unreachable!(),
            })
            .collect())
    }

    #[test]
    fn streamed_chunks_match_the_0_14_wire_and_decode_back() {
        let dir = std::env::temp_dir().join(format!("ss-files-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for len in [
            0,
            1,
            2,
            3,
            READ_STEP - 1,
            READ_STEP,
            READ_STEP + 1,
            3 * CHUNK_BYTES + 5,
        ] {
            let bytes = sample(len);
            let source = dir.join(format!("in-{len}"));
            std::fs::write(&source, &bytes).unwrap();
            let pieces = send(&source, "報告.pdf", LARGE_LIMIT).unwrap();
            let expected = wire("報告.pdf", &bytes);
            assert_eq!(pieces.concat(), expected, "{len}");
            assert_eq!(
                pieces.len() as u64,
                chunk_count("報告.pdf".len(), len as u64)
            );
            assert!(pieces[..pieces.len() - 1]
                .iter()
                .all(|p| p.len() == CHUNK_BYTES));
            let mut writer = Writer::create(1).unwrap();
            for piece in &pieces {
                writer.push(piece).unwrap();
            }
            let received = writer.finish(1).unwrap();
            assert_eq!(
                (received.name.as_str(), received.size),
                ("報告.pdf", len as u64)
            );
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&received.path)
                    .unwrap()
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o777, 0o600);
            }
            let target = dir.join(format!("out-{len}"));
            let _ = std::fs::remove_file(&target);
            received.save_to(&target).unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), bytes);
            assert!(!received.path.exists(), "the temporary copy is gone");
            assert!(received.save_to(&target).is_err());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_or_partial_wires_leave_nothing_behind() {
        let mut writer = Writer::create(2).unwrap();
        let path = writer.path.clone();
        writer.push(&wire("a", b"hello")[..25]).unwrap();
        assert!(path.exists());
        drop(writer);
        assert!(!path.exists(), "a dropped transfer removes its file");
        for bad in [
            b"ShareScreen-PNG/1:abc".to_vec(),
            b"ShareScreen-File/1::YWJj".to_vec(),
            b"ShareScreen-File/1:YQ==:YQ==YWJj".to_vec(),
            b"ShareScreen-File/1:YQ==:!!!!".to_vec(),
        ] {
            let mut writer = Writer::create(3).unwrap();
            assert!(
                writer.push(&bad).is_err(),
                "{}",
                String::from_utf8_lossy(&bad)
            );
        }
        let mut writer = Writer::create(4).unwrap();
        writer.push(b"ShareScreen-File/1:YQ==:YWJ").unwrap();
        assert!(writer.finish(4).is_err(), "a cut group is refused");
    }

    #[test]
    fn sending_refuses_oversized_links_and_bad_names() {
        let dir = std::env::temp_dir().join(format!("ss-files-limit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("big");
        std::fs::write(&source, sample(100)).unwrap();
        assert!(send(&source, "big", 99).unwrap_err().contains("MiB"));
        assert!(send(&source, "", LARGE_LIMIT).is_err());
        assert!(send(&source, &"x".repeat(NAME_LIMIT + 1), LARGE_LIMIT).is_err());
        assert!(send(&dir, "folder", LARGE_LIMIT).is_err());
        #[cfg(unix)]
        {
            let link = dir.join("link");
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&source, &link).unwrap();
            assert!(send(&link, "link", LARGE_LIMIT).is_err());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn display_names_drop_separators_and_hidden_characters() {
        let file = ReceivedFile {
            id: 1,
            name: "../a\u{202E}b:c\nd".into(),
            size: 0,
            path: PathBuf::new(),
        };
        assert_eq!(file.display_name(), "..abcd");
    }
}
