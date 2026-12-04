//! The small verbs and the CLI's front doors, run as the real binary: `help`, `--version`,
//! `init`, `doctor`, and the did-you-mean every file-taking verb gives a mistyped path.

use crate::support::{TempDir, has_element, run, taliesin};
use std::fs;
use std::path::Path;
use std::process::Command;

// ---------------------------------------------------------------------------------------
// `help`
// ---------------------------------------------------------------------------------------
//
// PL16: the top-level `help` groups its commands by purpose (Author / Preview & build /
// Inspect / Editor), so the everyday three don't drown among the rest. This pins the
// grouping + that no command is dropped by a future edit. The fourth section read
// "Editor & agent" until Wave 2 cut every machine-facing verb out of it.

fn help() -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .arg("help")
        .output()
        .expect("run taliesin help");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn help_groups_commands_by_purpose() {
    let h = help();
    // The four purpose sections are present, in order.
    let sections = ["Author", "Preview & build", "Inspect", "Editor"];
    let mut last = 0;
    for s in sections {
        let at = h
            .find(s)
            .unwrap_or_else(|| panic!("help is missing the `{s}` section:\n{h}"));
        assert!(at >= last, "sections out of order at `{s}`:\n{h}");
        last = at;
    }
    // Each command lands under the right section (a command appears after its header).
    let under = |cmd: &str, section: &str| {
        let sec = h.find(section).expect("section present");
        let c = h[sec..]
            .find(cmd)
            .unwrap_or_else(|| panic!("`{cmd}` not found under `{section}`:\n{h}"));
        // ...and before the NEXT section header, if any.
        sec + c
    };
    assert!(under("  init", "Author") < h.find("Preview & build").unwrap());
    assert!(under("  preview", "Preview & build") < h.find("Inspect").unwrap());
    assert!(under("  doctor", "Inspect") < h.find("Editor").unwrap());
    assert!(h.contains("Editor") && under("  lsp", "Editor") > 0);
    // No command was dropped in the reorder. ANCHORED to the two-space indent every
    // command row in `--help` carries: the list used to include the retired `run`, and
    // passed on the unanchored substring `"run "` matching ENV_HELP's prose "never run code
    // cells" — so the loop asserted a verb was documented by finding an unrelated sentence.
    for cmd in ["init", "preview", "build", "doctor", "lsp", "help"] {
        assert!(
            h.contains(&format!("  {cmd}")),
            "help dropped `{cmd}`:\n{h}"
        );
    }
    // …and the retired verb is not advertised as if it still existed.
    assert!(
        !h.contains("  run "),
        "`run` was cut in wave 13 but --help still lists it:\n{h}"
    );
}

/// An error path writes to **stderr and nothing else**.
///
/// `taliesin buidl .` printed 56 lines of help to stdout and one line of error to stderr,
/// so `taliesin buidl . 2>/dev/null` showed a wall of help and *lost the error entirely*,
/// and `taliesin buidl . | head` showed help with no error at all. The one line that
/// answers the question scrolled off the top of any terminal shorter than 57 rows. The
/// tool already got this right one function away: an unknown *flag* prints one line to
/// stderr and nothing to stdout.
#[test]
fn an_error_writes_to_stderr_and_nothing_to_stdout() {
    // An unknown command…
    let (ok, stdout, stderr) = run(&["buidl", "."]);
    assert!(!ok, "an unknown command exits non-zero");
    assert!(
        stdout.is_empty(),
        "an error path must write nothing to stdout, got {} lines:\n{stdout}",
        stdout.lines().count()
    );
    assert!(
        stderr.contains("build"),
        "the did-you-mean goes to stderr: {stderr}"
    );

    // …and one too far from every verb for a did-you-mean, which must still be an error
    // rather than a silent success, and must still leave stdout clean.
    let (ok, stdout, stderr) = run(&["frobnicate", "."]);
    assert!(!ok, "an unrecognized command exits non-zero");
    assert!(
        stdout.is_empty(),
        "an unrecognized verb must write nothing to stdout, got {} lines:\n{stdout}",
        stdout.lines().count()
    );
    assert!(
        stderr.contains("unknown command") && !stderr.contains("did you mean"),
        "no wild guess, and the error goes to stderr: {stderr}"
    );

    // The success paths must not move: help is what those are FOR, and it belongs on
    // stdout so it can be piped.
    for args in [vec!["help"], vec!["--help"], vec![]] {
        let (ok, stdout, _) = run(&args);
        assert!(ok, "`taliesin {args:?}` succeeds");
        assert!(
            stdout.contains("Preview & build"),
            "`taliesin {args:?}` still prints the full help to stdout"
        );
    }
}

