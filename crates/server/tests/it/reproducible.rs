//! A build's bytes depend on its sources only: not on its path, its process, `--jobs`, or a
//! kernel's temp paths.

use crate::support::{TempDir, build_executed, has_element, live_python};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

// ---------------------------------------------------------------------------------------
// one source, one output tree
// ---------------------------------------------------------------------------------------
//
// Building the same site twice must give byte-identical output across EVERY emitted file,
// whatever the process, the path or `--jobs`. The files most exposed to an ordering
// regression are the aggregates a single page never contains: the Atom feed
// (`index.xml`), `sitemap.xml` and `robots.txt`, each assembled by walking a collection.
// A switch from a sorted structure to a `HashMap`/`HashSet`, or a reliance on raw
// `read_dir` order, would make the build non-reproducible while every page stayed green.
//
// Each build is its own process, and Rust's default `HashMap` reseeds its hasher per
// process, so two builds get different iteration orders; if any such order leaked into
// output, they would diverge. Building the copies under different absolute paths also
// varies `read_dir` order and surfaces any absolute-path leak. `--jobs 1` against
// `--jobs 4` proves parallelism changes scheduling only, never results.
//
// Mutation-checked: deleting the deterministic `entries.sort_by` that once fed the
// cross-page hover index (`Site::build_hover_index`, deleted 2026-08-03 with the
// hover-preview feature) made the separate-process comparison fail.

