//! Front matter as the render reads it: one splitter, YAML values, and retired keys
//! that do nothing.

use super::*;

/// The page renderer reads its front matter as YAML, the same parse the site layer uses
/// for og:title, the listing card and the feed. It used to read `title`, `date` and
/// `description` with a line scan that trimmed every quote character from both
/// ends, so one page carried two titles (`It''s here` in `<h1>`, `It's here` in og:title),
/// a `# comment` was published as part of the value, and a folded `>-` block published
/// the two characters `>-`, all with `--check-only --strict` green.
#[test]
fn front_matter_fields_are_read_as_yaml_not_line_scanned() {
    let doc = render_document(
        "---\ntitle: 'It''s here'\ndate: 2026-05-15 # updated\n\
         description: >-\n  A folded\n  description.\n---\n\nBody.\n",
    );
    assert_eq!(
        doc.title.as_deref(),
        Some("It's here"),
        "YAML single-quote escape"
    );
    assert_eq!(
        render_document("---\ntitle: \"Say \\\"hi\\\"\"\n---\n\nx\n")
            .title
            .as_deref(),
        Some("Say \"hi\""),
        "YAML double-quote escape"
    );
    assert_eq!(
        doc.description.as_deref(),
        Some("A folded description."),
        "a folded block scalar is its text, not `>-`"
    );
    let tb = &doc.blocks[0].html;
    assert!(
        has_tag(tb, "time", &[("datetime", "2026-05-15")]),
        "a trailing YAML comment is not part of the date: {tb}"
    );
    // A plain scalar wrapped onto a second line is one value, and a trailing quoted word
    // keeps its closing quote.
    let wrapped = render_document(
        "---\ntitle: On \"Worse is Better\"\ndescription: A summary that\n  wraps onto a second line\n---\n\nx\n",
    );
    assert_eq!(wrapped.title.as_deref(), Some("On \"Worse is Better\""));
    assert_eq!(
        wrapped.description.as_deref(),
        Some("A summary that wraps onto a second line")
    );
    // A comment after a plain title is a comment, and `~` is YAML's null (no title at all).
    assert_eq!(
        render_document("---\ntitle: My Post # draft\n---\n\nx\n")
            .title
            .as_deref(),
        Some("My Post")
    );
    assert_eq!(render_document("---\ntitle: ~\n---\n\nx\n").title, None);
}

/// The settings the renderer acts on come from the same YAML value, so a trailing comment
/// or quotes no longer turn them into no-ops: `toc: false  # no rail` showed the TOC,
/// and `title-block-style: "none"` showed the title block.
#[test]
fn front_matter_settings_are_read_as_yaml_not_line_scanned() {
    let toc = |fm: &str| render_document(&format!("---\n{fm}---\n\nx\n")).toc_explicit;
    assert_eq!(toc("title: X\ntoc: false  # no rail\n"), Some(false));
    assert_eq!(toc("title: X\ntoc: true\n"), Some(true));
    assert_eq!(
        toc("title: X\n"),
        None,
        "unset stays distinguishable from false"
    );
    // The YAML-1.1 words serde reads as strings still coerce.
    assert_eq!(toc("toc: yes\n"), Some(true));
    assert_eq!(toc("toc: OFF\n"), Some(false));
    // Only the TOP-LEVEL key is the document's: a `toc:` nested under another block is
    // that block's sub-key.
    assert_eq!(
        toc("title: X\nlisting:\n  contents: posts\n  toc: true\n"),
        None
    );
    assert_eq!(
        toc("format:\n  html:\n    toc: false\ntoc: true\n"),
        Some(true)
    );

    let hidden = render_document("---\ntitle: T\ntitle-block-style: \"none\"\n---\n\nx\n");
    assert!(
        !hidden.blocks.iter().any(|b| b.id == "tali-title-block"),
        "a quoted `none` hides the title block"
    );
    let nested =
        render_document("---\ntitle: T\nformat:\n  html:\n    title-block-style: none\n---\n\nx\n");
    assert!(
        nested.blocks.iter().any(|b| b.id == "tali-title-block"),
        "a nested title-block-style is a sub-key, not the document's"
    );
}

