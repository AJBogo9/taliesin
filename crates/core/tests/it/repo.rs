//! Checks on the repository itself rather than on a render: the gate script, the licence
//! files, the retired names, the corpus README, the README's feature list, and two server
//! source scans (the retried kernel start, the LSP line-split ban).

use crate::support::{corpus_dir, read, repo_root};
use std::fs;
use std::path::{Path, PathBuf};

// `tools/gates.sh` is the one committed script that runs every gate, and its whole value
// is that a green run means every gate *ran*. Two things can silently hollow it out, and
// neither is visible from inside the script:
//
// 1. A new `TALIESIN_REQUIRE_*` gate is added to the Rust sources and nobody arms it in
//    the script, so that gate skips on every run of the script that exists to stop skips.
// 2. A canary test is renamed. The script greps for `test <name> ... ok`; a renamed
//    canary makes that grep fail, which is loud — but only if someone runs the script.
//    Worse, a canary *deleted* along with its coverage leaves the script asserting on a
//    name that will never appear, and the failure reads as a tooling bug.
//
// So derive both lists from the tree rather than from memory: every REQUIRE variable the
// sources read must be set in the script, and every canary the script names must still
// exist as a function.

/// Every `.rs` file under `crates/`, so the scan follows the tree instead of a
/// hand-maintained file list (the shape that let `deny.toml`'s second false CI claim
/// survive its own gate).
fn rust_sources() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                // `target/` holds generated copies of the same sources.
                if p.file_name().is_some_and(|n| n == "target") {
                    continue;
                }
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&repo_root().join("crates"), &mut out);
    assert!(!out.is_empty(), "found no Rust sources under crates/");
    out
}

#[test]
fn the_gate_script_exists_and_is_executable() {
    let p = repo_root().join("tools/gates.sh");
    assert!(p.is_file(), "tools/gates.sh is missing");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&p).unwrap().permissions().mode();
        assert!(
            mode & 0o111 != 0,
            "tools/gates.sh is not executable (mode {mode:o}); a documented `./tools/gates.sh` \
             that needs `bash tools/gates.sh` is a first-contact papercut"
        );
    }
}

/// Every interpreter gate the Rust sources read is armed by the script. A gate the script
/// does not set is a gate that skips, which is the exact failure this script exists to
/// make impossible.
#[test]
fn the_gate_script_arms_every_require_gate_in_the_tree() {
    let script = read("tools/gates.sh");

    let mut found: Vec<String> = Vec::new();
    for path in rust_sources() {
        let text = std::fs::read_to_string(&path).unwrap();
        let mut rest = text.as_str();
        while let Some(i) = rest.find("TALIESIN_REQUIRE_") {
            let tail = &rest[i..];
            let end = tail
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(tail.len());
            let name = tail[..end].to_string();
            // Doc comments say `TALIESIN_REQUIRE_*` to mean "the family"; that bare prefix
            // is a mention, not a gate.
            if name.len() > "TALIESIN_REQUIRE_".len() && !found.contains(&name) {
                found.push(name);
            }
            rest = &tail[end..];
        }
    }
    found.sort();

    // A tree with no REQUIRE gates would make the loop below vacuous, and this test would
    // pass while proving nothing. Two of them, since 2026-08-08: the R gate went with the
    // `{r}` cell language and the Chrome gate with the headless-browser test driver, and
    // neither has anything left in the tree to arm. This floor is a vacuous-run guard, not
    // a target — it only ever moves DOWN when a runtime leaves.
    //
    // **Do not name a retired gate in full here.** The scan above reads raw source text,
    // so writing its variable name in a comment in this very file puts it straight back
    // into `found` and fails the loop below on a gate that no longer exists.
    assert!(
        found.len() >= 2,
        "expected at least the two known interpreter gates (python, node), found {found:?}"
    );

    for var in &found {
        assert!(
            script.contains(&format!("{var}=1")),
            "`{var}` gates a test in the tree but tools/gates.sh never sets it, so that \
             gate skips on the one run that is supposed to prove nothing skipped. \
             Gates found in the tree: {found:?}"
        );
    }
}

