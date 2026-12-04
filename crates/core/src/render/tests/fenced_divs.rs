//! `:::` fenced divs: pairing, callouts and the leftover layout classes.

use super::*;

#[test]
fn callout_wraps_content_using_leading_heading_as_title() {
    let doc = render_document("::: {.callout-note}\n## My Note\n\nBody text.\n:::\n");
    assert_eq!(doc.blocks.len(), 1, "the callout is one container block");
    let h = &doc.blocks[0].html;
    assert!(
        has_tag(h, "*", &[("class", "callout callout-note")]),
        "got: {h}"
    );
    // The title text is used as the callout title (the kind icon precedes it).
    assert!(
        has_tag(h, "*", &[("class", "callout-title")]) && h.contains(">My Note</div>"),
        "got: {h}"
    );
    assert!(!doc.body_html().contains(":::"));
    // inner content keeps its own sourcepos so click-to-source still works.
    assert!(
        has_tag(h, "p", &[("data-block-id", "*")]),
        "inner block lost its id: {h}"
    );
    assert!(h.contains("Body text."));
}

#[test]
fn callout_takes_its_title_from_a_leading_heading_else_its_kind() {
    let titled = render_document("::: {.callout-note}\n## Pro tip\n\nDo this.\n:::\n");
    assert!(
        titled.blocks[0].html.contains(">Pro tip</div>"),
        "got: {}",
        titled.blocks[0].html
    );

    let bare = render_document("::: {.callout-note}\nBe careful.\n:::\n");
    assert!(
        bare.blocks[0].html.contains(">Note</div>"),
        "got: {}",
        bare.blocks[0].html
    );
}

/// `title=` and `collapse="false"` were cut on 2026-12-04 at zero use: neither is read. A
/// title is a leading heading, and only `collapse="true"` folds a callout.
#[test]
fn a_callout_reads_no_title_attribute_and_folds_only_on_collapse_true() {
    let h = &render_document("::: {.callout-note title=\"Pro tip\"}\nBody.\n:::\n").blocks[0].html;
    assert!(!h.contains("Pro tip") && h.contains(">Note</div>"), "{h}");
    let h = &render_document("::: {.callout-note collapse=\"false\"}\nBody.\n:::\n").blocks[0].html;
    assert!(!h.contains("<details"), "{h}");
    let h = &render_document("::: {.callout-note collapse=\"true\"}\nBody.\n:::\n").blocks[0].html;
    assert!(h.contains("<details><summary"), "{h}");
}

#[test]
fn a_leftover_columns_or_layout_ncol_div_builds_no_grid() {
    // `.columns`/`.column` were withdrawn on 2026-08-02: two mechanisms for one job, and
    // six weeks of daily writing adopted the other one. What matters is that the classes
    // stopped being READ — a leftover one is a custom class like any other now, styled by
    // whatever CSS the author brings. `{layout-ncol=N}` followed on 2026-12-04, at zero use.
    let doc = render_document(
        "::: {.columns}\n::: {.column}\nLeft\n:::\n\n::: {.column}\nRight\n:::\n:::\n",
    );
    let h: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        !h.contains("tali-layout"),
        "`.columns` no longer builds a grid: {h}"
    );

    let ncol = render_document("::: {layout-ncol=2}\nLeft\n\nRight\n:::\n");
    let nh: String = ncol.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        !nh.contains("tali-layout") && !nh.contains("grid-template-columns"),
        "`{{layout-ncol=2}}` no longer builds a grid: {nh}"
    );
}

