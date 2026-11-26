//! Independent input-owner process. The network process never calls SendInput directly.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Command {
    Pulse,
    Move { x: i64, y: i64 },
    Key { vk: u32, down: bool },
    Button { left: bool, down: bool },
    Scroll { horizontal: bool, delta: i32 },
    Release,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub seq: u64,
    pub command: Command,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    pub seq: u64,
    pub ok: bool,
    pub error: Option<String>,
}
pub const MAX_IPC: usize = 4096;
/// Only ordered parent commands renew the lease. Revocation is permanent for this process.
pub struct Lease {
    last: Instant,
    seq: u64,
    revoked: bool,
}
impl Default for Lease {
    fn default() -> Self {
        Self {
            last: Instant::now(),
            seq: 0,
            revoked: false,
        }
    }
}
impl Lease {
    pub fn accept(&mut self, seq: u64, now: Instant) -> bool {
        if self.revoked
            || now.duration_since(self.last) > Duration::from_secs(3)
            || seq != self.seq + 1
        {
            self.revoked = true;
            return false;
        }
        self.seq = seq;
        self.last = now;
        true
    }
    pub fn expired(&mut self, now: Instant) -> bool {
        if now.duration_since(self.last) > Duration::from_secs(3) {
            self.revoked = true;
        }
        self.revoked
    }
}

