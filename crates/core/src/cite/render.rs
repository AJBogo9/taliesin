//! Citation + cross-reference HTML processing: walk block HTML, rewrite `[@key]`
//! citation groups and `@fig-`/`@tbl-`/… cross-references, and append a References
//! section. Transforms only plain-text runs (never tags/code/math), so block
//! sourcepos is untouched.

use super::Bibliography;
use crate::render::sourcepos_start_line;
use crate::render::{Block, Severity, Warning, escape_attr as esc};
use std::collections::HashMap;

/// Cross-reference kind prefixes -> display label, in canonical order. The single source
/// of truth for `xref_label` (the lookup), the editor `vocab` dump and the offered
/// completions alike, so none of them can drift. The parallel bare-prefix list in
/// `site::xref::is_ref_anchor` is guarded against this one by a unit test there.
///
/// **Every prefix here is one an author can define a target for**, which is what makes the
/// three uses one list. It held twelve until 2026-08-18: seven named the theorem
/// environments retired on 2026-08-03 and 2026-08-08, kept afterwards so a `@thm-a` left
/// behind by a migration would resolve far enough to draw the ordinary
/// broken-cross-reference error instead of passing through as literal text. That is a
/// backwards-compatibility argument and the author ruled it void, so they went.
///
/// The consequence is deliberate and was measured before the cut: `@thm-a` now renders as
/// literal text and reports nothing, which is exactly what `@figg-scree` (a typo) and
/// `@Fig-scree` (wrong case) already did. **An unknown prefix is silent, always** — the
/// seven were papering over that general gap for seven names. Closing it properly is not
/// available: `parse_xref` cannot tell `@rust-lang` in ordinary prose from a misspelled
/// cross-reference, so a blanket diagnostic false-fires on writing, and the tool's usual
/// did-you-mean answer misfires here too (`thm` is exactly edit distance 2 from `tbl`).
/// Silence for an unknown prefix beats a diagnostic that cries wolf on prose.
///
/// `sec` went on 2026-12-04 at zero use. A heading's `{#sec-x}` is a plain id now, linked
/// as `[text](#sec-x)`, and `@sec-x` is literal text like any other unknown prefix.
pub(crate) const XREF_LABELS: &[(&str, &str)] = &[
    ("fig", "Figure"),
    ("tbl", "Table"),
    ("eq", "Equation"),
    ("lst", "Listing"),
];

/// Cross-reference kind prefixes -> display label.
fn xref_label(prefix: &str) -> Option<&'static str> {
    XREF_LABELS
        .iter()
        .find(|(p, _)| *p == prefix)
        .map(|(_, l)| *l)
}

/// Whether `id` is a cross-reference anchor (`fig-…`, `tbl-…`, …) that `@ref`
/// resolves — its prefix before the first `-` is a known xref kind. Shares
/// [`XREF_LABELS`] so it can't drift from the label lookup.
pub fn is_xref_anchor(id: &str) -> bool {
    id.split_once('-')
        .is_some_and(|(prefix, _)| xref_label(prefix).is_some())
}

