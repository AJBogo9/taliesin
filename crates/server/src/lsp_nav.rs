//! Pure, LSP-free navigation helpers for `.tmd`: classify the token under the cursor and
//! resolve xref/cite/include definitions. Hand-rolled scanning (no `regex` dependency; the
//! tokens are simple), so the `lsp` server can answer go-to-definition for any editor.
//!
//! This began as a port of an equivalent TypeScript layer in the VS Code companion. That
//! copy is **gone** (2026-07-28): the companion is now a thin client over `taliesin lsp`,
//! and this is the only implementation. Do not reintroduce a second one — see
//! `notes/2026-07-28-vscode-companion-audit.md` for what two copies of one contract cost.
//!
//! Offsets are scalar (`char`) based, matching the diagnostics slice's `to_lsp`; the `lsp`
//! server converts them to/from the wire's UTF-16 columns at its boundary (`lsp_pos`), so
//! the answer is correct for all text, astral characters included.

/// The token under the cursor, with its 0-based `[start, end)` char span on the line.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Target {
    None,
    Xref {
        id: String,
        start: usize,
        end: usize,
    },
    Cite {
        key: String,
        start: usize,
        end: usize,
    },
    Include {
        path: String,
        start: usize,
        end: usize,
    },
    FrontmatterKey {
        key: String,
        parent: Option<String>,
        start: usize,
        end: usize,
    },
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
fn is_xref_id_char(c: char) -> bool {
    is_word(c) || c == '-'
}
/// Inclusive of both ends, so a cursor just past the last char still hovers the token
/// (matches the editor's word-range behaviour).
fn covers(s: usize, e: usize, ch: usize) -> bool {
    ch >= s && ch <= e
}

/// One `$…$` / `$$…$$` span, reduced to what its one caller asks: where it opens, and
/// whether it ever closed.
///
/// It carried the expression itself (`latex`), its `display` flag and its `end` offset for
/// the math hover, which went with `math_preview.rs` on 2026-08-09. Completion only needs to
/// know that the cursor is inside an open span.
pub(crate) struct MathSpan {
    pub(crate) start: usize,
    /// `false` for a span whose closing delimiter has not been typed yet — which is the
    /// case completion cares about.
    pub(crate) closed: bool,
}

/// Every math span in `text`, in document order.
///
/// This is the single owner of Taliesin's `$` delimiter rules, which is what keeps
/// completion's "am I inside math?" from becoming a second delimiter scanner: a `\` escapes
/// the next character, a line that is not markdown to core's classifier `class` (code, raw
/// HTML, front matter) is not math, an inline `$…$` is abandoned at a line break
/// (`render::math_close` gives up at `\n`) while `$$…$$` survives one, and an opening `$`
/// must be followed by a non-space, which is what keeps `$ 5` from opening math. `text` is
/// the buffer from its start, so its lines are `class`'s.
///
/// A span still open at end-of-input is returned with `closed: false`; one abandoned at a
/// line break is not returned at all, because it was never math.
pub(crate) fn scan_math(text: &str, class: &taliesin_core::lines::Lines) -> Vec<MathSpan> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut spans: Vec<MathSpan> = Vec::new();
    let mut display: Option<usize> = None;
    let mut inline: Option<usize> = None;
    let close = |spans: &mut Vec<MathSpan>, open: usize| {
        spans.push(MathSpan {
            start: open,
            closed: true,
        });
    };

    let mut i = 0;
    let mut line = 0;
    while i <= n {
        let line_start = i;
        let mut line_end = line_start;
        while line_end < n && chars[line_end] != '\n' {
            line_end += 1;
        }
        // An inline span never survives a line break; drop it unrecorded.
        inline = None;
        if class.line(line).kind.is_markdown() {
            let mut j = line_start;
            while j < line_end {
                match chars[j] {
                    '\\' => j += 2, // an escape consumes the next char, so `\$` is literal
                    '$' if j + 1 < line_end && chars[j + 1] == '$' => {
                        match display.take() {
                            Some(open) => close(&mut spans, open),
                            None => display = Some(j),
                        }
                        j += 2;
                    }
                    '$' => {
                        match inline.take() {
                            // Closing never checks the guard; only an OPEN needs a non-space.
                            Some(open) => close(&mut spans, open),
                            None => {
                                if chars.get(j + 1).is_some_and(|c| !c.is_whitespace()) {
                                    inline = Some(j);
                                }
                            }
                        }
                        j += 1;
                    }
                    _ => j += 1,
                }
            }
        }
        if line_end >= n {
            break;
        }
        i = line_end + 1;
        line += 1;
    }
    // Whatever is still open at end-of-input is a span the author is mid-way through typing.
    for open in [display, inline].into_iter().flatten() {
        spans.push(MathSpan {
            start: open,
            closed: false,
        });
    }
    spans.sort_by_key(|s| s.start);
    spans
}

