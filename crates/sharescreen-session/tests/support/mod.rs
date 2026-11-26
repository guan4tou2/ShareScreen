//! Test-only in-memory secrets: transport tests never change Keychain or inject OS input.
use sharescreen_session::store::{SecretStore, StoreError, StoreResult};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
pub struct MemoryStore;
fn secrets() -> &'static Mutex<HashMap<PathBuf, Vec<u8>>> {
    static SECRETS: OnceLock<Mutex<HashMap<PathBuf, Vec<u8>>>> = OnceLock::new();
    SECRETS.get_or_init(Default::default)
}
impl SecretStore for MemoryStore {
    fn store(&self, dir: &Path, secret: &[u8]) -> StoreResult<()> {
        secrets()
            .lock()
            .unwrap()
            .insert(dir.to_owned(), secret.to_vec());
        Ok(())
    }
    fn load(&self, dir: &Path) -> StoreResult<Vec<u8>> {
        secrets()
            .lock()
            .unwrap()
            .get(dir)
            .cloned()
            .ok_or(StoreError::NotFound)
    }
    fn delete(&self, dir: &Path) -> StoreResult<()> {
        secrets().lock().unwrap().remove(dir);
        Ok(())
    }
    fn name(&self) -> &'static str {
        "test-memory"
    }
}