/// Resolve citations + cross-references across `blocks`, appending a References
/// block when citations were found and the bibliography could format them.
/// `xrefs` maps a cross-reference anchor (e.g. `fig-scree`) to its resolved
/// number, so `@fig-scree` renders as a linked "Figure 3".
/// Returns one warning per citation key not in the (non-empty) bibliography, for
/// the dev server's diagnostics. Empty when every citation resolves (or there's no
/// bibliography at all, in which case the missing-file case is reported elsewhere).
///
/// It used to report the **mirror** of that check too — an entry the page declared and
/// never cited — which is why it took a `bib_line` to locate a `.bib`-scoped finding that
/// has no position in the `.tmd`. That lint was cut on 2026-08-20; every warning left here
/// locates itself at the citation the author actually wrote, so the parameter went with it.
/// (`render::load_bibliography` still takes one: a missing file or a duplicate key really
/// does belong on the `bibliography:` line.)
pub fn process(
    blocks: &mut Vec<Block>,
    bib: &Bibliography,
    xrefs: &HashMap<String, String>,
    src: Option<&str>,
) -> Vec<Warning> {
    let mut order: Vec<String> = Vec::new();
    let mut number: HashMap<String, usize> = HashMap::new();
    // Track the block location where each cite key is first seen, for located warnings.
    // (file, line) pair per key; the RefCell lets the closure capture it alongside order/number.
    // `(file, start line, end line)`: the end line so a precise span can be found in a
    // paragraph whose citation is not on the block's first line.
    type KeyLoc = (Option<String>, Option<u32>, Option<u32>);
    type KeyLocMap = HashMap<String, KeyLoc>;
    let key_loc: std::cell::RefCell<KeyLocMap> = std::cell::RefCell::new(HashMap::new());
    let cur_loc: std::cell::RefCell<KeyLoc> = std::cell::RefCell::new((None, None, None));
    let mut cite_key = |key: &str| -> usize {
        let n = *number.entry(key.to_string()).or_insert_with(|| {
            order.push(key.to_string());
            order.len()
        });
        // Record the block location the first time this key appears.
        key_loc
            .borrow_mut()
            .entry(key.to_string())
            .or_insert_with(|| cur_loc.borrow().clone());
        n
    };
    // A `@key` the bibliography holds but the text left bare, once per key per block.
    let bare: std::cell::RefCell<Vec<(String, KeyLoc)>> = std::cell::RefCell::new(Vec::new());
    let mut bare_key = |key: &str| -> bool {
        if !bib.contains(key) {
            return false;
        }
        let loc = cur_loc.borrow().clone();
        let mut bare = bare.borrow_mut();
        if !bare.iter().any(|(k, l)| k == key && *l == loc) {
            bare.push((key.to_string(), loc));
        }
        true
    };

    for b in blocks.iter_mut() {
        *cur_loc.borrow_mut() = (
            b.source_file.clone(),
            sourcepos_start_line(&b.sourcepos),
            super::sourcepos_end_line(&b.sourcepos),
        );
        b.html = transform_html(
            &b.html,
            &mut cite_key,
            &mut bare_key,
            xrefs,
            CiteMode::Resolve,
        );
    }
    let key_loc = key_loc.into_inner();

    let mut warnings: Vec<Warning> = Vec::new();
    for (key, (file, line, end)) in bare.into_inner() {
        warnings.push(bare_key_warning(&key, file, line, end, src));
    }

    if order.is_empty() {
        return warnings;
    }
    // If the author already wrote a `# References` / `# Bibliography` heading, render
    // the reference list under it instead of emitting a second "References" heading,
    // and, since that heading is where they asked for the list, put the list THERE
    // rather than at the end of the document (see the insert below). The FIRST such
    // heading wins: a second one is a duplicate the author can see and fix, and
    // silently preferring a later one would be no more principled.
    let manual_heading = blocks
        .iter()
        .position(|b| is_manual_references_heading(&b.html));
    let mut list =
        String::from("<section class=\"tali-references\" data-block-id=\"tali-references\">");
    if manual_heading.is_none() {
        list.push_str("<h2>References</h2>");
    }
    for (idx, key) in order.iter().enumerate() {
        let formatted = match bib.format(key) {
            Some(f) => f,
            None => {
                // A cited key with no entry is a broken citation — but only flag it
                // when a bibliography exists (else every cite would warn before one
                // is set up; the missing-file case is its own warning).
                if !bib.is_empty() {
                    let (file, line, end) = key_loc.get(key).cloned().unwrap_or((None, None, None));
                    // A near-miss key is the commonest way an author breaks a citation:
                    // point at the entry they meant instead of only naming the one they
                    // typed. The bibliography is in scope here, so no plumbing is needed.
                    let near =
                        crate::suggest::closest_of_min_len(key, bib.keys(), super::MIN_FUZZY_LEN);
                    let w = match near {
                        Some(near) => Warning::new(format!("broken citation: @{key}"))
                            .did_you_mean(Some(&format!("@{near}"))),
                        None => Warning::new(format!(
                            "broken citation: @{key} (not in the bibliography)"
                        )),
                    };
                    // The exact `@key`, not the whole line (see `cite::token_span`). Only
                    // for the primary document: a block from an included file numbers its
                    // lines in a file `src` is not.
                    warnings.push(match (line, file.is_none(), src) {
                        (Some(l), true, Some(s)) => {
                            match super::token_span(
                                s,
                                l,
                                end.unwrap_or(l),
                                &format!("@{key}"),
                                super::Token::CiteKey,
                            ) {
                                Some((tl, col, end_col)) => w.at(None, tl).span(col, end_col),
                                None => w.at(None, l),
                            }
                        }
                        (Some(l), _, _) => w.at(file, l),
                        (None, _, _) => w,
                    });
                }
                format!("<code>{}</code>", esc(key))
            }
        };
        list.push_str(&format!(
            "<div id=\"ref-{}\" class=\"csl-entry\">[{}] {}</div>",
            esc(key),
            idx + 1,
            formatted
        ));
    }
    list.push_str("</section>");
    // A GATHERED block: it lists entries cited from lines scattered all over the
    // document, so it has no single honest source range. The empty sourcepos is that
    // claim, and client.js `locatable()` reads it as "not click-to-source" rather than
    // guessing. Do NOT fill it in to make the list clickable: an entry's real position
    // is its `.bib` record, not the `.tmd`, and the `[@key]` citation site is one of
    // several, so any value here would be a guess wearing navigation's clothes.
    let block = Block {
        id: "tali-references".to_string(),
        sourcepos: String::new(),
        source_file: None,
        html: list,
        cell: None,
        nested: Vec::new(),
    };
    // Land the list under the author's own `# References` heading when they wrote one.
    // Appending unconditionally was right by luck while every document ended with that
    // heading, and wrong the moment one kept going: an appendix after `# References`
    // pushed the list past it, orphaning the heading and filing the references under
    // the appendix. With no manual heading there is nothing to anchor to, so the
    // implicit "at the end, under an auto <h2>" placement stands unchanged.
    match manual_heading {
        Some(i) => blocks.insert(i + 1, block),
        None => blocks.push(block),
    }
    warnings
}

