//! Feature coverage for *iterating* on the author's
//! tech-blog (https://andreasbogossian.com). Three corpus posts come straight
//! from it: `em-algorithm`, `pca-geometry`, and `fourier-transform`.
//!
//! Each test locks in a slice of the per-post / per-site feature surface you'd
//! actually exercise in the edit-preview loop (math, callouts, citations,
//! `{js}`-as-live-output, listings, the about page, includes, leak-free whole-doc
//! rendering), all asserted against the *real* blog documents. Synthetic-input
//! unit tests for the same features live in the render module's `tests/`.
//!
//! History: this file used to also carry `#[ignore]`d tests marking known
//! feature gaps; every one of those gaps has since been closed, so only the
//! locked-in surface remains.

use crate::support::{RenderPage, corpus_dir, count_tags, find_tag, has_element, has_tag};
use std::fs;
use taliesin_core::{Site, render_document_scoped_with_site};

/// Render a corpus post (resolving its includes) and return the body HTML.
fn render_post(rel: &str) -> String {
    let path = corpus_dir().join(rel);
    let base = path.parent().unwrap();
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {rel}: {e}"));
    render_document_scoped_with_site(&src, base, None).body_html()
}

/// Shortcode / fenced-div / cell-option / attribute markers that must never
/// reach the output: if any leak, the live preview shows raw source instead
/// of rendered content.
fn assert_no_source_leaks(label: &str, html: &str) {
    for marker in [
        "{{<",
        ":::",
        "\n#|",
        "//|",
        "{#eq-",
        "{#sec-",
        "language-=html",
    ] {
        assert!(
            !html.contains(marker),
            "{label}: source marker {marker:?} leaked into rendered output"
        );
    }
}

// ---------------------------------------------------------------------------
// Per-post rendering features (math, callouts, citations, code-fold, `{js}` cells).
// ---------------------------------------------------------------------------

/// The three blog posts in the corpus all render to substantial, leak-free HTML.
/// This is the load-bearing guarantee for using taliesin as the edit-preview
/// loop while writing a post.
#[test]
fn tech_blog_posts_render_leak_free() {
    for post in [
        "tech-blog/posts/em-algorithm/index.tmd",
        "tech-blog/posts/pca-geometry/index.tmd",
        "tech-blog/posts/fourier-transform/index.tmd",
    ] {
        let html = render_post(post);
        assert!(
            html.len() > 2_000,
            "{post}: suspiciously small output ({} bytes)",
            html.len()
        );
        assert_no_source_leaks(post, &html);
    }
}

/// `em-algorithm` exercises the heavy-math feature set: inline `$...$`, display
/// `$$...$$`, and `\begin{align*}` blocks all reach KaTeX.
#[test]
fn math_renders_inline_display_and_align() {
    let html = render_post("tech-blog/posts/em-algorithm/index.tmd");
    assert!(
        has_tag(&html, "*", &[("class", "katex")]),
        "no inline KaTeX spans rendered"
    );
    assert!(
        html.contains("katex-display"),
        "no display-math (`$$`/align) rendered"
    );
    // sanity: this post is math-dense, so there should be many spans
    assert!(
        count_tags(&html, "*", &[("class", "katex")]) > 20,
        "far fewer KaTeX spans than expected"
    );
}

/// Callouts (`::: {.callout-note ...}`) render with a title and body, and the
/// fenced-div markers do not leak.
#[test]
fn callout_renders_with_title_and_body() {
    let html = render_post("tech-blog/posts/em-algorithm/index.tmd");
    assert!(html.contains("callout-note"), "callout-note class missing");
    assert!(
        has_tag(&html, "*", &[("class", "callout-title")]),
        "callout title missing"
    );
    assert!(
        html.contains("Notation used in this post"),
        "callout title text missing"
    );
    assert!(
        has_tag(&html, "*", &[("class", "callout-body")]),
        "callout body missing"
    );
}

/// Citations (`[@key]`, `[@key, chap. 9]`) become numbered links and a CSL
/// References section is generated at the end.
#[test]
fn citations_resolve_and_emit_references_section() {
    let html = render_post("tech-blog/posts/em-algorithm/index.tmd");
    assert!(
        has_tag(&html, "*", &[("href", "#ref-bishop2006pattern")]),
        "citation did not become an anchor to the reference"
    );
    assert!(
        has_element(&html, "h2", &[], "References</h2>"),
        "References section not generated"
    );
    assert!(
        has_tag(&html, "*", &[("id", "ref-bishop2006pattern")]) && html.contains("csl-entry"),
        "CSL reference entry missing"
    );
}

