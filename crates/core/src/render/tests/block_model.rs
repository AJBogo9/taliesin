//! The block model: content-hashed ids, source positions (across includes too) and
//! one root element per block.

use super::*;

#[test]
fn ids_are_stable_across_runs_and_unique_for_duplicates() {
    let doc = render_document("Para.\n\nPara.\n");
    assert_eq!(doc.blocks.len(), 2);
    assert_ne!(
        doc.blocks[0].id, doc.blocks[1].id,
        "duplicate content must get a tiebreak"
    );
    let again = render_document("Para.\n\nPara.\n");
    assert_eq!(
        doc.blocks[0].id, again.blocks[0].id,
        "ids must be stable across runs"
    );
    // Ids must be DERIVED from content, not merely positionally unique: two different
    // single-block docs must get different ids. A `make_id` that ignored the block bytes
    // and leaned only on positional dedup would still satisfy the uniqueness + stability
    // checks above while collapsing every doc's first block to one id (the invariant the
    // diff, click-to-source and live-state preservation all key off). That regression was
    // otherwise caught only incidentally by four `{js}` snapshot docs — pin it directly.
    let alpha = render_document("Alpha.\n");
    let bravo = render_document("Bravo.\n");
    assert_ne!(
        alpha.blocks[0].id, bravo.blocks[0].id,
        "block ids must be content-derived, not positional"
    );
}

#[test]
fn a_warning_after_an_include_carries_the_authors_own_line_not_the_buffer_line() {
    // Item A8. The per-block tuple bound the POST-INCLUDE buffer line while binding
    // `source_file` to the MAPPED origin file, and ten warning sites then emitted the pair.
    // Both halves are wrong, and the parent half is the worse one: `source_file` is None
    // there, so the diagnostic carries a real, openable path with a line that is off by
    // however much the include expanded above it, and nothing signals it.

    // Half one: the PARENT's own warning, after an include. `part.tmd` expands 5 lines in
    // place of 1, so the buffer line runs 4 ahead of the line the author is looking at.
    let d = TempDir::new();
    std::fs::write(
        d.join("part.tmd"),
        "Partial one.\n\nPartial two.\n\nPartial three.\n",
    )
    .unwrap();
    //                     1   2         3    4  5                          6   7
    let src =
        "---\ntitle: X\n---\n\n{{< include part.tmd >}}\n\n## Dup {#same}\n\n## Dup {#same}\n";
    //                                                              8   9
    assert_eq!(
        src.lines().nth(8),
        Some("## Dup {#same}"),
        "line 9 is the duplicate"
    );
    let doc = render_document_scoped_with_site(src, &d, None);
    let dup = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("duplicate heading id"))
        .unwrap_or_else(|| panic!("no duplicate-heading warning: {:?}", doc.warnings));
    assert_eq!(dup.file, None, "the duplicate is in the parent document");
    assert_eq!(
        dup.line,
        Some(9),
        "must be the parent's own line 9, not the buffer's 13: {dup:?}"
    );

    // Half two: a warning INSIDE the partial. `part.tmd` is 5 lines long, so the buffer
    // line (17) does not exist in the file the diagnostic names at all.
    let d2 = TempDir::new();
    let part = "Partial one.\n\n## Dup {#same}\n\n## Dup {#same}\n";
    std::fs::write(d2.join("part.tmd"), part).unwrap();
    let src2 = "---\ntitle: X\n---\n\nlead\n\nmore\n\nmore\n\nmore\n\n{{< include part.tmd >}}\n";
    let doc2 = render_document_scoped_with_site(src2, &d2, None);
    let dup2 = doc2
        .warnings
        .iter()
        .find(|w| w.message.contains("duplicate heading id"))
        .unwrap_or_else(|| panic!("no duplicate-heading warning: {:?}", doc2.warnings));
    assert_eq!(dup2.file.as_deref(), Some("part.tmd"));
    assert_eq!(
        dup2.line,
        Some(5),
        "must be part.tmd's own line 5, not the buffer's 17: {dup2:?}"
    );
    assert!(
        dup2.line.unwrap() as usize <= part.lines().count(),
        "a diagnostic may never point past the end of the file it names"
    );
}

