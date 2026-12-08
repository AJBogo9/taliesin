//! What a rendered page carries besides its blocks' text: the heading outline, the head,
//! code highlighting and image attributes.

use crate::support::{attr_value, corpus_dir, count_tags, has_tag, leading_tag_is, tag_matches};
use std::fs;
use std::path::Path;
use taliesin_core::diagnostics;
use taliesin_core::render::{Tag, tags};

// AP7-1: the emitted heading outline of a titled page, and the rule that guards it.
//
// Two independent defects met here, and both have to be pinned or the pair regresses:
// heading demotion was an absolute `+1` (right only for a `#`-rooted page, so the
// `##`-rooted house style landed at `h3` under the title's `h1`), and the a11y heading
// rule could not see the title block's `<h1>` at all, so the largest jump on every page
// was never compared to anything. 37 of 51 book pages skipped a level while
// `taliesin check` printed "no problems found".

/// The emitted heading levels of a rendered document, in document order. The title block
/// counts as level 1: it is `blocks[0]` and its `<h1 class="title">` is the page's only
/// `<h1>`, so an outline that ignores it is not the outline a reader navigates.
fn outline(src: &str) -> Vec<u8> {
    let doc = taliesin_core::render_document_scoped_with_site(src, Path::new("."), None);
    doc.blocks
        .iter()
        .filter_map(|b| {
            if leading_tag_is(&b.html, "header", &[("class", "tali-title-block")]) {
                return Some(1);
            }
            let d = *b.html.strip_prefix("<h")?.as_bytes().first()?;
            d.is_ascii_digit().then_some(d - b'0').filter(|l| *l <= 6)
        })
        .collect()
}

fn skips(src: &str) -> Vec<String> {
    let doc = taliesin_core::render_document_scoped_with_site(src, Path::new("."), None);
    diagnostics::validate_a11y(&doc.blocks)
        .into_iter()
        .filter(|w| w.message.contains("heading level skips"))
        .map(|w| w.message)
        .collect()
}

const FM: &str = "---\ntitle: A page\n---\n\n";

#[test]
fn a_titled_page_emits_a_contiguous_outline_whatever_level_it_is_rooted_at() {
    // `#`-rooted: the one shape absolute `+1` was right for. Unchanged.
    assert_eq!(
        outline(&format!("{FM}# One\n\nText.\n\n## Under\n\nText.\n")),
        vec![1, 2, 3]
    );
    // `##`-rooted — the house style of both dogfood books, since a `#` would restate the
    // front-matter `title:`. This is the 35-page case: it used to emit 1, 3, 4.
    assert_eq!(
        outline(&format!("{FM}## One\n\nText.\n\n### Under\n\nText.\n")),
        vec![1, 2, 3]
    );
    // `###`-rooted (the 2-page case, `h1 -> h4`): the shift is negative here, so a fix
    // that only ever demotes leaves this one skipping.
    assert_eq!(
        outline(&format!("{FM}### One\n\nText.\n\n#### Under\n\nText.\n")),
        vec![1, 2, 3]
    );
    // A page whose shallowest heading is a body `# H1` still demotes by one, so the title
    // keeps its sole `<h1>`.
    assert_eq!(
        outline(&format!("{FM}## Early\n\nText.\n\n# Body H1\n\nText.\n")),
        vec![1, 3, 2]
    );
    // Every one of the above is clean by the project's own rule.
    for src in [
        format!("{FM}# One\n\nT.\n\n## Under\n\nT.\n"),
        format!("{FM}## One\n\nT.\n\n### Under\n\nT.\n"),
        format!("{FM}### One\n\nT.\n\n#### Under\n\nT.\n"),
    ] {
        assert!(skips(&src).is_empty(), "{src:?} -> {:?}", skips(&src));
    }
}

#[test]
fn demotion_is_relative_to_the_page_not_absolute() {
    // The invariant behind all of the above, stated once: a titled page's shallowest body
    // heading always emits as `h2` — directly under the title block's `h1` and never two
    // levels below it — and the *relative* depth of everything else is preserved. An
    // absolute `+1` satisfies this only when the page is `#`-rooted.
    for root in 1..=4u8 {
        let src = format!(
            "{FM}{} One\n\nT.\n\n{} Under\n\nT.\n\n{} Two\n\nT.\n",
            "#".repeat(root as usize),
            "#".repeat(root as usize + 1),
            "#".repeat(root as usize),
        );
        assert_eq!(
            outline(&src),
            vec![1, 2, 3, 2],
            "rooted at h{root}: shallowest body heading must emit as h2"
        );
    }
}