/// Every canary the script names still exists. The script's proof that (say) the Python
/// kernel ran is `grep 'test kernel_executes_state_errors_and_interrupts_runaway_cell ...
/// ok'`; rename that test and the proof becomes an assertion about a name nothing emits.
#[test]
fn every_canary_the_gate_script_names_still_exists() {
    let script = read("tools/gates.sh");

    let canaries: Vec<String> = script
        .lines()
        .filter_map(|l| l.strip_prefix("CANARY_"))
        .filter_map(|l| l.split_once('='))
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
        .collect();

    assert_eq!(
        canaries.len(),
        2,
        "expected one canary per interpreter gate, and the gate script now needs exactly two \
         external runtimes: python and node. Every canary that has ever been dropped was \
         dropped because the ONLY thing it proved went away, never because another canary \
         was made to cover for it — a canary repointed at a surviving test would leave two \
         proving the same thing and one capability proving nothing. Wave 6 dropped the last \
         two on that rule at once. `CANARY_R` proved an IRkernel executed and kept state; \
         `{{r}}` was withdrawn, so nothing inherits it and there is no second kernel language \
         for it to stand for. `CANARY_REACTIVE` was the sole surviving proof that Chrome ran \
         at all, and it went with `reactive_browser.rs`, the `headless-js` feature and the \
         `chromiumoxide` dependency — after which the tree has no browser-driving test to \
         repoint it at, which is the whole reason it is dropped rather than moved. The print \
         track's pagination was the fifth until Wave 4 cut the PDF track: it drove paged.js \
         through CDP and nothing else did. The `#| trace: true` settrace harness was the \
         sixth until Wave 3 cut debug mode: it was independent of the plain python-kernel \
         canary (that one proves a kernel runs, this one proved the harness runs inside it), \
         so nothing inherits it and the python gate is unchanged — `CANARY_KERNEL` still \
         fails when ipykernel is missing. `read --run`'s headless-`{{js}}` observation was \
         chrome's own canary until Wave 2 cut the machine-facing verbs. The math hover's \
         browser render was the eleventh until Wave 4.1 cut the rasterizer, the figure \
         lightbox's was the tenth until the visual minimalism pass deleted it, and the \
         `{{pyodide}}` runtime's plus its two cargo-feature guards were the seventh through \
         ninth until that language was withdrawn, got {canaries:?}"
    );

    let sources: Vec<String> = rust_sources()
        .iter()
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();

    for canary in &canaries {
        let needle = format!("fn {canary}(");
        assert!(
            sources.iter().any(|s| s.contains(&needle)),
            "tools/gates.sh asserts the canary `{canary}` reports ok, but no `{needle}` \
             exists in the tree — it was renamed or deleted, and the script now proves \
             nothing about the interpreter it stands for"
        );
    }
}

// Item 101. Every page Taliesin builds contains verbatim copies of Taliesin's own
// AGPL-licensed CSS and JavaScript — that is what makes a built page work offline — so
// without an explicit grant a user could reasonably read every page they publish as an
// AGPL work. The remedy is the Taliesin Output Exception, an additional permission under
// AGPL section 7 (the instrument GCC uses so that compiling with GCC does not make your
// program GPL).
//
// A licensing position is worth exactly as much as its discoverability, and it is the kind
// of prose that rots silently: nothing else in the tree fails when a README paragraph is
// rewritten. So the position is pinned here in the licence file, plus the premise it
// rests on.
//
// **The first published page fixes the answer in the wild**, which is why this gate exists
// before publication rather than after.

/// Read a prose file with runs of whitespace collapsed to single spaces.
///
/// A needle asserted against hard-wrapped Markdown is a pin that fails on a reflow rather
/// than on a meaning change — the most annoying kind of false alarm, and the one that
/// teaches people to delete the test. Every prose assertion here goes through this.
fn read_unwrapped(rel: &str) -> String {
    read(rel).split_whitespace().collect::<Vec<_>>().join(" ")
}

const EXCEPTION: &str = "LICENSE-OUTPUT-EXCEPTION.md";