/// Classify the token at 0-based (`line`, `character`). A key of a citation group wins over
/// a bare xref `@k`; a front-matter key is recognized only inside the `---` body, on the key
/// token.
pub(crate) fn classify_target(text: &str, line: usize, character: usize) -> Target {
    let lines: Vec<&str> = crate::lsp_pos::lines(text).collect();
    let lt: Vec<char> = lines.get(line).copied().unwrap_or("").chars().collect();
    let n = lt.len();

    // A key of a citation group first, read by the render's own grammar (its `@` must not
    // be read as an xref). A cross-reference key in a group (`[@fig-x]`) renders as the
    // cross-reference it names, so it navigates as one.
    if let Some((key, span)) =
        taliesin_core::cite::citation_key_at(lines.get(line).copied().unwrap_or(""), character)
    {
        return if taliesin_core::cite::is_xref_anchor(&key) {
            Target::Xref {
                id: key,
                start: span.start,
                end: span.end,
            }
        } else {
            Target::Cite {
                key,
                start: span.start,
                end: span.end,
            }
        };
    }

    // Cross-reference `@id`, where `@` is not preceded by a word char, `@`, or `[`.
    let mut i = 0;
    while i < n {
        if lt[i] == '@' {
            let prev_ok = i == 0 || {
                let p = lt[i - 1];
                !is_word(p) && p != '@' && p != '['
            };
            if prev_ok {
                let id_start = i + 1;
                let mut j = id_start;
                while j < n && is_xref_id_char(lt[j]) {
                    j += 1;
                }
                if j > id_start && covers(i, j, character) {
                    return Target::Xref {
                        id: lt[id_start..j].iter().collect(),
                        start: i,
                        end: j,
                    };
                }
            }
        }
        i += 1;
    }

    // Include shortcode path.
    if let Some(t) = classify_include(&lt, character) {
        return t;
    }

    // Front-matter key.
    if let Some(t) = classify_frontmatter_key(text, &lines, line, character) {
        return t;
    }

    // A `$…$` span was classified last here until 2026-08-09, when the math hover went with
    // `math_preview.rs`. Nothing asks a position what expression encloses it any more;
    // `scan_math` survives because completion still needs to know it is inside math.
    Target::None
}