// ---------------------------------------------------------------------------------------
// `--version`
// ---------------------------------------------------------------------------------------

/// `--version` prints the bumped semver plus a parenthesized build colophon.
#[test]
fn version_flag_prints_semver_and_colophon() {
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .arg("--version")
        .output()
        .expect("the taliesin binary should run");
    assert!(out.status.success(), "exit status: {:?}", out.status);
    let stdout = String::from_utf8_lossy(&out.stdout);
    // Assert against the crate version rather than a hard-coded string, so a
    // version bump never breaks this test.
    let expected = format!("taliesin {} (", env!("CARGO_PKG_VERSION"));
    assert!(
        stdout.starts_with(&expected),
        "expected `{expected}<sha>)`, got: {stdout:?}"
    );
    assert!(
        stdout.trim_end().ends_with(')'),
        "colophon should be wrapped in parentheses, got: {stdout:?}"
    );
}

// ---------------------------------------------------------------------------------------
// `init`
// ---------------------------------------------------------------------------------------
//
// `taliesin init` scaffolds a project that is correct on the first save: it renders and
// `taliesin check` passes on it with no diagnostics.
//
// This is the behavioral pin for the whole scaffolder. It used to sit beside a byte pin
// (`corpus/scaffold-{site,book}/`, compared const-for-const in `cli::init_template_tests`)
// covering three templates; Wave 8 cut `init` to the one starter, so what is left is the
// property that actually matters: the real binary writes it, the real `check` reads it
// back over the whole project, and nothing arrives that nobody asked for.

fn check_is_clean(path: &Path) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .args(["build", path.to_str().unwrap(), "--check-only"])
        .output()
        .expect("run the lint");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The whole point: the starter must survive the tool's own preflight as a project.
#[test]
fn init_scaffolds_a_check_clean_project() {
    let base = TempDir::new();
    let dir = base.join("site");
    let (ok, _out, err) = run(&["init", dir.to_str().unwrap()]);
    assert!(ok, "`init` should succeed; stderr: {err}");

    assert!(dir.join("_site.yml").exists(), "_site.yml written");
    assert!(dir.join("index.tmd").exists(), "index.tmd written");

    let (clean, diagnostics) = check_is_clean(&dir);
    assert!(
        clean,
        "`taliesin check` must pass on a fresh `init`, got:\n{diagnostics}"
    );
}

