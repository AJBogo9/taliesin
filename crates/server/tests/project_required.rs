//! `build` and `preview` render a *project*, and a project is what `_site.yml` declares.
//! A bare directory is refused with guidance.
//!
//! `a_standalone_document_builds_and_previews_without_site_chrome` additionally drives a
//! real `preview` over HTTP (the only way to reach `page_chrome` for a document with no
//! ancestor `_site.yml`; `build` never constructs a `SiteCtx` at all). Its preview asks
//! for port 0 and reads the port the banner names, as `save_to_open_tab.rs` does, so no
//! port is guessed and the server answering is the one this test started.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .args(args)
        .output()
        .expect("run taliesin");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn corpus(rel: &str) -> String {
    format!("{}/../../corpus/{rel}", env!("CARGO_MANIFEST_DIR"))
}

/// Like [`run`], but with the child's own working directory set to `dir` — needed to hand
/// the binary a path that is genuinely relative (no baked-in `CARGO_MANIFEST_DIR`
/// prefix), which is the only way to observe whether it echoes a path back in the
/// caller's own spelling or silently resolves it to an absolute one.
fn run_in(dir: &str, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run taliesin");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// This crate's repo root (`crates/server/../..`), as a genuinely relative-friendly base
/// to run a child process from.
fn repo_root() -> String {
    format!("{}/../..", env!("CARGO_MANIFEST_DIR"))
}

/// Every continuation line of a `log::error` message hangs under its 10-column tag
/// gutter (`"  " + a 7-wide tag + " "`), so a multi-line error reads as one block
/// instead of half a message sitting flush against the left margin. `first` is the
/// index of the message's own first line within `stderr` (the caller may have other
/// log lines ahead of it).
fn assert_continuations_hang_under_the_gutter(stderr: &str, first_line_needle: &str) {
    let lines: Vec<&str> = stderr.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.contains(first_line_needle))
        .unwrap_or_else(|| panic!("stderr must contain {first_line_needle:?}: {stderr}"));
    for cont in &lines[start + 1..] {
        assert!(
            cont.starts_with("          "),
            "continuation line must hang under the 10-column gutter, not sit flush left: \
             {cont:?} in {stderr}"
        );
    }
}

#[test]
fn build_of_a_non_project_directory_is_rejected_with_guidance() {
    let (ok, _out, stderr) = run(&["build", &corpus("agent")]);
    assert!(!ok, "a bare directory (no _site.yml) must fail");
    assert!(stderr.contains("no _site.yml"), "says why: {stderr}");
    assert!(
        stderr.contains("<page>.tmd"),
        "offers the name-one-document fix: {stderr}"
    );
    assert!(
        stderr.contains("add a _site.yml"),
        "offers the make-it-a-project fix: {stderr}"
    );
    assert_continuations_hang_under_the_gutter(&stderr, "has no _site.yml");
}

#[test]
fn build_of_a_subdirectory_of_a_project_names_the_project() {
    let (ok, _out, stderr) = run(&["build", &corpus("tech-blog/posts")]);
    assert!(!ok, "a project subdirectory is not itself a project");
    assert!(
        stderr.contains("tech-blog") && stderr.contains("did you mean"),
        "leads with the enclosing project: {stderr}"
    );
}

#[test]
fn build_of_a_real_project_still_works() {
    // build into a temp dir: a default `_site/` inside the corpus outlives the document
    // when a cut deletes it, and corpus.rs then reads the leftover folder as a document
    let out = std::env::temp_dir().join(format!("tali-real-project-{}", std::process::id()));
    let out_s = out.to_string_lossy().into_owned();
    let (ok, _out, stderr) = run(&["build", &corpus("journal"), "--out", &out_s, "--no-exec"]);
    let _ = std::fs::remove_dir_all(&out);
    assert!(
        ok,
        "a directory WITH _site.yml still builds; stderr: {stderr}"
    );
}

