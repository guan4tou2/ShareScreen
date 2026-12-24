//! This computer's own mouse and keyboard drive the paired Mac's pointer while the Mac shares
//! it (sharescreen_session::shared). The Mac routes the mouse across the whole arrangement,
//! so every physical mouse event goes to the Mac, even while the pointer is on Windows. The
//! keyboard goes to the Mac only while the pointer is on the Mac; on Windows it types here.
//!
//! Low-level hooks hold back the physical events (injected ones, such as the Mac's own
//! control, pass); raw input supplies the mouse movement, which the hooks do not stop. The
//! hooks are installed only while the Mac shares the pointer, and removed within a quarter
//! second after it stops or goes quiet.
use sharescreen_protocol::{MouseButton, SharedInput};
use sharescreen_session::session::SessionInner;
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::{
            GetRawInputData, RegisterRawInputDevices, MOUSE_MOVE_ABSOLUTE, RAWINPUT,
            RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEMOUSE,
        },
        WindowsAndMessaging::*,
    },
};

type Slot = Arc<Mutex<Weak<SessionInner>>>;
static SLOT: OnceLock<Slot> = OnceLock::new();
/// Moves are sent at most this often; what arrives in between is added up.
const MOVE_EVERY: Duration = Duration::from_millis(4);

thread_local! {
    static HOOKS: Cell<(HHOOK, HHOOK)> = const { Cell::new((std::ptr::null_mut(), std::ptr::null_mut())) };
    /// Keys and buttons whose press went to the Mac: their release follows it there.
    static KEYS: RefCell<HashSet<u32>> = RefCell::new(HashSet::new());
    static BUTTONS: RefCell<HashSet<bool>> = RefCell::new(HashSet::new());
    static PENDING: Cell<(i32, i32, Option<Instant>)> = const { Cell::new((0, 0, None)) };
}

/// Starts the input thread once; `slot` holds the current session.
pub fn start(slot: Slot) {
    if SLOT.set(slot).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("shared-input".into())
        .spawn(|| unsafe { run() });
}

/// The session and where the pointer is (true on Windows), while the Mac shares it.
fn shared() -> Option<(Arc<SessionInner>, bool)> {
    let session = SLOT.get()?.lock().ok()?.upgrade()?;
    let on_windows = session.shared.pointer()?;
    Some((session, on_windows))
}

fn flush(session: &SessionInner) {
    PENDING.with(|p| {
        let (dx, dy, _) = p.get();
        if dx != 0 || dy != 0 {
            session.shared.send(session, SharedInput::Move { dx, dy });
        }
        p.set((0, 0, Some(Instant::now())));
    });
}

unsafe fn run() {
    let class: Vec<u16> = "ShareScreenSharedInput\0".encode_utf16().collect();
    let module = GetModuleHandleW(std::ptr::null());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(window),
        hInstance: module,
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);
    let hwnd = CreateWindowExW(
        0,
        class.as_ptr(),
        class.as_ptr(),
        0,
        0,
        0,
        0,
        0,
        HWND_MESSAGE,
        std::ptr::null_mut(),
        module,
        std::ptr::null(),
    );
    if hwnd.is_null() {
        return;
    }
    let mouse = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    };
    if RegisterRawInputDevices(&mouse, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32) == 0 {
        return;
    }
    SetTimer(hwnd, 1, 250, None);
    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        DispatchMessageW(&msg);
    }
}

