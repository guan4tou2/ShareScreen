//! Native Windows controller. Worker IO is supervised independently from the UI thread.
use crate::state::State as Live;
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
    outgoing: Mutex<crate::controller::Outgoing>,
    restarts: Mutex<crate::restart::RestartBudget>,
    /// The update build already asked for, and the one whose installer was started.
    update_steps: Mutex<(String, String)>,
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
/// Sends one JSON command line to the sharing worker.
fn send_worker(line: &Value) -> Result<(), String> {
    let state = STATE.get().unwrap();
    let worker = state.worker.lock().map_err(|_| "controller lock failed")?;
    let worker = worker.as_ref().ok_or("請先開始共享並連上 Mac")?;
    let mut child = worker.process.lock().map_err(|_| "process lock failed")?;
    let pipe = child.stdin.as_mut().ok_or("共享程序無法接收指令")?;
    pipe.write_all(format!("{line}\n").as_bytes())
        .map_err(|e| e.to_string())
}
/// "，建置 9116e4f" for a build_all build; empty for a build without an identifier.
fn build_label(build: &str) -> String {
    let mut parts = build.split('-');
    match (parts.next(), parts.next()) {
        (Some(_), Some(commit)) if commit.len() >= 7 => {
            let dirty = if parts.next().is_some_and(|p| p.starts_with('d')) {
                "，含未提交變更"
            } else {
                ""
            };
            format!("，建置 {}{dirty}", &commit[..7])
        }
        _ => String::new(),
    }
}
fn auto_update(directory: &std::path::Path) -> bool {
    std::fs::read(directory.join("auto-update")).is_ok_and(|v| v == b"1")
}
/// What the home page says about an update from the Mac, and whether it offers the button.
fn update_view(update: &Value, automatic: bool) -> (String, bool) {
    let version = update["version"].as_str().unwrap_or("");
    let build = update["build"].as_str().unwrap_or("");
    let short = build
        .split('-')
        .nth(1)
        .map(|h| &h[..h.len().min(7)])
        .unwrap_or("");
    match update["phase"].as_str() {
        Some("offered") if automatic => (format!("正在準備自動更新到 {version}（{short}）。"), false),
        Some("offered") => (
            format!("已配對的 Mac 有較新的 ShareScreen（{version}，{short}）。更新時連線會中斷約十幾秒，之後自動恢復。"),
            true,
        ),
        Some("fetching") => {
            let size = update["size"].as_u64().unwrap_or(0).max(1);
            let done = update["done"].as_u64().unwrap_or(0);
            (format!("正在從 Mac 下載更新：{}%", done * 100 / size), false)
        }
        Some("ready") => (
            "更新已下載並核對，正在安裝；ShareScreen 會自動重新開啟並恢復共享。".into(),
            false,
        ),
        Some("failed") => (
            format!("更新未完成：{}", update["error"].as_str().unwrap_or("原因不明")),
            true,
        ),
        _ => (String::new(), false),
    }
}
/// Runs the update steps nobody has to click: asking for an offered build when automatic
/// updates are on, and starting a downloaded, verified installer. Each happens once per build.
fn update_step(update: &Value) {
    let Some(state) = STATE.get() else { return };
    let build = update["build"].as_str().unwrap_or("").to_owned();
    if build.is_empty() {
        return;
    }
    match update["phase"].as_str() {
        Some("offered") if auto_update(&state.directory) => {
            let mut steps = state.update_steps.lock().unwrap();
            if steps.0 != build && send_worker(&json!({"op":"update_fetch"})).is_ok() {
                steps.0 = build;
            }
        }
        Some("ready") => {
            let mut steps = state.update_steps.lock().unwrap();
            if steps.1 == build {
                return;
            }
            // Only a file the worker saved in this app's update folder is run.
            let folder = state.directory.join("updates");
            let Some(path) = update["path"].as_str().map(PathBuf::from) else {
                return;
            };
            let named = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("ShareScreenSetup-") && n.ends_with(".exe"));
            if !named || path.parent() != Some(folder.as_path()) || !path.is_file() {
                return;
            }
            steps.1 = build;
            let _ = Command::new(&path)
                .arg("--update")
                .current_dir(&folder)
                .spawn();
        }
        _ => {}
    }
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
/// Sharing always allows clipboard images: the controller's one clipboard switch decides.
/// A start by a person (or at login) gives back the automatic restarts.
fn start(clipboard_only: bool) -> Result<(), String> {
    STATE.get().unwrap().restarts.lock().unwrap().reset();
    launch(clipboard_only)
}
/// The worker stopped without being asked to: its input guardian ended it after a stall of over
/// 3 seconds, it crashed, or it stopped answering. Start it again a few times; then a person
/// decides. Nothing restarts after a stop request or a fatal error.
fn restart_after_failure(clipboard_only: bool, stop: Arc<Mutex<Option<Instant>>>, why: &str) {
    let state = STATE.get().unwrap();
    let attempt = state.restarts.lock().unwrap().take(Instant::now());
    let Some(attempt) = attempt else {
        *state.report.lock().unwrap() = (
            json!({"state_label":"接收程序已停止","details":format!("{why}已自動重新啟動 {} 次仍停止。輸入監視程序會清理按鍵；請解鎖 Windows，確認連接與已配對身分後，再按開始共享。", crate::restart::RestartBudget::LIMIT)}),
            Instant::now(),
        );
        return;
    };
    *state.report.lock().unwrap() = (
        json!({"state_label":"正在自動重新啟動共享","details":format!("{why}已釋放輸入，稍後自動重新啟動（第 {attempt} 次，最多 {} 次）。", crate::restart::RestartBudget::LIMIT)}),
        Instant::now(),
    );
    std::thread::spawn(move || {
        std::thread::sleep(crate::restart::RestartBudget::DELAY);
        // A stop pressed during the wait wins.
        if stop.lock().unwrap().is_some() {
            return;
        }
        if let Err(e) = launch(clipboard_only) {
            *STATE.get().unwrap().report.lock().unwrap() = (
                json!({"state_label":"接收程序已停止","details":format!("自動重新啟動失敗：{e}")}),
                Instant::now(),
            );
        }
    });
}
fn launch(clipboard_only: bool) -> Result<(), String> {
    if STATE.get().unwrap().outgoing.lock().unwrap().busy() {
        return Err("請先停止主控連線".into());
    }
    let state = STATE.get().unwrap();
    if TrustStore::open(&state.directory)
        .map_err(|e| e.to_string())?
        .list()
        .map_err(|e| e.to_string())?
        .is_empty()
    {
        return Err("請先在「裝置」頁和另一台電腦配對，再開始共享。".into());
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
    // Background startup must never widen the last local sharing choice.
    sharescreen_session::fsutil::write_atomic(
        &state.directory.join("sharing-mode"),
        if clipboard_only { b"text" } else { b"auto" },
    )
    .map_err(|e| format!("無法儲存共享用途：{e}"))?;
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args(["--identity-dir"])
        .arg(&state.directory)
        .args(["serve-auto", "--supervised"])
        .args(clipboard_only.then_some("--clipboard-only"))
        .arg("--images")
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
        json!({"state":Live::Starting.code(),"state_label":Live::Starting.label(false),"details":"正在啟動輸入監視程序並偵測可用的私人網路。"}),
        Instant::now(),
    );
    let reader_report = progress.clone();
    let reader_stop = stopped.clone();
    let mut notice = Value::Null;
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
            if let Ok(mut value) = serde_json::from_slice::<Value>(&line) {
                update_step(&value["update"]);
                if value["file_notice"].is_string() {
                    notice = value["file_notice"].clone();
                    continue;
                }
                value["file_notice"] = notice.clone();
                if value["state_label"].is_string() && reader_stop.lock().unwrap().is_none() {
                    *reader_report.lock().unwrap() = (value, Instant::now());
                }
            }
        }
    });
    let watched = process.clone();
    let deadline = stopped.clone();
    std::thread::spawn(move || {
        // Set when the worker stopped on its own; the restart runs after the process lock is released.
        let mut failure: Option<&str> = None;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let mut child = watched.lock().unwrap();
            let requested = *deadline.lock().unwrap();
            match child.try_wait() {
                Ok(Some(exit)) => {
                    let mut state = progress.lock().unwrap();
                    // A fatal error keeps its own report and is not restarted.
                    if state.0["fatal"] != true {
                        if exit.success() || requested.is_some() {
                            state.0 = json!({"state_label":"已停止","details":"Windows 本機可正常操作；要共享時再次啟動。"});
                        } else {
                            failure = Some("接收程序意外停止。");
                        }
                    }
                    break;
                }
                Err(_) => break,
                _ => {}
            }
            let stale = progress.lock().unwrap().1.elapsed() > Duration::from_secs(6);
            if stale || requested.is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
                let _ = child.kill();
                let _ = child.wait();
                if requested.is_none() {
                    failure = Some("接收程序失去回應，已停止。");
                } else {
                    *progress.lock().unwrap() = (
                        json!({"state_label":"已停止失去回應的接收程序","details":"獨立輸入監視程序持續釋放按鍵，解鎖 Windows 後才能完成。"}),
                        Instant::now(),
                    );
                }
                break;
            }
        }
        if let Some(why) = failure {
            restart_after_failure(clipboard_only, deadline, why);
        }
    });
    *slot = Some(Worker {
        process,
        stop: stopped,
    });
    Ok(())
}
fn edit_layout(status: &Value, v: &Value) -> Result<Value, String> {
    use sharescreen_core::{ArrangeEdit, ArrangeLayout};
    let revision = status["layout"][0]
        .as_u64()
        .ok_or("請在主控端開啟排列授權")?
        .to_string();
    let mut layout: ArrangeLayout =
        serde_json::from_str(status["layout"][1].as_str().ok_or("無法讀取排列")?)
            .map_err(|_| "排列格式錯誤")?;
    if !(2..=8).contains(&layout.blocks.len())
        || status["mode_access"] != true
        || status["changing"] == true
    {
        return Err("無法編輯目前排列".into());
    }
    ArrangeEdit::validate_blocks(&layout.blocks).map_err(|e| e.to_string())?;
    if v["op"] != "layout_read" {
        if v["revision"] != revision || v["token"] != status["workspace_token"] {
            return Err("排列已變更，請重新開啟".into());
        }
        let p: Vec<[i32; 2]> =
            serde_json::from_value(v["positions"].clone()).map_err(|_| "無效座標")?;
        if p.len() != layout.blocks.len()
            || p.iter().flatten().any(|x| x.unsigned_abs() > 1_000_000)
        {
            return Err("無效排列".into());
        }
        for (b, [x, y]) in layout.blocks.iter_mut().zip(p) {
            b.x = x.into();
            b.y = y.into()
        }
        if v["op"] == "layout_drag" {
            let n = v["index"].as_u64().ok_or("未選擇螢幕")? as usize;
            let id = layout.blocks.get(n).ok_or("無效螢幕")?.id.clone();
            let mut edit = ArrangeEdit::from_layouts(layout.clone(), layout);
            edit.magnetic_drag(
                &id,
                v["dx"].as_i64().ok_or("dx")?,
                v["dy"].as_i64().ok_or("dy")?,
                v["radius"].as_i64().unwrap_or(24),
                true,
            )
            .map_err(|e| e.to_string())?;
            layout = edit.working().clone()
        } else {
            ArrangeEdit::validate_blocks(&layout.blocks).map_err(|e| e.to_string())?
        }
    }
    let mut result = json!({"revision":revision,"token":status["workspace_token"]});
    for (i, b) in layout.blocks.iter().enumerate() {
        result[format!("name{i}")] = json!(b.name);
        result[format!("rect{i}")] = json!(format!("{} {} {} {}", b.x, b.y, b.width, b.height));
    }
    Ok(result)
}
fn action(value: Value) -> Result<Value, String> {
    let state = STATE
        .get()
        .ok_or("ShareScreen 尚未完成啟動，請稍候再試。")?;
    let text = |key: &str| {
        value[key]
            .as_str()
            .ok_or_else(|| format!("介面內部錯誤（缺少 {key}），請關閉並重新開啟 ShareScreen。"))
    };
    static UPDATE: Mutex<Option<String>> = Mutex::new(None);
    match text("op")? {
        "check_update" => {
            std::thread::spawn(|| {
                let result = sharescreen_session::updates::check();
                *UPDATE.lock().unwrap() = Some(result);
            });
            Ok(json!({}))
        }
        "update_result" => Ok(json!({"message":UPDATE.lock().unwrap().take()})),
        "layout_read" | "layout_drag" => edit_layout(&report(), &value),
        "workspace" => {
            let token = text("token")?;
            let action = value["action"]
                .as_u64()
                .filter(|v| (1..=5).contains(v))
                .ok_or("未知操作")?;
            let worker = state.worker.lock().map_err(|_| "無法確認共享狀態")?;
            let mut child = worker
                .as_ref()
                .ok_or("請先開始共享")?
                .process
                .lock()
                .map_err(|_| "無法取得共享程序")?;
            let status = state.report.lock().map_err(|_| "無法確認連線")?;
            if token.is_empty()
                || status.0["workspace_token"] != token
                || (action != 4 && status.0["changing"] == true)
                || (action <= 2 && status.0["mode_access"] != true)
                || (action == 3 && status.0["can_request"] != true)
                || (action == 4
                    && (text("epoch")?.is_empty() || status.0["desk_epoch"] != value["epoch"]))
                || status.1.elapsed() > Duration::from_secs(5)
            {
                return Err("請在 Mac 允許本次操作".into());
            }
            if action == 5 {
                edit_layout(&status.0, &value)?;
            }
            drop(status);
            let command = json!({"op":"workspace","action":action,"positions":value["positions"],"revision":value["revision"],"token":token,"epoch":value["epoch"]});
            writeln!(child.stdin.as_mut().ok_or("未開始共享")?, "{command}")
                .map_err(|_| "無法送出要求")?;
            Ok(
                json!({"message":if action==5{"已送出建議，請在 Mac 確認。"}else if action==4{"正在結束雙向鍵鼠，保留顯示模式。"}else if action==3{"請在 Mac 確認雙向鍵鼠。"}else{"已要求切換，請查看上方連線狀態。"}}),
            )
        }
        "file_send" | "file_save" => {
            let worker = state.worker.lock().map_err(|_| "無法確認共享狀態")?;
            let mut child = worker
                .as_ref()
                .ok_or("請先開始共享")?
                .process
                .lock()
                .map_err(|_| "無法取得共享程序")?;
            let status = state.report.lock().map_err(|_| "無法確認連線")?;
            if status.0["transfer"] != true || status.1.elapsed() > Duration::from_secs(5) {
                return Err("請確認兩端使用 0.14 並開啟共用剪貼簿".into());
            }
            if Some(text("expected_session")?.parse::<u64>().unwrap_or_default())
                != status.0["session"].as_u64()
                || (text("op")? == "file_save"
                    && Some(text("expected_receipt")?.parse::<u64>().unwrap_or_default())
                        != status.0["receipt"].as_u64())
            {
                return Err("連線或收到的檔案已變更，請重新確認".into());
            }
            let command = json!({"op":text("op")?,"path":text("path")?,"session":status.0["session"],"receipt":status.0["receipt"]});
            drop(status);
            writeln!(child.stdin.as_mut().ok_or("未開始共享")?, "{command}")
                .map_err(|_| "無法送出要求")?;
            Ok(json!({"message":"正在處理檔案，請查看傳輸狀態。"}))
        }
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
                match report.0["state"].as_str().and_then(Live::from_code) {
                    Some(Live::Reverse) => Connection::Reverse,
                    Some(Live::TextOnly) => Connection::TextOnly,
                    Some(Live::Windows) => Connection::Windows,
                    Some(Live::MacExtended) => Connection::MacExtended,
                    Some(Live::Waiting) => Connection::Waiting,
                    _ => Connection::Unknown,
                }
            };
            let metrics = if running && !stopping && report.1.elapsed() <= Duration::from_secs(5) {
                report.0["live_metrics"].as_object().cloned()
            } else {
                None
            };
            let local_rtt = (running && !stopping && report.1.elapsed() <= Duration::from_secs(5))
                .then(|| report.0["live_rtt"].as_f64())
                .flatten();
            drop(report);
            let outgoing = state
                .outgoing
                .lock()
                .unwrap()
                .telemetry()
                .unwrap_or_default();
            let rtt = outgoing["rtt_ms"]
                .as_f64()
                .or(local_rtt)
                .map(|x| format!("{x:.1}"));
            let sent = outgoing["video_written_fps"]
                .as_f64()
                .map(|x| format!("{x:.1}"));
            let network = crate::network::inventory(&[]);
            let monitors = crate::detect_monitors().ok();
            Ok(
                json!({"rtt":rtt,"sent":sent,"metrics":metrics.as_ref().and_then(|m|m.get("details")),
                    "received":metrics.as_ref().and_then(|m|m.get("received")),
                    "painted":metrics.as_ref().and_then(|m|m.get("painted")),"diagnostic_summary": summary(Context { paired, sharing: running, stopping,
                desktop_available: crate::guardian::desktop_available(), connection,
                monitors: monitors.as_deref(), network: &network })}),
            )
        }
        "status" => {
            let mut output = report();
            output["editable"] = json!(output["layout"].is_array());
            {
                let mut out = state.outgoing.lock().unwrap();
                output["out_message"] = json!(out.poll());
                output["out_busy"] = json!(out.busy());
                output["out_connected"] = json!(out.control_open());
                output["can_share"] = json!(out.can_share());
                output["sending"] = json!(out.sending());
                output["send_error"] = json!(out.video_error());
                output["out_peer"] = json!(out.selected);
            }
            let automatic = auto_update(&state.directory);
            let (update_text, update_button) = update_view(&output["update"], automatic);
            output["auto_update"] = json!(automatic);
            output["update_text"] = json!(update_text);
            output["update_button"] = json!(update_button);
            output["details"] = json!(format!(
                "版本：{}{}\n{}",
                env!("SHARESCREEN_APP_VERSION"),
                build_label(sharescreen_session::peer_update::BUILD),
                output["details"].as_str().unwrap_or("")
            ));
            if let Some(host) = state.pairing.lock().unwrap().as_ref() {
                let snapshot = host.server.snapshot();
                output["pair_code"] = json!(snapshot.code);
                output["pair_phase"] = json!(snapshot.phase);
                output["pair_status"] = json!(match snapshot.phase.as_str() {
                    "offering" => "等待另一台電腦輸入配對碼",
                    "pending" => "等待你允許此裝置",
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
                output["pair_status"] = json!("先顯示配對碼，再到另一台電腦輸入");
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
            output["transfer_session"] =
                json!(output["session"].as_u64().unwrap_or_default().to_string());
            output["transfer_receipt"] =
                json!(output["receipt"].as_u64().unwrap_or_default().to_string());
            output["sharing"] = json!(running);
            if !running && worker.as_ref().is_some_and(|w|!matches!(w.process.lock().unwrap().try_wait(), Ok(Some(exit)) if exit.success())){
                output["fatal"]=json!(true);
            }
            output["stopping"] = json!(stopping);
            let live_state = output["state"].as_str().and_then(Live::from_code);
            output["next_step"] = json!(if output["pair_phase"] == "pending" {
                "確認下方的裝置名稱，再按允許完成配對。"
            } else if output["pair_phase"] == "offering" {
                "在主控端尋找這台 Windows，輸入下方六位配對碼。"
            } else if output["pair_phase"] == "approving" {
                "正在完成配對，請稍候；完成後再開始共享。"
            } else if stopping {
                "正在釋放輸入，完成後可再次開始共享。"
            } else if running && live_state == Some(Live::Starting) {
                "正在偵測連線與啟動接收端，狀態就緒後再從主控端連線。"
            } else if running && output["fatal"] == true {
                "接收端發生錯誤，請停止共享並確認連線後重試。"
            } else if running && output["changing"] == true {
                "正在切換，完成後可繼續操作。"
            } else if running && output["dual"] == true {
                "雙向鍵鼠已就緒。移到藍邊或點一下進入 Mac，按 Esc 結束。"
            } else if running && output["desk_epoch"].as_str().is_some_and(|s| !s.is_empty()) {
                "請點一下雙向鍵鼠邀請視窗確認，或取消邀請。"
            } else if running && output["mode_access"] == true {
                "可從首頁或螢幕頁切換顯示模式。"
            } else if running
                && output["workspace_token"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            {
                "要切換模式，請在 Mac 首頁開啟「本次允許 Windows 切換顯示模式」。"
            } else if running && live_state == Some(Live::Reverse) {
                "控制視窗取得焦點並按一下後才能操作 Mac，按 Esc 暫停，關閉控制視窗結束。"
            } else if running && live_state == Some(Live::TextOnly) {
                "已啟用剪貼簿模式。若要使用鍵鼠與畫面，請停止後改為開始共享，並確認 Mac 設為自動協商。"
            } else if running && live_state == Some(Live::ClipboardWaiting) {
                "請在主控端開啟 ShareScreen 並連線。"
            } else if running {
                "在主控端連線；完成排列與權限後開始控制。"
            } else if trusted.is_empty() {
                "請在「裝置」顯示配對碼，或在「首頁」輸入對方的配對碼。"
            } else {
                "已記住裝置。按「開始共享」，再到主控端連線。"
            });
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            output["startup"] =
                json!(unsafe { ss_startup(wide(&exe.to_string_lossy()).as_ptr(), -1) } == 1);
            Ok(output)
        }
        "check_target" => {
            if !text("ip")?.trim().is_empty() {
                sharescreen_session::host::lan(text("ip")?.trim())?;
            }
            let peer = text("peer")?;
            if peer == state.identity.fingerprint_hex
                || !TrustStore::open(&state.directory)
                    .map_err(|e| e.to_string())?
                    .is_trusted_hex(peer)
                    .unwrap_or(false)
            {
                return Err("請先選擇已配對的另一台電腦".into());
            }
            Ok(json!({"ok":true}))
        }
        "sources" => {
            let out = state.outgoing.lock().unwrap();
            if !out.can_share() {
                return Err("請先連線到允許接收畫面的 Mac".into());
            }
            let mut response = json!({"peer":out.selected});
            for (i, m) in crate::detect_monitors()
                .map_err(|e| e.to_string())?
                .iter()
                .enumerate()
            {
                response[format!("label{i}")] = json!(format!(
                    "{}，{} × {}，{}",
                    m.name,
                    m.width,
                    m.height,
                    m.connector.as_deref().unwrap_or("顯示器")
                ));
                response[format!("source{i}")] = json!(crate::controller::source_key(m));
            }
            Ok(response)
        }
        "share_screen" => {
            let out = state.outgoing.lock().unwrap();
            if text("peer")? != out.selected {
                return Err("連線已變更".into());
            }
            out.start_video(text("source")?)?;
            Ok(json!({"message":"正在啟動畫面分享"}))
        }
        "stop_screen" => {
            state.outgoing.lock().unwrap().stop_video()?;
            Ok(json!({"message":"已停止分享"}))
        }
        "out_pair" | "out_connect" => {
            if state
                .worker
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|w| !matches!(w.process.lock().unwrap().try_wait(), Ok(Some(_))))
            {
                return Err("請先停止本機共享".into());
            }
            if state.pairing.lock().unwrap().as_ref().is_some_and(|p| {
                matches!(
                    p.server.snapshot().phase.as_str(),
                    "pending" | "offering" | "approving"
                )
            }) {
                return Err("請先取消接收端配對".into());
            }
            let mut out = state.outgoing.lock().unwrap();
            if text("op")? == "out_pair" {
                out.pair(&state.directory, text("ip")?, text("code")?)?;
            } else {
                out.connect(
                    &state.directory,
                    state.identity.clone(),
                    text("ip")?,
                    text("peer")?,
                )?;
            }
            Ok(json!({"message":"正在聯絡對方…"}))
        }
        "start" | "start_text" => {
            start(text("op")? == "start_text")?;
            Ok(json!({"message":"正在啟動，請等待狀態更新。"}))
        }
        "update_exit" => {
            // Sharing that is running and not already stopping resumes after the update.
            let sharing = state
                .worker
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|w| w.stop.lock().unwrap().is_none());
            let marker = state.directory.join(crate::installer::RESUME_MARKER);
            if sharing {
                std::fs::write(&marker, b"1").map_err(|e| e.to_string())?;
            } else {
                let _ = std::fs::remove_file(&marker);
            }
            state.outgoing.lock().unwrap().stop();
            if let Some(host) = state.pairing.lock().unwrap().as_ref() {
                host.server.cancel();
            }
            stop()?;
            Ok(json!({"message":"為更新而結束"}))
        }
        "stop" => {
            state.outgoing.lock().unwrap().stop();
            if let Some(host) = state.pairing.lock().unwrap().as_ref() {
                host.server.cancel();
            }
            stop()?;
            Ok(json!({"message":"停止要求已送出；畫面與遠端輸入將釋放。"}))
        }
        "pair_start" => {
            if state.outgoing.lock().unwrap().busy() {
                return Err("請先停止主控連線".into());
            }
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
            Ok(json!({"message":"配對入口已開啟。請在主控端 尋找此 Windows 並輸入六位配對碼。"}))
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
            Ok(json!({"message":"公開憑證已匯出；請交給 Mac 並在主控端 核對 Windows 指紋。"}))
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
            Ok(json!({"message":"已信任 Mac。請在主控端信任此 Windows，再開始共享。"}))
        }
        "revoke" => {
            state.outgoing.lock().unwrap().stop();
            TrustStore::open(&state.directory)
                .map_err(|e| e.to_string())?
                .revoke(text("fingerprint")?)
                .map_err(|e| e.to_string())?;
            Ok(json!({"message":"已撤銷信任；既有連線會停止。"}))
        }
        "update_now" => {
            send_worker(&json!({"op":"update_fetch"}))?;
            Ok(json!({"message":"正在從 Mac 下載更新。"}))
        }
        "auto_update" => {
            let enabled = value["enabled"]
                .as_bool()
                .ok_or("介面內部錯誤（缺少 enabled），請關閉並重新開啟 ShareScreen。")?;
            let file = state.directory.join("auto-update");
            if enabled {
                std::fs::write(&file, b"1")
            } else {
                std::fs::remove_file(&file).or_else(|e| {
                    if e.kind() == std::io::ErrorKind::NotFound {
                        Ok(())
                    } else {
                        Err(e)
                    }
                })
            }
            .map_err(|e| format!("無法儲存自動更新設定：{e}"))?;
            Ok(
                json!({"message":if enabled{"已開啟自動更新：連上有較新版本的已配對 Mac 時會自動下載並安裝。"}else{"已關閉自動更新；有新版本時會在首頁顯示「立即更新」。"}}),
            )
        }
        "startup" => {
            let enabled = value["enabled"]
                .as_bool()
                .ok_or("介面內部錯誤（缺少 enabled），請關閉並重新開啟 ShareScreen。")?;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            if unsafe { ss_startup(wide(&exe.to_string_lossy()).as_ptr(), enabled as i32) } < 0 {
                return Err("無法更新登入後啟動設定。".into());
            }
            Ok(
                json!({"message":if enabled{"登入後將自動啟動；未配對時只顯示介面，不啟用網路控制。"}else{"已關閉登入後啟動。"}}),
            )
        }
        _ => Err("介面內部錯誤（unknown action），請關閉並重新開啟 ShareScreen。".into()),
    }
}
extern "C" fn callback(pointer: *const c_char) -> *mut c_char {
    let outcome = std::panic::catch_unwind(|| {
        if pointer.is_null() {
            return Err("介面內部錯誤（empty action），請關閉並重新開啟 ShareScreen。".into());
        }
        let bytes = unsafe { CStr::from_ptr(pointer) }.to_bytes();
        if bytes.len() > 64 * 1024 {
            return Err("介面內部錯誤（action too large），請關閉並重新開啟 ShareScreen。".into());
        }
        action(serde_json::from_slice(bytes).map_err(|_| {
            "介面內部錯誤（invalid action），請關閉並重新開啟 ShareScreen。".to_string()
        })?)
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
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        crate::stall::log_only(
            PathBuf::from(local)
                .join("ShareScreen")
                .join("logs")
                .join("manager.log"),
        );
    }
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
    STATE.set(State{outgoing:Mutex::default(),restarts:Mutex::default(),update_steps:Mutex::default(),worker:Mutex::new(None),pairing:Mutex::new(None),report:Arc::new(Mutex::new((json!({"state_label":"尚未開始共享","details":format!("本機位址：{addresses}\n首次請顯示一次性配對碼，在另一台電腦輸入後於此視窗允許。啟動後自動使用可用的 Wi-Fi／有線私人網路。")}),Instant::now()))),directory,identity}).map_err(|_|"controller already initialized")?;
    // Installers from earlier in-app updates have done their work.
    if let Ok(entries) = std::fs::read_dir(STATE.get().unwrap().directory.join("updates")) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    if background {
        let mode = std::fs::read(STATE.get().unwrap().directory.join("sharing-mode"));
        let clipboard_only = match mode {
            Ok(value) => value != b"auto",
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        let _ = start(clipboard_only);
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