/// A bare `@key` that names a bibliography entry but shipped as literal text.
///
/// Only the bracketed `[@key]` is a citation (Pandoc's bare form is declined; see
/// `notes/DO-NOT-REBUILD.md`), so a bare one falls through to text, and nothing else would
/// say so: a document whose every citation is bare renders an empty reference list. That is
/// how `corpus/tech-blog/posts/a-star` once shipped. It is found here, by the walk that
/// already knows what prose is (a text run outside tags, code, `<pre>`, scripts and math),
/// so a key in an `alt` attribute, a nested code block or a comment is never read as one.
/// The check that did this before substring-scanned the finished HTML and failed the gate
/// on a correct citation in a figure caption (audit 2026-09-24 G4).
///
/// Gated on bibliography membership, which is what makes the rule safe: `@media`,
/// `@types/node` and addresses are never keys. Located to the line holding the key, but
/// never given a column span, so the offered `[@key]` stays a hint and not a one-click
/// fix: inside a bracket that is not a citation group it would nest one in another.
fn bare_key_warning(
    key: &str,
    file: Option<String>,
    line: Option<u32>,
    end: Option<u32>,
    src: Option<&str>,
) -> Warning {
    let w = Warning::new(format!(
        "`@{key}` is not a citation, so it renders as literal text"
    ))
    .did_you_mean(Some(&format!("[@{key}]")))
    .severity(Severity::Error);
    match (line, file.is_none(), src) {
        (Some(l), true, Some(s)) => {
            let at = super::token_span(
                s,
                l,
                end.unwrap_or(l),
                &format!("@{key}"),
                super::Token::CiteKey,
            );
            w.at(None, at.map_or(l, |(tl, _, _)| tl))
        }
        (Some(l), _, _) => w.at(file, l),
        (None, _, _) => w,
    }
}

/// Whether a block is a manual heading (`<h1>`…`<h6>`) whose visible text is exactly
/// "References" or "Bibliography" (case-insensitive). Such a heading means the author
/// is placing the reference list themselves, so the auto section drops its own
/// `<h2>References</h2>` to avoid a duplicate heading. Matches only a heading block
/// (not, say, a paragraph that merely mentions "references").
fn is_manual_references_heading(html: &str) -> bool {
    let t = html.trim_start();
    // Must open with an <h1>..<h6> tag.
    let bytes = t.as_bytes();
    if bytes.len() < 4
        || bytes[0] != b'<'
        || (bytes[1] | 0x20) != b'h'
        || !bytes[2].is_ascii_digit()
    {
        return false;
    }
    // Strip every tag, leaving the text content; then compare case-insensitively.
    let mut text = String::new();
    let mut in_tag = false;
    for c in t.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = text.trim().to_ascii_lowercase();
    text == "references" || text == "bibliography"
}

