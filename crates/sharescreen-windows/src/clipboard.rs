//! Windows plain-text clipboard for clipboard sharing.
//!
//! CF_UNICODETEXT and explicitly enabled registered PNG format. Content that its owner marked as
//! private (password managers set these formats) is never read.
use sharescreen_session::clipboard::{ClipboardBackend, MAX_TEXT_BYTES};
use sharescreen_session::files::{Outgoing, ReceivedFile, LARGE_LIMIT, QUEUE_LIMIT};
use std::sync::Mutex;

/// Windows uses CR LF; text travels with LF only, as on the Mac.
pub fn to_wire(text: &str) -> String {
    text.replace("\r\n", "\n")
}
/// LF, or a lone CR, becomes CR LF for Windows applications.
pub fn from_wire(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\r\n");
            }
            '\n' => out.push_str("\r\n"),
            other => out.push(other),
        }
    }
    out
}

#[derive(Default)]
pub struct WindowsClipboard {
    state: Mutex<SyncState>,
    files: Mutex<Mailbox>,
    pub local_images: bool,
}

#[derive(Default)]
struct SyncState {
    enabled: bool,
    handled: u32,
    pending: Option<Pending>,
}

struct Pending {
    text: String,
    expected: u32,
    attempts: u8,
}

impl SyncState {
    fn flush(&mut self, sequence: u32, write: impl FnOnce(&str, u32) -> Result<u32, u32>) {
        let Some(mut item) = self.pending.take() else {
            return;
        };
        // Never replace a newer local copy with a retry of an older remote one.
        if !self.enabled || sequence != item.expected {
            return;
        }
        match write(&item.text, sequence) {
            Ok(written) => self.handled = written,
            Err(expected) if item.attempts < 8 => {
                item.attempts += 1;
                item.expected = expected;
                self.pending = Some(item);
            }
            Err(_) => eprintln!("ShareScreen: clipboard write retries exhausted"),
        }
    }

    fn poll(
        &mut self,
        sequence: u32,
        read: impl FnOnce() -> Result<(u32, Option<String>), ()>,
        write: impl FnOnce(&str, u32) -> Result<u32, u32>,
    ) -> Option<String> {
        if !self.enabled {
            return None;
        }
        if let Some(item) = &self.pending {
            if item.expected == sequence {
                self.flush(sequence, write);
                return None;
            }
            self.pending = None;
        }
        if self.handled == sequence {
            return None;
        }
        // Busy is not a completed read. Retry on the next ordinary poll.
        let (seen, text) = read().ok()?;
        self.handled = seen;
        let text = to_wire(&text?);
        (!text.is_empty() && text.len() <= MAX_TEXT_BYTES).then_some(text)
    }
}

