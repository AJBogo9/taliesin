//! Footnotes, rendered as margin sidenotes at their reference.

use super::*;

#[test]
fn footnotes_emit_ref_and_a_margin_sidenote_at_the_reference() {
    let page = render_html_page(
        "---\ntitle: T\n---\n\nA claim.[^1] More text.\n\n[^1]: The supporting note.\n",
        "fb",
    );
    // The reference is a superscript link to the definition.
    assert!(
        has_tag(&page, "*", &[("class", "tali-fnref")]),
        "footnote ref: {page}"
    );
    assert!(
        has_tag(&page, "*", &[("href", "#fn-1")]),
        "ref links to def"
    );
    // The ref link is a `doc-noteref` (PA-M8), not a bare number, for AT.
    assert!(
        has_tag(&page, "*", &[("role", "doc-noteref"), ("href", "#fn-1")]),
        "footnote ref carries doc-noteref role: {page}"
    );
    // Owner ruling 2026-08-01: margin placement is the DEFAULT on a wide screen, not a
    // `footnotes:` knob. The note's content therefore sits inline *immediately after its
    // own reference*, which is the only place CSS can float it into the margin from —
    // there is no selector that relocates an end-of-document `<li>` next to an arbitrary
    // earlier reference, so the move has to happen at render time.
    assert!(
        page.contains("</sup><span class=\"tali-sidenote\" id=\"fn-1\""),
        "the note must follow its own reference immediately: {page}"
    );
    assert!(
        has_tag(&page, "*", &[("role", "doc-footnote")]),
        "the note is a doc-footnote for AT: {page}"
    );
    assert!(page.contains("The supporting note"), "footnote body");
    // The number the reader sees in the margin, so a note is identifiable when several
    // stack up beside one paragraph.
    assert!(
        has_element(&page, "span", &[("class", "tali-sidenote-num")], "1</span>"),
        "the sidenote shows its number: {page}"
    );
    // One copy, in one place. A gathered endnote list in addition to the margin note
    // would put every note's text in the DOM twice, which Ctrl-F would report twice.
    //
    // These two run against the BODY, not the page: every page inlines the whole CSS/JS
    // payload, so a `.footnotes` or `.tali-fn-back` rule left behind in `base.css` is
    // shipped bytes and would satisfy a whole-page `contains()` — the inlined-asset
    // needle trap, which bites a NEGATIVE assertion just as hard as a positive one.
    let body =
        render_document("A claim.[^1] More text.\n\n[^1]: The supporting note.\n").body_html();
    assert!(
        !body.contains("class=\"footnotes\""),
        "no gathered endnote section survives the margin placement: {body}"
    );
    assert!(
        !body.contains("tali-fn-back"),
        "a note beside its reference needs no backlink: {body}"
    );
}

#[test]
fn a_repeat_reference_to_one_note_renders_the_note_once() {
    // comrak numbers repeat references `fnref-a-1`, `fnref-a-2`, … while the visible
    // index stays the note's own. Only the FIRST reference carries the content, or the
    // margin would show the same note twice and the `id="fn-a"` would be duplicated in
    // the DOM (silently breaking the `href="#fn-a"` anchor the other references use).
    let page = render_html_page(
        "---\ntitle: T\n---\n\nOne[^a] and again[^a].\n\n[^a]: Note A.\n",
        "fb",
    );
    assert_eq!(
        count_tags(&page, "*", &[("class", "tali-sidenote")]),
        1,
        "exactly one sidenote for two references: {page}"
    );
    assert!(
        has_tag(&page, "*", &[("id", "fnref-a-2")]),
        "second ref still emits"
    );
}

#[test]
fn a_sidenote_is_the_locatable_unit_for_click_to_source() {
    // Same contract the gathered `<li>` used to carry, moved to the element that now
    // holds the note. client.js `locatable()` matches
    // `closest("[data-tali-src], [data-block-id]")`, so without `data-block-id` a
    // Ctrl-click on a note walks up to the enclosing paragraph and lands on the
    // paragraph's line — silently the wrong line, not a no-op. The sourcepos is the
    // DEFINITION's line (where the author wrote `[^a]: …`), not the reference's.
    let doc = render_document("Claim.[^a]\n\nFiller.\n\n[^a]: Note A.\n");
    let html = doc.body_html();
    assert!(
        has_tag(
            &html,
            "span",
            &[
                ("class", "tali-sidenote"),
                ("id", "fn-a"),
                ("role", "doc-footnote"),
                ("data-block-id", "fn-a"),
                ("data-sourcepos", "5:1-5:13")
            ]
        ),
        "sidenote must carry its definition's block-id + sourcepos: {html}"
    );
}

#[test]
fn editing_a_footnote_definition_changes_its_referencing_block_id() {
    // The load-bearing one, and the reason this is not a pure-CSS change. A block id is
    // hashed from the block's SOURCE LINES (`make_id`), and the note now renders inside
    // the referencing block rather than as a block of its own. So unless the definition's
    // source feeds that hash, editing a note leaves every block id identical, the diff
    // emits no op, and the preview silently keeps showing the old note.
    let before = render_document("Claim.[^a]\n\n[^a]: Note A.\n");
    let after = render_document("Claim.[^a]\n\n[^a]: Note A, revised.\n");
    let id_before = &before.blocks[0].id;
    let id_after = &after.blocks[0].id;
    assert_ne!(
        id_before, id_after,
        "editing the note must re-key the block that displays it, or the live \
         preview never updates"
    );
    // And an edit to an UNRELATED note must not churn this block's id (which would
    // replace, and so reset the live state of, a paragraph nothing changed in).
    let unrelated = render_document("Claim.[^a]\n\nOther.[^b]\n\n[^a]: Note A.\n\n[^b]: B2.\n");
    let unrelated2 = render_document("Claim.[^a]\n\nOther.[^b]\n\n[^a]: Note A.\n\n[^b]: B3.\n");
    assert_eq!(
        unrelated.blocks[0].id, unrelated2.blocks[0].id,
        "an edit to note b must not re-key the block that only references note a"
    );
}