/// Link the bare `@fig-…`/`@tbl-…` cross-references in an HTML fragment that is produced
/// *after* [`process`] has already walked the document's blocks: an executed cell's
/// caption, which the server builds only once the kernel returns. Every anchor becomes a
/// `data-tali-xref` marker (no registry is passed), which [`resolve_xref_markers`] then
/// turns into the numbered link, so a caption reference reads exactly like the same
/// reference in prose.
///
/// Citations are deliberately left alone: numbering one now would have to append to a
/// References list that was built before this fragment existed, so `[@key]` in a caption
/// stays literal rather than silently claiming a number nothing lists.
pub fn link_xrefs_in_fragment(html: &str) -> String {
    let empty = HashMap::new();
    transform_html(html, &mut |_| 0, &mut |_| false, &empty, CiteMode::Skip)
}

/// Resolve the `data-tali-xref` markers in `blocks` against the page's own registry
/// (`RenderedDoc::xref_numbers`): each marker whose anchor the page defines becomes the link
/// `cite` would have written in prose ("Table&nbsp;2"). A marker the page does not define is
/// left for [`super::validate_xrefs`] to report. Run after the cells, whose captions are
/// built once the kernel returns ([`link_xrefs_in_fragment`]).
///
/// A marker is an `<a>` ELEMENT carrying the attribute, found through the one tag walker,
/// and its span ends at its own `</a>` (the label inside is plain text).
pub fn resolve_xref_markers(blocks: &mut [Block], xrefs: &HashMap<String, String>) {
    for b in blocks.iter_mut() {
        if !b.html.contains("data-tali-xref=\"") {
            continue;
        }
        let html = &b.html;
        let mut out = String::with_capacity(html.len());
        let mut pos = 0;
        for tag in crate::render::tags(html) {
            if tag.at < pos || !tag.name.eq_ignore_ascii_case("a") {
                continue;
            }
            let Some(anchor) = crate::render::attr_value(&tag, "data-tali-xref") else {
                continue;
            };
            if !xrefs.contains_key(anchor.as_ref()) {
                continue;
            }
            let open_end = tag.at + tag.text.len();
            let Some(close) = html[open_end..].find("</a>") else {
                break;
            };
            out.push_str(&html[pos..tag.at]);
            out.push_str(&xref_anchor_link(
                &anchor,
                &html[open_end..open_end + close],
                xrefs,
            ));
            pos = open_end + close + "</a>".len();
        }
        out.push_str(&html[pos..]);
        b.html = out;
    }
}

/// Whether [`transform_html`] may rewrite `[@key]` citation groups. A fragment
/// transformed after the References block exists must not (see
/// [`link_xrefs_in_fragment`]).
#[derive(Clone, Copy, PartialEq)]
enum CiteMode {
    Resolve,
    Skip,
}

/// Walk HTML, transforming only plain-text runs (never inside tags or inside
/// `pre`/`code`/`script`/`style`/`annotation` elements).
///
/// `bare_key` is offered each bare `@word` in prose that is not a cross-reference, and
/// answers whether it named a bibliography entry (and recorded it).
fn transform_html(
    html: &str,
    cite_key: &mut impl FnMut(&str) -> usize,
    bare_key: &mut impl FnMut(&str) -> bool,
    xrefs: &HashMap<String, String>,
    cites: CiteMode,
) -> String {
    const SKIP: [&str; 5] = ["pre", "code", "script", "style", "annotation"];
    let mut out = String::with_capacity(html.len());
    let mut skip_depth = 0usize;
    let mut rest = html;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            // Quote-aware, because an attribute value may hold a `>` (`alt="a > b"`, a
            // KaTeX `title`). A bare `find('>')` ended the tag there, so the rest of the
            // real tag was handed to `rewrite_text` as prose — and a `[@key]` or `@fig-x`
            // sitting in an attribute value was rewritten into markup inside markup.
            let end = crate::render::tag_end(rest).map_or(rest.len(), |e| e + 1);
            let tag = &rest[..end];
            let name = tag_name(tag);
            if SKIP.iter().any(|s| name.eq_ignore_ascii_case(s)) {
                if tag.starts_with("</") {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if !tag.ends_with("/>") {
                    skip_depth += 1;
                }
            }
            out.push_str(tag);
            rest = &rest[end..];
        } else {
            let mut end = rest.find('<').unwrap_or(rest.len());
            if skip_depth == 0 && cites == CiteMode::Resolve {
                end = group_end(rest, end);
            }
            let text = &rest[..end];
            if skip_depth == 0 {
                out.push_str(&rewrite_run(text, cite_key, bare_key, xrefs, cites));
            } else {
                out.push_str(text);
            }
            rest = &rest[end..];
        }
    }
    out
}