/// Installs the hooks while the Mac shares the pointer and removes them when it stops.
unsafe fn settle() {
    let sharing = shared().is_some();
    HOOKS.with(|h| {
        let (mouse, keyboard) = h.get();
        if sharing && mouse.is_null() {
            let module = GetModuleHandleW(std::ptr::null());
            h.set((
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0),
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0),
            ));
        } else if !sharing && !mouse.is_null() {
            UnhookWindowsHookEx(mouse);
            if !keyboard.is_null() {
                UnhookWindowsHookEx(keyboard);
            }
            h.set((std::ptr::null_mut(), std::ptr::null_mut()));
            KEYS.with(|k| k.borrow_mut().clear());
            BUTTONS.with(|b| b.borrow_mut().clear());
            PENDING.with(|p| p.set((0, 0, None)));
        }
    });
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            settle();
            if let Some((session, _)) = shared() {
                flush(&session);
            }
            0
        }
        WM_INPUT => {
            if let Some((dx, dy)) = raw_motion(lparam) {
                if let Some((session, _)) = shared() {
                    PENDING.with(|p| {
                        let (x, y, at) = p.get();
                        p.set((x.saturating_add(dx), y.saturating_add(dy), at));
                    });
                    if PENDING.with(|p| p.get().2.is_none_or(|at| at.elapsed() >= MOVE_EVERY)) {
                        flush(&session);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Relative movement of a physical mouse; injected input has no device.
unsafe fn raw_motion(lparam: LPARAM) -> Option<(i32, i32)> {
    let mut data: RAWINPUT = std::mem::zeroed();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let read = GetRawInputData(
        lparam as _,
        RID_INPUT,
        (&mut data as *mut RAWINPUT).cast(),
        &mut size,
        std::mem::size_of::<RAWINPUTHEADER>() as u32,
    );
    if read == u32::MAX || data.header.dwType != RIM_TYPEMOUSE || data.header.hDevice.is_null() {
        return None;
    }
    let mouse = data.data.mouse;
    if mouse.usFlags & MOUSE_MOVE_ABSOLUTE != 0 || (mouse.lLastX == 0 && mouse.lLastY == 0) {
        return None;
    }
    Some((mouse.lLastX, mouse.lLastY))
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let next = || CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    if code < 0 {
        return next();
    }
    let info = &*(lparam as *const MSLLHOOKSTRUCT);
    if info.flags & LLMHF_INJECTED != 0 {
        return next();
    }
    let Some((session, on_windows)) = shared() else {
        return next();
    };
    let message = wparam as u32;
    let wheel = (info.mouseData >> 16) as u16 as i16 as i32;
    let input = match message {
        // Raw input carries the motion.
        WM_MOUSEMOVE => return 1,
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP => {
            let right = matches!(message, WM_RBUTTONDOWN | WM_RBUTTONUP);
            let down = matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN);
            // A release whose press stayed on Windows stays on Windows too.
            if !down && !BUTTONS.with(|b| b.borrow_mut().remove(&right)) {
                return next();
            }
            if down {
                BUTTONS.with(|b| b.borrow_mut().insert(right));
            }
            SharedInput::Button {
                button: if right {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                },
                down,
            }
        }
        WM_MOUSEWHEEL => SharedInput::Scroll { dx: 0, dy: wheel },
        WM_MOUSEHWHEEL => SharedInput::Scroll { dx: wheel, dy: 0 },
        // The middle and side buttons act on Windows while the pointer is there (Windows's own
        // cursor is where the Mac put it); on the Mac they do nothing. A release always passes:
        // one without its press does nothing on Windows.
        WM_MBUTTONUP | WM_XBUTTONUP => return next(),
        WM_MBUTTONDOWN | WM_XBUTTONDOWN if on_windows => return next(),
        _ => return 1,
    };
    flush(&session);
    if session.shared.send(&session, input) {
        1
    } else {
        next()
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let next = || CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    if code < 0 {
        return next();
    }
    let info = &*(lparam as *const KBDLLHOOKSTRUCT);
    if info.flags & LLKHF_INJECTED != 0 {
        return next();
    }
    let Some((session, on_windows)) = shared() else {
        return next();
    };
    let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    let vk = info.vkCode;
    let forwarded = KEYS.with(|k| k.borrow().contains(&vk));
    // A key follows its press: pressed on the Mac, released on the Mac.
    if !forwarded && (on_windows || !down) {
        return next();
    }
    if down {
        KEYS.with(|k| k.borrow_mut().insert(vk));
    } else {
        KEYS.with(|k| k.borrow_mut().remove(&vk));
    }
    if session.shared.send(&session, SharedInput::Key { vk, down }) {
        1
    } else {
        next()
    }
}
