//! The cross-reference anchors one page's source defines (`{#sec-}`/`{#fig-}`/…), read
//! without a render. The editor uses it to find the line an anchor is written on.

use super::*;
use crate::render::parse_attrs;

/// One cross-reference anchor found in a page's source, with the line go-to-definition
/// lands on.
pub struct ScannedAnchor {
    pub id: String,
    /// 1-based source line, for the duplicate-label warning.
    pub line: usize,
}

/// The `{#prefix-id}` cross-ref anchors in one page's source. It numbers nothing: a
/// number is what the page SHOWS, which only its render knows.
///
/// Public so the editor uses this scanner rather than a second one: two implementations of
/// "what defines an anchor" would let go-to-definition and the built page disagree about
/// which line owns a label.
pub fn scan_page_anchors(src: &str) -> Vec<ScannedAnchor> {
    let mut out = Vec::new();
    for (line, t) in content_lines_numbered(src) {
        if let Some(id) = brace_id(t).filter(|id| crate::cite::is_xref_anchor(id)) {
            out.push(ScannedAnchor { id, line });
        }
    }
    out
}
/// The `#id` from a `{…}` attribute block on a line, if any. Scans *every* brace
/// block on the line (so a split-brace heading `## T {.unnumbered} {#sec-x}` is
/// found, not only the first block) and parses each with the renderer's own
/// quote-aware [`parse_attrs`], so a `#` inside a quoted value (`title="see #x"`)
/// is never read as an id and the scan can't drift from what the renderer emits.
fn brace_id(line: &str) -> Option<String> {
    brace_blocks(line)
        .into_iter()
        .find_map(|block| parse_attrs(block).id().map(str::to_string))
}

