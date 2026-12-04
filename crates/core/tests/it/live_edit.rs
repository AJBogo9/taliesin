//! The preview's edit loop: a re-render on every keystroke, diffed into block ops.

use std::panic::{AssertUnwindSafe, catch_unwind};
use taliesin_core::{BlockOp, diff_blocks, render_document};

// The incremental-update seam: a real edit to a document, rendered through the
// full pipeline, must diff into the minimal DOM ops the preview client applies.
// `diff.rs` unit-tests the diff over synthetic id lists; this proves the two
// load-bearing properties hold end-to-end on *rendered* output — content-hash
// ids stay stable for untouched blocks, and change only where the source did,
// so an edit re-renders one block and leaves live blocks' state intact.

#[test]
fn editing_one_paragraph_is_a_single_in_place_update() {
    let v1 = render_document("# Title\n\nAlpha.\n\nBeta.\n\nGamma.\n");
    let v2 = render_document("# Title\n\nAlpha.\n\nBeta EDITED.\n\nGamma.\n");
    let ops = diff_blocks(&v1.blocks, &v2.blocks);

    assert_eq!(ops.len(), 1, "one edit -> one op: {ops:?}");
    // The edited block updates in place, targeting its OLD (v1) id; the html is
    // the freshly rendered block.
    assert_eq!(
        ops[0],
        BlockOp::Update {
            target_id: v1.blocks[2].id.clone(),
            html: v2.blocks[2].html.clone(),
        }
    );

    // The surrounding blocks keep identical ids across the edit — this is what
    // preserves scroll position and the runtime state of live blocks.
    assert_eq!(v1.blocks[0].id, v2.blocks[0].id, "title id drifted");
    assert_eq!(v1.blocks[1].id, v2.blocks[1].id, "Alpha id drifted");
    assert_eq!(v1.blocks[3].id, v2.blocks[3].id, "Gamma id drifted");
    for keep in [&v1.blocks[0].id, &v1.blocks[1].id, &v1.blocks[3].id] {
        assert!(
            !format!("{ops:?}").contains(keep.as_str()),
            "untouched block {keep} leaked into ops: {ops:?}"
        );
    }
}

#[test]
fn editing_a_sections_last_block_leaves_its_headings_alone() {
    // A heading's html must not depend on any other block. It used to carry the id of the
    // last block of its section, so editing that block re-emitted the heading and every
    // heading enclosing it: the preview flashed sections nobody touched and the heading
    // lost focus and its cursor-sync highlight.
    let v1 = render_document("## Intro\n\nAlpha.\n\n### Sub\n\nBeta.\n\n## Next\n\nGamma.\n");
    let v2 =
        render_document("## Intro\n\nAlpha.\n\n### Sub\n\nBeta EDITED.\n\n## Next\n\nGamma.\n");
    let ops = diff_blocks(&v1.blocks, &v2.blocks);
    assert_eq!(
        ops,
        vec![BlockOp::Update {
            target_id: v1.blocks[3].id.clone(),
            html: v2.blocks[3].html.clone(),
        }],
        "one edited paragraph is one op, whatever section it closes"
    );
}

#[test]
fn appending_a_paragraph_is_a_single_insert_after_the_last_block() {
    let v1 = render_document("Alpha.\n\nBeta.\n");
    let v2 = render_document("Alpha.\n\nBeta.\n\nGamma.\n");
    let ops = diff_blocks(&v1.blocks, &v2.blocks);
    assert_eq!(
        ops,
        vec![BlockOp::Insert {
            after_id: Some(v1.blocks[1].id.clone()),
            html: v2.blocks[2].html.clone(),
        }]
    );
}

#[test]
fn deleting_the_last_paragraph_is_a_single_remove() {
    // Removing the *trailing* block shifts no line numbers below it, so it's a
    // lone Remove (the unshifted clean case).
    let v1 = render_document("Alpha.\n\nBeta.\n\nGamma.\n");
    let v2 = render_document("Alpha.\n\nBeta.\n");
    let ops = diff_blocks(&v1.blocks, &v2.blocks);
    assert_eq!(
        ops,
        vec![BlockOp::Remove {
            target_id: v1.blocks[2].id.clone(),
        }]
    );
}