/// Write a feature-rich, **kernel-free** multi-page website that populates every
/// aggregate output path at once:
/// - a `listing:` index over `posts/` → listing cards + the Atom feed (`index.xml`);
/// - two content pages defining eight figure/table xref targets, `theory` referencing its
///   own → numbered same-page links. These were `.theorem`/`.definition` divs and
///   `@thm-`/`@def-` refs until 2026-08-18; both constructs were cut, and because the refs
///   then resolved to nothing while the build stayed byte-identical, this fixture went on
///   passing with zero xref coverage.
/// - a site `url:` → `sitemap.xml` + `robots.txt`.
fn write_repro_site(root: &Path) {
    fs::create_dir_all(root.join("posts")).unwrap();
    fs::write(
        root.join("_site.yml"),
        "title: DET1 Reproducibility Site\n\
         url: \"https://det1.example.com\"\n\
         nav:\n  left:\n    \
         - text: Home\n      href: index.tmd\n    \
         - text: Concepts\n      href: concepts.tmd\n    \
         - text: Theory\n      href: theory.tmd\n",
    )
    .unwrap();

    // The listing index: cards are assembled from every sibling post's front matter.
    fs::write(
        root.join("index.tmd"),
        "---\ntitle: Blog\nlisting:\n  contents: posts\n  sort: \"date desc\"\n  \
         type: list\n---\n\nWelcome to the reproducibility blog.\n",
    )
    .unwrap();

    // Two content pages, four xref targets each (figures + tables); `theory` cites its own.
    fs::write(
        root.join("concepts.tmd"),
        "---\ntitle: Concepts\ndescription: \"Core definitions and theorems for reproducible builds.\"\n---\n\n\
         # Concepts {#sec-concepts}\n\n\
         Prose introducing the concepts.\n\n\
         ![The alpha property holds for all reproducible builds.](alpha.png){#fig-alpha}\n\n\
         | Beta | Bytes |\n|---|---|\n| seed-independent | yes |\n\n: A beta object {#tbl-beta}\n\n\
         ## Details {#sec-details}\n\n\
         More prose about the details.\n\n\
         ![Gamma follows from alpha and beta together.](gamma.png){#fig-gamma}\n\n\
         | Delta | Closure |\n|---|---|\n| of gamma | under composition |\n\n: Delta {#tbl-delta}\n",
    )
    .unwrap();
    fs::write(
        root.join("theory.tmd"),
        "---\ntitle: Theory\ndescription: \"Theory page referencing the concepts across pages.\"\n---\n\n\
         # Theory {#sec-theory}\n\n\
         By @fig-epsilon and @tbl-zeta the build is reproducible; see also @fig-eta.\n\n\
         ![Epsilon bounds the divergence between two builds at zero.](epsilon.png){#fig-epsilon}\n\n\
         | Zeta | Outputs |\n|---|---|\n| byte-identical | all |\n\n: Zeta {#tbl-zeta}\n\n\
         ## Consequences {#sec-consequences}\n\n\
         Prose about consequences referencing @tbl-theta and @fig-epsilon.\n\n\
         ![Eta generalizes epsilon to N concurrent builders.](eta.png){#fig-eta}\n\n\
         | Theta | Fixed point |\n|---|---|\n| of the operator | yes |\n\n: Theta {#tbl-theta}\n",
    )
    .unwrap();

    // Sibling posts: ascending dates → the listing (date desc) shows them newest first.
    // Each carries a category shared with the others and a unique one.
    for i in 0..5 {
        let dir = root.join(format!("posts/post-{i}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("index.tmd"),
            format!(
                "---\ntitle: \"Post Number {i}\"\ndate: \"2026-01-{day:02}\"\n\
                 description: \"Summary of post {i}, which references a figure.\"\n\
                 categories: [cat{i}, shared]\n---\n\n\
                 # Post Number {i}\n\n\
                 Body of post {i}.\n",
                day = i + 1,
            ),
        )
        .unwrap();
    }
}

/// Run `taliesin build <root> --jobs <jobs>` and return **every** file written under
/// `<root>/_site`, keyed by its path relative to that output dir, as raw bytes: the pages,
/// the feed, the sitemap and robots.txt, and the content-hashed `_assets/*`, because
/// reproducibility means the whole portable folder, not just its pages.
fn build_tree(root: &Path, jobs: &str) -> BTreeMap<String, Vec<u8>> {
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .arg("build")
        .arg(root)
        .arg("--jobs")
        .arg(jobs)
        .output()
        .expect("run build");
    assert!(
        out.status.success(),
        "build (--jobs {jobs}) failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    let site = root.join("_site");
    let mut map = BTreeMap::new();
    collect_files(&site, &site, &mut map);
    assert!(
        !map.is_empty(),
        "no files produced under {}",
        site.display()
    );
    map
}

fn collect_files(dir: &Path, base: &Path, map: &mut BTreeMap<String, Vec<u8>>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let p = entry.path();
        if p.is_dir() {
            collect_files(&p, base, map);
        } else {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().to_string();
            map.insert(rel, fs::read(&p).unwrap());
        }
    }
}

/// Assert two output maps are byte-identical, with a diagnosis that names the first
/// offending file (and, for text, the first differing line) so a regression is actionable.
fn assert_byte_identical(a: &BTreeMap<String, Vec<u8>>, b: &BTreeMap<String, Vec<u8>>) {
    let a_keys: Vec<&String> = a.keys().collect();
    let b_keys: Vec<&String> = b.keys().collect();
    assert_eq!(
        a_keys,
        b_keys,
        "the two builds produced a different SET of output files — a discovery/emit path is \
         not reproducible (only-in-A: {:?}, only-in-B: {:?})",
        a.keys().filter(|k| !b.contains_key(*k)).collect::<Vec<_>>(),
        b.keys().filter(|k| !a.contains_key(*k)).collect::<Vec<_>>(),
    );
    for (rel, a_bytes) in a {
        let b_bytes = &b[rel];
        if a_bytes == b_bytes {
            continue;
        }
        // First differing line, when both sides are UTF-8 text, else a byte offset.
        let detail = match (std::str::from_utf8(a_bytes), std::str::from_utf8(b_bytes)) {
            (Ok(sa), Ok(sb)) => {
                let (na, nb) = sa
                    .lines()
                    .zip(sb.lines())
                    .enumerate()
                    .find(|(_, (la, lb))| la != lb)
                    .map(|(n, (la, lb))| {
                        (format!("A:{}: {la}", n + 1), format!("B:{}: {lb}", n + 1))
                    })
                    .unwrap_or_else(|| ("(differ in length)".into(), String::new()));
                format!("\n  {na}\n  {nb}")
            }
            _ => {
                let off = a_bytes
                    .iter()
                    .zip(b_bytes)
                    .position(|(x, y)| x != y)
                    .unwrap_or_else(|| a_bytes.len().min(b_bytes.len()));
                format!(" (binary; first byte differs at offset {off})")
            }
        };
        panic!(
            "output file `{rel}` differs between two builds of the same source \
             ({} vs {} bytes){detail}\n\
             → the build is not byte-reproducible: an emit path leaked HashMap/HashSet \
             iteration order, raw read_dir order, or an absolute path into this file.",
            a_bytes.len(),
            b_bytes.len(),
        );
    }
}

/// Two fixtures, each built three times: copy A with `--jobs 1`, copy B at another path
/// with `--jobs 4`, and B again in place. The written site has a listing with its feed, a
/// sitemap and cross-references; `corpus/journal` adds a bibliography shared across pages.
#[test]
fn a_site_builds_byte_identically_across_processes_paths_and_jobs() {
    let base = TempDir::new();
    for name in ["site", "journal"] {
        let write = |root: &Path| match name {
            "site" => write_repro_site(root),
            _ => copy_tree(&corpus(name), root),
        };
        let (a_root, b_root) = (base.join(name).join("a"), base.join(name).join("b"));
        write(&a_root);
        write(&b_root);
        let seq = build_tree(&a_root, "1");
        let par = build_tree(&b_root, "4");
        assert_byte_identical(&seq, &par);
        assert_byte_identical(&par, &build_tree(&b_root, "4"));

        if name != "site" {
            continue;
        }
        // The listing index is assembled from its SIBLING pages, and under `--jobs 4` they
        // may finish in any order. Its cards come from sibling front matter resolved at
        // discovery, never from a sibling's rendered HTML, so every post shows, newest first.
        let index = String::from_utf8(par["index.html"].clone()).expect("index.html is utf-8");
        let mut last_pos = 0usize;
        for i in (0..5).rev() {
            // Card titles emit as <h2> since 2026-09-01 (heading order under the page h1).
            let needle = format!("class=\"tali-card-title\">Post Number {i}</h2>");
            let pos = index[last_pos..].find(&needle).unwrap_or_else(|| {
                panic!(
                    "the listing is missing card `Post Number {i}`, or it is out of \
                     date-desc order, under a concurrent build:\n{index}"
                )
            });
            last_pos += pos + needle.len();
        }
        assert!(
            index.contains("Summary of post 0,"),
            "a listing card did not carry its sibling's description"
        );
    }
}

/// The guard would pass vacuously if the site never populated the aggregate assets it is
/// meant to protect. Assert that the very files most exposed to an ordering regression are
/// present and non-trivially filled, so a future refactor that stops emitting one of them
/// (or empties it) is caught here rather than silently narrowing the guard above.
#[test]
fn the_repro_site_populates_every_guarded_aggregate() {
    let base = TempDir::new();
    let root = base.join("site");
    write_repro_site(&root);
    let out = build_tree(&root, "4");

    let text = |name: &str| -> String {
        String::from_utf8(
            out.get(name)
                .unwrap_or_else(|| {
                    panic!(
                        "missing expected output `{name}`; had: {:?}",
                        out.keys().collect::<Vec<_>>()
                    )
                })
                .clone(),
        )
        .unwrap_or_else(|_| panic!("`{name}` is not UTF-8"))
    };

    // Listing → Atom feed; site url → sitemap + robots. (`llms.txt` and the `og/*.png`
    // social cards were named here too until wave 4 cut both on 2026-08-08. The feed and
    // the sitemap are what is left of the url:-gated `emit` closure, and both are still
    // built by walking a collection, which is the property this test exists for.)
    assert!(
        out.contains_key("index.xml"),
        "no Atom feed emitted — the listing path is not exercised"
    );
    assert!(
        out.contains_key("sitemap.xml") && out.contains_key("robots.txt"),
        "sitemap.xml / robots.txt missing — the SEO aggregate path is not exercised"
    );

    // The refs, asserted rather than assumed. The fixture's doc comment claimed this path
    // was covered while the refs quietly resolved to nothing for the whole time the
    // `.theorem`/`@thm-` constructs were being retired out from under it — the build stayed
    // byte-identical, so nothing failed. A ref that stops resolving now fails here.
    let theory = text("theory.html");
    assert!(
        has_element(&theory, "a", &[("href", "#fig-epsilon")])
            && has_element(&theory, "a", &[("href", "#tbl-zeta")]),
        "the @fig-/@tbl- refs did not resolve on their page: {theory}"
    );
    assert!(
        theory.contains("Figure&nbsp;1") && theory.contains("Table&nbsp;1"),
        "the refs were not numbered: {theory}"
    );
}

/// The workspace `corpus/` dir (this crate lives two levels down at `crates/server`).
fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus")
        .join(name)
}

