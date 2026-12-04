//! Heading ids and slugs, duplicate ids, and the table of contents.

use super::*;

#[test]
fn toc_does_not_double_escape_entities() {
    // TOC entry text also comes from `strip_tags` (already-escaped); it must not be
    // html_escape'd again. A heading `Tips & tricks: x < y` renders its `&`/`<` as
    // entities, which must survive as `&amp;`/`&lt;` (not `&amp;amp;`/`&amp;lt;`).
    let doc = render_document("## Tips & tricks: x < y\n\nBody.\n");
    let toc = toc_html(&doc.blocks);
    assert!(
        toc.contains("Tips &amp; tricks: x &lt; y"),
        "TOC entry wrong: {toc}"
    );
    assert!(!toc.contains("&amp;amp;"), "TOC double-escaped `&`: {toc}");
    assert!(!toc.contains("&amp;lt;"), "TOC double-escaped `<`: {toc}");
}

#[test]
fn toc_href_matches_an_explicit_heading_id_containing_an_entity() {
    // The `id` reaches `toc_html` via `attr_value` over ALREADY-escaped heading HTML,
    // exactly like the entry text above — so escaping it a second time produced a TOC
    // href of `#r&amp;amp;d-notes` against an anchor of `r&amp;d-notes`: a dead link in
    // the *published build*, not just the preview. Auto-slugs strip `&`, which is why
    // only an explicit `{#id}` ever exposed it.
    let doc = render_document("## R&D notes {#r&d-notes}\n\nBody.\n");
    let heading = &doc.blocks[0].html;
    let toc = toc_html(&doc.blocks);
    // The anchor the browser resolves against, and the href it follows, both read back the
    // way the browser reads them: decoded, through the one walker.
    let anchor = extract_attr(heading, "id").expect("heading carries an explicit id");
    assert_eq!(anchor, "r&d-notes", "heading anchor changed: {heading}");
    let href = extract_attr(&toc[toc.find("<a ").unwrap()..], "href").unwrap();
    assert_eq!(
        href,
        format!("#{anchor}"),
        "TOC href must equal the heading's own id, got: {toc}"
    );
    assert!(
        !toc.contains("&amp;amp;"),
        "TOC double-escaped the id: {toc}"
    );
}

#[test]
fn explicit_heading_id_is_applied_and_stripped() {
    let doc = render_document("## Methods {#sec-methods}\n\nText.\n");
    let h = &doc.blocks[0].html;
    assert!(
        h.contains("id=\"sec-methods\""),
        "explicit id not applied: {h}"
    );
    assert!(
        !h.contains('{'),
        "the {{#id}} attribute leaked into the heading: {h}"
    );
    assert!(
        h.contains(">Methods</h2>"),
        "heading text wrong after strip: {h}"
    );

    // A heading without an attribute still gets a slug id.
    let plain = render_document("## My Heading\n");
    assert!(
        plain.blocks[0].html.contains("id=\"my-heading\""),
        "slug id missing: {}",
        plain.blocks[0].html
    );
}

#[test]
fn inline_math_heading_gets_a_clean_slug() {
    // `$…$` must not leak LaTeX into the anchor id (was `…-h-0`, `the-12-n-n-1-…`).
    // The math span contributes nothing to the slug; the surrounding text stands alone.
    let cases = [
        (
            "## Expected rank mean under $H_0$\n",
            "expected-rank-mean-under",
        ),
        ("## The $12/N(N+1)$ scaling factor\n", "the-scaling-factor"),
        ("# Deriving the $H$ statistic\n", "deriving-the-statistic"),
    ];
    for (src, want) in cases {
        let doc = render_document(src);
        let h = &doc.blocks[0].html;
        assert!(
            h.contains(&format!("id=\"{want}\"")),
            "want id={want:?}, got heading: {h}"
        );
    }
    // A lone/currency `$` is NOT a math delimiter (comrak leaves it as text), so it must
    // survive in the slug rather than being stripped as a math span.
    let money = render_document("## Save $5 on every $10 spent\n");
    assert!(
        money.blocks[0]
            .html
            .contains("id=\"save-5-on-every-10-spent\""),
        "currency wrongly stripped from slug: {}",
        money.blocks[0].html
    );
}

