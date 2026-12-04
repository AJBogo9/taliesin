//! How a build fails, run as the real binary (an `ExitCode` is opaque to a unit test): exit
//! codes with and without `--strict`, error severity on a plain build, and the
//! `--format json` diagnostics.

use crate::support::{TempDir, live_python, taliesin};
use std::collections::HashSet;
use std::fs;
use std::process::Command;

// ---------------------------------------------------------------------------------------
// exit codes and `--strict`
// ---------------------------------------------------------------------------------------
//
// Server-robustness CLI behaviors, exercised end-to-end through the real binary (the
// exit codes are `std::process::ExitCode`, opaque to a unit test, so these go through
// `CARGO_BIN_EXE_taliesin`):
//
// - a malformed `_site.yml` is a `--strict` build problem (a silently-degraded site must
//   not ship green); a *missing* `_site.yml` is a harder, unconditional failure (a
//   directory is refused as not a project regardless of `--strict` -- see
//   `project.rs`);
// - a page the site build could not read or write fails it unconditionally (the deploy
//   still holds the previous body, so exit 0 said "current" about a stale page);
// - an unknown `--flag` is a hard error with a did-you-mean (not silently dropped);
// - a value-less `--out` is a hard error (not a silent `<stem>.html` write).

#[test]
fn malformed_site_yml_fails_strict_build() {
    let dir = TempDir::new();
    // Unterminated double-quoted scalar -> serde_yaml parse error -> degraded default site.
    fs::write(dir.join("_site.yml"), "title: \"unterminated\nfoo: bar\n").unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nWelcome.\n").unwrap();
    let out = dir.join("_site");

    // Without --strict the build still WRITES the degraded site, but no longer exits 0:
    // since 2026-08-13 an unparseable YAML block fails unconditionally, because nothing in
    // it was read (no title, no nav, no `url:` and so no feed or sitemap) and the old exit
    // 0 was the one outcome CI reads as "fine". `--strict` is what escalates every *other*
    // problem; it is not what decides this one.
    let lenient = taliesin()
        .arg("build")
        .arg(&dir)
        .arg("--out")
        .arg(&out)
        .output()
        .expect("run lenient build");
    let lenient_err = String::from_utf8_lossy(&lenient.stderr);
    assert!(
        !lenient.status.success(),
        "an unparseable _site.yml fails with no --strict: {lenient_err}"
    );
    assert!(
        lenient_err.contains("not valid YAML"),
        "the malformed config is still reported: {lenient_err}"
    );
    assert!(
        out.join("index.html").exists(),
        "the degraded site is still written; only the exit code changes"
    );

    // With --strict the same malformed config must fail the build (non-zero exit).
    let strict = taliesin()
        .arg("build")
        .arg(&dir)
        .arg("--strict")
        .arg("--out")
        .arg(&out)
        .output()
        .expect("run strict build");
    let strict_err = String::from_utf8_lossy(&strict.stderr);
    assert!(
        !strict.status.success(),
        "a malformed _site.yml must fail --strict, stderr was:\n{strict_err}"
    );
    // Deliberately NOT the `--strict` tally: the unparseable-YAML failure takes precedence
    // and does not name the flag, because `--strict` neither caused this failure nor can
    // suppress it. Pointing at it here would read as "turn this off to make it pass".
    assert!(
        strict_err.contains("unparseable YAML block"),
        "the failure names the unparseable block, not --strict: {strict_err}"
    );
}

#[test]
fn a_page_the_site_build_cannot_write_fails_regardless_of_strict() {
    // A read-only output file is the ordinary shape of this: a deploy directory whose
    // permissions changed, a page checked out read-only, an ACL. The write fails, the
    // error prints -- and the build used to close with `built … 1 page` and exit 0 while
    // the sweep kept the page's URL, so the deploy still held the PREVIOUS body. That is
    // the one outcome CI reads as "the site is current". The single-doc path has always
    // returned FAILURE here; the two verbs disagreed.
    let dir = TempDir::new();
    let out = dir.join("_site");
    fs::write(dir.join("_site.yml"), "title: Probe\n").unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nFirst.\n").unwrap();

    let first = taliesin()
        .arg("build")
        .arg(&dir)
        .arg("--out")
        .arg(&out)
        .arg("--no-exec")
        .output()
        .expect("first build");
    assert!(first.status.success(), "the first build is clean");

    let page = out.join("index.html");
    let mut perms = fs::metadata(&page).unwrap().permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(0o444);
    }
    perms.set_readonly(true);
    fs::set_permissions(&page, perms).unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nSecond.\n").unwrap();

    for extra in [&[][..], &["--strict"][..]] {
        let res = taliesin()
            .arg("build")
            .arg(&dir)
            .arg("--out")
            .arg(&out)
            .arg("--no-exec")
            .args(extra)
            .output()
            .expect("rebuild over a read-only page");
        let err = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success(),
            "a page that could not be written must fail the build ({extra:?}): {err}"
        );
        assert!(
            err.contains("could not be read or written"),
            "the closing verdict names what happened ({extra:?}): {err}"
        );
    }
    assert!(
        fs::read_to_string(&page).unwrap().contains("First."),
        "and the stale body is what is still deployed, which is why exit 0 was a lie"
    );
}

#[test]
fn missing_site_yml_fails_regardless_of_strict() {
    // A bare directory of `.tmd` pages (no `_site.yml`) is no longer a legitimate build
    // target at all (see `project.rs`): the failure is unconditional, so
    // `--strict` is not what decides it -- a lenient build of the same directory fails
    // exactly the same way.
    let dir = TempDir::new();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nWelcome.\n").unwrap();
    let out = dir.join("_site");
    let res = taliesin()
        .arg("build")
        .arg(&dir)
        .arg("--strict")
        .arg("--out")
        .arg(&out)
        .output()
        .expect("run strict build");
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(
        !res.status.success(),
        "a missing _site.yml must fail even without --strict, stderr was:\n{err}"
    );
    assert!(err.contains("no _site.yml"), "names the reason: {err}");
}