pub trait InputOwner {
    fn held(&self) -> bool;
    fn apply(&mut self, command: Command) -> Result<(), String>;
    fn release(&mut self) -> Result<(), String>;
}
pub trait ParentControl {
    fn alive(&self) -> bool;
    fn terminate(&self);
}
fn read_message<R: std::io::BufRead, T: serde::de::DeserializeOwned>(
    reader: &mut R,
) -> Result<Option<T>, String> {
    use std::io::{BufRead, Read};
    let mut bytes = Vec::new();
    let n = reader
        .take((MAX_IPC + 1) as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(|_| "pipe read failed")?;
    if n == 0 {
        return Ok(None);
    }
    if n > MAX_IPC || bytes.last() != Some(&b'\n') {
        return Err("pipe frame invalid".into());
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| "pipe JSON invalid".into())
}
type Incoming = Result<Option<Request>, String>;
pub fn reader_channel(
    reader: impl std::io::Read + Send + 'static,
) -> std::sync::mpsc::Receiver<Incoming> {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(reader);
        loop {
            let message = read_message::<_, Request>(&mut reader);
            let finished = !matches!(message, Ok(Some(_)));
            if tx.send(message).is_err() || finished {
                break;
            }
        }
    });
    rx
}
pub fn serve_channel(
    rx: std::sync::mpsc::Receiver<Incoming>,
    owner: &mut impl InputOwner,
    parent: &impl ParentControl,
    mut reply: impl FnMut(Reply),
) {
    let mut lease = Lease::default();
    loop {
        if lease.expired(Instant::now()) || !parent.alive() {
            break;
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(Some(request))) => {
                if !lease.accept(request.seq, Instant::now()) {
                    break;
                }
                let outcome = if matches!(request.command, Command::Pulse) {
                    Ok(())
                } else {
                    owner.apply(request.command)
                };
                reply(Reply {
                    seq: request.seq,
                    ok: outcome.is_ok(),
                    error: outcome.err(),
                });
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            _ => break,
        }
    }
    let released = owner.release().is_ok();
    if parent.alive() {
        parent.terminate();
    }
    if released && !owner.held() {
        return;
    }
    loop {
        if owner.release().is_ok() && !owner.held() {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}
#[cfg(windows)]
mod native {
    use super::*;
    use crate::{AgentSendInput, MouseButton, WindowsAgent};
    use std::{
        io::{BufReader, Write},
        process::{Child, ChildStdin, Command as ProcessCommand, Stdio},
        ptr,
        sync::{mpsc, Mutex},
    };
    use windows_sys::Win32::{
        Foundation::*,
        System::StationsAndDesktops::*,
        System::{Diagnostics::ToolHelp::*, Threading::*},
    };
    fn stamp(handle: HANDLE) -> Option<u64> {
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if unsafe { GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user) } == 0
        {
            return None;
        }
        Some(((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64)
    }
    struct Owned(HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn parent_pid() -> Option<u32> {
        let snap = Owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) });
        if snap.0 == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = unsafe { Process32FirstW(snap.0, &mut entry) };
        while ok != 0 {
            if entry.th32ProcessID == std::process::id() {
                return Some(entry.th32ParentProcessID);
            }
            ok = unsafe { Process32NextW(snap.0, &mut entry) };
        }
        None
    }
    pub fn desktop_available() -> bool {
        let desktop = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
        if desktop.is_null() {
            return false;
        }
        let mut name = [0u16; 128];
        let mut needed = 0;
        let ok = unsafe {
            GetUserObjectInformationW(
                desktop,
                UOI_NAME,
                name.as_mut_ptr().cast(),
                256,
                &mut needed,
            )
        };
        unsafe {
            CloseDesktop(desktop);
        }
        let end = name.iter().position(|v| *v == 0).unwrap_or(name.len());
        ok != 0 && String::from_utf16_lossy(&name[..end]).eq_ignore_ascii_case("Default")
    }
    pub fn run(parent: &str) -> Result<(), String> {
        let (pid, time) = parent.split_once(':').ok_or("parent identity missing")?;
        let pid = pid.parse::<u32>().map_err(|_| "invalid parent")?;
        let time = time.parse::<u64>().map_err(|_| "invalid creation time")?;
        if parent_pid() != Some(pid) {
            return Err("guardian must be launched by its actual parent".into());
        }
        let parent = Owned(unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        });
        if parent.0.is_null() || stamp(parent.0) != Some(time) {
            return Err("parent process changed".into());
        }
        let mut path = [0u16; 32768];
        let mut len = path.len() as u32;
        if unsafe { QueryFullProcessImageNameW(parent.0, 0, path.as_mut_ptr(), &mut len) } == 0 {
            return Err("parent image unavailable".into());
        }
        let current = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .to_string();
        if String::from_utf16_lossy(&path[..len as usize])
            .trim_start_matches(r"\\?\")
            .to_lowercase()
            != current.trim_start_matches(r"\\?\").to_lowercase()
        {
            return Err("parent must be the same ShareScreen executable".into());
        }
        let singleton = Owned(unsafe {
            CreateMutexW(
                ptr::null(),
                1,
                wide("Local\\ShareScreenInputGuardian").as_ptr(),
            )
        });
        if singleton.0.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Err(
                "previous input owner is still releasing keys; unlock Windows and retry".into(),
            );
        }
        println!(
            "{}",
            serde_json::to_string(&Reply {
                seq: 0,
                ok: true,
                error: None
            })
            .unwrap()
        );
        let _ = std::io::stdout().flush();
        let mut owner = NativeOwner(WindowsAgent::default());
        let parent = NativeParent(parent);
        serve_channel(
            reader_channel(std::io::stdin()),
            &mut owner,
            &parent,
            |reply| {
                println!("{}", serde_json::to_string(&reply).unwrap());
                let _ = std::io::stdout().flush();
            },
        );

        Ok(())
    }
    struct NativeOwner(WindowsAgent);
    impl InputOwner for NativeOwner {
        fn held(&self) -> bool {
            self.0.has_held()
        }
        fn release(&mut self) -> Result<(), String> {
            if !self.held() {
                return Ok(());
            }
            if !desktop_available() {
                return Err("input desktop unavailable".into());
            }
            self.0.release_all().map_err(|e| e.to_string())
        }
        fn apply(&mut self, command: Command) -> Result<(), String> {
            if !desktop_available() {
                return Err("input desktop unavailable".into());
            }
            match command {
                Command::Move { x, y } => self.0.send_mouse_move(x, y),
                Command::Key { vk, down } => self.0.send_key(vk, down),
                Command::Button { left, down } => self.0.send_mouse_button(
                    if left {
                        MouseButton::Left
                    } else {
                        MouseButton::Right
                    },
                    down,
                ),
                Command::Scroll { horizontal, delta } => self.0.scroll(horizontal, delta),
                Command::Release => self.0.release_all(),
                Command::Pulse => Ok(()),
            }
            .map_err(|e| e.to_string())
        }
    }
    struct NativeParent(Owned);
    impl ParentControl for NativeParent {
        fn alive(&self) -> bool {
            (unsafe { WaitForSingleObject(self.0 .0, 0) }) == WAIT_TIMEOUT
        }
        fn terminate(&self) {
            unsafe {
                TerminateProcess(self.0 .0, 20);
            }
        }
    }
    struct Channel {
        child: Child,
        writer: Option<ChildStdin>,
        replies: mpsc::Receiver<Result<Reply, String>>,
        seq: u64,
        failed: bool,
    }
    pub struct Broker {
        channel: Mutex<Channel>,
    }
    impl Broker {
        pub fn start() -> Result<Self, String> {
            let time = stamp(unsafe { GetCurrentProcess() }).ok_or("parent time unavailable")?;
            let mut child =
                ProcessCommand::new(std::env::current_exe().map_err(|e| e.to_string())?)
                    .arg("--input-guardian")
                    .arg(format!("{}:{time}", std::process::id()))
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| e.to_string())?;
            let writer = child.stdin.take();
            let output = child.stdout.take().ok_or("guardian output missing")?;
            let (tx, replies) = mpsc::sync_channel(8);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(output);
                loop {
                    match read_message::<_, Reply>(&mut reader) {
                        Ok(Some(reply)) => {
                            if tx.send(Ok(reply)).is_err() {
                                break;
                            }
                        }
                        other => {
                            let _ = tx.send(Err(other.err().unwrap_or("guardian closed".into())));
                            break;
                        }
                    }
                }
            });
            match replies.recv_timeout(Duration::from_secs(2)) {
                Ok(Ok(reply)) if reply.seq == 0 && reply.ok => {}
                _ => {
                    drop(writer);
                    let _ = child.wait();
                    return Err(
                        "input guardian unavailable; unlock Windows or stop an existing Agent"
                            .into(),
                    );
                }
            }
            Ok(Self {
                channel: Mutex::new(Channel {
                    child,
                    writer,
                    replies,
                    seq: 0,
                    failed: false,
                }),
            })
        }
        pub fn request(&self, command: Command) -> Result<(), String> {
            let mut c = self.channel.lock().map_err(|_| "guardian lock failed")?;
            if c.failed {
                return Err("guardian unavailable".into());
            }
            c.seq += 1;
            let seq = c.seq;
            let mut bytes =
                serde_json::to_vec(&Request { seq, command }).map_err(|e| e.to_string())?;
            bytes.push(b'\n');
            if c.writer
                .as_mut()
                .ok_or("guardian stopped")?
                .write_all(&bytes)
                .is_err()
            {
                c.failed = true;
                c.writer.take();
                return Err("guardian write failed".into());
            }
            match c.replies.recv_timeout(Duration::from_secs(2)) {
                Ok(Ok(reply)) if reply.seq == seq => {
                    if reply.ok {
                        Ok(())
                    } else {
                        Err(reply.error.unwrap_or("input rejected".into()))
                    }
                }
                _ => {
                    c.failed = true;
                    c.writer.take();
                    Err("guardian response timeout".into())
                }
            }
        }
    }
    impl Drop for Broker {
        fn drop(&mut self) {
            if let Ok(c) = self.channel.get_mut() {
                c.writer.take();
                let _ = c.child.try_wait();
            }
        }
    }
}
#[cfg(windows)]
pub use native::{desktop_available, run, Broker};
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expiry_cannot_be_revived_by_a_late_pulse() {
        let mut lease = Lease::default();
        let start = lease.last;
        assert!(lease.accept(1, start));
        assert!(lease.expired(start + Duration::from_secs(4)));
        assert!(!lease.accept(2, start + Duration::from_secs(4)));
    }
    #[test]
    fn ordered_commands_and_bounded_wire() {
        let mut lease = Lease::default();
        let t = lease.last;
        assert!(lease.accept(1, t));
        assert!(lease.accept(2, t + Duration::from_secs(1)));
        assert!(!lease.accept(2, t + Duration::from_secs(1)));
        let request = Request {
            seq: 1,
            command: Command::Key { vk: 16, down: true },
        };
        let wire = serde_json::to_vec(&request).unwrap();
        assert!(wire.len() < MAX_IPC);
        assert_eq!(serde_json::from_slice::<Request>(&wire).unwrap().seq, 1);
    }
    // Runs the same input-owner loop in a real child process; never calls OS input APIs.
    #[test]
    #[ignore]
    fn process_helper() {
        use std::{
            fs,
            io::Write,
            process::{Command as Process, Stdio},
        };
        let Some(mode) = std::env::var_os("SS_GUARDIAN_TEST_MODE") else {
            return;
        };
        let trace = std::env::var_os("SS_GUARDIAN_TEST_TRACE").unwrap();
        if mode == "parent" {
            let mut child = Process::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "guardian::tests::process_helper",
                    "--nocapture",
                ])
                .env("SS_GUARDIAN_TEST_MODE", "owner")
                .env("SS_GUARDIAN_TEST_TRACE", &trace)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let wire = serde_json::to_string(&Request {
                seq: 1,
                command: Command::Key { vk: 16, down: true },
            })
            .unwrap()
                + "\n";
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(wire.as_bytes())
                .unwrap();
            std::thread::sleep(Duration::from_millis(150));
            std::process::exit(21); // Abrupt network-parent exit; no destructors run.
        }
        struct Recorder {
            trace: std::path::PathBuf,
            held: bool,
            blocked: bool,
        }
        impl Recorder {
            fn log(&self, text: &str) {
                let mut file = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.trace)
                    .unwrap();
                writeln!(file, "{text}").unwrap();
            }
        }
        impl InputOwner for Recorder {
            fn held(&self) -> bool {
                self.held
            }
            fn apply(&mut self, c: Command) -> Result<(), String> {
                if matches!(c, Command::Key { vk: 16, down: true }) {
                    self.held = true;
                    self.log("down-16");
                    Ok(())
                } else {
                    Err("unexpected test input".into())
                }
            }
            fn release(&mut self) -> Result<(), String> {
                if !self.held {
                    return Ok(());
                }
                if !self.blocked {
                    self.blocked = true;
                    self.log("release-blocked");
                    return Err("simulate locked desktop".into());
                }
                self.held = false;
                self.log("up-16");
                Ok(())
            }
        }
        struct Parent;
        impl ParentControl for Parent {
            fn alive(&self) -> bool {
                false
            }
            fn terminate(&self) {}
        }
        // A pipe is authoritative for this portable harness. Keep alive until EOF revokes.
        struct PipeParent;
        impl ParentControl for PipeParent {
            fn alive(&self) -> bool {
                true
            }
            fn terminate(&self) {}
        }
        let _ = Parent;
        serve_channel(
            reader_channel(std::io::stdin()),
            &mut Recorder {
                trace: trace.into(),
                held: false,
                blocked: false,
            },
            &PipeParent,
            |_| {},
        );
    }
    #[test]
    fn real_process_parent_exit_releases_owned_key_and_retries() {
        use std::{
            fs,
            process::{Command as Process, Stdio},
        };
        let trace = std::env::temp_dir().join(format!(
            "ss-owner-crash-{}-{}.log",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut parent = Process::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "guardian::tests::process_helper",
                "--nocapture",
            ])
            .env("SS_GUARDIAN_TEST_MODE", "parent")
            .env("SS_GUARDIAN_TEST_TRACE", &trace)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        assert!(!parent.wait().unwrap().success());
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let text = fs::read_to_string(&trace).unwrap_or_default();
            if text.contains("up-16") {
                assert_eq!(
                    text.lines().collect::<Vec<_>>(),
                    ["down-16", "release-blocked", "up-16"]
                );
                break;
            }
            assert!(
                Instant::now() < end,
                "independent owner failed to release after parent exit: {text}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        fs::remove_file(trace).unwrap();
    }
}