/// A callout with `collapse="true"` renders as a native `<details>` with the
/// title as its `<summary>`, so it is collapsible without any JavaScript.
#[test]
fn callout_collapse_renders_as_details() {
    let html = render_post("tech-blog/posts/em-algorithm/index.tmd");
    assert!(
        html.contains("callout-collapse"),
        "collapsible callout class missing"
    );
    // <details>/<summary> structure with the title as the summary (a kind icon now
    // precedes the title text inside the summary).
    assert!(
        html.contains("<details><summary class=\"callout-title\">")
            && html.contains("Notation used in this post</summary>"),
        "collapsible callout is not a <details>/<summary>"
    );
}

/// A code cell with `#| code-fold: true` wraps its listing in a `<details>`,
/// using `code-summary` as the disclosure label.
#[test]
fn code_fold_wraps_listing_in_details() {
    let html = render_post("tech-blog/posts/pca-geometry/index.tmd");
    assert!(
        has_tag(&html, "*", &[("class", "tali-code-fold")]),
        "code-fold did not produce a <details>"
    );
    assert!(
        has_element(
            &html,
            "summary",
            &[],
            "How the data was generated</summary>"
        ),
        "code-summary label missing from folded code"
    );
    // the folded listing still carries its block id (click-to-source intact)
    assert!(
        has_tag(&html, "details", &[("data-block-id", "*")]),
        "folded code lost its block data attributes"
    );
}

/// `code-fold: true` with no `code-summary` falls back to the "Code" label.
#[test]
fn code_fold_defaults_to_code_label() {
    let html = render_post("tech-blog/posts/em-algorithm/index.tmd");
    assert!(
        has_tag(&html, "*", &[("class", "tali-code-fold")]),
        "code-fold did not produce a <details>"
    );
    assert!(
        // The fallback label is a plain <summary>, exactly like an authored `code-summary:`.
        has_element(&html, "summary", &[], "Code</summary>"),
        "default code-fold label missing"
    );
}

/// `{js}` cells render as live placeholders (run client-side by the tali-js
/// enhancer), not static highlighted source. Each emits a target div + an
/// `application/tali-js` script, and `//|` option lines are stripped.
#[test]
fn js_cells_render_as_live_placeholders() {
    let html = render_post("tech-blog/posts/fourier-transform/index.tmd");
    assert!(
        has_tag(&html, "*", &[("class", "cell tali-js-cell")]),
        "js cell not emitted as a live placeholder"
    );
    assert!(
        has_tag(&html, "script", &[("type", "application/tali-js")]),
        "js cell missing its tali-js script"
    );
    assert!(
        !html.contains("ojs-module-contents"),
        "the OJS wire format must be gone"
    );
    assert!(
        !html.contains("//| input"),
        "js cell-option line leaked into output"
    );
}

/// A page with `{js}` cells ships the vendored d3 + Plot libs (never the Observable
/// runtime); a prose-only page ships neither.
#[test]
fn js_page_ships_libs_when_cells_present() {
    let dir = corpus_dir().join("tech-blog/posts/fourier-transform");
    let src = std::fs::read_to_string(dir.join("index.tmd")).unwrap();
    let doc = taliesin_core::render_document_scoped_with_site(&src, &dir, None);
    let page =
        taliesin_core::render_doc_to_page(&doc, "post", None, taliesin_core::AssetMode::Inline);
    assert!(
        page.contains("@observablehq/plot") && page.contains("d3js.org"),
        "vendored Plot/d3 not shipped on a page with {{js}} cells"
    );
    assert!(
        !page.contains("quarto-ojs-runtime") && !page.contains("window._ojs"),
        "the Observable runtime must be gone"
    );

    // A doc with no live cells must not pay for the (large) libs — asserted on the STATIC
    // BUILD, which is the page a reader downloads and the only place the weight is a cost.
    //
    // This used to ask `render_html_page`, which is an `OutputMode::Preview` API ("the
    // in-process full-page API ships everything, like a preview"). The `{js}` libs were the
    // one asset that ignored that distinction and content-gated in both modes, which is the
    // defect audit finding 04 recorded: in a live preview the gate reads the body the tab
    // loaded with, so the edit adding a page's FIRST `{js}` cell produced a cell calling
    // `Plot.plot(...)` against a head with no Plot. Preview now ships them unconditionally
    // like every other enhancer, so the weight claim moves to the mode that makes it.
    let doc = taliesin_core::render_document("---\ntitle: x\n---\n\nJust prose, no cells.\n");
    let built =
        taliesin_core::render_doc_to_page(&doc, "p", None, taliesin_core::AssetMode::Inline);
    assert!(
        !built.contains("@observablehq/plot"),
        "Plot shipped in a static build of a doc with no cells"
    );

    // The preview counterpart, stated so the asymmetry is deliberate rather than a gap.
    let body = doc.body_html();
    let previewed = taliesin_core::assemble_html_page(&taliesin_core::PageParts {
        mode: taliesin_core::OutputMode::Preview,
        body: &body,
        ..taliesin_core::PageParts::defaults()
    });
    assert!(
        previewed.contains("@observablehq/plot"),
        "preview must ship Plot before a cell exists, or the edit that adds the first \
         {{js}} cell renders against a head with no Plot"
    );
}