#[test]
fn single_doc_malformed_front_matter_fails_strict() {
    // Batch 5: a single-doc `build` used to skip yaml_error(), so a typo'd `---` block
    // built clean and passed --strict. It must now be a --strict problem.
    let dir = TempDir::new();
    let doc = dir.join("post.tmd");
    // `bad: : x` is a YAML syntax error (a mapping value that is itself a bare colon).
    fs::write(&doc, "---\ntitle: OK\nbad: : x\n---\n\nProse.\n").unwrap();

    // Lenient: still WRITES the degraded page, but fails since 2026-08-13. Every key in an
    // unparseable block is dropped, so this page shipped without the `title:` it declares
    // -- and with a `bibliography:`/`listing:` silently gone -- having printed `built` and
    // exited 0. An author who never learns `--check-only` publishes that.
    let lenient = taliesin()
        .arg("build")
        .arg(&doc)
        .output()
        .expect("lenient build");
    let lenient_err = String::from_utf8_lossy(&lenient.stderr);
    assert!(
        !lenient.status.success(),
        "unparseable front matter fails with no --strict: {lenient_err}"
    );
    assert!(
        dir.join("post.html").exists(),
        "the degraded page is still written; only the exit code changes"
    );

    let strict = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--strict")
        .output()
        .expect("strict build");
    let err = String::from_utf8_lossy(&strict.stderr);
    assert!(
        !strict.status.success(),
        "malformed single-doc front-matter must fail --strict, stderr:\n{err}"
    );
}

#[test]
fn single_doc_embed_counts_toward_strict() {
    // Batch 7: an unresolved `{{< embed >}}` in a single-doc build warns (its target
    // isn't built beside the page), but the warning never counted toward `problems`, so
    // `--strict` passed green despite shipping a dead iframe. It must now fail --strict.
    let dir = TempDir::new();
    let doc = dir.join("post.tmd");
    fs::write(&doc, "---\ntitle: Post\n---\n\n{{< embed talk.tmd >}}\n").unwrap();

    // Lenient: still builds (the warning is non-fatal), exit 0.
    let lenient = taliesin()
        .arg("build")
        .arg(&doc)
        .output()
        .expect("lenient build");
    assert!(
        lenient.status.success(),
        "an embed warning without --strict still builds"
    );

    let strict = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--strict")
        .output()
        .expect("strict build");
    let err = String::from_utf8_lossy(&strict.stderr);
    assert!(
        !strict.status.success(),
        "an unresolved single-doc embed must fail --strict, stderr:\n{err}"
    );
    assert!(
        err.contains("--strict") && err.contains("problem"),
        "the strict failure names the problem count: {err}"
    );
}

#[test]
fn build_rejects_unknown_flag_with_suggestion() {
    let dir = TempDir::new();
    let doc = dir.join("post.tmd");
    fs::write(&doc, "---\ntitle: Post\n---\n\nProse.\n").unwrap();
    let res = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--stict") // typo for --strict
        .output()
        .expect("run build");
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(
        !res.status.success(),
        "an unknown flag must fail the build, stderr was:\n{err}"
    );
    assert!(
        err.contains("--stict") && err.contains("--strict"),
        "the error names the bad flag and suggests --strict: {err}"
    );
}

/// A project builds to a directory, so a second positional (the single-file `[out.html]`)
/// has nowhere to go. `build site out.html` built `site/_site/`, exit 0, and never
/// mentioned `out.html` (audit 2026-09-24, leads cluster 10).
#[test]
fn build_of_a_project_refuses_an_output_file() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nProse.\n").unwrap();
    let res = taliesin()
        .arg("build")
        .arg(&dir)
        .arg(dir.join("out.html"))
        .arg("--no-exec")
        .output()
        .expect("run build");
    let err = String::from_utf8_lossy(&res.stderr).into_owned();
    let built = dir.join("_site").exists();
    assert!(!res.status.success(), "must fail, stderr was:\n{err}");
    assert!(
        err.contains("out.html") && err.contains("--out"),
        "names the ignored argument and the flag that means an output directory: {err}"
    );
    assert!(!built, "a refused build writes nothing");
}

#[test]
fn build_rejects_value_less_out_flag() {
    let dir = TempDir::new();
    let doc = dir.join("post.tmd");
    fs::write(&doc, "---\ntitle: Post\n---\n\nProse.\n").unwrap();
    // `--out` at the end of args (no directory value): a hard error, not a silent
    // `<stem>.html` write.
    let res = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--out")
        .output()
        .expect("run build");
    let err = String::from_utf8_lossy(&res.stderr);
    let html = dir.join("post.html");
    let wrote_default = html.exists();
    assert!(
        !res.status.success(),
        "a value-less --out must fail, stderr was:\n{err}"
    );
    assert!(
        err.contains("--out") && err.contains("requires"),
        "the error explains --out needs a value: {err}"
    );
    assert!(
        !wrote_default,
        "a value-less --out must not silently write the default <stem>.html"
    );
}

#[test]
fn build_into_pdf_is_rejected() {
    // DX11: `build doc.tmd doc.pdf` used to write HTML bytes into `doc.pdf`, log `built
    // doc.pdf`, and exit 0 (the academic persona opens a "PDF" full of `<!DOCTYPE html>`).
    // It must now be a hard error that writes nothing and explains HTML-only + the fix.
    let dir = TempDir::new();
    let doc = dir.join("post.tmd");
    fs::write(&doc, "---\ntitle: Post\n---\n\nProse.\n").unwrap();
    let pdf = dir.join("post.pdf");
    let res = taliesin()
        .arg("build")
        .arg(&doc)
        .arg(&pdf)
        .output()
        .expect("run build");
    let err = String::from_utf8_lossy(&res.stderr);
    let wrote_pdf = pdf.exists();
    assert!(
        !res.status.success(),
        "a .pdf output target must fail the build, stderr was:\n{err}"
    );
    assert!(
        !wrote_pdf,
        "the rejected build must not write HTML bytes into the .pdf file"
    );
    assert!(
        err.contains(".pdf") && err.contains("HTML only"),
        "the error names the extension and states HTML-only: {err}"
    );
    assert!(
        err.contains("Print to PDF"),
        "the error names the browser's Print to PDF: {err}"
    );
    // HTML is the only output: the print/PDF track was cut on 2026-08-08, so the error must
    // not promise one.
    assert!(
        !err.contains("planned") && !err.contains("ROADMAP"),
        "the error promises a print track that was cut: {err}"
    );
}

#[test]
fn nonstrict_build_summarizes_problems() {
    // DX12: without `--strict`, a single-doc build with a problem (here a broken
    // cross-reference: a located warning that needs no kernel) still writes the page
    // and exits 0 — but the per-warning lines have already scrolled past. It must print
    // a closing tally naming the count + the flag that would have failed it, so the
    // silent degradation isn't shipped with a green, wordless exit.
    let dir = TempDir::new();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, "---\ntitle: Doc\n---\n\nSee @fig-nope for details.\n").unwrap();
    let res = taliesin()
        .arg("build")
        .arg(&doc)
        .output()
        .expect("lenient build");
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success(),
        "a non-strict build with problems still writes (exit 0): {err}"
    );
    // The per-warning line proves the problem was detected...
    assert!(
        err.contains("broken cross-reference"),
        "the broken cross-ref is reported: {err}"
    );
    // ...and DX12 adds the closing tally naming the count + `--strict`.
    assert!(
        err.contains("1 problem") && err.contains("--strict"),
        "a non-strict build names its problem count + --strict: {err}"
    );
}