#[test]
fn heading_slug_respects_comrak_math_boundaries() {
    // The slug stripper must match comrak's `math_dollars` span detection exactly, or it
    // silently deletes literal words from a (load-bearing) anchor id. comrak abandons an
    // opening `$` when the next unescaped `$` is preceded by whitespace or followed by a
    // digit — it does NOT reach for a later `$`. Each case is the id comrak's own parse
    // yields (verified: `$n$` is the only math span in the first, none in the next two).
    let cases = [
        // Only `$n$` is math; `$5 or more` is literal → keep "5 or more".
        ("## Costs $5 or more $n$ items\n", "costs-5-or-more-items"),
        // Every close is digit-followed or space-preceded → whole line literal.
        ("## Total: $5+$10 = $15\n", "total-5-10-15"),
        // `$O(n)$` close is followed by `2` (digit) → not math → whole line literal.
        ("## The $O(n)$2x speedup\n", "the-o-n-2x-speedup"),
        // First `$` abandoned (space before the next `$`); only `$y$` is math.
        ("## $x $y$\n", "x"),
        // Display `$$…$$` may have whitespace after the opening `$$`.
        ("## Cost $$ x $$ table\n", "cost-table"),
    ];
    for (src, want) in cases {
        let doc = render_document(src);
        let h = &doc.blocks[0].html;
        assert!(
            h.contains(&format!("id=\"{want}\"")),
            "want id={want:?}, got heading: {h}"
        );
    }
}

#[test]
fn duplicate_explicit_heading_ids_are_deduped() {
    // Two headings with the SAME explicit `{#dup}` must NOT emit duplicate element
    // ids (which would silently break in-page anchors): the second
    // gets a `-N` suffix, and a located warning is raised.
    let doc = render_document("# Title {#dup}\n\nText.\n\n# Title {#dup}\n\nMore.\n");
    let headings: Vec<&str> = doc
        .blocks
        .iter()
        .filter(|b| b.html.starts_with("<h"))
        .map(|b| b.html.as_str())
        .collect();
    assert_eq!(
        headings.len(),
        2,
        "expected two heading blocks: {headings:?}"
    );
    assert!(
        headings[0].contains("id=\"dup\""),
        "first id missing: {}",
        headings[0]
    );
    assert!(
        headings[1].contains("id=\"dup-1\"") && !headings[1].contains("id=\"dup\""),
        "second duplicate explicit id not deduped: {}",
        headings[1]
    );
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.message.contains("duplicate heading id")),
        "no duplicate-heading-id warning: {:?}",
        doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );

    // An explicit id colliding with an autoslug is also deduped (autoslug first).
    let mixed = render_document("# Intro\n\nText.\n\n# Other {#intro}\n");
    let mixed_h: Vec<&str> = mixed
        .blocks
        .iter()
        .filter(|b| b.html.starts_with("<h"))
        .map(|b| b.html.as_str())
        .collect();
    assert!(mixed_h[0].contains("id=\"intro\""), "{}", mixed_h[0]);
    assert!(
        mixed_h[1].contains("id=\"intro-1\""),
        "explicit id colliding with an autoslug not deduped: {}",
        mixed_h[1]
    );
}

/// `@sec-` was cut on 2026-12-04 at zero use. A heading's `{#sec-x}` is a plain id, linked
/// as `[text](#sec-x)`; `@sec-x` is literal text that reports nothing, like any unknown
/// prefix (see `XREF_LABELS`).
#[test]
fn a_sec_label_is_a_plain_heading_id_and_at_sec_is_literal_text() {
    let doc = render_document("## Methods {#sec-methods}\n\nSee @sec-methods.\n");
    let body = doc.body_html();
    assert!(
        body.contains("id=\"sec-methods\""),
        "heading id kept: {body}"
    );
    assert!(
        body.contains("See @sec-methods.") && !body.contains("tali-xref"),
        "literal text, no cross-reference link: {body}"
    );
    assert!(!crate::cite::is_xref_anchor("sec-methods"));
    assert!(crate::cite::validate_xrefs(&doc.blocks, None).is_empty());
}

