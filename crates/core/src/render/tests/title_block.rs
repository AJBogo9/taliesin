//! The title block, its byline, the leading-h1 title fallback and heading demotion.

use super::*;

#[test]
fn front_matter_title_extracted_and_rendered_as_title_block() {
    let doc = render_document("---\ntitle: \"My Post\"\nfoo: bar\n---\n\nBody.\n");
    assert_eq!(doc.title.as_deref(), Some("My Post"));
    // A generated title block is prepended, then the body paragraph.
    assert_eq!(doc.blocks.len(), 2);
    assert_eq!(doc.blocks[0].id, "tali-title-block");
    assert!(
        has_element(
            &doc.blocks[0].html,
            "h1",
            &[("class", "title")],
            "My Post</h1>"
        ),
        "got: {}",
        doc.blocks[0].html
    );
    assert!(doc.blocks[1].html.contains("Body."));
}

#[test]
fn title_block_style_none_injects_a_hidden_h1_but_no_visible_block() {
    let doc = render_document("---\ntitle: \"Blog\"\ntitle-block-style: none\n---\n\nIntro.\n");
    // Metadata title is preserved (drives `<title>`, OpenGraph, nav)...
    assert_eq!(doc.title.as_deref(), Some("Blog"));
    // ...and no VISIBLE title-block header is emitted...
    assert!(
        !doc.blocks.iter().any(|b| b.id == "tali-title-block"),
        "expected no visible title block, got ids: {:?}",
        doc.blocks.iter().map(|b| &b.id).collect::<Vec<_>>()
    );
    // ...but a visually-hidden <h1> now carries the page title so a listing/section page has
    // one `<h1>` for SEO + heading-nav (PA-H2) instead of opening at an H2/H3 card.
    let sr = doc
        .blocks
        .iter()
        .find(|b| b.id == "tali-sr-title")
        .expect("a hidden <h1> should be injected");
    assert!(
        has_tag(&sr.html, "h1", &[("class", "tali-sr-only")]) && sr.html.contains(">Blog</h1>"),
        "got: {}",
        sr.html
    );
    assert!(doc.blocks.iter().any(|b| b.html.contains("Intro.")));
}

#[test]
fn title_block_style_none_does_not_duplicate_an_existing_h1() {
    // A page with its own `# Heading` already has an `<h1>`, so the
    // hidden-title injection must stay out — one `<h1>` per page.
    let doc =
        render_document("---\ntitle: Home\ntitle-block-style: none\n---\n\n# Welcome\n\nHi.\n");
    assert!(
        !doc.blocks.iter().any(|b| b.id == "tali-sr-title"),
        "must not inject a second h1 when the body already has one"
    );
    assert_eq!(
        doc.blocks
            .iter()
            .filter(|b| has_tag(&b.html, "h1", &[]))
            .count(),
        1,
        "exactly one <h1> per page"
    );
}

#[test]
fn title_block_includes_date_and_description() {
    let doc = render_document("---\ntitle: T\ndate: 2026-05-15\ndescription: D\n---\n\nx\n");
    let h = &doc.blocks[0].html;
    assert!(has_tag(h, "*", &[("class", "tali-title-block")]));
    assert!(
        has_element(h, "p", &[("class", "description")], "D</p>"),
        "got: {h}"
    );
    assert!(
        has_element(
            h,
            "time",
            &[("datetime", "2026-05-15")],
            "15 May 2026</time>"
        ),
        "got: {h}"
    );
}

/// The title block of `src` rendered as a page of a project whose `_site.yml` says
/// `author: Ada Lovelace`.
fn title_block_in_site_by_ada(src: &str) -> String {
    let site = SiteDefaults {
        author: Some("Ada Lovelace".to_string()),
    };
    let doc = render_document_scoped_with_site(src, &std::env::temp_dir(), Some(&site));
    doc.blocks
        .iter()
        .find(|b| b.id == "tali-title-block")
        .map(|b| b.html.clone())
        .unwrap_or_default()
}

/// A post on the tech blog sets `date:`; the site sets the author. Google Scholar wants the
/// author's name visible near the title, beside the head's `citation_author`, so the dated
/// title block shows the site author beside the date.
#[test]
fn a_dated_page_with_no_author_shows_the_site_author_in_its_byline() {
    let h = title_block_in_site_by_ada("---\ntitle: T\ndate: 2026-05-15\n---\n\nx\n");
    assert!(
        h.contains(
            "<div class=\"tali-title-meta\"><span class=\"tali-byline\">\
             <span class=\"tali-author\">Ada Lovelace</span></span>\
             <time datetime=\"2026-05-15\">15 May 2026</time></div>"
        ),
        "the site author fills the byline beside the date: {h}"
    );
}