#[test]
fn nonstrict_site_build_summarizes_problems() {
    // DX12, site path: a build that ships with problems must print the same closing tally
    // as the single-doc path, pointing at `--strict`, rather than a wordless green exit
    // after pages of scrolled-past warnings.
    //
    // The fixture is a *warning*-severity problem (a missing local image) and not the
    // malformed `_site.yml` it used to be: since 2026-08-13 an unparseable YAML block
    // fails unconditionally, so that fixture would exercise the failure path and this
    // assertion -- that a problem can ship green with a tally -- would test nothing.
    // `malformed_site_yml_fails_strict_build` covers the unparseable case.
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: Fine\n").unwrap();
    fs::write(
        dir.join("index.tmd"),
        "---\ntitle: Home\n---\n\n![a chart](missing.png)\n",
    )
    .unwrap();
    let out = dir.join("_site");
    let res = taliesin()
        .arg("build")
        .arg(&dir)
        .arg("--out")
        .arg(&out)
        .output()
        .expect("lenient site build");
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success(),
        "a non-strict site build with a degraded config still ships (exit 0): {err}"
    );
    assert!(
        err.contains("problem") && err.contains("--strict"),
        "a non-strict site build names its problem count + --strict: {err}"
    );
}

#[test]
fn the_lint_rejects_an_unknown_flag_with_a_suggestion() {
    let dir = TempDir::new();
    let doc = dir.join("post.tmd");
    fs::write(&doc, "---\ntitle: Post\n---\n\nProse.\n").unwrap();
    let res = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--check-only")
        .arg("--formt") // typo for --format
        .arg("json")
        .output()
        .expect("run the lint");
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(
        !res.status.success(),
        "an unknown flag must fail, stderr was:\n{err}"
    );
    assert!(
        err.contains("--formt") && err.contains("--format"),
        "the error names the bad flag and suggests --format: {err}"
    );
}

#[test]
fn preview_rejects_unknown_flag_with_suggestion() {
    let dir = TempDir::new();
    let doc = dir.join("post.tmd");
    fs::write(&doc, "---\ntitle: Post\n---\n\nProse.\n").unwrap();
    // A typo'd `--noexec` (for --no-exec) must fail fast, before the server binds a port,
    // and this one is not cosmetic: dropped silently, the preview would run every cell.
    let res = taliesin()
        .arg("preview")
        .arg(&doc)
        .arg("--noexec")
        .output()
        .expect("run preview");
    let err = String::from_utf8_lossy(&res.stderr);
    assert!(
        !res.status.success(),
        "an unknown preview flag must fail, stderr was:\n{err}"
    );
    assert!(
        err.contains("--noexec") && err.contains("--no-exec"),
        "the error names the bad flag and suggests --no-exec: {err}"
    );
}

/// The confidence gap: the static validators once ran only inside the `check` verb, so a
/// `build --strict` exited 0 while shipping a broken `<img>`. A green `--strict` reads as
/// "safe to ship", so it must fail on exactly what `--check-only` fails on. Both go through
/// `lint::page_static_diagnostics` now, and this is what keeps that true end to end.
#[test]
fn strict_build_fails_on_everything_the_lint_fails_on() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(
        dir.join("about.tmd"),
        "---\ntitle: About\n---\n\n## Team {#team}\n\nHi.\n",
    )
    .unwrap();
    // Five defects `build --strict` used to miss entirely or count without locating:
    // a duplicate heading id, a broken in-page anchor, a missing image, a link to a page
    // that does not exist, and an anchor that does not exist on a page that does.
    fs::write(
        dir.join("index.tmd"),
        "---\ntitle: Home\n---\n\n## A {#dup}\n\n## B {#dup}\n\n\
         See [anchor](#nope) and ![a missing chart](missing.png).\n\
         A [cross-page](ghost.tmd) link and a [bad anchor](about.tmd#nope).\n",
    )
    .unwrap();

    let out = dir.join("_out");
    let check = taliesin()
        .arg("build")
        .arg(&dir)
        .arg("--check-only")
        .output()
        .unwrap();
    assert!(!check.status.success(), "the lint must fail on this site");

    let strict = taliesin()
        .args(["build"])
        .arg(&dir)
        .arg("--out")
        .arg(&out)
        .arg("--strict")
        .output()
        .unwrap();
    assert!(
        !strict.status.success(),
        "build --strict must fail on what check fails on; stderr:\n{}",
        String::from_utf8_lossy(&strict.stderr)
    );

    // Every diagnostic the lint reports is reported by the build, located. The two surfaces
    // decorate the SAME located defect differently, in two ways:
    //   * the lint's linter line is `file:line: severity: message`, while `build --strict`
    //     logs it via `log::warn` as `warn  file:line: message` (the log level already
    //     conveys severity), so the `severity: ` insertion is stripped below;
    //   * the lint roots each path on the target as typed (here an absolute temp dir) so the
    //     path opens from wherever the command ran, while `build`'s log label is still
    //     project-relative. That divergence is why the target prefix comes off below.
    // The identity under test is the SET OF LOCATED DEFECTS, not how either spells a path.
    let prefix = format!("{}/", dir.display());
    let check_msgs: Vec<String> = String::from_utf8_lossy(&check.stderr)
        .lines()
        .filter(|l| l.contains(": error: ") || l.contains(": warning: "))
        .map(|l| {
            let l = l.trim();
            let (loc, rest) = l.split_once(": ").expect("a located finding line");
            let loc = loc.strip_prefix(&prefix).unwrap_or(loc);
            let msg = rest
                .strip_prefix("error: ")
                .or_else(|| rest.strip_prefix("warning: "))
                .unwrap_or(rest);
            format!("{loc}: {msg}")
        })
        .collect();
    assert_eq!(
        check_msgs.len(),
        5,
        "expected 5 findings, got {check_msgs:?}"
    );
    let build_err = String::from_utf8_lossy(&strict.stderr).to_string();
    for m in &check_msgs {
        assert!(
            build_err.contains(m.as_str()),
            "build --strict omitted `{m}`\nbuild stderr:\n{build_err}"
        );
    }

    // Without `--strict` the page is still written and the build succeeds: the lints warn,
    // they do not gate an ordinary build.
    let plain = taliesin()
        .args(["build"])
        .arg(&dir)
        .arg("--out")
        .arg(dir.join("_out2"))
        .output()
        .unwrap();
    assert!(plain.status.success(), "a plain build still succeeds");
    assert!(
        dir.join("_out2/index.html").is_file(),
        "and still writes the page"
    );
}