/// The SHORTCODE pass is the seam A8 missed. It runs after include expansion and counts
/// lines in the post-include buffer, and its warnings went into `doc.warnings` raw: the
/// unknown-shortcode diagnostic and every `{{< input >}}` validation alike, each carrying a
/// buffer line and a `None` file. That is exactly the hazard `BufLine` was introduced to
/// make impossible, arriving through the one door the newtype does not guard, and it lands
/// in the LSP squiggle, the preview panel and `--check-only` at once.
#[test]
fn a_shortcode_warning_after_an_include_carries_the_authors_own_line() {
    // Half one: the parent's own shortcode typo, below an include that expands 5 lines in
    // place of 1, so the buffer line runs 4 ahead of the line the author is looking at.
    let d = TempDir::new();
    std::fs::write(
        d.join("part.tmd"),
        "Partial one.\n\nPartial two.\n\nPartial three.\n",
    )
    .unwrap();
    //                 1   2         3    4  5                          6   7
    let src = "---\ntitle: X\n---\n\n{{< include part.tmd >}}\n\n{{< sidebar x >}}\n";
    assert_eq!(
        src.lines().nth(6),
        Some("{{< sidebar x >}}"),
        "line 7 is the typo'd shortcode"
    );
    let doc = render_document_scoped_with_site(src, &d, None);
    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("unknown shortcode"))
        .unwrap_or_else(|| panic!("no shortcode warning: {:?}", doc.warnings));
    assert_eq!(w.file, None, "the typo is in the parent document");
    assert_eq!(
        w.line,
        Some(7),
        "must be the parent's own line 7, not the buffer's 11: {w:?}"
    );

    // Half two: a shortcode typo INSIDE the partial. The buffer line (13) does not exist in
    // the file at all, and the parent is the wrong file to name.
    let d2 = TempDir::new();
    let part = "Partial one.\n\n{{< sidebar x >}}\n";
    std::fs::write(d2.join("part.tmd"), part).unwrap();
    let src2 = "---\ntitle: X\n---\n\nlead\n\nmore\n\nmore\n\nmore\n\n{{< include part.tmd >}}\n";
    let doc2 = render_document_scoped_with_site(src2, &d2, None);
    let w2 = doc2
        .warnings
        .iter()
        .find(|w| w.message.contains("unknown shortcode"))
        .unwrap_or_else(|| panic!("no shortcode warning: {:?}", doc2.warnings));
    assert_eq!(w2.file.as_deref(), Some("part.tmd"), "the file it lives in");
    assert_eq!(w2.line, Some(3), "part.tmd's own line 3: {w2:?}");
    assert!(
        w2.line.unwrap() as usize <= part.lines().count(),
        "a diagnostic may never point past the end of the file it names"
    );

    // The `{{< input >}}` validations ride the same channel, so they map too.
    let d3 = TempDir::new();
    std::fs::write(d3.join("part.tmd"), "one\n\ntwo\n\nthree\n").unwrap();
    let src3 = "---\ntitle: X\n---\n\n{{< include part.tmd >}}\n\n{{< input type=\"nope\" name=\"k\" >}}\n";
    let doc3 = render_document_scoped_with_site(src3, &d3, None);
    for w in doc3.warnings.iter().filter(|w| w.file.is_none()) {
        assert!(
            w.line.is_none_or(|l| l <= src3.lines().count() as u32),
            "a parent-file diagnostic may not point past the parent's own end: {w:?}"
        );
    }
}

#[test]
fn a_block_straddling_an_include_boundary_stays_inside_one_files_line_numbering() {
    // Item A9. `map_origin` was applied independently to the start and end lines while only
    // the START's file was kept for `data-source-file`, so a paragraph comrak merged across
    // the boundary (partial's last line non-blank, parent's next line non-blank) emitted a
    // range mixing two files' numbering. With the partial longer than the parent's prefix
    // the range comes out INVERTED, which violates `tests/it/corpus.rs`'s own `sl <= el` and
    // makes `client.js`'s `highlightAtLine` skip the block outright.
    let d = TempDir::new();
    let mut part = String::new();
    for i in 1..=19 {
        part.push_str(&format!("filler {i}\n\n"));
    }
    part.push_str("tail-a\ntail-b\n"); // partial lines 39 and 40
    let part_lines = part.lines().count();
    assert_eq!(part_lines, 40);
    std::fs::write(d.join("part.tmd"), &part).unwrap();
    // The include sits at parent line 5 and the parent's own tail at line 6, with no blank
    // between: comrak merges partial:39-40 with parent:6 into one paragraph.
    let doc = render_document_scoped_with_site(
        "---\ntitle: X\n---\n\n{{< include part.tmd >}}\nparent tail line\n",
        &d,
        None,
    );
    let straddler = doc
        .blocks
        .iter()
        .find(|b| b.html.contains("tail-a"))
        .expect("the merged paragraph");
    assert_eq!(
        straddler.source_file.as_deref(),
        Some("part.tmd"),
        "the block is attributed to the file it starts in"
    );
    assert_eq!(
        straddler.sourcepos, "39:1-40:16",
        "the range must stay inside part.tmd, not end on the parent's line 6"
    );
    let (sl, el) = straddler
        .sourcepos
        .split_once('-')
        .map(|(a, b)| {
            (
                a.split(':').next().unwrap().parse::<usize>().unwrap(),
                b.split(':').next().unwrap().parse::<usize>().unwrap(),
            )
        })
        .unwrap();
    assert!(sl <= el, "inverted sourcepos: {}", straddler.sourcepos);
    assert!(
        el <= part_lines,
        "the range runs past the end of {:?}: {}",
        straddler.source_file,
        straddler.sourcepos
    );

    // The positive control: every block that does NOT straddle keeps the exact range it had
    // before the clamp, so this did not buy `sl <= el` by flattening every block.
    let first = doc
        .blocks
        .iter()
        .find(|b| b.html.contains("filler 1<"))
        .expect("the first filler paragraph");
    assert_eq!(first.sourcepos, "1:1-1:8");
}