// ---------------------------------------------------------------------------
// Site-level + cross-document features (raw-HTML passthrough end-to-end,
// equation/figure cross-refs, listings, about, includes, favicon, 404).
// ---------------------------------------------------------------------------

/// The raw-HTML audio players in `fourier-transform` reach the output as live
/// `<audio>`/`<source>` elements (end-to-end, through the real post).
#[test]
fn fourier_audio_players_render_live() {
    let html = render_post("tech-blog/posts/fourier-transform/index.tmd");
    assert!(
        has_tag(&html, "audio", &[("controls", "*")]),
        "audio players not passed through"
    );
    assert!(
        has_tag(&html, "*", &[("src", "chord.wav")]),
        "audio source reference missing"
    );
    assert!(!html.contains("&lt;audio"), "audio markup was escaped");
}

/// End-to-end in `fourier-transform`: the labelled equation gets `id="eq-dft"`
/// and the `@eq-dft` cross-reference resolves to a numbered "Equation N" link.
#[test]
fn equation_crossref_resolves_to_number() {
    let html = render_post("tech-blog/posts/fourier-transform/index.tmd");
    assert!(
        has_tag(&html, "*", &[("id", "eq-dft")]),
        "labelled equation id missing"
    );
    assert!(!html.contains("{#eq-dft}"), "equation label leaked as text");
    assert!(
        has_element(
            &html,
            "a",
            &[("href", "#eq-dft"), ("class", "tali-xref")],
            "Equation&nbsp;1</a>"
        ),
        "@eq-dft did not resolve to a numbered Equation link"
    );
}

/// A `listing:` page (the blog index, projects index, and the homepage's "recent
/// posts") crawls its `contents:` directory and emits post cards. This is a
/// site-level feature, so it's exercised through `Site` against the real blog.
#[test]
fn listing_frontmatter_emits_post_cards() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));

    // The blog index lists every post as a card, newest-first. It uses the reading-first
    // `type: list` layout (stacked rows → class `tali-listing-default`), NOT the grid.
    // Match the emitted class ATTRIBUTE: the inlined site.css names every class as a bare
    // rule selector, so a `contains("tali-listing-grid")` would pass vacuously off the CSS.
    let blog = site.render_page("blog.tmd").expect("blog renders");
    assert!(
        has_tag(
            &blog,
            "*",
            &[("class", "tali-listing tali-listing-default")]
        ) && !blog.contains("class=\"tali-listing tali-listing-grid\""),
        "blog: reading-first list layout not emitted"
    );
    let card_count = count_tags(&blog, "*", &[("class", "tali-card")]);
    assert!(
        card_count >= 5,
        "blog: expected a card per post, got {card_count}"
    );
    // Cards link to the built `.html`, show a card title, and a category badge.
    assert!(
        has_tag(&blog, "*", &[("href", "posts/em-algorithm/index.html")]),
        "blog: post card link not rewritten to .html"
    );
    assert!(blog.contains("tali-card-title"), "blog: card has no title");
    // No category chips on a row: they went 2026-08-15 with spec §9's cut #12. Page-level
    // `categories:` front matter SURVIVES and still tags the Atom feed; what went is the
    // chip row on the listing itself.
    assert!(
        !blog.contains("class=\"tali-cat\""),
        "blog: a listing row must not carry category chips"
    );
    // Newest-first: the latest-dated post's card precedes an older one.
    let fourier = blog.find("posts/fourier-transform/").unwrap(); // 2026-05-15
    let em = blog.find("posts/em-algorithm/").unwrap(); // 2026-04-14
    assert!(fourier < em, "blog: cards not sorted newest-first");
    // Grid card <img> carries the post's front-matter `image-alt:` (a11y), not an
    // empty alt: every tech-blog post supplies one.
    assert!(
        has_tag(
            &blog,
            "*",
            &[(
                "alt",
                "Visualisation of the EM-algorithm fitting two Gaussian distributions to unlabelled data"
            )]
        ),
        "blog: card image-alt not emitted from post front matter"
    );

    // An id-targeted
    // listing and the `max-items:` cap are pinned by `an_id_listing_lands_at_its_target`
    // and `max_items_caps_the_cards_a_listing_renders` in `site::mod`'s tests.
}

