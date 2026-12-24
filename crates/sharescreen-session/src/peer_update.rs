//! In-app update of an agent by its paired controller.
//!
//! The Mac app carries the Windows installer of the same build. When a Windows agent that
//! announced `update_receiver` runs an older build, the Mac offers its installer
//! (UpdateOffer: version, build, size, SHA-256). Nothing moves until the agent asks for it
//! (UpdateRequest), on a click or with automatic updates on. The installer then travels in
//! 8 KiB pieces over the same mutual-TLS session; the agent checks the size and the SHA-256
//! from the offer and saves it. Running it is the Windows app's step.
//!
//! Only a paired controller can offer, and a paired controller already controls the agent's
//! keyboard and mouse, so this adds no new trust. An agent never accepts an older build.
use ring::digest;
use sharescreen_protocol::ControlMsg;
use std::{path::PathBuf, sync::Mutex};

/// Installer bytes per UpdateChunk. As base64 this is 10.9 KiB, inside a 16 KiB control frame.
pub const CHUNK_BYTES: usize = 8 * 1024;
/// Largest installer accepted. Today's is about 8.5 MB.
pub const MAX_SIZE: u64 = 64 * 1024 * 1024;
/// This build: `<commit time>-<12 hex digits of the commit>`, plus `-d<build time>` for a
/// build of uncommitted changes. Empty when the build script did not set it: such a build
/// neither offers nor accepts updates.
pub const BUILD: &str = env!("SHARESCREEN_BUILD_ID");
/// This app's release, as Hello reports it.
pub const APP_VERSION: &str = env!("SHARESCREEN_APP_VERSION");