#[test]
fn the_output_exception_exists_and_grants_what_it_claims() {
    let text = read_unwrapped(EXCEPTION);
    // The legal instrument. Without this line it is a statement of intent, not a grant.
    assert!(
        text.contains("Additional permission under GNU AGPL version 3 section 7"),
        "the exception must invoke AGPL s7, which is what makes it operative"
    );
    // The four promises it makes. Each is load-bearing for a different anxiety the finding
    // named: copyleft reach, attribution burden, s13 exposure, and whether the route you used
    // to produce the page matters.
    for needle in [
        "under terms of your choice",
        "No notice is required in your output",
        "does not, by itself, engage AGPL section 13",
        // The verb list narrowed on 2026-08-10: `render` is retired and `publish` was never
        // a command, so the instrument was naming two routes a reader cannot take. This
        // needle is what held the falsehood in place, which is why the document and the
        // needle move together or not at all.
        "`build` or `preview`",
    ] {
        assert!(
            text.contains(needle),
            "the exception must still promise {needle:?}"
        );
    }
    // The limit. An exception that swallowed the AGPL would give away the thing the licence
    // was chosen to protect, so the carve-out has to stay carved.
    assert!(
        text.contains("It grants nothing in respect of Taliesin itself"),
        "the exception must NOT extend to conveying Taliesin itself"
    );
    assert!(
        text.contains("section 13 included"),
        "running a modified Taliesin as a service must still trigger s13"
    );
}

#[test]
fn the_vendored_notice_points_at_the_exception() {
    // `assets/js/LICENSES.md` is the file a careful reader lands on when they ask what the
    // scripts in a built page are licensed as. It used to answer only for the *vendored*
    // bundles, which is the gap that left item 101 open after that file was added.
    let notices = read_unwrapped("crates/core/assets/js/LICENSES.md");
    assert!(
        notices.contains("LICENSE-OUTPUT-EXCEPTION.md"),
        "the asset notice must point at the exception, not only at the root LICENSE"
    );
}

#[test]
fn the_exceptions_premise_still_holds() {
    // The exception exists because Taliesin's OWN runtime is copied into every built page.
    // If that ever stopped being true the document would be harmless but misleading, and if
    // it is still true the grant is doing real work. Assert the mechanism directly rather
    // than trusting the prose: `include_str!` of a first-party asset is the thing that makes
    // a user's page contain AGPL material.
    let render = read("crates/core/src/render/mod.rs");
    for asset in ["assets/css/base.css", "assets/js/tali-js.js"] {
        assert!(
            render.contains(&format!("include_str!(\"../../{asset}\")")),
            "{asset} is no longer inlined into built pages -- re-check whether the Output \
             Exception still describes what ships, then update it rather than this test"
        );
    }
}

#[test]
fn no_first_party_asset_smuggles_a_licence_header_into_every_page() {
    // The deliberate flip side of the exception: because these files are copied verbatim
    // into every page, a per-file licence header would add roughly a kilobyte to each page
    // to assert a licence the exception exists to disclaim. The notice lives in
    // `LICENSES.md` instead, where it costs a reader nothing. This is the same reader-cost
    // discipline that keeps every page light.
    let dir = repo_root().join("crates/core/assets");
    let mut checked = 0;
    for sub in ["css", "js", "js/code-enhance"] {
        let Ok(entries) = std::fs::read_dir(dir.join(sub)) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // Vendored bundles keep their upstream headers; that is a requirement of THEIR
            // licences, not ours.
            if name.ends_with(".min.js") || !is_asset(&p) {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            let head: String = text.chars().take(400).collect();
            assert!(
                !head.contains("SPDX-License-Identifier") && !head.contains("GNU Affero"),
                "{name} carries a licence header, which ships in every built page. \
                 Put the notice in assets/js/LICENSES.md instead."
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 10,
        "expected to scan the first-party asset payload, only saw {checked} files -- \
         this test passes vacuously if the walk stops finding them"
    );
}

fn is_asset(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()),
        Some("css") | Some("js")
    )
}

/// taliesin's OWN (AGPL-3.0) bundled scripts. Everything else in `assets/js/` is a
/// vendored third party that MUST be attributed by filename in THIRD_PARTY.md.
/// Adding a new vendored lib without documenting it fails `vendored_js_is_attributed`.
// (code-enhance.js is now authored as per-feature fragments under the
// `code-enhance/` subdirectory, which the non-recursive read_dir below skips.)
const OWN_JS: &[&str] = &["tali-js.js", "hover-prefetch.js"];

fn third_party_md() -> String {
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(core.join("../../THIRD_PARTY.md"))
        .expect("THIRD_PARTY.md should exist at the repo root")
}