/// T12 (2026-09-01): listing card titles are `<h2>`. The blog index's only preceding
/// heading is its sr-only page `<h1>` (`title-block-style: none`), so the old `<h3>`
/// cards skipped a heading level on the real blog.html — a defect the heading-skip lint
/// structurally cannot see, because the whole listing enters the block model as one
/// `<ul>` block. Walk the finished page through `render::tags`: the inlined CSS also
/// spells `.tali-card-title`, so a substring scan is not evidence about the markup.
#[test]
fn listing_card_titles_are_h2_on_the_real_blog_index() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));
    let blog = site.render_page("blog.tmd").expect("blog renders");
    let cards_at = |level: &str| {
        taliesin_core::render::tags(&blog)
            .filter(|t| t.name.eq_ignore_ascii_case(level))
            .filter(|t| {
                taliesin_core::render::attrs(t).any(|a| {
                    a.name.eq_ignore_ascii_case("class")
                        && a.value
                            .split_ascii_whitespace()
                            .any(|c| c == "tali-card-title")
                })
            })
            .count()
    };
    assert!(
        cards_at("h2") >= 5,
        "blog: every card title must be an <h2>, got {}",
        cards_at("h2")
    );
    assert_eq!(cards_at("h3"), 0, "blog: no card title may remain an <h3>");
}

// `wide_listing_page_intro_prose_selector_targets_a_class_that_really_ships` stood here until
// 2026-08-15. It pinned `site.css`'s "clamp a wide listing page's intro prose to the reading
// measure" rule against keying its `:has()` off a class nothing emits. That rule is gone: a
// listing is a ruled list at the reading measure now, so there is no wider card grid for an
// intro paragraph to be clamped against. Its second half — the DOM shape `:has()` needed —
// pinned a precondition for a selector that no longer exists, so it goes too rather than
// being kept as a guarantee nothing depends on.

// `reading_time_shows_on_posts_not_on_undated_pages` stood here until 2026-08-15, when spec
// §9's cut #12 removed the estimate from the title block. The `date:`-gates-an-article rule it
// leaned on survives and still gates the standalone `og:type`, which
// `standalone_doc_carries_opengraph_seo_meta` in `corpus.rs` pins directly (both arms).

/// The de-Quarto sweep stays swept. The blog dropped its Quarto nav-prefetch stack (CDN
/// preconnects, a speculation-rules PRERENDER hint, the third-party instant.page module), so
/// none may reappear; offline-first means zero external connections. The site
/// `description:` is the single source of truth (exactly one `<meta description>`).
///
/// The stack was dropped on 2026-07-11 as redundant with Taliesin's hover previews, which
/// were themselves deleted later (762a75f8). Since 2026-09-23 a site build ships its own
/// same-origin PREFETCH rule (`render/page.rs`, `SPECULATION_RULES`), so what stays
/// forbidden is the prerender: it runs a page's `{js}` cells on a hover.
///
/// **This test used to end by asserting the page contains `@view-transition`, as proof
/// that the site-level `css:` was still inlined.** That needle stopped proving anything
/// the moment the rule moved into the bundled `base.css`, which every page inlines whole —
/// it would have passed on a page with no `css:` at all, the standing inlined-asset trap.
/// The blog's `custom.css` is gone with it (the 2026-07-11 audit's own prescription: its
/// last live rule *belonged in* base.css), so there is no longer a `css:` claim to make
/// here — and `css:` has not been a front-matter key since 2026-08-02, which
/// `frontmatter.rs` pins directly.
///
/// **If one of the negative assertions below fails, suspect the bundled assets before the
/// site config.** The same whole-page inlining cuts the other way: a *comment* in
/// `base.css` or the JS payload that merely names a forbidden token fails this test with
/// no config change at all. Not hypothetical — it happened while promoting
/// `@view-transition` into `base.css`, whose comment named the two dropped mechanisms.
#[test]
fn blog_nav_prefetch_stack_stays_dropped() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));

    let post = site
        .render_page("posts/em-algorithm/index.tmd")
        .expect("post renders");
    assert!(
        !post.contains("rel=\"preconnect\""),
        "no CDN preconnect may survive (offline-first)"
    );
    assert!(
        !post.contains("prerender"),
        "the speculation-rules prerender hint was dropped"
    );
    assert!(
        !post.contains("instantpage"),
        "the third-party instant.page module was dropped"
    );
    // The site-level `description:` is the single source of truth for the meta description.
    let home = site.render_page("index.tmd").expect("home renders");
    assert_eq!(
        count_tags(&home, "*", &[("name", "description")]),
        1,
        "homepage must carry exactly one <meta description>"
    );
}

