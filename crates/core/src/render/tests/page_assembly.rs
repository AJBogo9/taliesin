//! The finished page: what `build` inlines and gates, and what only the preview ships.

use super::*;

/// The page-assembly gates decide from MARKUP, never from text that merely shows it. Each
/// read the finished body with a substring `contains`, so prose documenting the construct
/// shipped its payload: `<span class="katex">` in inline code cost a math-free page 369 KB
/// of KaTeX, `<script type="application/tali-js">` cost d3, Plot and the cell runtime, and `<nav id="TOC">` on
/// a `toc: false` page drew a "Skip to table of contents" link to an anchor that is not
/// there. The last document is the control: the real constructs still ship everything.
#[test]
fn page_payload_gates_read_markup_and_not_text_that_shows_it() {
    let shows = render_document(
        "---\ntitle: Docs\ntoc: false\n---\n\n\
         KaTeX wraps math in `<span class=\"katex\">`, \
         a cell ships as `<script type=\"application/tali-js\">`, and the rail is \
         `<nav id=\"TOC\">`.\n",
    );
    let page = built_page(&shows, "docs");
    let skip_to_toc =
        |page: &str| tags(page).any(|t| attr_value(&t, "href").as_deref() == Some("#TOC"));
    assert!(!page.contains(&KATEX_CSS[..400]), "KaTeX shipped for text");
    assert!(!page.contains("d3js.org"), "d3 shipped for text");
    assert!(
        !page.contains("tali-js cell error:"),
        "the cell runtime shipped for text"
    );
    assert!(
        !skip_to_toc(&page),
        "a skip link to a TOC that is not there"
    );

    let real = render_document(
        "---\ntitle: Real\ntoc: true\n---\n\n## One\n\n$x^2$\n\n## Two\n\n\
         ## Three\n\n\
         ```{js}\nconst x = 1;\n```\n",
    );
    let page = built_page(&real, "real");
    assert!(page.contains(&KATEX_CSS[..400]), "real math ships KaTeX");
    assert!(page.contains("d3js.org"), "a real cell ships d3");
    assert!(page.contains("tali-js cell error:"), "and its runtime");
    assert!(skip_to_toc(&page), "a real TOC keeps its skip link");
}

#[test]
fn static_page_has_no_dead_click_to_source_outline() {
    // A built/rendered static page is a read-only view with no editor bridge, so it must
    // NOT ship the click-to-source click handler (it drew a `.tali-hl` outline on every
    // click + console.logged with nothing listening). Click-to-source lives only in the
    // live preview (client.js wires it to the editor).
    let html = render_html_page("# Title\n\nBody.\n", "fallback");
    assert!(
        !html.contains("Click any block"),
        "static page still ships the click-to-source handler"
    );
    assert!(
        !html.contains("console.log('block'"),
        "static page still logs click-to-source to the console"
    );
}

/// Focus/reading mode **and page-level fullscreen are removed** (owner ruling 2026-07-28), and
/// this pins that they stay removed. Focus mode hid `.tali-site-nav` / `.tali-site-footer` /
/// `#TOC` and re-centred the column, but measured against a built book chapter it changed
/// *nothing*: item 76 took the rail, a book's chrome is `.tali-book-topbar` (never
/// `.tali-site-nav`), and its `.tali-book-sidebar` lives inside the `hidden` drawer. The ruling
/// extends that to every page kind, and to fullscreen with it: static chrome is not a
/// distraction, so neither toggle earned its place on a page that is read rather than presented.
///
/// The slide deck kept its own fullscreen until the engine was cut on 2026-08-08; the
/// removed page-level implementation always early-returned on `.tali-deck`, so the two never
/// shared code and this needle was always about the page.
#[test]
fn assembled_page_ships_neither_focus_mode_nor_fullscreen() {
    let page = render_html_page("# Title\n\nProse to read.\n", "doc");
    // `body.tali-focus`, not a bare `tali-focus`: `--tali-focus` is the live focus-RING token
    // in tokens.css, so the bare needle would match on a page that has no focus mode at all.
    for needle in ["taliInitFocusMode", "body.tali-focus", "__taliFocus"] {
        assert!(
            !page.contains(needle),
            "focus mode was removed but `{needle}` is still shipped"
        );
    }
    // `requestFullscreen` gets its own needle rather than joining the loop above, so it is
    // asserted where the content gating is real: a
    // Build-mode page, not the preview's bundle, which ships every core
    // enhancer unconditionally so a live-diff edit can gain any construct without a
    // reload.
    //
    // It is asserted against the WHOLE ASSEMBLED PAGE, not against
    // `code_scripts_for` alone: that helper covers only the content-gated enhancer bundle,
    // so page-level fullscreen reintroduced in `web-client/client.js`, in `page.rs`'s own
    // inline bootstrap, or in `tali-js.js` would sail straight past it. A Build-mode
    // assembled prose page contains zero `requestFullscreen`, measured, so the strong form
    // is available and is what runs here.
    let built_prose = render_html_page("# Title\n\nProse to read.\n", "doc");
    assert!(
        !built_prose.contains("requestFullscreen"),
        "a built page that is not a deck must not ship requestFullscreen: {built_prose}"
    );
}

