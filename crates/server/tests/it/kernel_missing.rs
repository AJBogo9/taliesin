//! A build with executable cells and no interpreter that can launch: it fails, says so once
//! with the actionable line, names every place it looked, and honours a project's `python:`
//! pin while choosing.
//!
//! Needs no kernel: every interpreter here is a path that does not exist, so one fixture
//! serves the whole module.

use crate::support::TempDir;
use std::fs;
use std::process::{Command, Output};

/// What `TALIESIN_PYTHON` points at in every test here: a `python` that cannot launch.
const NO_PYTHON: &str = "/nonexistent/taliesin-test-python";

const CELL: &str = "---\ntitle: T\n---\n\n```{python}\nprint(1)\n```\n";

fn fenced_dir() -> TempDir {
    let dir = TempDir::new();
    // A boundary marker, so neither the upward `_site.yml` walk nor the upward `.venv` walk
    // can wander above the fixture and find a real one: that would resolve a working
    // interpreter and quietly turn every assertion here vacuous.
    fs::write(dir.join(".git"), b"").unwrap();
    dir
}

/// `taliesin` with a `python` that cannot possibly launch, and nothing else changed.
fn taliesin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_taliesin"));
    c.env("TALIESIN_PYTHON", NO_PYTHON);
    // Do not let a real freeze cache answer the cell and skip the kernel entirely.
    c.env("TALIESIN_NO_CACHE", "1");
    // A stray TALIESIN_NO_EXEC in the ambient env is the one value that would make the
    // "it fails" tests pass for the wrong reason.
    c.env_remove("TALIESIN_NO_EXEC");
    c
}

fn run(cmd: &mut Command) -> (Output, String) {
    let out = cmd.output().expect("run taliesin");
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    (out, stderr)
}

// ---------------------------------------------------------------------------------------
// the build fails
// ---------------------------------------------------------------------------------------
//
// It used to emit every code cell as source, print a warning, and exit 0. For a book
// whose entire value is executed output that is the worst possible outcome to report as
// success: the site looks complete and every result is missing. `--strict` could catch
// it, but opt-in is the wrong default — other toolchains for executable documents
// (Quarto, nbconvert, Jupyter Book) error rather than silently degrade.
//
// The opt-out is `--no-exec`, which already means exactly "render code cells as source,
// deliberately". Preview is untouched: a dev server must keep running and show the
// diagnostic, so only `build` is fatal.

#[test]
fn a_single_doc_build_with_python_cells_and_no_kernel_fails() {
    let dir = fenced_dir();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, CELL).unwrap();

    let (out, stderr) = run(taliesin().arg("build").arg(&doc));
    assert!(
        !out.status.success(),
        "a doc whose cells could not run must not report success:\n{stderr}"
    );
}

#[test]
fn a_site_build_with_python_cells_and_no_kernel_fails() {
    let dir = fenced_dir();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(dir.join("index.tmd"), CELL).unwrap();

    let (out, stderr) = run(taliesin().arg("build").arg(&dir));
    assert!(
        !out.status.success(),
        "a site whose cells could not run must not report success:\n{stderr}"
    );
}

#[test]
fn the_failure_names_every_source_it_searched_in_precedence_order() {
    let dir = fenced_dir();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, CELL).unwrap();

    let (_, stderr) = run(taliesin().arg("build").arg(&doc));
    // Scope to the ordered report itself. Searching all of stderr would find
    // "TALIESIN_PYTHON" in the earlier `kernel unavailable` warning and compare positions
    // across two different messages, which says nothing about the report's order.
    let at = stderr
        .find("interpreter resolution, in order:")
        .unwrap_or_else(|| panic!("the failure must print the resolution order:\n{stderr}"));
    let report = &stderr[at..];
    let idx = |needle: &str| {
        report
            .find(needle)
            .unwrap_or_else(|| panic!("the failure must name {needle:?}:\n{stderr}"))
    };
    // Every source, in the order resolution actually applied them. Order is the contract:
    // a report that lists them out of order teaches the reader the wrong precedence.
    assert!(idx("_site.yml python:") < idx("<project>/.venv"));
    assert!(idx("<project>/.venv") < idx("TALIESIN_PYTHON"));
    assert!(idx("TALIESIN_PYTHON") < idx("ancestor .venv"));
    assert!(idx("ancestor .venv") < idx("python3"));
    // Where the upward walk stopped, so a wrong pick is diagnosable without reading source.
    assert!(
        stderr.contains("stopped at"),
        "the failure must say where the upward search stopped:\n{stderr}"
    );
    // And it names the opt-out rather than leaving the author stuck.
    assert!(
        stderr.contains("--no-exec"),
        "the failure must name the opt-out:\n{stderr}"
    );
}