/// The same wiring on the single-document path, whose validator set differs by one rule
/// (`validate_local_links` runs standalone but not in a site, where a `.tmd` link rewrites
/// to `.html` and only the page registry knows the real url).
#[test]
fn strict_single_doc_build_fails_on_a_missing_image() {
    let dir = TempDir::new();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, "---\ntitle: T\n---\n\n![img](missing.png)\n").unwrap();

    let check = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--check-only")
        .output()
        .unwrap();
    assert!(!check.status.success());

    let strict = taliesin()
        .args(["build"])
        .arg(&doc)
        .arg(dir.join("out.html"))
        .arg("--strict")
        .output()
        .unwrap();
    assert!(
        !strict.status.success(),
        "single-doc --strict must fail on a missing image"
    );
    let err = String::from_utf8_lossy(&strict.stderr);
    assert!(err.contains("missing.png"), "names the asset: {err}");
    // Located to its line AND to a path a tool can open. This asserted `doc:5:` — the bare
    // `file_stem()` — which is what a single-doc build used to print and what no editor,
    // `vim +N`, or CI annotation resolves. The path the user passed is the label now.
    assert!(
        err.contains(&format!("{}:5:", doc.display())),
        "located to an openable path + line: {err}"
    );
    assert!(
        !err.contains("doc:5:"),
        "the bare-stem label must not come back: {err}"
    );
}

/// The `Scope::InSite` carve-out. An intra-site `[x](other.tmd)` link is legitimate: it
/// rewrites to `other.html` at build time. Running the single-doc link rule on site pages
/// would report every internal link as broken, so a correct site must build green.
#[test]
fn strict_site_build_does_not_flag_a_working_intra_site_link() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(
        dir.join("index.tmd"),
        "---\ntitle: Home\n---\n\n[About](about.tmd)\n",
    )
    .unwrap();
    fs::write(dir.join("about.tmd"), "---\ntitle: About\n---\n\nHi.\n").unwrap();

    let strict = taliesin()
        .args(["build"])
        .arg(&dir)
        .arg("--out")
        .arg(dir.join("_out"))
        .arg("--strict")
        .output()
        .unwrap();
    assert!(
        strict.status.success(),
        "a correct site must build green under --strict; stderr:\n{}",
        String::from_utf8_lossy(&strict.stderr)
    );
}

/// The audit's original reproduction, isolated: a site whose *only* defect is a missing
/// image. Nothing else fails it, so this is the test that actually pins the per-page
/// static-validator wiring (a broken cross-page link would fail the build by itself).
#[test]
fn strict_site_build_fails_on_a_missing_image_alone() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(
        dir.join("index.tmd"),
        "---\ntitle: Home\n---\n\n![missing](does-not-exist.png)\n",
    )
    .unwrap();

    let out = dir.join("_out");
    let strict = taliesin()
        .args(["build"])
        .arg(&dir)
        .arg("--out")
        .arg(&out)
        .arg("--strict")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&strict.stderr);
    assert!(
        !strict.status.success(),
        "build --strict shipped a broken <img> with exit 0; stderr:\n{err}"
    );
    assert!(err.contains("does-not-exist.png"), "names the asset: {err}");
    assert!(err.contains("index.tmd:5:"), "located to its line: {err}");
}

/// A `_site.yml` defect must fail `build --strict`, exactly as it fails `--check-only`. The
/// config's diagnostics used to be plain strings that only the lint turned into problems:
/// the writing build logged them as advice, so `--strict` exited 0 over a config defect
/// (audit 2026-09-24 NEW-B).
#[test]
fn a_config_defect_fails_a_strict_build() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: B\nfavicn: x.svg\n").unwrap();
    fs::write(dir.join("index.tmd"), "# Home\n\nBody.\n").unwrap();
    let strict = taliesin()
        .args(["build"])
        .arg(&dir)
        .arg("--out")
        .arg(dir.join("_out"))
        .arg("--strict")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&strict.stderr);
    assert!(
        !strict.status.success(),
        "a config defect must not build green under --strict:\n{err}"
    );
    assert!(err.contains("favicn"), "names the defect:\n{err}");
}

/// The single-file gate predicts the single-file build of the same argument: a cross-page
/// reference is dead in the one page `build <file>` writes, so `--check-only` on that file
/// reports it too. It used to lint the page as part of its project and pass, then the
/// build failed (audit 2026-09-24 B4, config-seam #6).
#[test]
fn the_single_file_gate_fails_what_the_single_file_build_fails() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(
        dir.join("other.tmd"),
        "---\ntitle: Other\n---\n\n![The other figure](other.png){#fig-other}\n\nBody.\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("posts")).unwrap();
    let page = dir.join("posts/p.tmd");
    fs::write(&page, "---\ntitle: P\n---\n\nSee @fig-other.\n").unwrap();

    let check = taliesin()
        .arg("build")
        .arg(&page)
        .args(["--check-only", "--strict"])
        .output()
        .unwrap();
    let build = taliesin()
        .arg("build")
        .arg(&page)
        .args(["--stdout", "--no-exec", "--strict"])
        .output()
        .unwrap();
    let (check_err, build_err) = (
        String::from_utf8_lossy(&check.stderr),
        String::from_utf8_lossy(&build.stderr),
    );
    assert!(
        !build.status.success() && build_err.contains("@fig-other"),
        "precondition: the single-file build fails on the dead reference:\n{build_err}"
    );
    assert!(
        !check.status.success(),
        "--check-only on the same file must fail too:\n{check_err}"
    );
    assert!(
        check_err.contains("@fig-other"),
        "and name it:\n{check_err}"
    );
}

/// A `{js}` import the portable folder cannot hold is an error that `--strict` counts, like
/// every other file the copier cannot place. It was an uncounted notice, so a `--strict`
/// build shipped a folder whose cell failed to load (audit 2026-09-24, WP1 residual).
#[test]
fn a_js_import_the_folder_cannot_hold_fails_strict() {
    let dir = TempDir::new();
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("lib.js"), "export const x = 1;\n").unwrap();
    let doc = dir.join("sub/doc.tmd");
    fs::write(
        &doc,
        "---\ntitle: J\n---\n\n```{js}\nconst m = await import(\"../lib.js\");\nm.x\n```\n",
    )
    .unwrap();
    let out = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--out")
        .arg(dir.join("out"))
        .arg("--strict")
        .env_remove("TALIESIN_NO_EXEC")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "a folder whose cell cannot load its import must fail --strict:\n{err}"
    );
    assert!(
        err.lines()
            .any(|l| l.contains("error") && l.contains("../lib.js")),
        "reported as a located error naming the import:\n{err}"
    );
}

