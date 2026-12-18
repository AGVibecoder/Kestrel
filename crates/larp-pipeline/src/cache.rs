use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex};

use anyhow::{Context, Result};

use crate::Converter;

/// Result broadcast from the single thread translating a missing cache key
/// to any concurrent waiters on the same `(cache_root, CacheKey)`.
#[derive(Clone)]
enum InFlightOutcome {
    Ok(PathBuf),
    Io(std::io::ErrorKind, String),
    Other(String),
}

impl InFlightOutcome {
    fn from_error(err: &anyhow::Error) -> Self {
        if let Some(io) = err.downcast_ref::<std::io::Error>() {
            InFlightOutcome::Io(io.kind(), format!("{err:#}"))
        } else {
            InFlightOutcome::Other(format!("{err:#}"))
        }
    }

    fn into_result(self) -> Result<PathBuf> {
        match self {
            InFlightOutcome::Ok(path) => Ok(path),
            InFlightOutcome::Io(kind, msg) => Err(anyhow::Error::new(std::io::Error::new(kind, msg))),
            InFlightOutcome::Other(msg) => Err(anyhow::anyhow!("{msg}")),
        }
    }
}

struct InFlight {
    outcome: Mutex<Option<InFlightOutcome>>,
    done: Condvar,
}

impl InFlight {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            outcome: Mutex::new(None),
            done: Condvar::new(),
        })
    }

    fn wait(&self) -> InFlightOutcome {
        let mut guard = self.outcome.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(outcome) = guard.as_ref() {
                return outcome.clone();
            }
            guard = self.done.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn finish(&self, outcome: InFlightOutcome) {
        let mut guard = self.outcome.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(outcome);
        self.done.notify_all();
    }
}

static IN_FLIGHT: LazyLock<Mutex<HashMap<(PathBuf, CacheKey), Arc<InFlight>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Ensures an in-flight entry is always removed and waiters woken even on panic.
struct InFlightGuard {
    slot: (PathBuf, CacheKey),
    entry: Arc<InFlight>,
    finished: bool,
}

impl InFlightGuard {
    fn finish(mut self, outcome: InFlightOutcome) {
        self.finished = true;
        {
            let mut map = IN_FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
            map.remove(&self.slot);
        }
        self.entry.finish(outcome);
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if !self.finished {
            {
                let mut map = IN_FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
                map.remove(&self.slot);
            }
            self.entry.finish(InFlightOutcome::Other("concurrent cache conversion aborted".into()));
        }
    }
}

/// Identifies one conversion result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CacheKey(blake3::Hash);

impl CacheKey {
    pub fn new(converter: &dyn Converter, input: &[u8]) -> Self {
        let mut h = blake3::Hasher::new();
        h.update(converter.id().as_bytes());
        h.update(&[0]);
        h.update(&converter.version().to_le_bytes());
        h.update(input);
        CacheKey(h.finalize())
    }

    pub fn to_hex(&self) -> String {
        self.0.to_hex().to_string()
    }
}

/// Content-addressed store under the user's cache directory.
#[derive(Debug, Clone)]
pub struct Cache {
    root: PathBuf,
}

impl Cache {
    /// Opens (creating) a cache at `root`. Refuses locations inside the repo.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        larp_core::ensure_outside_repo(&root)?;
        std::fs::create_dir_all(&root).with_context(|| format!("creating {}", root.display()))?;
        Ok(Cache { root })
    }

    pub fn path_for(&self, key: &CacheKey) -> PathBuf {
        let hex = key.to_hex();
        self.root.join(&hex[..2]).join(&hex[2..])
    }

    /// Returns the cached output for `input`, converting it first if needed.
    /// Concurrent misses on the same `(cache_root, CacheKey)` wait for the
    /// first thread's translation instead of duplicating work or racing on the
    /// same cache entry.
    pub fn get_or_convert(&self, converter: &dyn Converter, input: &[u8]) -> Result<PathBuf> {
        let looking = larp_tracy::zone!("cache: look up");
        let key = CacheKey::new(converter, input);
        let path = self.path_for(&key);
        let found = path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0);
        drop(looking);
        if found {
            tracing::trace!(converter = converter.id(), key = %key.to_hex(), "cache: hit");
            return Ok(path);
        }
        let slot = (self.root.clone(), key);
        let guard = {
            let mut in_flight = IN_FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(waiter) = in_flight.get(&slot).cloned() {
                drop(in_flight);
                let _zone = larp_tracy::zone!("cache: wait in-flight");
                return waiter.wait().into_result();
            }
            // Re-check disk under the lock in case a previous leader finished just before us.
            if path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                tracing::trace!(converter = converter.id(), key = %key.to_hex(), "cache: hit after wait");
                return Ok(path);
            }
            let entry = InFlight::new();
            in_flight.insert(slot.clone(), Arc::clone(&entry));
            InFlightGuard {
                slot,
                entry,
                finished: false,
            }
        };
        let result = self.convert_and_publish(converter, input, &path);
        match &result {
            Ok(published_path) => guard.finish(InFlightOutcome::Ok(published_path.clone())),
            Err(err) => guard.finish(InFlightOutcome::from_error(err)),
        }
        result
    }

    fn convert_and_publish(&self, converter: &dyn Converter, input: &[u8], path: &Path) -> Result<PathBuf> {
        let output = converter
            .convert(input)
            .with_context(|| format!("converter {} v{}", converter.id(), converter.version()))?;
        anyhow::ensure!(!output.is_empty(), "converter {} produced an empty entry", converter.id());
        let _zone = larp_tracy::zone!("cache: write");
        let dir = path.parent().expect("hashed path has a parent");
        std::fs::create_dir_all(dir)?;
        // Write-then-rename so readers never see partial output.
        let tmp = tempfile_in(dir);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let written = file.write_all(&output);
        drop(file);
        let published = written.and_then(|()| std::fs::rename(&tmp, path));
        if let Err(err) = published {
            let _ = std::fs::remove_file(&tmp);
            // Another process (or a concurrent reader on Windows) may have
            // already published the identical content-addressed entry.
            if path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                return Ok(path.to_path_buf());
            }
            return Err(err.into());
        }
        Ok(path.to_path_buf())
    }
}