#[test]
fn each_sidenote_resolves_to_its_own_definition_line() {
    // Definitions sit on lines 7 and 11, scattered between prose rather than bunched at
    // the end, so this is the case a single first-note-wins sourcepos could not serve.
    // Each note must land on the line the author wrote IT on.
    let src = "---\ntitle: T\n---\n\nFirst claim.[^a]\n\n[^a]: Note A.\n\nSecond claim.[^b]\n\n[^b]: Note B.\n";
    let html = render_document(src).body_html();
    assert!(
        has_tag(
            &html,
            "*",
            &[
                ("id", "fn-a"),
                ("role", "doc-footnote"),
                ("data-block-id", "fn-a"),
                ("data-sourcepos", "7:1-7:13")
            ]
        ),
        "note A must carry its own block-id + sourcepos: {html}"
    );
    assert!(
        has_tag(
            &html,
            "*",
            &[
                ("id", "fn-b"),
                ("role", "doc-footnote"),
                ("data-block-id", "fn-b"),
                ("data-sourcepos", "11:1-11:13")
            ]
        ),
        "note B must carry its own block-id + sourcepos: {html}"
    );
}

#[test]
fn a_sidenote_lives_inside_the_block_that_references_it() {
    // The consequence that makes the whole design work, and the one a refactor is most
    // likely to break: the note is not a block of its own any more. It must sit INSIDE
    // the referencing block's html — a sibling block placed after the paragraph would
    // float into the margin beside whatever follows, one paragraph off from the
    // reference it belongs to.
    let doc = render_document("Claim.[^a]\n\nA second paragraph.\n\n[^a]: Note A.\n");
    assert!(
        doc.blocks[0].html.contains("Note A."),
        "the note belongs to the referencing block: {}",
        doc.blocks[0].html
    );
    assert!(
        !doc.blocks.iter().any(|b| b.id == "tali-footnotes"),
        "no gathered footnotes block survives"
    );
    // Monotonic source order still holds with no gathered trailing block in the way.
    assert_eq!(doc.blocks.len(), 2, "one paragraph each, no note block");
}

#[test]
fn a_footnote_definition_with_block_content_is_flattened_and_warns() {
    // The note now renders as phrasing content inside its referencing block, so a
    // definition carrying a list / code block / quote cannot keep its structure: an
    // `<ul>` inside a `<span>` inside a `<p>` makes the HTML parser close the `<p>`
    // early, which would split the block into two root elements and break the
    // one-root-element invariant every block carries. Flatten to the paragraphs' inline
    // content and SAY SO, rather than emitting a DOM the block model cannot address.
    let doc = render_document("Claim.[^a]\n\n[^a]: Lead in.\n\n    - a list item\n");
    let html = doc.body_html();
    assert!(
        !html.contains("<ul>") && !html.contains("<li>"),
        "block content inside a sidenote must not survive as block markup: {html}"
    );
    assert!(
        doc.warnings.iter().any(|w| w.message.contains("footnote")),
        "a flattened note must warn: {:?}",
        doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );
}

/// A collapsed sidenote can get back to where the reader was. Below the margin breakpoint the
/// note is revealed IN PLACE by its own reference, which leaves the reader wherever the jump
/// landed them: the note was `display: none` behind `:target` with no route back to the
/// sentence they were reading — the one component whose reduced form was a defect rather than
/// a simplification (spec §6). The reference already carries `id="fnref-<name>-1"`, so this
/// needs no new markup on the other end, only a link.
#[test]
fn a_collapsed_sidenote_links_back_to_its_reference() {
    let page = render_html_page(
        "---\ntitle: T\n---\n\nText with a note.[^a]\n\n[^a]: The note.\n",
        "bl",
    );
    assert!(
        has_tag(&page, "*", &[("id", "fnref-a-1")]),
        "the reference must carry the id the back-link targets: {page}"
    );
    assert!(
        has_tag(
            &page,
            "a",
            &[("class", "tali-sidenote-back"), ("href", "#fnref-a-1")]
        ),
        "the note must carry a link back to its first reference: {page}"
    );
    // It appears exactly when the reader arrived by jumping — `:target` is true only after
    // following the reference — and is absent the rest of the time, in either form.
    assert!(
        BASE_CSS.contains(".tali-sidenote-back { display: none; }"),
        "an untargeted note must not carry a stray word of chrome"
    );
    assert!(
        BASE_CSS.contains(".tali-sidenote:target .tali-sidenote-back"),
        "the back-link must be revealed with the note it belongs to"
    );
    // …and never on paper, where every note is already in the flow and a link is a dead word.
    assert!(
        BASE_CSS.contains(".tali-sidenote-back { display: none !important; }"),
        "the back-link must not print"
    );
}
