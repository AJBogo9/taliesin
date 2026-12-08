//! What `build` writes and where: the site build's shared `_assets/`, `--stdout`, the files a
//! page references copied beside it (single file, `--out`, site, percent-encoded names), and
//! the sweep of stale output.

use crate::support::{TempDir, attr, has_element, taliesin};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

// ---------------------------------------------------------------------------------------
// the site build's shared assets
// ---------------------------------------------------------------------------------------
//
// A multi-page `build <dir>` externalizes the shared framework CSS/JS into content-hashed
// `_assets/` files instead of inlining a copy into every page: pages link them (depth-
// adjusted), and the math and `{js}`-cell libs stay conditional per page.

// The base.css marker literal (confirmed present via grep; core's
// render/tests/bundled_assets.rs checks this same literal): a framework rule that must never be inlined into a page
// under `AssetMode::External`.
const MARKER_BASE: &str = ".tali-title-block";

#[test]
fn site_build_externalizes_shared_assets() {
    let base = TempDir::new();
    let root = base.join("src");
    let out = base.join("out");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("_site.yml"), "title: AB\n").unwrap();
    std::fs::write(root.join("index.tmd"), "---\ntitle: Home\n---\n\nHi.\n").unwrap();
    std::fs::write(
        root.join("sub/page.tmd"),
        "---\ntitle: Sub\n---\n\nMath $x=1$.\n",
    )
    .unwrap();
    let ok = taliesin()
        .args(["build"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .output()
        .expect("build");
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    // The shared files exist.
    let assets = std::fs::read_dir(out.join("_assets"))
        .expect("_assets dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert!(
        assets
            .iter()
            .any(|n| n.starts_with("app.") && n.ends_with(".css")),
        "{assets:?}"
    );
    assert!(
        assets
            .iter()
            .any(|n| n.starts_with("app.") && n.ends_with(".js")),
        "{assets:?}"
    );

    let index = std::fs::read_to_string(out.join("index.html")).unwrap();
    let sub = std::fs::read_to_string(out.join("sub/page.html")).unwrap();
    // Dedup: both pages reference the SAME hashed app.css filename.
    let app_css = assets
        .iter()
        .find(|n| n.starts_with("app.") && n.ends_with(".css"))
        .unwrap();
    assert!(
        index.contains(&format!("_assets/{app_css}")),
        "root links app.css"
    );
    assert!(
        sub.contains(&format!("../_assets/{app_css}")),
        "nested page uses ../ prefix"
    );
    // No inlined framework CSS on the page (MARKER_BASE literal from base.css).
    assert!(
        !index.contains(MARKER_BASE),
        "framework CSS must not be inlined"
    );
    // katex is conditional: the math sub-page links it, the prose home does not.
    assert!(sub.contains("_assets/katex."), "math page links katex");
    assert!(!index.contains("katex."), "prose page does not link katex");

    // The built-in `404.html` links the same bundle — it was the one page in a build still
    // assembled by the INLINE renderer, so a site of ~26 KB pages shipped a 356 KB 404.
    let not_found = std::fs::read_to_string(out.join("404.html")).unwrap();
    assert!(
        !not_found.contains(MARKER_BASE),
        "the 404 page must not inline the framework CSS either"
    );
    // ROOT-ABSOLUTE, unlike every other page: a static host serves this one file for any
    // unknown path, so a depth-relative href resolves against the directory the reader
    // guessed at. This is the same rule the page's `/` home link already follows, and it is
    // the reason the 404 cannot simply reuse a page's depth-adjusted hrefs.
    assert!(
        has_element(
            &not_found,
            "link",
            &[("href", &format!("/_assets/{app_css}"))]
        ),
        "404 links the shared css root-absolutely"
    );
    assert!(
        !not_found.contains("href=\"../") && !not_found.contains("src=\"../"),
        "no depth-relative reference may appear in a page served at arbitrary depth"
    );
    assert!(
        not_found.len() < index.len(),
        "the 404 is the smallest page in the build, not the largest: {} vs {}",
        not_found.len(),
        index.len()
    );
}

/// Same behavior, pinned against the REAL `corpus/tech-blog` instead of a synthetic
/// two-page fixture: dedup, no-inline, conditional katex, and a depth-relative href all
/// hold once real content (math-dense posts, code cells, a prose-only CV) is in the mix.
#[test]
fn tech_blog_shares_one_hashed_css_across_pages() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/tech-blog");
    let base = TempDir::new();
    let out = base.join("out");

    let ok = taliesin()
        .args(["build"])
        .arg(&src)
        .arg("--out")
        .arg(&out)
        .output()
        .expect("build tech-blog");
    let stderr = String::from_utf8_lossy(&ok.stderr);
    // tech-blog has `{python}` cells, so on a machine with no ipykernel the build now
    // fails by design ("executable cells but no kernel"). That failure is not this test's
    // subject: the site is still fully written first (same shape as `--strict`), so every
    // asset assertion below holds either way. Tolerated *narrowly* — any other failure is
    // still a failure, and with a kernel present (`tools/gates.sh`) this is a plain
    // success assertion. `--no-exec` is deliberately NOT used here: it would also stop the
    // `{js}` cells this corpus contains from running, changing which conditional `_assets`
    // blobs get linked — i.e. changing the very thing under test.
    assert!(
        ok.status.success() || stderr.contains("no python kernel available"),
        "{stderr}"
    );

    let assets = std::fs::read_dir(out.join("_assets"))
        .expect("_assets dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let app_css = assets
        .iter()
        .find(|n| n.starts_with("app.") && n.ends_with(".css"))
        .unwrap_or_else(|| panic!("no app.<hash>.css in {assets:?}"))
        .clone();
    let app_js = assets
        .iter()
        .find(|n| n.starts_with("app.") && n.ends_with(".js"))
        .unwrap_or_else(|| panic!("no app.<hash>.js in {assets:?}"));
    assert!(
        std::fs::metadata(out.join("_assets").join(&app_css))
            .unwrap()
            .len()
            > 0,
        "app.<hash>.css is empty"
    );
    assert!(
        std::fs::metadata(out.join("_assets").join(app_js))
            .unwrap()
            .len()
            > 0,
        "app.<hash>.js is empty"
    );

    // Two different built pages: the root home page and `posts/em-algorithm/index.html`
    // (two directories deep). Dedup and the depth-relative href both pin off the same
    // app.<hash>.css filename.
    let home = std::fs::read_to_string(out.join("index.html")).unwrap();
    let post = std::fs::read_to_string(out.join("posts/em-algorithm/index.html")).unwrap();
    assert!(
        home.contains(&format!("_assets/{app_css}")),
        "home does not link the shared app.css"
    );
    assert!(
        post.contains(&format!("../../_assets/{app_css}")),
        "a post two directories deep must carry a ../../ prefix to the same app.css"
    );

    // No page inlines the framework CSS (MARKER_BASE); the shared file carries it instead.
    assert!(
        !home.contains(MARKER_BASE) && !post.contains(MARKER_BASE),
        "framework CSS must not be inlined into a page"
    );
    let app_css_content = std::fs::read_to_string(out.join("_assets").join(&app_css)).unwrap();
    assert!(
        app_css_content.contains(MARKER_BASE),
        "the shared app.css must carry the framework CSS"
    );

    // Conditional katex: `em-algorithm` is math-dense (see
    // crates/core/tests/it/tech_blog.rs's `math_renders_inline_display_and_align`, which
    // counts >20 KaTeX spans), so it links katex.<hash>.css. The negative half needs a real
    // content page with no `$...$` anywhere, so it links nothing.
    //
    // That half was `cv.html` until 2026-09-11, when the CV page was deleted to follow the
    // live blog. The SuperCollider write-up replaces it: a long prose project page, and the
    // project least likely to ever acquire equations — its two neighbours
    // (`bayesian-aviation-safety`, `iphone-premium-analysis`) are explicitly statistical, so
    // either would be a witness waiting to invalidate itself. If this page ever does gain
    // math, MOVE the witness to another math-free page rather than deleting the assertion:
    // what it guards is that katex is linked CONDITIONALLY, not on every page.
    assert!(
        post.contains("_assets/katex."),
        "a math-heavy post must link katex.<hash>.css"
    );
    let prose = std::fs::read_to_string(out.join("projects/supercollider-mcp/index.html"))
        .expect("the prose-only witness page must exist");
    assert!(
        !prose.contains("_assets/katex."),
        "a prose-only page must not link katex"
    );

    // The `{js}`-cell runtime must ship INLINE on `em-algorithm` (it has real
    // `await import("./em-helpers.js")` cells): the runtime's own `AsyncFunction` literal
    // appears verbatim in the page, proving it was NOT folded into the deferred, shared
    // `_assets/app.<hash>.js`. If it were, `new AsyncFunction(..., src)`'s dynamic `import()`
    // would resolve `./em-helpers.js` against `/_assets/` (a 404) instead of the page. This
    // pins the js-import fix so a future asset-bundle refactor cannot silently regress it.
    assert!(
        post.contains("new AsyncFunction("),
        "the {{js}}-cell runtime must be inlined verbatim (AsyncFunction token) on an import() page"
    );
    // The heavy d3/Plot libs ARE externalized (`_assets/jslibs.<hash>.js`), but the runtime
    // itself is never delivered via an `_assets/` link (no runtime asset file exists) —
    // folding it into a shared bundle is exactly the regression this guards against.
    assert!(
        post.contains("_assets/jslibs."),
        "a {{js}} page still links the shared jslibs bundle"
    );
    assert!(
        !post.contains("_assets/tali-js") && !post.contains("_assets/talijs"),
        "the {{js}}-cell runtime must not be externalized into an _assets/ file"
    );
}

/// Regression pin for the #17 blocker: in an External (`build <dir>`) page, an author script
/// that calls `window.taliEnhancers.register(...)` runs at parse. #17 folded the registry into
/// the DEFERRED `_assets/app.<hash>.js`, so that hook fired before the registry was defined and
/// threw `Cannot read properties of undefined`. The fix emits the registry inline at parse
/// (ahead of the deferred app.js), so the hook resolves. This asserts the registry DEFINITION
/// ships inline (a `<script>` WITHOUT `src=`) and BEFORE the author's own script.
///
/// The vehicle used to be `_site.yml`'s `head:`, cut 2026-08-18. Raw HTML in the document body
/// is the surviving route (`docs/internals/extending.tmd` teaches it), and the pin is still
/// live rather than tautological: the script below is a PLAIN inline `<script>`, so it executes
/// during parse, and re-folding the registry into the deferred bundle would throw exactly as it
/// did in #17 — the registry is emitted in `<head>`, the hook runs in the body, and the
/// ordering assert catches any change that moves the definition after the content.
#[test]
fn external_inlines_enhancer_registry_before_an_author_script() {
    let base = TempDir::new();
    let root = base.join("src");
    let out = base.join("out");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    // The page carries an extension script as raw HTML in its own body — the surviving
    // raw-injection route now that the per-document `include-*` family (2026-08-02) and
    // `_site.yml`'s `head:` (2026-08-18) are both gone. It registers an enhancer through the
    // public hook taught in docs/internals/extending.tmd; `TALI-PIN-HOOK` locates its position.
    //
    // Deliberately NOT `defer`: a plain inline script executes during parse, which is the
    // moment #17 threw. A deferred one would run after the deferred bundle and could not fail.
    std::fs::write(root.join("_site.yml"), "title: AB\n").unwrap();
    std::fs::write(
        root.join("index.tmd"),
        "---\ntitle: Home\n---\n\nHi.\n\n\
         <script>window.taliEnhancers.register(function(root){/* TALI-PIN-HOOK */});</script>\n",
    )
    .unwrap();
    std::fs::write(
        root.join("sub/page.tmd"),
        "---\ntitle: Sub\n---\n\nHello.\n",
    )
    .unwrap();
    let ok = taliesin()
        .args(["build"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .output()
        .expect("build");
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let index = std::fs::read_to_string(out.join("index.html")).unwrap();

    // The extension hook reached the page (raw HTML in the body passes through).
    let hook_pos = index
        .find("TALI-PIN-HOOK")
        .expect("the author's extension script must be present on the page");

    // The registry DEFINITION (`window.taliEnhancers = {`) is a literal unique to the registry
    // source (the hook only *calls* `.register`), and app.js is an external file whose body is
    // NOT in the page, so its presence in the HTML proves the registry shipped INLINE.
    let reg_pos = index
        .find("window.taliEnhancers = {")
        .expect("the enhancer registry must be emitted INLINE (not only in the deferred app.js)");
    // The idempotency guard verbatim from 01-registry.js: only ever inline (never in the page
    // via the external app.js link), a second confirmation the registry source is inlined.
    assert!(
        index.contains("if (window.taliEnhancers) return;"),
        "the inline registry must carry its idempotency guard verbatim"
    );

    // The registry must be DEFINED before the author's hook runs, so the hook's
    // `window.taliEnhancers.register(...)` resolves instead of throwing.
    assert!(
        reg_pos < hook_pos,
        "the registry must be defined (inline) BEFORE an author's extension script"
    );

    // The registry is inline, but app.js is STILL deferred + external (the fix keeps the bundle
    // deferred; only the tiny registry is duplicated inline). Its bundled registry copy no-ops.
    let assets = std::fs::read_dir(out.join("_assets"))
        .expect("_assets dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let app_js = assets
        .iter()
        .find(|n| n.starts_with("app.") && n.ends_with(".js"))
        .unwrap_or_else(|| panic!("no app.<hash>.js in {assets:?}"));
    assert!(
        has_element(
            &index,
            "script",
            &[("src", &format!("_assets/{app_js}")), ("defer", "")]
        ),
        "app.js must stay deferred + external alongside the inline registry"
    );
}

/// The body and code faces are the reader's system fonts, so a site build ships no web
/// font of its own: every `.woff2` in `_assets/` is a KaTeX face. Only a math page preloads
/// fonts, and only KaTeX faces the build wrote (a preload of a missing file is a 404 on
/// every math page).
#[test]
fn a_site_build_ships_no_web_font_but_katex() {
    let base = TempDir::new();
    let root = base.join("src");
    let out = base.join("out");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("_site.yml"), "title: Fonts\n").unwrap();
    std::fs::write(root.join("index.tmd"), "---\ntitle: Home\n---\n\nHi.\n").unwrap();
    std::fs::write(
        root.join("sub/math.tmd"),
        "---\ntitle: Math\n---\n\nMath $x^2 = 1$.\n",
    )
    .unwrap();
    let ok = taliesin()
        .args(["build"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .output()
        .expect("build");
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let faces = std::fs::read_dir(out.join("_assets"))
        .expect("_assets dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".woff2"))
        .collect::<Vec<_>>();
    assert!(!faces.is_empty(), "the math page needs its KaTeX faces");
    for face in &faces {
        assert!(face.starts_with("KaTeX_"), "a non-KaTeX web font: {face}");
    }

    let preloaded_fonts = |page: &str| -> Vec<String> {
        let html = std::fs::read_to_string(out.join(page)).unwrap();
        taliesin_core::render::tags(&html)
            .filter(|t| {
                t.name.eq_ignore_ascii_case("link")
                    && taliesin_core::render::attrs(t)
                        .any(|a| a.name.eq_ignore_ascii_case("as") && a.value == "font")
            })
            .filter_map(|t| {
                taliesin_core::render::attrs(&t)
                    .find(|a| a.name.eq_ignore_ascii_case("href"))
                    .map(|a| a.value.into_owned())
            })
            .collect()
    };
    assert!(
        preloaded_fonts("index.html").is_empty(),
        "a prose page preloads a font"
    );
    let math = preloaded_fonts("sub/math.html");
    assert_eq!(math.len(), 2, "Main-Regular and Math-Italic: {math:?}");
    for href in &math {
        let name = href
            .strip_prefix("../_assets/")
            .expect("beside the math sheet");
        assert!(name.starts_with("KaTeX_"), "a non-KaTeX preload: {href}");
        assert!(
            faces.iter().any(|f| f == name),
            "preloads a face never written: {href}"
        );
    }
}

/// Item 137: `jslibs.js` (487 KB) and `katex.css` (369 KB) were written into every site
/// build, referenced by zero pages on a prose-only project. The author's own hand already
/// gated the (now-retired) deck pair this way in `AssetBundle`, with the comment "a site
/// without a deck should not pay for a file nothing links".
///
/// Both halves matter and the second is the one that could regress silently: a build that
/// stopped writing an asset a page *does* link is a live 404, which is strictly worse than
/// the weight. So this asserts absence on the prose site AND presence on the feature site.
#[test]
fn the_conditional_bundles_are_written_only_when_a_page_links_them() {
    let names = |body: &str| -> Vec<String> {
        let base = TempDir::new();
        let root = base.join("src");
        let out = base.join("out");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("_site.yml"), "title: Cond\n").unwrap();
        std::fs::write(
            root.join("index.tmd"),
            "---\ntitle: Home\n---\n\nPlain prose.\n",
        )
        .unwrap();
        std::fs::write(root.join("feature.tmd"), body).unwrap();
        let ok = taliesin()
            .args(["build"])
            .arg(&root)
            .arg("--out")
            .arg(&out)
            .output()
            .expect("build");
        assert!(
            ok.status.success(),
            "{}",
            String::from_utf8_lossy(&ok.stderr)
        );
        let mut got = std::fs::read_dir(out.join("_assets"))
            .expect("_assets dir")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        got.sort();
        got
    };
    let has = |assets: &[String], stem: &str| assets.iter().any(|n| n.starts_with(stem));

    // A second prose page, so the project shape matches the feature build exactly and the
    // only difference between the two runs is what the page CONTAINS.
    let prose = names("---\ntitle: More\n---\n\nStill just prose.\n");
    for stem in ["jslibs.", "katex."] {
        assert!(
            !has(&prose, stem),
            "no page links {stem}<hash>, so it must not be written: {prose:?}"
        );
    }
    assert!(
        !has(&prose, "KaTeX_"),
        "nothing links katex.css, so its faces must not be written either: {prose:?}"
    );
    // Control: the two unconditional files are still there, or "wrote nothing" would pass
    // this test just as well as "wrote only what is linked".
    assert!(
        has(&prose, "app.") && prose.iter().filter(|n| n.starts_with("app.")).count() == 2,
        "app.css + app.js are unconditional: {prose:?}"
    );

    // The other direction, which is the one that would be a live 404 if it broke.
    let feature = names("---\ntitle: More\n---\n\nMath $x=1$.\n\n```{js}\n1 + 1;\n```\n");
    for stem in ["jslibs.", "katex."] {
        assert!(
            has(&feature, stem),
            "a page links {stem}<hash>, so it must be written: {feature:?}"
        );
    }
    assert!(
        has(&feature, "KaTeX_"),
        "a page links katex.css, so its faces must be written beside it: {feature:?}"
    );
}

/// T6: the KaTeX sheet shipped its 20 faces as base64 inside the
/// render-blocking `katex.<hash>.css` that every math page links: 369,346 B raw where the
/// source woff2 total 259,792 B (base64 inflates ~33% and gzips poorly, so gzip roughly
/// cancels the inflation and nothing more). A site build ships the math faces as
/// separate hashed files, so the sheet drops to ~22 KB and a browser fetches only the faces a page's math actually uses.
///
/// **Per-target, not global.** `build <file.tmd>` promises ONE self-contained file, so it
/// must keep the base64; the last assertions are what stop a future change from "fixing"
/// this by breaking that promise.
#[test]
fn a_site_build_links_the_katex_faces_instead_of_inlining_260kb_of_base64() {
    let base = TempDir::new();
    let root = base.join("src");
    let out = base.join("out");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("_site.yml"), "title: KFonts\n").unwrap();
    std::fs::write(root.join("index.tmd"), "---\ntitle: Home\n---\n\nHi.\n").unwrap();
    std::fs::write(
        root.join("sub/math.tmd"),
        "---\ntitle: Math\n---\n\nMath $x^2 = 1$.\n",
    )
    .unwrap();
    let ok = taliesin()
        .args(["build"])
        .arg(&root)
        .arg("--out")
        .arg(&out)
        .output()
        .expect("build");
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let assets = std::fs::read_dir(out.join("_assets"))
        .expect("_assets dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();

    // All 20 math faces ship as real files, content-hashed like every other shared asset.
    let faces = assets
        .iter()
        .filter(|n| n.starts_with("KaTeX_") && n.ends_with(".woff2"))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(
        faces.len(),
        20,
        "each KaTeX face must be its own hashed file: {assets:?}"
    );

    let katex_name = assets
        .iter()
        .find(|n| n.starts_with("katex.") && n.ends_with(".css"))
        .unwrap_or_else(|| panic!("no katex.<hash>.css in {assets:?}"));
    let katex_css = std::fs::read_to_string(out.join("_assets").join(katex_name)).unwrap();

    // The point of the item: no base64 face inside the render-blocking sheet.
    assert_eq!(
        katex_css.matches("data:font").count(),
        0,
        "the math faces must not be base64 inside katex.css ({} bytes)",
        katex_css.len()
    );
    // ...and every shipped face is referenced, as a SIBLING ref: a `url()` inside a
    // stylesheet resolves against the STYLESHEET's url, not the page's, so a bare hashed
    // filename is correct from `_assets/` at every page depth.
    for face in &faces {
        assert!(
            katex_css.contains(&format!("url({face})")),
            "katex.css must reference {face} as a sibling: no `_assets/` prefix, no `../`"
        );
    }
    // Sanity floor on the saving: the sheet was 369,346 B with the faces inside it.
    assert!(
        katex_css.len() < 40_000,
        "katex.css is still font-sized: {} bytes",
        katex_css.len()
    );

    // The math page still links the sheet. Read through the tag walker, never a substring
    // scan: a page's own prose or an inlined script can carry `href="..."` as TEXT.
    let math_page = std::fs::read_to_string(out.join("sub/math.html")).unwrap();
    let expected_href = format!("../_assets/{katex_name}");
    let links_katex = taliesin_core::render::tags(&math_page).any(|t| {
        t.name.eq_ignore_ascii_case("link")
            && taliesin_core::render::attrs(&t)
                .any(|a| a.name.eq_ignore_ascii_case("href") && a.value == expected_href)
    });
    assert!(
        links_katex,
        "the math page must link {expected_href} via a real <link> tag"
    );

    // The single-file promise is untouched: `build <file.tmd>` is ONE file, so the math
    // faces stay base64 inside it.
    let solo = base.join("solo.html");
    let ok = taliesin()
        .args(["build"])
        .arg(root.join("sub/math.tmd"))
        .arg(&solo)
        .output()
        .expect("standalone build");
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let one = std::fs::read_to_string(&solo).unwrap();
    assert!(
        one.matches("url(data:font/woff2;base64,").count() >= 1,
        "a single-file math build must still inline the KaTeX faces"
    );
}

// ---------------------------------------------------------------------------------------
// `--stdout`
// ---------------------------------------------------------------------------------------
//
// Black-box CLI coverage for `build --stdout`: the page on stdout instead of in a file.
//
// Wave 5 folded the `render` verb into this flag — `render <f>` was `build <f> --stdout
// --no-exec` with a second code path — and this file is that verb's coverage (C7 in the
// 2026-07-17 reduction map) re-aimed at the survivor. The `blocks` verb's listing went
// with it; what mattered about it, that every emitted block carries `data-block-id` +
// `data-sourcepos`, is asserted here on the page itself, which is where a consumer reads
// them.

fn write_doc() -> (TempDir, PathBuf) {
    let dir = TempDir::new();
    let doc = dir.join("doc.tmd");
    fs::write(
        &doc,
        "---\ntitle: CLI Doc\n---\n\n# Heading\n\nA paragraph.\n",
    )
    .unwrap();
    (dir, doc)
}

fn run_build(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .arg("build")
        .args(args)
        .output()
        .expect("run taliesin build");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn stdout_prints_a_full_html_page_and_writes_no_file() {
    let (dir, doc) = write_doc();
    let (ok, html, stderr) = run_build(&[doc.to_str().unwrap(), "--stdout", "--no-exec"]);

    assert!(ok, "build --stdout exited non-zero: {stderr}");
    assert!(html.contains("<!DOCTYPE html>"), "a full page: {html:.200}");
    assert!(
        has_element(&html, "html", &[("lang", "en")]),
        "html element: {html:.200}"
    );
    assert!(html.contains("CLI Doc"), "the title is rendered");
    // The block model is present: every emitted block carries these. This is what the
    // retired `blocks` listing existed to show.
    let values = |name: &str| -> Vec<String> {
        taliesin_core::render::tags(&html)
            .filter_map(|t| attr(&t, name))
            .collect()
    };
    assert!(!values("data-block-id").is_empty(), "block ids present");
    let spans = values("data-sourcepos");
    assert!(!spans.is_empty(), "sourcepos present");
    assert!(html.contains("A paragraph."), "body content rendered");
    // The heading is on line 5 of the fixture, so a real `L:C-L:C` span reaches the page.
    assert!(
        spans.iter().any(|s| s.starts_with("5:1-")),
        "a body block carries its sourcepos: {spans:?}"
    );

    // Nothing was written: `--stdout` is the whole output. A default `build` would have
    // left `doc.html` beside the source.
    assert!(
        !dir.join("doc.html").exists(),
        "--stdout must not also write a file"
    );
}

/// The human log stays on stderr so the HTML pipes cleanly — the property that makes
/// `build … --stdout > page.html` a usable replacement for `render … > page.html`.
#[test]
fn only_the_page_reaches_stdout() {
    let (_dir, doc) = write_doc();
    let (ok, html, _stderr) = run_build(&[doc.to_str().unwrap(), "--stdout", "--no-exec"]);
    assert!(ok);
    assert!(
        html.trim_start().starts_with("<!DOCTYPE html>"),
        "stdout opens with the page, with no log line ahead of it: {:.120}",
        html
    );
}

/// Two flags that each claim stdout, or each claim a destination, are a contradiction the
/// CLI must name rather than silently resolve: one of them would otherwise lose its output
/// (or, for `--format json`, interleave two streams on one fd).
#[test]
fn stdout_conflicts_are_loud() {
    let (dir, doc) = write_doc();
    let path = doc.to_str().unwrap().to_string();

    for (args, needle) in [
        (vec![path.as_str(), "out.html", "--stdout"], "Pick one"),
        (vec![path.as_str(), "--stdout", "--out", "dist"], "Pick one"),
        (
            vec![path.as_str(), "--stdout", "--format", "json"],
            "both write to stdout",
        ),
    ] {
        let (ok, _out, err) = run_build(&args);
        assert!(!ok, "`{args:?}` must fail");
        assert!(err.contains(needle), "`{args:?}` said: {err}");
    }

    // A site has many pages and no one page to put on stdout. `--stdout` on a directory is
    // rejected for that reason specifically, so this needs a real project (`_site.yml`) --
    // otherwise the newer, more fundamental "not a project" guard wins instead (by design:
    // see `project.rs`), masking the check this test means to exercise.
    fs::write(dir.join("_site.yml"), "title: Conflict probe\n").unwrap();
    let (ok, _out, err) = run_build(&[dir.to_str().unwrap(), "--stdout"]);
    assert!(!ok, "--stdout on a directory must fail");
    assert!(err.contains("many"), "got: {err}");
}

/// A document built on its own is the same page its preview shows, because both verbs
/// finish the page through the one `Site` it belongs to. A `listing:` lists a project's
/// pages, which a document on its own does not have, so both verbs leave it out and say so
/// rather than show an empty list (WP11 leftover).
#[test]
fn a_lone_document_names_its_dropped_listing() {
    let dir = TempDir::new();
    let doc = dir.join("land.tmd");
    fs::write(
        &doc,
        "---\ntitle: Land\nlisting:\n  - contents: .\n---\n\nLanding body.\n",
    )
    .unwrap();
    let (ok, html, stderr) = run_build(&[doc.to_str().unwrap(), "--stdout", "--no-exec"]);
    assert!(ok, "build --stdout exited non-zero: {stderr}");
    let classes: Vec<String> = taliesin_core::render::tags(&html)
        .flat_map(|t| {
            taliesin_core::render::attrs(&t)
                .filter(|a| a.name == "class")
                .map(|a| a.value.to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        !classes.iter().any(|c| c.contains("tali-listing")),
        "no empty listing on the page: {classes:?}"
    );
    assert!(
        stderr.contains("land.tmd:3:") && stderr.contains("the listing on `land.tmd` was left out"),
        "the note, at the `listing:` key: {stderr}"
    );
    // A lone document has no project folder to build instead.
    assert!(
        stderr.contains("has no `_site.yml` project") && !stderr.contains("project folder"),
        "the note names what is missing, not a project that does not exist: {stderr}"
    );
}

// ---------------------------------------------------------------------------------------
// a single-file build's assets
// ---------------------------------------------------------------------------------------
//
// What `build <file.tmd>` does with the local files a page references when the output is
// written somewhere else: `build post.tmd elsewhere/p.html` and `build post.tmd --out <dir>`
// copy each referenced asset to the same relative path beside the page, so the output
// keeps working away from the source tree.

/// `(success, stderr)` of one `taliesin build` run.
fn build_file(args: &[&std::ffi::OsStr]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .arg("build")
        .args(args)
        .arg("--no-exec")
        .output()
        .expect("run taliesin");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Two posts built into one folder, each with its own `figures/plot.png`: the second build
/// used to replace the first post's figure with no word, so `a.html` showed post B's plot.
/// And a file of the author's that happened to share a name was overwritten the same way.
#[test]
fn a_single_file_build_never_replaces_a_different_file_beside_its_output() {
    let dir = TempDir::new();
    for (post, bytes) in [("a", "A-PLOT"), ("b", "B-PLOT")] {
        fs::create_dir_all(dir.join(post).join("figures")).unwrap();
        fs::write(dir.join(post).join("figures/plot.png"), bytes).unwrap();
        fs::write(
            dir.join(post).join("post.tmd"),
            format!("---\ntitle: {post}\n---\n\n![Post {post}'s plot.](figures/plot.png)\n"),
        )
        .unwrap();
    }
    let share = dir.join("share");
    fs::create_dir_all(&share).unwrap();

    let (ok_a, err_a) = build_file(&[
        dir.join("a/post.tmd").as_os_str(),
        share.join("a.html").as_os_str(),
    ]);
    assert!(ok_a, "{err_a}");
    assert!(
        err_a.contains("1 asset"),
        "the built line reports what was copied beside the page:\n{err_a}"
    );

    let (ok_b, err_b) = build_file(&[
        dir.join("b/post.tmd").as_os_str(),
        share.join("b.html").as_os_str(),
        "--strict".as_ref(),
    ]);
    assert_eq!(
        fs::read_to_string(share.join("figures/plot.png")).unwrap(),
        "A-PLOT",
        "post A's figure must survive post B's build"
    );
    assert!(
        err_b.contains("figures/plot.png") && err_b.contains("error"),
        "the refusal is an error that names the file:\n{err_b}"
    );
    assert!(
        err_b.contains("post.tmd:5:"),
        "and it is located at the line that references it:\n{err_b}"
    );
    assert!(!ok_b, "a refused asset is a --strict problem:\n{err_b}");
    assert!(
        share.join("b.html").is_file(),
        "the page itself is still written"
    );
}

/// A page of a project may reference a project image above its own folder
/// (`../img/i.png`), which the site build ships. Built alone into a portable folder, the
/// copier cannot place it (the folder mirrors the page's own directory), so the folder's
/// `index.html` pointed at a file it did not have, with a warning `--strict` ignored. That
/// is a broken deploy: an error, located at the reference. The same page built in place
/// is fine, because the file is where the page points.
#[test]
fn a_portable_folder_that_cannot_hold_a_referenced_file_is_an_error() {
    let dir = TempDir::new();
    let proj = dir.join("proj");
    fs::create_dir_all(proj.join("img")).unwrap();
    fs::create_dir_all(proj.join("posts")).unwrap();
    fs::write(proj.join("_site.yml"), "title: P\n").unwrap();
    fs::write(proj.join("img/i.png"), "png").unwrap();
    fs::write(
        proj.join("posts/p.tmd"),
        "---\ntitle: P\n---\n\n![A project image.](../img/i.png)\n\n![From the root.](/img/i.png)\n",
    )
    .unwrap();
    let page = proj.join("posts/p.tmd");

    let (ok, err) = build_file(&[
        page.as_os_str(),
        "--out".as_ref(),
        dir.join("folder").as_os_str(),
        "--strict".as_ref(),
    ]);
    assert!(
        !ok,
        "a folder missing a referenced file fails --strict:\n{err}"
    );
    assert!(
        err.contains("p.tmd:5:") && err.contains("error") && err.contains("../img/i.png"),
        "an error located at the reference, naming it:\n{err}"
    );
    assert!(
        err.contains("p.tmd:7:") && err.contains("`/img/i.png`"),
        "a root-absolute reference to a project file is one too:\n{err}"
    );

    let (ok, err) = build_file(&[page.as_os_str(), "--strict".as_ref()]);
    assert!(ok, "in place the file is where the page points:\n{err}");
    assert!(!err.contains("not bundled"), "{err}");
}

// ---------------------------------------------------------------------------------------
// a site build's assets
// ---------------------------------------------------------------------------------------
//
// What a site build publishes beside its pages. The mirror copies the project's files
// wholesale, leaving out `_`/`.`-prefixed names and source-only extensions; a second pass
// ships any file a page REFERENCES that the mirror left out. Both go through one
// publication rule (`taliesin_core::includes::publishable`), the one the gate checks and
// the preview serves by.

/// `(success, stderr)` for `build <root> --out <out> --no-exec [extra]`.
fn build_site(root: &Path, out: &Path, extra: &[&str]) -> (bool, String) {
    let res = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .arg("build")
        .arg(root)
        .arg("--out")
        .arg(out)
        .arg("--no-exec")
        .args(extra)
        .output()
        .expect("run build");
    (
        res.status.success(),
        String::from_utf8_lossy(&res.stderr).into_owned(),
    )
}

/// `_images/` and the folder beside an `_includes/` partial are where people keep pictures,
/// and the preview served them and both gates passed, but the deploy had none: the mirror
/// skips `_` folders and the referenced-file pass shipped source types only. A referenced
/// file ships whatever folder it is in, from a nested page and from the navbar `logo:` alike;
/// an unreferenced one in the same folder still stays out.
#[test]
fn a_referenced_file_in_an_underscore_folder_is_deployed() {
    let dir = TempDir::new();
    let root = dir.join("site");
    fs::create_dir_all(root.join("_images")).unwrap();
    fs::create_dir_all(root.join("posts/p")).unwrap();
    fs::write(
        root.join("_site.yml"),
        "title: S\nurl: https://s.example.com\nlogo: _images/logo.png\n",
    )
    .unwrap();
    for f in [
        "hero.png",
        "deep.png",
        "logo.png",
        "social.png",
        "unused.png",
    ] {
        fs::write(root.join("_images").join(f), f).unwrap();
    }
    fs::write(
        root.join("index.tmd"),
        "---\ntitle: Home\n---\n\n![A hero.](_images/hero.png)\n",
    )
    .unwrap();
    fs::write(
        root.join("posts/p/index.tmd"),
        "---\ntitle: P\n---\n\n![A deep one.](../../_images/deep.png)\n",
    )
    .unwrap();
    // Referenced by its front-matter `image:` alone (the `og:image` a shared link unfurls
    // with), on a page nothing lists.
    fs::write(
        root.join("solo.tmd"),
        "---\ntitle: Solo\nimage: _images/social.png\nimage-alt: A card.\n---\n\nText.\n",
    )
    .unwrap();
    let out = dir.join("out");

    let (ok, err) = build_site(&root, &out, &["--strict"]);

    assert!(ok, "{err}");
    for f in ["hero.png", "deep.png", "logo.png", "social.png"] {
        assert_eq!(
            fs::read_to_string(out.join("_images").join(f)).unwrap_or_default(),
            f,
            "the referenced `_images/{f}` must be deployed:\n{err}"
        );
    }
    assert!(
        !out.join("_images/unused.png").exists(),
        "a file nothing references stays out of the deploy"
    );
    assert!(
        err.contains("4 assets"),
        "each referenced file counted once:\n{err}"
    );
}

/// A draft's text stayed out of a build, but its folder went live: the figure and data
/// beside a `draft: true` post were mirrored wholesale. So were an editor's backups and a
/// merge's leftovers, `index.tmd~`, `#index.tmd#` and `index.tmd.orig`, each a full copy of
/// a page's source under a name the source-extension rule did not recognise. A folder whose
/// only pages are drafts is not mirrored, and residue never is; a file a published page
/// references still ships from either.
#[test]
fn a_site_build_leaves_out_draft_folders_and_editor_residue() {
    let dir = TempDir::new();
    let root = dir.join("site");
    fs::create_dir_all(root.join("posts/draft")).unwrap();
    fs::create_dir_all(root.join("posts/live")).unwrap();
    fs::write(root.join("_site.yml"), "title: S\n").unwrap();
    let page = "---\ntitle: Home\n---\n\n![Shared.](posts/draft/shared.png)\n";
    for (f, body) in [
        ("index.tmd", page),
        ("index.tmd~", page),
        ("#index.tmd#", page),
        ("index.tmd.orig", page),
        ("patch.rej", "x"),
        (
            "posts/live/index.tmd",
            "---\ntitle: Live\n---\n\n![Fig.](fig.png)\n",
        ),
        ("posts/live/fig.png", "live"),
        (
            "posts/draft/index.tmd",
            "---\ntitle: WIP\ndraft: true\n---\n\nWIP.\n",
        ),
        ("posts/draft/wip-figure.png", "wip"),
        ("posts/draft/data.csv", "wip"),
        ("posts/draft/shared.png", "shared"),
    ] {
        fs::write(root.join(f), body).unwrap();
    }
    let out = dir.join("out");

    let (ok, err) = build_site(&root, &out, &[]);

    assert!(ok, "{err}");
    for residue in [
        "index.tmd~",
        "#index.tmd#",
        "index.tmd.orig",
        "patch.rej",
        "posts/draft/wip-figure.png",
        "posts/draft/data.csv",
    ] {
        assert!(
            !out.join(residue).exists(),
            "`{residue}` must not be published"
        );
    }
    assert!(
        out.join("posts/live/fig.png").is_file(),
        "a live post's folder ships"
    );
    assert!(
        out.join("posts/draft/shared.png").is_file(),
        "a file a published page references ships from a draft's folder too"
    );
}

// ---------------------------------------------------------------------------------------
// percent-encoded asset names
// ---------------------------------------------------------------------------------------
//
// A percent-encoded local asset reference (`![x](my%20image.png)`, the spelling VS Code
// inserts when a file whose name has spaces is dragged into the editor) must survive a
// portable `--out` build end to end. The dev server percent-decodes request paths and a
// static host decodes URLs the same way, so the validator and the asset copier must
// resolve the decoded file too: before the shared decode this shipped a folder that
// 404'd the image ("0 assets", exit 0, plus a false "local asset not found" error) while
// the preview showed the page intact.

#[test]
fn a_percent_encoded_asset_ships_and_its_emitted_src_resolves() {
    let dir = TempDir::new();
    fs::write(dir.join("my image.png"), "png-a").unwrap();
    fs::write(dir.join("other pic.png"), "png-b").unwrap();
    fs::write(
        dir.join("doc.tmd"),
        "---\ntitle: T\n---\n\n![spaced](my%20image.png)\n\n![control](<other pic.png>)\n",
    )
    .unwrap();
    let out_dir = dir.join("out");

    let out = taliesin()
        .arg("build")
        .arg(dir.join("doc.tmd"))
        .arg("--out")
        .arg(&out_dir)
        .output()
        .expect("run taliesin");
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert!(out.status.success(), "{stderr}");
    assert!(
        !stderr.contains("local asset not found"),
        "both files exist; the validator must decode the ref the way the preview does:\n{stderr}"
    );
    assert!(
        out_dir.join("my image.png").is_file(),
        "the percent-encoded ref bundles, under the decoded name a static host resolves"
    );
    assert!(
        out_dir.join("other pic.png").is_file(),
        "the angle-bracket control keeps working"
    );

    // Every local <img src> the built page emits resolves inside the folder. Read through
    // the walker (tags/attrs), never a substring scan: the inlined bundles build
    // `<img src="${e}"` out of string fragments, which only the walker knows is not markup.
    let html = fs::read_to_string(out_dir.join("index.html")).expect("read built page");
    let mut author_imgs = 0;
    for tag in taliesin_core::render::tags(&html) {
        if !tag.name.eq_ignore_ascii_case("img") {
            continue;
        }
        let Some(src) = taliesin_core::render::attrs(&tag)
            .find(|a| a.name.eq_ignore_ascii_case("src"))
            .map(|a| a.value)
        else {
            continue;
        };
        if src.starts_with("data:") {
            continue;
        }
        let on_disk = out_dir.join(taliesin_core::render::asset_fs_path(&src));
        assert!(
            on_disk.is_file(),
            "emitted src `{src}` must resolve inside the portable folder"
        );
        author_imgs += 1;
    }
    assert_eq!(author_imgs, 2, "both author images are on the page");
}

#[test]
fn a_percent_encoded_linked_source_deploys_in_a_site_build() {
    // The third resolution surface: `deploy_referenced_sources` ships source files
    // pages link to (a `.md` download). A `%20`-spelled link must find the on-disk
    // file and ship it under its decoded name, like the validator and the copier.
    let dir = TempDir::new();
    fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    fs::write(dir.join("my notes.md"), "# notes\n").unwrap();
    fs::write(
        dir.join("index.tmd"),
        "---\ntitle: Home\n---\n\n[the notes](my%20notes.md)\n",
    )
    .unwrap();
    let out = taliesin()
        .arg("build")
        .arg(&dir)
        .arg("--no-exec")
        .output()
        .expect("run taliesin");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        dir.join("_site").join("my notes.md").is_file(),
        "the %20-spelled linked source ships under its decoded name"
    );
}

/// A 1x1 RGBA PNG, so the build's size pass has a real header to read.
const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x02, 0x01, 0xa1, 0xd4, 0xd6, 0xe6, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// The entity twin of the percent case: an `&` in a file name reaches the finished page as
/// `R&amp;D.png`, and the walker handed that encoded text to every reader. The folder
/// shipped without the image (only `plain.png` was copied), the gate called it missing, the
/// image lost its intrinsic size, and the LCP hint moved on to the second image.
#[test]
fn an_ampersand_in_an_asset_name_ships_with_its_size_and_the_lcp_hint() {
    let dir = TempDir::new();
    fs::create_dir_all(dir.join("img")).unwrap();
    fs::write(dir.join("img/R&D.png"), PNG_1X1).unwrap();
    fs::write(dir.join("img/plain.png"), PNG_1X1).unwrap();
    fs::write(
        dir.join("doc.tmd"),
        "---\ntitle: T\n---\n\n![Chart of spend](img/R&D.png)\n\n![A second chart](img/plain.png)\n",
    )
    .unwrap();
    let out_dir = dir.join("out");
    let out = taliesin()
        .arg("build")
        .arg(dir.join("doc.tmd"))
        .arg("--out")
        .arg(&out_dir)
        .output()
        .expect("run taliesin");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(!stderr.contains("local asset not found"), "{stderr}");
    assert!(
        out_dir.join("img/R&D.png").is_file(),
        "the image ships under its own name"
    );

    let html = fs::read_to_string(out_dir.join("index.html")).expect("read built page");
    let first = taliesin_core::render::tags(&html)
        .find(|t| t.name.eq_ignore_ascii_case("img"))
        .expect("an image on the page");
    let get = |name: &str| {
        taliesin_core::render::attrs(&first)
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .map(|a| a.value.to_string())
    };
    assert_eq!(get("src").as_deref(), Some("img/R&D.png"), "{}", first.text);
    assert_eq!(get("width").as_deref(), Some("1"), "{}", first.text);
    assert_eq!(
        get("fetchpriority").as_deref(),
        Some("high"),
        "{}",
        first.text
    );
}

// ---------------------------------------------------------------------------------------
// the stale-output sweep
// ---------------------------------------------------------------------------------------
//
// A `_site` build mirrors the source tree, so a page or asset removed/renamed in the
// source must not linger in the output across rebuilds. The build sweeps the stale
// files it no longer produces — but leaves the dot/underscore deploy metadata it never
// emits (`.nojekyll`, `_headers`, a `.git` worktree), which the author placed on purpose.
//
// Because that sweep deletes, it may only run somewhere the build owns. The other half
// of this file pins the two refusals that bound it: an output directory holding files
// this build did not produce, and one that *contains* the source it is building.

/// `(exited_zero, stderr)` for one `build <dir> --out <out>`.
fn try_build(dir: &std::path::Path, out: &std::path::Path) -> (bool, String) {
    let res = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .arg("build")
        .arg(dir)
        .arg("--out")
        .arg(out)
        .output()
        .expect("run build");
    (
        res.status.success(),
        String::from_utf8_lossy(&res.stderr).into_owned(),
    )
}

fn build_ok(dir: &std::path::Path, out: &std::path::Path) {
    let (ok, err) = try_build(dir, out);
    assert!(ok, "build failed: {err}");
}

/// A minimal one-page project at `root`.
fn project(root: &std::path::Path) {
    fs::create_dir_all(root).unwrap();
    fs::write(root.join("_site.yml"), "title: Probe\n").unwrap();
    fs::write(root.join("index.tmd"), "---\ntitle: Home\n---\n\nHome.\n").unwrap();
}

#[test]
fn rebuild_sweeps_removed_page_and_asset_but_keeps_deploy_metadata() {
    let dir = TempDir::new();
    let out = dir.join("out");
    fs::write(dir.join("_site.yml"), "title: Sweep probe\n").unwrap();
    fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nHome.\n").unwrap();
    fs::create_dir_all(dir.join("posts")).unwrap();
    fs::write(
        dir.join("posts").join("old.tmd"),
        "---\ntitle: Old\n---\n\nGoing away.\n",
    )
    .unwrap();
    fs::write(dir.join("logo.png"), b"not-a-real-png").unwrap();

    build_ok(&dir, &out);
    assert!(
        out.join("posts").join("old.html").exists(),
        "first build writes the page"
    );
    assert!(
        out.join("logo.png").exists(),
        "first build mirrors the asset"
    );
    assert!(out.join("index.html").exists());

    // Deploy metadata the build never emits (dot/underscore) must survive a rebuild.
    fs::write(out.join(".nojekyll"), "").unwrap();
    fs::write(out.join("_headers"), "/*\n  X-Frame-Options: DENY\n").unwrap();

    // Remove a page + an asset from the source, then rebuild.
    fs::remove_file(dir.join("posts").join("old.tmd")).unwrap();
    fs::remove_file(dir.join("logo.png")).unwrap();
    build_ok(&dir, &out);

    assert!(
        !out.join("posts").join("old.html").exists(),
        "a removed page must be swept from the output"
    );
    assert!(
        !out.join("logo.png").exists(),
        "a removed asset must be swept from the output"
    );
    assert!(
        !out.join("posts").exists(),
        "an emptied output directory is pruned"
    );
    assert!(
        out.join("index.html").exists(),
        "a surviving page is still built"
    );
    assert!(
        out.join(".nojekyll").exists(),
        ".nojekyll (deploy metadata) must survive the sweep"
    );
    assert!(
        out.join("_headers").exists(),
        "_headers (deploy metadata) must survive the sweep"
    );
}

#[test]
fn build_refuses_an_output_directory_holding_files_it_did_not_produce() {
    // The ordinary GitHub Pages shape: `public/` already holds a CNAME, an unrelated
    // file and a media folder. The sweep would delete all three and exit 0.
    let dir = TempDir::new();
    let src = dir.join("blog");
    let out = dir.join("public");
    project(&src);
    fs::create_dir_all(out.join("photos")).unwrap();
    fs::write(out.join("CNAME"), "example.com\n").unwrap();
    fs::write(out.join("thesis.txt"), "thesis\n").unwrap();
    fs::write(out.join("photos").join("cat.jpg"), b"jpeg").unwrap();

    let (ok, err) = try_build(&src, &out);

    assert!(
        !ok,
        "must not build into a directory it does not own: {err}"
    );
    assert!(
        err.contains("CNAME"),
        "the refusal must name what it found: {err}"
    );
    for kept in ["CNAME", "thesis.txt", "photos/cat.jpg"] {
        assert!(
            out.join(kept).is_file(),
            "{kept} must survive a refused build: {err}"
        );
    }
    assert!(
        !out.join("index.html").exists(),
        "a refused build writes nothing: {err}"
    );
}

#[test]
fn build_refuses_an_output_directory_that_contains_the_source() {
    // `taliesin build myblog --out .` from the parent, the natural deploy-to-repo-root
    // spelling: the sweep walks down into `myblog/` and deletes the sources themselves.
    let dir = TempDir::new();
    let src = dir.join("myblog");
    project(&src);
    fs::write(src.join("post.tmd"), "---\ntitle: P\n---\n\nPost.\n").unwrap();
    fs::write(src.join("README.md"), "# readme\n").unwrap();

    let (ok, err) = try_build(&src, &dir);

    assert!(!ok, "must not build into an ancestor of the source: {err}");
    assert!(
        err.contains("contains the source directory"),
        "the refusal must name the containment, not just the foreign files: {err}"
    );
    for kept in ["_site.yml", "index.tmd", "post.tmd", "README.md"] {
        assert!(
            src.join(kept).is_file(),
            "{kept} must survive a refused build: {err}"
        );
    }
    assert!(
        !dir.join("index.html").exists(),
        "a refused build writes nothing: {err}"
    );
}

#[test]
fn an_output_directory_from_an_earlier_binary_is_still_recognised() {
    // The refusal is bookkeeping this build only started keeping on 2026-08-13. Every
    // `_site/` and every live deploy folder written before that carries no marker, and
    // refusing them all once would be a worse bug than the one being fixed. The asset
    // bundle is the standing evidence: nothing but a Taliesin build writes
    // `_assets/app.<hash>.css`.
    let dir = TempDir::new();
    let src = dir.join("blog");
    let out = dir.join("public");
    project(&src);
    fs::write(src.join("gone.tmd"), "---\ntitle: Gone\n---\n\nGoing.\n").unwrap();

    build_ok(&src, &out);
    fs::remove_file(out.join(".taliesin-build")).expect("the build claims its output");
    fs::remove_file(src.join("gone.tmd")).unwrap();

    let (ok, err) = try_build(&src, &out);

    assert!(ok, "an unmarked prior output must still build: {err}");
    assert!(
        !out.join("gone.html").exists(),
        "and must still sweep what it no longer produces: {err}"
    );
}

#[test]
fn a_foreign_app_stylesheet_does_not_claim_the_output_directory() {
    // The fallback above recognises `_assets/app.<hash>.css` because nothing but a
    // Taliesin build writes that name, but only the *hashed* shape is exclusive.
    // `app.min.css` is one of the most conventional stylesheet names there is, and a
    // webpack/parcel `app.<contenthash>.css` is another; matching those handed the sweep
    // a stranger's directory and deleted their files with an exit-0 build.
    let dir = TempDir::new();
    let src = dir.join("blog");
    let out = dir.join("dist");
    project(&src);
    fs::create_dir_all(out.join("_assets")).unwrap();
    fs::write(out.join("_assets").join("app.min.css"), "body{}").unwrap();
    fs::write(out.join("precious.txt"), "hi\n").unwrap();

    let (ok, err) = try_build(&src, &out);

    assert!(
        !ok,
        "a foreign `_assets/app.min.css` must not claim the directory: {err}"
    );
    assert!(
        out.join("precious.txt").is_file(),
        "a refused build must touch nothing: {err}"
    );
    assert!(
        out.join("_assets").join("app.min.css").is_file(),
        "including the file it mistook for its own: {err}"
    );
    assert!(
        !out.join("index.html").exists(),
        "and writes nothing: {err}"
    );
}

#[test]
fn a_deploy_metadata_only_output_directory_is_still_usable() {
    // The boundary the refusal turns on: `.nojekyll`, `_headers` and a `.git` worktree
    // are exactly what the sweep already promises never to touch, so a deploy folder
    // holding only those is not a stranger's directory and must still build.
    let dir = TempDir::new();
    let src = dir.join("blog");
    let out = dir.join("public");
    project(&src);
    fs::create_dir_all(out.join(".git")).unwrap();
    fs::write(out.join(".git").join("HEAD"), "ref: refs/heads/gh-pages\n").unwrap();
    fs::write(out.join(".nojekyll"), "").unwrap();
    fs::write(out.join("_headers"), "/*\n  X-Frame-Options: DENY\n").unwrap();

    let (ok, err) = try_build(&src, &out);

    assert!(ok, "a deploy-metadata-only directory must build: {err}");
    assert!(out.join("index.html").is_file(), "the page is written");
    assert!(out.join(".git").join("HEAD").is_file(), ".git survives");
    assert!(out.join(".nojekyll").is_file(), ".nojekyll survives");
    assert!(out.join("_headers").is_file(), "_headers survives");
}
// ---------------------------------------------------------------------------------------
// cell figures as files
// ---------------------------------------------------------------------------------------

/// A matplotlib figure is a light and a dark inline image in the kernel's output. A site
/// build writes each as a file and links the pair as one `<picture>`, so a reader downloads
/// the copy their device theme picks; a single-file build has no folder to write into and
/// keeps them inline.
#[test]
fn a_site_build_writes_figures_as_files_and_a_single_file_build_inlines_them() {
    let Some(py) = crate::support::live_python() else {
        return;
    };
    let base = TempDir::new();
    let root = base.join("src");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("_site.yml"), "title: Figs\n").unwrap();
    let page = "---\ntitle: Figs\n---\n\n```{python}\nimport matplotlib.pyplot as plt\nplt.plot([1, 2, 3])\nplt.show()\n```\n";
    fs::write(root.join("index.tmd"), page).unwrap();
    let build = |args: &[&Path]| {
        let o = Command::new(env!("CARGO_BIN_EXE_taliesin"))
            .arg("build")
            .args(args)
            .env("TALIESIN_PYTHON", &py)
            .output()
            .expect("run build");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };

    let out = base.join("out");
    build(&[&root, Path::new("--out"), &out]);
    let html = fs::read_to_string(out.join("index.html")).unwrap();
    assert!(!html.contains("data:image/png"), "a figure stayed inline");
    let tags: Vec<_> = taliesin_core::render::tags(&html).collect();
    let value = |t: &taliesin_core::render::Tag<'_>, name: &str| {
        taliesin_core::render::attrs(t)
            .find(|a| a.name == name)
            .map(|a| a.value.into_owned())
    };
    let source = tags
        .iter()
        .find(|t| t.name == "source")
        .expect("a <source>");
    let img = tags
        .iter()
        .find(|t| value(t, "class").as_deref() == Some("tali-fig"))
        .expect("the figure <img>");
    for href in [value(source, "srcset").unwrap(), value(img, "src").unwrap()] {
        let name = href
            .strip_prefix("_assets/")
            .expect("a root page links _assets/");
        assert!(name.starts_with("fig.") && name.ends_with(".png"), "{href}");
        assert!(out.join(&href).is_file(), "{href} was not written");
    }
    assert_ne!(
        value(source, "srcset"),
        value(img, "src"),
        "two files, light and dark"
    );
    assert!(value(img, "width").is_some() && value(img, "height").is_some());
    assert_eq!(tags.iter().filter(|t| t.name == "picture").count(), 1);

    // the same page built as one file keeps the pair inline
    let single = base.join("single.html");
    build(&[&root.join("index.tmd"), &single]);
    let single_html = fs::read_to_string(&single).unwrap();
    assert!(
        single_html.contains("data:image/png;base64,"),
        "a single file must stay self-contained"
    );
    assert!(!single_html.contains("<picture"), "no files, no <picture>");
}