/// One defect, one diagnostic: an image in a `.`-prefixed folder is reported by the asset
/// validator, and the copier refusing the same file said it a second time.
#[test]
fn a_private_image_in_an_out_build_is_reported_once() {
    let dir = TempDir::new();
    fs::create_dir_all(dir.join(".hidden")).unwrap();
    fs::write(dir.join(".hidden/i.png"), "PNG").unwrap();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, "---\ntitle: D\n---\n\n![an image](.hidden/i.png)\n").unwrap();
    let out = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--out")
        .arg(dir.join("out"))
        .arg("--no-exec")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    let reports = err.lines().filter(|l| l.contains(".hidden/i.png")).count();
    assert_eq!(reports, 1, "reported exactly once:\n{err}");
}

/// A document with no project is a project of one page: its link to a sibling `.tmd` is
/// written as that page's `.html` URL by `build` exactly as by `preview`, and both gates
/// report it, because the single-file build publishes no such page. The build wrote a link
/// to the raw source and `--check-only` passed it (audit 2026-09-24, config-seam #15).
#[test]
fn a_link_to_a_sibling_source_is_one_answer_and_reported() {
    let dir = TempDir::new();
    let doc = dir.join("a.tmd");
    fs::write(&doc, "---\ntitle: A\n---\n\nSee [b](b.tmd).\n").unwrap();
    fs::write(dir.join("b.tmd"), "---\ntitle: B\n---\n\nB.\n").unwrap();
    let check = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--check-only")
        .output()
        .unwrap();
    let page = taliesin()
        .arg("build")
        .arg(&doc)
        .args(["--stdout", "--no-exec"])
        .output()
        .unwrap();
    let check_err = String::from_utf8_lossy(&check.stderr);
    assert!(
        !check.status.success() && check_err.contains("b.tmd"),
        "the gate reports the dead link:\n{check_err}"
    );
    let html = String::from_utf8_lossy(&page.stdout);
    let hrefs: Vec<String> = taliesin_core::render::tags(&html)
        .filter(|t| t.name.eq_ignore_ascii_case("a"))
        .flat_map(|t| {
            taliesin_core::render::attrs(&t)
                .filter(|a| a.name == "href")
                .map(|a| a.value.to_string())
                .collect::<Vec<_>>()
        })
        .filter(|h| h.starts_with('b'))
        .collect();
    assert_eq!(hrefs, ["b.html"], "the same href the preview writes");
}

/// A lone-CR document is read through the one normalizing reader, so its front matter is
/// front matter to the gate and the build as it is to the renderer: a broken block is
/// reported and fails the build. The server read the raw bytes, found no block, and
/// passed it (audit 2026-09-24, WP7 residual).
#[test]
fn a_lone_cr_document_s_broken_front_matter_fails_the_build() {
    let dir = TempDir::new();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, "---\rtitle: [unclosed\r---\r\rBody.\r").unwrap();
    let check = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--check-only")
        .output()
        .unwrap();
    let build = taliesin()
        .arg("build")
        .arg(&doc)
        .args(["--stdout", "--no-exec"])
        .output()
        .unwrap();
    let check_err = String::from_utf8_lossy(&check.stderr);
    assert!(
        !check.status.success() && check_err.contains("not valid YAML"),
        "the gate reports the broken block:\n{check_err}"
    );
    assert!(
        !build.status.success(),
        "and the build fails on it:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
}

// ---------------------------------------------------------------------------------------
// error severity fails a plain build
// ---------------------------------------------------------------------------------------
//
// A plain `build` must fail on an **error**-severity diagnostic, and only on that.
//
// Before 2026-08-13 the severity a validator set was honoured by `--check-only` and
// discarded by `build`: unparseable front matter printed as `warn` and exited 0, having
// written an HTML page whose `title:`, `bibliography:` and `listing:` were all silently
// dropped. A first author who never learns `--check-only` publishes that page having seen
// `built` and a zero exit, which is the one outcome CI reads as "fine".
//
// The line is severity, not verb: `error` means the document is wrong, so it fails
// everywhere. `warning` still ships (that is what `--strict` is for), which is what keeps
// this from becoming "any diagnostic fails" — the rule the tool deliberately does not have.
//
// Exit codes are `std::process::ExitCode`, opaque to a unit test, so these go through
// `CARGO_BIN_EXE_taliesin`.

#[test]
fn unparseable_front_matter_fails_a_plain_build_and_still_writes_the_page() {
    let dir = TempDir::new();
    // Unterminated double-quoted scalar: serde_yaml cannot parse it, so every key in the
    // block is dropped -- including the `title:` the page is named by.
    fs::write(
        dir.join("bad.tmd"),
        "---\ntitle: \"unterminated\nbibliography: refs.bib\n---\n\n# Hello\n\nSome text.\n",
    )
    .unwrap();
    let out = dir.join("bad.html");

    let built = taliesin()
        .arg("build")
        .arg(dir.join("bad.tmd"))
        .arg(&out)
        .arg("--no-exec")
        .output()
        .expect("run build");
    let err = String::from_utf8_lossy(&built.stderr);

    assert!(
        !built.status.success(),
        "an error-severity diagnostic fails a plain build, with no --strict: {err}"
    );
    // The severity word itself, not just the failure: printing an `error` as `warn` is the
    // half of this defect a non-zero exit alone would leave in place.
    assert!(
        err.contains("error") && err.contains("not valid YAML"),
        "the front-matter parse error prints at error severity: {err}"
    );
    // Same shape as `--strict` and as the kernel-failure path: the page is written, then
    // the run fails. Withholding the output would make the failure harder to diagnose.
    assert!(
        out.exists(),
        "the page is still written; only the exit code changes"
    );
}