/// The site `favicon:` is emitted as a `<link rel="icon">` with a depth-relative
/// href, on every page. Without it the browser auto-requests `/favicon.ico` and
/// 404s on a static deploy (the bug the deploy-validation pass caught).
#[test]
fn site_favicon_link_is_emitted_depth_relative() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));
    let home = site.render_page("index.tmd").expect("home renders");
    assert!(
        has_tag(
            &home,
            "link",
            &[
                ("rel", "icon"),
                ("type", "image/svg+xml"),
                ("href", "bell-curve.svg")
            ]
        ),
        "root page favicon link missing/!depth-relative"
    );
    let post = site
        .render_page("posts/em-algorithm/index.tmd")
        .expect("post renders");
    assert!(
        has_tag(&post, "*", &[("href", "../../bell-curve.svg")]),
        "post favicon link not resolved relative to its depth"
    );
}

/// The site `logo:` is the navbar brand, written inline with the site `title:` as its
/// name, and drawn in `currentColor` so it takes the page's ink in both palettes. As an
/// `<img>` it painted black on the dark palette in Safari, which answers
/// `prefers-color-scheme` inside an image as light. Needles the brand link's opening
/// markup: every page inlines the full CSS + JS payload, so a bare `contains("logo")` is
/// satisfied by the stylesheet and would pass with nothing rendered.
#[test]
fn site_logo_is_the_inline_navbar_brand_in_the_page_ink() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));
    for rel in ["index.tmd", "posts/em-algorithm/index.tmd"] {
        let html = site.render_page(rel).expect("page renders");
        assert!(
            has_tag(
                &html,
                "svg",
                &[
                    ("class", "tali-brand-logo"),
                    ("role", "img"),
                    ("aria-label", "Andreas Bogossian")
                ]
            ),
            "{rel}: the navbar brand is not the inline logo"
        );
        let brand = &html[html
            .find("<a class=\"tali-nav-brand\"")
            .expect("brand link")..];
        let brand = &brand[..brand.find("</a>").expect("brand link closes")];
        assert!(
            brand.contains("currentColor") && !brand.contains("prefers-color-scheme"),
            "{rel}: the logo must draw in the page's ink, not pick a palette of its own:\n{brand}"
        );
    }
}

/// The site emits a self-contained `404.html`: a complete page, on-theme, whose
/// links are root-absolute (it is served at arbitrary depth, so depth-relative
/// `../` links would resolve against the wrong directory).
#[test]
fn site_404_page_is_self_contained_with_absolute_links() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));
    let page = site.render_404_page();
    assert!(
        page.contains("<!doctype") || has_tag(&page, "html", &[]),
        "not a full page"
    );
    assert!(
        page.contains("Page not found") && !page.contains(">404<"),
        "a plain 404 body: the heading, no decorative numeral"
    );
    // The one home link is root-absolute, not depth-relative.
    assert!(page.contains(r#"href="/""#), "home link not root-absolute");
    // No relative `../` link anywhere (would break when served at depth), and the
    // favicon is the inlined data URI, not a relative file ref.
    assert!(
        !page.contains("href=\"../"),
        "404 page has a depth-relative link"
    );
    assert!(
        page.contains("data:image/svg+xml;base64,"),
        "favicon not inlined"
    );
}

/// The build's form of the same page links the shared `_assets/` bundle. Both renderers
/// exist on purpose: the live preview has no `_assets/` to link, so it keeps the
/// self-contained form above, and a build has one for every other page.
#[test]
fn site_404_page_links_the_shared_bundle_in_a_build() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));
    let page = site.render_404_page_external(taliesin_core::ExternalAssets {
        app_css: "/_assets/app.aaaa.css",
        katex_css: "/_assets/katex.bbbb.css",
        app_js: "/_assets/app.cccc.js",
        jslibs_js: "",
        font_preload: "/_assets/literata-latin-wght-normal.dddd.woff2",
    });
    assert!(
        has_tag(
            &page,
            "link",
            &[
                ("rel", "preload"),
                ("as", "font"),
                ("type", "font/woff2"),
                ("href", "/_assets/literata-latin-wght-normal.dddd.woff2"),
                ("crossorigin", "*")
            ]
        ),
        "the body face is preloaded ahead of the sheet that would otherwise discover it"
    );
    assert!(
        has_tag(
            &page,
            "link",
            &[("rel", "stylesheet"), ("href", "/_assets/app.aaaa.css")]
        ),
        "the framework CSS is linked, not inlined"
    );
    assert!(
        has_tag(
            &page,
            "script",
            &[("src", "/_assets/app.cccc.js"), ("defer", "*")]
        ),
        "the enhancers are linked, not inlined"
    );
    // The page's own scoped style stays inline, so the layout survives even where the
    // stylesheet does not resolve (a project-subpath deploy, which the root-absolute hrefs
    // do not support any more than the `/` home link does).
    assert!(page.contains(".tali-404{"), "scoped style still inline");
    // Still a 404 page, still absolutely linked.
    assert!(
        page.contains(r#"href="/""#),
        "home link still root-absolute"
    );
    assert!(!page.contains("href=\"../"), "no depth-relative link");
    // Nothing conditional got linked: this page has no math.
    assert!(!page.contains("katex."), "no katex on a page with no math");
}