#[test]
fn no_exec_is_the_opt_out_and_still_succeeds() {
    let dir = fenced_dir();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, CELL).unwrap();

    let (out, stderr) = run(taliesin().arg("build").arg(&doc).arg("--no-exec"));
    assert!(
        out.status.success(),
        "--no-exec is a deliberate source-only render, not a failure:\n{stderr}"
    );
}

#[test]
fn a_document_with_no_executable_cells_is_unaffected() {
    // The failure is "has executable cells AND no kernel". Prose-only documents never
    // needed a kernel, so a missing one is not their problem — without this the change
    // would fail every build on a machine with no Python at all.
    let dir = fenced_dir();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, "---\ntitle: T\n---\n\nJust prose, and a non-executable fence:\n\n```python\nprint(1)\n```\n").unwrap();

    let (out, stderr) = run(taliesin().arg("build").arg(&doc));
    assert!(
        out.status.success(),
        "a document with no executable cells must still build:\n{stderr}"
    );
}

/// First-hour #12: a build that fails printed `built <file>` first and the error after it,
/// so the last word a newcomer saw before the 15-line error was a success line. A build
/// that fails says so and nothing else: no `built` line, whichever path failed it.
#[test]
fn a_failed_build_does_not_announce_that_it_built() {
    let says_built = |stderr: &str| stderr.lines().any(|l| l.trim_start().starts_with("built "));
    let dir = fenced_dir();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, CELL).unwrap();
    let outdir = dir.join("outdir");
    for extra in [vec![], vec!["--out".into(), outdir.display().to_string()]] {
        let (out, stderr) = run(taliesin().arg("build").arg(&doc).args(&extra));
        assert!(!out.status.success(), "{stderr}");
        assert!(
            !says_built(&stderr),
            "a failed single-document build announced `built` ({extra:?}):\n{stderr}"
        );
    }
    let site = fenced_dir();
    fs::write(site.join("_site.yml"), "title: S\n").unwrap();
    fs::write(site.join("index.tmd"), CELL).unwrap();
    let (out, stderr) = run(taliesin().arg("build").arg(&site));
    assert!(!out.status.success(), "{stderr}");
    assert!(
        !says_built(&stderr),
        "a failed site build announced `built`:\n{stderr}"
    );
}

// ---------------------------------------------------------------------------------------
// the missing kernel is announced once
// ---------------------------------------------------------------------------------------
//
// It used to print twice on `build <file>` (and on the since-retired `read --run`): a terse
// line at the point of failure (`python kernel unavailable (<err>); cells render as source only`) and then the
// full `Executor::diagnostic()` line at the caller. The terse one said strictly less — no
// interpreter path, no env var, no `doctor` pointer — so it was pure repetition. A *site*
// build had the mirror defect: it printed only the terse form, once per page, and never
// the actionable half at all.

/// Lines that announce the unavailable kernel — not the per-cell "this cell did not run"
/// diagnostic, which is a different fact reported per cell on purpose.
fn announcements(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter(|l| l.contains("kernel unavailable ("))
        .collect()
}

#[test]
fn a_single_doc_build_announces_the_missing_kernel_exactly_once() {
    let dir = fenced_dir();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, CELL).unwrap();

    let (_, stderr) = run(taliesin().arg("build").arg(&doc));
    let lines = announcements(&stderr);
    assert_eq!(
        lines.len(),
        1,
        "one announcement, not two; got {lines:#?}\nfull stderr:\n{stderr}"
    );
    // And it is the actionable form, not the terse one that was printed alongside it.
    let line = lines[0];
    for needle in [NO_PYTHON, "TALIESIN_PYTHON", "taliesin doctor"] {
        assert!(
            line.contains(needle),
            "the surviving line must be the actionable one (missing {needle:?}): {line}"
        );
    }
}