#[test]
fn vendored_js_is_attributed() {
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    let doc = third_party_md();
    let js_dir = core.join("assets/js");
    // Every name in OWN_JS must still be a file. An entry is an EXEMPTION from the
    // attribution assertion below, so once the script it named is deleted the entry becomes
    // a filename a future vendored bundle could arrive under and be waved through with no
    // THIRD_PARTY.md row. That is not hypothetical: a deleted script's name was left here
    // after wave 5, and three more after wave 7 — inert each time, and inert is one `git mv`
    // away from a licence hole. Stat each name directly rather than intersecting with the
    // walk below, so a future non-`.js` entry cannot pass silently.
    for own in OWN_JS {
        assert!(
            js_dir.join(own).is_file(),
            "OWN_JS names `{own}`, which no longer exists in assets/js. An entry for a \
             deleted script is a filename a future vendored bundle could be silently \
             exempted from attribution under -- delete it with the script."
        );
    }
    for entry in std::fs::read_dir(&js_dir).expect("assets/js should exist") {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        if !name.ends_with(".js") || OWN_JS.contains(&name.as_str()) {
            continue;
        }
        assert!(
            doc.contains(&name),
            "vendored asset `{name}` is not attributed in THIRD_PARTY.md \
             (document it, or add it to OWN_JS if it is taliesin's own)"
        );
    }
}

#[test]
fn removed_deps_are_not_listed() {
    let doc = third_party_md();
    // `Pyodide` covers the whole withdrawn stack: the vendored CPython/WASM runtime went
    // with it, and so did NumPy's wheel and the CPython build inside it. Listing all three
    // keeps a half-reverted re-vendor (bytes back, attribution stale, or the reverse) red.
    // `paged.js` went with the print track on 2026-08-08; its bundle, its version gate and
    // its verbatim MIT notice in `assets/js/LICENSES.md` went in the same commit, so a
    // stale row here would attribute a library this repository no longer redistributes.
    // `PowerShell` is the vendored `.sublime-syntax` grammar, deleted 2026-08-09 with the
    // whole `assets/syntaxes/` directory. It is the one entry here that was never a
    // *dependency*: it was redistributed source, so a stale row would be a licence claim
    // about bytes this binary no longer carries. `Mermaid` went on 2026-12-04, with its
    // vendored bundle and its notice in `assets/js/LICENSES.md`.
    for gone in [
        "reveal.js",
        "highlight.js",
        "Pyodide",
        "NumPy",
        "CPython",
        "paged.js",
        "PowerShell",
        "Mermaid",
        "mermaid",
    ] {
        assert!(
            !doc.contains(gone),
            "THIRD_PARTY.md still lists removed dependency `{gone}`"
        );
    }
}

// The retired `q`-prefix brand is gone. This asserts it stays gone.
//
// Every other assertion in the suite is a string literal living in the same file as
// its emitter, so a rename moves both sides together and nothing fails (measured
// 2026-07-25: a blanket substitution over the tree built clean and changed the state
// of 5 of 1387 tests, 3 of them only block-id hash drift). That blindness is what
// let the half-finished rename sit in the tree for a month. This file is the backstop.
//
// `notes/` is deliberately exempt: it is the pre-rename record, and rewriting it would
// make a 2026-06 document claim it used names that did not exist yet.

/// The retired token, assembled at runtime so this file can hunt for it without
/// containing it as a literal (which would make the guard flag itself).
fn retired() -> String {
    format!("{}{}", "q", "md")
}

/// Directory NAMES never scanned, at any depth. These must match by basename, not by
/// path prefix: build output nests (`site/_site/`, `corpus/tech-blog/_site/`), and a root-anchored
/// check silently scans every nested copy — which is stale HTML emitted by whatever binary last
/// ran, so it reports the retired name forever and can never be fixed by editing source.
const SKIP_DIR_NAMES: &[&str] = &[
    ".git",
    "target",
    "_site",
    "_freeze",
    "node_modules",
    ".vscode-test",
    // Any gitignored scratch build. `tools/ui-audit/` owned the only one and went on
    // 2026-08-13, but this walk reads the FILESYSTEM rather than the index, so a working
    // copy that still has the harness's untracked `.work/` output (it is not small) would
    // fail this gate on captured HTML nobody ships. Deleting the tracked tool cannot
    // delete that, so the skip outlives it.
    ".work",
    // Gitignored Python kernel virtualenvs (`.venv-audit/` for local audits;
    // `.venv/` is what the interpreter resolver finds on its own). Skipped because
    // pip's base64 package metadata in `*.dist-info/RECORD` files produces false
    // positives matching the retired brand.
    ".venv-audit",
    ".venv",
];