#[test]
fn structural_edit_preserves_live_blocks_below_via_metadata_only_op() {
    // A middle delete shifts the *line numbers* of every block below it. Block ids
    // are content hashes (sourcepos-independent), so those blocks stay anchors and
    // are NOT recreated. Their *only* change is data-sourcepos, so the diff emits a
    // lightweight SetMeta (patch the attribute) instead of a full Update: the
    // element, and its live DOM state (video playback, `{js}` widgets, open
    // <details>), is left untouched while click-to-source stays exact.
    let v1 = render_document("Alpha.\n\nBeta.\n\nGamma.\n");
    let v2 = render_document("Alpha.\n\nGamma.\n");
    let ops = diff_blocks(&v1.blocks, &v2.blocks);
    assert_eq!(
        ops,
        vec![
            BlockOp::Remove {
                target_id: v1.blocks[1].id.clone(), // Beta
            },
            BlockOp::SetMeta {
                target_id: v1.blocks[2].id.clone(), // Gamma, line-shifted
                sourcepos: v2.blocks[1].sourcepos.clone(),
                source_file: v2.blocks[1].source_file.clone(),
                inner: Vec::new(),
            },
        ]
    );
    // Gamma's id is identical before and after: it's patched in place, never
    // recreated.
    assert_eq!(
        v1.blocks[2].id, v2.blocks[1].id,
        "Gamma's id must be stable"
    );
}

#[test]
fn re_rendering_unchanged_source_produces_no_ops() {
    let src = "# Doc\n\nStable body.\n\n## Section\n\nMore.\n";
    let ops = diff_blocks(&render_document(src).blocks, &render_document(src).blocks);
    assert!(ops.is_empty(), "a no-op edit must produce no ops: {ops:?}");
}

/// Raw HTML is where "every block is one element" stops being true: a comment or a lone
/// closing tag emits no element, and a wrapper's unclosed opening line swallows the blocks
/// after it once the page is parsed. A burst that aims at, anchors on or brings in such a
/// block cannot be applied one block at a time (the insert landed above the title, the
/// update deleted the wrapped table), so it must re-mount; one that only touches ordinary
/// blocks, including blocks the wrapper holds, must not.
#[test]
fn a_burst_touching_raw_html_that_is_not_one_element_re_mounts() {
    use taliesin_core::needs_remount;
    let remounts = |a: &str, b: &str| {
        let (v1, v2) = (render_document(a), render_document(b));
        needs_remount(&v1.blocks, &v2.blocks, &diff_blocks(&v1.blocks, &v2.blocks))
    };
    let comment = "First.\n\n<!-- TODO -->\n\nLast.\n";
    let details = "First.\n\n<details><summary>More</summary>\n\nHidden.\n\n</details>\n\nLast.\n";
    let wrapper =
        "First.\n\n<div class=\"w\">\n\n| k | n |\n|---|---|\n| a | 1 |\n\n</div>\n\nLast.\n";

    for (label, before, after) in [
        (
            "a paragraph typed under a comment",
            comment,
            comment.replace("-->\n", "-->\n\nNew.\n"),
        ),
        (
            "a paragraph typed after a closing tag",
            details,
            details.replace("</details>\n", "</details>\n\nNew.\n"),
        ),
        (
            "the unclosed opening line edited",
            details,
            details.replace("More</summary>", "More please</summary>"),
        ),
        (
            "the wrapper's opening line edited",
            wrapper,
            wrapper.replace("class=\"w\"", "class=\"w wide\""),
        ),
        (
            "a closing tag deleted",
            details,
            details.replace("</details>\n\n", ""),
        ),
        (
            "a paragraph turned into a comment",
            "First.\n\nMiddle.\n\nLast.\n",
            "First.\n\n<!-- Middle. -->\n\nLast.\n".to_string(),
        ),
    ] {
        assert!(remounts(before, &after), "{label} must re-mount");
    }

    for (label, before, after) in [
        (
            "a paragraph edited near a comment",
            comment,
            comment.replace("Last.", "Last, edited."),
        ),
        (
            "a block inside the wrapper edited",
            details,
            details.replace("Hidden.", "Hidden, edited."),
        ),
        (
            "a table row inside the wrapper edited",
            wrapper,
            wrapper.replace("| a | 1 |", "| a | 2 |"),
        ),
        (
            "lines shifted above a wrapper",
            details,
            details.replace("First.\n", "First.\n\nAdded above.\n"),
        ),
    ] {
        assert!(!remounts(before, &after), "{label} must stay block ops");
    }
}