/// A `:::` marker ends whatever block is open above it. The render used to blank a marker
/// line before the parse, and a blank line ends no list: the list closing one column and
/// the list opening the next were ONE loose list, so both items rendered in the first
/// column, the second column vanished, and nothing was reported (found by WP8, audit
/// 2026-09-24). The same held for an indented code block, a list item's continuation and
/// a footnote's.
#[test]
fn a_block_open_above_a_div_marker_ends_at_it() {
    let doc = render_document(
        "::: {.column-page}\n::: {}\n- Alpha item\n:::\n::: {}\n- Beta item\n:::\n:::\n\n\
         ::: {.callout-note}\n    code one\n:::\n::: {.callout-note}\n    code two\n:::\n",
    );
    let h: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    let columns: Vec<&str> = h.split("<div class=\"tali-div\"").skip(1).collect();
    assert_eq!(columns.len(), 2, "two columns: {h}");
    assert!(
        has_element(columns[0], "li", &[], "Alpha item</li>") && !columns[0].contains("Beta"),
        "the first column holds its own tight list only: {h}"
    );
    assert!(
        has_element(columns[1], "li", &[], "Beta item</li>"),
        "the second column holds the second list: {h}"
    );
    let callouts: Vec<&str> = h.split("class=\"callout callout-").skip(1).collect();
    assert_eq!(callouts.len(), 2, "two callouts: {h}");
    assert!(
        callouts[0].contains("code one") && !callouts[0].contains("code two"),
        "each callout holds its own code block: {h}"
    );
    assert!(callouts[1].contains("code two"), "{h}");
    assert!(!h.contains("<hr"), "a marker renders nothing itself: {h}");
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    // Raw HTML right above a marker ends only at a blank line, which that marker still is:
    // the callout closes, and the paragraph after it is not taken into the HTML block.
    let raw = render_document("::: {.callout-note}\n<div>raw</div>\n:::\nAfter.\n");
    let h = raw.body_html();
    let close = h.find("raw</div>").expect(&h);
    let after = find_tag(&h, "p", &[])
        .map(|p| (p.at, h[p.at..].contains("After.")))
        .expect(&h);
    assert!(close < after.0 && after.1, "{h}");
    assert!(raw.warnings.is_empty(), "{:?}", raw.warnings);
}

#[test]
fn a_block_after_an_empty_div_stays_inside_its_own_container() {
    // Regression (group_divs): the "skip degenerate/empty spans" step ran AFTER the "open
    // containers" step, so a block following an empty div had its own container span skipped
    // over and escaped the div. Here the callout after an empty `.foo` must still wrap its body.
    let doc = render_document("::: {.foo}\n:::\n\n::: {.callout-note}\nInside.\n:::\n");
    let h: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        h.contains("callout callout-note"),
        "the div after an empty div is still built as a callout: {h}"
    );
    // The body must be INSIDE the callout container, not escaped as a sibling.
    let body_at = h.find("Inside.").expect("body present");
    let callout_at = h
        .find("callout-body")
        .expect("callout body wrapper present");
    assert!(
        callout_at < body_at,
        "the body stays inside the callout container: {h}"
    );
}

#[test]
fn a_block_after_an_empty_div_nested_in_a_container_keeps_its_own_wrapper() {
    // The same defect as the test above, one level deeper, and the reason the earlier fix
    // (skip degenerate spans, THEN open containers) was not enough. Spans are sorted by
    // OPEN, so with `.outer` wrapping both, the order is [outer, foo, callout]: the skip
    // pass stops at `outer` (still open), then the open pass opens `outer`, reaches the
    // stale empty `foo` — whose close is already behind the block — and HALTS. `callout`
    // is never opened.
    //
    // Nothing reports it: the callout has content, so the empty-div check skips it, and
    // `.foo` is a custom class, so its own check is silent. The published page loses the
    // callout's wrapper, its title bar and its class.
    let doc =
        render_document("::: {.outer}\n::: {.foo}\n:::\n::: {.callout-note}\nInside.\n:::\n:::\n");
    let h: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        has_tag(&h, "*", &[("class", "outer")]),
        "outer still wraps: {h}"
    );
    assert!(
        h.contains("callout callout-note"),
        "the callout after a nested empty div keeps its wrapper: {h}"
    );
    let body_at = h.find("Inside.").expect("body present");
    let callout_at = h.find("callout-body").expect("callout body wrapper");
    assert!(callout_at < body_at, "body stays inside the callout: {h}");
}