/// Recursively copy `src` into `dst`, skipping any build/cache residue (`_site`, `_freeze`)
/// so each run starts from clean source.
fn copy_tree(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        if matches!(name_s.as_ref(), "_site" | "_freeze") {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        if from.is_dir() {
            copy_tree(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

/// Write a minimal multi-page site (`_site.yml` + N pages) whose Python cells emit
/// **deterministic** output (arithmetic + a fixed DataFrame — no matplotlib, whose PNG
/// bytes are nondeterministic even between two sequential runs, see the doc note below).
/// This isolates the scheduler under real kernels without the test depending on a corpus
/// that happens to render reproducibly.
fn write_kernel_site(root: &Path, n_pages: usize) {
    fs::create_dir_all(root).unwrap();
    let mut nav = String::from("title: Kernel Site\ntoc: true\nnavbar:\n  left:\n");
    for i in 0..n_pages {
        nav.push_str(&format!("    - page{i}.tmd\n"));
        let page = format!(
            "---\ntitle: Page {i}\n---\n\n# Page {i}\n\n\
             Some prose so the page is not all code.\n\n\
             ```{{python}}\n\
             total = sum(range(1, {n}))\n\
             print(f\"page {i} total = {{total}}\")\n\
             total\n\
             ```\n",
            i = i,
            n = (i + 5) * 3,
        );
        fs::write(root.join(format!("page{i}.tmd")), page).unwrap();
    }
    fs::write(root.join("_site.yml"), nav).unwrap();
}

/// Kernel-backed determinism: a multi-page site *with real Python cells*, built
/// sequentially and concurrently, must still match byte-for-byte — the per-page kernel +
/// per-page `_freeze/<rel>.json` isolation is what makes concurrent kernels safe. Gated on
/// `TALIESIN_PYTHON` like the rest of the exec tests.
///
/// NB: deliberately avoids matplotlib. Its rasterized PNG bytes differ even between two
/// *sequential* builds (a known nondeterministic-bytes source the brief calls out), so a
/// figure corpus would flake regardless of the scheduler. Textual cell output is stable.
#[test]
fn sequential_and_concurrent_match_with_code_cells() {
    if live_python().is_none() {
        return;
    }
    let base = TempDir::new();
    let seq_root = base.join("seq");
    let par_root = base.join("par");
    write_kernel_site(&seq_root, 5);
    write_kernel_site(&par_root, 5);

    let seq = build_tree(&seq_root, "1");
    let par = build_tree(&par_root, "4");
    assert_byte_identical(&seq, &par);
    let pages = seq.keys().filter(|k| k.ends_with(".html")).count();
    assert!(pages >= 5, "expected >=5 kernel-built pages, got {pages}");
}

/// File-isolation under concurrency (brief Step 5): two pages that export to the *same
/// relative path* (`figures/x.pdf`) must not clobber each other. Each page builds with its
/// kernel cwd set to the page's own directory (`Executor::in_dir(base)`), so a relative
/// write resolves under that page's dir — pages in different directories land in different
/// absolute files. We give the two pages *different* plots and assert both PDFs exist and
/// differ after a concurrent build (no last-writer-wins clobber).
///
/// Documented limitation: this isolation is per *directory*, not per page. Two pages in the
/// *same* directory share a cwd, so both `figures/x.pdf` would resolve to one file — but
/// that is already true of a sequential build today (cwd = page dir), so concurrency adds
/// no new hazard; it is out of scope here and unchanged by this task.
#[test]
fn concurrent_pages_with_same_relative_export_do_not_clobber() {
    if live_python().is_none() {
        return;
    }
    let base = TempDir::new();
    let root = base.join("site");
    fs::create_dir_all(root.join("alpha")).unwrap();
    fs::create_dir_all(root.join("beta")).unwrap();
    fs::write(
        root.join("_site.yml"),
        "title: Fig Isolation\nnavbar:\n  left:\n    - alpha/index.tmd\n    - beta/index.tmd\n",
    )
    .unwrap();
    // Two pages in different dirs, each writing the same RELATIVE path with a *different*
    // plot. The write is the cell's own `savefig` — an ordinary relative file write, which
    // is the general case (`#| fig-export:` used to be one instance of it, retired
    // 2026-08-03; the isolation it exercised here is the property, so it moved to the
    // plain form rather than leaving with it).
    let page = |label: &str, y: &str| {
        format!(
            "---\ntitle: {label}\n---\n\n# {label}\n\n\
             ```{{python}}\n\
             import os\n\
             import matplotlib.pyplot as plt\n\
             os.makedirs('figures', exist_ok=True)\n\
             plt.figure()\nplt.plot([0, 1, 2], {y})\nplt.title('{label}')\n\
             plt.savefig('figures/x.pdf')\nplt.show()\n\
             ```\n"
        )
    };
    fs::write(root.join("alpha/index.tmd"), page("Alpha", "[0, 1, 4]")).unwrap();
    fs::write(root.join("beta/index.tmd"), page("Beta", "[4, 1, 0]")).unwrap();

    // Concurrent build: both pages' kernels run with cwd = their own dir.
    build_tree(&root, "4");

    // The PDFs land beside each page's *source* (cwd = page dir), not in `_site`.
    let alpha_pdf = root.join("alpha/figures/x.pdf");
    let beta_pdf = root.join("beta/figures/x.pdf");
    assert!(
        alpha_pdf.is_file(),
        "alpha's figure missing at {}",
        alpha_pdf.display()
    );
    assert!(
        beta_pdf.is_file(),
        "beta's figure missing at {}",
        beta_pdf.display()
    );
    let a = fs::read(&alpha_pdf).unwrap();
    let b = fs::read(&beta_pdf).unwrap();
    assert!(
        !a.is_empty() && !b.is_empty(),
        "a written PDF is empty (alpha {} B, beta {} B)",
        a.len(),
        b.len()
    );
    // Different plots → different files: proves neither page clobbered the other.
    assert_ne!(
        a, b,
        "the two pages' same-named writes are byte-identical — one clobbered the other \
         (cwd isolation failed under concurrency)"
    );
}

// ---------------------------------------------------------------------------------------
// cell output carries no temp path
// ---------------------------------------------------------------------------------------
//
// AP8-1 (backlog item 15): an executed cell's stderr must not leak the kernel's
// per-process temp path, so a doc with code cells builds **byte-reproducibly**.
//
// A Python warning (matplotlib's Agg `UserWarning`, or any `warnings.warn`) cites the
// kernel cell file `<tmpdir>/ipykernel_<PID>/<HASH>.py`. The PID changes on every build
// (each build spawns a fresh kernel), so before the fix two builds of the same doc
// differed on that line — non-reproducible, and a local absolute path leaked into the
// published HTML. This pins the fix end-to-end through a real kernel.
//
// Uses `warnings.warn` rather than a matplotlib figure on purpose: it reproduces the exact
// same stderr-path leak with only `ipykernel` present (no matplotlib dependency), and it
// emits NO figure — matplotlib's inline PNG bytes are themselves nondeterministic across
// builds (see the `--jobs` tests above), which would mask the property under test.
//
// Gated on `TALIESIN_PYTHON` like the rest of the exec tests; `TALIESIN_REQUIRE_KERNEL=1`
// (the CI kernel job) turns the skip into a hard failure so this coverage can't silently
// regress to zero.

#[test]
fn a_cell_warning_builds_byte_identically_twice_and_leaks_no_temp_path() {
    let Some(py) = live_python() else {
        return;
    };
    let dir = TempDir::new();
    let src = dir.join("warn.tmd");
    fs::write(
        &src,
        "---\ntitle: AP8-1 pin\n---\n\n\
         ```{python}\nimport warnings\nwarnings.warn(\"repro warning\")\nprint(\"done\")\n```\n",
    )
    .unwrap();

    let first = build_executed(&src, &dir.join("a.html"), &py);
    let second = build_executed(&src, &dir.join("b.html"), &py);
    let html = String::from_utf8(first.clone()).expect("html is utf-8");

    // The warning fired (so the test is not vacuous) and was normalized to a stable marker.
    assert!(
        html.contains("repro warning"),
        "the cell warning is missing — the exec path did not run:\n{html}"
    );
    assert!(
        html.contains("&lt;cell&gt;"),
        "the warning's cell path was not normalized to the `<cell>` marker:\n{html}"
    );
    // No per-process temp path leaked into the published HTML.
    assert!(
        !html.contains("ipykernel_") && !html.contains("/tmp/ipykernel"),
        "a non-deterministic `/tmp/ipykernel_<PID>/…` path leaked into the built HTML:\n{html}"
    );
    // The whole page is byte-identical across two builds with different kernel PIDs.
    assert_eq!(
        first,
        second,
        "two builds of the same code-cell doc differ ({} vs {} bytes) — the executed output \
         is not reproducible; a per-process value (kernel PID / temp path) reached the HTML",
        first.len(),
        second.len(),
    );
}

/// exec #14: a warning or a traceback raised from a module published the absolute path of
/// the file that raised it: `/home/<user>/…/proj/helper.py:4: UserWarning` on stderr, and
/// `File ~/…/proj/helper.py:5` in the traceback (IPython already shortens `$HOME` there).
/// That is the author's home layout in a published page, and a build that differs by
/// machine. Paths inside the project now print relative to it, and the rest of `$HOME` as
/// `~`, in stderr and tracebacks alike.
#[test]
fn a_warning_or_traceback_from_a_project_module_publishes_no_home_path() {
    let Some(py) = live_python() else {
        return;
    };
    let home = TempDir::new();
    let proj = home.join("proj");
    fs::create_dir_all(&proj).unwrap();
    fs::write(
        proj.join("helper.py"),
        "import warnings\n\ndef boom():\n    warnings.warn(\"helper warning\")\n    \
         raise ValueError(\"helper failed\")\n",
    )
    .unwrap();
    let src = proj.join("doc.tmd");
    fs::write(
        &src,
        "---\ntitle: exec 14 pin\n---\n\n```{python}\nimport helper\nhelper.boom()\n```\n",
    )
    .unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_taliesin"));
    cmd.arg("build").arg(&src).arg(proj.join("doc.html"));
    cmd.env("TALIESIN_PYTHON", &py);
    cmd.env("TALIESIN_NO_CACHE", "1");
    cmd.env("HOME", &home);
    let out = cmd.output().expect("run build");
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = fs::read_to_string(proj.join("doc.html")).expect("read built html");
    assert!(
        html.contains("helper warning") && html.contains("helper failed"),
        "the cell's warning and traceback must reach the page:\n{html}"
    );
    let abs = home.canonicalize().unwrap().display().to_string();
    for leak in [abs.as_str(), "~/proj"] {
        assert!(
            !html.contains(leak),
            "the page publishes the author's home path ({leak}):\n{html}"
        );
    }
    assert!(
        html.contains("helper.py"),
        "the path should stay, relative to the project:\n{html}"
    );
}