/// `build <file.tmd>` inlines the framework stylesheet, and until 2026-08-09 it inlined it
/// RAW. Measured on a prose page: 274,966 bytes shipped, 244,662 of them stylesheet, and
/// 41,823 of THAT developer comments addressed to whoever next edits `base.css`. The
/// multi-page build has run the same constants through [`crate::minify_css`] since it grew a
/// shared `_assets/` bundle; the single-file path, the verb a first user reaches for, was
/// simply never pointed at it, so it produced the worse artifact.
#[test]
fn a_standalone_page_minifies_the_css_it_inlines() {
    let page = render_html_page(
        "---\ntitle: Prose\n---\n\nJust prose: no math, no cells.\n",
        "doc",
    );
    // The largest `<style>` block, not the first: a page with a `theme:` emits its own
    // small one, and which lands first is a template-ordering detail this test does not own.
    let css = page
        .split("<style>")
        .skip(1)
        .filter_map(|rest| rest.split_once("</style>").map(|(css, _)| css))
        .max_by_key(|css| css.len())
        .expect("a standalone page inlines its framework CSS");

    assert!(
        !css.contains("/*"),
        "the inlined stylesheet still carries developer comments"
    );
    let raw = format!(
        "{}{}{}{}",
        super::TOKENS_CSS,
        super::TOKENS_DARK_CSS,
        super::BASE_CSS,
        super::DARK_CSS
    );
    // Anti-vacuity, and the reason the comment check alone is not enough: `raw` is the
    // token, base, and dark sheets as written, comments included, so the saving has to be
    // asserted in bytes or a regression that stripped nothing would read as a pass.
    // Measured 2026-12-08, after the web fonts were cut: 82,122 B raw -> 23,501 B inlined,
    // a 58,621 B saving, almost all of it comments. 40,000 leaves a margin under that.
    assert!(
        raw.len() > css.len() + 40_000,
        "the inlined CSS ({} B) must be materially smaller than the {} B of constants it is \
         built from",
        css.len(),
        raw.len()
    );
}

#[test]
fn a_dated_post_wraps_its_reading_content_in_an_article_landmark() {
    // PA-M2: a dated post is a self-contained syndicatable unit — an <article> landmark inside
    // <main>. An undated page (listing / section / generic) stays plain <main> content.
    let post = render_html_page(
        "---\ntitle: A Post\ndate: 2026-05-15\n---\n\nBody text here.\n",
        "fb",
    );
    assert!(
        post.contains("<main id=\"tali-main\" tabindex=\"-1\">\n<article>"),
        "the article opens right inside <main>: {post}"
    );
    assert!(
        post.contains("</article>\n</main>"),
        "the article closes just inside </main>: {post}"
    );

    let page = render_html_page("---\ntitle: A Page\n---\n\nBody text here.\n", "fb");
    assert!(
        !page.contains("<article>"),
        "an undated page is not an article landmark: {page}"
    );
}

#[test]
fn typography_polish_css_ships() {
    let page = render_html_page("# Title\n\nSome prose.\n", "doc");
    assert!(
        page.contains("text-wrap: pretty"),
        "pretty wrap rule must ship"
    );
    assert!(
        page.contains("text-wrap: balance"),
        "balance rule must ship"
    );
}