#[test]
fn unterminated_div_renders_content_without_a_container() {
    // A `:::` open with no matching close forms no span: the fence line is
    // blanked and the content renders as ordinary blocks (no crash, no
    // stray `:::`, no wrapper div).
    let doc = render_document("::: {.callout-note}\n\nOrphan body.\n");
    let body = doc.body_html();
    assert!(body.contains("Orphan body."), "got: {body}");
    assert!(
        !body.contains(":::"),
        "fence marker must be stripped: {body}"
    );
    assert!(
        !body.contains("callout"),
        "no container without a close: {body}"
    );
}

#[test]
fn stray_closing_fence_is_ignored() {
    // A `:::` close with nothing open is dropped, not turned into an empty div.
    let doc = render_document("A paragraph.\n\n:::\n");
    let body = doc.body_html();
    assert!(body.contains("A paragraph."), "got: {body}");
    assert!(!body.contains(":::"), "got: {body}");
    assert!(!body.contains("tali-div"), "got: {body}");
    // ...and said, at the line, as an unclosed open is: an extra `:::` usually means one
    // above closed the wrong div (lead `divs.rs:211`, audit 2026-09-24: it was silent).
    let lines: Vec<Option<u32>> = doc.warnings.iter().map(|w| w.line).collect();
    assert_eq!(lines, [Some(3)], "{:?}", doc.warnings);
    assert!(
        doc.warnings[0].message.contains("closes no open div"),
        "{:?}",
        doc.warnings
    );
}

#[test]
fn empty_div_emits_no_block() {
    // An open immediately followed by a close contains no blocks, so a feature div
    // produces no container at all (and `validate_empty_feature_div` says so).
    let doc = render_document("::: {.callout-note}\n:::\n");
    assert!(doc.blocks.is_empty(), "got {} blocks", doc.blocks.len());
}

#[test]
fn an_empty_div_with_an_id_still_emits_its_element() {
    // `::: {#recent}` then `:::` is how an author marks where a `listing:` with `id: recent`
    // goes (the guide's blog recipe does exactly this). It used to emit nothing, so the
    // listing found no target and appended its cards to the end of the page, silently.
    // The element keeps its place between its neighbours, top level or nested.
    let doc = render_document("Before.\n\n::: {#recent}\n:::\n\nAfter.\n");
    let h: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    let before = h.find("Before.").expect("before");
    let div = find_tag(&h, "*", &[("id", "recent")])
        .map(|t| t.at)
        .unwrap_or_else(|| panic!("no #recent element: {h}"));
    let after = h.find("After.").expect("after");
    assert!(
        before < div && div < after,
        "#recent sits where it was written: {h}"
    );
    assert!(
        doc.warnings.is_empty(),
        "and it is silent: {:?}",
        doc.warnings
    );

    let nested = render_document("::: {.outer}\nText.\n\n::: {#slot}\n:::\n:::\n\nAfter.\n");
    let outer = nested
        .blocks
        .iter()
        .find(|b| leading_tag_is(&b.html, "div", &[("class", "outer")]))
        .unwrap_or_else(|| panic!("no .outer block: {:?}", nested.blocks));
    assert!(
        has_tag(&outer.html, "*", &[("id", "slot")]),
        "#slot stays inside .outer: {}",
        outer.html
    );
}

#[test]
fn nested_divs_group_inside_out() {
    let doc = render_document("::: {.outer}\n\n::: {.inner}\n\nDeep text.\n\n:::\n\n:::\n");
    assert_eq!(doc.blocks.len(), 1, "one outer container");
    let h = &doc.blocks[0].html;
    let outer = h.find("outer").expect("outer class");
    let inner = h.find("inner").expect("inner class");
    let text = h.find("Deep text.").expect("inner text");
    assert!(
        outer < inner && inner < text,
        "outer wraps inner wraps text: {h}"
    );
}

