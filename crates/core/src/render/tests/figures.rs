//! Numbered figures and tables, their captions and cross-references.

use super::*;

/// A `{bash}`/`{sql}`/`{julia}`/… cell is neither render-emitted (`{js}`) nor
/// kernel-executed, so a `label: fig-*` on one can never materialize a
/// figure. It must NOT burn a figure number or register a phantom anchor that shifts
/// every later figure down by one — the classic `@fig-x` resolving to a "Figure 1" no
/// element carries. The cell's source still shows (the author wants to display it), but
/// as a plain code block, and a located warning names the unreferenceable label.
#[test]
fn a_labelled_non_executable_lang_never_phantoms_a_figure_number() {
    let doc = render_document(
        "```{bash}\n#| label: fig-shell\n#| fig-cap: \"Shell\"\necho hi\n```\n\n\
         ![A real one.](r.png){#fig-real}\n\nSee @fig-real.\n",
    );
    let body = doc.body_html();
    // The bash source still shows (visible, not hidden) ...
    assert!(
        strip_tags(&body).contains("echo hi"),
        "the bash source must stay visible: {body}"
    );
    // ... but as a plain code block, NOT a numbered figure carrying the phantom anchor.
    assert!(
        !body.contains("id=\"fig-shell\""),
        "no element must carry the phantom `fig-shell` anchor: {body}"
    );
    assert!(
        !body.contains("Figure&nbsp;1</span>: Shell"),
        "the bash cell must not become a numbered figure: {body}"
    );
    // The real figure keeps number 1: the phantom must not have burned it to Figure 2.
    assert!(
        has_element(
            &body,
            "a",
            &[("href", "#fig-real"), ("class", "tali-xref")],
            "Figure&nbsp;1</a>"
        ),
        "the real figure must stay Figure 1, not be shifted by a phantom: {body}"
    );
    // A located warning names the unreferenceable label AND the reason (the language).
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.message.contains("fig-shell") && w.message.contains("bash")),
        "expected an unreferenceable-label warning naming the language: {:?}",
        doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );
}

/// A `tbl-` cell's number is assigned by `apply_table_captions`, which runs AFTER
/// `group_divs` has folded containers — and it read `blocks[i].cell`, which a folded cell no
/// longer has. So a `#| label: tbl-x` cell inside a `.callout-note` or a `.column-page`
/// kept `number: ""`: the executor (which reads the NESTED copy) injected a caption reading
/// "Table&nbsp;: Latencies", `@tbl-x` never resolved, and the resulting error-severity broken
/// cross-reference failed `build --strict` on a document that is perfectly valid.
///
/// Numbering must also stay in DOCUMENT order across the fold, since a container's children
/// are inside it: a folded table before a top-level one is Table 1, not Table 2.
#[test]
fn a_table_cell_folded_into_a_container_still_gets_its_number() {
    let doc = render_document(
        "See @tbl-in and @tbl-after.\n\n\
         ::: {.callout-note}\n```{python}\n#| label: tbl-in\n#| tbl-cap: Latencies\ndf\n```\n:::\n\n\
         ```{python}\n#| label: tbl-after\n#| tbl-cap: Sizes\ndf2\n```\n",
    );
    let folded = doc.blocks[1].nested[0]
        .cell
        .as_ref()
        .and_then(|c| c.table.as_ref())
        .expect("the folded cell is recorded on Block::nested with its table role");
    assert_eq!(folded.number, "1", "the folded table numbers first");
    let after = doc.blocks[2]
        .cell
        .as_ref()
        .and_then(|c| c.table.as_ref())
        .expect("the top-level table cell");
    assert_eq!(
        after.number, "2",
        "document order is preserved across the fold"
    );
    // Both anchors resolved, so neither `@tbl-` is left as a marker for `validate_xrefs`.
    let body = doc.body_html();
    assert!(
        has_element(
            &body,
            "a",
            &[("href", "#tbl-in"), ("class", "tali-xref")],
            "Table&nbsp;1</a>"
        ),
        "the folded table's xref resolves: {body}"
    );
    assert!(
        has_element(
            &body,
            "a",
            &[("href", "#tbl-after"), ("class", "tali-xref")],
            "Table&nbsp;2</a>"
        ),
        "got: {body}"
    );
}

