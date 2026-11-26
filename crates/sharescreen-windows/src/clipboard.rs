//! Windows plain-text clipboard for clipboard sharing.
//!
//! Only CF_UNICODETEXT is read or written. Content that its owner marked as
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
    /// Clipboard sequence number already handled: seen by `take_local` or
    /// produced by `set_remote`. A change with this number is never sent.
    handled: Mutex<u32>,
}

#[cfg(windows)]
mod native {
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
        IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    const CF_UNICODETEXT: u32 = 13;

    pub fn sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }
    struct Open;
    impl Open {
        /// Another program may hold the clipboard for a moment; try a few times.
        fn new() -> Option<Open> {
            for _ in 0..5 {
                if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                    return Some(Open);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            None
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
    pub fn read(limit_bytes: usize) -> Option<String> {
        let _open = Open::new()?;
        if private() || unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 {
            return None;
        }
        let handle: HANDLE = unsafe { GetClipboardData(CF_UNICODETEXT) };
        if handle.is_null() {
            return None;
        }
        let data = unsafe { GlobalLock(handle as HGLOBAL) } as *const u16;
        if data.is_null() {
            return None;
        }
        // Never read past the allocation, whether or not a terminator is present.
        let capacity = unsafe { GlobalSize(handle as HGLOBAL) } / 2;
        let units = unsafe { std::slice::from_raw_parts(data, capacity) };
        let length = units.iter().position(|&unit| unit == 0).unwrap_or(capacity);
        // A UTF-16 unit is at most three UTF-8 bytes; skip the conversion when it cannot fit.
        let text = (length <= limit_bytes).then(|| String::from_utf16_lossy(&units[..length]));
        unsafe { GlobalUnlock(handle as HGLOBAL) };
        text
    }
    pub fn write(text: &str) -> bool {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let Some(_open) = Open::new() else {
            return false;
        };
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
            if memory.is_null() {
                return false;
            }
            let target = GlobalLock(memory) as *mut u16;
            if target.is_null() {
                GlobalFree(memory);
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
            GlobalUnlock(memory);
            if EmptyClipboard() == 0 || SetClipboardData(CF_UNICODETEXT, memory as HANDLE).is_null()
            {
                // Ownership passes to the system only when SetClipboardData succeeds.
                GlobalFree(memory);
                return false;
            }
        }
        true
    }
}

/// Other hosts build this crate for its tests only; there is no clipboard to share.
#[cfg(not(windows))]
mod native {
    pub fn sequence() -> u32 {
        0
    }
    pub fn read(_limit_bytes: usize) -> Option<String> {
        None
    }
    pub fn write(_text: &str) -> bool {
        false
    }
}

impl ClipboardBackend for WindowsClipboard {
    fn take_local(&self) -> Option<String> {
        let sequence = native::sequence();
        {
            let mut handled = self.handled.lock().ok()?;
            if *handled == sequence {
                return None;
            }
            *handled = sequence;
        }
        let text = to_wire(&native::read(MAX_TEXT_BYTES)?);
        (!text.is_empty() && text.len() <= MAX_TEXT_BYTES).then_some(text)
    }
    fn set_remote(&self, text: &str) {
        if native::write(&from_wire(text)) {
            if let Ok(mut handled) = self.handled.lock() {
                *handled = native::sequence();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