/// A tag's element name (`em` for `<em>` and `</em>`). Borrowed, not collected: this runs
/// once per tag of every page, and the name is only ever compared.
fn tag_name(tag: &str) -> &str {
    let after = tag.trim_start_matches(['<', '/']);
    let len = after
        .as_bytes()
        .iter()
        .position(|b| !b.is_ascii_alphanumeric())
        .unwrap_or(after.len());
    &after[..len]
}

/// The inline elements a citation group reads across, so its locator can carry markup
/// (`[@k, *p. 5*]`). Anything else (a link, code, math, a line break) ends the group's run.
const PHRASING: [&str; 13] = [
    "em", "strong", "i", "b", "u", "s", "del", "ins", "mark", "sub", "sup", "span", "small",
];

/// Stands in for each tag of a run [`group_end`] extended while [`rewrite_text`] reads it,
/// so the group reads as one string and no tag is taken for prose.
const TAG_MARK: char = '\u{FFFC}';

/// Where the text run at the head of `html` ends for the citation scan: at `end`, its first
/// `<`, unless it leaves a citation group open (its last `[` has an `@` after it and no `]`).
/// Then the group is read on across [`PHRASING`] tags to the end of the text run that holds
/// its `]`, and on again if that run leaves another group open. The editor reads a group from
/// the source, where emphasis does not split it, so this is what makes the two agree.
fn group_end(html: &str, end: usize) -> usize {
    let (mut from, mut to) = (0, end);
    loop {
        let run = &html[from..to];
        match run.rfind('[') {
            Some(o) if !run[o..].contains(']') && run[o..].contains('@') => {}
            _ => break,
        }
        let mut at = to;
        let closed = loop {
            let Some(len) = html[at..]
                .starts_with('<')
                .then(|| crate::render::tag_end(&html[at..]))
                .flatten()
            else {
                break None;
            };
            let tag = &html[at..=at + len];
            if !PHRASING
                .iter()
                .any(|p| tag_name(tag).eq_ignore_ascii_case(p))
            {
                break None;
            }
            at += len + 1;
            let run_end = html[at..].find('<').map_or(html.len(), |i| at + i);
            if html[at..run_end].contains(']') {
                break Some(run_end);
            }
            at = run_end;
        };
        match closed {
            Some(run_end) => (from, to) = (to, run_end),
            None => break,
        }
    }
    // An author's own U+FFFC would be taken for a tag's place: read that run unextended.
    if to > end && html[..to].contains(TAG_MARK) {
        return end;
    }
    to
}

/// [`rewrite_text`] over a run [`group_end`] may have extended across tags: each tag is read
/// as one [`TAG_MARK`] and put back where it stood.
fn rewrite_run(
    run: &str,
    cite_key: &mut impl FnMut(&str) -> usize,
    bare_key: &mut impl FnMut(&str) -> bool,
    xrefs: &HashMap<String, String>,
    cites: CiteMode,
) -> String {
    if !run.contains('<') {
        return rewrite_text(run, cite_key, bare_key, xrefs, cites);
    }
    let mut tags = Vec::new();
    let mut text = String::with_capacity(run.len());
    let mut rest = run;
    while let Some(lt) = rest.find('<') {
        text.push_str(&rest[..lt]);
        let len = crate::render::tag_end(&rest[lt..]).map_or(rest.len() - lt, |e| e + 1);
        tags.push(&rest[lt..lt + len]);
        text.push(TAG_MARK);
        rest = &rest[lt + len..];
    }
    text.push_str(rest);
    let mut tags = tags.into_iter();
    let mut out = String::with_capacity(run.len());
    for c in rewrite_text(&text, cite_key, bare_key, xrefs, cites).chars() {
        match c {
            TAG_MARK => out.push_str(tags.next().unwrap_or_default()),
            c => out.push(c),
        }
    }
    out
}

