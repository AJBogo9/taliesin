//! The demand-probe persona documents, `corpus/analyst/` and `corpus/descent/`.

use crate::support::{
    RenderPage, attr_value, corpus_dir, count_tags, find_tag, has_element, has_tag,
};
use taliesin_core::Site;
use taliesin_core::render::tags;

// Interaction pin for the "computational-report analyst" demand-probe persona
// (corpus/analyst/, a two-page latency readout). Locks the combination no other
// corpus document has: **two languages executing in one document**, with the
// numbered floats they produce interleaved against an authored Markdown table and
// against each other.
//
// These are the *render-time* halves (the numbering registry), which is exactly what the
// core crate can see: rendering never executes a
// cell, so no kernel is needed here and none is gated on. The executed halves (the
// dual-theme matplotlib pair, the anchor a labelled table cell keeps even when its
// output is not a table) live with the executor, in `crates/server/src/exec.rs`.
//
// See notes/2026-07-26-corpus-demand-probe-analyst.md for the findings this produced.

fn analyst() -> Site {
    Site::discover(&corpus_dir().join("analyst"))
}

fn readout() -> String {
    analyst().render_page("index.tmd").expect("readout renders")
}

/// One table counter spans the authored `: caption {#tbl-x}` path and the executed
/// `#| label: tbl-x` path, numbering them in document order. The two paths live in
/// different functions (`apply_table_captions`'s Markdown arm vs its cell arm) and no
/// other corpus doc puts both in one page, so nothing pinned that they share a counter.
#[test]
fn authored_and_executed_tables_share_one_counter_in_document_order() {
    let h = readout();
    for (anchor, number) in [
        ("tbl-slo", "1"),      // an authored Markdown table + `: caption {#tbl-slo}`
        ("tbl-coverage", "2"), // a {python} cell (`#| label: tbl-coverage`)
        ("tbl-coefs", "3"),    // an {r} cell (`#| label: tbl-coefs`)
    ] {
        let link = format!("href=\"#{anchor}\" class=\"tali-xref\">Table&nbsp;{number}<");
        assert!(
            h.contains(&link),
            "@{anchor} must resolve to Table {number} (document order across the \
             authored and executed paths); looked for {link}: {h}"
        );
    }
}

/// Figures from separate cells are numbered in document order across the whole page: the
/// weekly-p95 figure is Figure 1 and the split-halves figure that follows it is Figure 2.
/// A per-CELL counter would number both of them 1.
///
/// This pinned "across two LANGUAGES" until `{r}` was withdrawn on 2026-08-08 and the
/// readout's model cells were rewritten in Python. The counter is language-blind, so what
/// it really asserts is unchanged; only the sentence describing it was ever about R.
#[test]
fn figures_from_separate_cells_share_one_counter() {
    let h = readout();
    assert!(
        has_element(
            &h,
            "*",
            &[("href", "#fig-p95"), ("class", "tali-xref")],
            "Figure&nbsp;1<"
        ),
        "the first cell's figure is Figure 1: {h}"
    );
    assert!(
        has_element(
            &h,
            "*",
            &[("href", "#fig-effects"), ("class", "tali-xref")],
            "Figure&nbsp;2<"
        ),
        "the figure that follows it is Figure 2, not a second Figure 1: {h}"
    );
}

// A cross-reference written inside an executed cell's `#| fig-cap:` (the readout has one:
// `@tbl-slo` in the `fig-p95` caption) is NOT asserted here. This file renders without a
// kernel, so that caption does not exist in `readout()` at all — asserting on it would
// pass vacuously either way. The two halves are pinned where each can actually run:
// `exec::tests::executed_caption_emits_cross_reference_markers` (the server emits the
// marker) and `cite::tests::a_caption_marker_resolves_against_the_pages_own_numbers`
// (the page pass resolves it).

/// The authored table is the one float whose anchor + caption exist without execution,
/// so it pins the Markdown-caption path end to end (id on the `<table>`, `<caption>` as
/// its first child) rather than only its xref registration.
#[test]
fn the_authored_table_carries_its_id_and_folded_caption() {
    let h = readout();
    // The id leads the tag; the block-model attributes (`data-block-id`,
    // `data-sourcepos`) sit between it and the folded caption, so needle the two ends
    // rather than one literal run.
    assert!(
        has_tag(&h, "table", &[("id", "tbl-slo"), ("data-block-id", "*")]),
        "the `{{#tbl-slo}}` label lands on the <table> itself: {h}"
    );
    assert!(
        h.contains(
            "<caption><span class=\"tali-caption-label\">Table&nbsp;1</span>: The two \
             service objectives this readout is written against.</caption>"
        ),
        "the `: caption` paragraph folds into the table as a numbered <caption>: {h}"
    );
}

