//! Test-only helpers shared across the core crate's `#[cfg(test)]` modules.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A fresh directory under the system temp dir, removed on drop, so a test that fails an
/// assert cleans up too. Derefs to its path. `tests/it/support.rs` has the same type for the
/// integration tests.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "tali-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    /// A temp dir holding `files` (path relative to the root, contents).
    pub fn with_files(files: &[(&str, &str)]) -> Self {
        let d = Self::new();
        for (rel, body) in files {
            d.file(rel, body);
        }
        d
    }

    /// Write a file (creating parent dirs) relative to the root.
    pub fn file(&self, rel: &str, body: impl AsRef<[u8]>) -> &Self {
        let f = self.0.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, body).unwrap();
        self
    }
}

impl Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