#[test]
fn headings_get_deduped_anchor_ids() {
    let doc = render_document("# Intro\n\nbody\n\n# Intro\n");
    assert!(
        doc.blocks[0].html.starts_with("<h1 id=\"intro\""),
        "got: {}",
        doc.blocks[0].html
    );
    // a repeated heading slug is deduped with a -N suffix.
    let last = doc.blocks.last().unwrap();
    assert!(last.html.contains("id=\"intro-1\""), "got: {}", last.html);
}

#[test]
fn toc_page_lists_headings_with_anchor_links() {
    // Top-level `toc:` — the form the guide teaches. (This fixture used the Quarto
    // `format: html: toc:` shape, which only worked because `detect_toc` trimmed before
    // matching; that scan is top-level-only now, so the nested form no longer applies.)
    let page = render_html_page(
        "---\ntitle: Doc\ntoc: true\n---\n\n# A\n\ntext\n\n## B\n",
        "fb",
    );
    assert!(page.contains("id=\"TOC\""), "missing TOC nav");
    assert!(
        page.contains("<body class=\"has-toc\">"),
        "missing toc layout class"
    );
    assert!(
        page.contains("<a href=\"#a\">A</a>"),
        "missing TOC entry for A: {page}"
    );
    assert!(
        page.contains("<a href=\"#b\">B</a>"),
        "missing nested TOC entry for B"
    );
}

#[test]
fn no_toc_when_not_requested() {
    let page = render_html_page("---\ntitle: Doc\n---\n\n# A\n", "fb");
    // (the `#TOC`/`has-toc` CSS rules are always present; assert on markup.)
    assert!(
        !page.contains("<nav id=\"TOC\""),
        "TOC nav should be absent without toc: true"
    );
    assert!(
        !page.contains("<body class=\"has-toc\">"),
        "toc layout should be off"
    );
}

/// A heading inside a `:::` div is a section, so the TOC lists it too.
/// The TOC read each block's LEADING tag only, and a div is one block whose html holds its
/// headings, so a `## Inside` wrapped in `.column-page` was missing from a website page's
/// TOC (audit 2026-09-24, WP13 leftover). The candidates are the headings the render's walk
/// emitted as blocks, which carry a `data-block-id`: a quoted heading and a callout's title
/// are not among them.
#[test]
fn the_toc_lists_a_heading_inside_a_div_in_document_order() {
    let doc = render_document(
        "## One\n\n::: {.column-page}\n## Inside **bold**\n\nText.\n:::\n\n> ## Quoted\n\n\
         ::: {.callout-note}\n## Title\n\nBody.\n:::\n\n## Two\n",
    );
    let toc = toc_html(&doc.blocks);
    let hrefs: Vec<String> = attr_values(&toc, "href").map(|v| v.into_owned()).collect();
    assert_eq!(hrefs, ["#one", "#inside-bold", "#two"], "{toc}");
    assert!(
        toc.contains(">Inside bold</a>"),
        "the heading's own text: {toc}"
    );
    assert_eq!(toc_entry_count(&doc.blocks), 3);
}

#[test]
fn toc_filter_is_relative_to_the_shallowest_heading() {
    // A titleless document whose sections start at <h2> (shallowest level = 2): the TOC
    // shows three levels (h2/h3/h4) and drops h5. This is the relative window, not the
    // old absolute `level <= 3` (which would have stopped at h3 and shown only two).
    let doc = render_document("## A\n\n### B\n\n#### C\n\n##### D\n");
    assert_eq!(
        toc_entry_count(&doc.blocks),
        3,
        "h2/h3/h4 shown, h5 dropped"
    );
    // A conventional document (shallowest level = 1) is unchanged: h1/h2/h3 shown, h4 dropped.
    let doc = render_document("# A\n\n## B\n\n### C\n\n#### D\n");
    assert_eq!(
        toc_entry_count(&doc.blocks),
        3,
        "h1/h2/h3 shown, h4 dropped"
    );
}