/// Directories never scanned, matched as a path prefix from the repo root: the pre-rename
/// record and the gitignored local `.superpowers/` task-report archive (both describe the
/// rename as it happened).
///
/// `.claude/worktrees` is the same category — gitignored local scratch — but it earns its
/// own entry, because it is the one that exists to defend the *root-anchored* matching
/// above. A parallel session's worktree is a full second checkout, so it carries its own
/// `notes/`; `notes` is listed here and still would not cover
/// `.claude/worktrees/<branch>/notes/`. Without this, any session that opens a worktree turns
/// the guard red in **every other** session's tree, over files that are neither tracked nor
/// theirs to edit.
const SKIP_PATHS: &[&str] = &["notes", ".superpowers", ".claude/worktrees"];

/// Is this one occurrence of the retired token a legitimately-retired NAME rather than
/// a reintroduction?
///
/// Exemptions are decided **per occurrence, with boundaries** — not by stripping
/// substrings, and not by allowlisting whole files. Two reasons:
///
/// - A whole-file allowlist would have blinded the guard to future additions in
///   `serve/mod.rs` and `site/links.rs`, two of the largest files in the tree.
/// - A naive `line.replace(".<tok>", "")` looks equivalent and is not: it also eats the
///   `.` in `window.<tok>Js`, so a reintroduced global goes unreported. That exact
///   false negative was caught by `the_guard_detects_a_reintroduction` while writing
///   this, which is why the boundary check below is spelled out rather than inlined.
fn occurrence_is_exempt(lower: &str, at: usize, q: &str) -> bool {
    let bytes = lower.as_bytes();
    let before = at.checked_sub(1).map(|i| bytes[i]);
    let after = bytes.get(at + q.len()).copied();
    let is_word =
        |c: Option<u8>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');

    // The retired SOURCE EXTENSION (`.<tok>`). The renderer stopped accepting it in the
    // .tmd-only break and several tests assert exactly that ("a stray one is invisible
    // to the walker"), so they must be able to name it. Requires a real extension
    // boundary after it, so `window.<tok>Js` is NOT exempt.
    if before == Some(b'.') && !is_word(after) {
        return true;
    }
    // The same extension as a bare quoted `is_source_ext` argument (`crates/core/src/ext.rs`).
    if before == Some(b'"') && after == Some(b'"') {
        return true;
    }
    // The retired PRODUCT BRAND (`<tok>-fast` / `<tok>fast`).
    // `editor/vscode/src/test/manifest.test.ts` guards against it returning to the
    // manifest (it shipped once as the default binary path), and `corpus/README.md`
    // names `<brand>-testbed`, a real sibling repo on disk.
    let rest = &lower[at + q.len()..];
    if rest.starts_with("-fast") || rest.starts_with("fast") {
        return true;
    }
    // ENCODING NOISE inside a `data:…;base64,` payload. The alphabet is
    // [A-Za-z0-9+/=], so a long enough run eventually spells any three-letter token,
    // here in a first-party text file (the gallery's SVG thumbnails inline their webp
    // captures this way), which no file-level skip may allowlist. Bounded per
    // occurrence: the run must be unbroken base64 back to the marker itself, so a
    // reintroduction in the MIME type (`data:application/<tok>-js;base64,…`) still
    // offends.
    if in_base64_payload(lower, at) {
        return true;
    }
    false
}

/// Is the occurrence at `at` inside the payload of a `data:…;base64,` URI — i.e. does
/// walking left over base64-alphabet bytes land exactly on the `;base64,` marker?
fn in_base64_payload(lower: &str, at: usize) -> bool {
    let bytes = lower.as_bytes();
    let is_b64 = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=');
    let mut i = at;
    while i > 0 && is_b64(bytes[i - 1]) {
        i -= 1;
    }
    lower[..i].ends_with(";base64,")
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let rel = p
            .strip_prefix(root)
            .unwrap_or(&p)
            .to_string_lossy()
            .replace('\\', "/");
        if SKIP_PATHS
            .iter()
            .any(|s| rel == *s || rel.starts_with(&format!("{s}/")))
        {
            continue;
        }
        if p.is_dir() {
            let base = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            if SKIP_DIR_NAMES.contains(&base.as_str()) {
                continue;
            }
            walk(&p, root, out);
        } else {
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            // Vendored minified bundles are not ours to edit.
            if name.ends_with(".min.js") || name == "package-lock.json" {
                continue;
            }
            out.push(p);
        }
    }
}