#[test]
fn an_untitled_page_is_not_demoted() {
    // No title block, so the page's own `#` is its `<h1>` and nothing shifts.
    assert_eq!(outline("# One\n\nText.\n\n## Under\n\nText.\n"), vec![1, 2]);
    // `title-block-style: none` suppresses the VISIBLE title, so `emits_title_block` is
    // false and nothing shifts — but a `tali-sr-only` `<h1>` is still injected (PA-H2), so
    // the outline comes out contiguous without a shift.
    let hidden = "---\ntitle: T\ntitle-block-style: none\n---\n\n## One\n\nT.\n\n### Under\n\nT.\n";
    assert_eq!(outline(hidden), vec![1, 2, 3]);
    assert!(skips(hidden).is_empty(), "{:?}", skips(hidden));
}

#[test]
fn the_heading_rule_counts_the_title_block_as_the_pages_h1() {
    // Cause (2), and the reason this is worth fixing even though cause (1) now prevents the
    // shape from being emitted: `helpers::heading_level` needs a block's html to START with
    // `<hN`, and the title block is `<header class="tali-title-block">…<h1>`. So `prev`
    // stayed 0 through the one comparison that mattered, and the rule reported nothing on
    // 37 pages that skipped. With the title block counted, a regression in demotion is a
    // `check` failure instead of a silent one.
    let doc = taliesin_core::render_document_scoped_with_site(
        &format!("{FM}## One\n\nText.\n"),
        Path::new("."),
        None,
    );
    let title = doc.blocks[0].clone();
    assert!(
        leading_tag_is(&title.html, "header", &[("class", "tali-title-block")]),
        "the title block is blocks[0]: {}",
        title.html
    );
    // Hand-build the outline demotion used to produce (title h1, then h3) and assert the
    // rule now reports it. Restoring the absolute `+1` reproduces exactly these blocks.
    let mut blocks = vec![title];
    blocks.push(taliesin_core::Block {
        id: "b1".into(),
        sourcepos: "5:1-5:7".into(),
        source_file: None,
        html: "<h3 id=\"one\">One</h3>".into(),
        cell: None,
        nested: Vec::new(),
    });
    let ws = diagnostics::validate_a11y(&blocks);
    assert!(
        ws.iter().any(|w| w.message.contains("from h1 to h3")),
        "a body heading two levels under the title must be reported: {:?}",
        ws.iter().map(|w| &w.message).collect::<Vec<_>>()
    );
}

#[test]
fn a_genuine_mid_document_skip_is_still_reported() {
    // The rule must not go quiet: relative demotion shifts the whole outline, it does not
    // flatten it, so an author who jumps h2 -> h4 still hears about it.
    let ws = skips(&format!("{FM}## One\n\nT.\n\n#### Deep\n\nT.\n"));
    assert_eq!(ws.len(), 1, "{ws:?}");
    assert!(ws[0].contains("from h2 to h4"), "{ws:?}");
}

#[test]
fn every_tech_blog_page_emits_a_contiguous_outline() {
    // The measurement AP7-1 actually made, turned into a gate, over the real blog.
    //
    // The rule used to exempt decks wholesale (item 111), which meant two of these files
    // could not fail the walk however they were written. The slide-deck engine was cut on
    // 2026-08-08, so the exemption and its two files are both gone and every page walked
    // here is a page the rule can fire on.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut pages = 0usize;
    let mut bad: Vec<String> = Vec::new();
    for project in ["corpus/tech-blog"] {
        let dir = root.join(project);
        let mut stack = vec![dir.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    if !p.ends_with("_freeze") && !p.ends_with("_site") {
                        stack.push(p);
                    }
                } else if p.extension().is_some_and(|x| x == "tmd") {
                    let src = std::fs::read_to_string(&p).unwrap();
                    let doc = taliesin_core::render_document_scoped_with_site(
                        &src,
                        p.parent().unwrap_or(&dir),
                        None,
                    );
                    pages += 1;
                    let ws: Vec<String> = diagnostics::validate_a11y(&doc.blocks)
                        .into_iter()
                        .filter(|w| w.message.contains("heading level skips"))
                        .map(|w| w.message)
                        .collect();
                    if !ws.is_empty() {
                        bad.push(format!("{}: {}", p.display(), ws.join("; ")));
                    }
                }
            }
        }
    }
    // An anti-vacuity guard against a broken walk, not a content floor: it exists so a
    // `read_dir` that silently returns nothing cannot make the real assertion below it pass
    // forever.
    assert!(
        pages >= 10,
        "the walk found only {pages} pages the heading rule applies to"
    );
    assert!(
        bad.is_empty(),
        "{} of {pages} pages skip a heading level:\n  {}",
        bad.len(),
        bad.join("\n  ")
    );
}