#[test]
fn a_page_without_math_declares_no_web_font() {
    let doc = render_document("Body prose.\n");
    let page = built_page(&doc, "stem");
    assert!(
        !page.contains("@font-face"),
        "a prose page declares a web font; the faces are the reader's own"
    );
    assert!(
        !page.contains("data:font/"),
        "a prose page inlines font bytes"
    );
}

/// The `content` of the page's `<meta name="referrer">`, read through the tag walker;
/// `None` when the page has none.
fn referrer_meta(html: &str) -> Option<String> {
    tags(html)
        .filter(|t| t.name.eq_ignore_ascii_case("meta"))
        .find_map(|t| {
            let a: Vec<Attr> = attrs(&t).collect();
            a.iter()
                .any(|x| x.name == "name" && x.value == "referrer")
                .then(|| {
                    a.iter()
                        .find(|x| x.name == "content")
                        .map_or(String::new(), |x| x.value.to_string())
                })
        })
}

/// `no-referrer` guards the PREVIEW (281d5b89: its session token must not leak through
/// `Referer`) and nothing else. A built page leaves the policy to its host: with the tag,
/// every site the blog links to, the owner's own repositories included, counted its
/// readers as direct traffic. Both directions are pinned, on both build assemblers.
#[test]
fn only_the_preview_sends_no_referrer() {
    let preview = assemble_html_page(&PageParts {
        mode: OutputMode::Preview,
        body: "<p>x</p>",
        ..PageParts::defaults()
    });
    assert_eq!(referrer_meta(&preview).as_deref(), Some("no-referrer"));

    let build = assemble_html_page(&PageParts {
        mode: OutputMode::Build,
        body: "<p>x</p>",
        ..PageParts::defaults()
    });
    assert_eq!(referrer_meta(&build), None, "{build}");

    // `build <file.tmd>`: the one assembler every built page goes through.
    let single = render_html_page("---\ntitle: T\ndate: 2026-05-15\n---\n\nx\n", "T");
    assert_eq!(referrer_meta(&single), None, "{single}");

    // `build <dir>`: a site page in its chrome, linking `_assets/`.
    let root = TempDir::with_files(&[
        ("_site.yml", "title: J\nurl: https://ex.com\n"),
        (
            "p.tmd",
            "---\ntitle: P\n---\n\n[out](https://github.com/)\n",
        ),
    ]);
    let site = crate::site::Site::discover(&root);
    let page = site.render_page("p.tmd").unwrap();
    assert_eq!(referrer_meta(&page), None, "{page}");
}

/// A `{js}` cell added mid-session gets its libraries (audit finding 04).
///
/// `assemble_html_page` gated the vendored d3 + Observable Plot on `has_js_cells(p.body)`
/// in BOTH asset modes, with no reference to `OutputMode`. In a live preview that body is
/// whatever the page had when the tab loaded, so the edit that adds a page's FIRST `{js}`
/// cell hot-swaps a cell that calls `Plot.plot(...)` into a document whose head has no
/// Plot: measured `typeof d3 === "undefined"` on that edit and `"object"` after a manual
/// reload. `code_scripts_for`'s own doc comment asserted the opposite ("the always-on
/// KaTeX/d3 in preview"), so the claim was in the tree and only the behaviour was missing.
///
/// Preview is a loopback dev server and the bytes are already on disk; the correctness of a
/// live edit outranks a first-paint saving that only ever applied to a page the author is
/// in the act of adding a cell to. **Build stays content-gated** — that is the path a
/// reader pays for, and it is correct there because the body is final.
///
/// Asserted on the emitted shell rather than in a browser: wave 6 removed the headless
/// browser net, so this pins the server-side property the client depends on.
#[test]
fn preview_ships_the_js_libs_before_the_page_has_a_js_cell() {
    const NO_CELLS: &str = "<p data-block-id=\"b-1\">Prose only, no cells at all.</p>";
    assert!(
        !has_js_cells(NO_CELLS),
        "the fixture must have no {{js}} cells, or this test proves nothing"
    );

    // Preview: the libs ship anyway, so the NEXT edit can add a cell that uses them.
    let preview = assemble_html_page(&PageParts {
        mode: OutputMode::Preview,
        body: NO_CELLS,
        ..PageParts::defaults()
    });
    assert!(
        preview.contains("d3.min.js") || preview.contains("__d3"),
        "preview must ship the vendored d3/Plot bundle before a cell needs it"
    );
    assert!(
        preview.contains(&js_cell_head()),
        "preview must emit js_cell_head() unconditionally"
    );

    // Build: still content-gated. A reader's page must not carry ~490 KB it cannot use.
    let build = assemble_html_page(&PageParts {
        mode: OutputMode::Build,
        body: NO_CELLS,
        ..PageParts::defaults()
    });
    assert!(
        !build.contains(&js_cell_head()),
        "a static build with no {{js}} cell must NOT inline d3 + Plot"
    );

    // …and a Build page that DOES have a cell still gets them, so the gate still works.
    //
    // The body comes from a REAL render, not a hand-written marker: rendering the cell tests
    // the marker the emitter really produces rather than this test's guess at it.
    let cell_body = render_document("```{js}\nreturn 1;\n```\n").body_html();
    assert!(
        has_js_cells(&cell_body),
        "the rendered fixture must contain a {{js}} cell: {cell_body}"
    );
    let with_cell = assemble_html_page(&PageParts {
        mode: OutputMode::Build,
        body: &cell_body,
        ..PageParts::defaults()
    });
    assert!(
        with_cell.contains(&js_cell_head()),
        "the Build content-gate must still fire on a page that has a {{js}} cell"
    );
}