fn classify_include(lt: &[char], character: usize) -> Option<Target> {
    let n = lt.len();
    let mut i = 0;
    while i + 3 <= n {
        if lt[i] == '{' && lt[i + 1] == '{' && lt[i + 2] == '<' {
            let mut j = i + 3;
            while j < n && (lt[j] == ' ' || lt[j] == '\t') {
                j += 1;
            }
            let mut kw = String::new();
            while j < n && lt[j].is_ascii_alphabetic() {
                kw.push(lt[j]);
                j += 1;
            }
            if kw == "include" {
                let ws_start = j;
                while j < n && (lt[j] == ' ' || lt[j] == '\t') {
                    j += 1;
                }
                if j > ws_start {
                    let path_start = j;
                    while j < n && lt[j] != ' ' && lt[j] != '\t' && lt[j] != '>' {
                        j += 1;
                    }
                    if j > path_start && covers(path_start, j, character) {
                        return Some(Target::Include {
                            path: lt[path_start..j].iter().collect(),
                            start: path_start,
                            end: j,
                        });
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn classify_frontmatter_key(
    text: &str,
    lines: &[&str],
    line: usize,
    character: usize,
) -> Option<Target> {
    // A key line lies between the front matter's fences, as core's one splitter finds them.
    let class = taliesin_core::render::rendered_lines(text);
    let front = |i: usize| class.line(i).kind == taliesin_core::lines::Kind::FrontMatter;
    if line == 0 || !(front(line - 1) && front(line) && front(line + 1)) {
        return None;
    }
    let chars: Vec<char> = lines.get(line).copied().unwrap_or("").chars().collect();
    let mut k = 0;
    while k < chars.len() && (chars[k] == ' ' || chars[k] == '\t') {
        k += 1;
    }
    let indent = k;
    let key_start = k;
    while k < chars.len() && (is_word(chars[k]) || chars[k] == '-') {
        k += 1;
    }
    let key_end = k;
    if key_end > key_start
        && k < chars.len()
        && chars[k] == ':'
        && covers(indent, key_end, character)
    {
        return Some(Target::FrontmatterKey {
            key: chars[key_start..key_end].iter().collect(),
            parent: nested_parent_of(lines, line, indent),
            start: indent,
            end: key_end,
        });
    }
    None
}

/// The nearest less-indented ancestor key (a recognized nested parent) above `line`.
fn nested_parent_of(lines: &[&str], line: usize, indent: usize) -> Option<String> {
    if indent == 0 {
        return None;
    }
    for i in (0..line).rev() {
        let raw = lines[i];
        if raw.trim().is_empty() {
            continue;
        }
        let line_indent = raw.len() - raw.trim_start().len();
        if line_indent < indent {
            let trimmed = raw.trim();
            let key: String = trimmed
                .chars()
                .take_while(|c| is_word(*c) || *c == '-')
                .collect();
            let has_colon = trimmed[key.len()..].starts_with(':');
            return if has_colon && taliesin_core::vocab::nested_parents().any(|p| p == key) {
                Some(key)
            } else {
                None
            };
        }
    }
    None
}

/// Every cross-reference anchor `text` defines, in document order, as `(id, 0-based line,
/// scalar column of the id)`: what core reads as a definition, so go-to-definition, the
/// project walk and xref completion agree with the built page. That is the `{#id}` of an
/// attribute block on a markdown line (`site::scan_page_anchors`, over core's classifier: no
/// sample, comment, indented code or front matter), and the `#| label:` in the leading option
/// block of a top-level executable cell (`render::cell_label`, the render's own reading).
pub(crate) fn anchor_sites(text: &str) -> Vec<(String, u32, u32)> {
    let lines: Vec<&str> = crate::lsp_pos::lines(text).collect();
    // Where `id` sits on line `at`, as the last occurrence that is not the start of a longer
    // id: the attribute block closes a line, and a `(#id)` link may come before it.
    let column = |at: usize, id: &str| -> u32 {
        let line = lines.get(at).copied().unwrap_or("");
        line.match_indices(id)
            .filter(|(i, _)| !line[i + id.len()..].starts_with(is_xref_id_char))
            .last()
            .map_or(0, |(i, _)| line[..i].chars().count() as u32)
    };
    let mut out: Vec<(String, u32, u32)> = taliesin_core::site::scan_page_anchors(text)
        .into_iter()
        .map(|a| {
            let at = a.line.saturating_sub(1);
            let col = column(at, &format!("#{}", a.id)) + 1;
            (a.id, at as u32, col)
        })
        .collect();
    let class = taliesin_core::render::rendered_lines(text);
    for fence in class
        .fences
        .iter()
        .filter(|f| class.line(f.open).depth == 0)
    {
        let end = if fence.closed {
            fence.end
        } else {
            fence.end + 1
        }
        .min(lines.len());
        let body = lines
            .get(fence.open + 1..end)
            .unwrap_or_default()
            .join("\n");
        let Some(id) = taliesin_core::render::cell_label(&fence.info, &body)
            .filter(|id| taliesin_core::cite::is_xref_anchor(id))
        else {
            continue;
        };
        // The line of the leading option that names it.
        let Some(at) = (fence.open + 1..end)
            .map_while(|i| Some((i, taliesin_core::render::option_directive(lines[i])?)))
            .find(|(_, opt)| {
                opt.split_once(':')
                    .is_some_and(|(k, _)| k.trim() == "label")
            })
            .map(|(i, _)| i)
        else {
            continue;
        };
        out.push((id.to_string(), at as u32, column(at, id)));
    }
    out.sort_by_key(|&(_, line, col)| (line, col));
    out
}

/// The 0-based (line, col) where cross-reference `id` is DEFINED in `text` (see
/// [`anchor_sites`]); `None` when the id is not defined here.
pub(crate) fn definition_site(text: &str, id: &str) -> Option<(u32, u32)> {
    anchor_sites(text)
        .into_iter()
        .find(|(a, _, _)| a == id)
        .map(|(_, line, col)| (line, col))
}

/// The `.bib` files a citation in the buffer at `uri` resolves against: the page's own
/// `bibliography:`, in the order the render reads them, so a later file's entry wins a key
/// two files define.
pub(crate) fn bib_files(uri: &lsp_types::Url, text: &str) -> Vec<std::path::PathBuf> {
    let Some(dir) = uri
        .to_file_path()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
    else {
        return Vec::new();
    };
    taliesin_core::render::bibliography_files(text, &dir)
}

/// The entry the render cites for `key` among `files` (see [`bib_files`]): the file, its
/// text and the entry's byte range in it, read by core's `.bib` parser. The last definition
/// wins, as it does in the render: a later file over an earlier one, and within one file.
pub(crate) fn bib_entry(
    files: &[std::path::PathBuf],
    key: &str,
) -> Option<(std::path::PathBuf, String, std::ops::Range<usize>)> {
    files.iter().rev().find_map(|path| {
        let text = std::fs::read_to_string(path).ok()?;
        let (_, span) = taliesin_core::cite::entry_spans(&text)
            .into_iter()
            .rfind(|(k, _)| k == key)?;
        Some((path.clone(), text, span))
    })
}

/// Every key the bibliography stores from `files`, sorted: the keys a citation can name.
pub(crate) fn bib_keys(files: &[std::path::PathBuf]) -> std::collections::BTreeSet<String> {
    files
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .flat_map(|text| taliesin_core::cite::entry_spans(&text))
        .map(|(key, _)| key)
        .collect()
}

/// The 0-based (line, scalar column) of byte `at` in `text`, counting lines the way the
/// editor does (`lsp_pos::lines`).
pub(crate) fn line_col(text: &str, at: usize) -> (u32, u32) {
    let before = &text[..at];
    let lines = crate::lsp_pos::lines(before).count().saturating_sub(1);
    let col = crate::lsp_pos::lines(before)
        .last()
        .unwrap_or("")
        .chars()
        .count();
    (lines as u32, col as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp::{resolve_definition, resolve_hover};
    use crate::testutil::TempDir;
    use crate::testutil::lsp::{
        complete_at, definition_at, docs_of, goto_params, hover_at, hover_markdown, hover_params,
        hover_raw_at,
    };
    use lsp_types::Url;

    #[test]
    fn classifies_an_xref() {
        assert_eq!(
            classify_target("see @fig-1 here", 0, 6),
            Target::Xref {
                id: "fig-1".to_string(),
                start: 4,
                end: 10
            }
        );
    }

    #[test]
    fn citation_wins_over_xref() {
        assert_eq!(
            classify_target("text [@smith2020] more", 0, 8),
            Target::Cite {
                key: "smith2020".to_string(),
                start: 6,
                end: 16
            }
        );
    }

    #[test]
    fn an_email_local_part_is_not_an_xref() {
        assert_eq!(classify_target("mail a@b.com now", 0, 7), Target::None);
    }

    #[test]
    fn classifies_an_include_path() {
        match classify_target("{{< include intro.tmd >}}", 0, 15) {
            Target::Include { path, .. } => assert_eq!(path, "intro.tmd"),
            other => panic!("expected include, got {other:?}"),
        }
    }

    #[test]
    fn classifies_a_frontmatter_key_and_its_nested_parent() {
        assert_eq!(
            classify_target("---\ntitle: Hi\n---\n", 1, 2),
            Target::FrontmatterKey {
                key: "title".to_string(),
                parent: None,
                start: 0,
                end: 5
            }
        );
        assert_eq!(
            classify_target("---\nlisting:\n  echo: true\n---\n", 2, 3),
            Target::FrontmatterKey {
                key: "echo".to_string(),
                parent: Some("listing".to_string()),
                start: 2,
                end: 6
            }
        );
    }

    /// A key line is one inside the block core's splitter reads, a BOM before the opening
    /// fence included; the fences themselves are no key lines.
    #[test]
    fn a_frontmatter_key_is_read_inside_the_splitters_block() {
        let text = "\u{feff}---\ntitle: Hi\n---\ntitle: body\n";
        assert!(matches!(
            classify_target(text, 1, 2),
            Target::FrontmatterKey { .. }
        ));
        assert_eq!(classify_target(text, 3, 2), Target::None);
    }

    #[test]
    fn a_frontmatter_value_is_not_a_key() {
        assert_eq!(classify_target("---\ntitle: Hi\n---\n", 1, 8), Target::None);
    }

    /// Where an id is DEFINED, as core reads a definition (audit 2026-09-24, scanners #6b):
    /// the `{#id}` of an attribute block on a markdown line, or the `#| label:` in the leading
    /// option block of a top-level executable cell. The first `#id` or `label: id` anywhere
    /// in the buffer used to win, so F12 on `@fig-method` landed on a `(#fig-method)` link or
    /// on a code sample showing the syntax.
    #[test]
    fn definition_site_reads_only_what_the_page_defines() {
        let text = [
            "Read [the method](#fig-method) and @fig-method.",
            "",
            "```markdown",
            "![Method](m.png){#fig-method}",
            "#| label: fig-shown",
            "```",
            "",
            "<!-- ![Old](m.png){#fig-method} -->",
            "",
            "    ![Indented](m.png){#fig-method}",
            "",
            "![Method](m.png){#fig-method}",
            "",
            "```{python}",
            "#| echo: false",
            "#| label: fig-plot",
            "x = 1",
            "#| label: fig-late",
            "```",
            "",
            "![A plot](p.png){#fig-img}",
        ]
        .join("\n");
        assert_eq!(definition_site(&text, "fig-method"), Some((11, 18)));
        assert_eq!(definition_site(&text, "fig-plot"), Some((15, 10)));
        assert_eq!(definition_site(&text, "fig-img"), Some((20, 18)));
        assert_eq!(definition_site(&text, "fig-shown"), None, "a sample");
        assert_eq!(
            definition_site(&text, "fig-late"),
            None,
            "below the cell's code"
        );
        // Only a reference present, or only a longer id: no definition here.
        assert_eq!(definition_site("see @fig-1 only", "fig-1"), None);
        assert_eq!(definition_site("{#fig-10}", "fig-1"), None);
        assert_eq!(definition_site("{#fig-1}", "fig-1"), Some((0, 2)));
    }

    /// One fixture line for the cursor walk. `span` is the **inclusive** `[first, last]` cursor
    /// range over which `classify_target` must report `expect`; `None` means no cursor position
    /// on the line classifies as anything.
    struct Walk {
        what: &'static str,
        text: &'static str,
        line: usize,
        span: Option<(usize, usize)>,
        expect: Target,
    }

    /// Walk the cursor across **every** character of each fixture line, one past its end
    /// included, and assert the classification at each offset.
    ///
    /// The 2026-07-26 mutation round found that every *edge* of every classified span was
    /// unpinned: 31 boundary and cursor-arithmetic mutants survived across these classifiers
    /// because the tests above only ever put the cursor squarely inside a token. A span's edges
    /// are the whole contract here — one character before the `@`, the last character of a key,
    /// the closing `)` of an include — so this asserts them exhaustively rather than at the
    /// handful of offsets someone thought to write down.
    #[test]
    fn a_cursor_walk_pins_every_edge_of_every_classified_span() {
        let walks = vec![
            Walk {
                what: "xref mid-line",
                text: "see @fig-1 here",
                line: 0,
                span: Some((4, 10)),
                expect: Target::Xref {
                    id: "fig-1".to_string(),
                    start: 4,
                    end: 10,
                },
            },
            // A citation key may contain `:` and `.`; nothing above ever typed one, which is why
            // both of `is_cite_key_char`'s `||`s survived.
            Walk {
                what: "cite key containing `:` and `.`",
                text: "[@sec:intro.1] x",
                line: 0,
                span: Some((1, 13)),
                expect: Target::Cite {
                    key: "sec:intro.1".to_string(),
                    start: 1,
                    end: 13,
                },
            },
            // The key runs to the end of the line with no `]`, so the scan must stop at the line
            // end instead of reading past it.
            Walk {
                what: "unterminated cite at end of line",
                text: "see [@smith",
                line: 0,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "include path",
                text: "{{< include intro.tmd >}}",
                line: 0,
                span: Some((12, 21)),
                expect: Target::Include {
                    path: "intro.tmd".to_string(),
                    start: 12,
                    end: 21,
                },
            },
            // `include` must be followed by whitespace before a path begins.
            Walk {
                what: "include keyword with no separating space",
                text: "{{< include/x.tmd >}}",
                line: 0,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "top-level front-matter key",
                text: "---\ntitle: Hi\n---\n",
                line: 1,
                span: Some((0, 5)),
                expect: Target::FrontmatterKey {
                    key: "title".to_string(),
                    parent: None,
                    start: 0,
                    end: 5,
                },
            },
            // The span starts at the indent, not at the key, so both indent columns are inside it.
            Walk {
                what: "nested front-matter key under a recognized parent",
                text: "---\nlisting:\n  echo: true\n---\n",
                line: 2,
                span: Some((2, 6)),
                expect: Target::FrontmatterKey {
                    key: "echo".to_string(),
                    parent: Some("listing".to_string()),
                    start: 2,
                    end: 6,
                },
            },
            // Below the closing fence, a `key:` line is prose.
            Walk {
                what: "key-shaped line after the closing fence",
                text: "---\ntitle: Hi\n---\nother: x\n",
                line: 3,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "key-shaped line with no front matter at all",
                text: "other: x",
                line: 0,
                span: None,
                expect: Target::None,
            },
            // --- a well-formed construct pins a span; these pin the guards that REJECT, which a
            // weakened comparison turns into an acceptance of nonsense.
            // A trailing `[` is the last character, so the `[@` probe must not read past it.
            Walk {
                what: "cite followed by a dangling `[` at the line end",
                text: "see [@k] [",
                line: 0,
                span: Some((5, 7)),
                expect: Target::Cite {
                    key: "k".to_string(),
                    start: 5,
                    end: 7,
                },
            },
            // A stray `]` after an xref does not retroactively make it a citation: the `[` is
            // what distinguishes them, not the `@`.
            Walk {
                what: "xref with a stray closing bracket after it",
                text: "see @smith2020] more",
                line: 0,
                span: Some((4, 14)),
                expect: Target::Xref {
                    id: "smith2020".to_string(),
                    start: 4,
                    end: 14,
                },
            },
            // Empty key and empty id: a token needs at least one character to exist.
            Walk {
                what: "citation brackets with no key",
                text: "[@] x",
                line: 0,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "a bare `@` with no id after it",
                text: "see @ here",
                line: 0,
                span: None,
                expect: Target::None,
            },
            // --- the include scanner, at each point its cursor can reach the line end
            Walk {
                what: "shortcode opener and nothing else",
                text: "{{<",
                line: 0,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "include keyword ending the line",
                text: "{{< include",
                line: 0,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "include with trailing space and no path",
                text: "{{< include ",
                line: 0,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "include with no path before the closer",
                text: "{{< include >}}",
                line: 0,
                span: None,
                expect: Target::None,
            },
            // An unterminated shortcode still yields its path: the span ends at the line end.
            Walk {
                what: "include path running to the line end, unclosed",
                text: "{{< include intro.tmd",
                line: 0,
                span: Some((12, 21)),
                expect: Target::Include {
                    path: "intro.tmd".to_string(),
                    start: 12,
                    end: 21,
                },
            },
            // The opener is found by scanning the whole line, so it must still be found well
            // past the start.
            Walk {
                what: "include preceded by prose",
                text: "some text here {{< include a.tmd >}}",
                line: 0,
                span: Some((27, 32)),
                expect: Target::Include {
                    path: "a.tmd".to_string(),
                    start: 27,
                    end: 32,
                },
            },
            // All three characters of `{{<` are checked at their own offsets, and a `{` inside
            // the path is not a new opener.
            Walk {
                what: "opener with a wrong second character",
                text: "{x< include a",
                line: 0,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "opener with a wrong third character",
                text: "{{x include a",
                line: 0,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "a brace inside the include path",
                text: "{{< include a{b",
                line: 0,
                span: Some((12, 15)),
                expect: Target::Include {
                    path: "a{b".to_string(),
                    start: 12,
                    end: 15,
                },
            },
            // --- front-matter key lines whose scan reaches the end of the line
            Walk {
                what: "whitespace-only front-matter line",
                text: "---\ntitle: x\n   \n---\n",
                line: 2,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "front-matter word with no colon",
                text: "---\ntitle\n---\n",
                line: 1,
                span: None,
                expect: Target::None,
            },
            Walk {
                what: "front-matter line starting with the colon",
                text: "---\n: x\n---\n",
                line: 1,
                span: None,
                expect: Target::None,
            },
            // A sibling key at the same indent sits between the cursor and its parent: the
            // look-back must step over it, and both indents must be measured, not divided.
            Walk {
                what: "nested key with a sibling above it",
                text: "---\nlisting:\n  echo: true\n  ca: 1\n---\n",
                line: 3,
                span: Some((2, 4)),
                expect: Target::FrontmatterKey {
                    key: "ca".to_string(),
                    parent: Some("listing".to_string()),
                    start: 2,
                    end: 4,
                },
            },
            // Indented under a key that is not a recognized nested parent: having a colon is not
            // enough to be one.
            Walk {
                what: "nested key under an unrecognized parent",
                text: "---\ntitle: x\n  ca: 1\n---\n",
                line: 2,
                span: Some((2, 4)),
                expect: Target::FrontmatterKey {
                    key: "ca".to_string(),
                    parent: None,
                    start: 2,
                    end: 4,
                },
            },
        ];

        for w in &walks {
            let len = w.text.split('\n').nth(w.line).unwrap_or("").chars().count();
            for ch in 0..=len + 1 {
                let got = classify_target(w.text, w.line, ch);
                let inside = w.span.is_some_and(|(a, b)| ch >= a && ch <= b);
                let want = if inside { &w.expect } else { &Target::None };
                assert_eq!(
                    &got, want,
                    "{}: cursor at character {ch} of {:?} (line {})",
                    w.what, w.text, w.line
                );
            }
        }
    }

    /// `{{< include >}}` is navigable and every *other* shortcode is not: accepting anything
    /// else makes the first argument of `{{< video … >}}` (or any future shortcode) look like
    /// a document to open.
    #[test]
    fn only_the_include_shortcode_is_navigable() {
        match classify_target("{{< include part.tmd >}}", 0, 14) {
            Target::Include { path, .. } => assert_eq!(path, "part.tmd"),
            other => panic!("expected `include` to be a navigable include, got {other:?}"),
        }
        assert_eq!(
            classify_target("{{< video clip.mp4 >}}", 0, 12),
            Target::None
        );
    }

    /// The client counts lines the way CommonMark does, so a lone `\r` in the buffer starts a
    /// new line for it and used to start nothing for us: the position it sent read past the
    /// end of a `\n`-split shorter by every CR in the file, and go-to-definition and hover
    /// answered `None` on a token plainly under the cursor.
    #[test]
    fn a_lone_cr_does_not_hide_the_token_under_the_cursor() {
        let cr = "para one\rSee [@smith2020] here.";
        assert_eq!(
            classify_target(cr, 1, 6),
            classify_target(&cr.replace('\r', "\n"), 1, 6),
            "the terminator must not change what is under the cursor"
        );
        match classify_target(cr, 1, 6) {
            Target::Cite { key, .. } => assert_eq!(key, "smith2020"),
            other => panic!("expected the citation on the line after the CR, got {other:?}"),
        }
    }

    /// A two-page project on disk plus the open-buffer map the resolvers read, for the
    /// definition tests below. `here_text` is what the editor holds for `one.tmd`.
    fn cross_page_fixture(
        other: &str,
        here_text: &str,
    ) -> (TempDir, Url, std::collections::HashMap<Url, String>) {
        let root = TempDir::new();
        std::fs::write(root.join("_site.yml"), "title: t\n").unwrap();
        std::fs::write(root.join("two.tmd"), other).unwrap();
        let here = root.join("one.tmd");
        std::fs::write(&here, here_text).unwrap();
        let uri = Url::from_file_path(&here).unwrap();
        let mut docs = std::collections::HashMap::new();
        docs.insert(uri.clone(), here_text.to_string());
        (root, uri, docs)
    }

    #[test]
    fn go_to_definition_resolves_an_xref_defined_in_an_included_partial() {
        let (root, uri, docs) = cross_page_fixture(
            "# Two\n",
            "# One\n\n{{< include _part.tmd >}}\n\nSee @fig-part.\n",
        );
        std::fs::write(root.join("_part.tmd"), "![p](p.png){#fig-part}\n").unwrap();

        let found = resolve_definition(&docs, &goto_params(&uri, 4, 6))
            .expect("an xref the page's partial defines must resolve");
        let lsp_types::GotoDefinitionResponse::Scalar(loc) = found else {
            panic!("expected a single location");
        };
        assert!(loc.uri.to_file_path().unwrap().ends_with("_part.tmd"));
        assert_eq!(loc.range.start.line, 0);
    }

    /// A reference resolves only on its own page, so an anchor another page defines is no
    /// definition of it.
    #[test]
    fn an_xref_another_page_defines_resolves_to_nothing() {
        let (_root, uri, docs) = cross_page_fixture("![t](t.png){#fig-two}\n", "See @fig-two.\n");
        assert!(resolve_definition(&docs, &goto_params(&uri, 0, 6)).is_none());
        assert!(resolve_hover(&docs, &hover_params(&uri, 0, 6)).is_none());
    }

    #[test]
    fn goto_definition_resolves_a_same_doc_xref() {
        let uri = Url::parse("file:///tmp/tali-lsp-def.tmd").unwrap();
        let text = "# Title {#fig-1}\n\nSee @fig-1 for details.\n".to_string();
        let docs = docs_of(&uri, &text);

        // Definition at the `@fig-1` reference (line 2, char 5) → the `{#fig-1}` on line 0.
        let result = definition_at(&docs, &uri, 2, 5).expect("a definition result");
        match result {
            lsp_types::GotoDefinitionResponse::Scalar(loc) => {
                assert_eq!(loc.uri, uri);
                assert_eq!(loc.range.start, lsp_types::Position::new(0, 10));
                // The range covers the id itself — `fig-1` is columns 10..15 of
                // `# Title {#fig-1}` — so the editor highlights the anchor it jumped to and
                // nothing else. Only asserting the start left the end arithmetic unpinned.
                assert_eq!(
                    loc.range.end,
                    lsp_types::Position::new(0, 15),
                    "the range should end at the id's last character"
                );
            }
            other => panic!("expected a scalar location, got {other:?}"),
        }
    }

    // Two axes: an include whose file is on disk jumps to it, and one whose file is missing
    // resolves to nothing. The `!abs.exists()` guard is what separates them, and a test that
    // only ever asks about a file that exists cannot see it inverted.
    #[test]
    fn goto_definition_on_an_include_resolves_only_a_file_that_exists() {
        let dir = TempDir::new();
        let part = dir.join("part.tmd");
        std::fs::write(&part, "Some shared prose.\n").unwrap();
        let doc = dir.join("book.tmd");
        let text = "{{< include part.tmd >}}\n\n{{< include gone.tmd >}}\n".to_string();
        std::fs::write(&doc, &text).unwrap();
        let uri = Url::from_file_path(&doc).unwrap();
        let docs = docs_of(&uri, &text);

        // `{{< include ` is 12 characters, so char 14 is inside the path token on both lines.
        match definition_at(&docs, &uri, 0, 14) {
            Some(lsp_types::GotoDefinitionResponse::Scalar(loc)) => {
                assert_eq!(loc.uri, Url::from_file_path(&part).unwrap());
                assert_eq!(loc.range.start, lsp_types::Position::new(0, 0));
            }
            other => panic!("expected a location into part.tmd, got {other:?}"),
        }
        assert_eq!(
            definition_at(&docs, &uri, 2, 14),
            None,
            "an include of a file that is not on disk must resolve to nothing, not to a \
             location the editor then fails to open"
        );
    }

    #[test]
    fn goto_definition_resolves_a_citation_into_the_bib() {
        // Write a doc + its .bib to a temp dir so the server can resolve across files.
        let dir = TempDir::new();
        std::fs::write(
            dir.join("refs.bib"),
            "@article{smith2020,\n  title = {A Study}\n}\n",
        )
        .unwrap();
        let doc = dir.join("paper.tmd");
        let text =
            "---\nbibliography: refs.bib\n---\n\nAs shown in [@smith2020], the result holds.\n"
                .to_string();
        std::fs::write(&doc, &text).unwrap();
        let uri = Url::from_file_path(&doc).unwrap();
        let docs = docs_of(&uri, &text);

        // `[@smith2020]` sits on line 4; the key starts at char 14, so char 15 is inside it.
        let result = definition_at(&docs, &uri, 4, 15).expect("a definition result");
        match result {
            lsp_types::GotoDefinitionResponse::Scalar(loc) => {
                assert_eq!(loc.uri, Url::from_file_path(dir.join("refs.bib")).unwrap());
                assert_eq!(loc.range.start, lsp_types::Position::new(0, 0));
            }
            other => panic!("expected a scalar location into the .bib, got {other:?}"),
        }
    }

    #[test]
    fn hover_on_an_xref_shows_the_rendered_label_and_number() {
        let uri = Url::parse("file:///tmp/tali-lsp-hover-xref.tmd").unwrap();
        // A markdown image is a numbered figure (`fig 1`); a heading `{#fig-1}` would not be.
        let text = "![A scree plot](img.png){#fig-scree}\n\nSee @fig-scree here.\n".to_string();
        let docs = docs_of(&uri, &text);

        // `@fig-scree` sits on line 2 starting at char 4; char 6 is inside it.
        let h = hover_at(&docs, &uri, 2, 6);
        let md = hover_markdown(&h);
        assert!(
            md.contains("Figure 1"),
            "expected the rendered label, got {md:?}"
        );
        assert!(
            md.contains("@fig-scree"),
            "expected the id echoed, got {md:?}"
        );
    }

    #[test]
    fn hover_on_a_frontmatter_key_shows_its_docs() {
        let uri = Url::parse("file:///tmp/tali-lsp-hover-fm.tmd").unwrap();
        let text = "---\ntitle: Hello\n---\n\nBody.\n".to_string();
        let docs = docs_of(&uri, &text);

        // The `title` key is on line 1; char 2 is inside the key token.
        let h = hover_at(&docs, &uri, 1, 2);
        let md = hover_markdown(&h);
        assert!(
            md.starts_with("`title:`"),
            "expected the key header, got {md:?}"
        );
        // The documentation must be THIS key's, quoted from the vocab. A `contains("title")`
        // here was satisfied by the header alone, so a lookup returning any other key's
        // description — or an empty one, or a constant — passed unnoticed.
        let expected = taliesin_core::vocab::frontmatter_keys(None)
            .unwrap()
            .into_iter()
            .find(|(name, _)| *name == "title")
            .map(|(_, description)| description)
            .expect("the vocab documents `title:`");
        assert!(!expected.is_empty(), "the vocab entry must carry prose");
        assert!(
            md.contains(expected),
            "expected `title:`'s own documentation ({expected:?}), got {md:?}"
        );
    }

    // The reject axis for the same lookup: a key the vocab does not document gets no hover.
    // Without this, a lookup that always answers something (a constant, or "the first entry
    // that isn't this one") looks correct from the positive case alone, and would invent
    // documentation for a key that has none, which is worse than saying nothing.
    #[test]
    fn hover_on_an_undocumented_frontmatter_key_is_empty() {
        let uri = Url::parse("file:///tmp/tali-lsp-hover-fm-unknown.tmd").unwrap();
        let text = "---\nfrobnicate: Hello\n---\n\nBody.\n".to_string();
        let docs = docs_of(&uri, &text);

        let h = hover_raw_at(&docs, &uri, 1, 2);
        assert!(
            h.is_none(),
            "an undocumented key must not be handed any documentation: {h:?}"
        );
    }

    #[test]
    fn hover_on_a_citation_shows_the_bib_entry() {
        let dir = TempDir::new();
        std::fs::write(
            dir.join("refs.bib"),
            "@article{smith2020,\n  title = {A {Deep} Study}\n}\n",
        )
        .unwrap();
        let doc = dir.join("paper.tmd");
        let text =
            "---\nbibliography: refs.bib\n---\n\nAs shown in [@smith2020], it holds.\n".to_string();
        std::fs::write(&doc, &text).unwrap();
        let uri = Url::from_file_path(&doc).unwrap();
        let docs = docs_of(&uri, &text);

        // `[@smith2020]` on line 4; the key starts at char 14, so char 15 is inside it.
        let h = hover_at(&docs, &uri, 4, 15);
        let md = hover_markdown(&h);
        assert!(
            md.contains("```bibtex"),
            "expected a bibtex code block, got {md:?}"
        );
        assert!(
            md.contains("@article{smith2020,") && md.contains("A {Deep} Study"),
            "expected the brace-balanced entry, got {md:?}"
        );
    }

    /// Hover, go-to-definition and key completion read a citation with the render's own group
    /// grammar and the `.bib` with its own parser (audit 2026-09-24, bibtex #11). A scanner of
    /// their own resolved 2 of 11 real shapes: it wanted `[@` and `]` hard against the key,
    /// knew no `/`, `+` or non-ASCII key character, never found a paren-delimited entry, and
    /// offered keys the bibliography does not store.
    #[test]
    fn every_citation_shape_the_render_cites_resolves_in_the_editor() {
        let dir = TempDir::new();
        let entries = [
            ("a1", "@misc{a1, title={First}}"),
            ("b1", "@misc{b1, title={Second}}"),
            ("knuth:1984", "@misc{knuth:1984, title={Colon}}"),
            (
                "DBLP:journals/corr/abs-1706-03762",
                "@misc{DBLP:journals/corr/abs-1706-03762, title={Dblp}}",
            ),
            (
                "10.1145/3292500.3330701",
                "@misc{10.1145/3292500.3330701, title={Doi}}",
            ),
            ("doe+roe", "@misc{doe+roe, title={Plus}}"),
            ("müller2020", "@misc{müller2020, title={Umlaut}}"),
            ("paren1", "@book(paren1, title = \"Paren\")"),
        ];
        let mut bib: Vec<&str> = entries.iter().map(|(_, e)| *e).collect();
        // Two keys no citation can name: the bibliography skips them, so must completion.
        bib.push("@misc{smith&jones2020, title={Amp}}");
        bib.push("@misc{end.dot., title={Dot}}");
        std::fs::write(dir.join("refs.bib"), bib.join("\n") + "\n").unwrap();
        let lines = [
            "A [@a1, p. 3] and [@a1; @b1] and [-@knuth:1984].",
            "B [@DBLP:journals/corr/abs-1706-03762] [@10.1145/3292500.3330701].",
            "C [@doe+roe] [@müller2020] [@paren1] [@knuth:1984: a note].",
            "See [@",
        ];
        let doc = dir.join("paper.tmd");
        let text = format!("---\nbibliography: refs.bib\n---\n\n{}\n", lines.join("\n"));
        std::fs::write(&doc, &text).unwrap();
        let uri = Url::from_file_path(&doc).unwrap();
        let docs = docs_of(&uri, &text);

        // (line of `lines`, the `@key` to put the cursor inside, the key it names)
        let probes = [
            (0, "@a1,", "a1"),
            (0, "@b1]", "b1"),
            (0, "@knuth:1984]", "knuth:1984"),
            (1, "@DBLP", "DBLP:journals/corr/abs-1706-03762"),
            (1, "@10.1145", "10.1145/3292500.3330701"),
            (2, "@doe+roe", "doe+roe"),
            (2, "@müller2020", "müller2020"),
            (2, "@paren1", "paren1"),
            (2, "@knuth:1984:", "knuth:1984"),
        ];
        for (row, needle, key) in probes {
            let line = lines[row];
            let col = line[..line.find(needle).unwrap()].chars().count() as u32 + 2;
            let at = row as u32 + 4;
            let entry_line = entries.iter().position(|(k, _)| *k == key).unwrap() as u32;
            let entry = entries[entry_line as usize].1;
            let hover = hover_raw_at(&docs, &uri, at, col)
                .unwrap_or_else(|| panic!("no hover on {needle} ({key})"));
            assert!(
                hover_markdown(&hover).contains(entry),
                "{needle}: hover shows {:?}, not {entry:?}",
                hover_markdown(&hover)
            );
            match definition_at(&docs, &uri, at, col) {
                Some(lsp_types::GotoDefinitionResponse::Scalar(loc)) => {
                    assert_eq!(loc.uri, Url::from_file_path(dir.join("refs.bib")).unwrap());
                    assert_eq!(loc.range.start.line, entry_line, "{needle}");
                }
                other => panic!("{needle}: expected the entry's location, got {other:?}"),
            }
        }

        let items = complete_at(&docs, &uri, 7, 6);
        let mut got: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        got.sort_unstable();
        let mut want: Vec<&str> = entries.iter().map(|(k, _)| *k).collect();
        want.sort_unstable();
        assert_eq!(
            got, want,
            "completion offers exactly the keys a citation can name"
        );
    }

    /// The editor searches the `.bib` files the render reads (audit 2026-09-24, bibtex #10),
    /// whichever YAML spelling the page uses. It read only a line scan of the page's front
    /// matter, so a flow list (`[a.bib, b.bib]`) was read as one path and its keys got no
    /// hover, no go-to-definition and no key completion.
    #[test]
    fn citations_resolve_against_every_file_of_a_flow_list_bibliography() {
        let dir = TempDir::new();
        std::fs::create_dir_all(dir.join("posts")).unwrap();
        std::fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
        std::fs::write(dir.join("posts/a.bib"), "@misc{own1, title={Own A}}\n").unwrap();
        std::fs::write(dir.join("posts/b.bib"), "@misc{own2, title={Own B}}\n").unwrap();
        let doc = dir.join("posts/post.tmd");
        let text = "---\ntitle: P\nbibliography: [a.bib, b.bib]\n---\n\n\
                    [@own1] [@own2]\n\nSee [@\n"
            .to_string();
        std::fs::write(&doc, &text).unwrap();
        let uri = Url::from_file_path(&doc).unwrap();
        let docs = docs_of(&uri, &text);

        for (col, file, entry) in [
            (3, "posts/a.bib", "@misc{own1"),
            (11, "posts/b.bib", "@misc{own2"),
        ] {
            let md = hover_raw_at(&docs, &uri, 5, col)
                .map(|h| hover_markdown(&h))
                .unwrap_or_default();
            assert!(md.contains(entry), "hover at column {col}: {md:?}");
            match definition_at(&docs, &uri, 5, col) {
                Some(lsp_types::GotoDefinitionResponse::Scalar(loc)) => {
                    assert_eq!(loc.uri, Url::from_file_path(dir.join(file)).unwrap())
                }
                other => panic!("definition at column {col}: {other:?}"),
            }
        }
        let items = complete_at(&docs, &uri, 7, 6);
        let mut got: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        got.sort_unstable();
        assert_eq!(got, ["own1", "own2"]);
    }
}
