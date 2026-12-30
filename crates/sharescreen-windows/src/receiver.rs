//! Native receiver lifetime is protected by one mutex; C worker owns its own reference.
use sharescreen_protocol::MonitorInfo;
use sharescreen_session::video::{Packet, VideoBackend};
use std::sync::Mutex;
unsafe extern "C" {
    fn ss_receiver_open(
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        sw: u32,
        sh: u32,
        fps: u32,
        hevc: i32,
        full_range: i32,
        chroma444: i32,
        error: *mut std::ffi::c_char,
        capacity: usize,
    ) -> *mut std::ffi::c_void;
    fn ss_receiver_writable(handle: *mut std::ffi::c_void) -> i32;
    fn ss_receiver_submit(
        handle: *mut std::ffi::c_void,
        data: *const u8,
        length: usize,
        id: u64,
    ) -> i32;
    fn ss_receiver_presented(handle: *mut std::ffi::c_void, id: *mut u64) -> i32;
    fn ss_receiver_stats(handle: *mut std::ffi::c_void, output: *mut u32) -> i32;
    fn ss_receiver_take_refresh(handle: *mut std::ffi::c_void) -> i32;
    fn ss_receiver_close(handle: *mut std::ffi::c_void) -> i32;
    fn ss_receiver_cursor(handle: *mut std::ffi::c_void, x: i32, y: i32, visible: i32) -> i32;
    fn ss_receiver_cursor_image(
        handle: *mut std::ffi::c_void,
        bgra: *const u8,
        length: usize,
        width: i32,
        height: i32,
        hot_x: i32,
        hot_y: i32,
    ) -> i32;
}
#[derive(Default)]
pub struct NativeReceiver(Mutex<Option<usize>>);
impl VideoBackend for NativeReceiver {
    fn prepare(&self, monitor: &MonitorInfo) -> Result<(), String> {
        self.prepare_profile(monitor, sharescreen_session::video::STANDARD)
    }
    /// H.264 and HEVC as before, plus (0.15) a picture at the screen's own shape and in 0–255.
    fn capabilities(&self) -> sharescreen_protocol::VideoCapabilities {
        let mut caps =
            sharescreen_protocol::VideoCapabilities::legacy(true, false).with_any_aspect();
        caps.color_ranges
            .push(sharescreen_protocol::frames::RANGE_FULL.into());
        // The system HEVC decoder turns a 4:4:4 stream into AYUV in software and with D3D11.
        caps.codecs
            .push(sharescreen_protocol::frames::VIDEO_HEVC_444.into());
        caps
    }
    fn prepare_profile(
        &self,
        monitor: &MonitorInfo,
        profile: sharescreen_session::video::Profile,
    ) -> Result<(), String> {
        self.prepare_stream(monitor, profile, false)
    }
    fn prepare_stream(
        &self,
        monitor: &MonitorInfo,
        profile: sharescreen_session::video::Profile,
        full_range: bool,
    ) -> Result<(), String> {
        self.prepare_picture(monitor, profile, full_range, false)
    }
    fn prepare_picture(
        &self,
        monitor: &MonitorInfo,
        (sw, sh, fps, hevc): sharescreen_session::video::Profile,
        full_range: bool,
        chroma444: bool,
    ) -> Result<(), String> {
        if chroma444 && !hevc {
            return Err("4:4:4 needs HEVC".into());
        }
        let mut guard = self.0.lock().map_err(|_| "receiver lock poisoned")?;
        if let Some(handle) = guard.take() {
            if unsafe { ss_receiver_close(handle as *mut _) } == 0 {
                return Err("receiver shutdown timeout".into());
            }
        }
        let mut error = [0i8; 256];
        let x = i32::try_from(monitor.x).map_err(|_| "monitor origin out of range")?;
        let y = i32::try_from(monitor.y).map_err(|_| "monitor origin out of range")?;
        let handle = unsafe {
            ss_receiver_open(
                x,
                y,
                monitor.width as i32,
                monitor.height as i32,
                sw,
                sh,
                fps,
                hevc as i32,
                full_range as i32,
                chroma444 as i32,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        if handle.is_null() {
            return Err(unsafe { std::ffi::CStr::from_ptr(error.as_ptr()) }
                .to_string_lossy()
                .into_owned());
        }
        *guard = Some(handle as usize);
        Ok(())
    }
    fn accepts_next(&self) -> bool {
        self.0.lock().is_ok_and(|guard| {
            guard.is_some_and(|handle| unsafe { ss_receiver_writable(handle as *mut _) != 0 })
        })
    }
    fn submit(&self, packet: &Packet) -> Result<(), String> {
        let guard = self.0.lock().map_err(|_| "receiver lock poisoned")?;
        let handle = guard.ok_or("receiver closed")?;
        if unsafe {
            ss_receiver_submit(
                handle as *mut _,
                packet.data.as_ptr(),
                packet.data.len(),
                packet.id,
            )
        } == 0
        {
            Err("receiver closed or frame submission failed".into())
        } else {
            Ok(())
        }
    }
    fn presented(&self) -> Result<Option<u64>, String> {
        let guard = self.0.lock().map_err(|_| "receiver lock poisoned")?;
        let handle = guard.ok_or("receiver closed")?;
        let mut id = 0;
        if unsafe { ss_receiver_presented(handle as *mut _, &mut id) } == 0 {
            Err("receiver exited or decoding failed".into())
        } else {
            Ok((id != 0).then_some(id))
        }
    }
    fn take_refresh(&self) -> bool {
        let Ok(guard) = self.0.lock() else {
            return false;
        };
        guard.is_some_and(|handle| unsafe { ss_receiver_take_refresh(handle as *mut _) != 0 })
    }
    fn stats(&self) -> Option<sharescreen_protocol::VideoStats> {
        let guard = self.0.lock().ok()?;
        let handle = (*guard)?;
        let mut values = [0u32; 13];
        if unsafe { ss_receiver_stats(handle as *mut _, values.as_mut_ptr()) } == 0 {
            return None;
        }
        Some(sharescreen_protocol::VideoStats {
            stream_id: 0,
            received_fps_milli: values[0],
            painted_fps_milli: values[1],
            decode_us: values[2],
            convert_us: values[3],
            paint_us: values[4],
            width: values[5],
            height: values[6],
            overwritten_fps_milli: values[7],
            cursor_received_hz_milli: values[8],
            cursor_painted_hz_milli: values[9],
            cursor_latency_us: values[10],
            cursor_latency_max_us: values[11],
            gpu_presenting: match values[12] {
                1 => Some(false),
                2 => Some(true),
                _ => None,
            },
        })
    }
    fn supports_cursor(&self) -> bool {
        true
    }
    fn cursor(&self, x: i32, y: i32, visible: bool) {
        if let Ok(guard) = self.0.lock() {
            if let Some(handle) = *guard {
                unsafe { ss_receiver_cursor(handle as *mut _, x, y, visible.into()) };
            }
        }
    }
    fn cursor_image(&self, width: u32, height: u32, hot_x: u32, hot_y: u32, bgra: &[u8]) {
        if let Ok(guard) = self.0.lock() {
            if let Some(handle) = *guard {
                unsafe {
                    ss_receiver_cursor_image(
                        handle as *mut _,
                        bgra.as_ptr(),
                        bgra.len(),
                        width as i32,
                        height as i32,
                        hot_x as i32,
                        hot_y as i32,
                    )
                };
            }
        }
    }
    fn stop(&self) -> Result<(), String> {
        let mut guard = self.0.lock().map_err(|_| "receiver lock poisoned")?;
        if let Some(handle) = guard.take() {
            if unsafe { ss_receiver_close(handle as *mut _) } == 0 {
                return Err("receiver window shutdown timeout".into());
            }
        }
        Ok(())
    }
}
impl Drop for NativeReceiver {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