/// A site build states it once for the whole run, not once per page. The interpreter and
/// its error cannot differ between pages of one build, so repeating it is noise — and the
/// per-page repeat is what made the site path print the *terse* line three times while
/// never printing the actionable one.
#[test]
fn a_site_build_announces_the_missing_kernel_once_for_the_whole_run() {
    let dir = fenced_dir();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    for page in ["index", "second", "third"] {
        fs::write(
            dir.join(format!("{page}.tmd")),
            format!("---\ntitle: {page}\n---\n\n```{{python}}\nprint(\"{page}\")\n```\n"),
        )
        .unwrap();
    }

    let (_, stderr) = run(taliesin().arg("build").arg(&dir));
    let lines = announcements(&stderr);
    assert_eq!(
        lines.len(),
        1,
        "three pages, one announcement; got {lines:#?}\nfull stderr:\n{stderr}"
    );
    // The run is still reported as affected — deduplicating the cause must not hide that
    // the build shipped code cells as source.
    assert!(
        stderr.contains("emitted as source") || stderr.contains("render as source"),
        "the build still says its cells did not run:\n{stderr}"
    );
}

// ---------------------------------------------------------------------------------------
// a project's `python:` pin governs both spellings of `build`
// ---------------------------------------------------------------------------------------
//
// `build <project>` and `preview` both resolve the interpreter through the project config;
// `build <project>/posts/p.tmd` resolved it with `field: None` and so skipped the pin
// entirely, falling through to `<root>/.venv`, `TALIESIN_PYTHON` or bare `python3`. Two
// things break. The author gets a different interpreter from the one they pinned (and
// `doctor`'s own fix line recommends setting exactly that key). And the interpreter's
// identity seeds every cumulative freeze key, so the single-file build writes into the
// project's `_freeze/<page>.json` — which it deliberately shares with the site build — under
// a key the site build can never hit, and neither run ever restores the other's output.
//
// Both candidate interpreters are paths that do not exist (the pin, and `NO_PYTHON` from
// `TALIESIN_PYTHON`, the value that used to win), so the build fails identically either way
// and the only thing under test is WHICH one it chose. That is read off the `<- used` marker
// in the resolution report the failure prints.

/// The interpreter the project pins. Must not exist: the test is about the choice, not
/// about running anything.
const PINNED: &str = "/nonexistent/tali-site-pinned-python";

/// A project with a `python:` pin and one page in a subdirectory, so the single-file build
/// has to climb to find the project at all.
fn pinned_project() -> TempDir {
    let dir = fenced_dir();
    fs::create_dir_all(dir.join("posts")).unwrap();
    fs::write(
        dir.join("_site.yml"),
        format!("title: S\npython: {PINNED}\n"),
    )
    .unwrap();
    fs::write(dir.join("posts").join("p.tmd"), CELL).unwrap();
    dir
}

/// The interpreter the run actually chose, read off the `<- used` marker in the ordered
/// resolution report the kernel failure prints.
fn interpreter_used(stderr: &str) -> String {
    stderr
        .lines()
        .find(|l| l.contains("<- used"))
        .unwrap_or_else(|| panic!("the failure must print the resolution report:\n{stderr}"))
        .to_string()
}

#[test]
fn a_single_file_build_inside_a_project_uses_its_python_pin() {
    let dir = pinned_project();
    let (_, stderr) = run(taliesin()
        .arg("build")
        .arg(dir.join("posts").join("p.tmd"))
        .arg("--stdout"));
    let used = interpreter_used(&stderr);
    assert!(
        used.contains(PINNED),
        "`build <project>/posts/p.tmd` ignored the project's `python:` pin and resolved \
         its own interpreter: {used}\n{stderr}"
    );
}

#[test]
fn the_site_build_of_the_same_project_agrees() {
    // The control row, and the reason the case above is a defect rather than a policy: the
    // two verbs read one project and must land on one interpreter. A green run here with a
    // red run above is exactly the divergence; a red run here would mean the pin is not
    // honoured anywhere and the other test is asserting the wrong thing.
    let dir = pinned_project();
    let (_, stderr) = run(taliesin().arg("build").arg(&dir));
    let used = interpreter_used(&stderr);
    assert!(
        used.contains(PINNED),
        "the site build must honour `_site.yml python:`: {used}\n{stderr}"
    );
}