/// The scaffold must HANG TOGETHER: `init` then `build` has to produce a homepage the
/// example post is reachable from. Until 2026-08-09 the post's only appearance in
/// `index.html` was the literal instruction string `INIT_INDEX_TMD` wrote, so the first
/// thing a new user creates was unreachable from the first page they see, with the listing
/// machinery already built and simply not wired into the thing that teaches it. `new post`
/// wrote the post until the verb was cut on 2026-08-17; `init` writes it now, and the
/// `listing:` it has to reach is unchanged.
#[test]
fn a_scaffolded_post_is_reachable_from_the_scaffolded_homepage() {
    let base = TempDir::new();
    let dir = base.join("site");
    let (ok, _out, err) = run(&["init", dir.to_str().unwrap()]);
    assert!(ok, "`init` should succeed; stderr: {err}");

    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .args(["build", dir.to_str().unwrap()])
        .output()
        .expect("run the build");
    assert!(
        out.status.success(),
        "the scaffolded project must build; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let index = std::fs::read_to_string(dir.join("_site").join("index.html"))
        .expect("the build writes _site/index.html");
    // Anchored on the `href`, not on the slug: the instruction line already NAMES
    // `my-first-post`, so an unanchored needle passes on prose the way the `help` test's
    // "no command was dropped" loop once passed on the word "run" inside a sentence.
    assert!(
        has_element(&index, "a", &[("href", "posts/my-first-post/index.html")]),
        "the homepage must LINK the scaffolded post, not just name the command that \
         creates one:\n{index}"
    );
}

/// `init` writes the config, the homepage and the one example post, and nothing else. It
/// shipped a `.taliesin/` dot-directory (a copy of the bundled `_site.yml` schema, wired by
/// a modeline on the config's first line) into every project it created until Wave 8, and
/// zero such directories existed anywhere in this repository, including in the author's own
/// projects.
#[test]
fn init_writes_nothing_the_author_did_not_ask_for() {
    let base = TempDir::new();
    let dir = base.join("site");
    let (ok, _out, err) = run(&["init", dir.to_str().unwrap()]);
    assert!(ok, "stderr: {err}");

    let mut entries: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        vec![
            "_site.yml".to_string(),
            "index.tmd".to_string(),
            "posts".to_string()
        ],
        "init wrote something unasked for"
    );
    let mut posts: Vec<String> = std::fs::read_dir(dir.join("posts"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    posts.sort();
    assert_eq!(
        posts,
        vec!["my-first-post".to_string()],
        "one example post, not a starter library"
    );
    let cfg = std::fs::read_to_string(dir.join("_site.yml")).unwrap();
    assert!(
        !cfg.contains("yaml-language-server"),
        "no schema modeline: {cfg}"
    );
}

/// The template menu is gone: `--template` is an unknown flag, and a rejected run never
/// half-scaffolds.
#[test]
fn the_template_flag_is_rejected_and_writes_nothing() {
    let base = TempDir::new();
    let dir = base.join("site");
    let (ok, _out, err) = run(&["init", dir.to_str().unwrap(), "--template", "site"]);
    assert!(!ok, "`--template` no longer exists, so it must fail");
    assert!(err.contains("--template"), "names the flag typed: {err}");
    assert!(
        !dir.join("_site.yml").exists(),
        "no partial scaffold on a rejected flag"
    );
}

/// The wizard is gone, so a bare `init` scaffolds rather than prompting, which is the
/// behavior CI, a pipe and an agent always got. Driven with stdin on `/dev/null` so a
/// regression that reintroduced a prompt would hang or fail here, not at a terminal.
#[test]
fn a_bare_init_scaffolds_without_prompting() {
    use std::process::Stdio;
    let base = TempDir::new();
    let dir = base.join("site");
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .args(["init", dir.to_str().unwrap()])
        .stdin(Stdio::null())
        .output()
        .expect("run taliesin init");
    assert!(
        out.status.success(),
        "bare `init` scaffolds; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(dir.join("_site.yml").exists() && dir.join("index.tmd").exists());
}

/// `-y`/`--yes` opted out of that wizard. Both are gone, and neither may be mistaken for the
/// directory to scaffold into, which is what a bare `-y` would have become, since a
/// leading-dash token is otherwise just a positional.
#[test]
fn the_retired_yes_flag_is_not_read_as_a_directory() {
    let cwd = TempDir::new();
    for flag in ["-y", "--yes"] {
        let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
            .args(["init", flag])
            .current_dir(&cwd)
            .output()
            .expect("run taliesin init");
        assert!(!out.status.success(), "`init {flag}` must fail");
        assert!(
            !cwd.join(flag).exists(),
            "`init {flag}` must not scaffold into a directory called `{flag}`"
        );
    }
}

// ---------------------------------------------------------------------------------------
// `doctor`
// ---------------------------------------------------------------------------------------
//
// `taliesin doctor` end-to-end: a standalone environment self-audit that runs unconditionally
// (not gated on a doc's languages, unlike `check`'s Environment section). The severity model
// (✓ ready / ⚠ fixable / ✗ configured-and-broken) and the exit code go through the real
// binary, so these shell out through `CARGO_BIN_EXE_taliesin`.

/// The audit reports the Python interpreter unconditionally (no document needed). Run in a
/// clean dir with the kernel env vars removed for determinism.
///
/// It asserted a third line, `env`, until 2026-08-10: that row printed the active
/// conda/virtualenv at a hard-coded ✓ no environment could change, and its content is already
/// in the python line's provenance and `.venv` search trail.
#[test]
fn doctor_reports_the_interpreter_unconditionally() {
    let dir = TempDir::new();
    let out = taliesin()
        .arg("doctor")
        .arg(&dir)
        .env_remove("TALIESIN_PYTHON")
        .output()
        .expect("run doctor");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("python"),
        "reports a python line:\n{stdout}"
    );
    assert!(
        stdout.contains("ipykernel"),
        "names the python kernel pkg (present / MISSING / install fix):\n{stdout}"
    );
    assert!(
        stdout.contains("cells will"),
        "prints a readiness summary:\n{stdout}"
    );
}

/// `--format json` emits a parseable `{ok, checks:[{name,status,...}]}` for an agent.
#[test]
fn doctor_json_lists_the_checks() {
    let dir = TempDir::new();
    let out = taliesin()
        .arg("doctor")
        .arg(&dir)
        .args(["--format", "json"])
        .env_remove("TALIESIN_PYTHON")
        .output()
        .expect("run doctor --format json");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("stdout is valid JSON");
    assert!(v["ok"].is_boolean(), "has a top-level ok: {v}");
    let checks = v["checks"].as_array().expect("checks array");
    assert!(
        checks.iter().any(|c| c["name"] == "python"),
        "json has a `python` check: {v}"
    );
    // `status` is the field an agent branches on, so it has to be the agreed vocabulary and
    // not merely present. Asserted across every row rather than pinning one row's exact
    // value: the only row whose value was knowable in advance here was `env`, and it was
    // knowable precisely because it could never be anything but "ok" — which is why that row
    // was deleted on 2026-08-10. What an agent needs is that every status it reads is one of
    // the three it knows how to branch on.
    for c in checks {
        assert!(c["name"].is_string(), "every check is named: {c}");
        let status = c["status"].as_str().unwrap_or("");
        assert!(
            matches!(status, "ok" | "warn" | "error"),
            "unknown status {status:?} in {c}"
        );
    }
    // `ok` is the exit code in JSON form: it must agree with the process's own verdict.
    assert_eq!(
        v["ok"].as_bool(),
        Some(out.status.success()),
        "the json verdict and the exit code must agree: {v}"
    );
}

/// The status column is a glyph, and a piped run carries no colour. Both halves are easy to
/// lose silently: the glyph is the only thing that makes the human output scannable, and
/// escape codes in a piped stream are noise in whatever reads it (the NO_COLOR convention is
/// "and stdout is a terminal", not "or").
#[test]
fn the_human_report_is_glyph_marked_and_uncoloured_when_piped() {
    let dir = TempDir::new();
    let out = taliesin()
        .arg("doctor")
        .arg(&dir)
        .env_remove("NO_COLOR")
        .output()
        .expect("run doctor");
    let stdout = String::from_utf8_lossy(&out.stdout);
    // Any of the three, not specifically ✓. This asserted a ✓ and passed only because the
    // deleted `env` row was hard-coded to one; with that row gone the surviving rows depend
    // on the machine, and pinning ✓ would make the test assert "this box has a working
    // ipykernel" instead of "the report is glyph-marked", which is the property.
    assert!(
        stdout.contains('✓') || stdout.contains('⚠') || stdout.contains('✗'),
        "every line carries its status glyph:\n{stdout}"
    );
    assert!(
        !stdout.contains('\u{1b}'),
        "a piped run must not emit ANSI escapes:\n{stdout:?}"
    );
}

/// A mistyped project directory gets the did-you-mean a mistyped document gets: the refusal
/// is `lint::cannot_read`, the one "cannot read" message every front door prints, rather
/// than a hand-rolled copy of its first half.
#[test]
fn doctor_suggests_a_near_miss_directory() {
    let base = TempDir::new();
    std::fs::create_dir_all(base.join("project")).unwrap();
    let out = taliesin()
        .arg("doctor")
        .arg(base.join("projcet"))
        .output()
        .expect("run doctor");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "a missing directory must fail: {err}"
    );
    assert!(
        err.contains(&format!(
            "did you mean `{}`",
            base.join("project").display()
        )),
        "suggests the sibling it was one transposition from: {err}"
    );
}

/// A configured-but-broken interpreter (a bad `TALIESIN_PYTHON`) is a hard failure: exit
/// non-zero, with a ✗ naming the failure. (An absent *default* interpreter would only warn.)
#[test]
fn doctor_fails_on_a_broken_configured_python() {
    let dir = TempDir::new();
    let out = taliesin()
        .arg("doctor")
        .arg(&dir)
        .env("TALIESIN_PYTHON", "/nonexistent/tali/python-xyz")
        .output()
        .expect("run doctor");
    assert!(
        !out.status.success(),
        "a broken TALIESIN_PYTHON must exit non-zero"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains('✗') || stdout.contains("cannot run"),
        "shows the interpreter error:\n{stdout}"
    );
}

/// `--format json` carries a package manifest, not only the interpreter checks.
///
/// `doctor` audited interpreter *presence* — "ipykernel MISSING" — and never "which pandas",
/// which is the half that decides whether a document reproduces on another machine. It is
/// also the axis `_freeze/`'s cumulative key structurally cannot see: an in-place
/// `pip install --upgrade` leaves every key unchanged.
///
/// Skipped rather than failed when no interpreter answers: this is a real probe of the
/// machine it runs on, and a CI box with no Python is not a regression.
#[test]
fn doctor_json_carries_a_package_manifest() {
    let dir = TempDir::new();
    let out = taliesin()
        .args(["doctor", dir.to_str().unwrap(), "--format", "json"])
        .output()
        .expect("run doctor");
    let text = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    let packages = v["packages"]
        .as_object()
        .expect("a `packages` object, even when empty");
    if packages.is_empty() {
        eprintln!("no interpreter answered here; the manifest shape is still asserted above");
        return;
    }
    for (lang, m) in packages {
        assert!(
            m["digest"].as_str().is_some_and(|d| d.len() == 16),
            "{lang}: a 16-hex-digit digest, which is what `_freeze/` records: {m}"
        );
        let listed = m["packages"].as_object().expect("name → version");
        assert!(
            !listed.is_empty(),
            "{lang}: an interpreter that answered must list something — an empty manifest \
             would hash the same as a different empty one and report a false match"
        );
        for (name, version) in listed {
            assert!(
                version.is_string(),
                "{lang}: {name} has no version, which is the whole thing being recorded"
            );
        }
    }
}

/// `doctor` on a directory that is not there refuses, rather than answering about another.
///
/// **The defect (Fable audit FA29).** Interpreter resolution walks UP from the given
/// directory looking for a `.venv`, so a typo'd path reported on the nearest ancestor's
/// environment (in the worst case `/`) and exited 0: the one exit code a setup script reads
/// as "this project is ready to run code cells". `build` has always refused a missing path.
#[test]
fn doctor_refuses_a_directory_that_does_not_exist() {
    let base = TempDir::new();
    let missing = base.join("absent");

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .arg("doctor")
        .arg(&missing)
        .output()
        .expect("run doctor");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "a missing project directory must not exit 0: {err}"
    );
    assert!(
        err.contains("cannot read"),
        "the refusal names the path it could not read: {err}"
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).is_empty(),
        "and reports on nothing"
    );
}