// PL8: the page head advertises its generator and keeps mobile browser-chrome (`theme-color`)
// in lockstep with the theme. The `generator` meta is static; the `theme-color` is created +
// updated by the pre-paint theme script (reusing its `BG` map, so no hex is duplicated), so it
// follows the in-page toggle, not only the OS scheme.

/// The page `build <file.tmd>` writes for `src`.
fn render_html_page(src: &str, fallback_title: &str) -> String {
    let doc = taliesin_core::render_document(src);
    taliesin_core::render_doc_to_page(&doc, fallback_title, None, taliesin_core::AssetMode::Inline)
}

#[test]
fn head_advertises_the_generator() {
    let page = render_html_page("# Hello\n\nBody.\n", "Hello");
    let head = &page[..page.find("</head>").expect("page has </head>")];
    assert!(
        has_tag(
            head,
            "meta",
            &[("name", "generator"), ("content", "Taliesin")]
        ),
        "the head must advertise Taliesin as the generator; head:\n{head}"
    );
}

#[test]
fn head_carries_the_human_readable_generator_banner() {
    // C11: besides the machine `<meta name="generator">`, the head opens with a human-readable
    // ASCII-art banner (name + version + URL) so a developer reading view-source can find the
    // tool. It lives INSIDE <head> (an HTML comment), so the first byte stays the doctype.
    let page = render_html_page("# Hello\n\nBody.\n", "Hello");
    assert!(
        page.starts_with("<!DOCTYPE html>"),
        "the banner must not push the doctype off the first byte; page starts:\n{}",
        &page[..page.char_indices().nth(40).map_or(page.len(), |(i, _)| i)]
    );
    let head = &page[..page.find("</head>").expect("page has </head>")];
    assert!(
        head.contains(&format!("Taliesin v{}", taliesin_core::VERSION))
            && head.contains("https://github.com/AJBogo9/taliesin")
            && !head.contains("taliesin.sh")
            && head.contains("block-modeled live HTML process"),
        "the head must carry the human generator banner (name + version + URL); head:\n{head}"
    );
}