/// The fallback is for dated pages only. The home page, a listing and the privacy page
/// carry no date, and a byline there would read as an article credit on a page that is not
/// an article.
#[test]
fn an_undated_page_does_not_borrow_the_site_author() {
    let h = title_block_in_site_by_ada("---\ntitle: Privacy\n---\n\nx\n");
    assert!(h.contains("Privacy"), "the title block is there: {h}");
    assert!(
        !h.contains("tali-byline"),
        "no byline on an undated page: {h}"
    );
}

/// `build post.tmd` renders the same title block as `build <dir>`: the single-document
/// path reads the project's `author:` as it reads the project's `bibliography:`.
#[test]
fn a_project_post_built_on_its_own_shows_the_site_author_too() {
    let root = TempDir::with_files(&[
        ("_site.yml", "title: J\nauthor: Ada Lovelace\n"),
        (
            "posts/p/index.tmd",
            "---\ntitle: P\ndate: 2026-05-15\n---\n\nx\n",
        ),
    ]);
    let base = root.join("posts/p");
    let src = std::fs::read_to_string(base.join("index.tmd")).unwrap();
    let doc = render_single_doc(&src, &base);
    assert!(
        has_element(
            &doc.blocks[0].html,
            "span",
            &[("class", "tali-author")],
            "Ada Lovelace</span>"
        ),
        "{}",
        doc.blocks[0].html
    );
}

#[test]
fn front_matter_only_yields_just_the_title_block() {
    let doc = render_document("---\ntitle: Only Meta\n---\n");
    assert_eq!(doc.title.as_deref(), Some("Only Meta"));
    // Only the generated title block (no body content).
    assert_eq!(doc.blocks.len(), 1);
    assert_eq!(doc.blocks[0].id, "tali-title-block");
}

#[test]
fn front_matter_without_title_yields_no_blocks() {
    // No title -> no title block, and no body -> empty.
    assert!(render_document("---\nfoo: bar\n---\n").blocks.is_empty());
}

/// A front-matter-less document starting with an `# H1` used to render `<title>` as the
/// file stem (standalone) or as nothing at all (site path, where `og:title` then quietly
/// borrowed the site's own name). The leading H1 is what the author called the page:
/// promote it. A better default, not a new knob. Front matter still wins, only a LEADING
/// level-one heading counts, and the promoted value is the heading's plain text.
#[test]
fn a_leading_h1_titles_a_standalone_page_instead_of_the_file_stem() {
    // The text of the page's `<title>`, found through the tag walker.
    let title = |html: &str| -> String {
        let t = tags(html)
            .find(|t| t.name.eq_ignore_ascii_case("title"))
            .expect("a <title>");
        let rest = &html[t.at + t.text.len()..];
        rest[..rest.find("</title>").expect("a closed <title>")].to_string()
    };

    let doc = super::render_document("# My Great Post\n\nBody.\n");
    // `RenderedDoc::title` still means "the front-matter title", so a site can prefer its
    // own authored page title over the heading.
    assert_eq!(doc.title, None);
    assert_eq!(
        title(&built_page(&doc, "the-file-stem")),
        "My Great Post",
        "the leading h1 must beat the file stem"
    );

    let page = |src: &str| title(&render_html_page(src, "stem"));
    assert_eq!(
        page("---\ntitle: Real Title\n---\n\n# Something Else\n\nBody.\n"),
        "Real Title",
        "front matter wins"
    );
    // An h2 first: a section, not the document's name.
    assert_eq!(page("## A section\n\n# A late h1\n"), "stem");
    // Prose before the first h1: the h1 is not the document's name either.
    assert_eq!(page("An intro paragraph.\n\n# Not the title\n"), "stem");
    // No headings at all, and no content at all.
    assert_eq!(page("Just prose.\n"), "stem");
    assert_eq!(page(""), "stem");

    // The block's html carries an anchor id, inline markup and entities. `<title>` escapes
    // its input, so the promoted value must be decoded plain text or `&` ships as `&amp;amp;`.
    assert_eq!(
        page("# `code` & *emphasis* <br> end\n"),
        "code &amp; emphasis  end",
        "expected decoded-then-escaped title"
    );
}