fn build_key(build: &str) -> Option<(u64, u64)> {
    let mut parts = build.split('-');
    let commit = parts.next()?.parse().ok()?;
    let hash = parts.next()?;
    if hash.len() != 12 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let local = match parts.next() {
        None => 0,
        Some(part) => part.strip_prefix('d')?.parse().ok()?,
    };
    parts.next().is_none().then_some((commit, local))
}
/// `candidate` is a later build than `current`. Unknown or malformed builds are never later.
pub fn newer(candidate: &str, current: &str) -> bool {
    matches!((build_key(candidate), build_key(current)), (Some(a), Some(b)) if a > b)
}
fn release(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.strip_suffix("-dev").unwrap_or(version).split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let value = (next()?, next()?, next()?);
    parts.next().is_none().then_some(value)
}
/// An update from `version` never goes back to an earlier release than `current`.
fn not_older(version: &str, current: &str) -> bool {
    matches!((release(version), release(current)), (Some(a), Some(b)) if a >= b)
}
fn sha256_hex(data: &[u8]) -> String {
    digest::digest(&digest::SHA256, data)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The installer a controller offers.
pub struct UpdateSource {
    pub version: String,
    pub build: String,
    pub path: PathBuf,
}
impl UpdateSource {
    /// The Windows installer inside this Mac app bundle, built together with this app.
    pub fn bundled() -> Option<Self> {
        build_key(BUILD)?;
        let exe = std::env::current_exe().ok()?;
        let path = exe
            .parent()?
            .parent()?
            .join("Resources/Windows/ShareScreenSetup-Windows-x64.exe");
        path.is_file().then(|| Self {
            version: APP_VERSION.into(),
            build: BUILD.into(),
            path,
        })
    }
}

/// Where an agent keeps a received installer, and the build it runs now.
pub struct UpdateSink {
    pub dir: PathBuf,
    pub build: String,
}
impl UpdateSink {
    /// This build, saving under `dir`. None for a build without a known identifier.
    pub fn current(dir: PathBuf) -> Option<Self> {
        build_key(BUILD).map(|_| Self {
            dir,
            build: BUILD.into(),
        })
    }
}

#[derive(Clone)]
struct Offer {
    version: String,
    build: String,
    size: u64,
    sha256: String,
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    /// Agent: an offer is waiting for a request. Controller: the offer was sent.
    Offered,
    /// Agent: receiving the installer.
    Fetching {
        data: Vec<u8>,
        next: u32,
        count: u32,
    },
    /// Controller: sending the installer.
    Sending {
        data: Vec<u8>,
        next: u32,
        count: u32,
    },
    /// Controller: every piece was queued.
    Sent,
    /// Agent: the verified installer is saved here.
    Ready(PathBuf),
    Failed(String),
}

#[derive(Default)]
struct State {
    offer: Option<Offer>,
    phase: Phase,
    peer_build: String,
    peer_receiver: bool,
}

/// Per-session update state, on both ends.
#[derive(Default)]
pub struct Update {
    state: Mutex<State>,
}

fn count_for(size: u64) -> u32 {
    size.div_ceil(CHUNK_BYTES as u64) as u32
}

impl Update {
    /// Controller: what the agent announced in its Capabilities.
    pub fn set_peer(&self, build: &str, receiver: bool) {
        let mut state = self.state.lock().unwrap();
        state.peer_build = build.chars().take(64).collect();
        state.peer_receiver = receiver;
    }
    /// Controller: offer this app's installer when the agent runs an older build.
    pub fn offer_if_newer(&self, inner: &crate::session::SessionInner) {
        let Some(source) = inner.limits.update_source.as_deref() else {
            return;
        };
        let peer_version = inner.peer_app_version.read().unwrap().clone();
        let offer = {
            let state = self.state.lock().unwrap();
            if !state.peer_receiver
                || !newer(&source.build, &state.peer_build)
                || !peer_version.is_some_and(|v| not_older(&source.version, &v))
            {
                return;
            }
            drop(state);
            let Ok(data) = std::fs::read(&source.path) else {
                return;
            };
            if data.is_empty() || data.len() as u64 > MAX_SIZE {
                return;
            }
            Offer {
                version: source.version.clone(),
                build: source.build.clone(),
                size: data.len() as u64,
                sha256: sha256_hex(&data),
            }
        };
        let message = ControlMsg::UpdateOffer {
            version: offer.version.clone(),
            build: offer.build.clone(),
            size: offer.size,
            sha256: offer.sha256.clone(),
        };
        let mut state = self.state.lock().unwrap();
        if inner.try_enqueue(message).is_ok() {
            state.offer = Some(offer);
            state.phase = Phase::Offered;
        }
    }
    /// Controller: the agent asked for the offered installer.
    pub fn on_request(
        &self,
        inner: &crate::session::SessionInner,
        build: &str,
    ) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        let Some(offer) = state.offer.clone().filter(|o| o.build == build) else {
            return Err("unexpected-update-request".into());
        };
        if matches!(state.phase, Phase::Sending { .. }) {
            return Ok(());
        }
        let source = inner
            .limits
            .update_source
            .as_deref()
            .ok_or("unexpected-update-request")?;
        // The file is read again: it must still be the installer that was offered.
        match std::fs::read(&source.path) {
            Ok(data) if data.len() as u64 == offer.size && sha256_hex(&data) == offer.sha256 => {
                state.phase = Phase::Sending {
                    data,
                    next: 0,
                    count: count_for(offer.size),
                };
            }
            _ => state.phase = Phase::Failed("Mac 上的 Windows 安裝檔已變更，請重新連線".into()),
        }
        Ok(())
    }
    /// Controller: the writer has an installer piece to send.
    pub fn sending(&self) -> bool {
        matches!(self.state.lock().unwrap().phase, Phase::Sending { .. })
    }
    /// Controller: the next installer piece, in order.
    pub fn next_chunk(&self) -> Option<ControlMsg> {
        let mut state = self.state.lock().unwrap();
        let Phase::Sending { data, next, count } = &mut state.phase else {
            return None;
        };
        let index = *next;
        let count = *count;
        let start = index as usize * CHUNK_BYTES;
        let piece = data[start..data.len().min(start + CHUNK_BYTES)].to_vec();
        *next += 1;
        if *next == count {
            state.phase = Phase::Sent;
        }
        Some(ControlMsg::UpdateChunk {
            index,
            count,
            data: piece,
        })
    }

    /// Agent: a controller offers an installer. Offers that are not newer are ignored.
    pub fn on_offer(
        &self,
        inner: &crate::session::SessionInner,
        version: String,
        build: String,
        size: u64,
        sha256: String,
    ) -> Result<(), String> {
        let Some(sink) = inner.limits.update_sink.as_deref() else {
            return Err("unexpected-update-offer".into());
        };
        if version.len() > 40
            || build.len() > 64
            || size == 0
            || size > MAX_SIZE
            || sha256.len() != 64
            || !sha256
                .bytes()
                .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err("invalid-update-offer".into());
        }
        if !newer(&build, &sink.build) || !not_older(&version, APP_VERSION) {
            return Ok(());
        }
        let mut state = self.state.lock().unwrap();
        if state.offer.as_ref().is_some_and(|o| o.build == build)
            && !matches!(state.phase, Phase::Failed(_))
        {
            return Ok(());
        }
        state.offer = Some(Offer {
            version,
            build,
            size,
            sha256,
        });
        state.phase = Phase::Offered;
        Ok(())
    }
    /// Agent: ask for the offered installer (a click, or automatic updates).
    pub fn request(&self, inner: &crate::session::SessionInner) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        let offer = state.offer.clone().ok_or("沒有可用的更新")?;
        if !matches!(state.phase, Phase::Offered | Phase::Failed(_)) {
            return Ok(());
        }
        inner
            .try_enqueue(ControlMsg::UpdateRequest {
                build: offer.build.clone(),
            })
            .map_err(|e| e.to_string())?;
        state.phase = Phase::Fetching {
            data: Vec::with_capacity(offer.size as usize),
            next: 0,
            count: count_for(offer.size),
        };
        Ok(())
    }
    /// Agent: one installer piece. A piece out of order, too large, or past the offered size
    /// ends the session; a complete installer is checked against the offer and saved.
    pub fn on_chunk(
        &self,
        inner: &crate::session::SessionInner,
        index: u32,
        count: u32,
        piece: Vec<u8>,
    ) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        let Some(offer) = state.offer.clone() else {
            return Err("unexpected-update-chunk".into());
        };
        let Phase::Fetching {
            data,
            next,
            count: expected,
        } = &mut state.phase
        else {
            return Err("unexpected-update-chunk".into());
        };
        if count != *expected
            || index != *next
            || piece.is_empty()
            || piece.len() > CHUNK_BYTES
            || (index + 1 < count && piece.len() != CHUNK_BYTES)
            || data.len() as u64 + piece.len() as u64 > offer.size
        {
            return Err("invalid-update-chunk".into());
        }
        data.extend_from_slice(&piece);
        *next += 1;
        if *next < count {
            return Ok(());
        }
        let data = std::mem::take(data);
        state.phase = if data.len() as u64 != offer.size || sha256_hex(&data) != offer.sha256 {
            Phase::Failed("收到的更新檔與 Mac 提供的不符，未安裝".into())
        } else {
            let dir = inner.limits.update_sink.as_ref().map(|s| s.dir.clone());
            match save(&dir.unwrap_or_default(), &offer.build, &data) {
                Ok(path) => Phase::Ready(path),
                Err(e) => Phase::Failed(format!("無法儲存更新檔：{e}")),
            }
        };
        Ok(())
    }

    /// For status_json: what the update is doing, or null.
    pub fn status_json(&self) -> serde_json::Value {
        let state = self.state.lock().unwrap();
        let Some(offer) = state.offer.as_ref() else {
            return serde_json::Value::Null;
        };
        let (phase, done, path, error) = match &state.phase {
            Phase::Idle => return serde_json::Value::Null,
            Phase::Offered => ("offered", 0, None, None),
            Phase::Fetching { data, .. } => ("fetching", data.len() as u64, None, None),
            Phase::Sending { next, .. } => (
                "sending",
                (*next as u64 * CHUNK_BYTES as u64).min(offer.size),
                None,
                None,
            ),
            Phase::Sent => ("sent", offer.size, None, None),
            Phase::Ready(path) => (
                "ready",
                offer.size,
                Some(path.to_string_lossy().into_owned()),
                None,
            ),
            Phase::Failed(e) => ("failed", 0, None, Some(e.clone())),
        };
        serde_json::json!({"phase":phase,"version":offer.version,"build":offer.build,"size":offer.size,"done":done,"path":path,"error":error})
    }
}

