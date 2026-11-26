//! Native Windows controller. Worker IO is supervised independently from the UI thread.
use serde_json::{json, Value};
use sharescreen_session::{identity::Identity, trust::TrustStore};
use std::os::windows::process::CommandExt;
use std::{
    ffi::{c_char, CStr, CString},
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
unsafe extern "C" {
    pub fn ss_manager_show(
        action: extern "C" fn(*const c_char) -> *mut c_char,
        free: unsafe extern "C" fn(*mut c_char),
        setup: i32,
        hidden: i32,
    ) -> i32;
    fn ss_manager_focus() -> i32;
    pub fn ss_startup(exe: *const u16, mode: i32) -> i32;
    pub fn ss_install_registration(dir: *const u16, remove: i32) -> i32;
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
/// # Safety
/// Pointer must be null or an unfreed CString returned by the matching callback.
pub unsafe extern "C" fn free(pointer: *mut c_char) {
    if !pointer.is_null() {
        unsafe {
            drop(CString::from_raw(pointer));
        }
    }
}
struct Worker {
    process: Arc<Mutex<Child>>,
    stop: Arc<Mutex<Option<Instant>>>,
}
struct State {
    worker: Mutex<Option<Worker>>,
    report: Arc<Mutex<(Value, Instant)>>,
    directory: PathBuf,
    identity: Identity,
    pairing: Mutex<Option<PairHost>>,
}
struct PairHost {
    server: sharescreen_session::pairing::PairingServer,
    advertisement_stop: Option<tokio::sync::watch::Sender<bool>>,
}
impl Drop for PairHost {
    fn drop(&mut self) {
        self.server.cancel();
        if let Some(stop) = &self.advertisement_stop {
            let _ = stop.send(true);
        }
    }
}
static STATE: OnceLock<State> = OnceLock::new();
fn report() -> Value {
    STATE.get().unwrap().report.lock().unwrap().0.clone()
}
fn stop() -> Result<(), String> {
    let state = STATE.get().unwrap();
    let worker = state.worker.lock().map_err(|_| "controller lock failed")?;
    if let Some(worker) = worker.as_ref() {
        let mut child = worker.process.lock().map_err(|_| "process lock failed")?;
        if let Some(pipe) = child.stdin.as_mut() {
            let _ = pipe.write_all(b"stop\n");
        }
        *worker.stop.lock().unwrap() = Some(Instant::now());
        *state.report.lock().unwrap() = (
            json!({"state_label":"正在停止並釋放輸入…","details":"接收畫面會關閉；失敗的按鍵釋放由獨立監視程序持續重試。"}),
            Instant::now(),
        );
    }
    Ok(())
}
fn start() -> Result<(), String> {
    let state = STATE.get().unwrap();
    if TrustStore::open(&state.directory)
        .map_err(|e| e.to_string())?
        .list()
        .map_err(|e| e.to_string())?
        .is_empty()
    {
        return Err("請先顯示一次性配對碼，在 Mac 輸入並於本機允許，再啟動共享。".into());
    }
    let mut slot = state.worker.lock().map_err(|_| "controller lock failed")?;
    if let Some(worker) = slot.as_ref() {
        if worker
            .process
            .lock()
            .unwrap()
            .try_wait()
            .map_err(|e| e.to_string())?
            .is_none()
        {
            return Err("接收程序正在執行或停止，請等待狀態更新。".into());
        }
    }
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args(["--identity-dir"])
        .arg(&state.directory)
        .args(["serve-auto", "--supervised"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().ok_or("worker output unavailable")?;
    let process = Arc::new(Mutex::new(child));
    let stopped = Arc::new(Mutex::new(None::<Instant>));
    let progress = state.report.clone();
    *progress.lock().unwrap() = (
        json!({"state_label":"正在啟動…","details":"正在啟動輸入監視程序並偵測可用的私人網路。"}),
        Instant::now(),
    );
    let reader_report = progress.clone();
    let reader_stop = stopped.clone();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            let n = match reader.by_ref().take(24 * 1024).read_until(b'\n', &mut line) {
                Ok(n) => n,
                Err(_) => break,
            };
            if n == 0 || n >= 24 * 1024 || line.last() != Some(&b'\n') {
                break;
            }
            if let Ok(value) = serde_json::from_slice::<Value>(&line) {
                if value["state_label"].is_string() && reader_stop.lock().unwrap().is_none() {
                    *reader_report.lock().unwrap() = (value, Instant::now());
                }
            }
        }
    });
    let watched = process.clone();
    let deadline = stopped.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(250));
        let mut child = watched.lock().unwrap();
        match child.try_wait() {
            Ok(Some(exit)) => {
                let mut state = progress.lock().unwrap();
                state.0 = if state.0["fatal"] == true {
                    state.0.clone()
                } else if exit.success() {
                    json!({"state_label":"已停止","details":"Windows 本機可正常操作；要共享時再次啟動。"})
                } else {
                    json!({"state_label":"接收程序已停止","details":"輸入監視程序會清理按鍵。請解鎖 Windows 後重新啟動；若仍失敗，檢查連接與已配對身分。"})
                };
                break;
            }
            Err(_) => break,
            _ => {}
        }
        let requested = *deadline.lock().unwrap();
        let stale = progress.lock().unwrap().1.elapsed() > Duration::from_secs(6);
        if stale || requested.is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
            let _ = child.kill();
            let _ = child.wait();
            *progress.lock().unwrap() = (
                json!({"state_label":"已停止失去回應的接收程序","details":"獨立輸入監視程序持續釋放按鍵，解鎖 Windows 後才能完成。"}),
                Instant::now(),
            );
            break;
        }
    });
    *slot = Some(Worker {
        process,
        stop: stopped,
    });
    Ok(())
}
fn action(value: Value) -> Result<Value, String> {
    let state = STATE.get().ok_or("controller not ready")?;
    let text = |key: &str| value[key].as_str().ok_or_else(|| format!("missing {key}"));
    match text("op")? {
        "diagnostics" => {
            use crate::diagnostics::{summary, Connection, Context};
            let paired = !TrustStore::open(&state.directory)
                .map_err(|e| e.to_string())?
                .list()
                .map_err(|e| e.to_string())?
                .is_empty();
            let worker = state.worker.lock().map_err(|_| "controller lock failed")?;
            let running = worker.as_ref().is_some_and(|worker| {
                worker
                    .process
                    .lock()
                    .unwrap()
                    .try_wait()
                    .ok()
                    .is_some_and(|exit| exit.is_none())
            });
            let stopping = running
                && worker
                    .as_ref()
                    .is_some_and(|worker| worker.stop.lock().unwrap().is_some());
            drop(worker);
            let report = state.report.lock().map_err(|_| "report lock failed")?;
            let connection = if report.1.elapsed() > Duration::from_secs(15) {
                Connection::Unknown
            } else {
                match report.0["state_label"].as_str() {
                    Some("已連線 · Windows 模式") => Connection::Windows,
                    Some("已連線 · 所選螢幕顯示 Mac 延伸桌面") => {
                        Connection::MacExtended
                    }
                    Some("已啟動 · 等待已配對 Mac") => Connection::Waiting,
                    _ => Connection::Unknown,
                }
            };
            drop(report);
            let network = crate::network::inventory(&[]);
            let monitors = crate::detect_monitors().ok();
            Ok(
                json!({"diagnostic_summary": summary(Context { paired, sharing: running, stopping,
                desktop_available: crate::guardian::desktop_available(), connection,
                monitors: monitors.as_deref(), network: &network })}),
            )
        }
        "status" => {
            let mut output = report();
            output["details"] = json!(format!(
                "版本：{}-dev\n{}",
                env!("SHARESCREEN_APP_VERSION"),
                output["details"].as_str().unwrap_or("")
            ));
            if let Some(host) = state.pairing.lock().unwrap().as_ref() {
                let snapshot = host.server.snapshot();
                output["pair_code"] = json!(snapshot.code);
                output["pair_phase"] = json!(snapshot.phase);
                output["pair_status"] = json!(match snapshot.phase.as_str() {
                    "offering" => "等待 Mac 輸入配對碼",
                    "pending" => "等待你允許此 Mac",
                    "approving" => "正在完成配對",
                    "complete" => "配對完成",
                    _ => "配對已結束",
                });
                output["pair_detail"] = json!(snapshot.message);
                output["pair_request"] = json!(if snapshot.phase == "pending" {
                    snapshot.request_id
                } else {
                    String::new()
                });
                output["pair_peer"] = json!(snapshot.peer_name);
                if snapshot.phase == "complete" || snapshot.phase == "closed" {
                    if let Some(stop) = &host.advertisement_stop {
                        let _ = stop.send(true);
                    }
                }
            } else {
                output["pair_status"] = json!("先顯示配對碼，再到 Mac 配對");
                output["pair_detail"] = json!("只需配對一次；之後不用交換憑證或輸入指紋。");
            }
            output["fingerprint"] = json!(state.identity.fingerprint_hex);
            output["certificate"] =
                json!(sharescreen_session::identity::cert_path(&state.directory).to_string_lossy());
            let trusted = TrustStore::open(&state.directory)
                .map_err(|e| e.to_string())?
                .list()
                .map_err(|e| e.to_string())?;
            output["trusted"] = json!(trusted.join("\n"));
            output["paired"] = json!(!trusted.is_empty());
            let worker = state.worker.lock().map_err(|_| "controller lock failed")?;
            let running = worker.as_ref().is_some_and(|worker| {
                worker
                    .process
                    .lock()
                    .unwrap()
                    .try_wait()
                    .ok()
                    .is_some_and(|exit| exit.is_none())
            });
            let stopping = running
                && worker
                    .as_ref()
                    .is_some_and(|worker| worker.stop.lock().unwrap().is_some());
            output["sharing"] = json!(running);
            output["stopping"] = json!(stopping);
            output["next_step"] = json!(if output["pair_phase"] == "pending" {
                "確認下方的 Mac 名稱，再按允許完成配對。"
            } else if output["pair_phase"] == "offering" {
                "在 Mac 工作區尋找這台 Windows，輸入下方六位配對碼。"
            } else if output["pair_phase"] == "approving" {
                "正在完成配對，請稍候；完成後再啟動共享。"
            } else if stopping {
                "正在釋放輸入，完成後可再次啟動共享。"
            } else if running && output["state_label"] == "正在啟動…" {
                "正在偵測連線與啟動接收端，狀態就緒後再從 Mac 連線。"
            } else if running && output["fatal"] == true {
                "接收端發生錯誤，請停止共享並確認連線後重試。"
            } else if running {
                "在 Mac 工作區連線；完成排列與權限後開始控制。"
            } else if trusted.is_empty() {
                "先顯示一次性配對碼，再到 Mac 工作區完成配對。"
            } else {
                "已記住 Mac。按「啟動共享」，再到 Mac 工作區連線。"
            });
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            output["startup"] =
                json!(unsafe { ss_startup(wide(&exe.to_string_lossy()).as_ptr(), -1) } == 1);
            Ok(output)
        }
        "start" => {
            start()?;
            Ok(json!({"message":"正在啟動，請等待狀態更新。"}))
        }
        "stop" => {
            if let Some(host) = state.pairing.lock().unwrap().as_ref() {
                host.server.cancel();
            }
            stop()?;
            Ok(json!({"message":"停止要求已送出；畫面與遠端輸入將釋放。"}))
        }
        "pair_start" => {
            use sharescreen_session::pairing::{PairingPolicy, PairingServer, PAIR_PORT};
            let mut slot = state.pairing.lock().unwrap();
            if slot.as_ref().is_some_and(|host| {
                matches!(
                    host.server.snapshot().phase.as_str(),
                    "offering" | "pending" | "approving"
                )
            }) {
                return Err("目前已有有效配對碼，若要更新請先取消配對。".into());
            }
            *slot = None;
            let addresses =
                crate::network::automatic_addresses(&crate::network::inventory(&[]), PAIR_PORT);
            let server = PairingServer::start(
                state.identity.clone(),
                TrustStore::open(&state.directory).map_err(|e| e.to_string())?,
                addresses,
                PairingPolicy::default(),
            )?;
            let snapshot = server.snapshot();
            let sharing = state.worker.lock().unwrap().as_ref().is_some_and(|w| {
                w.process
                    .lock()
                    .unwrap()
                    .try_wait()
                    .ok()
                    .flatten()
                    .is_none()
            });
            let advertisement_stop = if sharing {
                None
            } else {
                let (stop, receiver) = tokio::sync::watch::channel(false);
                let fingerprint = state.identity.fingerprint_hex.clone();
                let addresses = snapshot
                    .listeners
                    .iter()
                    .filter_map(|a| match a.ip() {
                        std::net::IpAddr::V4(ip) => Some(ip),
                        _ => None,
                    })
                    .collect();
                let lifetime_stop = stop.clone();
                std::thread::spawn(move || {
                    if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        runtime.block_on(async {
                            let _ = tokio::time::timeout(
                                Duration::from_secs(120),
                                crate::discovery::advertise(fingerprint, addresses, receiver),
                            )
                            .await;
                            let _ = lifetime_stop.send(true);
                        });
                    }
                });
                Some(stop)
            };
            *slot = Some(PairHost {
                server,
                advertisement_stop,
            });
            Ok(json!({"message":"配對入口已開啟。請在 Mac 尋找此 Windows 並輸入六位配對碼。"}))
        }
        "pair_cancel" => {
            if let Some(host) = state.pairing.lock().unwrap().as_ref() {
                host.server.cancel();
                if let Some(stop) = &host.advertisement_stop {
                    let _ = stop.send(true);
                }
            }
            Ok(json!({"message":"已取消配對；已配對裝置不受影響。"}))
        }
        "pair_approve" | "pair_reject" => {
            let slot = state.pairing.lock().unwrap();
            let host = slot.as_ref().ok_or("目前沒有配對要求")?;
            let allow = text("op")? == "pair_approve";
            host.server.decide(text("request_id")?, allow)?;
            Ok(json!({"message":if allow {"正在完成配對…"} else {"已拒絕此配對要求。"}}))
        }
        "export" => {
            let target = PathBuf::from(text("path")?);
            if target.extension().and_then(|s| s.to_str()) != Some("pem") {
                return Err("請以 .pem 保存公開憑證。".into());
            }
            let source = sharescreen_session::identity::cert_path(&state.directory);
            if source != target {
                std::fs::copy(source, target).map_err(|e| e.to_string())?;
            }
            Ok(json!({"message":"公開憑證已匯出；請交給 Mac 並在 Mac 核對 Windows 指紋。"}))
        }
        "trust" => {
            let path = PathBuf::from(text("path")?);
            if std::fs::metadata(&path).map_err(|e| e.to_string())?.len() > 20 * 1024 {
                return Err("公開憑證檔過大。".into());
            }
            let pem = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            TrustStore::open(&state.directory)
                .map_err(|e| e.to_string())?
                .add_with_expected_sha256(&pem, text("fingerprint")?)
                .map_err(|e| format!("指紋與憑證不符或無法保存：{e}"))?;
            Ok(json!({"message":"已信任 Mac。請在 Mac 信任此 Windows，再啟動共享。"}))
        }
        "revoke" => {
            TrustStore::open(&state.directory)
                .map_err(|e| e.to_string())?
                .revoke(text("fingerprint")?)
                .map_err(|e| e.to_string())?;
            Ok(json!({"message":"已撤銷信任；既有連線會停止。"}))
        }
        "startup" => {
            let enabled = value["enabled"].as_bool().ok_or("missing enabled")?;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            if unsafe { ss_startup(wide(&exe.to_string_lossy()).as_ptr(), enabled as i32) } < 0 {
                return Err("無法更新登入後啟動設定。".into());
            }
            Ok(
                json!({"message":if enabled{"登入後將自動啟動；未配對時只顯示介面，不啟用網路控制。"}else{"已關閉登入後啟動。"}}),
            )
        }
        _ => Err("unknown action".into()),
    }
}
extern "C" fn callback(pointer: *const c_char) -> *mut c_char {
    let outcome = std::panic::catch_unwind(|| {
        if pointer.is_null() {
            return Err("empty action".into());
        }
        let bytes = unsafe { CStr::from_ptr(pointer) }.to_bytes();
        if bytes.len() > 64 * 1024 {
            return Err("action too large".into());
        }
        action(serde_json::from_slice(bytes).map_err(|_| "invalid action".to_string())?)
    });
    let output = match outcome {
        Ok(Ok(v)) => v,
        Ok(Err(error)) => json!({"error":error}),
        Err(_) => json!({"error":"控制介面發生錯誤，請停止後重新開啟。"}),
    };
    CString::new(output.to_string()).unwrap().into_raw()
}
pub fn run(directory: PathBuf, background: bool) -> Result<(), String> {
    use windows_sys::Win32::{Foundation::*, System::Threading::CreateMutexW};
    let singleton = unsafe {
        CreateMutexW(
            std::ptr::null(),
            1,
            wide("Local\\ShareScreenManager").as_ptr(),
        )
    };
    if singleton.is_null() {
        return Err("controller mutex unavailable".into());
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = ss_manager_focus();
            CloseHandle(singleton);
        }
        return Ok(());
    }
    let identity =
        Identity::create_or_load(&directory, sharescreen_session::store::default_store())
            .map_err(|e| e.to_string())?;
    let info = crate::network::inventory(&[]);
    let addresses = info
        .adapters
        .iter()
        .filter(|a| a.up)
        .flat_map(|a| a.addresses.iter())
        .cloned()
        .collect::<Vec<_>>()
        .join("、");
    STATE.set(State{worker:Mutex::new(None),pairing:Mutex::new(None),report:Arc::new(Mutex::new((json!({"state_label":"尚未啟動共享","details":format!("本機位址：{addresses}\n首次請顯示一次性配對碼，在 Mac 輸入後於此視窗允許。啟動後自動使用可用的 Wi-Fi／有線私人網路。")}),Instant::now()))),directory,identity}).map_err(|_|"controller already initialized")?;
    if background {
        let _ = start();
    }
    unsafe {
        ss_manager_show(callback, free, 0, background as i32);
    }
    let _ = stop();
    STATE.get().unwrap().pairing.lock().unwrap().take();
    if let Some(worker) = STATE.get().unwrap().worker.lock().unwrap().take() {
        for _ in 0..20 {
            if worker
                .process
                .lock()
                .unwrap()
                .try_wait()
                .ok()
                .flatten()
                .is_some()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let mut child = worker.process.lock().unwrap();
        if child.try_wait().ok().flatten().is_none() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    unsafe {
        CloseHandle(singleton);
    }
    Ok(())
}