#[test]
fn title_block_demotes_body_headings_to_a_single_h1() {
    let doc = render_document("---\ntitle: \"Post\"\n---\n\n# Theory\n\n## Model\n\n### Detail\n");
    // The only <h1> is the title block; body sections each shift down one level.
    let body = doc
        .blocks
        .iter()
        .map(|b| b.html.as_str())
        .collect::<String>();
    assert_eq!(
        count_tags(&body, "h1", &[]),
        1,
        "exactly one h1 (the title):\n{body}"
    );
    assert!(has_element(
        &doc.blocks[0].html,
        "h1",
        &[("class", "title")],
        "Post</h1>"
    ));
    assert!(
        leading_tag_is(&doc.blocks[1].html, "h2", &[]),
        "# Theory -> h2, got: {}",
        doc.blocks[1].html
    );
    assert!(
        leading_tag_is(&doc.blocks[2].html, "h3", &[]),
        "## Model -> h3, got: {}",
        doc.blocks[2].html
    );
    assert!(
        leading_tag_is(&doc.blocks[3].html, "h4", &[]),
        "### Detail -> h4, got: {}",
        doc.blocks[3].html
    );
}

#[test]
fn demotion_preserves_anchor_id_and_source_keyed_block_id() {
    let titled = render_document("---\ntitle: T\n---\n\n# Methods\n");
    let demoted = &titled.blocks[1]; // the body heading, demoted h1 -> h2
    assert!(
        leading_tag_is(&demoted.html, "h2", &[]),
        "got: {}",
        demoted.html
    );
    // The anchor slug is text-derived, so it survives demotion (#anchors hold).
    assert!(
        has_tag(&demoted.html, "*", &[("id", "methods")]),
        "anchor id unchanged: {}",
        demoted.html
    );
    // block-id hashes the SOURCE line, not the emitted tag: same source `# Methods` -> same id.
    let undemoted = render_document("# Methods\n"); // no title block, so <h1> stays
    assert_eq!(
        demoted.id, undemoted.blocks[0].id,
        "block-id keys off source, not the tag"
    );
}

#[test]
fn heading_demotion_clamps_at_h6() {
    // The shift is relative to the page's shallowest heading (AP7-1), so a `#`-rooted page
    // is the one that can push a body `######` past `<h6>`. It has nowhere lower to go, so
    // it stays `<h6>` (never `<h7>`) and the deepest two levels collapse together.
    let doc = render_document("---\ntitle: T\n---\n\n# Top\n\n###### Deep\n");
    assert!(
        leading_tag_is(&doc.blocks[1].html, "h2", &[]),
        "got: {}",
        doc.blocks[1].html
    );
    assert!(
        leading_tag_is(&doc.blocks[2].html, "h6", &[]),
        "got: {}",
        doc.blocks[2].html
    );
    // A LONE `######` is that page's whole outline, so it is its top level and emits as
    // `<h2>` under the title — the shift is negative here, which an absolute `+1` could
    // never do (it left the page reading `h1` then `h6`).
    let lone = render_document("---\ntitle: T\n---\n\n###### Deep\n");
    assert!(
        leading_tag_is(&lone.blocks[1].html, "h2", &[]),
        "got: {}",
        lone.blocks[1].html
    );
}

#[test]
fn hidden_title_block_leaves_body_headings_alone() {
    // `title-block-style: none` emits no title block, so the trigger is absent: a body
    // `# Section` stays <h1> (the author's own heading hierarchy is untouched).
    let doc = render_document("---\ntitle: T\ntitle-block-style: none\n---\n\n# Section\n");
    assert!(
        leading_tag_is(&doc.blocks[0].html, "h1", &[]),
        "got: {}",
        doc.blocks[0].html
    );
}

#[test]
fn a_demoted_post_still_lists_all_its_sections_in_the_toc() {
    // After demotion the sections are h2/h3/h4; the relative TOC filter surfaces all three
    // (the title block starts with <header>, not <hN>, so it is not counted as a heading).
    let doc = render_document("---\ntitle: T\n---\n\n# A\n\n## B\n\n### C\n");
    assert_eq!(
        toc_entry_count(&doc.blocks),
        3,
        "all three demoted sections listed"
    );
}
