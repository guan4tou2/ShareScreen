//! One identity's successfully authorized secret, retained only in this process.
//! Serializes loads so pairing/discovery/connect share one Keychain request.
//! Certificate and key validation still run in Identity::load on every call.
use super::{SecretStore, StoreError, StoreResult};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use zeroize::Zeroizing;

type Entry = (PathBuf, Zeroizing<Vec<u8>>);

pub(super) struct CachedStore<S> {
    inner: S,
    access: Mutex<()>,
    entry: Mutex<Option<Entry>>,
    generation: AtomicU64,
}

impl<S> CachedStore<S> {
    pub(super) const fn new(inner: S) -> Self {
        Self {
            inner,
            access: Mutex::new(()),
            entry: Mutex::new(None),
            generation: AtomicU64::new(0),
        }
    }

    pub(super) fn clear(&self) {
        // Never wait for an outstanding Keychain dialog on the controller thread.
        // Its eventual result cannot refill the cache after this generation ends.
        self.generation.fetch_add(1, Ordering::SeqCst);
        *self.entry.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl<S: SecretStore> SecretStore for CachedStore<S> {
    fn load(&self, dir: &Path) -> StoreResult<Vec<u8>> {
        let path = std::fs::canonicalize(dir)
            .map_err(|e| StoreError::Io(format!("canonicalize identity dir: {e}")))?;
        let generation = self.generation.load(Ordering::SeqCst);
        let _access = self
            .access
            .lock()
            .map_err(|_| StoreError::Platform("secret cache unavailable".into()))?;
        let mut entry = self
            .entry
            .lock()
            .map_err(|_| StoreError::Platform("secret cache unavailable".into()))?;
        if generation != self.generation.load(Ordering::SeqCst) {
            return Err(StoreError::Platform("secret access cancelled".into()));
        }
        if let Some((cached_path, secret)) = entry.as_ref() {
            if cached_path == &path {
                return Ok(secret.to_vec());
            }
        }
        // Retain at most one identity; failed/denied access is never cached.
        *entry = None;
        drop(entry);
        let secret = Zeroizing::new(self.inner.load(&path)?);
        let mut entry = self
            .entry
            .lock()
            .map_err(|_| StoreError::Platform("secret cache unavailable".into()))?;
        if generation != self.generation.load(Ordering::SeqCst) {
            return Err(StoreError::Platform("secret access cancelled".into()));
        }
        let result = secret.to_vec();
        *entry = Some((path, secret));
        Ok(result)
    }

    fn store(&self, dir: &Path, secret: &[u8]) -> StoreResult<()> {
        let path = std::fs::canonicalize(dir)
            .map_err(|e| StoreError::Io(format!("canonicalize identity dir: {e}")))?;
        let generation = self.generation.load(Ordering::SeqCst);
        let _access = self
            .access
            .lock()
            .map_err(|_| StoreError::Platform("secret cache unavailable".into()))?;
        let mut entry = self
            .entry
            .lock()
            .map_err(|_| StoreError::Platform("secret cache unavailable".into()))?;
        *entry = None;
        drop(entry);
        self.inner.store(&path, secret)?;
        let mut entry = self
            .entry
            .lock()
            .map_err(|_| StoreError::Platform("secret cache unavailable".into()))?;
        if generation == self.generation.load(Ordering::SeqCst) {
            *entry = Some((path, Zeroizing::new(secret.to_vec())));
        }
        Ok(())
    }

    fn delete(&self, dir: &Path) -> StoreResult<()> {
        let _access = self
            .access
            .lock()
            .map_err(|_| StoreError::Platform("secret cache unavailable".into()))?;
        let mut entry = self
            .entry
            .lock()
            .map_err(|_| StoreError::Platform("secret cache unavailable".into()))?;
        *entry = None;
        drop(entry);
        self.inner.delete(dir)
    }

    fn name(&self) -> &'static str {
        self.inner.name()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[derive(Default)]
    struct FakeStore {
        values: Mutex<HashMap<PathBuf, Vec<u8>>>,
        loads: AtomicUsize,
        fail_load: AtomicBool,
        fail_store: AtomicBool,
    }
    impl SecretStore for FakeStore {
        fn store(&self, dir: &Path, secret: &[u8]) -> StoreResult<()> {
            if self.fail_store.load(Ordering::SeqCst) {
                return Err(StoreError::Platform("denied".into()));
            }
            self.values
                .lock()
                .unwrap()
                .insert(dir.into(), secret.to_vec());
            Ok(())
        }
        fn load(&self, dir: &Path) -> StoreResult<Vec<u8>> {
            self.loads.fetch_add(1, Ordering::SeqCst);
            if self.fail_load.load(Ordering::SeqCst) {
                return Err(StoreError::Platform("denied".into()));
            }
            self.values
                .lock()
                .unwrap()
                .get(dir)
                .cloned()
                .ok_or(StoreError::NotFound)
        }
        fn delete(&self, dir: &Path) -> StoreResult<()> {
            self.values.lock().unwrap().remove(dir);
            Ok(())
        }
        fn name(&self) -> &'static str {
            "test-memory"
        }
    }
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "sharescreen-secret-cache-{}-{stamp}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(std::fs::canonicalize(path).unwrap())
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn lock_clear_does_not_wait_for_dialog_or_cache_its_late_result() {
        struct BlockingStore {
            entered: std::sync::mpsc::Sender<()>,
            release: Mutex<std::sync::mpsc::Receiver<()>>,
            calls: AtomicUsize,
        }
        impl SecretStore for BlockingStore {
            fn load(&self, _: &Path) -> StoreResult<Vec<u8>> {
                if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    self.entered.send(()).unwrap();
                    self.release.lock().unwrap().recv().unwrap();
                }
                Ok(b"test-key".to_vec())
            }
            fn store(&self, _: &Path, _: &[u8]) -> StoreResult<()> {
                unreachable!()
            }
            fn delete(&self, _: &Path) -> StoreResult<()> {
                unreachable!()
            }
            fn name(&self) -> &'static str {
                "test-dialog"
            }
        }
        let dir = Fixture::new();
        let (entered, waiting) = std::sync::mpsc::channel();
        let (release, proceed) = std::sync::mpsc::channel();
        let store = CachedStore::new(BlockingStore {
            entered,
            release: Mutex::new(proceed),
            calls: AtomicUsize::new(0),
        });
        std::thread::scope(|scope| {
            let pending = scope.spawn(|| store.load(&dir.0));
            waiting
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap();
            store.clear(); // Returns before the fake Keychain dialog completes.
            release.send(()).unwrap();
            assert!(pending.join().unwrap().is_err());
        });
        assert_eq!(store.load(&dir.0).unwrap(), b"test-key");
        assert_eq!(store.inner.calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn simultaneous_loads_prompt_once_and_lock_clear_requires_new_authorization() {
        let dir = Fixture::new();
        let store = CachedStore::new(FakeStore::default());
        store.inner.store(&dir.0, b"test-key").unwrap();
        let barrier = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let barrier = &barrier;
                let store = &store;
                let path = &dir.0;
                scope.spawn(move || {
                    barrier.wait();
                    assert_eq!(store.load(path).unwrap(), b"test-key");
                });
            }
        });
        assert_eq!(store.inner.loads.load(Ordering::SeqCst), 1);
        assert_eq!(store.load(&dir.0.join(".")).unwrap(), b"test-key");
        assert_eq!(store.inner.loads.load(Ordering::SeqCst), 1);
        store.clear();
        store.load(&dir.0).unwrap();
        assert_eq!(store.inner.loads.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn denied_access_and_failed_changes_do_not_keep_stale_secrets() {
        let dir = Fixture::new();
        let other = Fixture::new();
        let store = CachedStore::new(FakeStore::default());
        store.inner.store(&dir.0, b"old").unwrap();
        store.inner.store(&other.0, b"other").unwrap();
        store.inner.fail_load.store(true, Ordering::SeqCst);
        assert!(store.load(&dir.0).is_err());
        store.inner.fail_load.store(false, Ordering::SeqCst);
        assert_eq!(store.load(&dir.0).unwrap(), b"old");
        assert_eq!(store.inner.loads.load(Ordering::SeqCst), 2);
        assert_eq!(store.load(&other.0).unwrap(), b"other");
        assert_eq!(store.load(&dir.0).unwrap(), b"old");
        assert_eq!(store.inner.loads.load(Ordering::SeqCst), 4);
        store.store(&dir.0, b"new").unwrap();
        assert_eq!(store.load(&dir.0).unwrap(), b"new");
        assert_eq!(store.inner.loads.load(Ordering::SeqCst), 4);
        store.inner.fail_store.store(true, Ordering::SeqCst);
        assert!(store.store(&dir.0, b"failed").is_err());
        assert_eq!(store.load(&dir.0).unwrap(), b"new");
        assert_eq!(store.inner.loads.load(Ordering::SeqCst), 5);
        store.delete(&dir.0).unwrap();
        assert!(store.load(&dir.0).is_err());
    }

    #[test]
    fn identity_validation_still_rejects_tampered_certificate_with_warm_cache() {
        let dir = Fixture::new();
        let other = Fixture::new();
        let store = CachedStore::new(FakeStore::default());
        let identity = crate::identity::Identity::create(&dir.0, &store).unwrap();
        for _ in 0..3 {
            assert_eq!(
                crate::identity::Identity::load(&dir.0, &store)
                    .unwrap()
                    .fingerprint_hex,
                identity.fingerprint_hex
            );
        }
        assert_eq!(store.inner.loads.load(Ordering::SeqCst), 0);
        let peer_store = FakeStore::default();
        let peer = crate::identity::Identity::create(&other.0, &peer_store).unwrap();
        std::fs::write(crate::identity::cert_path(&dir.0), peer.public_pem()).unwrap();
        assert!(crate::identity::Identity::load(&dir.0, &store).is_err());
        // Cache never replaces verification with a cached Identity result.
        assert_eq!(store.inner.loads.load(Ordering::SeqCst), 0);
    }
}