#[test]
fn a_repeated_explicit_id_is_deduped_and_reported_wherever_it_is_written() {
    // Item A10. Only headings deduped an explicit `{#id}`; every other construct wrote the
    // author's id straight into the element, so one shared partial included twice emitted
    // `<h2 id="sec-shared">` + `<h2 id="sec-shared-1">` correctly beside two identical
    // `<figure id="fig-shared">`. The ruling is RENAME, not refuse: the first definition
    // keeps the author's spelling so their links still resolve, and the duplicate is an
    // error-severity, located diagnostic rather than silently invalid HTML.
    let doc = render_document_scoped_with_site(
        "---\ntitle: X\n---\n\n\
         ![Cap](a.png){#fig-shared}\n\n\
         ![Cap](a.png){#fig-shared}\n\n\
         ::: {#dup-div}\nbody\n:::\n\n\
         ::: {#dup-div}\nbody two\n:::\n",
        std::path::Path::new("."),
        None,
    );
    let ids: Vec<&str> = doc
        .blocks
        .iter()
        .filter_map(|b| {
            let i = b.html.find(" id=\"")? + 5;
            let rest = &b.html[i..];
            Some(&rest[..rest.find('"')?])
        })
        .collect();
    assert_eq!(
        ids,
        vec!["fig-shared", "fig-shared-1", "dup-div", "dup-div-1"],
        "the FIRST of each pair keeps the author's own spelling"
    );

    let dups: Vec<&Warning> = doc
        .warnings
        .iter()
        .filter(|w| w.message.contains("duplicate element id"))
        .collect();
    assert_eq!(dups.len(), 2, "one per duplicate: {:?}", doc.warnings);
    assert!(
        dups.iter().all(|w| w.severity == Severity::Error),
        "a duplicate id is invalid HTML, not advice: {dups:?}"
    );
    // Located at the SECOND definition, like the duplicate-heading warning beside it: that
    // is the one the author has to change.
    assert_eq!(dups[0].line, Some(7), "the second figure: {:?}", dups[0]);
    assert_eq!(dups[1].line, Some(13), "the second div: {:?}", dups[1]);
    // The div pair is the half that had NO diagnostic at all before: a figure at least drew
    // `register_xref`'s duplicate-label error, a plain `{#id}` drew silence.
    assert!(dups[1].message.contains("dup-div-1"), "{:?}", dups[1]);

    // A hand-written `-1` already on the page must not be handed out a second time.
    let clash = render_document_scoped_with_site(
        "---\ntitle: X\n---\n\n\
         ![A](a.png){#fig-plot-1}\n\n![B](a.png){#fig-plot}\n\n![C](a.png){#fig-plot}\n",
        std::path::Path::new("."),
        None,
    );
    let clash_ids: Vec<&str> = clash
        .blocks
        .iter()
        .filter_map(|b| {
            let i = b.html.find(" id=\"")? + 5;
            let rest = &b.html[i..];
            Some(&rest[..rest.find('"')?])
        })
        .collect();
    assert_eq!(clash_ids, vec!["fig-plot-1", "fig-plot", "fig-plot-2"]);

    // The positive control: a page with no collision is untouched and silent, so the pass
    // cannot be passing the assertions above by renaming everything it sees.
    let clean = render_document_scoped_with_site(
        "---\ntitle: X\n---\n\n## One {#sec-one}\n\n![Cap](a.png){#fig-one}\n\n::: {#note}\nbody\n:::\n",
        std::path::Path::new("."),
        None,
    );
    assert!(
        clean
            .blocks
            .iter()
            .any(|b| b.html.contains("id=\"fig-one\"")),
        "the lone figure keeps its id"
    );
    assert!(
        !clean
            .warnings
            .iter()
            .any(|w| w.message.contains("duplicate element id")),
        "no collision, no warning: {:?}",
        clean.warnings
    );
}