/// Writes the installer under `dir` through a temporary name, so a half-written file is
/// never taken for a finished one.
fn save(dir: &std::path::Path, build: &str, data: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name: String = build
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let path = dir.join(format!("ShareScreenSetup-{name}.exe"));
    let partial = dir.join(format!("ShareScreenSetup-{name}.partial"));
    std::fs::write(&partial, data)?;
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_order_by_commit_time_then_local_build_time() {
        assert!(newer("200-0123456789ab", "100-ba9876543210"));
        assert!(!newer("100-ba9876543210", "200-0123456789ab"));
        assert!(!newer("100-0123456789ab", "100-0123456789ab"));
        assert!(newer("100-0123456789ab-d5", "100-0123456789ab"));
        assert!(newer("100-0123456789ab-d6", "100-0123456789ab-d5"));
        // Unknown builds never update or get updated.
        assert!(!newer("", "100-0123456789ab"));
        assert!(!newer("200-0123456789ab", ""));
        assert!(!newer("200-xyz", "100-0123456789ab"));
        assert!(!newer("200-0123456789ab-5", "100-0123456789ab"));
    }

    #[test]
    fn an_update_never_goes_to_an_earlier_release() {
        assert!(not_older("0.14.10", "0.14.10-dev"));
        assert!(not_older("0.15.0-dev", "0.14.10"));
        assert!(!not_older("0.14.9", "0.14.10"));
        assert!(!not_older("garbage", "0.14.10"));
    }

    #[test]
    fn a_saved_installer_has_a_plain_name_and_no_partial_file() {
        let dir = std::env::temp_dir().join(format!("sharescreen-update-{}", std::process::id()));
        let path = save(&dir, "100-0123456789ab/../x", b"MZ").unwrap();
        assert_eq!(
            path.file_name().unwrap(),
            "ShareScreenSetup-100-0123456789abx.exe"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"MZ");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