/// Every `{js}` cell across the interactive posts is a live placeholder whose
/// target div id matches its `application/tali-js` script's `data-target`.
#[test]
fn every_js_cell_has_matching_target_and_script() {
    for post in [
        "tech-blog/posts/fourier-transform/index.tmd",
        "tech-blog/posts/em-algorithm/index.tmd",
        "tech-blog/posts/pca-geometry/index.tmd",
    ] {
        let html = render_post(post);
        let cells = count_tags(&html, "*", &[("class", "cell tali-js-cell")]);
        let scripts = count_tags(&html, "script", &[("type", "application/tali-js")]);
        assert!(cells > 0, "{post}: no live js cells emitted");
        assert_eq!(cells, scripts, "{post}: cell/script count mismatch");
        // every target div id is the data-target of a tali-js script
        for id in js_target_ids(&html) {
            assert!(
                has_tag(
                    &html,
                    "script",
                    &[("data-target", format!("tali-js-{id}").as_str())]
                ),
                "{post}: tali-js-{id} has no matching script"
            );
        }
    }
}

/// Cross-references to computed outputs resolve to numbers, and the
/// client-rendered targets (`{js}` figures, code listings) carry their anchors at
/// render time. (Python figure outputs are wrapped by the executor; see serve.)
#[test]
fn computed_output_crossrefs_resolve() {
    // fourier: a matplotlib figure (fig-components) gets a number; the {js} winding
    // figure is a real <figure> anchor.
    let f = render_post("tech-blog/posts/fourier-transform/index.tmd");
    assert!(
        has_element(
            &f,
            "a",
            &[("href", "#fig-components"), ("class", "tali-xref")],
            "Figure&nbsp;1</a>"
        ),
        "@fig-components did not resolve to a numbered link"
    );
    assert!(
        has_tag(&f, "*", &[("id", "fig-winding")]),
        "labelled js-cell figure anchor missing"
    );

    // pca: a {js} figure (fig-3d-pca) and a code listing (lst-data-generation)
    // resolve to numbered, anchored targets at render time.
    let p = render_post("tech-blog/posts/pca-geometry/index.tmd");
    assert!(
        has_tag(&p, "*", &[("id", "fig-3d-pca")]),
        "js-cell figure anchor missing"
    );
    assert!(
        has_element(
            &p,
            "a",
            &[("href", "#fig-3d-pca"), ("class", "tali-xref")],
            "Figure&nbsp;"
        ),
        "@fig-3d-pca did not resolve to a numbered link"
    );
    assert!(
        has_tag(&p, "*", &[("class", "tali-listing")])
            && has_tag(&p, "*", &[("id", "lst-data-generation")]),
        "code listing anchor missing"
    );
    assert!(
        has_element(
            &p,
            "a",
            &[("href", "#lst-data-generation"), ("class", "tali-xref")],
            "Listing&nbsp;1</a>"
        ),
        "@lst-data-generation did not resolve to a numbered Listing link"
    );
    // a Python matplotlib figure still resolves to a number (its anchor appears
    // once executed — verified live in serve, not here).
    assert!(
        has_element(
            &p,
            "a",
            &[("href", "#fig-cov"), ("class", "tali-xref")],
            "Figure&nbsp;"
        ),
        "@fig-cov did not resolve to a numbered link"
    );
}

