//! Helpers shared by the server's integration tests, which drive the built binary and so
//! cannot reach the crate's own `testutil`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The built `taliesin` binary, ready for arguments.
pub fn taliesin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_taliesin"))
}

/// Run `taliesin <args>` to completion: (success, stdout, stderr).
pub fn run(args: &[&str]) -> (bool, String, String) {
    let out = taliesin().args(args).output().expect("run taliesin");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// `build <src> <dest>` against the live interpreter `py` with the freeze cache off, so
/// every cell runs; fails the test on a failed build and returns the page's bytes.
pub fn build_executed(src: &Path, dest: &Path, py: &Path) -> Vec<u8> {
    let out = taliesin()
        .arg("build")
        .arg(src)
        .arg(dest)
        .env("TALIESIN_PYTHON", py)
        .env("TALIESIN_NO_CACHE", "1")
        .output()
        .expect("run build");
    assert!(
        out.status.success(),
        "build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    std::fs::read(dest).expect("read built html")
}

/// The interpreter a live-kernel test runs against: `TALIESIN_PYTHON`, or `None` to skip.
/// Under `TALIESIN_REQUIRE_KERNEL` a missing interpreter fails the test instead of
/// skipping it, so a gate that asked for the live-kernel tests cannot pass without them.
pub fn live_python() -> Option<PathBuf> {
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

/// Every `<name>` element in a finished page, read through the tag walker rather than a
/// substring scan: page text and the inlined CSS and scripts can all spell markup.
pub fn elements<'a>(
    html: &'a str,
    name: &'a str,
) -> impl Iterator<Item = taliesin_core::render::Tag<'a>> + 'a {
    taliesin_core::render::tags(html).filter(move |t| t.name.eq_ignore_ascii_case(name))
}

/// The decoded value of `tag`'s attribute `name`: `Some("")` for a valueless one (`defer`).
pub fn attr(tag: &taliesin_core::render::Tag<'_>, name: &str) -> Option<String> {
    taliesin_core::render::attrs(tag)
        .find(|a| a.name.eq_ignore_ascii_case(name))
        .map(|a| a.value.into_owned())
}

/// Whether the page has a `<name>` element carrying every `(attribute, value)` pair.
pub fn has_element(html: &str, name: &str, want: &[(&str, &str)]) -> bool {
    elements(html, name).any(|t| want.iter().all(|(k, v)| attr(&t, k).as_deref() == Some(*v)))
}