fn tempfile_in(dir: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".tmp-{}-{n}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CopyInput(AtomicUsize);
    impl Converter for CopyInput {
        fn id(&self) -> &'static str { "cache-test" }
        fn version(&self) -> u32 { 1 }
        fn convert(&self, input: &[u8]) -> Result<Vec<u8>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(input.to_vec())
        }
    }

    struct SlowConverter {
        calls: AtomicUsize,
        fail: bool,
    }
    impl Converter for SlowConverter {
        fn id(&self) -> &'static str { "slow-dedup-test" }
        fn version(&self) -> u32 { 1 }
        fn convert(&self, input: &[u8]) -> Result<Vec<u8>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(40));
            if self.fail {
                anyhow::bail!("simulated translation failure");
            }
            Ok(input.to_vec())
        }
    }

    #[test]
    fn empty_entries_are_rebuilt_and_empty_outputs_never_published() -> Result<()> {
        let root = tempfile_in(&std::env::temp_dir());
        std::fs::create_dir(&root)?;
        let cache = Cache { root: root.clone() };
        let c = CopyInput(AtomicUsize::new(0));
        let path = cache.path_for(&CacheKey::new(&c, b"shader"));
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(&path, [])?;
        assert_eq!(cache.get_or_convert(&c, b"shader")?, path);
        assert_eq!(std::fs::read(cache.get_or_convert(&c, b"shader")?)?, b"shader");
        assert_eq!(c.0.load(Ordering::Relaxed), 1);
        assert!(cache.get_or_convert(&c, b"").is_err());
        assert!(!cache.path_for(&CacheKey::new(&c, b"")).exists());
        std::fs::remove_file(&path)?;
        std::fs::remove_dir(path.parent().unwrap())?;
        std::fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn concurrent_misses_translate_once_and_propagate_failure() -> Result<()> {
        let root = tempfile_in(&std::env::temp_dir());
        std::fs::create_dir(&root)?;
        let cache = Cache { root: root.clone() };

        // 1. Success path: 8 concurrent workers miss on the same key -> 1 conversion.
        let ok_conv = SlowConverter { calls: AtomicUsize::new(0), fail: false };
        let barrier = Barrier::new(8);
        let paths: Vec<PathBuf> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        barrier.wait();
                        cache.get_or_convert(&ok_conv, b"shared-shader").unwrap()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(ok_conv.calls.load(Ordering::Relaxed), 1);
        assert!(paths.iter().all(|p| p == &paths[0]));
        assert_eq!(std::fs::read(&paths[0])?, b"shared-shader");

        // 2. Failure path: 8 concurrent workers miss on a failing key -> 1 conversion, all get Err.
        let fail_conv = SlowConverter { calls: AtomicUsize::new(0), fail: true };
        let barrier = Barrier::new(8);
        let errors: usize = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        barrier.wait();
                        cache.get_or_convert(&fail_conv, b"bad-shader").is_err()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).filter(|&is_err| is_err).count()
        });
        assert_eq!(fail_conv.calls.load(Ordering::Relaxed), 1);
        assert_eq!(errors, 8);

        let _ = std::fs::remove_dir_all(&root);
        Ok(())
    }
}
