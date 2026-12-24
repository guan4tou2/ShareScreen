#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod native {
    use serde_json::{json, Value};
    use sharescreen_windows::{
        installer,
        manager::{free, ss_install_registration, ss_manager_show, wide},
    };
    use std::{
        ffi::{c_char, CStr, CString},
        path::PathBuf,
        sync::OnceLock,
    };
    use windows_sys::Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*};
    include!(concat!(env!("OUT_DIR"), "/installer_payload.rs"));
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    static UNINSTALL_MODE: OnceLock<bool> = OnceLock::new();
    fn busy() -> bool {
        unsafe {
            if !FindWindowW(wide("ShareScreenManager").as_ptr(), std::ptr::null()).is_null() {
                return true;
            }
            let handle = OpenMutexW(
                0x00100000,
                0,
                wide("Local\\ShareScreenInputGuardian").as_ptr(),
            );
            if !handle.is_null() {
                CloseHandle(handle);
                return true;
            }
        }
        false
    }
    /// The data directory the app keeps its identity, pairings and resume marker in.
    fn data_dir() -> Result<PathBuf, String> {
        Ok(
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA unavailable")?)
                .join("ShareScreen/identity"),
        )
    }
    /// Asks a running ShareScreen to exit for the update and waits until it and its input
    /// guardian are gone. Returns whether it was running.
    fn close_running() -> Result<bool, String> {
        const STILL_RUNNING: &str =
            "ShareScreen 沒有結束。請從通知區離開 ShareScreen，並確認 Windows 已解鎖，再安裝或更新。";
        if !busy() {
            return Ok(false);
        }
        let window = unsafe { FindWindowW(wide("ShareScreenManager").as_ptr(), std::ptr::null()) };
        if window.is_null() {
            return Err(STILL_RUNNING.into());
        }
        let message = unsafe { RegisterWindowMessageW(wide("ShareScreenUpdateExit").as_ptr()) };
        if message == 0 || unsafe { PostMessageW(window, message, 0, 0) } == 0 {
            return Err(STILL_RUNNING.into());
        }
        // Stopping releases held keys and closes the received screen; allow it some time.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while busy() {
            if std::time::Instant::now() > deadline {
                return Err(STILL_RUNNING.into());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Ok(true)
    }
    fn execute(value: Value) -> Result<Value, String> {
        let root = ROOT.get().ok_or("installation directory missing")?;
        match value["op"]
            .as_str()
            .ok_or("介面內部錯誤（invalid action），請關閉並重新開啟 ShareScreen。")?
        {
            "status" => {
                let installed = root.join(".sharescreen-install.json").is_file()
                    && root.join("ShareScreenAgent.exe").is_file();
                let uninstall = UNINSTALL_MODE.get().copied().unwrap_or(false);
                Ok(
                    json!({"state_label":if uninstall {"解除安裝 ShareScreen"} else if installed {"更新 ShareScreen"} else {"安裝 ShareScreen"},
                    "details":format!("版本：{}\n安裝位置：{}\n{}更新保留配對與排列；不需管理員權限。",
                        env!("SHARESCREEN_APP_VERSION"),root.display(),
                        if uninstall {"--uninstall 模式：只移除程式與解除安裝登記，配對資料與其他檔案保留。\n"} else if installed {"偵測到已安裝，可更新。\n"} else {""}),
                    "installed":installed,"uninstall_mode":uninstall,"busy":busy()}),
                )
            }
            "install" => {
                let self_bytes = std::fs::read(std::env::current_exe().map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                let was_running = close_running()?;
                let installed = installer::install(root, PAYLOAD, &self_bytes, || {
                    if unsafe { ss_install_registration(wide(&root.to_string_lossy()).as_ptr(), 0) }
                        == 1
                    {
                        Ok(())
                    } else {
                        Err("無法建立開始功能表或解除安裝入口；已還原原版本。".into())
                    }
                });
                // Reopen what was running, the new version or, after a failed update, the
                // restored one.
                let marker = data_dir()?.join(installer::RESUME_MARKER);
                let was_sharing = marker.is_file();
                let _ = std::fs::remove_file(&marker);
                let relaunch = installer::relaunch(was_running, was_sharing);
                let exe = root.join("ShareScreenAgent.exe");
                let reopened = match relaunch {
                    installer::Relaunch::Nothing => Ok(()),
                    installer::Relaunch::Window => open_detached(&exe, root, &[]),
                    installer::Relaunch::Sharing => open_detached(&exe, root, &["--background"]),
                };
                installed?;
                let message = match (relaunch, reopened) {
                    (_, Err(e)) => {
                        format!("已更新，但無法重新開啟 ShareScreen：{e}。請從開始功能表開啟。")
                    }
                    (installer::Relaunch::Sharing, Ok(())) => {
                        "已更新並重新開始共享；已配對的裝置會自動重新連線。".into()
                    }
                    (installer::Relaunch::Window, Ok(())) => {
                        "已更新並重新開啟 ShareScreen。".into()
                    }
                    (installer::Relaunch::Nothing, Ok(())) => {
                        "安裝完成。按「開啟 ShareScreen」開始使用；已配對的裝置不需重新配對。"
                            .into()
                    }
                };
                Ok(json!({"message":message,"installed":true}))
            }
            "launch" => {
                let exe = root.join("ShareScreenAgent.exe");
                if !root.join(".sharescreen-install.json").is_file() || !exe.is_file() {
                    return Err("請先完成安裝，再開啟 ShareScreen。".into());
                }
                open_detached(&exe, root, &[])
                    .map_err(|e| format!("無法開啟 ShareScreen：{e}。可從開始功能表重試。"))?;
                Ok(json!({"message":"已開啟 ShareScreen；首次使用請依主畫面的配對提示操作。"}))
            }
            "uninstall" => {
                if busy() {
                    return Err("請先從通知區離開 ShareScreen，解鎖 Windows 後再解除安裝。".into());
                }
                let current = std::env::current_exe().map_err(|e| e.to_string())?;
                if current.starts_with(root) {
                    let helper = std::env::temp_dir()
                        .join(format!("ShareScreen-cleanup-{}.exe", std::process::id()));
                    std::fs::copy(&current, &helper).map_err(|e| e.to_string())?;
                    let mut created = FILETIME::default();
                    let mut exit = FILETIME::default();
                    let mut kernel = FILETIME::default();
                    let mut user = FILETIME::default();
                    if unsafe {
                        GetProcessTimes(
                            GetCurrentProcess(),
                            &mut created,
                            &mut exit,
                            &mut kernel,
                            &mut user,
                        )
                    } == 0
                    {
                        return Err("解除安裝程序資訊不可用。".into());
                    }
                    let time =
                        ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
                    std::process::Command::new(helper)
                        .args([
                            "--cleanup",
                            &std::process::id().to_string(),
                            &time.to_string(),
                        ])
                        .spawn()
                        .map_err(|e| e.to_string())?;
                    Ok(json!({"message":"將在此視窗關閉後移除程式；配對資料保留。","close":true}))
                } else {
                    if unsafe { ss_install_registration(wide(&root.to_string_lossy()).as_ptr(), 1) }
                        != 1
                    {
                        return Err("無法移除註冊資料。".into());
                    }
                    installer::remove_owned(root)?;
                    Ok(json!({"message":"已解除安裝，配對資料保留。"}))
                }
            }
            _ => Err("介面內部錯誤（unknown action），請關閉並重新開啟 ShareScreen。".into()),
        }
    }
    extern "C" fn callback(input: *const c_char) -> *mut c_char {
        let outcome = std::panic::catch_unwind(|| {
            if input.is_null() {
                return Err("介面內部錯誤（empty action），請關閉並重新開啟 ShareScreen。".into());
            }
            execute(
                serde_json::from_slice(unsafe { CStr::from_ptr(input) }.to_bytes()).map_err(
                    |_| "介面內部錯誤（invalid action），請關閉並重新開啟 ShareScreen。",
                )?,
            )
        });
        let value = match outcome {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => json!({"error":e}),
            Err(_) => json!({"error":"安裝程序發生錯誤，請保留原版本並重試。"}),
        };
        CString::new(value.to_string()).unwrap().into_raw()
    }
    pub fn run() -> Result<(), String> {
        let root =
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA unavailable")?)
                .join("Programs/ShareScreen");
        ROOT.set(root.clone()).map_err(|_| "setup initialized")?;
        let args = std::env::args().collect::<Vec<_>>();
        let _ = UNINSTALL_MODE.set(args.iter().any(|arg| arg == "--uninstall"));
        // `--update`: install without a window, closing and reopening ShareScreen as needed.
        if args.iter().any(|arg| arg == "--update") {
            return execute(json!({"op":"install"})).map(|_| ());
        }
        if args.get(1).is_some_and(|s| s == "--cleanup") {
            let pid = args
                .get(2)
                .ok_or("parent missing")?
                .parse::<u32>()
                .map_err(|_| "invalid parent")?;
            let expected = args
                .get(3)
                .ok_or("creation missing")?
                .parse::<u64>()
                .map_err(|_| "invalid creation")?;
            let parent =
                unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | 0x00100000, 0, pid) };
            if !parent.is_null() {
                let mut c = FILETIME::default();
                let mut e = FILETIME::default();
                let mut k = FILETIME::default();
                let mut u = FILETIME::default();
                let valid = unsafe { GetProcessTimes(parent, &mut c, &mut e, &mut k, &mut u) } != 0
                    && (((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64) == expected;
                if !valid || unsafe { WaitForSingleObject(parent, 10000) } != WAIT_OBJECT_0 {
                    unsafe {
                        CloseHandle(parent);
                    }
                    return Err("解除安裝程式仍在執行，請等它結束後再試。".into());
                }
                unsafe {
                    CloseHandle(parent);
                }
            }
            if busy() {
                return Err("ShareScreen was restarted; uninstall cancelled".into());
            }
            if unsafe { ss_install_registration(wide(&root.to_string_lossy()).as_ptr(), 1) } != 1 {
                return Err("無法移除安裝登錄資料，請重新執行解除安裝。".into());
            }
            installer::remove_owned(&root)?;
            return Ok(());
        }
        unsafe {
            let _ = ss_manager_show(callback, free, 1, 0);
        }
        Ok(())
    }
    /// Starts ShareScreen outside any job the installer runs in, so whatever waits for the
    /// installer (such as `Start-Process -Wait`) stops waiting when the installer ends. A job
    /// that forbids leaving it gets the plain start instead.
    fn open_detached(
        exe: &std::path::Path,
        root: &std::path::Path,
        args: &[&str],
    ) -> std::io::Result<()> {
        use std::os::windows::process::CommandExt;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let start = |flags: u32| {
            std::process::Command::new(exe)
                .args(args)
                .current_dir(root)
                .creation_flags(flags)
                .spawn()
                .map(|_| ())
        };
        start(CREATE_BREAKAWAY_FROM_JOB).or_else(|_| start(0))
    }
}
#[cfg(windows)]
fn main() {
    if let Err(error) = native::run() {
        let title = sharescreen_windows::manager::wide("ShareScreen 安裝程式");
        let message = sharescreen_windows::manager::wide(&error);
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                0x10,
            );
        }
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Windows required");
}