/// The same phantom-anchor defect on the TABLE axis: a table only ever materializes
/// from executed output (a Python DataFrame), so a `label: tbl-*` on a `{bash}` cell
/// must not burn a table number or register a phantom `@tbl-` anchor. Here a real
/// python table (`c.table` is set at render time, so it numbers even without a kernel)
/// must stay Table 1, not be shifted to Table 2 by the bash cell.
#[test]
fn a_labelled_non_executable_lang_never_phantoms_a_table_number() {
    let doc = render_document(
        "```{bash}\n#| label: tbl-shell\n#| tbl-cap: \"Shell\"\necho hi\n```\n\n\
         ```{python}\n#| label: tbl-real\n#| tbl-cap: \"Real\"\ndf\n```\n\nSee @tbl-real.\n",
    );
    let body = doc.body_html();
    assert!(
        strip_tags(&body).contains("echo hi"),
        "the bash source must stay visible: {body}"
    );
    assert!(
        !body.contains("id=\"tbl-shell\""),
        "no element must carry the phantom `tbl-shell` anchor: {body}"
    );
    assert!(
        has_element(
            &body,
            "a",
            &[("href", "#tbl-real"), ("class", "tali-xref")],
            "Table&nbsp;1</a>"
        ),
        "the real table must stay Table 1, not be shifted by a phantom: {body}"
    );
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.message.contains("tbl-shell") && w.message.contains("bash")),
        "expected an unreferenceable-label warning naming the language: {:?}",
        doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );
}

#[test]
fn a_bracketed_fig_reference_resolves_as_a_crossref_not_a_citation() {
    // `[@fig-x]` (bracketed) must resolve as a CROSS-REFERENCE, not fall through the citation
    // renderer. No corpus doc or test used the bracketed cross-ref form (all use the bare
    // `@fig-x`), so the `xref_link` call inside `render_citation_group` was entirely uncovered:
    // dropping it would silently render `[@fig-x]` as a bogus numeric citation + a phantom
    // References entry.
    let doc = render_document("![A fit.](fit.png){#fig-fit}\n\nAs in [@fig-fit].\n");
    let body = doc.body_html();
    assert!(
        has_element(
            &body,
            "a",
            &[("href", "#fig-fit"), ("class", "tali-xref")],
            "Figure&nbsp;1</a>"
        ),
        "bracketed [@fig-fit] must resolve to the numbered figure link: {body}"
    );
    assert!(
        !body.contains("ref-fig-fit"),
        "it must NOT fall through to a citation with a References entry: {body}"
    );
}

#[test]
fn table_caption_is_numbered_folded_and_referenceable() {
    let doc = render_document(
        "| a | b |\n|---|---|\n| 1 | 2 |\n\n: My caption {#tbl-data}\n\nSee @tbl-data.\n",
    );
    let body = doc.body_html();
    assert!(
        has_tag(&body, "table", &[("id", "tbl-data")]),
        "table did not get the explicit id: {body}"
    );
    assert!(
        body.contains(
            "<caption><span class=\"tali-caption-label\">Table&nbsp;1</span>: My caption</caption>"
        ),
        "caption not folded/numbered into the table: {body}"
    );
    // The caption paragraph must be CONSUMED, not merely reproduced: it should appear once,
    // inside the `<caption>`, and nowhere else. This used to check for a stray `>: My
    // caption`, which the label span now legitimately produces (`</span>: My caption`), so it
    // counts occurrences instead of matching a shape the markup is allowed to have.
    assert!(
        !body.contains("{#tbl-data}") && body.matches("My caption").count() == 1,
        "the caption paragraph leaked instead of folding into the table: {body}"
    );
    assert!(
        has_element(&body, "*", &[("class", "tali-xref")], "Table&nbsp;1</a>"),
        "@tbl-data did not resolve to a number: {body}"
    );
}