/// Every website post/project links back to the single un-capped listing that owns
/// it ("← Blog" / "← Projects"), resolved relative to the post's depth. The Home
/// page's `recent-posts` preview is `max-items`-capped, so it does NOT count as an
/// owner — posts resolve uniquely to the full Blog listing rather than reading as
/// ambiguous. Pages that belong to no listing (the listing pages themselves, the
/// about/home page, standalone nav pages) show no backlink.
#[test]
fn post_pages_link_back_to_their_listing() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));

    // A post (posts/<slug>/ = depth 2): owned only by blog.tmd → "← Blog".
    let post = site
        .render_page("posts/em-algorithm/index.tmd")
        .expect("post renders");
    assert!(
        has_tag(&post, "nav", &[("class", "tali-listing-backnav")]),
        "post: no back-to-listing link rendered"
    );
    assert!(
        has_tag(&post, "*", &[("href", "../../blog.html")]),
        "post: backlink not resolved to the Blog listing at the right depth"
    );
    assert!(
        post.contains("</span> Blog</a>"),
        "post: backlink label is not the owning listing page's title"
    );

    // A project is owned by projects.tmd alone, so it resolves to a single owner and gets
    // a backlink. The ambiguous-owner case (two uncapped listings covering one post, which
    // correctly suppresses the backlink) is pinned synthetically by
    // `no_backlink_when_two_uncapped_listings_cover_the_post` — it used to ALSO occur
    // naturally here, via a second `contents: projects` listing on the tech-blog CV, but
    // that listing went 2026-08-14 and the page itself 2026-09-11.
    let project = site
        .render_page("projects/iphone-premium-analysis/index.tmd")
        .expect("project renders");
    assert!(
        has_tag(&project, "nav", &[("class", "tali-listing-backnav")]),
        "project: sole owner (the Projects page) should render a backlink"
    );
    assert!(
        has_tag(&project, "*", &[("href", "../../projects.html")]),
        "project: backlink not resolved to the Projects listing at the right depth"
    );
    assert!(
        project.contains("</span> Projects</a>"),
        "project: backlink label is not the owning listing page's title"
    );

    // Pages that belong to no listing show no backlink.
    for page in ["index.tmd", "blog.tmd", "projects.tmd", "publications.tmd"] {
        let html = site
            .render_page(page)
            .unwrap_or_else(|| panic!("{page} renders"));
        assert!(
            !html.contains("<nav class=\"tali-listing-backnav\""),
            "{page}: should have no back-to-listing link"
        );
    }
}

/// Pull the block ids out of `id="tali-js-<id>"` target divs.
fn js_target_ids(html: &str) -> Vec<String> {
    html.match_indices("id=\"tali-js-")
        .filter_map(|(i, _)| {
            let rest = &html[i + "id=\"tali-js-".len()..];
            rest.split('"').next().map(str::to_string)
        })
        .collect()
}