/// Rewrite citations and cross-references within a plain-text run.
fn rewrite_text(
    text: &str,
    cite_key: &mut impl FnMut(&str) -> usize,
    bare_key: &mut impl FnMut(&str) -> bool,
    xrefs: &HashMap<String, String>,
    cites: CiteMode,
) -> String {
    // Neither marker present is the overwhelmingly common case for a text run, and the
    // `Vec<char>` below is the only allocation in the pass. Checked before paying for it.
    if !text.contains(['[', '@']) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    // Once a scan from some `[` finds no `]` to its right, no later `[` can either
    // (the remaining text only shrinks), so stop re-scanning to the end. Without
    // this, a run of N unmatched `[` is O(N^2) (one full scan per `[`).
    let mut no_close = false;
    while i < chars.len() {
        if chars[i] == '[' && !no_close && cites == CiteMode::Resolve {
            match chars[i + 1..].iter().position(|&c| c == ']') {
                Some(close) => {
                    let inner = &chars[i + 1..i + 1 + close];
                    if inner.contains(&'@') {
                        let inner: String = inner.iter().collect();
                        // Not a citation group: the `[` is text, and the scan goes on
                        // inside it (a bare `@fig-x` there still links).
                        if let Some(group) = render_citation_group(&inner, cite_key, xrefs) {
                            out.push_str(&group);
                            i += close + 2;
                            continue;
                        }
                    }
                }
                None => no_close = true,
            }
        } else if chars[i] == '@' && at_word_boundary(&chars, i) {
            if let Some((label, anchor, len)) = parse_xref(&chars[i..]) {
                // A locally-resolved number renders "Figure&nbsp;3". An anchor not in
                // this document's registry gets a `data-tali-xref` marker, which the
                // validator reports, and degrades to a bare-label link.
                out.push_str(&xref_anchor_link(&anchor, label, xrefs));
                i += len;
                continue;
            }
            if cites == CiteMode::Resolve {
                // The sentence-final `@key.` is the commonest way to write a bare citation,
                // and its period is not part of the key (`key_prefix`).
                let run: String = chars[i + 1..]
                    .iter()
                    .take_while(|&&c| is_cite_key_char(c))
                    .collect();
                let key = super::key_prefix(&run);
                if !key.is_empty() {
                    bare_key(key);
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

use super::is_cite_key_char;

/// The citation key under char column `col` of a source line, read by the render's own
/// grammar ([`group_items`], and the same bracket scan as [`rewrite_text`]): the key and the
/// char range of its `@key`, which a cursor just past the key still counts as inside. `None`
/// off a key, and for a bracket that is not a citation group. For the editor's hover and
/// go-to-definition, so a key they resolve is a key the page cites.
pub fn citation_key_at(line: &str, col: usize) -> Option<(String, std::ops::Range<usize>)> {
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        // No `]` to the right: no later `[` can close either.
        let close = after.find(']')?;
        let inner = &after[..close];
        let Some(items) = inner.contains('@').then(|| group_items(inner)).flatten() else {
            // Not a group: the `[` is text, and the scan goes on inside it.
            rest = after;
            continue;
        };
        let base = line.len() - after.len();
        for (key, _) in items {
            let chars = |to: usize| line[..to].chars().count();
            // The `@` is the one byte before the key.
            let (start, end) = (chars(base + key.start - 1), chars(base + key.end));
            if (start..=end).contains(&col) {
                return Some((inner[key].to_string(), start..end));
            }
        }
        rest = &after[close + 1..];
    }
    None
}

/// A cross-reference link to `anchor`, labelled by kind. A locally-resolved number
/// renders "Figure&nbsp;3"; an anchor unknown to this document's registry emits a
/// `data-tali-xref` marker (which [`super::validate_xrefs`] reports) and degrades to a
/// bare-label link. Shared by the bracketed (`[@fig-x]`) and bare (`@fig-x`) paths.
fn xref_anchor_link(anchor: &str, label: &str, xrefs: &HashMap<String, String>) -> String {
    let (text, marker) = match xrefs.get(anchor) {
        // A registered anchor with no number (an unnumbered theorem) resolves to a bare
        // label, not a broken-ref marker; a numbered one renders "Figure&nbsp;3".
        Some(n) if n.is_empty() => (label.to_string(), String::new()),
        Some(n) => (format!("{label}&nbsp;{n}"), String::new()),
        None => (
            label.to_string(),
            format!(" data-tali-xref=\"{}\"", esc(anchor)),
        ),
    };
    format!(
        "<a href=\"#{}\" class=\"tali-xref\"{marker}>{text}</a>",
        esc(anchor)
    )
}

/// If `key` is a cross-reference key (`fig-x`, `tbl-x`, …), render it as a cross-ref
/// link (so `[@fig-x]` is a cross-ref, not a citation). `None` for ordinary keys.
fn xref_link(key: &str, xrefs: &HashMap<String, String>) -> Option<String> {
    let (prefix, ident) = key.split_once('-')?;
    let label = xref_label(prefix)?;
    if ident.is_empty() {
        return None;
    }
    Some(xref_anchor_link(key, label, xrefs))
}

/// Whether a bare `@` at `chars[i]` begins a word (so `@fig-x` is an xref, but the
/// `@` in `bob@rem-server.com` or an `@handle` glued to a word/`.`/`-`/`_`/`/` is not).
/// The char immediately before must be start-of-string or whitespace/opening
/// punctuation — never alphanumeric or `.` `-` `_` `/` (which are token-internal, and
/// `-`/`_`/`/` are also valid cross-reference-anchor chars). Mirrors the bracketed
/// path, where the `[` already provides the boundary.
fn at_word_boundary(chars: &[char], i: usize) -> bool {
    match i.checked_sub(1).map(|p| chars[p]) {
        None => true,
        Some(c) => !(c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '/')),
    }
}

/// `@fig-x` -> ("Figure", "fig-x", consumed_len).
fn parse_xref(chars: &[char]) -> Option<(&'static str, String, usize)> {
    // chars[0] == '@'
    let rest: String = chars[1..].iter().collect();
    let prefix: String = rest
        .chars()
        .take_while(|c| c.is_ascii_lowercase())
        .collect();
    let label = xref_label(&prefix)?;
    let after = &rest[prefix.len()..];
    if !after.starts_with('-') {
        return None;
    }
    let ident: String = after[1..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if ident.is_empty() {
        return None;
    }
    let anchor = format!("{prefix}-{ident}");
    let consumed = 1 + prefix.len() + 1 + ident.len();
    Some((label, anchor, consumed))
}

/// Render `@a; @b, p. 5` style citation group content into `[1, 2, p. 5]`. A
/// cross-reference key inside the brackets (`[@fig-x]`) renders as a cross-ref link,
/// not a citation.
///
/// `None` unless EVERY item starts with `@` and a key (after an optional `-`): the
/// bracket is then text. The `@` used to be found anywhere in an item and the text before
/// it discarded, so `[see @a]` lost "see", `[x < y @a]` became "[1]" and
/// `[bob@example.com]` cited `example.com`, all silently.
///
/// `inner` is escaped HTML, as the text run it came from. It is decoded before it is
/// parsed and escaped once on the way out: split as it was, the `;` of an `&amp;` split
/// the group, and the text was escaped a second time.
fn render_citation_group(
    inner: &str,
    cite_key: &mut impl FnMut(&str) -> usize,
    xrefs: &HashMap<String, String>,
) -> Option<String> {
    let inner = crate::render::unescape_html(inner);
    // Every item is read before any is numbered, so a bracket that turns out not to be a
    // group has registered nothing.
    let items = group_items(&inner)?;
    let mut rendered: Vec<String> = Vec::new();
    for (key, locator) in items {
        let key = &inner[key];
        // A cross-reference key (`fig-`, `tbl-`, …) is a cross-ref, not a citation.
        if let Some(link) = xref_link(key, xrefs) {
            rendered.push(link);
            continue;
        }
        let n = cite_key(key);
        let mut piece = format!("<a href=\"#ref-{}\">{}</a>", esc(key), n);
        if !locator.is_empty() {
            piece.push_str(&format!(", {}", esc(locator)));
        }
        rendered.push(piece);
    }
    Some(format!("[{}]", rendered.join(", ")))
}

/// The items of a citation group's `inner` text (between its brackets), each as the byte
/// range of its key in `inner` and its locator, or `None` unless EVERY item starts with `@`
/// and a key, after an optional `-`: the bracket is then text. The one reading of the group
/// grammar, shared by the render and [`citation_key_at`].
fn group_items(inner: &str) -> Option<Vec<(std::ops::Range<usize>, &str)>> {
    let mut items = Vec::new();
    let mut from = 0;
    for piece in inner.split(';') {
        let at = from + (piece.len() - piece.trim_start().len());
        from += piece.len() + 1;
        let item = piece.trim();
        if item.is_empty() {
            continue;
        }
        // `-@key` suppresses the author, which a numeric style never prints.
        let after = item.trim_start_matches('-').strip_prefix('@')?;
        let key = super::key_prefix(after);
        if key.is_empty() {
            return None;
        }
        let start = at + (item.len() - after.len());
        // What `key_prefix` trimmed off the key's run (the `:` of `@knuth:1984: a note`) is
        // the separator, as a comma is, so the locator starts after it.
        let locator = after[key.len()..]
            .trim_start_matches(is_cite_key_char)
            .trim()
            .trim_start_matches(',')
            .trim();
        items.push((start..start + key.len(), locator));
    }
    (!items.is_empty()).then_some(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_text_leaves_unmatched_and_non_citation_brackets_literal() {
        let xrefs = HashMap::new();
        let mut key = |_: &str| 1usize;
        // A run of '[' with no closing ']' is emitted verbatim (this is also the
        // O(n^2)-pathological input the scan must not choke on).
        assert_eq!(
            rewrite_text(
                "[[[[ no close here",
                &mut key,
                &mut |_| false,
                &xrefs,
                CiteMode::Resolve
            ),
            "[[[[ no close here"
        );
        // A bracket group without '@' is not a citation; the brackets stay.
        assert_eq!(
            rewrite_text(
                "see [ref 12] here",
                &mut key,
                &mut |_| false,
                &xrefs,
                CiteMode::Resolve
            ),
            "see [ref 12] here"
        );
        // A real citation is still rewritten.
        let out = rewrite_text(
            "see [@bishop2006pattern]",
            &mut key,
            &mut |_| false,
            &xrefs,
            CiteMode::Resolve,
        );
        assert!(
            out.contains("<a") && !out.contains("[@"),
            "citation not rewritten: {out}"
        );
    }

    #[test]
    fn bare_xref_requires_a_word_boundary_before_at() {
        let mut xrefs = HashMap::new();
        xrefs.insert("fig-x".to_string(), "3".to_string());
        let mut key = |_: &str| 1usize;

        // A mid-word `@` (an email / @-mention glued to a word) is NOT an xref: the
        // `rem-` after the `@` looks like a `rem-` (Remark) anchor, but the preceding
        // `b` of `bob` is a word char, so it's left verbatim — no link, no diagnostic.
        let out = rewrite_text(
            "mail bob@rem-server.com today",
            &mut key,
            &mut |_| false,
            &xrefs,
            CiteMode::Resolve,
        );
        assert_eq!(out, "mail bob@rem-server.com today");

        // The same anchor still resolves when `@` starts a word.
        let out = rewrite_text(
            "see @fig-x for this",
            &mut key,
            &mut |_| false,
            &xrefs,
            CiteMode::Resolve,
        );
        assert!(
            out.contains("href=\"#fig-x\"") && out.contains("Figure"),
            "@fig-x at a word boundary must still resolve: {out}"
        );

        // Boundary forms that must keep working: start-of-string, after `(`, and a
        // trailing `.` after the anchor.
        let after_paren = rewrite_text(
            "(@fig-x)",
            &mut key,
            &mut |_| false,
            &xrefs,
            CiteMode::Resolve,
        );
        assert!(after_paren.contains("href=\"#fig-x\""), "{after_paren}");
        let at_start = rewrite_text(
            "@fig-x.",
            &mut key,
            &mut |_| false,
            &xrefs,
            CiteMode::Resolve,
        );
        assert!(
            at_start.contains("href=\"#fig-x\""),
            "start-of-string @fig-x must resolve: {at_start}"
        );
    }
}