/// The Methods page shows the generating script in a **non-executed** ```` ```python ````
/// block, and that is load-bearing rather than stylistic: as an executable `{python}`
/// cell it would rewrite the project's own committed input on every build, which is
/// exactly what the page's prose says it must not do ("a report that regenerates its own
/// input on every build would quietly hide a change to the input"). The seed is pinned
/// with it, because the script and `data/latency.csv` only agree while it is unchanged.
#[test]
fn the_generating_script_is_shown_but_never_executed() {
    let methods = std::fs::read_to_string(corpus_dir().join("analyst/methods.tmd"))
        .expect("methods source readable");
    // Scoped to the section that carries the script, not to the whole page. The page also
    // holds the diagnostics cells, which DO execute and are meant to — asserting over the
    // file would have made this pass only while `methods.tmd` had no live cells at all,
    // which stopped being true when the R diagnostics were rewritten in Python.
    let section = methods
        .split_once("## How the file was generated")
        .expect("methods.tmd has the generating-script section")
        .1;
    let section = section
        .split_once("\n## ")
        .map_or(section, |(before, _)| before);
    assert!(
        section.contains("```python\n"),
        "the generating script is shown as a plain fenced block: {section}"
    );
    assert!(
        !section.contains("```{python}"),
        "the generating script must NOT become an executable cell — it would rewrite \
         data/latency.csv on every build, and both pages' numbers are quoted in prose"
    );
    assert!(
        methods.contains("default_rng(20260726)"),
        "the shown seed is what makes the script and the committed CSV agree"
    );
}

/// Both pages read one committed CSV, which is what makes the report reproducible and
/// runnable by a reader who clones the repo. If the data file goes missing every code
/// cell in the project fails at run time, and nothing else in the test net would say so
/// (rendering never executes).
#[test]
fn the_committed_dataset_both_languages_read_is_present_and_complete() {
    let csv = std::fs::read_to_string(corpus_dir().join("analyst/data/latency.csv"))
        .expect("the committed dataset both languages read must exist");
    let mut lines = csv.lines();
    assert_eq!(
        lines.next(),
        Some("week,region,channel,requests_k,p50_ms,p95_ms,errors"),
        "the column set is the data dictionary in methods.tmd; changing it silently \
         invalidates that page's table"
    );
    // 13 ISO weeks x 3 regions x 2 channels, no gaps.
    assert_eq!(
        lines.count(),
        78,
        "the readout's prose states 78 region-week-channel rows with no gaps"
    );
}

// Interaction pin for the "interactive-explainer" demand-probe persona
// (corpus/descent/, a single-page gradient-descent explorable explanation).
// Locks the feature *combinations* the single-feature corpus docs never exercise
// together on one page: `{{< input >}}` sliders driving a "once" `{js}` cell that
// also drags, a `.scrolly` whose sticky `{js}` graphic keys off the scene, a
// reactive Plot cell reading the same sliders, and two numbered figures with
// resolved cross-references, all with the block-id/sourcepos invariants intact.
// See notes/2026-07-22-corpus-demand-probe-interactive-explainer.md for the
// findings this produced. Behavior (drag, reactivity, scene changes) is verified
// in the browser, not here; this test pins the *static* structure those rely on.

fn page() -> String {
    Site::discover(&corpus_dir().join("descent"))
        .render_page("index.tmd")
        .expect("descent index renders")
}

#[test]
fn three_reactive_input_sliders_emit() {
    let h = page();
    for (name, max) in [("lr", "0.35"), ("beta", "0.9"), ("steps", "60")] {
        assert!(
            has_tag(&h, "*", &[("data-tali-input", name)]) && has_tag(&h, "*", &[("max", max)]),
            "reactive slider {name} (max {max}) emits as a range control: {h}"
        );
    }
}