#[cfg(windows)]
mod native {
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
        IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE,
    };
    const CF_UNICODETEXT: u32 = 13;
    const CF_DIB: u32 = 8;
    /// A full-screen 32-bit bitmap at 8K is 256 MiB; anything larger is not an image to share.
    const DIB_LIMIT: usize = 256 * 1024 * 1024;
    extern "C" {
        fn ss_dib_to_png(dib: *const u8, len: usize, out: *mut *mut u8, out_len: *mut usize)
            -> i32;
        fn ss_png_to_dib(png: *const u8, len: usize, out: *mut *mut u8, out_len: *mut usize)
            -> i32;
        fn ss_image_free(bytes: *mut u8);
    }
    type Codec = unsafe extern "C" fn(*const u8, usize, *mut *mut u8, *mut usize) -> i32;
    fn convert(codec: Codec, bytes: &[u8]) -> Option<Vec<u8>> {
        let mut out = std::ptr::null_mut();
        let mut len = 0usize;
        if unsafe { codec(bytes.as_ptr(), bytes.len(), &mut out, &mut len) } != 1 || out.is_null() {
            return None;
        }
        let data = unsafe { std::slice::from_raw_parts(out, len) }.to_vec();
        unsafe { ss_image_free(out) };
        Some(data)
    }
    pub fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
        convert(ss_dib_to_png, dib)
    }
    pub fn png_to_dib(png: &[u8]) -> Option<Vec<u8>> {
        convert(ss_png_to_dib, png)
    }
    /// Copies one clipboard format; None when it is missing or its size is outside `range`.
    unsafe fn bytes(
        id: u32,
        range: std::ops::RangeInclusive<usize>,
    ) -> Result<Option<Vec<u8>>, ()> {
        let handle = GetClipboardData(id) as HGLOBAL;
        if handle.is_null() {
            return Err(());
        }
        let n = GlobalSize(handle);
        if !range.contains(&n) {
            return Ok(None);
        }
        let ptr = GlobalLock(handle) as *const u8;
        if ptr.is_null() {
            return Err(());
        }
        let data = std::slice::from_raw_parts(ptr, n).to_vec();
        GlobalUnlock(handle);
        Ok(Some(data))
    }
    /// The clipboard image as PNG. Apps that copy only a bitmap (Paint, Print Screen) are
    /// converted, but only when no text is on the clipboard: Office and browsers add a
    /// bitmap next to copied text, and then the text is what the user means to share.
    pub fn read_png() -> Result<(u32, Option<Vec<u8>>), ()> {
        let _open = Open::new(std::ptr::null_mut()).ok_or(())?;
        let id = format("PNG");
        if private() {
            return Ok((sequence(), None));
        }
        if id != 0 && unsafe { IsClipboardFormatAvailable(id) } != 0 {
            let data = unsafe { bytes(id, 33..=sharescreen_session::clipboard::PNG_LIMIT) }?;
            return Ok((sequence(), data));
        }
        if unsafe { IsClipboardFormatAvailable(CF_DIB) } == 0
            || unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } != 0
        {
            return Ok((sequence(), None));
        }
        let png = unsafe { bytes(CF_DIB, 40..=DIB_LIMIT) }?
            .and_then(|dib| dib_to_png(&dib))
            .filter(|png| png.len() <= sharescreen_session::clipboard::PNG_LIMIT);
        Ok((sequence(), png))
    }
    /// Puts the image on the clipboard as PNG and, for apps that paste only bitmaps, as CF_DIB.
    pub fn write_png(bytes: &[u8], expected: u32) -> Result<u32, u32> {
        let id = format("PNG");
        if id == 0 {
            return Err(expected);
        }
        let dib = png_to_dib(bytes);
        let mut formats = vec![(id, bytes)];
        if let Some(dib) = dib.as_deref() {
            formats.push((CF_DIB, dib));
        }
        write_formats(&formats, expected)
    }

    const CF_HDROP: u32 = 15;
    /// Files copied in Explorer (CF_HDROP), as paths. Empty when none or marked private.
    pub fn read_files() -> Result<(u32, Vec<std::path::PathBuf>), ()> {
        let _open = Open::new(std::ptr::null_mut()).ok_or(())?;
        if private() || unsafe { IsClipboardFormatAvailable(CF_HDROP) } == 0 {
            return Ok((sequence(), Vec::new()));
        }
        let data = unsafe { bytes(CF_HDROP, 22..=4 << 20) }?.unwrap_or_default();
        Ok((sequence(), super::parse_dropfiles(&data)))
    }
    /// Puts files on the clipboard as Explorer copies them: CF_HDROP, and "Preferred
    /// DropEffect" copy so a paste copies instead of moving them.
    pub fn write_files(paths: &[std::path::PathBuf], expected: u32) -> Result<u32, u32> {
        let drop = super::build_dropfiles(paths);
        let effect = 1u32.to_le_bytes();
        let id = format("Preferred DropEffect");
        let mut formats = vec![(CF_HDROP, drop.as_slice())];
        if id != 0 {
            formats.push((id, &effect[..]));
        }
        write_formats(&formats, expected)
    }

    pub fn sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }
    struct Open;
    impl Open {
        /// One attempt per poll, without sleeping on the control channel.
        fn new(window: HWND) -> Option<Open> {
            // The control channel must not wait on another app's clipboard.
            (unsafe { OpenClipboard(window) } != 0).then_some(Open)
        }
    }
    struct OwnerWindow(HWND);
    impl OwnerWindow {
        fn new() -> Option<Self> {
            const STATIC: [u16; 7] = [83, 84, 65, 84, 73, 67, 0];
            let window = unsafe {
                CreateWindowExW(
                    0,
                    STATIC.as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            (!window.is_null()).then_some(Self(window))
        }
    }
    impl Drop for OwnerWindow {
        fn drop(&mut self) {
            unsafe { DestroyWindow(self.0) };
        }
    }
    impl Drop for Open {
        fn drop(&mut self) {
            unsafe { CloseClipboard() };
        }
    }
    fn format(name: &str) -> u32 {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
    }
    /// Password managers and similar tools mark content that must not be
    /// monitored, kept in history or synchronised.
    fn private() -> bool {
        [
            "ExcludeClipboardContentFromMonitorProcessing",
            "Clipboard Viewer Ignore",
        ]
        .iter()
        .any(|name| {
            let id = format(name);
            id != 0 && unsafe { IsClipboardFormatAvailable(id) } != 0
        }) || {
            // Present with a zero value means "do not keep or sync".
            let id = format("CanIncludeInClipboardHistory");
            id != 0 && unsafe { IsClipboardFormatAvailable(id) } != 0 && {
                let handle = unsafe { GetClipboardData(id) };
                !handle.is_null() && {
                    let data = unsafe { GlobalLock(handle as HGLOBAL) } as *const u32;
                    let denied = !data.is_null()
                        && unsafe { GlobalSize(handle as HGLOBAL) } >= 4
                        && unsafe { *data } == 0;
                    if !data.is_null() {
                        unsafe { GlobalUnlock(handle as HGLOBAL) };
                    }
                    denied
                }
            }
        }
    }
    pub fn read(limit_bytes: usize) -> Result<(u32, Option<String>), ()> {
        let _open = Open::new(std::ptr::null_mut()).ok_or(())?;
        if private() || unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 {
            return Ok((sequence(), None));
        }
        let handle: HANDLE = unsafe { GetClipboardData(CF_UNICODETEXT) };
        if handle.is_null() {
            return Err(());
        }
        let data = unsafe { GlobalLock(handle as HGLOBAL) } as *const u16;
        if data.is_null() {
            return Err(());
        }
        // Never read past the allocation, whether or not a terminator is present.
        let capacity = unsafe { GlobalSize(handle as HGLOBAL) } / 2;
        let units = unsafe {
            std::slice::from_raw_parts(data, capacity.min(limit_bytes.saturating_add(1)))
        };
        let text = units
            .iter()
            .position(|&unit| unit == 0)
            .map(|length| String::from_utf16_lossy(&units[..length]));
        unsafe { GlobalUnlock(handle as HGLOBAL) };
        Ok((sequence(), text))
    }
    pub fn write(text: &str, expected: u32) -> Result<u32, u32> {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
        write_bytes(bytes, expected, CF_UNICODETEXT)
    }
    fn write_bytes(bytes: &[u8], expected: u32, id: u32) -> Result<u32, u32> {
        write_formats(&[(id, bytes)], expected)
    }
    fn write_formats(formats: &[(u32, &[u8])], expected: u32) -> Result<u32, u32> {
        // EmptyClipboard makes this window the owner. A NULL owner makes
        // SetClipboardData fail after the old clipboard has been cleared.
        let Some(owner) = OwnerWindow::new() else {
            return Err(expected);
        };
        let Some(_open) = Open::new(owner.0) else {
            return Err(expected);
        };
        if sequence() != expected {
            return Err(expected);
        }
        // Copy every format first, so a failed allocation leaves the clipboard untouched.
        let mut memory = Vec::with_capacity(formats.len());
        for (_, bytes) in formats {
            let block = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
            let target = if block.is_null() {
                std::ptr::null_mut()
            } else {
                unsafe { GlobalLock(block) as *mut u8 }
            };
            if target.is_null() {
                unsafe {
                    if !block.is_null() {
                        GlobalFree(block);
                    }
                    memory.into_iter().for_each(|b| {
                        GlobalFree(b);
                    });
                }
                return Err(expected);
            }
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
                GlobalUnlock(block);
            }
            memory.push(block);
        }
        unsafe {
            if EmptyClipboard() == 0 {
                memory.into_iter().for_each(|b| {
                    GlobalFree(b);
                });
                return Err(sequence());
            }
            let mut first = true;
            for ((id, _), block) in formats.iter().zip(memory) {
                // Ownership passes to the system only when SetClipboardData succeeds.
                if SetClipboardData(*id, block as HANDLE).is_null() {
                    GlobalFree(block);
                    // The first format is the one asked for; later ones only help other apps.
                    if first {
                        return Err(sequence());
                    }
                }
                first = false;
            }
        }
        Ok(sequence())
    }
}