/// Does this line carry at least one occurrence that is NOT a legitimately-retired name?
/// Case-insensitive: the brand appeared as `Qmd*` and `<tok>Fast` as well as lowercase.
fn line_offends(line: &str, q: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(off) = lower[from..].find(q) {
        let at = from + off;
        if !occurrence_is_exempt(&lower, at, q) {
            return true;
        }
        from = at + q.len();
    }
    false
}

#[test]
fn the_retired_brand_stays_retired() {
    let q = retired();
    let root = repo_root().canonicalize().expect("repo root");
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    files.sort();
    assert!(
        files.len() > 100,
        "the walker found only {} files; check SKIP_DIR_NAMES/SKIP_PATHS",
        files.len()
    );

    // The repo-relative path, not the file name: `repo.rs` is not a unique name.
    let this_file = file!();

    let mut offenders = Vec::new();
    for f in &files {
        let rel = f
            .strip_prefix(&root)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        // This file documents what it bans, so it necessarily spells it out.
        if rel == this_file {
            continue;
        }
        // Binaries (fonts, images) fail the utf8 read and are skipped, which also keeps
        // base64-looking payloads from producing incidental hits.
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if line_offends(line, &q) {
                offenders.push(format!("{rel}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "the retired `{q}` brand is gone; use `tali`. {} occurrence(s):\n{}\n\n\
         If one of these legitimately names something retired (the old source \
         extension, the old product brand), add the exact spelling to \
         `exempt_spellings()` with a reason. Do not widen it to a bare `{q}`.",
        offenders.len(),
        offenders.join("\n")
    );
}

/// The guard must be able to *fail*. A scanner that silently matches nothing (a broken
/// walker, an over-broad exemption) would pass forever and pin the very half-done state
/// this file exists to prevent.
#[test]
fn the_guard_detects_a_reintroduction() {
    let q = retired();
    // Realistic reintroductions, one per family this purge touched.
    for bad in [
        format!("<div data-{q}-out>"),
        format!("window.{q}Js = window.taliJs;"),
        format!("localStorage.getItem('{q}-theme')"),
        format!("application/{q}-js"),
        format!("_{q}_render(fig)"),
        format!("id=\"{q}-title-block\""),
        // A retired MIME type stays flagged even beside a base64 marker: the hit sits
        // before `;base64,`, outside the payload the exemption covers.
        format!("src=\"data:application/{q}-js;base64,aaaa\""),
    ] {
        assert!(
            line_offends(&bad, &q),
            "the guard failed to flag a reintroduction: {bad}"
        );
    }

    // And the exemptions must still let the legitimately-retired names through.
    for ok in [
        format!("assert!(!is_source_path(Path::new(\"a/b/index.{q}\")));"),
        format!("if (/{q}-fast|{q}Fast/i.test(line))"),
        format!("lives in the separate `{q}-fast-testbed` repo, not here."),
        format!("href=\"data:image/webp;base64,uklgr{q}jjaabx\""),
    ] {
        assert!(
            !line_offends(&ok, &q),
            "an exempt spelling was wrongly flagged: {ok}"
        );
    }

    // The walker must actually reach source files.
    let root = repo_root().canonicalize().expect("repo root");
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    assert!(
        files.iter().any(|f| f.ends_with("crates/core/src/lib.rs")),
        "the walker never reached crates/core/src/lib.rs"
    );
    assert!(
        !files
            .iter()
            .any(|f| f.to_string_lossy().contains("/notes/")),
        "the pre-rename record must stay out of the scan"
    );
}

/// Inverse search moved to Ctrl/Cmd-click on 2026-07-28; the modifier it used before is
/// retired. This asserts the old spelling stays gone.
///
/// Same rationale as the brand guard above: every other assertion for this gesture is a
/// string literal sitting beside its emitter, so a half-finished rename fails nothing. The
/// stale spelling is worse than cosmetic here, because it teaches a gesture that no longer
/// works.
///
/// `altKey` is NOT hunted. It is a legitimate DOM property, and several "no modifier is
/// held" guards (`deck.js`, `code-enhance/07-keyboard.js`) must keep testing it. Only the
/// *names* of the retired gesture are hunted, which is also why this comment cannot spell
/// it.
#[test]
fn the_alt_click_gesture_stays_retired() {
    // Assembled at runtime for the same reason `retired()` is: a guard holding its own
    // needle as a literal reports itself and can never be satisfied.
    let alt = format!("{}{}", "a", "lt");
    let needles = [
        format!("tali-{alt}"),
        format!("{alt}-click"),
        format!("{alt}+click"),
        format!("{}{}", "option", "-click"),
    ];
    let root = repo_root();
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    let mut offenders = Vec::new();
    for path in &files {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            if needles.iter().any(|needle| lower.contains(needle.as_str())) {
                offenders.push(format!(
                    "{}:{}: {}",
                    path.strip_prefix(&root).unwrap_or(path).display(),
                    n + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "the retired gesture is still named in {} place(s):\n{}",
        offenders.len(),
        offenders.join("\n")
    );
}

/// **Which of these documents a person actually looks at.** Since 2026-08-19 the deploy
/// ships no corpus project at all: the gallery is a self-contained demo site
/// (`gallery/`), and the three former exhibits stayed behind as corpus goldens. What is
/// left to pin is the README's honesty about that: `tech-blog/` is the single
/// human-facing member (deliberately not deployed, so no script can derive it), and
/// every other entry is machine-checked. A row still saying `eye` sends the author to
/// read a fixture; a NEW corpus project with no row at all fails here too, which is the
/// drift this would otherwise grow.
#[test]
fn the_readme_marks_only_tech_blog_as_looked_at() {
    let readme = fs::read_to_string(corpus_dir().join("README.md")).unwrap();
    let rows: Vec<(String, String)> = readme
        .lines()
        .filter(|l| l.starts_with("| `"))
        .filter_map(|l| {
            let mut cells = l.trim_matches('|').split('|').map(str::trim);
            Some((cells.next()?.to_string(), cells.next()?.to_string()))
        })
        .collect();
    assert!(
        rows.len() > 15,
        "only {} document rows parsed out of corpus/README.md",
        rows.len()
    );

    // Every project directory and every loose document, from the tree rather than a list.
    let mut entries: Vec<String> = Vec::new();
    for e in fs::read_dir(corpus_dir()).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if p.is_dir() || name.ends_with(".tmd") {
            entries.push(name);
        }
    }
    entries.sort();

    for entry in &entries {
        let want = if entry == "tech-blog" {
            "eye"
        } else {
            "machine"
        };
        let token = if entry.ends_with(".tmd") {
            format!("`{entry}`")
        } else {
            format!("`{entry}/")
        };
        let matched: Vec<&(String, String)> = rows
            .iter()
            .filter(|(path, _)| path.contains(&token))
            .collect();
        assert!(
            !matched.is_empty(),
            "corpus/{entry} has no row in corpus/README.md's document table, so nothing \
             says whether a person is meant to look at it"
        );
        for (path, pass) in matched {
            assert_eq!(
                pass, want,
                "corpus/{entry} is marked `{pass}` in the row {path}, but only tech-blog/ \
                 is human-facing now that no corpus project is deployed"
            );
        }
    }
}

/// Constructs Taliesin no longer implements, which the README must not advertise.
///
/// **Why this is a pin and not a register.** Nothing user-facing reads this list; it
/// exists because the README's feature list is *prose*, and no structural gate reaches
/// prose. `the_reference_page_documents_every_known_key` walks `KNOWN_KEYS` into the
/// guide and would not have caught any entry below, because none of these constructs is
/// a front-matter key.
///
/// Every entry shipped in the README after its code was cut, which is the whole
/// argument for the file: a reader's first two minutes with the project are spent here,
/// and the project's own rule is that no claim about the tool ships without a committed
/// instrument.
const WITHDRAWN_README_PHRASES: &[(&str, &str)] = &[
    (
        "+ custom",
        "the `theme:` key was CUT 2026-08-17: both palettes always ship and the reader's \
         device selects one at paint, so there is no author theme control at all",
    ),
    (
        ".btn",
        "link attribute blocks `[text](url){.class}` were CUT in 093d8b0c, so there is no \
         way to attribute a link and no `.btn` class to attach",
    ),
    (
        "low contrast",
        "contrast checking only ever ran in the client-side a11y scanner (447d7dd2), which \
         was deleted 2026-08-15 (f1371e0e); the server-side validator in \
         `diagnostics/a11y.rs` documents body-text contrast as intentionally out of scope, \
         since it needs computed CSS rather than a static block-model fact",
    ),
];

#[test]
fn the_readme_does_not_advertise_withdrawn_constructs() {
    let path = repo_root().join("README.md");
    let src = std::fs::read_to_string(&path).unwrap();
    let found: Vec<String> = WITHDRAWN_README_PHRASES
        .iter()
        .filter(|(phrase, _)| src.contains(phrase))
        .map(|(phrase, why)| format!("{phrase:?}: {why}"))
        .collect();
    assert!(
        found.is_empty(),
        "README.md advertises constructs the tool no longer implements:\n  {}",
        found.join("\n  ")
    );
}

// Every cold kernel start goes through `Kernel::start_with_retry`, never the raw
// `Kernel::start`. Two kernels starting at once can be handed the same peeked port, and
// the retry that survives it once lived in each caller, so a caller that forgot it
// inherited the race. A source scan rather than a behavioural test, because the race
// reproduces about once in 13 parallel runs and a behavioural test would be the flake.

/// The server crate's `.rs` sources.
fn server_sources() -> Vec<PathBuf> {
    let src = repo_root().join("crates/server/src");
    let files: Vec<PathBuf> = rust_sources()
        .into_iter()
        .filter(|p| p.starts_with(&src))
        .collect();
    assert!(!files.is_empty(), "found no server sources to scan");
    files
}

#[test]
fn no_caller_reaches_the_un_retried_kernel_start() {
    let src = repo_root().join("crates/server/src");
    let mut offenders = Vec::new();
    for file in server_sources() {
        let text = fs::read_to_string(&file).expect("read a server source file");
        for (i, line) in text.lines().enumerate() {
            if line.contains("Kernel::start(") {
                let rel = file.strip_prefix(&src).unwrap_or(&file).display();
                offenders.push(format!("{rel}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    assert_eq!(
        offenders.len(),
        1,
        "`Kernel::start(` must be called only inside `Kernel::start_with_retry`; every \
         other caller inherits the peeked-port race. Offending sites:\n  {}",
        offenders.join("\n  ")
    );
    assert!(
        offenders[0].starts_with("kernel.rs"),
        "the one permitted `Kernel::start(` is the one inside `start_with_retry` in \
         kernel.rs; found it at {}",
        offenders[0]
    );
}

// `lsp_pos::lines` is the one allowed way to split a buffer in the LSP: CommonMark ends a
// line at a lone carriage return too, so a newline split desyncs every index after the
// first stray CR. Five such sites re-entered production code in 2026 with every gate
// green, so the ban scans each `lsp*.rs` file's production region (everything before its
// `mod tests`). `lsp_pos.rs` is exempt: it is the implementation the ban points to.

#[test]
fn no_lsp_production_code_splits_a_buffer_on_a_bare_newline() {
    // `str::lines` stops at `\n` and `\r\n` but not at a lone `\r`, so it is banned too.
    let needles = ["split('\\n')", "split(\"\\n\")", ".lines()"];
    let files: Vec<(String, String)> = server_sources()
        .into_iter()
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?.to_string();
            (name.starts_with("lsp") && name != "lsp_pos.rs")
                .then(|| (name, fs::read_to_string(&p).expect("read an lsp source")))
        })
        .collect();
    // known-positive control: the scan reads real production text that uses the helper
    assert!(
        files.iter().any(|(_, s)| s
            .split("mod tests")
            .next()
            .unwrap()
            .contains("lsp_pos::lines")),
        "control failed: no scanned production region references lsp_pos::lines"
    );
    for (name, src) in &files {
        let prod = src.split("mod tests").next().unwrap();
        for needle in &needles {
            assert!(
                !prod.contains(needle),
                "{name} production code splits a buffer on a bare newline (`{needle}`): \
                 route it through `lsp_pos::lines` instead"
            );
        }
    }
}