/// ONE splitter decides what the front matter is. comrak's own front-matter extension
/// accepted only an exact `---` line and closed at the first `\n---\n` anywhere, while
/// `frontmatter::front_matter_block` (the lint, the card, the feed, `<title>`, heading
/// demotion) also takes trailing whitespace and a `...` closer. On `--- ` the page
/// published its YAML as a heading, and with a later `---` rule comrak's node ran on to
/// that rule and every paragraph in between vanished from the page.
#[test]
fn one_splitter_decides_what_front_matter_is() {
    let body_of = |doc: &RenderedDoc| {
        doc.blocks
            .iter()
            .map(|b| b.html.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let doc = render_document(
        "---\ntitle: My Post\n--- \n\nFirst paragraph.\n\n## Setup\n\nInstall it.\n\n---\n\nAfter.\n",
    );
    assert_eq!(doc.title.as_deref(), Some("My Post"));
    let body = body_of(&doc);
    for text in ["First paragraph.", "Install it.", "After."] {
        assert!(body.contains(text), "`{text}` must survive: {body}");
    }
    assert!(
        !body.contains("title: My Post"),
        "the YAML is not body text: {body}"
    );
    // Blanking the block keeps every later line's number: click-to-source still lands.
    let first = doc
        .blocks
        .iter()
        .find(|b| b.html.contains("First paragraph."))
        .unwrap();
    assert_eq!(first.sourcepos, "5:1-5:16");

    for closer in ["...", "---\t", "...  "] {
        let doc = render_document(&format!("---\ntitle: Closed\n{closer}\n\nBody para.\n"));
        assert_eq!(doc.title.as_deref(), Some("Closed"), "closer {closer:?}");
        let body = body_of(&doc);
        assert!(!body.contains("title: Closed"), "closer {closer:?}: {body}");
        let para = doc
            .blocks
            .iter()
            .find(|b| b.html.contains("Body para."))
            .unwrap();
        assert_eq!(para.sourcepos, "5:1-5:10", "closer {closer:?}");
    }
}

/// A block that only LOOKS like front matter (a blank line above its `---`, or no closing
/// fence) is body text by the one splitter's rule, so every key in it is dropped and the
/// YAML is published. That used to pass `--check-only --strict` in silence; it is a located
/// error now, and a document that merely opens with a thematic break stays silent.
#[test]
fn a_block_that_only_looks_like_front_matter_is_diagnosed() {
    let fm_error = |src: &str| {
        render_document(src)
            .warnings
            .into_iter()
            .find(|w| w.message.contains("front matter"))
    };
    let w = fm_error("\n---\ntitle: Blank first\n---\n\nBody.\n").expect("leading blank line");
    assert_eq!((w.line, w.severity), (Some(2), Severity::Error), "{w:?}");
    assert!(w.message.contains("first line"), "{}", w.message);

    let w =
        fm_error("---\ntitle: Unclosed\ndate: 2026-01-02\n\nBody.\n").expect("no closing fence");
    assert_eq!((w.line, w.severity), (Some(1), Severity::Error), "{w:?}");
    assert!(w.message.contains("never closed"), "{}", w.message);

    // A thematic break, a setext heading or plain prose after one is not an attempt at
    // front matter.
    for src in [
        "---\n\nJust a rule above.\n",
        "\n---\n\nText.\n",
        "Intro.\n\n---\ntitle: not front matter, a paragraph\n---\n",
        "---\nA note: set in prose\n",
    ] {
        assert!(fm_error(src).is_none(), "{src:?}: {:?}", fm_error(src));
    }
}

/// `<html lang>` is `en`, from one const, whatever the front matter says.
///
/// The parser-side pin for the `lang:` cut (2026-08-20): the key named a real read until
/// then, so asserting it is merely *unknown* would not catch a parser that still honoured
/// it. Both page builders share the one page template, which has no language slot, and
/// that is what makes preview/build parity structural instead of a promise (see
/// `serve_site`'s `a_declared_lang_is_inert_on_both_the_preview_and_the_build`).
#[test]
fn html_lang_is_the_en_baseline_and_front_matter_cannot_change_it() {
    let declared = render_html_page("---\ntitle: Bonjour\nlang: fr\n---\n\nSalut.\n", "f");
    assert!(
        has_tag(&declared, "html", &[("lang", "en")]),
        "a declared `lang:` must not reach the page: {}",
        &declared[..declared.len().min(300)]
    );
    assert!(
        !declared.contains("lang=\"fr\""),
        "no trace of the withdrawn value anywhere in the page"
    );
    assert!(
        has_tag(
            &render_html_page("---\ntitle: Hi\n---\n\nHi.\n", "f"),
            "html",
            &[("lang", "en")]
        ),
        "and a page that declares nothing paints the same baseline"
    );
}

#[test]
/// The per-document raw-injection family was retired on 2026-08-02. A leftover key must be
/// INERT (nothing reaches the page) and DIAGNOSED — the dangerous outcome for an injection
/// key is the quiet one, where an author believes their analytics snippet is still shipping.
fn retired_front_matter_include_keys_inject_nothing_and_say_so() {
    let src = "---\n\
            title: T\n\
            css:\n  text: |\n    body { color: red }\n\
            include-in-header:\n  text: |\n    <meta name=\"x\" content=\"y\">\n\
            include-before-body:\n  text: |\n    <div id=\"top-banner\"></div>\n\
            include-after-body:\n  text: |\n    <script>window.__after=1</script>\n\
            ---\n\nBody.\n";
    let page = render_html_page(src, "fallback");
    for needle in [
        "<meta name=\"x\" content=\"y\">",
        "top-banner",
        "window.__after=1",
        "body { color: red }",
    ] {
        assert!(
            !page.contains(needle),
            "a retired include key must inject nothing, found {needle:?}"
        );
    }
    let doc = render_document(src);
    for key in [
        "css",
        "include-in-header",
        "include-before-body",
        "include-after-body",
    ] {
        let msg = doc
            .warnings
            .iter()
            .map(|w| &w.message)
            .find(|m| m.contains(&format!("`{key}`")))
            .unwrap_or_else(|| {
                panic!(
                    "silently inert `{key}:` — no diagnostic in {:?}",
                    doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
                )
            });
        assert!(
            msg.starts_with("unknown front-matter key"),
            "`{key}` must be flagged as unknown, not silently inert: {msg}"
        );
    }
}

#[test]
fn missing_bibliography_file_warns() {
    // A named `.bib` that can't be read is reported on the doc's `warnings` (the core's
    // non-fatal error channel), not silently dropped. The `theme: gone.css` half of this
    // test went with the key on 2026-08-17.
    let doc = render_document_scoped_with_site(
        "---\ntitle: X\nbibliography: nope.bib\n---\n\nSee [@k].\n",
        std::path::Path::new("/taliesin-nonexistent-dir"),
        None,
    );
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.message.contains("bibliography file not found: nope.bib")),
        "got: {:?}",
        doc.warnings
    );
}

#[test]
/// The opt-in prose linter was retired on 2026-08-02. A leftover `prose-lint:` must produce
/// NO lint warnings — the failure to avoid is a document that still looks linted because the
/// key parsed. (That the key itself is flagged as unknown is
/// `frontmatter::tests::prose_lint_key_is_not_silently_accepted`.)
fn prose_lint_is_retired_and_lints_nothing() {
    let doc = render_document("---\ntitle: T\nprose-lint: true\n---\n\nThis is very very good.\n");
    assert!(
        !doc.warnings.iter().any(|w| {
            w.message.starts_with("weasel word ")
                || w.message.starts_with("repeated word ")
                || w.message.starts_with("banned term ")
        }),
        "no lint rule may still fire: {:?}",
        doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );
}