// ---------------------------------------------------------------------------------------
// the argument grammar
// ---------------------------------------------------------------------------------------

/// Every verb reads its argv by the one grammar, `serve::parse_args` (pinned on a stand-in
/// verb in `serve::argv_tests`), so each row fails the same way through its own front door:
/// a typo'd flag names the verb's nearest one, a token with a leading dash is a flag and
/// never a path, one positional too many is named, and a flag's value comes after `=` or
/// from the next token but never from another flag. A refused run writes nothing.
#[test]
fn every_verb_reads_its_argv_by_the_shared_grammar() {
    let src = TempDir::new();
    let doc = src.join("doc.tmd");
    fs::write(&doc, "---\ntitle: Doc\n---\n\nProse.\n").unwrap();
    let doc = doc.to_str().unwrap();
    let bad_format = "--format expects human or json (got yaml)";
    let rows: &[(&[&str], &str)] = &[
        (&["build", doc, "--stict"], "did you mean `--strict`"),
        (
            &["build", doc, "--check-only", "--formt", "json"],
            "did you mean `--format`",
        ),
        (&["preview", doc, "--noexec"], "did you mean `--no-exec`"),
        (&["doctor", "--jsonn"], "did you mean `--json`"),
        (&["build", doc, "-o", "out.html"], "unknown flag `-o`"),
        (&["preview", "-o", doc], "unknown flag `-o`"),
        (&["doctor", "-jsn"], "unknown flag `-jsn`"),
        (&["init", "-o"], "unknown flag `-o`"),
        (
            &["build", doc, "out.html", "extra.html"],
            "unexpected argument `extra.html`",
        ),
        (
            &["preview", doc, "4400", "extra"],
            "unexpected argument `extra`",
        ),
        (&["doctor", "a", "b"], "unexpected argument `b`"),
        (&["init", "a", "b"], "unexpected argument `b`"),
        (&["build", doc, "--out"], "--out requires a directory value"),
        (
            &["build", doc, "--out", "-o"],
            "--out requires a directory value",
        ),
        (
            &["build", doc, "--out="],
            "--out requires a directory value",
        ),
        (&["build", doc, "--format", "yaml"], bad_format),
        (&["build", doc, "--format=yaml"], bad_format),
        (&["doctor", "--format=yaml"], bad_format),
        (&["preview", doc, "--port="], "--port needs a value"),
    ];
    for (args, needle) in rows {
        let line = args.join(" ");
        let cwd = TempDir::new();
        let out = taliesin()
            .args(*args)
            .current_dir(&cwd)
            .output()
            .expect("run taliesin");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "`{line}` must fail: {err}");
        assert!(err.contains(needle), "`{line}` must say `{needle}`: {err}");
        assert_eq!(
            fs::read_dir(&cwd).unwrap().count(),
            0,
            "`{line}` wrote into its working directory"
        );
        assert_eq!(
            fs::read_dir(&src).unwrap().count(),
            1,
            "`{line}` wrote beside its document"
        );
    }
}

