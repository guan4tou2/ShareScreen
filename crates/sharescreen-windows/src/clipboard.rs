//! Windows plain-text clipboard for clipboard sharing.
//!
//! CF_UNICODETEXT and explicitly enabled registered PNG format. Content that its owner marked as
//! private (password managers set these formats) is never read.
use sharescreen_session::clipboard::{ClipboardBackend, MAX_TEXT_BYTES};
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

#[derive(Default)]
struct Mailbox {
    session: u64,
    incoming: Option<String>,
    outgoing: Option<String>,
    images: bool,
    seen: u32,
    receipt: u64,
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
        (m.session, m.receipt, m.images)
    }
    #[cfg(windows)]
    pub fn command(&self, command: &serde_json::Value) -> Result<String, String> {
        let id = command["session"].as_u64().ok_or("連線已變更")?;
        let path = std::path::Path::new(command["path"].as_str().ok_or("未選取檔案")?);
        let sending = command["op"] == "file_send";
        if !sending && command["op"] != "file_save" {
            return Err("不支援此操作".into());
        }
        let wire = if sending {
            Some(load_file(path)?)
        } else {
            None
        };
        let mut m = self.files.lock().unwrap();
        if id == 0 || m.session != id {
            return Err("連線已變更，請重新操作".into());
        }
        if let Some(wire) = wire {
            if m.outgoing.is_some() {
                return Err("上一個檔案尚未開始傳送".into());
            }
            m.outgoing = Some(wire);
            return Ok("已排入傳送，請在對方裝置確認收到。".into());
        }
        if m.receipt == 0 || Some(m.receipt) != command["receipt"].as_u64() {
            return Err("檔案已變更，請重新確認".into());
        }
        let wire = m.incoming.take().ok_or("尚未收到檔案")?;
        let receipt = m.receipt;
        m.receipt = 0;
        drop(m);
        if let Err(e) = save_file(path, &wire) {
            let mut m = self.files.lock().unwrap();
            if m.session == id && m.incoming.is_none() {
                m.incoming = Some(wire);
                m.receipt = receipt;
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
    fn take_attachment(&self) -> Option<String> {
        let mut m = self.files.lock().unwrap();
        if m.outgoing.is_some() {
            return m.outgoing.take();
        }
        #[cfg(windows)]
        if m.images && m.seen != native::sequence() {
            use base64::{engine::general_purpose::STANDARD, Engine};
            let (seen, bytes) = native::read_png().ok()?;
            m.seen = seen;
            let bytes = bytes?;
            if png_header(&bytes) {
                return Some(format!("ShareScreen-PNG/1:{}", STANDARD.encode(bytes)));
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
            return;
        }
        let mut m = self.files.lock().unwrap();
        if m.session != 0 && wire.starts_with("ShareScreen-File/1:") {
            m.incoming = Some(wire);
            m.receipt = next_id();
        }
    }
    fn reset(&self, enabled: bool) {
        let mut state = self.state.lock().unwrap();
        *self.files.lock().unwrap() = Mailbox {
            session: if enabled { next_id() } else { 0 },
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

#[cfg(any(windows, test))]
mod attachment {
    use base64::{engine::general_purpose::STANDARD, Engine};
    pub const LIMIT: usize = sharescreen_session::clipboard::FILE_LIMIT;
    pub fn pack(bytes: &[u8], name: &str) -> Option<String> {
        if bytes.len() > LIMIT || name.is_empty() || name.len() > 1024 {
            return None;
        }
        Some(format!(
            "ShareScreen-File/1:{}:{}",
            STANDARD.encode(name),
            STANDARD.encode(bytes)
        ))
    }
    pub fn unpack(text: &str) -> Option<Vec<u8>> {
        if !sharescreen_session::clipboard::valid_wire(text) {
            return None;
        }
        let (name, data) = text.strip_prefix("ShareScreen-File/1:")?.split_once(':')?;
        let name = String::from_utf8(STANDARD.decode(name).ok()?).ok()?;
        if name.is_empty() || name.len() > 1024 {
            return None;
        }
        let bytes = STANDARD.decode(data).ok()?;
        (bytes.len() <= LIMIT).then_some(bytes)
    }
}
#[cfg(windows)]
fn load_file(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;
    let info = path.symlink_metadata().map_err(|_| "無法讀取檔案")?;
    if !info.is_file() || info.len() > attachment::LIMIT as u64 {
        return Err("只接受一般檔案，最多 16 MiB".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| "無法開啟檔案")?
        .take(attachment::LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "讀取失敗")?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("檔名無效")?;
    if bytes.len() as u64 != info.len() {
        return Err("讀取時檔案已變更".into());
    }
    attachment::pack(&bytes, name).ok_or("檔案過大".into())
}
#[cfg(windows)]
fn save_file(path: &std::path::Path, wire: &str) -> Result<(), String> {
    use std::io::Write;
    let bytes = attachment::unpack(wire).ok_or("檔案內容無效")?;
    let mut file = std::fs::File::create_new(path).map_err(|_| "請選擇未使用的新檔名")?;
    file.write_all(&bytes)
        .map_err(|_| "寫入失敗，檔案可能不完整")?;
    Ok(())
}
#[test]
fn file_wire_limits() {
    use attachment::*;
    assert_eq!(pack(b"abc", "x").unwrap(), "ShareScreen-File/1:eA==:YWJj");
    let data = vec![255; LIMIT];
    assert_eq!(unpack(&pack(&data, "圖片.png").unwrap()), Some(data));
    assert!(pack(&vec![0; LIMIT + 1], "x").is_none());
    assert!(unpack("ShareScreen-File/1:eA==:!").is_none());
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
fn mailbox_requires_both_sides_and_forgets_files() {
    assert!(!png_header(b"bad"));
    let board = WindowsClipboard::default();
    board.reset(true);
    board.allow_images(true);
    assert!(!board.status().2);
    board.set_attachment("ShareScreen-File/1:eA==:YWJj".into());
    assert_ne!(board.status().1, 0);
    board.reset(false);
    assert_eq!(board.status(), (0, 0, false));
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