#[test]
fn a_warning_only_document_still_builds_green() {
    let dir = TempDir::new();
    // An unknown front-matter key is severity `warning`: something will silently not work,
    // but the document is not wrong. This is the case `--strict` exists for, so a plain
    // build must still exit 0 or the alignment above has swallowed the distinction.
    fs::write(
        dir.join("warn.tmd"),
        "---\ntitle: Fine\nnotakey: nope\n---\n\n# Hello\n\nSome text.\n",
    )
    .unwrap();
    let out = dir.join("warn.html");

    let built = taliesin()
        .arg("build")
        .arg(dir.join("warn.tmd"))
        .arg(&out)
        .arg("--no-exec")
        .output()
        .expect("run build");
    let err = String::from_utf8_lossy(&built.stderr);

    assert!(
        built.status.success(),
        "a warning-severity diagnostic still builds green: {err}"
    );
    assert!(
        err.contains("notakey"),
        "the unknown key is still reported: {err}"
    );

    // ...and `--strict` is still the flag that turns it into a failure.
    let strict = taliesin()
        .arg("build")
        .arg(dir.join("warn.tmd"))
        .arg(&out)
        .arg("--no-exec")
        .arg("--strict")
        .output()
        .expect("run strict build");
    assert!(
        !strict.status.success(),
        "--strict still fails on a warning: {}",
        String::from_utf8_lossy(&strict.stderr)
    );
}

// ---------------------------------------------------------------------------------------
// `--format json` diagnostics
// ---------------------------------------------------------------------------------------
//
// `build`/`publish --format json` emit the build's static-lint diagnostics as
// `{diagnostics:[{code,severity,file,line,message,suggestion?}]}` to stdout (for an
// agent/CI), reusing the lint's exact per-diagnostic shape so the two channels can't drift.
// The build set is a *superset* of the lint's (it adds cell-error outputs), so every
// diagnostic `build --check-only` reports must also appear in a writing build's JSON.

fn stdout_json(cmd: &mut Command) -> serde_json::Value {
    let out = cmd.output().expect("run taliesin");
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not valid json ({e}):\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn messages(v: &serde_json::Value) -> HashSet<String> {
    v["diagnostics"]
        .as_array()
        .expect("diagnostics array")
        .iter()
        .map(|d| d["message"].as_str().unwrap_or("").to_string())
        .collect()
}

#[test]
fn single_doc_build_json_emits_structured_diagnostics() {
    let dir = TempDir::new();
    // A dup heading id + a missing image: both static (kernel-free), in the standalone set.
    let doc = dir.join("doc.tmd");
    fs::write(
        &doc,
        "---\ntitle: T\n---\n\n## A {#dup}\n\n## B {#dup}\n\n![a missing chart](missing.png)\n",
    )
    .unwrap();

    let build = stdout_json(
        taliesin()
            .arg("build")
            .arg(&doc)
            .arg(dir.join("out.html"))
            .arg("--strict")
            .args(["--format", "json"]),
    );
    let diags = build["diagnostics"].as_array().expect("array");
    assert!(!diags.is_empty(), "build reports diagnostics: {build}");
    for d in diags {
        // Severity + file + message: the three fields an agent triages on. The `TAL-*` code
        // and its `docs_url` were here until 2026-08-08; both went with the catalogue, so a
        // consumer keying on `code` would break loudly rather than reading a stale token.
        assert!(
            matches!(
                d["severity"].as_str(),
                Some("error" | "warning" | "suggestion")
            ),
            "each carries a severity: {d}"
        );
        assert!(d["code"].is_null(), "no code survives the catalogue: {d}");
        assert!(d["docs_url"].is_null(), "nor a docs_url: {d}");
        assert!(d["file"].as_str().is_some(), "each carries a file: {d}");
    }

    // The lint's diagnostics for the same doc are a SUBSET of the build's (build is a
    // superset: it also runs the cells).
    let check =
        stdout_json(
            taliesin()
                .arg("build")
                .arg(&doc)
                .args(["--check-only", "--format", "json"]),
        );
    let (build_msgs, check_msgs) = (messages(&build), messages(&check));
    assert!(
        check_msgs.is_subset(&build_msgs),
        "check diagnostics must be a subset of build's.\ncheck-only: {:?}",
        check_msgs.difference(&build_msgs).collect::<Vec<_>>()
    );
}

/// The SITE build's structured diagnostics, located to their page. Distinct from the
/// single-document case above: a site build fans out over pages and folds the results back,
/// which is where a per-page `file` can be lost. It drove `publish --dry-run --format json`
/// until wave 4 cut that verb on 2026-08-08 — `build --format json` was always the same
/// code path, and is now the only caller of it.
#[test]
fn site_build_json_emits_structured_diagnostics_located_to_their_page() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(
        dir.join("index.tmd"),
        "---\ntitle: Home\n---\n\n## A {#dup}\n\n## B {#dup}\n\n![a missing chart](nope.png)\n",
    )
    .unwrap();

    let build = stdout_json(
        taliesin()
            .arg("build")
            .arg(&dir)
            .arg("--no-exec")
            .args(["--format", "json"]),
    );
    let diags = build["diagnostics"].as_array().expect("array");
    assert!(
        diags.iter().any(|d| d["message"]
            .as_str()
            .unwrap_or("")
            .contains("duplicate heading id")),
        "build --format json reports the site's diagnostics: {build}"
    );
    assert!(
        diags
            .iter()
            .all(|d| d["file"].as_str() == Some("index.tmd")),
        "diagnostics are located to their page: {build}"
    );
}