#[test]
fn the_theme_color_meta_follows_the_device_in_both_outputs() {
    // A built page carries the status-bar colours as static metas keyed on
    // `prefers-color-scheme`, so no script has to run before the first paint. The preview
    // keeps the script that creates the meta from the same `BG[mode]` as the canvas, so its
    // dev-menu toggle moves the tint too.
    let page = render_html_page("# Hello\n\nBody.\n", "Hello");
    let head = &page[..page.find("</head>").expect("page has </head>")];
    for media in ["light", "dark"] {
        assert!(
            has_tag(
                head,
                "meta",
                &[
                    ("name", "theme-color"),
                    ("media", &format!("(prefers-color-scheme: {media})"))
                ]
            ),
            "a built page needs the {media} theme-color meta; head:\n{head}"
        );
    }
    let preview = taliesin_core::assemble_html_page(&taliesin_core::PageParts {
        mode: taliesin_core::OutputMode::Preview,
        ..taliesin_core::PageParts::defaults()
    });
    assert!(
        preview.contains(r#"meta[name="theme-color"]"#)
            && preview.contains(r#"createElement("meta")"#)
            && preview.contains(r#"mc.setAttribute("content", BG[mode]"#),
        "the preview script must create the theme-color meta from BG[mode]:\n{preview}"
    );
}

// The highlighting pin doc: every language it labels either emits `tali-hl-` scope
// classes or stays plain **on purpose**, and `taliesin check` stays silent on all of
// them. `ts` and `toml` are the load-bearing cases: syntect's bundled syntax set
// carries neither, so both silently degraded to escaped plain text before the
// `bat`-curated extras were loaded.

fn doc_html() -> String {
    let path = corpus_dir().join("highlight.tmd");
    let src = fs::read_to_string(&path).unwrap();
    let doc = taliesin_core::render_document_scoped_with_site(&src, path.parent().unwrap(), None);
    doc.blocks.iter().map(|b| b.html.as_str()).collect()
}

/// The inner HTML of the `<code class="language-{lang}">` block.
fn code_body(html: &str, lang: &str) -> String {
    let open = format!("<code class=\"language-{lang}\">");
    let start = html
        .find(&open)
        .unwrap_or_else(|| panic!("no `{lang}` fence in the pin doc"))
        + open.len();
    let end = html[start..].find("</code>").expect("closed <code>") + start;
    html[start..end].to_string()
}

fn scope_spans(html: &str, lang: &str) -> usize {
    code_body(html, lang).matches("tali-hl-").count()
}

#[test]
fn bundled_languages_highlight() {
    let html = doc_html();
    for lang in ["rust", "python", "bash", "julia", "sql"] {
        assert!(
            scope_spans(&html, lang) > 0,
            "`{lang}` emitted no scope classes"
        );
    }
}

/// The capability this pins: syntect's defaults have no TypeScript and no TOML.
#[test]
fn typescript_and_toml_highlight() {
    let html = doc_html();
    for lang in ["ts", "toml"] {
        assert!(
            scope_spans(&html, lang) > 0,
            "`{lang}` degraded to plain text; the extra syntaxes are not loaded"
        );
    }
}

/// Scope classes are worthless if the stylesheet does not colour them.
#[test]
fn typescript_emits_scopes_the_stylesheet_colours() {
    let body = code_body(&doc_html(), "ts");
    for scope in ["tali-hl-comment", "tali-hl-keyword", "tali-hl-storage"] {
        assert!(body.contains(scope), "ts is missing `{scope}`: {body}");
    }
}

#[test]
fn intentionally_plain_fences_emit_no_scopes() {
    let html = doc_html();
    for lang in ["text", "console"] {
        assert_eq!(
            scope_spans(&html, lang),
            0,
            "`{lang}` must render unhighlighted"
        );
    }
}

/// Item 127 (2026-07-28). ` ```rust,ignore ` is the shared convention of mdBook, rustdoc,
/// Pandoc, Docusaurus and GitHub, and Taliesin took the whole info string as the language:
/// measured on `rust-lang/book`, **329 of 457** reported problems were this one shape, and on
/// one real chapter 11 of 18 code blocks rendered unstyled with `class="language-rust,ignore"`
/// — a comma is not a valid class token, so nothing could style it — while the diagnostic
/// called the ecosystem's standard form a spelling error.
///
/// The corpus had this shape **nowhere**, which is exactly why nothing caught it; the fixture
/// added to `highlight.tmd` is the other half of this pin.
#[test]
fn a_language_with_attributes_highlights_on_its_first_token() {
    let html = doc_html();
    // No emitted class may carry a comma: that is the defect in its most direct form, and it
    // is checked over the whole doc rather than one fence so a future attribute spelling
    // cannot reintroduce it somewhere else.
    assert!(
        !html.contains("class=\"language-rust,"),
        "an attribute must not leak into the class token"
    );
    // Needle the full opening tag, never the bare class name: this pin doc *explains* the
    // defect in prose, so `language-rust,ignore` legitimately appears on the page as inline
    // code. A substring assertion failed on exactly that, which is the inlined-needle trap in
    // miniature — the shape to assert is the tag, not the string.
    for bad in [
        "<code class=\"language-rust,ignore\">",
        "<code class=\"language-python should_panic\">",
        "<code class=\"language-rust,no_run,edition2021\">",
    ] {
        assert!(!html.contains(bad), "`{bad}` must not be emitted");
    }
    // And the fences are really there and really highlighted: `rust` appears three times in
    // the pin doc now (plain, `,ignore`, `,no_run,edition2021`) and `python` twice.
    assert_eq!(
        count_tags(&html, "code", &[("class", "language-rust")]),
        3,
        "three rust fences, one plain and two attributed"
    );
    assert_eq!(
        count_tags(&html, "code", &[("class", "language-python")]),
        2,
        "two python fences, one plain and one space-attributed"
    );
    // Non-vacuity: every one of those five blocks must carry scope classes, not just the
    // right class name. `code_body` finds the FIRST match, so assert on each occurrence.
    for (lang, count) in [("rust", 3), ("python", 2)] {
        let open = format!("<code class=\"language-{lang}\">");
        let mut cursor = 0usize;
        for n in 0..count {
            let start = html[cursor..].find(&open).expect("fence present") + cursor + open.len();
            let end = html[start..].find("</code>").expect("closed") + start;
            assert!(
                html[start..end].contains("tali-hl-"),
                "`{lang}` fence #{n} emitted no scope classes"
            );
            cursor = end;
        }
    }
}

// Corpus pin for image annotation (backlog item 169).
//
// This pins what a render can know: the intrinsic dimensions, the loading policy, and the
// LCP exception. It also had a build-only half — the AVIF transcode, pinned by
// `image_opt.rs`'s own tests — until that was cut on 2026-08-08; the build now copies each
// image across unchanged, so a render is the whole story.
//
// **Every assertion needles a full emitted tag.** A whole-page `contains("loading=\"lazy\"")`
// would pass on a page with no image at all, because every Taliesin page inlines the whole
// CSS/JS payload — a trap that has cost this project a debugging round more than once
// (`notes/LESSONS.md`).

fn render_pin() -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/media");
    let src = std::fs::read_to_string(dir.join("optimized-images.tmd"))
        .expect("the corpus pin document exists");
    taliesin_core::render_document_scoped_with_site(&src, &dir, None).body_html()
}

#[test]
fn the_first_image_is_eager_and_the_rest_are_lazy() {
    let html = render_pin();
    // Full tags. `fit-a.png` is 535x428 and is the document's first image. It is a
    // labelled figure, so its caption describes it and the image itself is `alt=""`.
    let first = img_tags_vec(&html).into_iter().next();
    assert!(
        first.is_some_and(|t| {
            tag_matches(
                &t,
                "img",
                &[
                    ("src", "fit-a.png"),
                    ("alt", ""),
                    ("width", "535"),
                    ("height", "428"),
                    ("fetchpriority", "high"),
                ],
            ) && attr_value(&t, "loading").is_none()
        }),
        "the first image must be eager, at its intrinsic size:\n{}",
        img_tags(&html)
    );
    // Every later image carries the lazy pair, and none carries fetchpriority.
    let later: Vec<Tag> = img_tags_vec(&html).into_iter().skip(1).collect();
    assert!(!later.is_empty(), "the pin must have more than one image");
    for tag in &later {
        assert!(
            tag_matches(tag, "img", &[("loading", "lazy"), ("decoding", "async")]),
            "a non-first image must be lazy: {}",
            tag.text
        );
        assert!(
            attr_value(tag, "fetchpriority").is_none(),
            "only the first image is prioritized: {}",
            tag.text
        );
    }
}

#[test]
fn an_image_below_the_smallest_rung_still_states_its_own_size() {
    let html = render_pin();
    // fit-small.png is 320x164 — narrower than the 480 rung. The render half does not know
    // about rungs, but the dimensions it states are what the build's never-upscale rule reads.
    assert!(
        count_tags(&html, "img", &[("width", "320"), ("height", "164")]) >= 2,
        "both references to fit-small.png must carry its intrinsic size:\n{}",
        img_tags(&html)
    );
}

#[test]
fn every_local_raster_image_in_the_pin_is_annotated() {
    // Guards against the annotation silently covering only the figure path or only the
    // inline path: the pin deliberately contains both, plus a repeat of one file.
    let html = render_pin();
    let tags = img_tags_vec(&html);
    assert_eq!(
        tags.len(),
        3,
        "expected 3 images in the pin:\n{}",
        img_tags(&html)
    );
    for tag in &tags {
        assert!(
            attr_value(tag, "width").is_some() && attr_value(tag, "height").is_some(),
            "unannotated image survived: {}",
            tag.text
        );
    }
}

/// Every `<img>` in `html`, read through the tag walker.
fn img_tags_vec(html: &str) -> Vec<Tag<'_>> {
    tags(html)
        .filter(|t| t.name.eq_ignore_ascii_case("img"))
        .collect()
}

fn img_tags(html: &str) -> String {
    img_tags_vec(html)
        .iter()
        .map(|t| t.text)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_client_apis_that_survived_the_minimalism_passes_still_ship() {
    // The theme half of `theme.rs`'s pre-paint bootstrap, which ships in every rendered
    // page's <head> rather than in `code_scripts()`. The code-visibility half was deleted
    // out of the same bootstrap on 2026-08-03, which is exactly why this is checked against
    // real page output: a fragment-level test cannot see either half.
    let doc = taliesin_core::render::render_document("hello\n");
    let html = taliesin_core::render_doc_to_page(&doc, "t", None, taliesin_core::AssetMode::Inline);
    // The preview owns the stored override; a built page has no writer of it and ships none.
    let preview = taliesin_core::assemble_html_page(&taliesin_core::PageParts {
        mode: taliesin_core::OutputMode::Preview,
        ..taliesin_core::PageParts::defaults()
    });
    for needle in ["taliSetTheme", "tali-theme"] {
        assert!(
            preview.contains(needle),
            "`{needle}` must ship in the preview's pre-paint bootstrap"
        );
        assert!(
            !html.contains(needle),
            "`{needle}` has no writer on a built page, so it must not ship there"
        );
    }
}