/// The real blog has `url:` set, so `build` emits the discoverability sidecars. Pins
/// each artifact against the actual corpus (the regression net) — matching emitted
/// strings, never inlined-CSS/JS substrings ("gate the gate").
#[test]
fn seo_and_llm_artifacts_are_generated_for_the_blog() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));
    let base = "https://andreasbogossian.com";

    // Atom feeds: one per distinct uncapped dated listing (blog + projects + publications);
    // the homepage teaser is capped → no feed.
    let feeds = site.atom_feeds();
    let paths: Vec<&str> = feeds.iter().map(|(p, _)| p.as_str()).collect();
    assert!(paths.contains(&"blog.xml"), "blog feed: {paths:?}");
    assert!(paths.contains(&"projects.xml"), "projects feed: {paths:?}");
    // Publications became a listing over `publications/` on 2026-09-11, catching the corpus
    // up to the live blog, which had already made the move. A dated listing earns a feed,
    // and that feed is most of what the conversion buys over the hand-written page it
    // replaced: a reader can subscribe to new publications the way they can to new posts.
    assert!(
        paths.contains(&"publications.xml"),
        "publications feed: {paths:?}"
    );
    assert!(
        !paths.iter().any(|p| p.starts_with("index")),
        "no feed for the capped homepage teaser: {paths:?}"
    );
    let (_, blog_xml) = feeds.iter().find(|(p, _)| p == "blog.xml").unwrap();
    assert!(
        blog_xml.contains(r#"<feed xmlns="http://www.w3.org/2005/Atom">"#),
        "atom root"
    );
    assert!(
        blog_xml.contains(&format!(r#"href="{base}/posts/"#)),
        "absolute post links"
    );
    assert!(
        blog_xml.matches("<entry>").count() >= 5,
        "an entry per post, got {}",
        blog_xml.matches("<entry>").count()
    );

    // sitemap + robots.
    let sitemap = site.sitemap().expect("sitemap");
    assert!(
        sitemap.contains(&format!("<loc>{base}/</loc>")),
        "home in sitemap"
    );
    assert!(
        sitemap.contains(&format!("<loc>{base}/posts/em-algorithm/</loc>")),
        "a post in sitemap"
    );
    assert!(
        !sitemap.contains("404"),
        "the 404 page is not in the sitemap"
    );
    let robots = site.robots().expect("robots");
    assert!(
        robots.contains(&format!("Sitemap: {base}/sitemap.xml")),
        "robots names sitemap"
    );

    // The social block on a real post: its own title/description/URL, and the `image:`
    // it actually sets, absolutized against the site `url:`.
    let post = site
        .render_page("posts/em-algorithm/index.tmd")
        .expect("post renders");
    assert!(
        has_tag(
            &post,
            "meta",
            &[
                ("property", "og:url"),
                (
                    "content",
                    "https://andreasbogossian.com/posts/em-algorithm/"
                )
            ]
        ),
        "the post's own canonical og:url: {post}"
    );
    assert!(
        has_tag(
            &post,
            "meta",
            &[
                ("property", "og:image"),
                (
                    "content",
                    format!("{base}/posts/em-algorithm/thumbnail.webp").as_str()
                )
            ]
        ),
        "og:image is the post's own front-matter image:"
    );
    let home = site.render_page("index.tmd").expect("home renders");

    // Footer feed link honored (url: is set).
    let blog = site.render_page("blog.tmd").expect("blog renders");
    assert!(
        has_tag(&blog, "*", &[("href", "blog.xml")]),
        "footer feed link honored"
    );

    // Feed autodiscovery: every rendered page advertises the site's Atom feed(s) in its
    // <head> so a browser/reader detects them — distinct from the human-only footer link
    // (relative `blog.xml`); autodiscovery is absolute, gated on `url:` like the feeds.
    // Its title is the feed's, which names the site the way the blog page's <title> does.
    let autodiscover = format!(
        r#"<link rel="alternate" type="application/atom+xml" title="Blog · Andreas Bogossian" href="{base}/blog.xml">"#
    );
    for (label, page) in [("blog", &blog), ("post", &post), ("home", &home)] {
        assert!(
            page.contains(&autodiscover),
            "{label} advertises the blog feed in <head>"
        );
    }
}

/// Every inner page's `<title>` names both the page and the site (" · <site>") so a
/// browser tab / search result is unambiguous; the home (root index) stays bare. The other
/// half of the collapse rule — an inner page already titled exactly the site name — lost
/// its corpus witness with the CV on 2026-09-11 and is held as a unit test instead.
#[test]
fn page_titles_carry_the_site_name_suffix() {
    let site = Site::discover(&corpus_dir().join("tech-blog"));
    let site_name = "Andreas Bogossian";
    let title_of = |rel: &str| -> String {
        let html = site.render_page(rel).expect("renders");
        let title = find_tag(&html, "title", &[]).expect("has <title>");
        let start = title.at + title.text.len();
        let end = start + html[start..].find("</title>").expect("has </title>");
        html[start..end].to_string()
    };
    // The home page stays bare — no suffix, no "Name · Name".
    //
    // Its twin ("an inner page titled exactly the site name is also bare") was pinned here
    // by `cv.tmd`, which was deleted on 2026-09-11 to follow the live blog. That branch is
    // unreachable from a home page, because `is_home` short-circuits before `title == name`
    // is evaluated, so it did NOT survive in the line below. It moved, in the same commit,
    // to `render::page::tests::a_page_titled_exactly_the_site_name_stays_bare_even_when_it_is_not_the_home_page`,
    // which holds it against a unit call instead of a corpus document.
    assert_eq!(title_of("index.tmd"), site_name, "home bare");
    // Distinct inner pages name page + site.
    assert_eq!(title_of("blog.tmd"), format!("Blog · {site_name}"));
    let post = title_of("posts/em-algorithm/index.tmd");
    assert!(
        post.ends_with(&format!(" · {site_name}")) && post != site_name,
        "a post names page + site: {post:?}"
    );
}

/// Draft-aware preview (§A#7): a `draft: true` post is absent from the published view
/// (`Site::discover`) and recorded in `excluded_drafts`, but present + tagged in the
/// preview view (`discover_with(Include)`). Pinned by `posts/draft-example/`.
#[test]
fn tech_blog_draft_is_preview_only() {
    let root = corpus_dir().join("tech-blog");

    let published = Site::discover(&root);
    assert!(
        !published
            .pages
            .iter()
            .any(|p| p.rel.contains("draft-example")),
        "the draft post must be absent from the published set"
    );
    assert!(
        published
            .excluded_drafts
            .iter()
            .any(|d| d.contains("draft-example")),
        "the draft is recorded in excluded_drafts: {:?}",
        published.excluded_drafts
    );

    let preview = Site::discover_with(&root, taliesin_core::DraftMode::Include);
    let d = preview
        .pages
        .iter()
        .find(|p| p.rel.contains("draft-example"))
        .expect("draft present in the preview view");
    assert!(d.draft, "the previewed draft page is tagged");
}
