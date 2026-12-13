use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::Converter;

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
        let written = file.write_all(&output).and_then(|()| file.sync_data());
        drop(file);
        let published = written.and_then(|()| std::fs::rename(&tmp, &path));
        if published.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        published?;
        Ok(path)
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
}