/// A site-build page (External assets), with a navbar the way `Site::page_chrome` hands it
/// over: the preview-style inline toggle script, which the build must swap for the mark.
fn site_build_page(src: &str, head: &str) -> String {
    let chrome = SiteCtx {
        navbar_html: "<header><button id=\"tali-nav-toggle\"></button>\
                      <div id=\"tali-nav-links\"></div></header>"
            .into(),
        nav_script: format!("<script>{}</script>", crate::site::NAV_TOGGLE_JS),
        ..SiteCtx::default()
    };
    let mut doc = render_document(src);
    doc.head = head.to_string();
    render_doc_to_page(
        &doc,
        "doc",
        Some(&chrome),
        AssetMode::External(ExternalAssets {
            app_css: "_assets/app.css",
            katex_css: "_assets/katex.css",
            app_js: "_assets/app.js",
            jslibs_js: "_assets/jslibs.js",
        }),
    )
}

/// The registry ships in `app.js`, and inline only where something runs before `app.js`
/// does: a `{js}` cell, or markup that names `taliEnhancers`. A single-file build has no
/// `app.js` and keeps it inline.
#[test]
fn a_built_page_without_js_cells_or_head_markup_has_no_inline_registry() {
    const GUARD: &str = "if (window.taliEnhancers) return;";
    let plain = site_build_page("# T\n\nProse.\n", "");
    assert!(
        !plain.contains(GUARD),
        "a plain site page inlined the registry"
    );

    let cell = site_build_page("# T\n\n```{js}\nconst x = 1;\n```\n", "");
    let reg = cell.find(GUARD).expect("a {js} page inlines the registry");
    let runtime = cell.find("tali-js cell error:").expect("the cell runtime");
    assert!(reg < runtime, "the registry must precede tali-js");

    let hooked = site_build_page(
        "# T\n\nProse.\n",
        "<script>window.taliEnhancers.register(function(){})</script>",
    );
    let reg = hooked
        .find(GUARD)
        .expect("head markup that names the registry");
    assert!(reg < hooked.find("register(function(){})").unwrap());

    assert!(
        render_html_page("# T\n\nProse.\n", "doc").contains(GUARD),
        "a single-file build keeps the registry inline"
    );
}

#[test]
fn a_site_build_page_has_no_inline_nav_toggle() {
    let page = site_build_page("# T\n\nProse.\n", "");
    assert!(
        !page.contains("tali-nav-toggle'"),
        "the toggle script must not be inline in a site build"
    );
    assert!(
        page.contains("classList.add('tali-nav-wired')"),
        "the mark that keeps the stacked TOC out of first paint stays inline"
    );
    assert!(
        !page.contains("navWired"),
        "only the mark is inline, not the wiring"
    );
    let app = site_app_js();
    for need in ["getElementById('tali-nav-toggle')", "tali-nav-wired"] {
        assert!(app.contains(need), "app.js lacks the toggle: `{need}`");
    }
}