#[test]
fn build_rejects_a_bad_format_value() {
    let dir = TempDir::new();
    let doc = dir.join("doc.tmd");
    fs::write(&doc, "---\ntitle: T\n---\n\nHi.\n").unwrap();
    let out = taliesin()
        .arg("build")
        .arg(&doc)
        .args(["--format", "yaml"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "an unknown --format value must fail");
}

/// A single-doc build locates its diagnostics to a path a tool can OPEN, in both channels.
///
/// It used to prefix them with `file_stem()`: `doc:5: duplicate heading id`. That is not a
/// path — no editor's "open at line", no `vim +5`, no CI annotation resolves it, and the
/// information needed to build one (the argument the user typed) was right there at the call
/// site. The site build never had this defect, so nothing compared the two.
///
/// Asserted from a DIFFERENT working directory than the document's, so a bare filename
/// cannot pass by accident: the label has to carry the directory the user actually named.
#[test]
fn single_doc_diagnostics_are_located_to_an_openable_path() {
    let dir = TempDir::new();
    let sub = dir.join("chapters");
    fs::create_dir_all(&sub).unwrap();
    let doc = sub.join("intro.tmd");
    fs::write(&doc, "---\ntitle: T\n---\n\n## A {#dup}\n\n## B {#dup}\n").unwrap();
    // The path exactly as a user would type it from `dir`, directory component included.
    let typed = "chapters/intro.tmd";

    let out = taliesin()
        .current_dir(&dir)
        .arg("build")
        .arg(typed)
        .args(["--format", "json"])
        .output()
        .expect("run taliesin");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    let files: HashSet<String> = json["diagnostics"]
        .as_array()
        .expect("diagnostics array")
        .iter()
        .map(|d| d["file"].as_str().unwrap_or("").to_string())
        .collect();
    assert!(
        !files.is_empty(),
        "the dup heading must be reported: {json}"
    );
    for f in &files {
        assert_eq!(
            f, typed,
            "every diagnostic names the path the user gave, not its stem: {json}"
        );
        assert!(
            dir.join(f).exists(),
            "the located file resolves from the invocation directory: {f}"
        );
    }

    // The human channel is the same label, so the two cannot drift apart again.
    let human = taliesin()
        .current_dir(&dir)
        .arg("build")
        .arg(typed)
        .output()
        .expect("run taliesin");
    let stderr = String::from_utf8_lossy(&human.stderr).to_string();
    assert!(
        stderr.contains(&format!("{typed}:")),
        "the console prefixes the openable path too:\n{stderr}"
    );
}

/// The `--strict` carve-out for the offline-guarantee nudge, pinned in both directions:
/// an external reference the author kept is deliberately NOT a `--strict` failure (it can
/// be intentional, and the tool does not download URLs at build time), but the SAME run's
/// `--format json` must carry the diagnostic. JSON is the machine surface, and a channel
/// that hides a warning the console printed is the thing to fix, not the exit code.
#[test]
fn external_reference_warning_is_exempt_from_strict_but_present_in_json() {
    let dir = TempDir::new();
    let doc = dir.join("doc.tmd");
    fs::write(
        &doc,
        "---\ntitle: T\n---\n\nHello.\n\n<script src=\"https://cdn.test/x.js\"></script>\n",
    )
    .unwrap();

    let out = taliesin()
        .arg("build")
        .arg(&doc)
        .arg("--out")
        .arg(dir.join("out"))
        .arg("--strict")
        .args(["--format", "json"])
        .output()
        .expect("run taliesin");
    assert!(
        out.status.success(),
        "an external reference alone must not fail --strict:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json on stdout");
    let diags = json["diagnostics"].as_array().expect("diagnostics array");
    let ext: Vec<_> = diags
        .iter()
        .filter(|d| {
            d["message"]
                .as_str()
                .unwrap_or("")
                .contains("external reference not bundled")
        })
        .collect();
    assert_eq!(ext.len(), 1, "the warning rides the json channel: {json}");
    assert_eq!(ext[0]["severity"].as_str(), Some("warning"), "{json}");
    assert!(
        ext[0]["message"]
            .as_str()
            .unwrap()
            .contains("https://cdn.test/x.js"),
        "{json}"
    );
    assert!(
        ext[0]["line"].as_u64().is_some(),
        "located to the block that keeps the reference: {json}"
    );
}

#[test]
fn a_site_pages_external_reference_reaches_json_and_stays_exempt_under_strict() {
    // T9's carve-out, on the arm tools/publish.sh actually ships: an external ref on a
    // site page never fails --strict, and the same run's json still carries it.
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(
        dir.join("index.tmd"),
        "---\ntitle: Home\n---\n\n<script src=\"https://cdn.example.com/x.js\"></script>\n\nhello\n",
    )
    .unwrap();
    let out = taliesin()
        .arg("build")
        .arg(&dir)
        .arg("--no-exec")
        .arg("--strict")
        .args(["--format", "json"])
        .output()
        .expect("run taliesin");
    assert!(
        out.status.success(),
        "external refs never fail --strict (the documented carve-out): {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json stdout");
    assert!(
        messages(&v)
            .iter()
            .any(|m| m.contains("external reference not bundled")),
        "the site arm's json carries the carve-out diagnostic: {v}"
    );
}

#[test]
fn an_exec_only_defect_reaches_the_writing_builds_json() {
    // Live-kernel. The temp dir is fresh, so the freeze cache starts empty and the cell
    // executes.
    if live_python().is_none() {
        return;
    }
    // A labelled figure cell that runs but emits nothing: the one execution-only
    // diagnostic class. The warn line always reached the terminal; the machine surface
    // must see what the console sees.
    let dir = TempDir::new();
    fs::write(
        dir.join("doc.tmd"),
        "---\ntitle: T\n---\n\nSee @fig-empty.\n\n```{python}\n#| label: fig-empty\n#| fig-cap: \"empty\"\nx = 1\n```\n",
    )
    .unwrap();
    let v = stdout_json(
        taliesin()
            .arg("build")
            .arg(dir.join("doc.tmd"))
            .args(["--format", "json"]),
    );
    assert!(
        messages(&v)
            .iter()
            .any(|m| m.contains("produced no output")),
        "the empty-labelled-float warning reaches --format json: {v}"
    );
}

/// exec #11 / B3: whether a cell failed is a fact the executor knows, not something to read
/// back out of the finished HTML. A cell that successfully PRINTS the error markup (a page
/// documenting it, say) put a literal `class="tali-error"` into its escaped stream text,
/// because the text escaper leaves `"` alone, so the substring readers took it for a
/// crash: `--strict` failed with "raised an uncaught exception" and the cell was never
/// cached, so every build re-ran it.
#[test]
fn a_cell_that_prints_the_error_markup_is_neither_a_failure_nor_uncached() {
    if live_python().is_none() {
        return;
    }
    let dir = TempDir::new();
    fs::write(
        dir.join("doc.tmd"),
        "---\ntitle: T\n---\n\n```{python}\n\
         print('<div class=\"tali-output\"><pre class=\"tali-error\" \
         data-tali-not-run=\"timeout\">not an error</pre></div>')\n```\n",
    )
    .unwrap();
    let build = || {
        taliesin()
            .arg("build")
            .arg(dir.join("doc.tmd"))
            .args(["--strict", "--format", "json"])
            .output()
            .expect("run taliesin")
    };
    let first = build();
    let stderr = String::from_utf8_lossy(&first.stderr).to_string();
    assert!(
        first.status.success(),
        "a successful cell failed --strict because it printed the error markup:\n{stderr}"
    );
    let v: serde_json::Value = serde_json::from_slice(&first.stdout).expect("json");
    assert!(
        !messages(&v).iter().any(|m| m.contains("cell error")),
        "a successful cell was reported as a cell error: {v}"
    );
    let second = build();
    let stderr = String::from_utf8_lossy(&second.stderr).to_string();
    assert!(
        stderr.contains("restored 1 cached cell"),
        "a successful cell was refused the cache:\n{stderr}"
    );
}

/// exec #16: when a cell crashed the kernel, every console line (the crashing cell's
/// included) read "did not run: the kernel exited first; it re-runs on the next save", so
/// the author could not tell which cell to look at, and a headless build has no "save".
/// The cell in flight when the kernel died is now named as the one that crashed it.
#[test]
fn the_cell_that_crashed_the_kernel_is_named_as_the_one() {
    if live_python().is_none() {
        return;
    }
    let dir = TempDir::new();
    fs::write(
        dir.join("doc.tmd"),
        "---\ntitle: T\n---\n\n```{python}\nprint('one')\n```\n\n\
         ```{python}\nimport os\nos._exit(1)\n```\n\n```{python}\nprint('three')\n```\n",
    )
    .unwrap();
    let out = taliesin()
        .arg("build")
        .arg(dir.join("doc.tmd"))
        .args(["--format", "json"])
        .output()
        .expect("run taliesin");
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let lines: Vec<&str> = stderr
        .lines()
        .filter(|l| l.contains("cell error"))
        .collect();
    assert_eq!(lines.len(), 2, "one line per failed cell:\n{stderr}");
    assert!(
        lines[0].contains("@ 9:") && lines[0].contains("crashed the kernel"),
        "the crashing cell (line 9) must be named as the one that crashed it:\n{stderr}"
    );
    assert!(
        lines[1].contains("@ 14:") && lines[1].contains("did not run"),
        "the cell after it did not run:\n{stderr}"
    );
    assert!(
        !stderr.contains("next save"),
        "a headless build has no save to wait for:\n{stderr}"
    );
}

/// `(file, line)` of the first diagnostic whose message contains `needle`.
fn located(v: &serde_json::Value, needle: &str) -> (String, Option<u64>) {
    let d = v["diagnostics"]
        .as_array()
        .expect("diagnostics array")
        .iter()
        .find(|d| d["message"].as_str().unwrap_or("").contains(needle))
        .unwrap_or_else(|| panic!("no diagnostic mentions `{needle}`: {v}"));
    (
        d["file"].as_str().unwrap_or("").to_string(),
        d["line"].as_u64(),
    )
}

/// A project's own diagnostics (its `_site.yml`, a page's front matter as discovery reads
/// it) are located at the file and line that wrote them, and every verb reports them the
/// same way. They were strings: `--check-only` pinned all of them on `_site.yml` with no
/// line, a page's `draft:` included, and a writing build's `--format json` carried none
/// of them (audit 2026-09-24 NEW-A, config-seam #10).
#[test]
fn project_diagnostics_are_located_and_reach_every_json_channel() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\ntitel: oops\n").unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nHi.\n").unwrap();
    fs::create_dir_all(dir.join("posts")).unwrap();
    fs::write(
        dir.join("posts/p.tmd"),
        "---\ntitle: P\ndraft: maybe\n---\n\nBody.\n",
    )
    .unwrap();

    let check =
        stdout_json(
            taliesin()
                .arg("build")
                .arg(&dir)
                .args(["--check-only", "--format", "json"]),
        );
    let build = stdout_json(
        taliesin()
            .arg("build")
            .arg(&dir)
            .arg("--out")
            .arg(dir.join("_out"))
            .args(["--no-exec", "--format", "json"]),
    );
    for v in [&check, &build] {
        assert_eq!(
            located(v, "unknown config key"),
            ("_site.yml".to_string(), Some(2)),
            "a config key is located in _site.yml: {v}"
        );
        assert_eq!(
            located(v, "draft: maybe"),
            ("posts/p.tmd".to_string(), Some(3)),
            "a page's front matter is located in that page: {v}"
        );
    }
}