/// A lone `\r` must not shift the line model out from under the block walk.
///
/// **The defect (Fable audit FA10).** CommonMark ends a line at `\r\n`, at `\n`, or at a
/// lone `\r`; comrak implements that and `str::lines()` does not. So comrak counted one
/// more line than the renderer did from the CR onwards, and `slice_lines` handed every
/// later block the wrong source line: the heading below rendered as
/// `<h2 id="section" data-block-id="b-cbf29ce48422">`, where `section` is the empty-slug
/// fallback and `b-cbf29ce48422` is `fnv1a("")`. Two blocks then collided on that same
/// empty hash and deduped to a `-1` suffix. Nothing warned.
///
/// The fix normalizes at ingest (`includes::normalize_line_endings`), one character for
/// one, so this also pins that line numbers and columns are untouched by it.
#[test]
fn a_lone_carriage_return_does_not_break_ids_slugs_or_sourcepos() {
    let doc = render_document("line one\rline two\n\n## A heading\n\npara.\n");
    let heading = doc
        .blocks
        .iter()
        .find(|b| has_tag(&b.html, "h2", &[]))
        .expect("the heading rendered");
    assert!(
        has_tag(&heading.html, "*", &[("id", "a-heading")]),
        "the heading slug came from the wrong source line: {}",
        heading.html
    );
    assert_ne!(
        heading.id,
        format!("b-{:x}", crate::hash::fnv1a("")),
        "the block id is the hash of an empty slice, so slice_lines read past the end"
    );
    // The CR is a line ending, so the heading is on line 4 (`line one`, `line two`, blank,
    // `## A heading`) exactly as comrak counts it.
    assert!(
        heading.sourcepos.starts_with("4:"),
        "sourcepos disagrees with comrak's line numbering: {}",
        heading.sourcepos
    );
    // Every block keeps a distinct id: the empty-hash collision deduped to `-1` suffixes.
    let ids: std::collections::HashSet<&str> = doc.blocks.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(ids.len(), doc.blocks.len(), "duplicate block ids");

    // And the two spellings agree: a document whose CR is already an LF renders the same.
    let lf = render_document("line one\nline two\n\n## A heading\n\npara.\n");
    assert_eq!(
        doc.blocks.iter().map(|b| &b.html).collect::<Vec<_>>(),
        lf.blocks.iter().map(|b| &b.html).collect::<Vec<_>>(),
        "a lone CR must render exactly as the newline it is"
    );
}

// ---------------------------------------------------------------------------
// Every emitted block has exactly one root element.
//
// The preview client mounts an incoming block with `template.content.firstElementChild`
// (`web-client/client.js`), so a block whose html has two or more roots is only
// half-mounted: `update` swaps in the first root and drops the rest, `insert` inserts only
// the first, and `remove` strands the extra roots in the page forever. The block id still
// changes, so the op *looks* applied while the DOM keeps the old content, and the preview
// disagrees with what `build` publishes. Counted by the emitter's own scanner
// (`emit::top_level`), the one that decides whether a raw HTML block gets wrapped.
// ---------------------------------------------------------------------------

