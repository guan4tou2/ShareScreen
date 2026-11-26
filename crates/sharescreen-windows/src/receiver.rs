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
        error: *mut std::ffi::c_char,
        capacity: usize,
    ) -> *mut std::ffi::c_void;
    fn ss_receiver_submit(
        handle: *mut std::ffi::c_void,
        data: *const u8,
        length: usize,
        id: u64,
    ) -> i32;
    fn ss_receiver_presented(handle: *mut std::ffi::c_void, id: *mut u64) -> i32;
    fn ss_receiver_stats(handle: *mut std::ffi::c_void, output: *mut u32) -> i32;
    fn ss_receiver_close(handle: *mut std::ffi::c_void) -> i32;
}
#[derive(Default)]
pub struct NativeReceiver(Mutex<Option<usize>>);
impl VideoBackend for NativeReceiver {
    fn prepare(&self, monitor: &MonitorInfo) -> Result<(), String> {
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
    fn stats(&self) -> Option<sharescreen_protocol::VideoStats> {
        let guard = self.0.lock().ok()?;
        let handle = (*guard)?;
        let mut values = [0u32; 8];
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
        })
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