/// `.column-margin` was cut on 2026-12-04 at zero use: a footnote is the margin note. A
/// leftover one is a custom-class div like any other, with no diagnostic (it is not within
/// edit distance 2 of `column-page`) and no stylesheet rule.
#[test]
fn a_column_margin_div_is_a_plain_custom_class_div() {
    let doc = render_document("::: {.column-margin}\nA note.\n:::\n");
    assert!(
        has_tag(&doc.blocks[0].html, "*", &[("class", "column-margin")]),
        "{}",
        doc.blocks[0].html
    );
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    assert!(
        !BASE_CSS.contains(".column-margin"),
        "no margin-note rule ships"
    );
}

/// The render half of the rule above: only the GENERATED label carries the marker class.
#[test]
fn only_a_generated_callout_kind_label_is_marked_as_the_machine_speaking() {
    let bare = render_document("::: {.callout-note}\nBody.\n:::\n");
    assert!(
        has_tag(
            &bare.blocks[0].html,
            "*",
            &[("class", "callout-title callout-kind")]
        ),
        "a bare `::: {{.callout-note}}` says NOTE in the tool's own voice: {}",
        bare.blocks[0].html
    );
    for (what, src) in [
        (
            "a leading heading",
            "::: {.callout-note}\n## Why two accent variables\n\nBody.\n:::\n",
        ),
        (
            "an authored title on a collapsible callout",
            "::: {.callout-note collapse=\"true\"}\n## Why two accent variables\n\nBody.\n:::\n",
        ),
    ] {
        let h = &render_document(src).blocks[0].html;
        assert!(
            h.contains("Why two accent variables"),
            "{what}: the author's own capitalization survives to the HTML: {h}"
        );
        assert!(
            !h.contains("callout-kind"),
            "{what}: an authored title is not the generated kind label: {h}"
        );
    }
}

/// A callout is a 2px left rule and a kind word. The box, the radius, the tinted title bar
/// and the icon are gone (spec §5 + §3's radius row + §1's no-colour-in-chrome rule) — and
/// with the tint and the rule-width gone, `appearance=` and `icon=` vary nothing, so they are
/// retired in the same commit as the anatomy they described rather than deferred.
#[test]
fn a_callout_is_a_left_rule_and_a_kind_word() {
    for (needle, why) in [
        // The tinted title BAR, specifically. Not every `color-mix` of a callout token:
        // `.tali-stderr`, `.tali-error` and `.tali-js-error` derive their surfaces from the
        // same family and keep them, because spec §5 exempts the two diagnostic surfaces by
        // name — an error is exactly the kind of DATA the one-colour rule carves room for.
        (
            ".callout-title { background",
            "a callout title carries no tint; the left rule and the kind word carry the kind",
        ),
        (
            "> summary.callout-title { background",
            "same, for the collapsible form",
        ),
        (
            "callout-simple",
            "`appearance=simple` varied only the tint, which is gone",
        ),
        (
            "callout-minimal",
            "`appearance=minimal` varied only the rule width, now 2px",
        ),
        ("callout-icon", "the bundled Octicons went with the box"),
    ] {
        assert!(
            !BASE_CSS.contains(needle),
            "base.css still has `{needle}`: {why}"
        );
    }
    assert!(
        BASE_CSS.contains("border-left: 2px solid var(--tali-border-strong)"),
        "the callout's own edge is the 2px rule the kind then colours"
    );
    // The knobs stop being READ, not merely undocumented — the half that actually changes
    // what the page does, and the only half left now that the registers are gone.
    let html = render_html_page(
        "---\ntitle: T\n---\n\n::: {.callout-note appearance=\"simple\" icon=\"false\"}\nBody.\n:::\n",
        "ca",
    );
    assert!(
        !html.contains("callout-simple"),
        "`appearance=` must no longer be read: {html}"
    );
    assert!(
        !html.contains("callout-icon"),
        "`icon=` and the icons it suppressed must both be gone: {html}"
    );
}