/// Other hosts build this crate for its tests only; there is no clipboard to share.
#[cfg(not(windows))]
mod native {
    pub fn sequence() -> u32 {
        0
    }
    pub fn read(_limit_bytes: usize) -> Result<(u32, Option<String>), ()> {
        Err(())
    }
    pub fn write(_text: &str, expected: u32) -> Result<u32, u32> {
        Err(expected)
    }
}

/// The paths of a DROPFILES block (CF_HDROP). Only the wide-character form; anything malformed
/// gives no paths.
pub fn parse_dropfiles(data: &[u8]) -> Vec<std::path::PathBuf> {
    let word = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
    };
    let (Some(start), Some(wide)) = (word(0), word(16)) else {
        return Vec::new();
    };
    let start = start as usize;
    if wide == 0 || start < 20 || start > data.len() {
        return Vec::new();
    }
    let units: Vec<u16> = data[start..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    // The list ends at two NULs in a row; without them the block is incomplete.
    let Some(end) = units.windows(2).position(|w| w == [0, 0]) else {
        return Vec::new();
    };
    units[..end]
        .split(|&u| u == 0)
        .filter(|part| !part.is_empty())
        .map(|part| std::path::PathBuf::from(String::from_utf16_lossy(part)))
        .collect()
}
/// A DROPFILES block for `paths`, wide characters, ending with two NULs.
pub fn build_dropfiles(paths: &[std::path::PathBuf]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20u32.to_le_bytes()); // pFiles
    out.extend_from_slice(&[0; 8]); // pt
    out.extend_from_slice(&0u32.to_le_bytes()); // fNC
    out.extend_from_slice(&1u32.to_le_bytes()); // fWide
    for path in paths {
        for unit in path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
        {
            out.extend_from_slice(&unit.to_le_bytes());
        }
    }
    out.extend_from_slice(&[0, 0]);
    out
}
#[test]
fn dropfiles_round_trip_and_refuse_malformed_blocks() {
    let paths = vec![
        std::path::PathBuf::from(r"C:\Users\a\報告.pdf"),
        std::path::PathBuf::from(r"D:\b.txt"),
    ];
    let block = build_dropfiles(&paths);
    assert_eq!(parse_dropfiles(&block), paths);
    assert!(
        parse_dropfiles(&block[..block.len() - 2]).is_empty(),
        "no terminator"
    );
    assert!(parse_dropfiles(&block[..10]).is_empty());
    let mut narrow = block.clone();
    narrow[16] = 0;
    assert!(parse_dropfiles(&narrow).is_empty(), "ANSI form is not read");
}