#[test]
fn preview_of_a_non_project_directory_is_rejected_with_guidance() {
    // Must fail before binding a port, so this returns rather than serving forever.
    let (ok, _out, stderr) = run(&["preview", &corpus("agent"), "4399"]);
    assert!(!ok, "a bare directory (no _site.yml) must fail");
    assert!(stderr.contains("no _site.yml"), "says why: {stderr}");
    assert!(
        stderr.contains("<page>.tmd"),
        "offers the name-one-document fix: {stderr}"
    );
    assert_continuations_hang_under_the_gutter(&stderr, "has no _site.yml");
}

/// Defect regression: `preview`'s `resolve_target` used to canonicalize its root
/// BEFORE building this message, so the same non-project directory read back as the
/// as-typed path from `build` and a fully resolved absolute path from `preview` — the
/// two verbs disagreeing about the very same input, which is exactly what this branch
/// (`build`/`preview` refuse a non-project directory identically) must not do. Both
/// must now echo the directory exactly as the author typed it.
#[test]
fn build_and_preview_report_the_same_path_for_the_same_directory() {
    // Deliberately NOT canonical (carries a `../../`), so a regression that
    // resolves the path before rendering the message would visibly disagree.
    let dir = corpus("agent");
    let expected_line = format!("{dir} has no _site.yml, so it is not a project.");

    let (build_ok, _o, build_err) = run(&["build", &dir]);
    assert!(!build_ok, "a bare directory (no _site.yml) must fail");
    assert!(
        build_err.contains(&expected_line),
        "build must echo the path exactly as typed: {build_err}"
    );

    let (preview_ok, _o, preview_err) = run(&["preview", &dir, "4399"]);
    assert!(!preview_ok, "a bare directory (no _site.yml) must fail");
    assert!(
        preview_err.contains(&expected_line),
        "preview must echo the SAME path as build, not a canonicalized one: {preview_err}"
    );
}

