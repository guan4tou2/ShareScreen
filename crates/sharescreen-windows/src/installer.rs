//! Transactional per-user payload install; only recorded product files are removed.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Component, Path},
};
#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    files: Vec<String>,
}
pub fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['\\', ':'])
        && Path::new(name)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}
const MARKER: &str = ".sharescreen-install.json";
/// Written in the data directory by a ShareScreen the installer closed while it was sharing.
pub const RESUME_MARKER: &str = "resume-after-update";

/// What the installer opens after an update.
#[derive(Debug, PartialEq, Eq)]
pub enum Relaunch {
    /// ShareScreen was not running: the person opens it.
    Nothing,
    /// It was open but not sharing: show its window again.
    Window,
    /// It was sharing: start in the notification area and share again, as at login.
    Sharing,
}
pub fn relaunch(was_running: bool, was_sharing: bool) -> Relaunch {
    match (was_running, was_sharing) {
        (_, true) => Relaunch::Sharing,
        (true, false) => Relaunch::Window,
        (false, false) => Relaunch::Nothing,
    }
}
fn read_manifest(root: &Path) -> Result<Manifest, String> {
    let manifest: Manifest = serde_json::from_slice(
        &fs::read(root.join(MARKER))
            .map_err(|_| "existing directory is not a ShareScreen installation")?,
    )
    .map_err(|_| "installation manifest invalid")?;
    if manifest.version != 1 || manifest.files.iter().any(|s| !safe_name(s)) {
        return Err("installation manifest invalid".into());
    }
    Ok(manifest)
}
fn no_links(path: &Path) -> Result<(), String> {
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() {
            return Err("installation path must not be a symbolic link".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err("installation path must not be redirected".into());
            }
        }
    }
    Ok(())
}
fn copy_tree(source: &Path, target: &Path) -> Result<(), String> {
    no_links(source)?;
    fs::create_dir_all(target).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        no_links(&entry.path())?;
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), target.join(entry.file_name())).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
pub fn install(
    root: &Path,
    payload: &[(&str, &[u8])],
    uninstaller: &[u8],
    register: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if payload.is_empty()
        || !payload.iter().any(|(s, _)| *s == "ShareScreenAgent.exe")
        || payload.iter().any(|(s, _)| !safe_name(s))
    {
        return Err("installer payload invalid".into());
    }
    no_links(root)?;
    let parent = root.parent().ok_or("installation parent missing")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    if root.exists() {
        read_manifest(root)?;
    }
    let stage = parent.join(format!("ShareScreen-stage-{}", std::process::id()));
    let backup = parent.join(format!("ShareScreen-backup-{}", std::process::id()));
    if stage.exists() || backup.exists() {
        return Err("previous staging directory exists; inspect it before retrying".into());
    }
    fs::create_dir(&stage).map_err(|e| e.to_string())?;
    let prepare = (|| {
        if root.exists() {
            copy_tree(root, &stage)?;
        }
        for (name, bytes) in payload {
            let file = stage.join(name);
            if let Some(dir) = file.parent() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            fs::write(file, bytes).map_err(|e| e.to_string())?;
        }
        fs::write(stage.join("Uninstall.exe"), uninstaller).map_err(|e| e.to_string())?;
        let mut files = payload
            .iter()
            .map(|(s, _)| s.to_string())
            .collect::<Vec<_>>();
        if root.exists() {
            files.extend(read_manifest(root)?.files);
        }
        files.push("Uninstall.exe".into());
        files.sort();
        files.dedup();
        fs::write(
            stage.join(MARKER),
            serde_json::to_vec(&Manifest { version: 1, files }).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        Ok::<_, String>(())
    })();
    if let Err(error) = prepare {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }
    let existed = root.exists();
    if existed {
        if let Err(error) = fs::rename(root, &backup) {
            let _ = fs::remove_dir_all(&stage);
            return Err(format!("close ShareScreen before updating: {error}"));
        }
    }
    if let Err(error) = fs::rename(&stage, root) {
        if existed {
            let _ = fs::rename(&backup, root);
        }
        let _ = fs::remove_dir_all(&stage);
        return Err(error.to_string());
    }
    if let Err(error) = register() {
        let _ = fs::rename(root, &stage);
        if existed {
            fs::rename(&backup, root).map_err(|e| {
                format!("registration failed and rollback failed: {e}; backup preserved")
            })?;
        }
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }
    if existed {
        let _ = fs::remove_dir_all(&backup);
    }
    Ok(())
}
pub fn remove_owned(root: &Path) -> Result<(), String> {
    no_links(root)?;
    let manifest = read_manifest(root)?;
    for name in &manifest.files {
        let file = root.join(name);
        let mut current = root.to_path_buf();
        for part in Path::new(name).components() {
            current.push(part);
            no_links(&current)?;
        }
        if file.exists() {
            fs::remove_file(&file).map_err(|e| e.to_string())?;
        }
    }
    fs::remove_file(root.join(MARKER)).map_err(|e| e.to_string())?;
    fn clean(path: &Path) {
        if let Ok(entries) = fs::read_dir(path) {
            for e in entries.flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()) {
                    clean(&e.path());
                }
            }
        }
        let _ = fs::remove_dir(path);
    }
    clean(root);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_update_reopens_what_was_running() {
        assert_eq!(relaunch(false, false), Relaunch::Nothing);
        assert_eq!(relaunch(true, false), Relaunch::Window);
        assert_eq!(relaunch(true, true), Relaunch::Sharing);
        // A marker left by an app that exited for an update earlier still resumes sharing.
        assert_eq!(relaunch(false, true), Relaunch::Sharing);
    }
    fn temp() -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        std::env::temp_dir()
            .join(format!(
                "sharescreen-installer-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ))
            .join("ShareScreen")
    }
    #[test]
    fn failed_registration_restores_old_install_and_uninstall_keeps_user_data() {
        let root = temp();
        install(
            &root,
            &[("ShareScreenAgent.exe", b"old"), ("guide.md", b"guide")],
            b"uninstall",
            || Ok(()),
        )
        .unwrap();
        fs::write(root.join("my-notes.txt"), b"private").unwrap();
        assert!(install(
            &root,
            &[("ShareScreenAgent.exe", b"new")],
            b"new-uninstall",
            || Err("registry denied".into())
        )
        .is_err());
        assert_eq!(fs::read(root.join("ShareScreenAgent.exe")).unwrap(), b"old");
        assert_eq!(fs::read(root.join("my-notes.txt")).unwrap(), b"private");
        remove_owned(&root).unwrap();
        assert!(!root.join("ShareScreenAgent.exe").exists());
        assert!(root.join("my-notes.txt").exists());
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }
    #[test]
    fn successful_upgrade_retains_ownership_of_old_payload() {
        let root = temp();
        install(
            &root,
            &[("ShareScreenAgent.exe", b"old"), ("old-guide.md", b"guide")],
            b"uninstall",
            || Ok(()),
        )
        .unwrap();
        fs::write(root.join("personal.txt"), b"keep").unwrap();
        install(
            &root,
            &[("ShareScreenAgent.exe", b"new")],
            b"uninstall",
            || Ok(()),
        )
        .unwrap();
        assert_eq!(fs::read(root.join("ShareScreenAgent.exe")).unwrap(), b"new");
        remove_owned(&root).unwrap();
        assert!(!root.join("old-guide.md").exists());
        assert_eq!(fs::read(root.join("personal.txt")).unwrap(), b"keep");
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }
    #[test]
    fn traversal_and_unowned_directories_are_rejected() {
        for s in ["../secret", "/tmp/x", "C:/x", "a\\b", "a:stream", ""] {
            assert!(!safe_name(s), "{s}");
        }
        assert!(safe_name("licenses/library/LICENSE"));
        let root = temp();
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("file"), b"owned by user").unwrap();
        assert!(install(
            &root,
            &[("ShareScreenAgent.exe", b"exe")],
            b"uninstall",
            || Ok(())
        )
        .is_err());
        assert!(root.join("file").exists());
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }
}