#[test]
fn every_block_in_every_real_document_has_exactly_one_root() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    collect_tmd(&repo.join("corpus"), &mut files);
    files.sort();
    assert!(
        files.len() >= 50,
        "expected the corpus documents, found {}",
        files.len()
    );

    let mut offenders = Vec::new();
    let mut unaddressable = Vec::new();
    for f in &files {
        let label = f.strip_prefix(&repo).unwrap_or(f).display().to_string();
        let src = std::fs::read_to_string(f).unwrap();
        let doc = render_document_scoped_with_site(&src, f.parent().unwrap(), None);
        for b in &doc.blocks {
            let n = super::emit::top_level(&b.html).roots;
            let where_ = format!(
                "{label} block {} at {}: {}",
                b.id,
                b.sourcepos,
                b.html.chars().take(160).collect::<String>()
            );
            if !has_tag(&b.html, "*", &[("data-block-id", b.id.as_str())]) {
                // Nothing in the DOM claims this block's id, so an op aimed at it cannot land
                // on an element: `diff::needs_remount` re-mounts the page for one instead.
                // `emit_html_block` documents the only shapes this is allowed to be:
                // an HTML comment or a stray closing tag (an author closing a `<div>`
                // they opened in an earlier block). Real content must never land here —
                // it would be invisible to click-to-source and to every incremental op.
                let lead = b.html.trim_start();
                if !(lead.starts_with("<!--") || lead.starts_with("</")) {
                    unaddressable.push(where_);
                }
                continue;
            }
            if n != 1 {
                offenders.push(format!("{where_} — has {n} roots"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} id-carrying blocks are not single-root, so the preview client would mount \
         only part of each:\n{}",
        offenders.len(),
        offenders.join("\n")
    );
    assert!(
        unaddressable.is_empty(),
        "{} blocks carry no `data-block-id`, and are not the comment/closing-tag \
         fragments that are allowed to:\n{}",
        unaddressable.len(),
        unaddressable.join("\n")
    );
}

#[test]
fn a_multi_root_construct_round_trips_through_a_live_swap() {
    // `render_document` leaves shortcodes literal — expansion is part of the
    // includes pass, so this must go through `render_document_scoped_with_site`.
    use crate::{BlockOp, diff_blocks};
    let render = |src: &str| render_document_scoped_with_site(src, std::path::Path::new("."), None);

    // Three consecutive `{{< input >}}` controls are one HTML block in the source
    // (this is the shape shipped in `corpus/descent/index.tmd`). Editing one of
    // them must produce an Update whose html the client can mount whole.
    let doc = |max: &str| {
        format!(
            "# Playground\n\n\
             {{{{< input name=\"lr\" type=\"slider\" min=\"0.01\" max=\"{max}\" step=\"0.01\" value=\"0.12\" label=\"step size\" >}}}}\n\
             {{{{< input name=\"beta\" type=\"slider\" min=\"0\" max=\"0.9\" step=\"0.05\" value=\"0\" label=\"momentum\" >}}}}\n\
             {{{{< input name=\"steps\" type=\"slider\" min=\"1\" max=\"60\" step=\"1\" value=\"25\" label=\"steps\" >}}}}\n\
             \nAfter.\n"
        )
    };
    let v1 = render(&doc("0.35"));
    let v2 = render(&doc("0.75"));

    let controls = v1
        .blocks
        .iter()
        .find(|b| b.html.contains("tali-input"))
        .expect("the three controls render");
    assert_eq!(
        super::emit::top_level(&controls.html).roots,
        1,
        "the three controls must arrive as one mountable element: {}",
        controls.html
    );
    assert_eq!(
        controls.html.matches("data-tali-input").count(),
        3,
        "all three controls must survive inside that one root: {}",
        controls.html
    );

    let ops = diff_blocks(&v1.blocks, &v2.blocks);
    let updated = ops
        .iter()
        .find_map(|op| match op {
            BlockOp::Update { target_id, html } if *target_id == controls.id => Some(html),
            _ => None,
        })
        .unwrap_or_else(|| panic!("editing a slider must update its block in place: {ops:?}"));
    // The op the client applies: one root (so `fragment()` mounts all of it) and
    // the edited value actually inside it.
    assert_eq!(
        super::emit::top_level(updated).roots,
        1,
        "the swapped-in html: {updated}"
    );
    assert!(
        has_tag(updated, "*", &[("max", "0.75")]),
        "the edit must be in the swapped html: {updated}"
    );
    assert_eq!(
        updated.matches("data-tali-input").count(),
        3,
        "a swap must carry every control, not just the first: {updated}"
    );
}