#[test]
fn headline_is_a_once_cell_that_drags_and_subscribes() {
    let h = page();
    // The load-bearing combination: the headline cell is a "once" cell (it declares
    // no `//| input:`, so the DAG never tears it down), yet it stays live by
    // subscribing with tali.onInput AND owns a pointer-drag. If any of these three
    // regress, sliders and drag can no longer coexist without state loss.
    assert!(
        h.contains("tali.onInput([\"lr\", \"beta\", \"steps\"], redraw)"),
        "the headline cell subscribes to the sliders via onInput (redraw without teardown): {h}"
    );
    assert!(
        h.contains("setPointerCapture"),
        "the start point is draggable via pointer capture: {h}"
    );
    // Pin the once-ness structurally: the `<script>` that carries the onInput call
    // must declare no data-inputs, else the DAG would re-run (and rebuild) it on every
    // slider move, throwing away the dragged start point.
    let at = h
        .find("tali.onInput")
        .expect("the headline cell is present");
    let open_tag = tags(&h)
        .filter(|t| t.at < at && t.name.eq_ignore_ascii_case("script"))
        .last()
        .expect("onInput sits inside a <script>");
    assert!(
        attr_value(&open_tag, "data-inputs").is_none(),
        "the headline (onInput) cell is a once cell, so no data-inputs: {}",
        open_tag.text
    );
}

#[test]
fn plot_cell_is_a_reactive_sink_over_the_same_sliders() {
    let h = page();
    assert!(
        has_tag(&h, "*", &[("data-inputs", "lr,beta,steps")]),
        "the loss-vs-iteration cell re-runs on every slider (a reactive sink): {h}"
    );
    assert!(
        h.contains("Plot.plot("),
        "that cell draws with the vendored Observable Plot: {h}"
    );
}

#[test]
fn five_named_scenes_drive_one_graphic_from_a_select_control() {
    let h = page();
    assert!(
        has_tag(&h, "*", &[("data-inputs", "scene")]),
        "the graphic is a {{js}} cell keyed off the scene value: {h}"
    );
    // The reader picks the scene, so the control's option list IS the scene vocabulary:
    // a scene the cell branches on but the control cannot select is unreachable.
    for state in ["landscape", "gradient", "step", "iterate", "diverge"] {
        assert!(
            h.contains(&format!(">{state}</option>")),
            "the scene control offers '{state}': {h}"
        );
    }
}

#[test]
fn two_figures_number_and_their_crossrefs_resolve() {
    let h = page();
    assert!(
        has_tag(&h, "*", &[("id", "fig-landscape")]) && has_tag(&h, "*", &[("id", "fig-momentum")]),
        "both authored SVG figures are present: {h}"
    );
    // Numbering increments across the two figures, and the inline @fig- refs resolve
    // to a link carrying the same number (not a bare "Figure").
    assert!(
        h.contains("<figcaption><span class=\"tali-caption-label\">Figure&nbsp;1</span>:")
            && h.contains("<figcaption><span class=\"tali-caption-label\">Figure&nbsp;2</span>:"),
        "figures number 1 then 2: {h}"
    );
    assert!(
        has_element(
            &h,
            "*",
            &[("href", "#fig-landscape"), ("class", "tali-xref")],
            "Figure&nbsp;1</a>"
        ),
        "@fig-landscape resolves to Figure 1: {h}"
    );
    assert!(
        has_element(
            &h,
            "*",
            &[("href", "#fig-momentum"), ("class", "tali-xref")],
            "Figure&nbsp;2</a>"
        ),
        "@fig-momentum resolves to Figure 2: {h}"
    );
}

#[test]
fn math_and_callouts_render_alongside_the_interactives() {
    let h = page();
    assert!(
        h.contains("class=\"katex"),
        "display/inline math renders via KaTeX: {h}"
    );
    assert!(
        count_tags(&h, "*", &[("class", "callout callout-note")]) == 2,
        "the step-size and takeaways notes render: {h}"
    );
}

#[test]
fn interactive_blocks_keep_the_block_model_invariants() {
    let h = page();
    // An `{{< input >}}` control expands to raw HTML mid-render; it must still come out
    // of the block model carrying the block-id + sourcepos the incremental client and
    // click-to-source key off. (corpus.rs enforces this document-wide; this pins it on
    // the interactive blocks directly, which is where a shortcode-expanded block is
    // easiest to lose.)
    let open = find_tag(&h, "*", &[("data-tali-input", "scene")])
        .expect("the scene control renders")
        .at;
    let tag = tags(&h)
        .filter(|t| t.at < open && t.name.eq_ignore_ascii_case("div"))
        .last()
        .expect("the control sits inside a block div");
    assert!(
        attr_value(&tag, "data-block-id").is_some() && attr_value(&tag, "data-sourcepos").is_some(),
        "the control's block keeps data-block-id + data-sourcepos: {}",
        tag.text
    );
}
