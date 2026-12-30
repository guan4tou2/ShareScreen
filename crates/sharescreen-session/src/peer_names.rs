//! Computer names: this computer's, sent in Hello, and the paired computers' names as they last
//! reported them, kept beside the trust store so a device list can show "MacBook Pro" instead of
//! a fingerprint. Names are display text only; trust always follows the fingerprint.
use sharescreen_protocol::frames::display_name;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::RwLock,
};

/// File beside the trust directory.
pub const FILE: &str = "peer-names.json";
/// Most names kept; one per paired computer is far below this.
pub const LIMIT: usize = 64;

static LOCAL: RwLock<Option<String>> = RwLock::new(None);

/// Sets the name this computer sends in Hello. The app calls it once at start.
pub fn set_local(raw: &str) {
    *LOCAL.write().unwrap() = display_name(raw);
}
/// The name this computer sends, if the app set one.
pub fn local() -> Option<String> {
    LOCAL.read().unwrap().clone()
}

/// Paired computers' names by lower-case fingerprint.
pub struct PeerNames {
    path: PathBuf,
    names: BTreeMap<String, String>,
}

impl PeerNames {
    /// Reads `<identity_dir>/peer-names.json`; a missing or unreadable file is an empty list.
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let names = std::fs::read(&path)
            .ok()
            .filter(|bytes| bytes.len() <= 64 * 1024)
            .and_then(|bytes| serde_json::from_slice::<BTreeMap<String, String>>(&bytes).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(fp, name)| Some((fingerprint(&fp)?, display_name(&name)?)))
            .take(LIMIT)
            .collect();
        Self { path, names }
    }
    pub fn get(&self, fingerprint_hex: &str) -> Option<&str> {
        self.names
            .get(&fingerprint_hex.to_ascii_lowercase())
            .map(String::as_str)
    }
    /// Records a reported name. Returns whether the file changed.
    pub fn set(&mut self, fingerprint_hex: &str, raw: &str) -> std::io::Result<bool> {
        let (Some(fp), Some(name)) = (fingerprint(fingerprint_hex), display_name(raw)) else {
            return Ok(false);
        };
        if self.names.get(&fp) == Some(&name)
            || (!self.names.contains_key(&fp) && self.names.len() >= LIMIT)
        {
            return Ok(false);
        }
        self.names.insert(fp, name);
        self.save().map(|_| true)
    }
    /// Forgets a computer's name, as when it is no longer trusted.
    pub fn remove(&mut self, fingerprint_hex: &str) -> std::io::Result<()> {
        if self
            .names
            .remove(&fingerprint_hex.to_ascii_lowercase())
            .is_some()
        {
            self.save()?;
        }
        Ok(())
    }
    fn save(&self) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(&self.names).map_err(std::io::Error::other)?;
        crate::fsutil::write_atomic(&self.path, &bytes)
    }
}

fn fingerprint(raw: &str) -> Option<String> {
    (raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| raw.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ss-names-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_persist_by_fingerprint_and_are_filtered() {
        let dir = dir("persist");
        let fp = "AB".repeat(32);
        let mut names = PeerNames::open(&dir);
        assert!(names.set(&fp, "  MacBook\u{202E}  Pro\n ").unwrap());
        assert!(
            !names.set(&fp, "MacBook Pro").unwrap(),
            "same name, no write"
        );
        assert!(!names.set("not-a-fingerprint", "x").unwrap());
        assert!(!names.set(&fp.to_lowercase(), "\u{200B}\u{0007}").unwrap());
        let reopened = PeerNames::open(&dir);
        assert_eq!(reopened.get(&fp.to_lowercase()), Some("MacBook Pro"));
        let mut reopened = reopened;
        reopened.remove(&fp).unwrap();
        assert_eq!(PeerNames::open(&dir).get(&fp), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_tampered_file_keeps_only_valid_entries() {
        let dir = dir("tampered");
        let good = "cd".repeat(32);
        std::fs::write(
            dir.join(FILE),
            format!(
                r#"{{"{good}":"Studio\u202e","bad":"x","{}":""}}"#,
                "ef".repeat(32)
            ),
        )
        .unwrap();
        let names = PeerNames::open(&dir);
        assert_eq!(names.get(&good), Some("Studio"));
        assert_eq!(names.names.len(), 1);
        std::fs::write(dir.join(FILE), b"not json").unwrap();
        assert_eq!(PeerNames::open(&dir).names.len(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
