//! The tests that move the process working directory. What they pin is how a RELATIVE
//! address resolves, so the move is the point; but the working directory is one value for
//! the whole process. They live in their own test binary, so no other test reads a relative
//! path while it moves, and they share one lock, so they do not move it under each other.

#[path = "it/support.rs"]
mod support;
use support::TempDir;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Run `f` with the working directory at `dir`, and restore the previous one afterwards,
/// also when `f` panics.
fn in_dir<T>(dir: &Path, f: impl FnOnce() -> T) -> T {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = std::env::set_current_dir(&self.0);
        }
    }
    let _lock = LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    // Declared after the lock, so it is dropped first: the cwd is back before the next
    // test can take the lock.
    let _restore = Restore(std::env::current_dir().expect("cwd"));
    std::env::set_current_dir(dir).expect("cd");
    f()
}

/// `taliesin build index.tmd` (no directory component) makes the doc's base dir the EMPTY
/// path. An include through a symlink whose target leaves the repository must be refused
/// exactly as it is when the same doc is addressed as `./index.tmd`.
#[cfg(unix)]
#[test]
fn an_escaping_symlink_is_refused_when_the_doc_is_addressed_by_bare_filename() {
    let dir = TempDir::new();
    let proj = dir.0.join("proj");
    dir.file("proj/.git", "") // project-root marker
        .file("outside/secret.txt", "SECRET-LEAKED-CONTENT");
    std::os::unix::fs::symlink(dir.0.join("outside/secret.txt"), proj.join("leak.tmd")).unwrap();

    let doc = in_dir(&proj, || {
        taliesin_core::render_document_scoped_with_site(
            "{{< include leak.tmd >}}\n",
            Path::new(""),
            None,
        )
    });

    let html: Vec<&str> = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    let html = html.join("\n");
    assert!(
        !html.contains("SECRET-LEAKED-CONTENT"),
        "an out-of-repo symlink target must not be inlined just because the doc was \
         addressed by bare filename; got: {html}"
    );
}

/// `taliesin build corpus/tech-blog/posts/pca-geometry/index.tmd`: a relative doc path, so
/// a relative base dir. Its `../../_includes/three-scene.tmd` include must resolve against
/// the project root, which is found by the project's `_site.yml`, not the repository's
/// `.git`, so a copy of the tree without version control passes too
/// (`it/includes.rs` has the rule).
#[test]
fn relative_base_resolves_include_against_the_project_root() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let html = in_dir(&repo_root, || {
        let rel_doc = Path::new("corpus/tech-blog/posts/pca-geometry/index.tmd");
        let src = std::fs::read_to_string(rel_doc).expect("read corpus doc");
        // The entry point the CLI calls, so the library and the product cannot diverge here.
        taliesin_core::render_single_doc(&src, rel_doc.parent().unwrap()).body_html()
    });

    // The include defines `makeScene3D`, so its presence proves the include was expanded.
    assert!(
        html.contains("makeScene3D"),
        "relative-base include should resolve and emit the scene definition"
    );
    // The literal directive must not leak into the output (comrak escapes `<` to `&lt;`,
    // so match the un-escaped middle of the directive).
    assert!(
        !html.contains("include ../../_includes/three-scene.tmd"),
        "the literal `{{{{< include … >}}}}` directive must not leak into the HTML"
    );
}