#[test]
fn standalone_image_becomes_a_numbered_figure() {
    let doc = render_document("![Scree plot](scree.png){#fig-scree}\n");
    let h = &doc.blocks[0].html;
    assert!(leading_tag_is(h, "figure", &[]), "got: {h}");
    assert!(has_tag(h, "*", &[("id", "fig-scree")]), "got: {h}");
    // Centred unconditionally: `fig-align=` was cut on 2026-08-09 (see `emit_figure`).
    assert!(
        has_tag(h, "*", &[("class", "tali-figure tali-figure-center")]),
        "got: {h}"
    );
    assert!(has_tag(h, "img", &[("src", "scree.png")]), "got: {h}");
    assert!(
        h.contains("<figcaption><span class=\"tali-caption-label\">Figure&nbsp;1</span>: Scree plot</figcaption>"),
        "got: {h}"
    );
    assert!(!h.contains("{#fig-"), "the attribute block leaked: {h}");
    // the figure still carries the block model attributes.
    assert!(
        h.contains("data-block-id=") && h.contains("data-sourcepos="),
        "got: {h}"
    );
}

/// Images #9: only a `#fig-` id makes a numbered figure, as the guide says. Any standalone
/// image with alt text used to become "Figure N" with its alt as the caption, so writing
/// good alt text (which the a11y lint asks for) changed the page and shifted every `@fig-`
/// number after it. And a figure's `<img>` repeated its caption as `alt`, so a screen
/// reader read the same sentence twice; the figcaption is the description, the image is
/// presentational (`alt=""`), as for an executed figure.
#[test]
fn only_a_fig_label_makes_a_numbered_figure_and_its_image_is_not_read_twice() {
    let doc = render_document(
        "![A grey cat asleep on a keyboard.](cat.png)\n\n\
         ![Loss falls to zero.](loss.png){#fig-loss}\n\nSee @fig-loss.\n",
    );
    let cat = &doc.blocks[0].html;
    assert!(
        !cat.contains("<figure") && !cat.contains("Figure"),
        "an image with alt text and no label became a figure: {cat}"
    );
    assert!(
        has_tag(cat, "*", &[("alt", "A grey cat asleep on a keyboard.")]),
        "an unlabelled image keeps its alt: {cat}"
    );
    let fig = &doc.blocks[1].html;
    assert!(
        has_element(
            fig,
            "span",
            &[("class", "tali-caption-label")],
            "Figure&nbsp;1</span>: Loss falls"
        ),
        "the unlabelled image burned a number, shifting @fig-loss: {fig}"
    );
    assert!(
        has_tag(fig, "*", &[("alt", "")]) && !fig.contains("alt=\"Loss falls"),
        "the figure's image repeats its caption as alt, so it is read twice: {fig}"
    );
    let all: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        all.contains("Figure&nbsp;1"),
        "@fig-loss resolves to Figure 1: {all}"
    );
}

/// Images #13 leads: a labelled figure with no caption showed a dangling "Figure 1: ", and
/// an inline image's alt text glued the words either side of a line break ("a smallfit"),
/// since the alt collector dropped soft breaks instead of reading them as spaces.
#[test]
fn a_captionless_figure_has_no_dangling_colon_and_alt_keeps_its_line_breaks() {
    let fig = render_document("![](plot.png){#fig-nocap}\n");
    let h = &fig.blocks[0].html;
    assert!(
        h.contains(
            "<figcaption><span class=\"tali-caption-label\">Figure&nbsp;1</span></figcaption>"
        ),
        "a captionless figure's label must stand alone: {h}"
    );
    let inline = render_document("A bare image: ![a small\nfit](f.png) in a sentence.\n");
    let h = &inline.blocks[0].html;
    assert!(
        has_tag(h, "*", &[("alt", "a small fit")]),
        "a line break in alt text must read as a space: {h}"
    );
}

/// An image's markdown title (`![alt](src "title")`) reached the `<img>` of an inline image
/// but was dropped from a figure's, since the figure parts never carried it (audit,
/// escaping "Adjacent").
#[test]
fn a_figure_keeps_its_images_title() {
    let doc = render_document("![A loss curve.](loss.png \"Hover text\"){#fig-t}\n");
    let h = &doc.blocks[0].html;
    assert!(has_tag(h, "*", &[("title", "Hover text")]), "{h}");
}