/// A line-shifting edit above a `:::` container must patch its positions in place, inner
/// blocks included, rather than re-render it: a re-render reset every slider in a
/// container and closed every `<details>` in a callout on each keystroke above
/// them, while the same widgets at the top level kept their state.
#[test]
fn a_line_shift_above_a_container_patches_its_positions_in_place() {
    let body = "::: {.callout-note}\nInside.\n\n<details><summary>S</summary>Open.</details>\n\n- a\n- b\n:::\n\nAfter.\n";
    let v1 = render_document(&format!("Top.\n\n{body}"));
    let v2 = render_document(&format!("Top.\n\nAdded above.\n\n{body}"));
    let ops = diff_blocks(&v1.blocks, &v2.blocks);
    let callout = &v2.blocks[2];
    assert!(callout.html.contains("callout"), "{}", callout.html);
    assert!(
        !ops.iter().any(|op| matches!(op, BlockOp::Update { .. })),
        "a shift re-renders nothing: {ops:?}"
    );
    // Every inner position rides along, in document order, or Ctrl-click inside the
    // callout would open the old line.
    let inner: Vec<String> = taliesin_core::render::tags(&callout.html)
        .flat_map(|t| taliesin_core::render::attrs(&t).collect::<Vec<_>>())
        .filter(|a| a.name == "data-sourcepos")
        .skip(1)
        .map(|a| a.value.to_string())
        .collect();
    assert_eq!(
        inner.len(),
        3,
        "the paragraph, the details and the list: {inner:?}"
    );
    assert!(
        ops.contains(&BlockOp::SetMeta {
            target_id: callout.id.clone(),
            sourcepos: callout.sourcepos.clone(),
            source_file: None,
            inner,
        }),
        "the container's positions are patched in place, inner ones included: {ops:?}"
    );
}

// Editing-transience robustness: the preview re-renders on every keystroke, so
// the renderer must never panic (or hang) on the *partial* document states a user
// passes through while typing — a half-typed `:::` fence, an unterminated code
// block, a dangling `$`, an unclosed YAML frame. A panic mid-edit shows the error
// overlay and drops the live preview, which is exactly the value prop this tool is
// built on. `render_document` is the pure core pipeline (no kernel/includes).

/// Render `src`, capturing a panic as `Err(message)` instead of aborting the run.
fn try_render(src: &str) -> Result<usize, String> {
    catch_unwind(AssertUnwindSafe(|| render_document(src).blocks.len())).map_err(|e| {
        e.downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| e.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic>".into())
    })
}

/// Every line-prefix of every corpus document: line 1, then lines 1-2, …,
/// the whole file. This is "type the document top to bottom"; each prefix is a
/// state the live preview actually renders.
#[test]
fn line_prefixes_of_every_doc_never_panic() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let mut tmds = Vec::new();
    collect_tmds(std::path::Path::new(root).join("corpus"), &mut tmds);
    assert!(
        tmds.len() > 10,
        "expected to find the corpus; got {}",
        tmds.len()
    );

    // Sample line-prefixes: every boundary for short docs, step-capped to ~20 per
    // doc for long ones, so the sweep stays CI-fast. (The exhaustive every-line run
    // is ~10x slower and surfaced nothing beyond `half_typed_constructs`; to run it
    // locally, set the step to 1.)
    let mut failures = Vec::new();
    let mut prefixes_rendered = 0usize;
    for path in &tmds {
        let src = std::fs::read_to_string(path).unwrap_or_default();
        let lines: Vec<&str> = src.lines().collect();
        let total = lines.len();
        let step = (total / 20).max(1);
        let mut n = 1;
        while n <= total {
            let prefix = lines[..n].join("\n");
            prefixes_rendered += 1;
            if let Err(msg) = try_render(&prefix) {
                failures.push(format!("{}:{n} lines -> panic: {msg}", path.display()));
            }
            if n == total {
                break;
            }
            n = (n + step).min(total); // always finish on the complete document
        }
    }
    eprintln!(
        "rendered {prefixes_rendered} sampled line-prefixes across {} docs",
        tmds.len()
    );
    assert!(
        failures.is_empty(),
        "transient prefixes panicked:\n{}",
        failures.join("\n")
    );
}