/// Audit 2026-09-24, scanners #8: a `:::` div opened inside a list item or block quote is
/// text there, and says so once, at the opening marker. It used to lose its wrapper with
/// an "empty `.callout-note` block" diagnostic (the wrong cause, failing the gate) in a
/// list item, and ship as literal text with no diagnostic at all in a block quote.
#[test]
fn a_div_inside_a_list_item_or_quote_is_text_with_one_located_warning() {
    let src = "- First step.\n\n  ::: {.callout-note}\n  Careful here.\n  :::\n\n\
> ::: {.callout-note}\n> In a quote.\n> :::\n";
    let doc = render_document(src);
    let html = doc.body_html();
    assert_eq!(html.matches("::: {.callout-note}").count(), 2, "{html}");
    assert!(!html.contains("class=\"callout"), "no wrapper: {html}");
    let lines: Vec<(Option<u32>, &str)> = doc
        .warnings
        .iter()
        .map(|w| (w.line, w.message.as_str()))
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0].0, Some(3), "{lines:?}");
    assert_eq!(lines[1].0, Some(7), "{lines:?}");
    assert!(
        lines.iter().all(|(_, m)| m.contains("not a fenced div")),
        "{lines:?}"
    );

    // The closing marker of such a div, as the last line of its list item, is inside the
    // item too: it must not close the div the list sits in.
    let doc = render_document(
        "::: {.callout-note}\n- step\n\n  ::: {.callout-note}\n  Careful.\n  :::\n\n\
Still in the note.\n:::\n",
    );
    let html = doc.body_html();
    let note = html.find("callout-note").expect(&html);
    let still = html.find("Still in the note.").expect(&html);
    let end = html.rfind("</div></div>").expect(&html);
    assert!(note < still && still < end, "{html}");
    assert_eq!(doc.warnings.len(), 1, "{:?}", doc.warnings);
}

/// The other side of the rule above: a marker directly under a list item (no blank line)
/// is at the top level, so it still closes the div. This is the shape of every callout
/// that ends in a list, and of a columns layout whose columns hold lists, where the markers
/// sit between two list items that would share one list if the markers were blank lines.
#[test]
fn a_marker_right_under_a_list_item_still_closes_the_div() {
    let columns = render_document(
        ":::: {.columns}\n::: {.column}\n- a\n:::\n::: {.column}\n- b\n:::\n::::\n",
    );
    assert!(
        !columns.body_html().contains(":::"),
        "{}",
        columns.body_html()
    );
    assert!(columns.warnings.is_empty(), "{:?}", columns.warnings);
    let doc = render_document("::: {.callout-note}\n- a\n- b\n:::\n\nAfter.\n");
    let html = doc.body_html();
    let callout = find_tag(&html, "*", &[("class", "callout callout-note")])
        .map(|t| t.at)
        .expect(&html);
    let after = html.find("After.").expect(&html);
    assert!(callout < after, "{html}");
    assert!(
        !html[callout..after].contains("After."),
        "the callout closed before `After.`: {html}"
    );
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
}

/// A fenced div opens with an attribute block, `::: {.callout-note}`. The bare
/// `::: callout-note` form is Pandoc's and was never Taliesin's: the guide never showed it
/// and nothing in the corpus or the docs wrote it, so its line is text and its `:::` closes
/// nothing (which the close check reports).
#[test]
fn a_bare_class_after_the_colons_opens_no_div() {
    let doc = render_document("::: callout-note\nBody.\n:::\n");
    let html = doc.body_html();
    assert!(
        !has_class(&html, |c| c == "callout" || c == "callout-note"),
        "a bare class opened a div: {html}"
    );
    assert!(
        html.contains("::: callout-note"),
        "the line is text: {html}"
    );
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.message.contains("closes no open div")),
        "the close is reported: {:?}",
        doc.warnings
    );
}