/// `width=`, `height=` and `dark=` on a figure were cut on 2026-12-04 at zero use: none is
/// read, so the image keeps its intrinsic size and there is one `<img>`.
#[test]
fn a_figure_reads_no_width_height_or_dark() {
    let doc = render_document(
        "![A model fit.](fit.png){#fig-fit dark=\"fit-dark.png\" width=60% height=\"40%\"}\n",
    );
    let h = &doc.blocks[0].html;
    assert_eq!(count_tags(h, "img", &[]), 1, "{h}");
    assert!(!h.contains("fit-dark.png") && !h.contains("style="), "{h}");
}

#[test]
fn inline_image_in_a_sentence_stays_inline() {
    let doc = render_document("See ![logo](l.png) for the mark.\n");
    let h = &doc.blocks[0].html;
    assert!(leading_tag_is(h, "p", &[]), "got: {h}");
    assert!(has_tag(h, "img", &[("src", "l.png")]), "got: {h}");
    assert!(
        !h.contains("<figure"),
        "a non-standalone image must not become a figure: {h}"
    );
}

#[test]
fn a_duplicate_cross_reference_label_warning_is_located() {
    // A repeated `{#fig-x}` is a duplicate cross-reference label.
    // The warning must carry the DUPLICATE's source line for click-to-source — like the
    // "duplicate heading id" warning right beside it already does — not the unlocated
    // string that half-reproduces the Quarto flaw D53 critiques (§2 #1).
    let doc = render_document(
        "![First](a.png){#fig-dup}\n\n![Second](b.png){#fig-dup}\n\nSee @fig-dup.\n",
    );
    let w = doc
        .warnings
        .iter()
        .find(|w| {
            w.message.contains("duplicate cross-reference label") && w.message.contains("fig-dup")
        })
        .expect("a duplicate cross-reference label warning");
    // The duplicate (second) figure is on line 3.
    assert_eq!(
        w.line,
        Some(3),
        "located at the duplicate's line, got: {w:?}"
    );
    // "First definition wins" is the whole point, not just the warning: the registry keeps the
    // FIRST figure's number (1), and the bare `fig-dup` id stays on that first figure. A silent
    // last-wins regression stores the second number (2) while the id still points at the first —
    // the exact "link and number disagree, no diagnostic" flaw D53 critiques (§2 #1). Resolve the
    // reference so a regression here fails, instead of the warning firing over a wrong number.
    assert_eq!(
        doc.xref_numbers.get("fig-dup").map(String::as_str),
        Some("1"),
        "duplicate label must keep the first definition's number, got: {:?}",
        doc.xref_numbers
    );
    assert!(
        has_element(
            &doc.body_html(),
            "a",
            &[("href", "#fig-dup"), ("class", "tali-xref")],
            "Figure&nbsp;1</a>"
        ),
        "@fig-dup must resolve to the first Figure 1: {}",
        doc.body_html()
    );
}

/// The generated part of a caption is the tool's label; the rest is the author's sentence.
/// They must be separately addressable, or the choice is between a whole caption in mono
/// (which reads as terminal output — the correction spec §4 records from a render) and a
/// whole caption in serif; the number stays upright so it reads as the tool's, not emphasis.
#[test]
fn a_caption_number_is_upright_inside_an_italic_caption() {
    let page = render_html_page(
        "---\ntitle: T\n---\n\n![A river at dusk](img.png){#fig-r}\n",
        "fg",
    );
    assert!(
        has_element(
            &page,
            "span",
            &[("class", "tali-caption-label")],
            "Figure&nbsp;1</span>: A river at dusk"
        ),
        "the label is a span and the author's sentence is not inside it: {page}"
    );
    // The caption is prose: serif, italic, and NOT uppercased by the label beside it.
    assert!(
        BASE_CSS.contains(
            "figcaption, table caption { font: var(--tali-font-body); font-size: .92rem;"
        ),
        "a caption is prose in the serif at .92rem (spec §4)"
    );
    assert!(
        BASE_CSS.contains("font-style: italic; font-weight: 400; color: var(--tali-muted);"),
        "spec §4: captions are italic"
    );
    // The label must be upright against that italic, or the number reads as emphasis.
    assert!(
        BASE_CSS.contains(".tali-caption-label { font-style: normal; }"),
        "the generated number is the caption's own face, upright against the italic"
    );
}