/// Hand-picked half-typed constructs: the exact intermediate states between two
/// valid documents that a user types through.
#[test]
fn half_typed_constructs_never_panic() {
    let cases = [
        ("unclosed fenced div", ":::"),
        ("unclosed fenced div with attr", "::: {.callout-note}\nbody"),
        ("unclosed code fence", "```python\nprint(1)"),
        ("unclosed code fence info only", "```{python}"),
        ("dangling inline math", "text $x = "),
        ("dangling display math", "$$\n\\frac{a}{b}"),
        ("unterminated frontmatter", "---\ntitle: x"),
        ("frontmatter colon only", "---\ntitle:"),
        ("half-typed shortcode", "{{< embed deck"),
        ("half-typed include", "{{< include "),
        ("unclosed link", "see [the docs"),
        ("unclosed image", "![alt"),
        ("unclosed raw html", "<div class=\"x\">text"),
        ("unclosed html comment", "<!-- todo"),
        ("bare heading hash", "#"),
        ("unclosed emphasis", "this is *important"),
        ("unclosed table row", "| a | b |\n| -"),
        ("dangling cite bracket", "as shown in [@"),
        ("unclosed footnote", "text[^"),
        ("just a backslash", "\\"),
        ("nested unclosed divs", "::: {.a}\n::: {.b}\ncontent"),
        ("fence inside div, both open", "::: {.note}\n```python"),
        ("attr block unclosed", "para\n{#id .class"),
        ("only frontmatter delimiter", "---"),
    ];
    let mut failures = Vec::new();
    for (name, src) in cases {
        if let Err(msg) = try_render(src) {
            failures.push(format!("{name:?} ({src:?}) -> panic: {msg}"));
        }
    }
    assert!(
        failures.is_empty(),
        "half-typed constructs panicked:\n{}",
        failures.join("\n")
    );
}

/// The full incremental seam under "typing": render consecutive line-prefixes and
/// diff each adjacent pair, the way the dev server does on every save. The diff must
/// never panic (block ids are unique, so the LCS is well-formed), so the live
/// preview applies a valid op set at every keystroke.
#[test]
fn diffing_consecutive_prefixes_never_panics() {
    // A feature-dense document: headings, a fenced div, a code fence, math, a table,
    // a list — the constructs whose half-typed states are riskiest to diff.
    let doc = "# Title\n\nIntro with $x^2$ math.\n\n::: {.callout-note}\nA note.\n:::\n\n\
        ```python\nprint(1)\n```\n\n## Section\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n\
        - one\n- two\n\nMore $\\frac{a}{b}$ and **bold**.\n";
    let lines: Vec<&str> = doc.lines().collect();
    let mut failures = Vec::new();
    for n in 1..lines.len() {
        let a = lines[..n].join("\n");
        let b = lines[..n + 1].join("\n");
        let res = catch_unwind(AssertUnwindSafe(|| {
            let va = render_document(&a);
            let vb = render_document(&b);
            diff_blocks(&va.blocks, &vb.blocks).len()
        }));
        if res.is_err() {
            failures.push(format!("diff of prefixes {n}->{} panicked", n + 1));
        }
    }
    assert!(
        failures.is_empty(),
        "incremental diff panicked mid-type:\n{}",
        failures.join("\n")
    );
}

fn collect_tmds(dir: std::path::PathBuf, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_tmds(p, out);
        } else if p.extension().is_some_and(|x| x == "tmd") {
            out.push(p);
        }
    }
}
