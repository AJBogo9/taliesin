//! Pure document-outline extraction for `.tmd`: the heading tree that powers the LSP
//! `textDocument/documentSymbol` response (outline view, breadcrumbs, sticky scroll). The
//! headings are the ones core's line classifier finds (`render::rendered_lines`, the parse
//! the page renders from), ATX and setext alike, at the top level: a heading in a block
//! quote or list item is no section of the document, and a `#` line in code, a comment or
//! the front matter is no heading at all. A title loses a trailing `{#id}`/`{.class}`
//! attribute block and inline emphasis markers.

/// One heading in the nested outline.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OutlineNode {
    pub title: String,
    pub level: u8,
    /// 0-based line of the heading.
    pub start_line: usize,
    /// 0-based last line of the section body (inclusive): the line before the next heading
    /// at the same or a higher level; the last heading runs to EOF.
    pub end_line: usize,
    pub children: Vec<OutlineNode>,
}

struct Flat {
    title: String,
    level: u8,
    line: usize,
}

/// Heading text minus a trailing `{…}` attribute block and inline emphasis markers.
fn clean_title(raw: &str) -> String {
    let s = raw.trim();
    // Strip a trailing `{…}` (no nested `}`): mirrors `\s*\{[^}]*\}\s*$`.
    let no_attr = match s.rfind('{') {
        Some(open) if s.ends_with('}') && !s[open + 1..s.len() - 1].contains('}') => {
            s[..open].trim()
        }
        _ => s,
    };
    let no_emph: String = no_attr
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '`'))
        .collect();
    let no_emph = no_emph.trim();
    if no_emph.is_empty() {
        raw.trim().to_string()
    } else {
        no_emph.to_string()
    }
}

/// A heading line's text: an ATX line minus its `#` run, a setext heading's first line as
/// it stands. Only asked of a line the classifier says starts a heading.
fn heading_text(line: &str) -> &str {
    let t = line.trim_start();
    let rest = t.trim_start_matches('#');
    let hashes = t.len() - rest.len();
    if (1..=6).contains(&hashes) && (rest.is_empty() || rest.starts_with([' ', '\t'])) {
        rest
    } else {
        t
    }
}

/// The top-level headings in reading order, as core's classifier finds them.
fn headings(text: &str) -> Vec<Flat> {
    let class = taliesin_core::render::rendered_lines(text);
    crate::lsp_pos::lines(text)
        .enumerate()
        .filter_map(|(i, line)| {
            let c = class.line(i);
            let level = c.heading.filter(|_| c.depth == 0)?;
            Some(Flat {
                title: clean_title(heading_text(line)),
                level,
                line: i,
            })
        })
        .collect()
}

/// One heading with the inclusive line extent of its section, in reading order.
///
/// The flat view of the same segmentation [`outline`] nests, and the input [`outline`]
/// builds from. `lsp_edits` re-levelled sections against it too, so that a "move section
/// down" could not segment the document differently from the outline the author was looking
/// at; that provider was cut on 2026-08-08 and [`outline`] is the only reader left.
pub(crate) struct Section {
    pub title: String,
    pub level: u8,
    /// 0-based line of the heading.
    pub start_line: usize,
    /// 0-based last line of the section body (inclusive). Sections **tile**: the next
    /// section starts on the line after this one, so a run of them is contiguous text.
    pub end_line: usize,
}

/// Every heading with its section's extent, in reading order.
pub(crate) fn sections(text: &str) -> Vec<Section> {
    let flat = headings(text);
    let line_count = crate::lsp_pos::lines(text).count().max(1);
    let mut out: Vec<Section> = flat
        .into_iter()
        .map(|f| Section {
            title: f.title,
            level: f.level,
            start_line: f.line,
            // The last heading of its branch runs to EOF until proven otherwise below.
            end_line: line_count - 1,
        })
        .collect();
    // Each heading's section end: the line before the next same-or-higher-level heading.
    for i in 0..out.len() {
        for j in (i + 1)..out.len() {
            if out[j].level <= out[i].level {
                out[i].end_line = out[j].start_line.saturating_sub(1);
                break;
            }
        }
    }
    out
}

