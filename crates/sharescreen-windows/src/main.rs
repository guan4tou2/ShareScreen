#![cfg_attr(windows, windows_subsystem = "windows")]
//! GUI-managed lifecycle plus explicit CLI. No shared input before pairing.
#[cfg(windows)]
mod runtime {
    use sharescreen_protocol::MonitorInfo;
    use sharescreen_session::{
        backend::{InputBackend, MouseButton},
        identity::Identity,
        server::AgentServer,
        session::{EnvironmentIssue, SessionLimits},
        trust::TrustStore,
    };
    use sharescreen_windows::guardian::{Broker, Command};
    /// Runs a blocking OS query on the blocking pool and keeps pulsing the guardian meanwhile.
    /// A slow query (a monitor query took 2.7 s on hardware) must not exhaust the 3-second lease;
    /// pulses still stop when this runtime itself stops. Gives up after 10 seconds.
    async fn pulsing<T: Send + 'static>(
        broker: &Broker,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, String> {
        let mut job = tokio::task::spawn_blocking(work);
        // A query that never returns must not keep this process alive forever: give up, exit,
        // and let the manager restart the worker, as an expired lease did before.
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            tokio::select! {
                done = &mut job => return done.map_err(|e| e.to_string()),
                _ = tokio::time::sleep_until(deadline) => {
                    sharescreen_windows::stall::note("blocking query did not finish in 10 s");
                    return Err("系統查詢逾時".into());
                }
                _ = tokio::time::sleep(std::time::Duration::from_millis(500)) => {
                    broker.request(Command::Pulse)?;
                }
            }
        }
    }
    use std::{path::PathBuf, sync::Arc};

    fn inventory() -> Result<Vec<MonitorInfo>, String> {
        sharescreen_windows::detect_monitors().map_err(|e| e.to_string())
    }
    fn desktop_available() -> bool {
        sharescreen_windows::guardian::desktop_available()
    }
    fn environment(monitors: &[MonitorInfo]) -> Option<EnvironmentIssue> {
        if !desktop_available() {
            return Some(EnvironmentIssue::WorkstationLocked);
        }
        let geometry = sharescreen_windows::detect_displays();
        if !geometry.is_ok_and(|current| {
            current.len() == monitors.len()
                && current.iter().zip(monitors).all(|(a, b)| {
                    a.id.as_str() == b.id
                        && a.logical.x == b.x
                        && a.logical.y == b.y
                        && a.logical.size.width == b.width
                        && a.logical.size.height == b.height
                        && a.ppi.scaled == b.scale
                })
        }) {
            return Some(EnvironmentIssue::DisplayChanged);
        }
        None
    }
    fn environment_inventory(monitors: &[MonitorInfo]) -> Option<EnvironmentIssue> {
        if let Some(issue) = environment(monitors) {
            return Some(issue);
        }
        if inventory().ok().as_deref() != Some(monitors) {
            return Some(EnvironmentIssue::DisplayChanged);
        }
        None
    }
    struct NativeBackend {
        broker: Arc<Broker>,
        monitors: Vec<MonitorInfo>,
    }
    impl NativeBackend {
        fn input(&self, command: Command) -> Result<(), String> {
            if environment(&self.monitors).is_some() {
                return Err("desktop unavailable or display changed".into());
            }
            self.broker.request(command)
        }
    }
    impl InputBackend for NativeBackend {
        fn move_to(&self, m: &MonitorInfo, x: i64, y: i64) -> Result<(), String> {
            self.input(Command::Move {
                x: m.x + x,
                y: m.y + y,
            })
        }
        fn button(&self, b: MouseButton, down: bool) -> Result<(), String> {
            self.input(Command::Button {
                left: b == MouseButton::Left,
                down,
            })
        }
        fn key(&self, vk: u32, down: bool) -> Result<(), String> {
            self.input(Command::Key { vk, down })
        }
        fn scroll(&self, horizontal: bool, delta: i64) -> Result<(), String> {
            self.input(Command::Scroll {
                horizontal,
                delta: i32::try_from(delta).map_err(|_| "wheel outside i32")?,
            })
        }
        fn release_all(&self) -> Result<(), String> {
            self.broker.request(Command::Release)
        }
        fn park_cursor(&self, m: &MonitorInfo) -> Result<(), String> {
            // A movement through the same guardian and environment checks as input.
            self.input(Command::Move {
                x: m.x + m.width - 1,
                y: m.y + m.height - 1,
            })
        }
    }
    async fn auto_service(
        dir: PathBuf,
        supervised: bool,
        clipboard_only: bool,
        images: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;
        let trust = Arc::new(TrustStore::open(&dir)?);
        if trust.list()?.is_empty() {
            return Err("pair Mac before starting".into());
        }
        let advertised_fingerprint =
            Identity::load(&dir, sharescreen_session::store::default_store())?.fingerprint_hex;
        let broker = Arc::new(Broker::start()?);
        let quitting = Arc::new(AtomicBool::new(false));
        let board = Arc::new(sharescreen_windows::clipboard::WindowsClipboard::new(
            images,
        ));
        let workspace = Arc::new(std::sync::Mutex::new(std::sync::Weak::<
            sharescreen_session::session::SessionInner,
        >::new()));
        // The Mac may let this computer's own mouse and keyboard drive its pointer.
        sharescreen_windows::shared_input::start(workspace.clone());
        if supervised {
            let control = workspace.clone();
            let commands = board.clone();
            let stop = quitting.clone();
            std::thread::spawn(move || {
                use std::io::BufRead;
                for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                    if line == "stop" {
                        break;
                    }
                    if let Ok(request) = serde_json::from_str::<serde_json::Value>(&line) {
                        if request["op"] == "update_fetch" {
                            // The manager asks for the installer the Mac offered; progress and
                            // errors show in the update status of the next report.
                            if let Some(s) = control.lock().unwrap().upgrade() {
                                let _ = s.update.request(&s);
                            }
                            continue;
                        }
                        if request["op"] == "workspace" {
                            let active = control.lock().unwrap().upgrade();
                            if let (Some(s), Some(action @ 1..=5)) =
                                (active, request["action"].as_u64())
                            {
                                if request["token"].as_str() != Some(&s.nonce_get().to_string())
                                    || s.is_breaking_down()
                                {
                                    continue;
                                }
                                if action == 5 {
                                    if s.workspace_access.load(Ordering::SeqCst) {
                                        if let (Some((revision, _)), Ok(positions)) = (
                                            s.workspace_layout.lock().unwrap().clone(),
                                            serde_json::from_value::<Vec<[i32; 2]>>(
                                                request["positions"].clone(),
                                            ),
                                        ) {
                                            if request["revision"]
                                                .as_str()
                                                .and_then(|v| v.parse::<u64>().ok())
                                                == Some(revision)
                                                && (2..=8).contains(&positions.len())
                                            {
                                                let _=s.try_enqueue(sharescreen_protocol::ControlMsg::WorkspaceEdit{revision,positions});
                                            }
                                        }
                                    }
                                } else if action == 4 {
                                    if let Some(epoch) = request["epoch"]
                                        .as_str()
                                        .and_then(|v| v.parse::<u64>().ok())
                                    {
                                        s.desk.close(epoch);
                                    }
                                } else if s.workspace_access.load(Ordering::SeqCst)
                                    || (action == 3
                                        && s.peer_app_version
                                            .read()
                                            .unwrap()
                                            .as_deref()
                                            .is_some_and(
                                            sharescreen_session::updates::independent_desk_request,
                                        ))
                                {
                                    let _ = s.try_enqueue(
                                        sharescreen_protocol::ControlMsg::WorkspaceRequest {
                                            action: action as u8,
                                        },
                                    );
                                }
                            }
                            continue;
                        }
                        let message = commands.command(&request).unwrap_or_else(|e| e);
                        println!("{}", serde_json::json!({"file_notice":message}));
                    }
                }
                stop.store(true, Ordering::SeqCst);
            });
        }
        let stop = quitting.clone();
        tokio::spawn(async move {
            let _ = tokio::signal::ctrl_c().await;
            stop.store(true, Ordering::SeqCst);
        });
        use sharescreen_windows::stall::mark;
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            sharescreen_windows::stall::watch(
                PathBuf::from(local)
                    .join("ShareScreen")
                    .join("logs")
                    .join("receiver.log"),
            );
        }
        loop {
            if quitting.load(Ordering::SeqCst) {
                break;
            }
            mark("loop:guardian");
            broker.request(Command::Pulse)?;
            mark("loop:network");
            // A locked Windows still listens: a Mac that knows about locks stays connected
            // for the clipboard and updates and pauses control until Windows is unlocked.
            let (binds, monitors) = pulsing(&broker, || {
                let info = sharescreen_windows::network::inventory(&[]);
                let binds = sharescreen_windows::network::automatic_addresses(&info, 53001);
                (binds, inventory().unwrap_or_default())
            })
            .await?;
            if binds.is_empty() || monitors.is_empty() || monitors.len() > 7 {
                println!(
                    "{}",
                    serde_json::json!({"state_label":"等待網路或螢幕","details":"請確認有 1～7 個活動 Windows 螢幕與私人 Wi-Fi／有線網路。介面與 IP 變更會自動重新偵測。"})
                );
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            }
            let watched = monitors.clone();
            let watch_binds = binds.clone();
            let net_binds = binds.clone();
            let backend = Arc::new(NativeBackend {
                broker: broker.clone(),
                monitors: monitors.clone(),
            });
            let connected = Arc::new(std::sync::Mutex::new(None::<String>));
            let observed = connected.clone();
            let limits = SessionLimits {
                clipboard_only,
                workspace: Some(workspace.clone()),
                open_desk: Some(Arc::new(sharescreen_windows::controller::open_desk)),
                open_controller: Some(Arc::new(sharescreen_windows::controller::open)),
                status_observer: Some(Arc::new(move |status| {
                    *observed.lock().unwrap() = Some(status);
                })),
                network_inventory: Some(Arc::new(move || {
                    sharescreen_windows::network::inventory(&net_binds)
                })),
                environment_check: Some(Arc::new(move || environment_inventory(&watched))),
                clipboard: Some(board.clone()),
                update_sink: sharescreen_session::peer_update::UpdateSink::current(
                    dir.join("updates"),
                )
                .map(Arc::new),
                shared_input: true,
                ..Default::default()
            };
            mark("loop:identity");
            let identity_dir = dir.clone();
            let identity = pulsing(&broker, move || {
                Identity::load(&identity_dir, sharescreen_session::store::default_store())
            })
            .await??;
            let server = AgentServer {
                identity,
                trust: trust.clone(),
                backend,
                monitors: monitors.clone(),
                limits,
                video: Some(Arc::new(
                    sharescreen_windows::receiver::NativeReceiver::default(),
                )),
            };
            mark("loop:bind");
            let mut listeners = Vec::new();
            let mut bind_error = None;
            for address in &binds {
                match tokio::net::TcpListener::bind(address).await {
                    Ok(listener) => listeners.push(listener),
                    Err(error) => {
                        bind_error = Some(error);
                        break;
                    }
                }
            }
            if let Some(error) = bind_error {
                drop(listeners);
                println!(
                    "{}",
                    serde_json::json!({"state_label":"無法開放接收位址","details":format!("請停止其他 Agent，或確認網路：{error}")})
                );
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            }
            let (tx, rx) = tokio::sync::watch::channel(false);
            let (advertise_stop, advertise_rx) = tokio::sync::watch::channel(false);
            let advertised = binds
                .iter()
                .filter_map(|a| {
                    if let std::net::IpAddr::V4(ip) = a.ip() {
                        Some(ip)
                    } else {
                        None
                    }
                })
                .collect();
            let fingerprint = advertised_fingerprint.clone();
            let mut announcement = tokio::spawn(async move {
                sharescreen_windows::discovery::advertise(fingerprint, advertised, advertise_rx)
                    .await
            });
            let modes = workspace.clone();
            let pulse_broker = broker.clone();
            let stop = quitting.clone();
            let monitor_snapshot = monitors.clone();
            let mailbox = board.clone();
            // The guardian ends this process when pulses stop for 3 seconds. Address and monitor
            // queries can take seconds (one monitor query took 2.7 s on hardware), so they run in
            // their own task on the blocking pool: a slow query delays only the next check, and
            // pulses stop only when this runtime itself stops.
            let tx = Arc::new(tx);
            let restart = tx.clone();
            let next = watch_binds.clone();
            let check_snapshot = monitors.clone();
            let check = tokio::spawn(async move {
                let mut timer = tokio::time::interval(Duration::from_millis(500));
                timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    timer.tick().await;
                    let started = std::time::Instant::now();
                    let query = tokio::task::spawn_blocking(|| {
                        let next = sharescreen_windows::network::automatic_addresses(
                            &sharescreen_windows::network::inventory(&[]),
                            53001,
                        );
                        (next, inventory().ok())
                    });
                    // A query that never returns stops change detection; restart instead, as a
                    // stalled pulse did before.
                    let Ok(Ok((current, now))) =
                        tokio::time::timeout(Duration::from_secs(5), query).await
                    else {
                        sharescreen_windows::stall::note(
                            "address and monitor check failed or timed out",
                        );
                        let _ = restart.send(true);
                        break;
                    };
                    let took = started.elapsed();
                    if took > Duration::from_millis(1500) {
                        sharescreen_windows::stall::note(&format!(
                            "slow address and monitor check took {} ms",
                            took.as_millis()
                        ));
                    }
                    if current != watch_binds || now.as_deref() != Some(&check_snapshot) {
                        let _ = restart.send(true);
                        break;
                    }
                }
            });
            let pulse = tokio::spawn(async move {
                let mut timer = tokio::time::interval(Duration::from_millis(500));
                loop {
                    mark("pulse:wait");
                    timer.tick().await;
                    mark("pulse:guardian");
                    if stop.load(Ordering::SeqCst) || pulse_broker.request(Command::Pulse).is_err()
                    {
                        let _ = tx.send(true);
                        break;
                    }
                    mark("pulse:status");
                    let status = connected
                        .lock()
                        .unwrap()
                        .clone()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
                    let (session, receipt, png) = mailbox.status();
                    let paired = status.as_ref().is_some_and(|s| s["state"] == "connected");
                    let reverse = status
                        .as_ref()
                        .is_some_and(|s| s["roles"]["send_input"] == true);
                    let text_only = status.as_ref().is_some_and(|s| {
                        s["roles"]["receive_input"] == false && s["roles"]["text"] == true
                    });
                    mark("pulse:session");
                    let current = modes
                        .lock()
                        .unwrap()
                        .upgrade()
                        .filter(|s| paired && !s.is_breaking_down() && !text_only && !reverse);
                    let token = current
                        .as_ref()
                        .map(|s| s.nonce_get().to_string())
                        .unwrap_or_default();
                    let access = current
                        .as_ref()
                        .is_some_and(|s| s.workspace_access.load(Ordering::SeqCst));
                    let can_request =
                        access
                            || current.as_ref().is_some_and(|s| {
                                s.peer_app_version.read().unwrap().as_deref().is_some_and(
                                    sharescreen_session::updates::independent_desk_request,
                                )
                            });
                    let grant = current.as_ref().and_then(|s| s.desk.invitation());
                    let desk = grant.is_some_and(|(_, accepted)| accepted);
                    let epoch = grant.map(|(e, _)| e.to_string()).unwrap_or_default();
                    let phase = status
                        .as_ref()
                        .and_then(|v| v["video"]["phase"].as_str())
                        .unwrap_or("off");
                    let changing = !matches!(phase, "active" | "off" | "error");
                    mark("pulse:print");
                    let mac_mode = status
                        .as_ref()
                        .is_some_and(|s| s["video"]["phase"] == "active");
                    println!(
                        "{}",
                        serde_json::json!({"live_rtt":status.as_ref().and_then(|s|s["network"]["rtt_ms"].as_f64()),"live_metrics":current.as_ref().filter(|_|mac_mode).and_then(|s|s.video.receiver_stats()).map(|v|
                            serde_json::json!({"received":format!("{:.1}",v.received_fps_milli as f64 / 1000.),
                            "painted":format!("{:.1}",v.painted_fps_milli as f64 / 1000.),"details":
                            format!("接收畫面  {:.1} fps     提交呈現  {:.1} fps     解碼  {:.1} ms     {}×{}",
                            v.received_fps_milli as f64 / 1000., v.painted_fps_milli as f64 / 1000.,
                            v.decode_us as f64 / 1000., v.width, v.height)})),
                            "update":status.as_ref().map(|s|s["update"].clone()),"layout":current.as_ref().and_then(|s|s.workspace_layout.lock().unwrap().clone()),"workspace_token":token,"mode_access":access,"can_request":can_request,"changing":changing,"input_active":status.as_ref().is_some_and(|s|s["input_active"]==true),"desk_epoch":epoch,"mac_mode":mac_mode,"dual":desk,"session":session,"receipt":receipt,"png":png,"transfer":paired && status.as_ref().is_some_and(|s|s["clipboard_active"]==true && s["peer_app_version"].as_str().is_some_and(|v|v.starts_with("0.14."))),"state":sharescreen_windows::state::State::live(paired,changing,reverse,text_only,mac_mode,clipboard_only).code(),"state_label":sharescreen_windows::state::State::live(paired,changing,reverse,text_only,mac_mode,clipboard_only).label(desk),"details":format!("可用位址：{}\nWindows 螢幕：{}\n{}",next.iter().map(ToString::to_string).collect::<Vec<_>>().join("、"),monitor_snapshot.iter().map(|m|format!("{} {}×{}，{}",m.name,m.width,m.height,m.connector.as_deref().unwrap_or("連接類型未確認"))).collect::<Vec<_>>().join("、"),if paired && reverse{"請在控制視窗按一下開始，Esc 暫停，關閉視窗結束。"}else if paired && text_only{"本次僅啟用剪貼簿模式，鍵鼠和畫面接收已停用。"}else if desk{"雙向鍵鼠已啟用。移到藍邊或點一下進入 Mac，Esc 結束。"}else if paired && access{"可從這裡切換顯示模式。雙向鍵鼠需要在 Mac 確認。"}else if paired{"請在主控端允許本次切換模式。"}else{"在主控端尋找本機，或使用上面的位址連線。"})})
                    );
                }
            });
            let result = server.run_with_listeners(listeners, rx).await;
            pulse.abort();
            check.abort();
            mark("after:advertise");
            let _ = advertise_stop.send(true);
            let advertisement_result =
                tokio::time::timeout(Duration::from_secs(2), &mut announcement).await;
            if advertisement_result.is_err() {
                announcement.abort();
            }
            if let Ok(Ok(Err(error))) = advertisement_result {
                println!(
                    "{}",
                    serde_json::json!({"state_label":"共享已啟動，區網探索不可用","details":format!("仍可手動使用 IP 連線：{error}")})
                );
            }
            if let Err(error) = result {
                if matches!(
                    error,
                    sharescreen_session::error::Error::Backend(_)
                        | sharescreen_session::error::Error::Trust(_)
                ) {
                    return Err(error.into());
                }
                println!(
                    "{}",
                    serde_json::json!({"state_label":"連線暫時無法啟動","details":error.to_string()})
                );
            }
            mark("after:release");
            broker.request(Command::Release)?;
            mark("after:sleep");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        broker.request(Command::Release)?;
        Ok(())
    }

    pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut args = std::env::args().skip(1).collect::<Vec<_>>();
        let dir = if args.first().is_some_and(|v| v == "--identity-dir") {
            if args.len() < 3 {
                return Err("--identity-dir requires directory and command".into());
            }
            let dir = PathBuf::from(args.remove(1));
            args.remove(0);
            dir
        } else {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA unavailable")?)
                .join("ShareScreen/identity")
        };
        let command = args.first().map(String::as_str).unwrap_or("gui");
        match command {
            "gui" | "--background" => {sharescreen_windows::manager::run(dir,command=="--background")?;}
            "serve-auto" => {auto_service(dir,args.iter().any(|v|v=="--supervised"),args.iter().any(|v|v=="--clipboard-only"),args.iter().any(|v|v=="--images")).await?;}

            "init" => {
                if args.len()!=1 {return Err("usage: ShareScreenAgent init".into());}
                let id=Identity::create_or_load(&dir,sharescreen_session::store::default_store())?;
                println!("{}",serde_json::json!({"fingerprint":id.fingerprint_hex,"certificate_path":sharescreen_session::identity::cert_path(&dir)}));
            }
            "trust" => {
                if args.len()!=3 {return Err("usage: ShareScreenAgent trust <peer.pem> <verified-sha256>".into());}
                let pem=std::fs::read_to_string(&args[1])?;
                let fp=TrustStore::open(&dir)?.add_with_expected_sha256(&pem,&args[2])?;
                println!("Trusted: {fp}");
            }
            "revoke" => {
                if args.len()!=2 {return Err("usage: ShareScreenAgent revoke <sha256>".into());}
                println!("Revoked: {}",TrustStore::open(&dir)?.revoke(&args[1])?);
            }
            "connections" => { println!("{}",serde_json::to_string_pretty(&sharescreen_windows::network::inventory(&[]))?); }
            "probe-share" => {
                let seconds=args.get(1).and_then(|v|v.parse().ok()).unwrap_or(5u64).clamp(1,60);
                println!("{}",serde_json::to_string_pretty(&sharescreen_windows::controller::probe_share(seconds).map_err(std::io::Error::other)?)?);
            }
            "displays" => { println!("{}",serde_json::to_string_pretty(&inventory().map_err(std::io::Error::other)?)?); }
            "serve" => {
                if args.len()<2 || args.len()>9 {return Err("usage: ShareScreenAgent serve <local-IP:53001> [<other-local-IP:53001> ...]".into());}
                let binds=args[1..].iter().map(|s|s.parse::<std::net::SocketAddr>()).collect::<Result<Vec<_>,_>>()?;
                let report=sharescreen_windows::network::inventory(&[]);
                if report.error.is_some() || binds.iter().any(|b|!sharescreen_windows::network::local_bind_available(b,&report)) {return Err("listener IP must belong to an active local adapter; run connections to see addresses".into());}
                if binds.iter().copied().collect::<std::collections::HashSet<_>>().len()!=binds.len(){return Err("duplicate listener address".into());}
                let monitors=inventory().map_err(std::io::Error::other)?;
                if monitors.is_empty() || monitors.len()>7 {return Err("Supports 1..7 Windows monitors; Mac and Windows together support up to 8 displays".into());}
                if !desktop_available() {return Err("unlock Windows before starting agent".into());}
                let backend=Arc::new(NativeBackend {broker:Arc::new(Broker::start()?),monitors:monitors.clone()});
                let guardian=backend.broker.clone();
                let pulse=tokio::spawn(async move {let mut tick=tokio::time::interval(std::time::Duration::from_millis(500));loop {tick.tick().await;if guardian.request(Command::Pulse).is_err(){break;}}});
                let watched=monitors.clone();
                let network_binds=binds.clone();
                let limits=SessionLimits {network_inventory:Some(Arc::new(move||sharescreen_windows::network::inventory(&network_binds))),environment_check:Some(Arc::new(move||environment_inventory(&watched))),clipboard:Some(Arc::new(sharescreen_windows::clipboard::WindowsClipboard::default())),..Default::default()};
                let server=AgentServer {video:Some(Arc::new(sharescreen_windows::receiver::NativeReceiver::default())),identity:Identity::load(&dir,sharescreen_session::store::default_store())?,trust:Arc::new(TrustStore::open(&dir)?),backend,monitors,limits};
                let (tx,rx)=tokio::sync::watch::channel(false);
                tokio::spawn(async move {let _=tokio::signal::ctrl_c().await;let _=tx.send(true);});
                println!("ShareScreen Agent: {binds:?}; Ctrl+C stops and releases remote input.");
                let result=server.run_on_addresses(&binds,rx).await;pulse.abort();result?;
            }
            _ => println!("ShareScreenAgent [--identity-dir <directory>] init | trust <peer.pem> <verified-sha256> | revoke <sha256> | displays | connections | serve <local-IP:53001> [<other-local-IP:53001> ...]"),
        }
        Ok(())
    }
}
#[cfg(windows)]
#[tokio::main]
async fn main() {
    unsafe {
        let _ = windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    if std::env::args().nth(1).as_deref() == Some("--input-guardian") {
        if let Err(e) =
            sharescreen_windows::guardian::run(&std::env::args().nth(2).unwrap_or_default())
        {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = runtime::run().await {
        let message = format!("ShareScreen：{e}");
        println!(
            "{}",
            serde_json::json!({"state_label":"無法開始共享","details":message,"fatal":true})
        );
        if !std::env::args().any(|a| a == "--supervised") {
            let text: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
            let title: Vec<u16> = "ShareScreen".encode_utf16().chain(Some(0)).collect();
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                    std::ptr::null_mut(),
                    text.as_ptr(),
                    title.as_ptr(),
                    windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Windows required; use sharescreen-sim for local simulation.");
    std::process::exit(1);
}
