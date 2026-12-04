//! Test-only helpers shared across the server crate's `#[cfg(test)]` modules.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A fresh empty directory under the system temp dir, removed on drop. A failing assert
/// unwinds through the drop too, so the directory never outlives its test. Derefs to its
/// (canonical) path, so `dir.join(..)` and `&dir` as a `&Path` work.
#[derive(Debug)]
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("tali-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(std::fs::canonicalize(&path).unwrap())
    }

    /// A temp dir holding `files`, each `(relative path, contents)`.
    pub fn with_files(files: &[(&str, &str)]) -> TempDir {
        let dir = TempDir::new();
        for (rel, text) in files {
            dir.file(rel, text);
        }
        dir
    }

    /// Write `rel` (parent dirs included) and hand the dir back for chaining.
    pub fn file(&self, rel: &str, contents: impl AsRef<[u8]>) -> &Self {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
        self
    }
}

impl std::ops::Deref for TempDir {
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

impl AsRef<std::ffi::OsStr> for TempDir {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.0.as_os_str()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Parse a serialized websocket message back into JSON for assertions.
pub fn parse(s: String) -> Value {
    serde_json::from_str(&s).unwrap()
}

/// The interpreter a live-kernel test runs against: `TALIESIN_PYTHON`, or `None` to skip.
/// Under `TALIESIN_REQUIRE_KERNEL` a missing interpreter fails the test instead of
/// skipping it, so a gate that asked for the live-kernel tests cannot pass without them.
pub fn live_python() -> Option<std::path::PathBuf> {
    if let Some(py) = std::env::var_os("TALIESIN_PYTHON") {
        return Some(py.into());
    }
    assert!(
        std::env::var_os("TALIESIN_REQUIRE_KERNEL").is_none(),
        "TALIESIN_REQUIRE_KERNEL is set but TALIESIN_PYTHON is unset: this live-kernel test \
         would skip. Point TALIESIN_PYTHON at a python with ipykernel."
    );
    eprintln!("SKIPPED (no live kernel): set TALIESIN_PYTHON to run this test.");
    None
}