/// A code sample that SHOWS a duplicate `id="…"` is text, not markup.
///
/// **The defect (Fable audit FA11).** `rename_repeated_ids` scanned flat HTML for ` id="`
/// with no tag-versus-text state, and `escape_html` did not escape `"` then. A fence or an
/// inline code span displaying `<div id="example">` twice therefore had its **visible
/// text** rewritten to `example-1`, and the page drew two error-severity "duplicate element
/// id" diagnostics about elements that do not exist. Fenced blocks in a *known* language
/// survived only because syntect escapes quotes; a plain fence reaches the escaper verbatim.
#[test]
fn a_code_sample_showing_a_duplicate_id_is_left_alone() {
    let doc = render_document(
        "---\ntitle: T\n---\n\n\
         ```\n<div id=\"example\">one</div>\n```\n\n\
         ```\n<div id=\"example\">two</div>\n```\n\n\
         Inline: `<div id=\"example\">`\n",
    );
    let html: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        !html.contains("example-1"),
        "a code sample's visible text was rewritten: {html}"
    );
    // Displayed as escaped text, which the browser shows as `id="example"`.
    assert_eq!(
        html.matches("id=&quot;example&quot;").count(),
        3,
        "all three displayed ids must survive verbatim: {html}"
    );
    assert!(
        !doc.warnings
            .iter()
            .any(|w| w.message.contains("duplicate element id")),
        "prose about HTML is not a duplicate id: {:?}",
        doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );

    // The real case still renames and still warns, or the assertion above would be a way
    // of switching the check off.
    let real = render_document(
        "---\ntitle: T\n---\n\n\
         ::: {#shared}\nfirst\n:::\n\n::: {#shared}\nsecond\n:::\n",
    );
    let real_html: String = real.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        real_html.contains("id=\"shared\"") && real_html.contains("id=\"shared-1\""),
        "a genuinely repeated element id must still be renamed: {real_html}"
    );
    assert!(
        real.warnings
            .iter()
            .any(|w| w.message.contains("duplicate element id")),
        "and still draw its diagnostic"
    );
}

/// A heading's slug is built from the text the reader sees. A character reference in the
/// source (`&amp;`, `&lt;`, `&#169;`) renders as one character, but the slug read the
/// source spelling, so `## R&amp;D &lt;notes&gt;` was anchored `r-amp-d-lt-notes-gt`,
/// words that appear nowhere on the page. A heading typed with the characters themselves
/// is the control: its slug is unchanged.
#[test]
fn a_heading_slug_reads_character_references_as_the_characters_they_name() {
    let id = |src: &str| {
        render_document(src)
            .blocks
            .iter()
            .find_map(|b| extract_attr(&b.html, "id"))
    };
    assert_eq!(
        id("## R&amp;D &lt;notes&gt; &#169; x\n").as_deref(),
        Some("r-d-notes-x")
    );
    assert_eq!(id("## R&D <notes> © x\n").as_deref(), Some("r-d-notes-x"));
    assert_eq!(id("## Tom & Jerry\n").as_deref(), Some("tom-jerry"));
}

/// A heading that links somewhere must not put the link TARGET in its own anchor id.
///
/// The slug is built from the heading's markdown line, and `slugify` keeps every
/// alphanumeric run it finds — a URL is nothing but those. `## See [the guide](using/
/// writing.html) for more` slugged as `see-the-guide-using-writing-html-for-more`, and that
/// id is what the on-page TOC links to and what a reader copies out of the address bar. `strip_math_for_slug` is the same patch for the
/// same leak one construct along.
#[test]
fn a_link_in_a_heading_does_not_leak_its_url_into_the_anchor() {
    let doc = render_document("## See [the guide](using/writing.html) for more\n");
    let id = doc.blocks.iter().find_map(|b| extract_attr(&b.html, "id"));
    assert_eq!(id.as_deref(), Some("see-the-guide-for-more"), "{doc:?}");

    // The reference spelling too, and an image's alt text is visible-ish text that stays.
    let refs = render_document("## Read [the paper][p] now\n\n[p]: https://example.com/x.pdf\n");
    assert_eq!(
        refs.blocks
            .iter()
            .find_map(|b| extract_attr(&b.html, "id"))
            .as_deref(),
        Some("read-the-paper-now")
    );

    // An autolink IS its own visible text, so it still slugs — nothing was over-stripped.
    let auto = render_document("## Mirror at <https://example.com>\n");
    assert_eq!(
        auto.blocks
            .iter()
            .find_map(|b| extract_attr(&b.html, "id"))
            .as_deref(),
        Some("mirror-at-https-example-com")
    );

    // And a heading with no link is untouched.
    let plain = render_document("## Plain heading here\n");
    assert_eq!(
        plain
            .blocks
            .iter()
            .find_map(|b| extract_attr(&b.html, "id"))
            .as_deref(),
        Some("plain-heading-here")
    );
}