#[derive(Default)]
struct Mailbox {
    session: u64,
    /// Received files with their receipts, oldest first; the first is the one shown.
    incoming: std::collections::VecDeque<(u64, ReceivedFile)>,
    outgoing: Option<Outgoing>,
    images: bool,
    seen: u32,
    notice: Option<String>,
    /// Clipboard sequence last checked for copied files, and whether those were announced.
    #[cfg_attr(not(windows), allow(dead_code))]
    files_seen: u32,
    #[cfg_attr(not(windows), allow(dead_code))]
    holds_files: bool,
}
impl Mailbox {
    fn receipt(&self) -> u64 {
        self.incoming.front().map_or(0, |(receipt, _)| *receipt)
    }
    fn discard_all(&mut self) {
        for (_, file) in self.incoming.drain(..) {
            file.discard();
        }
    }
}
/// "傳送中 40%" or "接收中 12%" while a file moves, otherwise empty.
pub fn progress_label(progress: &sharescreen_session::files::Progress) -> String {
    use std::sync::atomic::Ordering::Relaxed;
    let part = |done: u32, total: u32| {
        (total != 0 && done < total).then(|| done as u64 * 100 / total as u64)
    };
    if let Some(p) = part(
        progress.received.load(Relaxed),
        progress.receive_total.load(Relaxed),
    ) {
        return format!("接收中 {p}%");
    }
    part(
        progress.sent.load(Relaxed),
        progress.send_total.load(Relaxed),
    )
    .map(|p| format!("傳送中 {p}%"))
    .unwrap_or_default()
}
/// What a paste of files from the Mac is doing, for the manager's status line.
pub fn paste_label(
    status: &sharescreen_session::paste::Status,
    progress: &sharescreen_session::files::Progress,
) -> String {
    let count = status.names.len();
    match status.phase {
        "receiving" => {
            let part = progress_label(progress).replace("接收中 ", "");
            let which = if count > 1 {
                format!("第 {} 個，共 {count} 個", (status.done + 1).min(count))
            } else {
                status.names.first().cloned().unwrap_or_default()
            };
            format!("正在接收貼上的檔案：{which} {part}")
                .trim_end()
                .into()
        }
        "ready" => format!("已貼上 {count} 個檔案"),
        "sending" => "正在傳送複製的檔案到 Mac".into(),
        "delivered" => format!("已把 {count} 個檔案傳到 Mac"),
        "cancelled" => "已取消貼上檔案".into(),
        "failed" => format!(
            "貼上檔案失敗：{}",
            status.error.as_deref().unwrap_or("未知原因")
        ),
        _ => String::new(),
    }
}
/// The floating paste window's content for the manager. An empty `paste_phase` hides it.
/// The window shows while files move and after a failure, with 取消 or 關閉.
pub fn paste_panel(
    status: &sharescreen_session::paste::Status,
    progress: &sharescreen_session::files::Progress,
) -> serde_json::Value {
    use std::sync::atomic::Ordering::Relaxed;
    let count = status.names.len();
    let what = match status.names.as_slice() {
        [one] => format!("「{one}」"),
        _ => format!(" {count} 個檔案"),
    };
    let which = if count > 1 {
        format!("第 {} 個，共 {count} 個", (status.done + 1).min(count))
    } else {
        String::new()
    };
    let (done, total) = match status.phase {
        "receiving" => (
            progress.received.load(Relaxed),
            progress.receive_total.load(Relaxed),
        ),
        "sending" => (
            progress.sent.load(Relaxed),
            progress.send_total.load(Relaxed),
        ),
        _ => (0, 0),
    };
    let (title, detail) = match status.phase {
        "receiving" => (format!("正在從 Mac 取得{what}"), which),
        "sending" => (format!("正在把{what}傳到 Mac"), which),
        "failed" => (
            "貼上失敗".to_string(),
            status.error.clone().unwrap_or_else(|| "未知原因".into()),
        ),
        _ => {
            return serde_json::json!({"paste_phase":"","paste_title":"","paste_detail":"","paste_fraction":"","paste_transfer":""})
        }
    };
    let fraction = if total == 0 {
        String::new()
    } else {
        format!("{:.3}", (done as f64 / total as f64).min(1.0))
    };
    serde_json::json!({
        "paste_phase": status.phase,
        "paste_title": title,
        "paste_detail": detail,
        "paste_fraction": fraction,
        "paste_transfer": status.transfer.to_string(),
    })
}
/// "已收到「a.pdf」（1.2 MB），還有 2 個待收" for the first received file.
pub fn received_label(status: &FileStatus) -> String {
    if status.receipt == 0 {
        return String::new();
    }
    let size = match status.size {
        s if s >= 1 << 20 => format!("{:.1} MB", s as f64 / (1 << 20) as f64),
        s if s >= 1 << 10 => format!("{:.1} KB", s as f64 / (1 << 10) as f64),
        s => format!("{s} B"),
    };
    let more = status.waiting.saturating_sub(1);
    if more == 0 {
        format!("已收到「{}」（{size}），請另存或略過", status.name)
    } else {
        format!("已收到「{}」（{size}），還有 {more} 個待收", status.name)
    }
}
#[test]
fn labels_show_progress_and_the_first_file() {
    let progress = sharescreen_session::files::Progress::default();
    assert_eq!(progress_label(&progress), "");
    progress
        .send_total
        .store(10, std::sync::atomic::Ordering::Relaxed);
    progress.sent.store(4, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(progress_label(&progress), "傳送中 40%");
    progress
        .sent
        .store(10, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(progress_label(&progress), "", "done is not shown");
    let mut status = FileStatus {
        session: 1,
        receipt: 0,
        images: false,
        name: "a.pdf".into(),
        size: 3 << 20,
        waiting: 3,
        notice: None,
    };
    assert_eq!(received_label(&status), "");
    status.receipt = 9;
    assert_eq!(
        received_label(&status),
        "已收到「a.pdf」（3.0 MB），還有 2 個待收"
    );
}
/// What the manager shows about received files.
pub struct FileStatus {
    pub session: u64,
    pub receipt: u64,
    pub images: bool,
    pub name: String,
    pub size: u64,
    pub waiting: usize,
    pub notice: Option<String>,
}
impl WindowsClipboard {
    pub fn new(local_images: bool) -> Self {
        Self {
            local_images,
            ..Self::default()
        }
    }
    pub fn status(&self) -> (u64, u64, bool) {
        let m = self.files.lock().unwrap();
        (m.session, m.receipt(), m.images)
    }
    pub fn file_status(&self) -> FileStatus {
        let mut m = self.files.lock().unwrap();
        let front = m.incoming.front().map(|(_, f)| (f.display_name(), f.size));
        let (name, size) = front.unwrap_or_default();
        FileStatus {
            session: m.session,
            receipt: m.receipt(),
            images: m.images,
            name,
            size,
            waiting: m.incoming.len(),
            notice: m.notice.take(),
        }
    }
    /// `file_send` queues a file on disk; `file_save` and `file_skip` act on the first received
    /// file, which must still be the one the person saw (`receipt`).
    pub fn command(&self, command: &serde_json::Value) -> Result<String, String> {
        let id = command["session"].as_u64().ok_or("連線已變更")?;
        let op = command["op"].as_str().unwrap_or_default();
        let mut m = self.files.lock().unwrap();
        if id == 0 || m.session != id {
            return Err("連線已變更，請重新操作".into());
        }
        if op == "file_send" {
            let path = std::path::Path::new(command["path"].as_str().ok_or("未選取檔案")?);
            let info = path.symlink_metadata().map_err(|_| "無法讀取檔案")?;
            if !info.is_file() || info.len() > LARGE_LIMIT {
                return Err(format!("只接受一般檔案，最多 {} MiB", LARGE_LIMIT >> 20));
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| sharescreen_session::files::valid_name(n))
                .ok_or("檔名無效")?;
            if m.outgoing.is_some() {
                return Err("上一個檔案尚未開始傳送".into());
            }
            m.outgoing = Some(Outgoing {
                path: path.into(),
                name: name.into(),
            });
            return Ok("已排入傳送，請在對方裝置確認收到。".into());
        }
        if op != "file_save" && op != "file_skip" {
            return Err("不支援此操作".into());
        }
        if m.receipt() == 0 || Some(m.receipt()) != command["receipt"].as_u64() {
            return Err("檔案已變更，請重新確認".into());
        }
        let (receipt, file) = m.incoming.pop_front().ok_or("尚未收到檔案")?;
        if op == "file_skip" {
            file.discard();
            return Ok("已略過".into());
        }
        drop(m);
        let path = std::path::Path::new(command["path"].as_str().ok_or("未選取位置")?);
        if let Err(e) = file.save_to(path) {
            let mut m = self.files.lock().unwrap();
            if m.session == id {
                m.incoming.push_front((receipt, file));
            } else {
                file.discard();
            }
            return Err(e);
        }
        Ok("檔案已儲存".into())
    }
}
impl ClipboardBackend for WindowsClipboard {
    fn images_enabled(&self) -> bool {
        self.files.lock().unwrap().images
    }
    fn allow_images(&self, enabled: bool) {
        let mut m = self.files.lock().unwrap();
        m.images = self.local_images && enabled && m.session != 0;
        m.seen = native::sequence();
    }
    fn take_file(&self) -> Option<Outgoing> {
        self.files.lock().unwrap().outgoing.take()
    }
    fn file_failed(&self, why: &str) {
        self.files.lock().unwrap().notice = Some(why.into());
    }
    fn receive_file(&self, file: ReceivedFile) -> Result<(), ReceivedFile> {
        let mut m = self.files.lock().unwrap();
        if m.session == 0 || m.incoming.len() >= QUEUE_LIMIT {
            file.discard();
            m.notice = Some("待收檔案已滿，請先另存或略過".into());
        } else {
            m.incoming.push_back((next_id(), file));
        }
        Ok(())
    }
    fn take_local_files(&self) -> Option<Vec<Outgoing>> {
        #[cfg(windows)]
        {
            let mut m = self.files.lock().unwrap();
            if m.session == 0 || m.files_seen == native::sequence() {
                return None;
            }
            let (seen, paths) = native::read_files().ok()?;
            m.files_seen = seen;
            if paths.is_empty() {
                return std::mem::take(&mut m.holds_files).then(Vec::new);
            }
            m.holds_files = true;
            Some(
                paths
                    .into_iter()
                    .map(|path| Outgoing {
                        name: path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        path,
                    })
                    .collect(),
            )
        }
        #[cfg(not(windows))]
        None
    }
    fn paste_files(&self, paths: &[std::path::PathBuf]) -> Result<(), String> {
        #[cfg(windows)]
        {
            let mut state = self.state.lock().unwrap();
            let mut m = self.files.lock().unwrap();
            if m.session == 0 || !state.enabled {
                return Err("共用剪貼簿已關閉".into());
            }
            // One retry: another app may hold the clipboard for a moment.
            let written = native::write_files(paths, native::sequence())
                .or_else(|_| native::write_files(paths, native::sequence()))
                .map_err(|_| "Windows 剪貼簿忙碌中，請再貼上一次".to_string())?;
            // Not a local copy: neither announced back nor sent as text.
            state.handled = written;
            m.seen = written;
            m.files_seen = written;
            m.holds_files = false;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = paths;
            Err("這台電腦無法貼上檔案".into())
        }
    }
    fn take_attachment(&self) -> Option<String> {
        #[cfg(windows)]
        {
            let mut m = self.files.lock().unwrap();
            if m.images && m.seen != native::sequence() {
                use base64::{engine::general_purpose::STANDARD, Engine};
                let (seen, bytes) = native::read_png().ok()?;
                m.seen = seen;
                let bytes = bytes?;
                if png_header(&bytes) {
                    return Some(format!("ShareScreen-PNG/1:{}", STANDARD.encode(bytes)));
                }
            }
        }
        None
    }
    fn set_attachment(&self, wire: String) {
        #[cfg(windows)]
        if let Some(encoded) = wire.strip_prefix("ShareScreen-PNG/1:") {
            use base64::{engine::general_purpose::STANDARD, Engine};
            let mut state = self.state.lock().unwrap();
            let mut m = self.files.lock().unwrap();
            if !m.images || !state.enabled {
                return;
            }
            if let Ok(bytes) = STANDARD.decode(encoded) {
                if png_header(&bytes) {
                    if let Ok(written) = native::write_png(&bytes, native::sequence()) {
                        state.handled = written;
                        m.seen = written;
                    }
                }
            }
        }
        // Files arrive through `receive_file`, streamed to disk.
        let _ = wire;
    }
    fn reset(&self, enabled: bool) {
        let mut state = self.state.lock().unwrap();
        self.files.lock().unwrap().discard_all();
        *self.files.lock().unwrap() = Mailbox {
            session: if enabled { next_id() } else { 0 },
            // Files copied before sharing switched on are not announced.
            files_seen: native::sequence(),
            ..Default::default()
        };
        *state = SyncState {
            enabled,
            handled: native::sequence(),
            pending: None,
        };
    }
    fn take_local(&self) -> Option<String> {
        let mut state = self.state.lock().ok()?;
        state.poll(
            native::sequence(),
            || native::read(MAX_TEXT_BYTES),
            native::write,
        )
    }
    fn set_remote(&self, text: &str) {
        let mut state = self.state.lock().unwrap();
        if !state.enabled {
            return;
        }
        let expected = native::sequence();
        state.pending = Some(Pending {
            text: from_wire(text),
            expected,
            attempts: 0,
        });
        state.flush(expected, native::write);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_paste_window_shows_moving_files_and_failures_only() {
        use sharescreen_session::{files::Progress, paste::Status};
        use std::sync::atomic::Ordering::Relaxed;
        let progress = Progress::default();
        progress.received.store(5, Relaxed);
        progress.receive_total.store(20, Relaxed);
        let status = |phase, names: &[&str]| Status {
            phase,
            transfer: 7,
            names: names.iter().map(|n| n.to_string()).collect(),
            done: 1,
            error: Some("磁碟已滿".into()),
            ..Default::default()
        };
        let panel = paste_panel(&status("receiving", &["a.txt", "b.bin"]), &progress);
        assert_eq!(panel["paste_title"], "正在從 Mac 取得 2 個檔案");
        assert_eq!(panel["paste_detail"], "第 2 個，共 2 個");
        assert_eq!(panel["paste_fraction"], "0.250");
        assert_eq!(panel["paste_transfer"], "7");
        let panel = paste_panel(&status("sending", &["報告.pdf"]), &Progress::default());
        assert_eq!(panel["paste_title"], "正在把「報告.pdf」傳到 Mac");
        assert_eq!(panel["paste_fraction"], "");
        let panel = paste_panel(&status("failed", &["a"]), &progress);
        assert_eq!(
            (
                panel["paste_title"].as_str(),
                panel["paste_detail"].as_str()
            ),
            (Some("貼上失敗"), Some("磁碟已滿"))
        );
        for quiet in ["idle", "ready", "delivered", "cancelled"] {
            assert_eq!(
                paste_panel(&status(quiet, &["a"]), &progress)["paste_phase"],
                "",
                "{quiet}"
            );
        }
        assert_eq!(
            paste_label(&status("cancelled", &["a"]), &progress),
            "已取消貼上檔案"
        );
        assert_eq!(
            paste_label(&status("delivered", &["a"]), &progress),
            "已把 1 個檔案傳到 Mac"
        );
    }

    #[test]
    fn busy_read_is_retried_without_reading_while_disabled() {
        let mut state = SyncState::default();
        assert_eq!(state.poll(4, || panic!(), native::write), None);
        state.enabled = true;
        assert_eq!(state.poll(4, || Err(()), native::write), None);
        assert_eq!(
            state
                .poll(4, || Ok((4, Some("local".into()))), native::write)
                .as_deref(),
            Some("local")
        );
        assert_eq!(state.poll(4, || panic!(), native::write), None);
    }

    #[test]
    fn retry_only_until_success_or_new_copy() {
        let pending = || {
            Some(Pending {
                text: "remote".into(),
                expected: 5,
                attempts: 0,
            })
        };
        let mut state = SyncState {
            enabled: true,
            handled: 5,
            pending: pending(),
        };
        state.flush(5, |_, n| Err(n));
        assert!(state.pending.is_some());
        state.poll(
            5,
            || panic!(),
            |text, _| {
                assert_eq!(text, "remote");
                Ok(6)
            },
        );
        assert!(state.pending.is_none());
        assert_eq!(state.handled, 6);
        state.pending = pending();
        assert_eq!(
            state
                .poll(7, || Ok((7, Some("new".into()))), |_, _| panic!())
                .as_deref(),
            Some("new")
        );
        assert!(state.pending.is_none());
        state.pending = pending();
        for _ in 0..9 {
            state.flush(5, |_, n| Err(n))
        }
        assert!(state.pending.is_none());
    }

    #[test]
    fn line_endings_convert_both_ways_without_doubling() {
        assert_eq!(to_wire("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(to_wire("no newline"), "no newline");
        assert_eq!(from_wire("a\nb\n"), "a\r\nb\r\n");
        assert_eq!(from_wire("a\r\nb"), "a\r\nb", "already CR LF stays single");
        assert_eq!(from_wire("old mac\rline"), "old mac\r\nline");
        assert_eq!(from_wire("中文\n第二行"), "中文\r\n第二行");
        assert_eq!(to_wire(&from_wire("x\ny\n\nz")), "x\ny\n\nz");
    }
}

fn next_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
#[cfg(any(windows, test))]
fn png_header(bytes: &[u8]) -> bool {
    (33..=sharescreen_session::clipboard::PNG_LIMIT).contains(&bytes.len())
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        && bytes[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|v| (1..=8192).contains(&u32::from_be_bytes(*v)))
}
#[test]
fn mailbox_requires_both_sides_and_queues_commands_by_receipt() {
    assert!(!png_header(b"bad"));
    let board = WindowsClipboard::default();
    board.reset(true);
    board.allow_images(true);
    assert!(!board.status().2);
    let session = board.status().0;
    let dir = std::env::temp_dir().join(format!("ss-win-mailbox-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("報告.txt");
    std::fs::write(&source, b"abc").unwrap();
    let send = |path: &std::path::Path| {
        board.command(
            &serde_json::json!({"op":"file_send","session":session,"path":path.to_str().unwrap()}),
        )
    };
    assert!(send(&source).is_ok());
    assert!(send(&source).is_err(), "one waits at a time");
    let queued = board.take_file().unwrap();
    assert_eq!(queued.name, "報告.txt");
    assert!(send(&dir).is_err(), "folders are refused");
    assert!(board
        .command(&serde_json::json!({"op":"file_send","session":session + 1,"path":source.to_str().unwrap()}))
        .is_err());
    assert_eq!(board.status().1, 0);
    board.reset(false);
    assert_eq!(board.status(), (0, 0, false));
    let _ = std::fs::remove_dir_all(&dir);
}
#[cfg(windows)]
#[test]
fn bitmap_and_png_convert_both_ways() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    // 3×2 RGBA PNG.
    let png = STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAYAAACddGYaAAAAFElEQVR4nGP4z8DwHwgbgBSIRnAAihsK91TVXS8AAAAASUVORK5CYII=")
        .unwrap();
    let dib = native::png_to_dib(&png).expect("PNG to DIB");
    let width = i32::from_le_bytes(dib[4..8].try_into().unwrap());
    let height = i32::from_le_bytes(dib[8..12].try_into().unwrap()).abs();
    assert_eq!((width, height), (3, 2));
    let back = native::dib_to_png(&dib).expect("DIB to PNG");
    assert!(png_header(&back));
    assert_eq!(u32::from_be_bytes(back[16..20].try_into().unwrap()), 3);
    assert_eq!(u32::from_be_bytes(back[20..24].try_into().unwrap()), 2);
    assert!(native::png_to_dib(b"not a png").is_none());
    assert!(native::dib_to_png(&[0; 8]).is_none());
}