// ---------------------------------------------------------------------------------------
// a mistyped input path
// ---------------------------------------------------------------------------------------
//
// A mistyped input path gets a "did you mean" at every front door that takes one.
//
// `cannot read notes.tdm: No such file or directory (os error 2)` is the first thing a new
// user sees when they transpose two characters, and it told them nothing they did not
// already know — while `closest` had been suggesting subcommands and front-matter keys in
// the same binary for months.
//
// Kernel-free and network-free: nothing here gets far enough to execute anything.

/// Every front door whose first positional is a single `.tmd` file *and* which routes a
/// missing one through `lint::cannot_read`. Kept as a list because an integration test
/// cannot reach the bin crate's `COMMANDS`; the floor below is what stops the list quietly
/// shrinking to one.
///
/// **Two invocations of `build`, not two verbs, and that is not padding.** A writing build
/// reaches `cannot_read` from `cmd_build`'s own `read_to_string`; `--check-only` reaches it
/// from `lint::collect_diagnostics`, a different call site that the retired `check` verb used
/// to own. Wave 5 removed `render`, `blocks` and `symbols`, wave 2 removed `read` and `map`,
/// and wave 9 retired `check` into the flag below. `preview` answered a missing document
/// with its own "no document at" and no suggestion until 2026-09-24 (audit leads, cli.rs:333);
/// it refuses before binding a port, so the port it names is never used.
const FILE_COMMANDS: &[&[&str]] = &[
    &["build"],
    &["build", "--check-only"],
    &["preview", "--port", "4399"],
];

#[test]
fn every_file_front_door_suggests_the_near_miss() {
    let dir = TempDir::new();
    fs::write(dir.join("intro.tmd"), "---\ntitle: T\n---\n\nHi.\n").unwrap();

    assert!(
        FILE_COMMANDS.len() >= 3,
        "the list of front doors under test must not silently shrink"
    );
    for argv in FILE_COMMANDS {
        let cmd = argv.join(" ");
        let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
            .current_dir(&dir)
            .args(*argv)
            // A transposed extension: distance 2 from the real `intro.tmd`.
            .arg("intro.tdm")
            .output()
            .expect("run taliesin");
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            !out.status.success(),
            "`{cmd}` on a missing file must still fail: {combined}"
        );
        assert!(
            combined.contains("did you mean `intro.tmd`"),
            "`{cmd}` should suggest the near-miss sibling, got:\n{combined}"
        );
    }

    // A name with no near miss gets no guess: a confidently wrong suggestion is worse than
    // the bare error it replaced.
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .current_dir(&dir)
        .args(["build", "completely-unrelated.tmd", "--check-only"])
        .output()
        .expect("run taliesin");
    let combined = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        !combined.contains("did you mean"),
        "nothing is within edit distance 2, so nothing is offered:\n{combined}"
    );
}