/// Build the nested outline tree from the flat heading list.
pub(crate) fn outline(text: &str) -> Vec<OutlineNode> {
    let flat = sections(text);
    let n = flat.len();

    // Parent = nearest preceding heading of strictly smaller level (stack, mirrors outline.ts).
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut roots: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for i in 0..n {
        while stack
            .last()
            .is_some_and(|&top| flat[top].level >= flat[i].level)
        {
            stack.pop();
        }
        match stack.last() {
            Some(&parent) => children[parent].push(i),
            None => roots.push(i),
        }
        stack.push(i);
    }

    fn build(i: usize, flat: &[Section], children: &[Vec<usize>]) -> OutlineNode {
        OutlineNode {
            title: flat[i].title.clone(),
            level: flat[i].level,
            start_line: flat[i].start_line,
            end_line: flat[i].end_line,
            children: children[i]
                .iter()
                .map(|&c| build(c, flat, children))
                .collect(),
        }
    }
    roots.iter().map(|&r| build(r, &flat, &children)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp::document_symbols;
    use crate::testutil::lsp::{Docs, docs_of};
    use lsp_types::Url;

    /// The outline the server answers for `uri`, which is always the nested form.
    fn symbols(docs: &Docs, uri: &Url) -> Vec<lsp_types::DocumentSymbol> {
        match document_symbols(docs, uri) {
            Some(lsp_types::DocumentSymbolResponse::Nested(v)) => v,
            other => panic!("expected nested symbols, got {other:?}"),
        }
    }

    fn node(
        title: &str,
        level: u8,
        start: usize,
        end: usize,
        children: Vec<OutlineNode>,
    ) -> OutlineNode {
        OutlineNode {
            title: title.to_string(),
            level,
            start_line: start,
            end_line: end,
            children,
        }
    }

    #[test]
    fn nests_headings_and_bounds_sections() {
        let text = "# A\n\ntext\n\n## B\n\nmore\n\n## C\n\n# D\n";
        // lines: 0 "# A", 4 "## B", 8 "## C", 10 "# D"; line_count = 12 (trailing \n).
        assert_eq!(
            outline(text),
            vec![
                node(
                    "A",
                    1,
                    0,
                    9,
                    vec![node("B", 2, 4, 7, vec![]), node("C", 2, 8, 9, vec![])]
                ),
                node("D", 1, 10, 11, vec![]),
            ]
        );
    }

    #[test]
    fn skips_frontmatter_and_fenced_code() {
        let text =
            "---\ntitle: x\n# not a heading\n---\n\n# Real\n\n```\n# fenced\n```\n\n## Sub\n";
        let out = outline(text);
        let titles: Vec<&str> = flatten(&out);
        assert_eq!(titles, vec!["Real", "Sub"]);
    }

    #[test]
    fn strips_attribute_block_and_emphasis_from_titles() {
        assert_eq!(clean_title("Intro {#sec-x}"), "Intro");
        assert_eq!(clean_title("*Bold* `code`"), "Bold code");
        assert_eq!(clean_title("Plain"), "Plain");
        // A `{...}` not at the end is kept.
        assert_eq!(clean_title("a {b} c"), "a {b} c");
        // An UNCLOSED brace is not an attribute block. The outline runs on the buffer while
        // it is being typed, so `# Intro {#sec-` is a heading mid-keystroke, and stripping
        // there makes the label jump about as the author types the id.
        assert_eq!(clean_title("Intro {#sec-x"), "Intro {#sec-x");
        assert_eq!(clean_title("Intro {"), "Intro {");
        // A `}` before the block belongs to the title, and the block after it still goes.
        // Written with no space between them on purpose: the candidate span starts at the
        // character AFTER the `{`, and a span that starts one character earlier swallows
        // this `}` and concludes the block is malformed.
        assert_eq!(clean_title("Intro }{#sec-x}"), "Intro }");
        // Two blocks are not one block: the candidate span contains a `}`, so nothing is
        // stripped rather than the wrong amount.
        assert_eq!(clean_title("Intro {.a} {#b} c}"), "Intro {.a} {#b} c}");
    }

    #[test]
    fn a_seven_hash_line_is_not_a_heading() {
        assert!(outline("####### too deep\n").is_empty());
        assert!(outline("#no-space\n").is_empty());
    }

    fn flatten(nodes: &[OutlineNode]) -> Vec<&str> {
        let mut out = Vec::new();
        for n in nodes {
            out.push(n.title.as_str());
            out.extend(flatten(&n.children));
        }
        out
    }

    #[test]
    fn document_symbol_returns_the_nested_heading_tree() {
        let uri = Url::parse("file:///tmp/tali-lsp-outline.tmd").unwrap();
        let text = "# Top\n\ntext\n\n## Sub A\n\n## Sub B\n".to_string();
        let docs = docs_of(&uri, &text);

        // The server emits Nested symbols (a plain array of DocumentSymbol).
        let syms = symbols(&docs, &uri);
        assert_eq!(syms.len(), 1);
        assert_eq!(syms[0].name, "Top");
        assert_eq!(
            syms[0].selection_range.start,
            lsp_types::Position::new(0, 0)
        );
        let kids = syms[0].children.as_ref().expect("Top has children");
        assert_eq!(
            kids.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            vec!["Sub A", "Sub B"]
        );
    }

    #[test]
    fn document_symbol_detail_is_the_sections_prose_length() {
        let uri = Url::parse("file:///tmp/tali-lsp-outline-words.tmd").unwrap();
        // Heading text counts as prose, because `prose::word_count` is the same measure
        // behind the page's reading-time figure and a reader reads headings. Fenced code
        // does not. So `Sub` is "Sub" + four body words = 5, and `Top` is "Top" + three
        // body words + all of `Sub` = 9.
        let text = "# Top\n\none two three\n\n```\nnot prose at all here\n```\n\n## Sub\n\nfour \
                    five six seven\n"
            .to_string();
        let docs = docs_of(&uri, &text);

        let syms = symbols(&docs, &uri);

        // A node's extent spans its subsections, so the parent reports the whole section and
        // says "total"; a leaf reports only its own prose. Naming the difference is the
        // point — the same number under both labels would quietly read as own-prose.
        assert_eq!(
            syms[0].detail.as_deref(),
            Some("9 words total"),
            "the parent should report its subtree, labelled as such"
        );
        let kids = syms[0].children.as_ref().expect("Top has children");
        assert_eq!(
            kids[0].detail.as_deref(),
            Some("5 words"),
            "a leaf reports its own prose, unlabelled"
        );
    }

    /// One word is "1 word" (audit 2026-09-24, scanners #10: the outline read "1 words").
    #[test]
    fn document_symbol_detail_says_one_word_in_the_singular() {
        let uri = Url::parse("file:///tmp/tali-lsp-outline-one.tmd").unwrap();
        let mut docs = std::collections::HashMap::new();
        docs.insert(uri.clone(), "# Top\n\n## \n\n# One\n".to_string());
        let Some(lsp_types::DocumentSymbolResponse::Nested(syms)) = document_symbols(&docs, &uri)
        else {
            panic!("a nested outline");
        };
        assert_eq!(syms[0].detail.as_deref(), Some("1 word total"));
        assert_eq!(syms[1].detail.as_deref(), Some("1 word"));
    }

    // A section with no prose at all carries NO detail — not "0 words". The zero is the
    // boundary the `words > 0` gate exists for, and every fixture above is well past it: a
    // heading's own text counts as prose, so reaching zero needs an untitled heading over a
    // body that is entirely fenced code.
    #[test]
    fn document_symbol_detail_is_omitted_for_a_wordless_section() {
        let uri = Url::parse("file:///tmp/tali-lsp-outline-empty.tmd").unwrap();
        let text = "# \n\n```\nlet x = 1;\n```\n".to_string();
        let docs = docs_of(&uri, &text);

        let syms = symbols(&docs, &uri);

        assert_eq!(syms.len(), 1, "one heading, got {syms:?}");
        assert_eq!(syms[0].name, "(untitled)");
        assert_eq!(
            syms[0].detail, None,
            "a wordless section states nothing rather than promising `0 words`"
        );
    }

    /// Positions in a CRLF buffer stop at the last visible character, not one past it.
    ///
    /// Every position the server computes comes from a `\n` split, which on a CRLF buffer
    /// leaves a `\r` on the end of each line. An editor treats CRLF as one terminator, so
    /// that `\r` is not a column a cursor can occupy — but it was counted, and every
    /// end-of-line column the server emitted ran one long. Windows-authored `.tmd` files
    /// and anything through a CRLF-normalizing tool hit this on every symbol, every folding
    /// range, and every whole-line diagnostic squiggle.
    #[test]
    fn crlf_buffers_do_not_run_one_column_long() {
        let uri = Url::parse("file:///tmp/tali-lsp-crlf.tmd").unwrap();
        let heading = "# Intro"; // 7 visible characters
        let body = "Prose.";
        // The SAME document, once with each terminator. Their symbol ranges must agree:
        // the line terminator is not content.
        let lf = format!("{heading}\n\n{body}\n");
        let crlf = lf.replace('\n', "\r\n");

        let symbols = |text: &str| {
            let mut docs = std::collections::HashMap::new();
            docs.insert(uri.clone(), text.to_string());
            match document_symbols(&docs, &uri).expect("an outline") {
                lsp_types::DocumentSymbolResponse::Nested(v) => v,
                other => panic!("expected nested symbols, got {other:?}"),
            }
        };
        let lf_syms = symbols(&lf);
        let crlf_syms = symbols(&crlf);
        assert_eq!(lf_syms.len(), 1, "one heading");
        assert_eq!(
            crlf_syms[0].selection_range, lf_syms[0].selection_range,
            "the heading's own range must not depend on the line terminator"
        );
        assert_eq!(
            crlf_syms[0].selection_range.end.character,
            heading.chars().count() as u32,
            "the heading range ends at the last visible character"
        );
        assert_eq!(
            crlf_syms[0].range, lf_syms[0].range,
            "the section range must not depend on the line terminator either"
        );

        // The same measurement, on the shared boundary helper the outline above and every
        // whole-line squiggle both go through.
        assert_eq!(
            crate::lsp_pos::line_end_utf16(crate::lsp_pos::nth_line(&crlf, 0)) as u32,
            heading.chars().count() as u32,
            "line_end_utf16 must not count the CR"
        );

        // And a whole-line diagnostic squiggle, which shares the defect through `to_lsp`.
        let lines: Vec<&str> = crlf.split('\n').collect();
        // 1-based line 2 is the blank line between the heading and the prose: with the CR
        // counted it spanned one column of nothing.
        let blank = crate::lint::Diagnostic::new("d.tmd".into(), Some(2), "x".into());
        assert_eq!(
            blank.to_lsp(&lines).range.end.character,
            0,
            "an empty CRLF line spans nothing, not one column"
        );
        // 1-based line 1 is the heading: it spans its visible text, not text + CR.
        let on_heading = crate::lint::Diagnostic::new("d.tmd".into(), Some(1), "x".into());
        assert_eq!(
            on_heading.to_lsp(&lines).range.end.character,
            heading.chars().count() as u32,
            "a whole-line squiggle stops at the last visible character"
        );
    }
}