/// A diagnostic located in an `{{< include >}}`d partial names the partial by a path that
/// opens from where the command ran. It named it relative to the including page's folder
/// and printed that as if it were relative to the project, a file that does not exist
/// (audit 2026-09-24, images #7).
#[test]
fn an_include_located_diagnostic_names_the_partial_by_its_real_path() {
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nHi.\n").unwrap();
    fs::create_dir_all(dir.join("posts/one")).unwrap();
    fs::write(
        dir.join("posts/one/index.tmd"),
        "---\ntitle: One\n---\n\n{{< include _part.tmd >}}\n",
    )
    .unwrap();
    fs::write(
        dir.join("posts/one/_part.tmd"),
        "Part.\n\n![a missing chart](gone.png)\n",
    )
    .unwrap();

    let project =
        stdout_json(
            taliesin()
                .arg("build")
                .arg(&dir)
                .args(["--check-only", "--format", "json"]),
        );
    let site_build = stdout_json(
        taliesin()
            .arg("build")
            .arg(&dir)
            .arg("--out")
            .arg(dir.join("_out"))
            .args(["--no-exec", "--format", "json"]),
    );
    // A single file, named from the project root as a user would type it.
    let single = stdout_json(taliesin().current_dir(&dir).args([
        "build",
        "posts/one/index.tmd",
        "--check-only",
        "--format",
        "json",
    ]));
    for v in [&project, &site_build, &single] {
        assert_eq!(
            located(v, "gone.png"),
            ("posts/one/_part.tmd".to_string(), Some(3)),
            "{v}"
        );
    }
}

/// A figure a cell writes to disk is no missing asset: the build checks a page's local
/// files after its cells ran, so `savefig("gen.png")` then `![…](gen.png)` builds clean
/// the first time. The check ran before execution and reported the file the next line
/// was about to write (audit 2026-09-24, WP3 residual).
#[test]
fn a_file_a_cell_writes_is_not_a_missing_asset() {
    if live_python().is_none() {
        return;
    }
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    let page = "---\ntitle: T\n---\n\n\
        ```{python}\n#| echo: false\nopen('gen.png', 'wb').write(b'\\x89PNG\\r\\n\\x1a\\n')\n```\n\n\
        ![A generated chart](gen.png)\n";
    fs::write(dir.join("index.tmd"), page).unwrap();
    let single = taliesin()
        .arg("build")
        .arg(dir.join("index.tmd"))
        .args(["--stdout", "--strict"])
        .env("TALIESIN_NO_CACHE", "1")
        .output()
        .expect("run taliesin");
    let _ = fs::remove_file(dir.join("gen.png"));
    let site = taliesin()
        .arg("build")
        .arg(&dir)
        .arg("--out")
        .arg(dir.join("_out"))
        .arg("--strict")
        .env("TALIESIN_NO_CACHE", "1")
        .output()
        .expect("run taliesin");
    for out in [&single, &site] {
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            !err.contains("gen.png"),
            "the file the cell wrote is not reported:\n{err}"
        );
        assert!(out.status.success(), "the build is clean:\n{err}");
    }
}