/// T11: `build note.md` used to succeed (the single-file verbs validated no input
/// extension) while the site walker discovers only `.tmd`
/// (`taliesin_core::ext::ACCEPTED_SOURCE_EXTS`), so the very page a single-file build
/// rendered was silently absent from `build <dir>` output at exit 0. Both single-file
/// verbs now refuse a non-source extension, identically, with a message derived from the
/// walker's own constant.
#[test]
fn build_and_preview_refuse_a_non_source_file_identically() {
    let dir = std::env::temp_dir().join(format!("tali-md-refusal-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("note.md"), "# A markdown note\n").unwrap();
    let dir_s = dir.to_string_lossy().into_owned();
    let expected_line = "note.md is not a Taliesin source document.";

    let (build_ok, _o, build_err) = run_in(&dir_s, &["build", "note.md"]);
    assert!(!build_ok, "a .md is not a source document: {build_err}");
    assert!(
        build_err.contains(expected_line),
        "names the file, as typed: {build_err}"
    );
    assert!(
        build_err.contains(".tmd"),
        "names the accepted extension: {build_err}"
    );
    assert!(
        !dir.join("note.html").exists(),
        "a refused build must write nothing"
    );
    assert_continuations_hang_under_the_gutter(&build_err, "is not a Taliesin source document");

    // Must fail before binding a port, so this returns rather than serving forever.
    let (preview_ok, _o, preview_err) = run_in(&dir_s, &["preview", "note.md", "4399"]);
    assert!(!preview_ok, "a .md is not a source document: {preview_err}");
    assert!(
        preview_err.contains(expected_line),
        "preview must refuse with the SAME message as build: {preview_err}"
    );
    assert_continuations_hang_under_the_gutter(&preview_err, "is not a Taliesin source document");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_only_refuses_a_non_source_file_too() {
    let dir = std::env::temp_dir().join(format!("tali-md-checkonly-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("note.md"), "# A markdown note\n").unwrap();
    let dir_s = dir.to_string_lossy().into_owned();

    // `--check-only` dispatches ahead of `build`'s own refusal, so it needs the same one:
    // "no problems found" for a file the site walker cannot discover is the same silence.
    let (ok, _o, err) = run_in(&dir_s, &["build", "note.md", "--check-only"]);
    assert!(!ok, "check-only must refuse a .md: {err}");
    assert!(
        err.contains("note.md is not a Taliesin source document."),
        "same message as build/preview: {err}"
    );

    // `--format json` keeps stdout machine-readable: the refusal is the {"error": ...} object.
    let (ok, out, _e) = run_in(
        &dir_s,
        &["build", "note.md", "--check-only", "--format", "json"],
    );
    assert!(!ok, "the json spelling refuses too");
    assert!(
        out.contains("is not a Taliesin source document"),
        "refusal reaches the json error object on stdout: {out}"
    );

    let _ = fs::remove_dir_all(&dir);
}

/// The other half of Defect B: the subject path was already fixed to echo as typed, but
/// the ANCESTOR named in the "did you mean" suggestion (`taliesin_core::site::
/// enclosing_site_root`) canonicalizes internally, so it used to stay absolute even when
/// the subject was relative — mixing a relative subject with an absolute suggested fix
/// (a 50-character absolute command where `taliesin build corpus/tech-blog` would do).
/// Run with the child's cwd set to the repo root so `corpus/tech-blog/posts` is a
/// genuinely relative argument, not one built from an absolute `CARGO_MANIFEST_DIR`.
#[test]
fn build_and_preview_report_the_ancestor_in_the_same_spelling_as_the_subject() {
    let root = repo_root();
    let dir = "corpus/tech-blog/posts";

    let (build_ok, _o, build_err) = run_in(&root, &["build", dir]);
    assert!(!build_ok, "a project subdirectory is not itself a project");
    assert!(
        build_err.contains("its ancestor corpus/tech-blog is a project"),
        "the ancestor must be spelled the same way the (relative) subject was: {build_err}"
    );
    assert!(
        build_err.contains("taliesin build corpus/tech-blog"),
        "the suggested command must use the same relative spelling: {build_err}"
    );
    assert!(
        !build_err.contains(env!("CARGO_MANIFEST_DIR")),
        "must not fall back to an absolute path when the subject was relative: {build_err}"
    );

    let (preview_ok, _o, preview_err) = run_in(&root, &["preview", dir, "4399"]);
    assert!(
        !preview_ok,
        "a project subdirectory is not itself a project"
    );
    assert!(
        preview_err.contains("its ancestor corpus/tech-blog is a project"),
        "preview must render the ancestor the same way build does: {preview_err}"
    );
    assert!(
        preview_err.contains("taliesin preview corpus/tech-blog"),
        "the suggested command must use the same relative spelling: {preview_err}"
    );
    assert!(
        !preview_err.contains(env!("CARGO_MANIFEST_DIR")),
        "must not fall back to an absolute path when the subject was relative: {preview_err}"
    );
}

// ---------------------------------------------------------------------------
// A real `preview`, over real HTTP
// ---------------------------------------------------------------------------
//
// `build <file.tmd>` (`build.rs` -> `render_doc_to_page` -> `page.rs` with `site: None`)
// never constructs a `SiteCtx` and never reaches `page_chrome`'s `navbar_html: if book ||
// self.standalone` gate. The bug this whole plan exists to catch lived in `preview
// <file.tmd>`'s `Site::discover_document` -> `page_chrome` path
// (`serve_site/mod.rs::site_page_html`'s `let chrome = { project.site.lock().page_chrome
// (page) };`), so only a test that drives `preview` over HTTP can regress-guard it. The
// `build` half below stays as the control: it pins the half of the contract that was
// never broken, so the test as a whole says "preview matches build", not merely "preview
// has no chrome".

/// A spawned preview that is always reaped, even when an assertion panics: a leaked dev
/// server holds a port and a kernel subtree.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The port the preview's banner names, once it has printed it.
fn port_from(log: &Path) -> Option<u16> {
    let text = fs::read_to_string(log).ok()?;
    let at = text.find("http://127.0.0.1:")? + "http://127.0.0.1:".len();
    let digits: String = text[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// A log file outside every project a test previews, so its writes are no save.
fn log_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "tali-project-required-{}-{name}.log",
        std::process::id()
    ))
}

/// One loopback HTTP/1.1 GET: `(status, body)`.
fn http_get(port: u16, path: &str) -> Option<(u16, String)> {
    let mut sock = TcpStream::connect(("127.0.0.1", port)).ok()?;
    sock.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    sock.write_all(
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .ok()?;
    let mut raw = Vec::new();
    sock.read_to_end(&mut raw).ok()?;
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n")?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())?;
    Some((status, body.to_string()))
}

fn get(port: u16, path: &str) -> (u16, String) {
    http_get(port, path).unwrap_or_else(|| panic!("GET {path} on {port} failed"))
}

/// `taliesin preview <target> 0 --no-exec` with its log written to `log`: the OS picks a
/// free port and the banner names it. Returns once the server answers there, which is
/// after its whole startup log is written.
fn start(target: &Path, log: &Path) -> (Server, u16) {
    let child = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .arg("preview")
        .arg(target)
        .arg("0")
        // These tests pin chrome and the startup log, not code-cell execution, and must
        // not depend on a Jupyter kernel being installed.
        .arg("--no-exec")
        .env("TALIESIN_NO_CLEAR", "1")
        .stdout(Stdio::null())
        .stderr(fs::File::create(log).unwrap())
        .spawn()
        .expect("spawn preview");
    let server = Server(child);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(port) = port_from(log)
            && http_get(port, "/__taliesin").is_some_and(|(status, _)| status == 200)
        {
            return (server, port);
        }
        assert!(
            Instant::now() < deadline,
            "the preview of {} never came up; its log: {}",
            target.display(),
            fs::read_to_string(log).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `preview <file>` for a document its project does not publish (here a partial) opens the
/// home page, since the document has no page of its own.
/// It did so with no word in the log (audit 2026-09-24, config-seam #16); the log now names
/// the document, after the banner, where it is still on screen.
#[test]
fn preview_of_a_document_the_project_does_not_publish_says_so() {
    let dir = std::env::temp_dir().join(format!("tali-unlisted-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("_parts")).unwrap();
    fs::write(dir.join("_site.yml"), "title: B\n").unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nProse.\n").unwrap();
    fs::write(dir.join("_parts/b.tmd"), "A partial.\n").unwrap();

    let log = log_path("unlisted");
    let (server, _port) = start(&dir.join("_parts/b.tmd"), &log);
    // The server answers only once its startup log is written, so the warning, if any, is
    // already in the log.
    drop(server);
    let stderr = fs::read_to_string(&log).unwrap_or_default();
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_file(&log);
    assert!(
        stderr.contains("_parts/b.tmd is not a page of this project"),
        "the log names the document it could not open: {stderr}"
    );
}

/// The contract: for a document with no ancestor `_site.yml`, what `preview` serves and
/// what `build` writes carry the same chrome. `build` never had the bug (it never reaches
/// `page_chrome` at all), so its half below is the control; the `preview` half is what
/// actually pins the "Home" button regression, which lived in `preview`'s `page_chrome`
/// gate, not `build`'s render path.
#[test]
fn a_standalone_document_builds_and_previews_without_site_chrome() {
    let doc = corpus("agent/executed-read.tmd");

    // Control: `build <file.tmd>` constructs no `SiteCtx`, so this half was never able to
    // regress the way `preview` did; it stays green throughout as the reference point.
    let out = std::env::temp_dir().join(format!(
        "tali-standalone-chrome-{}.html",
        std::process::id()
    ));
    let out_s = out.to_string_lossy().into_owned();
    let (ok, _o, stderr) = run(&["build", &doc, &out_s, "--no-exec"]);
    assert!(ok, "single-document build; stderr: {stderr}");
    let built = std::fs::read_to_string(&out).expect("built page");
    let _ = std::fs::remove_file(&out);
    // Read through the tag walker, never a substring scan: the inlined base CSS names
    // `.tali-site-nav` in its print rules, so the class name is on every page as TEXT.
    let classes: Vec<String> = taliesin_core::render::tags(&built)
        .flat_map(|t| {
            taliesin_core::render::attrs(&t)
                .filter(|a| a.name.eq_ignore_ascii_case("class"))
                .flat_map(|a| {
                    a.value
                        .split_ascii_whitespace()
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        })
        .collect();
    for marker in [
        "tali-site-nav",
        "tali-nav-brand",
        "tali-nav-burger",
        "tali-site-footer",
    ] {
        assert!(
            !classes.iter().any(|c| c == marker),
            "a standalone BUILD must carry no element of class `{marker}`"
        );
    }
    // And no theme control either. It never survived the build as a CONTROL: only the
    // preview dev menu creates the button, and a build ships no client. This asserted the
    // OPPOSITE until 2026-08-16 and passed, because `theme_head` inlined the button-wiring
    // helper into every page and its `querySelectorAll("[data-tali-theme-toggle]")` held
    // this needle — so the assertion was reading 1.7 kB of JS that could never fire as a
    // shipped feature. `docs/guide/reference/cli.tmd` made the same mistake from the same
    // source comment and promised readers a build-time toggle. A built page follows the
    // reader's device and offers nothing to click (docs/guide/reference/accessibility.tmd).
    assert!(
        !built.contains("tali-theme-toggle"),
        "a standalone BUILD must carry no theme control: the page follows the reader's device"
    );

    // The assertion that actually discriminates: `preview` of the same document, over
    // real HTTP, through the `page_chrome` gate `preview` runs and `build` does not.
    //
    // Checked as the literal `<header>`/`<footer>` opening tags and the brand/burger
    // ids, not the bare class names used above: `preview` unconditionally inlines the
    // full site CSS on every page ("Live preview always ships everything",
    // `serve_site/mod.rs::site_page_html`'s `with_site_css: true`), so `.tali-site-nav {
    // … }` and friends are always present as CSS *rules*, chrome-free page or not — a
    // bare `contains("tali-site-nav")` is true either way and cannot discriminate here
    // (confirmed empirically: it matches this exact page's CSS bundle even on the
    // correctly-fixed build). Only the markup-level open tags/ids appear exclusively
    // when the elements are actually emitted.
    let log = log_path("standalone");
    let (_server, port) = start(Path::new(&doc), &log);
    let (status, served) = get(port, "/");
    let _ = fs::remove_file(&log);
    assert_eq!(status, 200, "the standalone document's own page");
    for marker in [
        "<header class=\"tali-site-nav\"",
        "class=\"tali-nav-brand\"",
        "id=\"tali-nav-toggle\"",
        "<footer class=\"tali-site-footer\"",
    ] {
        assert!(
            !served.contains(marker),
            "a standalone PREVIEW must carry no `{marker}`"
        );
    }
    // The dev menu's quick toggle stays, and this is the half where it is real. It is not a
    // reader affordance (there are none); it is an authoring control, and the preview is the
    // only place it exists. The preview inlines `web-client/client.js`, so this needle
    // matches the code that CREATES the button — the button is made at runtime and cannot
    // appear in served HTML at all. Browser-verified 2026-08-16: it renders in the dev menu,
    // flips the mode, and syncs its icon and `aria-label`.
    assert!(
        served.contains("tali-theme-toggle"),
        "the dev menu's theme toggle must still be wired in preview"
    );
}
