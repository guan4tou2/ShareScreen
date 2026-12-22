//! User-initiated checks for the private repository. Authentication stays in gh.
use serde_json::Value;
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const REPO: &str = "guan4tou2/ShareScreen";
const FALLBACK: &str =
    "無法查詢私人版本。請確認網路及 GitHub CLI 登入，或用瀏覽器登入 GitHub 查看版本。";

fn version(tag: &str) -> Option<([u32; 3], bool)> {
    let raw = tag.strip_prefix('v')?;
    let number = raw.strip_suffix("-dev").unwrap_or(raw);
    let mut parts = number.split('.');
    let mut result = [0; 3];
    for part in &mut result {
        let field = parts.next()?;
        *part = field.parse().ok()?;
        if part.to_string() != field {
            return None;
        }
    }
    parts.next().is_none().then_some((result, raw == number))
}

/// Before 0.14.7, requesting the keyboard invitation required display access.
pub fn independent_desk_request(peer: &str) -> bool {
    version(&format!("v{peer}")).is_some_and(|(numbers, _)| numbers >= [0, 14, 7])
}
fn latest(rows: &[Value], stable: bool) -> Option<String> {
    let current = (version(concat!("v", env!("CARGO_PKG_VERSION")))?.0, stable);
    let newest = rows
        .iter()
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let v = version(tag)?;
            if r["draft"] != false || r["prerelease"] != !v.1 || (stable && !v.1) {
                return None;
            }
            let assets = r["assets"].as_array()?;
            for name in ["ShareScreen-Mac.dmg", "ShareScreenSetup-Windows-x64.exe"] {
                if !assets
                    .iter()
                    .any(|a| a["name"] == name && a["state"] == "uploaded")
                {
                    return None;
                }
            }
            Some((v, tag))
        })
        .max()?;
    Some(if newest.0 > current {
        newest.1.to_owned()
    } else {
        String::new()
    })
}

fn query() -> Option<String> {
    #[cfg(windows)]
    let paths = [r"C:\Program Files\GitHub CLI\gh.exe"];
    #[cfg(not(windows))]
    let paths = ["/opt/homebrew/bin/gh", "/usr/local/bin/gh", "/usr/bin/gh"];
    let mut cmd = Command::new(paths.iter().find(|p| std::path::Path::new(p).is_file())?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    // Limit the pipe to one short tag per release plus asset flags.
    let mut child=cmd.args(["api","--hostname","github.com",&format!("repos/{REPO}/releases?per_page=100"),
        "--jq", "[.[]|select(.tag_name|length<48)|{tag_name,draft,prerelease,assets:[.assets[]|select(.name==\"ShareScreen-Mac.dmg\" or .name==\"ShareScreenSetup-Windows-x64.exe\")|{name,state}]}]"])
        .env("GH_PROMPT_DISABLED","1").env("GH_NO_UPDATE_NOTIFIER","1")
        .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        pipe.by_ref().take(65536).read_to_end(&mut bytes).ok()?;
        serde_json::from_slice::<Vec<Value>>(&bytes).ok()
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if start.elapsed() < Duration::from_secs(12) => {
                std::thread::sleep(Duration::from_millis(75))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    latest(
        &reader.join().ok()??,
        option_env!("SHARESCREEN_STABLE") == Some("1"),
    )
}

pub fn check() -> String {
    match query() {
        Some(tag) if tag.is_empty() => "已是目前頻道的最新版本。".into(),
        Some(tag) => format!("有新版本 {tag}。請先停止共享，再下載並安裝更新。"),
        None => FALLBACK.into(),
    }
}

/// Call off the UI thread. Free with ss_session_string_free.
#[no_mangle]
pub extern "C" fn ss_check_updates() -> *mut std::ffi::c_char {
    crate::ffi::guard(std::ptr::null_mut, || {
        std::ffi::CString::new(check()).map_or(std::ptr::null_mut(), std::ffi::CString::into_raw)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn row(tag: &str) -> Value {
        json!({"tag_name":tag,"prerelease":tag.ends_with("-dev"),"draft":false,"assets":[
            {"name":"ShareScreen-Mac.dmg","state":"uploaded"},{"name":"ShareScreenSetup-Windows-x64.exe","state":"uploaded"}]})
    }
    #[test]
    fn desk_request_requires_compatible_version() {
        for version in ["0.14.7", "0.14.7-dev", "0.15.0", "1.0.0"] {
            assert!(independent_desk_request(version))
        }
        for version in ["", "0.14.6", "0.14.6-dev", "0.14.7-beta"] {
            assert!(!independent_desk_request(version))
        }
    }
    #[test]
    fn channels_and_numeric_order() {
        let rows = [
            row("v100.9.1"),
            row("v100.10.1-dev"),
            row("v100.8.1"),
            row("v100.11.1/evil"),
        ];
        assert_eq!(latest(&rows, false).as_deref(), Some("v100.10.1-dev"));
        assert_eq!(latest(&rows, true).as_deref(), Some("v100.9.1"));
        assert_eq!(latest(&[row("v0.1.0")], true).as_deref(), Some(""));
    }
    #[test]
    fn ignore_drafts_and_incomplete_uploads() {
        let mut draft = row("v99.0.0");
        draft["draft"] = json!(true);
        let mut pending = row("v98.0.0");
        pending["assets"][0]["state"] = json!("starter");
        assert_eq!(latest(&[draft, pending], false), None);
    }
}