/// The contents of each top-level `{…}` block on a line, quote-aware so a `}`
/// inside a quoted attribute value (`title="a } b"`) doesn't close the block early.
fn brace_blocks(line: &str) -> Vec<&str> {
    let bytes = line.as_bytes();
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let start = i + 1;
            let mut j = start;
            let mut quote: Option<u8> = None;
            while j < bytes.len() {
                match quote {
                    Some(q) if bytes[j] == q => quote = None,
                    Some(_) => {}
                    None => match bytes[j] {
                        b'"' | b'\'' => quote = Some(bytes[j]),
                        b'}' => break,
                        _ => {}
                    },
                }
                j += 1;
            }
            blocks.push(&line[start..j]);
            i = j + 1;
        } else {
            i += 1;
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch directory following the house idiom (no `tempfile` dependency in this crate).
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tali-xrefroot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_two_project_root_walks_differ_only_at_a_git_boundary() {
        // The editor finds a page's project with `enclosing_site_root_across_git` (its
        // stat-validated memo in `lsp_project` keys on it); everything else uses the public
        // walk that stops at `.git`. They are one function parameterized on that choice, and
        // this test pins both the agreement and the deliberate difference, so a later change
        // to either cannot go unnoticed.
        let base = scratch("agree");
        let root = base.join("proj");
        std::fs::create_dir_all(root.join("part")).unwrap();
        std::fs::write(root.join("_site.yml"), "title: t\n").unwrap();
        std::fs::write(root.join("index.tmd"), "# i\n").unwrap();
        std::fs::write(root.join("part/ch.tmd"), "# c\n").unwrap();

        // A page with no `_site.yml` above it at all. Both must say `None`, and this row is
        // here as the KNOWN-NEGATIVE control.
        let repo = base.join("repo");
        std::fs::create_dir_all(repo.join("nested")).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join("nested/solo.tmd"), "# s\n").unwrap();

        // The row that actually exercises the difference: an `_site.yml` ABOVE a `.git`
        // boundary. The first version of this test only had the row above, where both walks
        // answer `None` for the trivial reason that there is no `_site.yml` anywhere, so it
        // passed while testing nothing.
        let outer = base.join("outer");
        let inner = outer.join("repo");
        std::fs::create_dir_all(inner.join(".git")).unwrap();
        std::fs::write(outer.join("_site.yml"), "title: t\n").unwrap();
        std::fs::write(inner.join("page.tmd"), "# p\n").unwrap();

        // Everywhere a `.git` is not in the way, the two must answer identically. The first
        // two rows are KNOWN-POSITIVE and the third KNOWN-NEGATIVE, so a probe that broke and
        // answered `None` to everything could not pass.
        for probe in [
            root.join("index.tmd"),
            root.join("part/ch.tmd"),
            repo.join("nested/solo.tmd"),
        ] {
            let dir = probe.parent().unwrap();
            assert_eq!(
                super::super::enclosing_site_root_across_git(dir),
                super::super::enclosing_site_root(dir),
                "the two walks must agree wherever no `.git` boundary is involved: {}",
                probe.display()
            );
        }
        assert_eq!(
            super::super::enclosing_site_root_across_git(&root).as_deref(),
            Some(root.canonicalize().unwrap().as_path()),
            "known-positive row: a page in a project must find it"
        );

        // The one deliberate difference, named rather than discovered.
        let across = inner.as_path();
        assert_eq!(
            super::super::enclosing_site_root_across_git(across).as_deref(),
            Some(outer.canonicalize().unwrap().as_path()),
            "the editor path climbs past `.git`: a wrong `None` here would squiggle every \
             valid cross-page reference on the page"
        );
        assert_eq!(
            super::super::enclosing_site_root(across),
            None,
            "the public walk stops at `.git`, so an unrelated ancestor project cannot adopt \
             a document that lives in its own repository"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// An anchor is a target only where the render gives it an id. A heading, figure or
    /// equation inside a block quote, a list item or a footnote keeps its `{#…}` as text and
    /// gets no id, yet the scan registered it, so a cross-page `@sec-q` linked to a missing
    /// anchor and a same-page one read as resolved (audit 2026-09-24, WP13 leftover). The scan
    /// and the render must name the same anchors.
    #[test]
    fn the_scan_finds_exactly_the_anchors_the_render_gives_an_id() {
        let src = "# P\n\n> ## Quoted {#sec-q}\n>\n> ![q](a.png){#fig-q}\n\n\
                   - ## Listed {#sec-l}\n\n- ![l](a.png){#fig-l}\n\n\
                   Ref[^n].\n\n[^n]: A note {#sec-n}\n\n\
                   ## Top {#sec-top}\n\n![t](a.png){#fig-top}\n\n\
                   ::: {.column-page}\n## In a div {#sec-div}\n:::\n";
        let scanned: Vec<String> = scan_page_anchors(src).into_iter().map(|a| a.id).collect();
        let rendered: Vec<String> = crate::render_document(src)
            .blocks
            .iter()
            .flat_map(|b| {
                crate::render::attr_values(&b.html, "id")
                    .filter(|v| crate::cite::is_xref_anchor(v))
                    .map(|v| v.into_owned())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            rendered,
            ["sec-top", "fig-top", "sec-div"],
            "the render's ids"
        );
        assert_eq!(scanned, rendered);
    }

    #[test]
    fn brace_id_reads_an_id_in_a_later_brace_block() {
        // split-brace heading: `## Setup {.unnumbered} {#sec-setup}` — the id lives in
        // a brace block that is not the first one on the line.
        assert_eq!(
            brace_id("## Setup {.unnumbered} {#sec-setup}").as_deref(),
            Some("sec-setup")
        );
    }

    #[test]
    fn brace_id_ignores_a_hash_inside_a_quoted_attribute_value() {
        // a `#word` inside a quoted `title=` is prose, not an id — it must not invent a target.
        assert_eq!(
            brace_id(r#"::: {.callout-note title="see #sec-ghost below"}"#),
            None
        );
    }

    #[test]
    fn brace_id_finds_the_real_id_after_a_quoted_value_containing_a_hash() {
        assert_eq!(
            brace_id(r#"::: {.callout-note title="bound #sec-fake" #sec-real}"#).as_deref(),
            Some("sec-real")
        );
    }

    #[test]
    fn brace_id_still_handles_id_first_and_class_first_single_blocks() {
        assert_eq!(
            brace_id("## Setup {#sec-x .unnumbered}").as_deref(),
            Some("sec-x")
        );
        assert_eq!(
            brace_id("::: {.callout-note #sec-y}").as_deref(),
            Some("sec-y")
        );
    }
}
