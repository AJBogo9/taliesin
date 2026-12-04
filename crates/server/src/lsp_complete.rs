//! Pure completion-context detection + live-candidate harvest for `.tmd`: decide WHICH
//! vocabulary applies at the cursor, and gather the document-defined ids / `.bib` keys /
//! sibling files that the static vocabulary can't know. Hand-rolled (no `regex` dependency;
//! each pattern is anchored at the cursor or the line start, so a short scan replaces it),
//! so the `lsp` server can answer completion for any editor. The static vocabulary stays
//! Rust-authoritative (`taliesin_core::vocab`); this module only routes to it and harvests
//! suggestion-only ids (`check` remains the arbiter).
//!
//! **This is the only implementation.** It began as a port of the VS Code companion's
//! `complete.ts`, which is gone as of 2026-07-28: the companion is now a thin client over
//! `taliesin lsp`. Adding a completion here gives it to every editor at once. See
//! `notes/2026-07-28-vscode-companion-audit.md`.

/// Build/vcs dirs never worth offering as a `{{< include >}}` target.
const IGNORE_DIRS: &[&str] = &[".git", "target", "node_modules", "_site", "_freeze"];

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
fn is_id_char(c: char) -> bool {
    is_word(c) || c == '-'
}
fn is_hspace(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// What completion applies at the cursor, decided from the line + document prefix.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CompletionContext {
    None,
    FrontmatterKey {
        parent: Option<String>,
    },
    FrontmatterValue {
        key: String,
        typed: String,
    },
    /// A `#|` option key in a cell's leading block, with the cell's language (the answer
    /// `render::code_lang` gives its fence), which decides the keys that act on it, and the
    /// keys its option lines above already set, which render reads first.
    CellOption {
        lang: String,
        set: Vec<String>,
    },
    DivClass,
    Xref {
        typed: String,
    },
    Cite,
    /// The path argument of a `{{< include >}}`, the one shortcode that takes one.
    ShortcodePath {
        typed: String,
    },
    /// A `\command` being typed inside `$…$` / `$$…$$`. `typed` includes the backslash, so
    /// the caller can replace the whole control sequence rather than append to it.
    MathCommand {
        typed: String,
    },
    /// A filesystem path being typed somewhere a path is legal: a path-valued front-matter
    /// key, a markdown link or image target, or a `{{< video >}}` source. `kind` narrows
    /// which files are worth offering.
    Path {
        typed: String,
        kind: PathKind,
    },
    /// `{{< ` then a partial shortcode name.
    ShortcodeName {
        typed: String,
    },
    /// A `#| key:` cell option whose value has a closed set, then the partial value.
    CellOptionValue {
        key: String,
        typed: String,
    },
    /// A cell's `#| label:` value, then the partial id. Only the numbered prefixes make a
    /// cell an anchor, so it is offered those rather than every [`Self::AnchorId`] prefix.
    CellLabel {
        typed: String,
    },
    /// A ` ```{lang} ` cell's language, being typed.
    CellLanguage {
        typed: String,
    },
    /// A `{#id}` anchor being DEFINED (not referenced), then the partial id. Offers the
    /// cross-reference prefixes, which is the only part of an id that has a vocabulary.
    AnchorId {
        typed: String,
    },
    /// A `{{< input type=` value.
    InputType {
        typed: String,
    },
    /// A `key=` attribute slot in a fenced div's `::: {…}` list, with the classes already
    /// typed on that fence. The classes decide which attributes are offered: `render/divs.rs`
    /// dispatches on class, so `state=` on a callout is a no-op, not an option.
    DivAttrKey {
        classes: Vec<String>,
        typed: String,
    },
}

/// What a path position is for, which decides the extensions worth offering. A path
/// completion that lists every file in the directory is barely better than none: the point
/// is that `bibliography:` shows you the `.bib` files.
/// `Style` (`css:`) and `Html` (the three `include-*` keys) went on 2026-08-17 with the
/// retired keys that were their only callers.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum PathKind {
    Bibliography,
    Image,
    /// A markdown link target: another document, or anything else on disk.
    Link,
}

/// The image-file extensions this server knows, in one place: `image:` path completion
/// offers them, and `lsp::register_file_watchers` watches them so that creating a missing
/// asset clears its stale "local asset not found" squiggle. There is no core const to
/// mirror: `diagnostics::validate_local_assets` checks whatever an `<img src>` names, so
/// this list is the server's definition of "an image file". `client.ts`'s watcher glob
/// mirrors it (pinned by `the_companions_watcher_glob_mirrors_the_servers` in `lsp.rs`).
pub(crate) const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "svg", "webp", "avif"];

impl PathKind {
    /// The extensions offered, or `&[]` for "any file".
    pub(crate) fn extensions(self) -> &'static [&'static str] {
        match self {
            PathKind::Bibliography => &["bib"],
            PathKind::Image => IMAGE_EXTS,
            PathKind::Link => &[],
        }
    }

    /// The one-word label shown beside a file candidate.
    pub(crate) fn detail(self) -> &'static str {
        match self {
            PathKind::Bibliography => "bibliography",
            PathKind::Image => "image",
            PathKind::Link => "file",
        }
    }
}

/// The front-matter keys whose value is a path, and what kind.
///
/// Every entry must be a key the tool still HAS. Four of the eight were not on 2026-08-17:
/// `css` and the three `include-*` keys were all retired, so completion inserted a
/// path for a key the same server then squiggled, and `logo` is a `_site.yml` key that no
/// `.tmd` front matter ever accepts (the client's document selector is the `taliesin`
/// language alone, so this list is never consulted for a config file). The comment above
/// claimed the list was "sourced from what the renderer actually resolves"; nothing derived
/// it and nothing pinned it. `path_keys_are_live_front_matter_keys` pins it now.
const PATH_KEYS: &[(&str, PathKind)] = &[
    ("bibliography", PathKind::Bibliography),
    ("image", PathKind::Image),
    ("image-alt", PathKind::Image), // alt text, but authors reach for the file name first
];

/// What the cursor's line is, as the render reads it: the one question that decides which
/// vocabularies can apply at all, asked of core's line classifier before anything else.
enum Region {
    /// Markdown: every prose context.
    Prose,
    /// The front matter, as core's one splitter delimits it (fences included).
    FrontMatter,
    /// The opening fence of a code block: its language.
    FenceOpen,
    /// The leading option block of a code cell the render runs: `#|` options, for a cell
    /// in `lang` whose option lines above the cursor already set the keys in `set`.
    CellOptions { lang: String, set: Vec<String> },
    /// Any other code, raw HTML, or a cell line below its options: nothing to complete.
    Code,
}

/// Where the cursor at the end of `doc_prefix` is (see [`Region`]). `class` is the
/// classification of the WHOLE buffer, whose lines `doc_prefix` begins.
fn region(doc_prefix: &str, class: &taliesin_core::lines::Lines) -> Region {
    use taliesin_core::lines::Kind;
    let above: Vec<&str> = crate::lsp_pos::lines(doc_prefix).collect();
    let at = above.len().saturating_sub(1);
    match class.line(at).kind {
        Kind::Markdown => Region::Prose,
        Kind::FrontMatter => Region::FrontMatter,
        Kind::FenceOpen => Region::FenceOpen,
        Kind::FenceBody => {
            // A cell the render runs (top level, `{lang}`), with only option lines between
            // its fence and the cursor: `render::cell_option` reads no further.
            let lang = class
                .fences
                .iter()
                .find(|f| f.open < at && at <= f.end)
                .filter(|f| {
                    crate::lsp_cells::is_rendered_cell(class, f)
                        && above[f.open + 1..at]
                            .iter()
                            .all(|l| taliesin_core::render::option_directive(l).is_some())
                })
                .and_then(|f| Some((f, taliesin_core::render::code_lang(&f.info)?)));
            lang.map_or(Region::Code, |(f, lang)| {
                // Read by render's own reader, so a key set twice is judged as the lint does.
                let set =
                    taliesin_core::render::cell_option_keys(&above[f.open + 1..at].join("\n"))
                        .into_iter()
                        .map(|(key, _, _)| key)
                        .collect();
                Region::CellOptions { lang, set }
            })
        }
        _ => Region::Code,
    }
}

/// Classify the completion context at the cursor. `line_prefix` is the current line up to the
/// cursor; `doc_prefix` is the whole document up to the cursor; `class` is core's
/// classification of the whole buffer (`render::rendered_lines`).
///
/// **What the cursor's line IS decides first**: prose, front matter, a fence line, a cell's
/// option block or other code. So an `@` typed in a `{python}` cell is Python, not a
/// cross-reference, and a `#|` line is an option only where the render reads one.
///
/// **Within prose, order is load-bearing**, because these patterns overlap: a shortcode path
/// wins over `@`/`:::` (a path can contain either), a link target `](` wins over a citation
/// `[@`, and a citation `[@` wins over a cross-reference `@`.
pub(crate) fn detect_context(
    line_prefix: &str,
    doc_prefix: &str,
    class: &taliesin_core::lines::Lines,
) -> CompletionContext {
    match region(doc_prefix, class) {
        Region::Prose => prose_context(line_prefix, doc_prefix, class),
        Region::FrontMatter => frontmatter_context(line_prefix, doc_prefix),
        // A cell's language: ` ```{py `.
        Region::FenceOpen => detect_cell_language(line_prefix)
            .map_or(CompletionContext::None, |typed| {
                CompletionContext::CellLanguage { typed }
            }),
        Region::CellOptions { lang, set } => cell_option_context(line_prefix, lang, set),
        Region::Code => CompletionContext::None,
    }
}

/// The contexts of a markdown line.
fn prose_context(
    line_prefix: &str,
    doc_prefix: &str,
    class: &taliesin_core::lines::Lines,
) -> CompletionContext {
    // Math first: `\` opens no other context, and the guard is `in_math`, not the backslash,
    // so prose is unaffected. Taliesin renders math with KaTeX in-process, which is what
    // makes this list authoritative rather than a guess (see `math_vocab.rs`).
    if let Some(typed) = detect_math_command(line_prefix)
        && in_math(doc_prefix, class)
    {
        return CompletionContext::MathCommand { typed };
    }
    if let Some(typed) = detect_input_type(line_prefix) {
        return CompletionContext::InputType { typed };
    }
    if let Some(c) = detect_shortcode_path(line_prefix) {
        return c;
    }
    // `{{< ` with the name not yet finished. After `detect_shortcode_path`, so a completed
    // `{{< include ` is a path position rather than a name still being typed.
    if let Some(typed) = detect_shortcode_name(line_prefix) {
        return CompletionContext::ShortcodeName { typed };
    }
    // A markdown link/image target, before the `[@cite]` rule: `](` is unambiguous, and a
    // path may legitimately contain an `@`.
    if let Some((typed, kind)) = detect_link_target(line_prefix) {
        return CompletionContext::Path { typed, kind };
    }
    if is_cite_context(line_prefix) {
        return CompletionContext::Cite;
    }
    if let Some(typed) = detect_xref(line_prefix) {
        return CompletionContext::Xref { typed };
    }
    if is_div_class_context(line_prefix) {
        return CompletionContext::DivClass;
    }
    // The other two things a fenced div's attribute slot can hold. `is_div_class_context`
    // above already reaches any slot for a `.class`; an `#id` and a `key=` in a *later* slot
    // had nothing, so `::: {.theorem #thm-` and `::: {.theorem ti` both answered silence.
    if let Some(region) = div_attr_region(line_prefix) {
        let (before, token) = trailing_slot(region);
        if let Some(id) = token.strip_prefix('#') {
            return CompletionContext::AnchorId {
                typed: id.to_string(),
            };
        }
        // A key only once a slot has been opened by whitespace: at `::: {ti` the author is
        // typing a BARE CLASS (`parse_attrs` reads an undotted token as a class), and
        // offering attribute keys there would answer the wrong question.
        if !before.is_empty() && !token.contains('=') && !token.starts_with('.') {
            return CompletionContext::DivAttrKey {
                classes: div_classes_typed(before),
                typed: token.to_string(),
            };
        }
    }
    // `{#` DEFINES an anchor. The `@` completion offers the prefixes for a reference; the
    // definition side had nothing, so the one place an id is invented was the one place the
    // prefix vocabulary was withheld.
    if let Some(typed) = detect_anchor_id(line_prefix) {
        return CompletionContext::AnchorId { typed };
    }
    CompletionContext::None
}

/// The contexts of a line in the leading option block of a cell in `lang`.
fn cell_option_context(line_prefix: &str, lang: String, set: Vec<String>) -> CompletionContext {
    if is_cell_option_line(line_prefix) {
        return CompletionContext::CellOption { lang, set };
    }
    if let Some((key, typed)) = cell_option_value(line_prefix) {
        // `label:` is where a cell's cross-reference id is INVENTED, and getting its
        // prefix right is what decides whether the cell becomes a numbered figure at
        // all, so it gets the numbered prefixes, not a value list.
        if key == "label" {
            return CompletionContext::CellLabel { typed };
        }
        if !taliesin_core::vocab::cell_option_values(&key).is_empty()
            && taliesin_core::render::option_acts_on_language(&key, &lang)
        {
            return CompletionContext::CellOptionValue { key, typed };
        }
    }
    CompletionContext::None
}

/// The contexts of a front-matter line.
fn frontmatter_context(line_prefix: &str, doc_prefix: &str) -> CompletionContext {
    if let Some((key, typed)) = frontmatter_value(line_prefix) {
        // A path-valued key offers files, not a word list; any other key offers its closed
        // value set (`vocab::frontmatter_values`), which is empty for free text.
        if let Some((_, kind)) = PATH_KEYS.iter().find(|(k, _)| *k == key) {
            return CompletionContext::Path { typed, kind: *kind };
        }
        return CompletionContext::FrontmatterValue { key, typed };
    }
    // A YAML list item under a path-valued key (`bibliography:` then `  - refs.bib`).
    if let Some(typed) = yaml_list_item(line_prefix)
        && let Some(kind) = enclosing_path_key(doc_prefix)
    {
        return CompletionContext::Path { typed, kind };
    }
    if is_frontmatter_key_line(line_prefix) {
        return CompletionContext::FrontmatterKey {
            parent: nested_parent(doc_prefix),
        };
    }
    CompletionContext::None
}

/// A partially-typed math command at the cursor, returned exactly as typed so the caller
/// replaces the whole thing rather than appending to it.
///
/// Two spellings reach the same vocabulary:
///
/// - A **control sequence**: `\` followed by letters. `\` alone counts (typing the backslash
///   should open the list, which is what makes it a useful trigger character); `\\` does not,
///   since that is a row break rather than a command being typed.
/// - A **bare token**, with no backslash at all — the stepless path. Knowing a symbol's name
///   should be enough; remembering that it needs a leading backslash is a step, and the
///   editor already knows the cursor is in math.
///
/// The bare path is the one that can misfire, because single letters are what math is *made*
/// of, so it is withheld in the three places a short name is a name rather than a command:
/// a token of one ASCII character (`$x$`), and a token introduced by `{`, `_` or `^`
/// (`x_{max}`, `a_ij`, `\begin{ali`). A glyph escapes the length rule — `α` is not a
/// variable, and turning it into `\alpha` is exactly what the vocabulary's glyphs are for.
///
/// Everything here is still gated on [`in_math`] by the caller, which is what keeps the bare
/// path from firing on every word in the prose.
fn detect_math_command(line_prefix: &str) -> Option<String> {
    // A glyph belongs to the token for the same reason a letter does: `\α` and a bare `α`
    // are both a way of asking for `\alpha`.
    let is_command_char = |c: char| char::is_ascii_alphabetic(&c) || !c.is_ascii();
    let chars: Vec<char> = line_prefix.chars().collect();
    let mut j = chars.len();
    while j > 0 && is_command_char(chars[j - 1]) {
        j -= 1;
    }
    if j > 0 && chars[j - 1] == '\\' {
        // An even run of backslashes before this one means it is itself escaped, so this is
        // a row break. What follows it is still a bare token in math, so fall through rather
        // than refusing: `\\ al` and `x al` are the same position.
        let mut backslashes = 0;
        let mut k = j - 1;
        while chars[k] == '\\' {
            backslashes += 1;
            if k == 0 {
                break;
            }
            k -= 1;
        }
        if backslashes % 2 == 1 {
            return Some(chars[j - 1..].iter().collect());
        }
    }
    let token: String = chars[j..].iter().collect();
    if token.is_empty() {
        return None;
    }
    // A brace, subscript or superscript introduces a NAME, not a command.
    if j > 0 && matches!(chars[j - 1], '{' | '_' | '^') {
        return None;
    }
    // One ASCII letter is a variable. One glyph is not.
    if token.chars().count() < 2 && token.is_ascii() {
        return None;
    }
    Some(token)
}

/// Is the cursor (the end of `doc_prefix`) inside a math span?
///
/// Scans for `$` delimiters, honoring `\` escapes, skipping every line that is not markdown
/// (code, raw HTML, front matter, by core's classifier `class`), and resetting
/// inline state at every newline (an inline `$…$` cannot span lines — `render::math_close`
/// gives up at `\n`). `$$` toggles display state, a single `$` toggles inline.
///
/// Unlike the renderer's scanner this must answer for an UNCLOSED span: the author is typing
/// inside math whose closing `$` does not exist yet, so `math_close` (which needs the close)
/// cannot be reused. It carries the renderer's "an opening `$` is not followed by whitespace"
/// guard, which is what keeps `$ 5 ` from opening math; a bare `$5` price still does, and
/// costs at most an offered `\alpha` after a backslash later on that same line.
fn in_math(doc_prefix: &str, class: &taliesin_core::lines::Lines) -> bool {
    // The cursor sits at the end of `doc_prefix`, so "inside math" is exactly "a span is
    // still open at end-of-input". `scan_math` drops a span abandoned at a line break, so an
    // unclosed span here always means the author is typing inside one.
    crate::lsp_nav::scan_math(doc_prefix, class)
        .iter()
        .any(|s| !s.closed)
}

/// A ` ```{lang} ` cell language being typed: a fence line whose brace is open. The line is
/// one core's classifier opens a fence on, so the fence is whatever run of backticks or
/// tildes starts it, three or more.
fn detect_cell_language(line_prefix: &str) -> Option<String> {
    let rest = line_prefix.trim_start().trim_start_matches(['`', '~']);
    let inner = rest.strip_prefix('{')?;
    // Still inside the brace, and still on the bare language name.
    if inner.contains('}') || inner.contains(char::is_whitespace) {
        return None;
    }
    Some(inner.to_string())
}

/// A `{{< input type=` value being typed.
fn detect_input_type(line_prefix: &str) -> Option<String> {
    let open = line_prefix.rfind("{{<")?;
    let inner = &line_prefix[open + 3..];
    if inner.contains(">}}") || inner.split_whitespace().next()? != "input" {
        return None;
    }
    let typed = inner.rsplit_once("type=")?.1;
    (!typed.contains(char::is_whitespace)).then(|| typed.to_string())
}

/// A `{#id}` anchor being defined: `{#` then the partial id, before any `}` or space.
///
/// Only where an anchor can actually be attached — a `{#` that follows a `.class` in a
/// fenced-div attribute block is an id there too, so both are accepted; what is excluded is
/// `@#`-style noise and an already-closed brace.
fn detect_anchor_id(line_prefix: &str) -> Option<String> {
    let open = line_prefix.rfind("{#")?;
    let typed = &line_prefix[open + 2..];
    if typed.contains('}') || typed.contains(char::is_whitespace) {
        return None;
    }
    Some(typed.to_string())
}

/// The text between a fenced div's opening `{` and the cursor, or `None` when the cursor is
/// not in an attribute list at all. `::: {.callout-note ti` yields `.callout-note ti`.
///
/// Scanning FORWARD from the fence is what keeps this honest: the class detector walks
/// backwards and has to recognize every token shape it steps over, whereas the region is
/// simply "after the `{`, before the cursor". Two conditions close it:
///
/// - a `}` in the region means the brace closed before the cursor, so the cursor is in
///   prose after the fence, not in the list;
/// - an odd number of unescaped `"` means the cursor is INSIDE a value (`title="a b`),
///   where a list of attribute keys is noise.
fn div_attr_region(line_prefix: &str) -> Option<&str> {
    let trimmed = line_prefix.trim_start();
    // `:` is one byte, so the leading run's char count is also its byte offset.
    let colons = trimmed.chars().take_while(|c| *c == ':').count();
    if colons < 3 {
        return None;
    }
    let region = trimmed[colons..]
        .trim_start_matches([' ', '\t'])
        .strip_prefix('{')?;
    if region.contains('}') {
        return None;
    }
    let mut quotes = 0usize;
    let mut escaped = false;
    for c in region.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => quotes += 1,
            _ => {}
        }
    }
    quotes.is_multiple_of(2).then_some(region)
}

/// Split an attribute region into (everything before the slot being typed, that slot).
/// The slot is the trailing run after the last whitespace, so it is `""` when the cursor
/// sits just after a space — which is a legitimate "offer me everything" position.
fn trailing_slot(region: &str) -> (&str, &str) {
    let idx = region.rfind([' ', '\t']).map(|i| i + 1).unwrap_or(0);
    (&region[..idx], &region[idx..])
}

/// The classes already named on this fence, read with the RENDERER's own tokenizer so a
/// quoted value cannot be mistaken for one: splitting `title="a b"` on whitespace leaves a
/// stray `b"` that looks exactly like a bare class name.
///
/// Both spellings count, because `parse_attrs` accepts both: a dotted `.callout-note` and a
/// bare `columns`.
fn div_classes_typed(before: &str) -> Vec<String> {
    taliesin_core::render::tokenize_attrs(before)
        .into_iter()
        .filter_map(|tok| match tok.strip_prefix('.') {
            Some(c) => (!c.is_empty()).then(|| c.to_string()),
            None => (!tok.starts_with('#') && !tok.contains('=')).then_some(tok),
        })
        .collect()
}

/// A shortcode name still being typed: the last `{{<` with only word characters after it.
///
/// Returns `None` once a space follows the name, which is what makes this safe to run after
/// `detect_shortcode_path`: by then the name is settled and the cursor is on an argument.
fn detect_shortcode_name(line_prefix: &str) -> Option<String> {
    let chars: Vec<char> = line_prefix.chars().collect();
    let n = chars.len();
    let start = (0..n.saturating_sub(2))
        .rev()
        .find(|&i| chars[i] == '{' && chars[i + 1] == '{' && chars[i + 2] == '<')?;
    let mut j = start + 3;
    while j < n && is_hspace(chars[j]) {
        j += 1;
    }
    let typed: String = chars[j..].iter().collect();
    // A closed `>}}` earlier on the line means this `{{<` is finished, not being typed.
    if typed.chars().any(|c| !c.is_ascii_alphabetic()) {
        return None;
    }
    Some(typed)
}

/// A markdown link or image target being typed: `](` then the path, before the closing `)`.
/// An image (`![alt](`) offers images; a plain link offers anything.
fn detect_link_target(line_prefix: &str) -> Option<(String, PathKind)> {
    let open = line_prefix.rfind("](")?;
    let typed = &line_prefix[open + 2..];
    if typed.contains(')') || typed.contains(' ') {
        return None; // past the target (closed, or into a title)
    }
    // `![` before the label makes it an image. Walk back to the label's opening bracket.
    let label_open = line_prefix[..open].rfind('[')?;
    let is_image = line_prefix[..label_open].ends_with('!');
    Some((
        typed.to_string(),
        if is_image {
            PathKind::Image
        } else {
            PathKind::Link
        },
    ))
}

/// A YAML sequence item being typed (`  - refs.bib`), returning the value after the dash.
fn yaml_list_item(line_prefix: &str) -> Option<String> {
    let t = line_prefix.trim_start();
    let rest = t.strip_prefix('-')?;
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None; // `--` or `-x`: not a sequence item
    }
    let value = rest.trim_start();
    (!value.contains(char::is_whitespace)).then(|| value.to_string())
}

/// The [`PathKind`] of the path-valued front-matter key a list item sits under, scanning
/// back for the nearest less-indented `key:` line.
fn enclosing_path_key(doc_prefix: &str) -> Option<PathKind> {
    let lines: Vec<&str> = crate::lsp_pos::lines(doc_prefix).collect();
    let current = lines.last()?;
    let indent = current.len() - current.trim_start().len();
    for line in lines.iter().rev().skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        let line_indent = line.len() - line.trim_start().len();
        if line_indent < indent {
            let key = line.trim().split_once(':')?.0;
            return PATH_KEYS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        }
    }
    None
}

/// A `#| key: value` directive with the cursor in the VALUE, as `(key, typed)`. The sibling
/// of [`is_cell_option_line`], which covers the key position.
fn cell_option_value(line_prefix: &str) -> Option<(String, String)> {
    let t = line_prefix.trim_start();
    let rest = ["#|", "//|"]
        .iter()
        .find_map(|p| t.strip_prefix(p))?
        .trim_start();
    let (key, value) = rest.split_once(':')?;
    if !key.chars().all(is_id_char) || key.is_empty() {
        return None;
    }
    let typed = value.trim_start();
    (!typed.contains(char::is_whitespace)).then(|| (key.to_string(), typed.to_string()))
}

/// `{{< include ` then the first (path) token, while still typing that token. A space or
/// `>` after it means we've moved on to named args, not a path.
/// `/\{\{<\s*include\s+([^\s>]*)$/`.
fn detect_shortcode_path(line_prefix: &str) -> Option<CompletionContext> {
    let chars: Vec<char> = line_prefix.chars().collect();
    let n = chars.len();
    // The last `{{<` (only the last one can reach the cursor as an open path token).
    let start = (0..n.saturating_sub(2))
        .rev()
        .find(|&i| chars[i] == '{' && chars[i + 1] == '{' && chars[i + 2] == '<')?;
    let mut j = start + 3;
    while j < n && is_hspace(chars[j]) {
        j += 1;
    }
    let kw_start = j;
    while j < n && chars[j].is_ascii_alphabetic() {
        j += 1;
    }
    let keyword: String = chars[kw_start..j].iter().collect();
    if keyword != "include" {
        return None; // `include` is the only shortcode whose first argument is a path
    }
    let ws_start = j;
    while j < n && is_hspace(chars[j]) {
        j += 1;
    }
    if j == ws_start {
        return None; // need whitespace between the keyword and the path
    }
    let typed: String = chars[j..].iter().collect();
    if typed.chars().any(|c| is_hspace(c) || c == '>') {
        return None; // past the path token (into named args / the closer)
    }
    // A `key=value` named argument is not the positional source.
    if typed.contains('=') {
        return None;
    }
    Some(CompletionContext::ShortcodePath { typed })
}

/// The cursor is inside an open `[@…` citation: the last `[@` has no `]` before the cursor.
/// `/\[@[^\]]*$/`.
fn is_cite_context(line_prefix: &str) -> bool {
    match line_prefix.rfind("[@") {
        Some(i) => !line_prefix[i + 2..].contains(']'),
        None => false,
    }
}

/// A cross-reference `@id` at the cursor, `@` preceded by start or a non-word/non-`@` char
/// (so an email local-part is skipped). Returns the typed id. `/(^|[^\w@])@([\w-]*)$/`.
fn detect_xref(line_prefix: &str) -> Option<String> {
    let chars: Vec<char> = line_prefix.chars().collect();
    let mut j = chars.len();
    while j > 0 && is_id_char(chars[j - 1]) {
        j -= 1;
    }
    if j == 0 || chars[j - 1] != '@' {
        return None;
    }
    let at = j - 1;
    let prev_ok = at == 0 || {
        let p = chars[at - 1];
        !is_word(p) && p != '@'
    };
    if !prev_ok {
        return None;
    }
    Some(chars[j..].iter().collect())
}

/// A fenced-div class position: `:::{.` / `::: {.` then a partial class name — at **any**
/// attribute slot, not just the first.
///
/// The port's original `/:::\s*\{\.[\w-]*$/` required the `{` immediately before the `.`, so
/// only the opening class completed: in `::: {.theorem .proof` the second `.` saw a space and
/// gave up. `divs.rs` collects classes into a `Vec` and joins them, so a multi-class div is
/// rendered syntax, not a typo — the completion was the only half that stopped at one. So walk
/// back over any already-typed attributes (`.class`, `#id`, and the spaces between) to reach
/// the `{`, then require the `:::`.
fn is_div_class_context(line_prefix: &str) -> bool {
    let chars: Vec<char> = line_prefix.chars().collect();
    let mut j = chars.len();
    while j > 0 && is_id_char(chars[j - 1]) {
        j -= 1;
    }
    if j == 0 || chars[j - 1] != '.' {
        return false;
    }
    let mut k = j - 1; // the `.` opening the class being typed
    loop {
        while k > 0 && is_hspace(chars[k - 1]) {
            k -= 1;
        }
        if k > 0 && chars[k - 1] == '{' {
            k -= 1;
            break;
        }
        // Another attribute token (`.class` / `#id`); no progress means this is not an
        // attribute list at all (e.g. a bare `word .foo` in prose), so give up.
        let end = k;
        while k > 0 && is_id_char(chars[k - 1]) {
            k -= 1;
        }
        if k > 0 && (chars[k - 1] == '.' || chars[k - 1] == '#') {
            k -= 1;
        }
        if k == end {
            return false;
        }
    }
    while k > 0 && is_hspace(chars[k - 1]) {
        k -= 1;
    }
    k >= 3 && chars[k - 1] == ':' && chars[k - 2] == ':' && chars[k - 3] == ':'
}

/// A cell-option directive line in key position: `#|` / `//|` then optional ws then a
/// partial key. `/^\s*(#\||\/\/\|)\s*[\w-]*$/` (the code-cell guard is applied by the caller).
fn is_cell_option_line(line_prefix: &str) -> bool {
    let t = line_prefix.trim_start();
    let rest = t.strip_prefix("#|").or_else(|| t.strip_prefix("//|"));
    match rest {
        Some(rest) => rest.trim_start().chars().all(is_id_char),
        None => false,
    }
}

/// The nearest less-indented ancestor key (a recognized nested parent) above the current line.
fn nested_parent(doc_prefix: &str) -> Option<String> {
    let lines: Vec<&str> = crate::lsp_pos::lines(doc_prefix).collect();
    let current = lines.last().copied().unwrap_or("");
    let indent = current.len() - current.trim_start().len();
    if indent == 0 {
        return None;
    }
    for i in (0..lines.len().saturating_sub(1)).rev() {
        let line = lines[i];
        if line.trim().is_empty() {
            continue;
        }
        let line_indent = line.len() - line.trim_start().len();
        if line_indent < indent {
            let trimmed = line.trim();
            let key: String = trimmed.chars().take_while(|c| is_id_char(*c)).collect();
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

/// `key:` then the value token being typed. `/^\s*([\w-]+):\s*(\S*)$/`.
fn frontmatter_value(line_prefix: &str) -> Option<(String, String)> {
    let chars: Vec<char> = line_prefix.chars().collect();
    let n = chars.len();
    let mut i = 0;
    while i < n && is_hspace(chars[i]) {
        i += 1;
    }
    let key_start = i;
    while i < n && is_id_char(chars[i]) {
        i += 1;
    }
    if i == key_start || i >= n || chars[i] != ':' {
        return None;
    }
    let key: String = chars[key_start..i].iter().collect();
    i += 1; // past `:`
    while i < n && is_hspace(chars[i]) {
        i += 1;
    }
    let typed: String = chars[i..].iter().collect();
    if typed.chars().any(char::is_whitespace) {
        return None; // `\S*$`: a value token is a single non-whitespace run
    }
    Some((key, typed))
}

/// A front-matter key position: a partial word so far, no colon yet. `/^\s*[\w-]*$/`.
///
/// A key never opens with `-` or `.`, and excluding those is what keeps the fences out: the
/// front matter's lines include its `---` delimiters, which are all `-`, which `is_id_char`
/// admits, so typing one used to pop the entire 27-key list. The same exclusion covers the
/// rarer `...` terminator and a YAML `- ` list dash.
fn is_frontmatter_key_line(line_prefix: &str) -> bool {
    let t = line_prefix.trim_start();
    !t.starts_with('-') && !t.starts_with('.') && t.chars().all(is_id_char)
}

/// The cross-reference anchors the buffer defines (`lsp_nav::anchor_sites`), deduplicated
/// and sorted. Suggestion-only; the provider filters by the typed prefix.
pub(crate) fn harvest_anchor_ids(text: &str) -> Vec<String> {
    let ids: std::collections::BTreeSet<String> = crate::lsp_nav::anchor_sites(text)
        .into_iter()
        .map(|(id, _, _)| id)
        .collect();
    ids.into_iter().collect()
}

/// One directory entry the caller read from disk (name + whether it is a directory).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DirEntry {
    pub name: String,
    pub is_dir: bool,
}

/// A path completion: the insert value (dirs suffixed `/`) + a short detail label.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PathCandidate {
    pub value: String,
    pub detail: String,
}

/// Candidates for a `{{< include <path> >}}` file argument: the `.tmd` files and
/// descendable subdirs in the directory of `typed`, filtered by its leaf and returned as
/// insert-values relative to the document (dirs suffixed `/` so you can keep descending).
/// `entries` is that directory's listing; `file_detail` labels the `.tmd` hits.
pub(crate) fn shortcode_path_candidates(
    entries: &[DirEntry],
    typed: &str,
    file_detail: &str,
) -> Vec<PathCandidate> {
    let (dir_part, leaf) = match typed.rfind('/') {
        Some(slash) => (&typed[..slash + 1], &typed[slash + 1..]),
        None => ("", typed),
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for e in entries {
        if !e.name.starts_with(leaf) {
            continue;
        }
        // Hide dotfiles unless the user is explicitly typing a dot prefix.
        if e.name.starts_with('.') && !leaf.starts_with('.') {
            continue;
        }
        if e.is_dir {
            if IGNORE_DIRS.contains(&e.name.as_str()) {
                continue;
            }
            dirs.push(PathCandidate {
                value: format!("{dir_part}{}/", e.name),
                detail: "directory".to_string(),
            });
        } else if e.name.ends_with(".tmd") {
            files.push(PathCandidate {
                value: format!("{dir_part}{}", e.name),
                detail: file_detail.to_string(),
            });
        }
    }
    dirs.sort_by(|a, b| a.value.cmp(&b.value));
    files.sort_by(|a, b| a.value.cmp(&b.value));
    dirs.into_iter().chain(files).collect()
}

/// Like [`shortcode_path_candidates`], but for any path position: `exts` are the extensions
/// worth offering (empty = every file). Descendable subdirectories always come first, so a
/// path can be walked down without leaving the menu.
pub(crate) fn path_candidates(
    entries: &[DirEntry],
    typed: &str,
    exts: &[&str],
    file_detail: &str,
) -> Vec<PathCandidate> {
    let (dir_part, leaf) = match typed.rfind('/') {
        Some(slash) => (&typed[..slash + 1], &typed[slash + 1..]),
        None => ("", typed),
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for e in entries {
        if !e.name.starts_with(leaf) {
            continue;
        }
        if e.name.starts_with('.') && !leaf.starts_with('.') {
            continue;
        }
        if e.is_dir {
            if IGNORE_DIRS.contains(&e.name.as_str()) {
                continue;
            }
            dirs.push(PathCandidate {
                value: format!("{dir_part}{}/", e.name),
                detail: "directory".to_string(),
            });
            continue;
        }
        let matches = exts.is_empty()
            || e.name
                .rsplit_once('.')
                .is_some_and(|(_, ext)| exts.iter().any(|w| w.eq_ignore_ascii_case(ext)));
        if matches {
            files.push(PathCandidate {
                value: format!("{dir_part}{}", e.name),
                detail: file_detail.to_string(),
            });
        }
    }
    dirs.sort_by(|a, b| a.value.cmp(&b.value));
    files.sort_by(|a, b| a.value.cmp(&b.value));
    dirs.into_iter().chain(files).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp::resolve_completion;
    use crate::testutil::TempDir;
    use crate::testutil::lsp::{complete_at, complete_params, docs_of};
    use lsp_types::Url;

    /// The context at the end of `doc`, which is the whole buffer.
    fn ctx(line: &str, doc: &str) -> CompletionContext {
        detect_context(line, doc, &taliesin_core::render::rendered_lines(doc))
    }

    /// The context at the end of `doc`, a buffer whose front matter is closed on the line
    /// after the cursor: core's splitter reads no block that is never closed.
    fn ctx_fm(line: &str, doc: &str) -> CompletionContext {
        let buffer = format!("{doc}\n---\n");
        detect_context(line, doc, &taliesin_core::render::rendered_lines(&buffer))
    }

    fn math(typed: &str) -> CompletionContext {
        CompletionContext::MathCommand {
            typed: typed.to_string(),
        }
    }

    fn option(lang: &str) -> CompletionContext {
        CompletionContext::CellOption {
            lang: lang.to_string(),
            set: Vec::new(),
        }
    }

    #[test]
    fn detects_a_math_command_inside_inline_math() {
        assert_eq!(
            ctx(r"The $\al", "---\nt: x\n---\n\nThe $\\al"),
            math(r"\al")
        );
    }

    #[test]
    fn a_bare_backslash_inside_math_opens_the_list() {
        // Typing the trigger character must show something; requiring a letter first would
        // make `\` a trigger that opens an empty menu.
        assert_eq!(ctx(r"$\", "---\nt: x\n---\n\n$\\"), math(r"\"));
    }

    #[test]
    fn detects_a_math_command_inside_display_math() {
        let doc = "---\nt: x\n---\n\n$$\n\\begin{ali";
        assert_eq!(ctx(r"\begin{ali", doc), CompletionContext::None);
        // `{` ends the control sequence, so the command being typed is `\begin` already
        // accepted; the partial after it is not a control sequence.
        let doc2 = "---\nt: x\n---\n\n$$\n\\alp";
        assert_eq!(ctx(r"\alp", doc2), math(r"\alp"));
    }

    #[test]
    fn display_math_survives_a_line_break_but_inline_math_does_not() {
        // `$$` opened two lines up: still math.
        assert_eq!(ctx(r"\su", "$$\nx = 1\n\\su"), math(r"\su"));
        // An unclosed inline `$` does not reach the next line.
        assert_eq!(ctx(r"\su", "$x = 1\n\\su"), CompletionContext::None);
    }

    #[test]
    fn a_backslash_in_prose_offers_nothing() {
        assert_eq!(
            ctx(r"a \emph", "---\nt: x\n---\n\na \\emph"),
            CompletionContext::None
        );
    }

    #[test]
    fn a_backslash_in_a_code_cell_offers_nothing() {
        // The `$x$` inside the cell must not open math for the line after it: a fenced cell
        // is code, and a shell/regex backslash there is not a control sequence.
        let line = r"pattern = \d";
        let doc = format!("---\nt: x\n---\n\n```{{python}}\ns = $x$\n{line}");
        assert_eq!(ctx(line, &doc), CompletionContext::None);
    }

    #[test]
    fn closed_math_does_not_leak_into_the_prose_after_it() {
        assert_eq!(
            ctx(r"$x$ and \al", "---\nt: x\n---\n\n$x$ and \\al"),
            CompletionContext::None
        );
    }

    #[test]
    fn an_escaped_dollar_does_not_open_math() {
        assert_eq!(
            ctx(r"\$5 \al", "---\nt: x\n---\n\n\\$5 \\al"),
            CompletionContext::None
        );
    }

    #[test]
    fn an_escaped_backslash_is_a_line_break_not_a_command() {
        // `\\` ends a row in `aligned`; completing after it would offer commands for a
        // backslash the author already finished.
        assert_eq!(ctx(r"$$ x \\", "$$ x \\\\"), CompletionContext::None);
    }

    #[test]
    fn a_bare_word_inside_math_is_a_command_being_typed() {
        // The stepless path: `\` is a step, and the author who knows the symbol's name
        // should not have to know that it needs a backslash first.
        assert_eq!(ctx("$alp", "---\nt: x\n---\n\n$alp"), math("alp"));
    }

    #[test]
    fn a_single_letter_inside_math_is_a_variable_not_a_command() {
        // `$a$`, `$x + y$`: single letters are what math is MADE of. Opening a menu on
        // every one of them is the failure mode that makes stepless completion unusable.
        assert_eq!(ctx("$a", "---\nt: x\n---\n\n$a"), CompletionContext::None);
        assert_eq!(
            ctx("$x + y", "---\nt: x\n---\n\n$x + y"),
            CompletionContext::None
        );
    }

    #[test]
    fn a_bare_word_in_a_brace_is_a_subscript_not_a_command() {
        // `x_{max}`, `a_{ij}`, and `\begin{ali` all put a short NAME after a brace. The
        // backslash path still works there; only the stepless shortcut is withheld.
        assert_eq!(
            ctx("$x_{max", "---\nt: x\n---\n\n$x_{max"),
            CompletionContext::None
        );
        assert_eq!(
            ctx("$x_ij", "---\nt: x\n---\n\n$x_ij"),
            CompletionContext::None
        );
    }

    #[test]
    fn a_bare_word_in_prose_is_just_a_word() {
        // The whole guard is `in_math`. Without it, stepless completion would fire on
        // every word in the document.
        assert_eq!(
            ctx("the alpha channel", "---\nt: x\n---\n\nthe alpha channel"),
            CompletionContext::None
        );
    }

    #[test]
    fn a_glyph_is_a_way_to_ask_for_its_command() {
        // The vocabulary carries the glyph, so the glyph is a legitimate query: an author
        // who can produce `α` should be able to turn it into `\alpha`. One char is enough
        // here (unlike a bare word) because a glyph is not a variable name.
        assert_eq!(ctx("$α", "---\nt: x\n---\n\n$α"), math("α"));
        assert_eq!(ctx(r"$\α", "---\nt: x\n---\n\n$\\α"), math(r"\α"));
    }

    #[test]
    fn a_dollar_followed_by_a_space_is_not_an_opening_delimiter() {
        // Mirrors `render::strip_math_for_slug`'s open guard, which is what keeps a lone
        // currency `$` from swallowing the rest of the line.
        assert_eq!(
            ctx(r"costs $ 5 and \al", "costs $ 5 and \\al"),
            CompletionContext::None
        );
    }

    #[test]
    fn a_path_valued_frontmatter_key_offers_files_not_a_word_list() {
        assert_eq!(
            ctx_fm("bibliography: ref", "---\nbibliography: ref"),
            CompletionContext::Path {
                typed: "ref".to_string(),
                kind: PathKind::Bibliography
            }
        );
        assert_eq!(
            ctx_fm("image: fi", "---\nimage: fi"),
            CompletionContext::Path {
                typed: "fi".to_string(),
                kind: PathKind::Image
            }
        );
        // A RETIRED key offers no PATH. `css:` did until 2026-08-17, so the server
        // completed a stylesheet path for a key its own lint squiggles. It now falls to the
        // generic value context, which has no word list for it either.
        assert!(
            !matches!(
                ctx_fm("css: ", "---\ncss: "),
                CompletionContext::Path { .. }
            ),
            "a retired key must not offer path completion"
        );
        // A key with a word list still gets the word list.
        assert_eq!(
            ctx_fm("format: de", "---\nformat: de"),
            CompletionContext::FrontmatterValue {
                key: "format".to_string(),
                typed: "de".to_string()
            }
        );
    }

    #[test]
    fn a_yaml_list_item_inherits_its_parent_keys_path_kind() {
        assert_eq!(
            ctx_fm("  - re", "---\nbibliography:\n  - re"),
            CompletionContext::Path {
                typed: "re".to_string(),
                kind: PathKind::Bibliography
            }
        );
        // Under a key that takes no path, a list item is just a value.
        assert_eq!(
            ctx_fm("  - wr", "---\ncategories:\n  - wr"),
            CompletionContext::None
        );
    }

    #[test]
    fn a_markdown_link_target_completes_and_an_image_narrows_to_images() {
        assert_eq!(
            ctx("See [the notes](no", "---\nt: x\n---\n\nSee [the notes](no"),
            CompletionContext::Path {
                typed: "no".to_string(),
                kind: PathKind::Link
            }
        );
        assert_eq!(
            ctx("![A plot](fig", "---\nt: x\n---\n\n![A plot](fig"),
            CompletionContext::Path {
                typed: "fig".to_string(),
                kind: PathKind::Image
            }
        );
        // Past the closing paren there is no target being typed.
        assert_eq!(
            ctx("[a](b.tmd) and ", "---\nt: x\n---\n\n[a](b.tmd) and "),
            CompletionContext::None
        );
    }

    #[test]
    fn only_the_include_shortcode_completes_a_path() {
        // `include` is the whole path-taking vocabulary. Any other name — a typo, or a
        // shortcode that was retired — must offer nothing rather than list every file in
        // the directory beside a name the tool will not expand.
        assert_eq!(ctx("{{< video cl", "{{< video cl"), CompletionContext::None);
        assert_eq!(
            ctx("{{< include poster=x", "{{< include poster=x"),
            CompletionContext::None
        );
    }

    #[test]
    fn a_cell_option_value_completes_only_for_options_with_a_closed_set() {
        let doc = |line: &str| format!("---\nt: x\n---\n\n```{{python}}\n{line}");
        assert_eq!(
            ctx("#| echo: tr", &doc("#| echo: tr")),
            CompletionContext::CellOptionValue {
                key: "echo".to_string(),
                typed: "tr".to_string()
            }
        );
        // `label:` invents a cross-reference id, so it gets the numbered prefixes.
        assert_eq!(
            ctx("#| label: fig-", &doc("#| label: fig-")),
            CompletionContext::CellLabel {
                typed: "fig-".to_string()
            }
        );
        // A value for a key the cell's language never reads is not offered either.
        assert_eq!(
            ctx("//| echo: ", "---\nt: x\n---\n\n```{js}\n//| echo: "),
            CompletionContext::None
        );
        // Outside a cell, a `#|` line is prose.
        assert_eq!(
            ctx("#| echo: tr", "---\nt: x\n---\n\n#| echo: tr"),
            CompletionContext::None
        );
    }

    #[test]
    fn path_candidates_filter_by_extension_and_list_directories_first() {
        let entries = vec![
            DirEntry {
                name: "refs.bib".to_string(),
                is_dir: false,
            },
            DirEntry {
                name: "notes.tmd".to_string(),
                is_dir: false,
            },
            DirEntry {
                name: "bib".to_string(),
                is_dir: true,
            },
            DirEntry {
                name: ".hidden".to_string(),
                is_dir: false,
            },
            DirEntry {
                name: "_freeze".to_string(),
                is_dir: true,
            },
        ];
        let got: Vec<String> = path_candidates(&entries, "", &["bib"], "bibliography")
            .into_iter()
            .map(|c| c.value)
            .collect();
        assert_eq!(got, vec!["bib/", "refs.bib"]);
        // An empty extension list means every file.
        let any: Vec<String> = path_candidates(&entries, "", &[], "file")
            .into_iter()
            .map(|c| c.value)
            .collect();
        assert_eq!(any, vec!["bib/", "notes.tmd", "refs.bib"]);
    }

    #[test]
    fn a_cell_language_completes_only_while_the_brace_is_open() {
        assert_eq!(
            ctx("```{py", "---\nt: x\n---\n\n```{py"),
            CompletionContext::CellLanguage {
                typed: "py".to_string()
            }
        );
        // Closed brace: the language is settled.
        assert_eq!(
            ctx("```{python}", "---\nt: x\n---\n\n```{python}"),
            CompletionContext::None
        );
        // A plain (unbraced) fence is a highlighting hint, not a cell.
        assert_eq!(
            ctx("```py", "---\nt: x\n---\n\n```py"),
            CompletionContext::None
        );
        // A longer fence opens a cell as well (the one that can hold a ``` sample), and the
        // classifier already said this line opens a fence: it was offered nothing.
        for fence in ["````{py", "~~~~{py", "  ```{py"] {
            assert_eq!(
                ctx(fence, &format!("---\nt: x\n---\n\n{fence}")),
                CompletionContext::CellLanguage {
                    typed: "py".to_string()
                },
                "{fence}"
            );
        }
    }

    #[test]
    fn an_anchor_definition_offers_the_prefix_vocabulary() {
        assert_eq!(
            ctx(
                "# Scree plot {#fig-",
                "---\nt: x\n---\n\n# Scree plot {#fig-"
            ),
            CompletionContext::AnchorId {
                typed: "fig-".to_string()
            }
        );
        // A closed attribute block is not an id being typed.
        assert_eq!(
            ctx("# H {#sec-intro} ", "---\nt: x\n---\n\n# H {#sec-intro} "),
            CompletionContext::None
        );
    }

    #[test]
    fn an_input_control_offers_its_types() {
        assert_eq!(
            ctx("{{< input type=sl", "{{< input type=sl"),
            CompletionContext::InputType {
                typed: "sl".to_string()
            }
        );
        // A different shortcode's `type=` is not an input control.
        assert_eq!(
            ctx("{{< video type=x", "{{< video type=x"),
            CompletionContext::None
        );
    }

    #[test]
    fn detects_a_shortcode_path_and_not_a_stray_xref_in_it() {
        assert_eq!(
            ctx("{{< include intro", "{{< include intro"),
            CompletionContext::ShortcodePath {
                typed: "intro".to_string()
            }
        );
        // A `@` inside a path must not be read as an xref (shortcode is checked first).
        assert_eq!(
            ctx("{{< include a@b", "{{< include a@b"),
            CompletionContext::ShortcodePath {
                typed: "a@b".to_string()
            }
        );
        // Past the path token (a space after it) → no longer a path context.
        assert_eq!(
            ctx("{{< include part.tmd ", "{{< include part.tmd "),
            CompletionContext::None
        );
    }

    #[test]
    fn cite_wins_over_xref() {
        assert_eq!(ctx("see [@smi", "see [@smi"), CompletionContext::Cite);
        // A closed bracket is no longer a cite context.
        assert_eq!(
            ctx("see [@smith2020] and ", "see [@smith2020] and "),
            CompletionContext::None
        );
    }

    #[test]
    fn detects_an_xref_but_not_an_email() {
        assert_eq!(
            ctx("as in @fig-", "as in @fig-"),
            CompletionContext::Xref {
                typed: "fig-".to_string()
            }
        );
        assert_eq!(ctx("mail me a@b", "mail me a@b"), CompletionContext::None);
    }

    fn div_attr(classes: &[&str], typed: &str) -> CompletionContext {
        CompletionContext::DivAttrKey {
            classes: classes.iter().map(|c| c.to_string()).collect(),
            typed: typed.to_string(),
        }
    }

    /// An attribute slot in a `::: {…}` list, with the classes carried along — they are what
    /// narrows the offer, since `divs.rs` dispatches on class.
    #[test]
    fn detects_a_div_attribute_key() {
        assert_eq!(
            ctx("::: {.theorem ", "::: {.theorem "),
            div_attr(&["theorem"], "")
        );
        assert_eq!(
            ctx("::: {.callout-note ti", "::: {.callout-note ti"),
            div_attr(&["callout-note"], "ti")
        );
        // A bare (undotted) class is a class to `parse_attrs`, so it must be one here too.
        assert_eq!(
            ctx("::: {columns nc", "::: {columns nc"),
            div_attr(&["columns"], "nc")
        );
        // Indented, and a longer fence: both are the same fence to the renderer.
        assert_eq!(
            ctx("  :::: {.step li", "  :::: {.step li"),
            div_attr(&["step"], "li")
        );
    }

    /// The quoted-value cases, which are where a hand-rolled whitespace split goes wrong.
    #[test]
    fn a_quoted_div_value_neither_ends_the_list_nor_becomes_a_class() {
        // Inside the value: an attribute-key list is noise there.
        assert_eq!(
            ctx(
                "::: {.callout-note title=\"a b",
                "::: {.callout-note title=\"a b"
            ),
            CompletionContext::None
        );
        // Closed again: back to a key slot, and `b"` must NOT have become a class.
        assert_eq!(
            ctx(
                "::: {.callout-note title=\"a b\" ic",
                "::: {.callout-note title=\"a b\" ic"
            ),
            div_attr(&["callout-note"], "ic")
        );
    }

    /// The three positions that must NOT become an attribute key.
    #[test]
    fn a_div_attribute_key_does_not_swallow_its_neighbours() {
        // Still typing the value, not a new key.
        assert_eq!(
            ctx("::: {.step lines=", "::: {.step lines="),
            CompletionContext::None
        );
        // The brace closed: the cursor is in prose on the fence line.
        assert_eq!(
            ctx("::: {.callout-note} and ti", "::: {.callout-note} and ti"),
            CompletionContext::None
        );
        // A bare first token is a CLASS being typed, not a key.
        assert_eq!(ctx("::: {colu", "::: {colu"), CompletionContext::None);
        // Prose that merely contains a brace is not a fence.
        assert_eq!(ctx("see {a ti", "see {a ti"), CompletionContext::None);
    }

    /// An `#id` in a LATER attribute slot. `detect_anchor_id` matches a literal `{#`, so
    /// `::: {.theorem #thm-` used to answer nothing — the same one-slot limit the class
    /// detector was fixed for.
    #[test]
    fn detects_an_anchor_id_in_a_later_div_slot() {
        assert_eq!(
            ctx("::: {.theorem #thm-", "::: {.theorem #thm-"),
            CompletionContext::AnchorId {
                typed: "thm-".to_string()
            }
        );
        // The first slot still works (it always did, via the `{#` path).
        assert_eq!(
            ctx("::: {#thm-", "::: {#thm-"),
            CompletionContext::AnchorId {
                typed: "thm-".to_string()
            }
        );
    }

    #[test]
    fn detects_a_div_class() {
        assert_eq!(
            ctx("::: {.callout-", "::: {.callout-"),
            CompletionContext::DivClass
        );
        assert_eq!(ctx(":::{.col", ":::{.col"), CompletionContext::DivClass);
    }

    // A class is completable at every attribute slot, not just the first: `divs.rs` joins a
    // `Vec` of classes, so `{.a .b}` is rendered syntax. Previously only the opening class
    // completed, because the check demanded `{` immediately before the `.`.
    #[test]
    fn detects_a_div_class_after_earlier_attributes() {
        for line in [
            "::: {.theorem .",
            "::: {.theorem .pro",
            "::: {.theorem #thm-a .",
            ":::{.a .b .c",
        ] {
            assert_eq!(ctx(line, line), CompletionContext::DivClass, "line: {line}");
        }
        // Still not a class list: a bare dotted word in prose, and an attribute brace with
        // no `:::` fence in front of it.
        for line in ["see the .foo", "{.foo", "text {.a .b"] {
            assert_eq!(ctx(line, line), CompletionContext::None, "line: {line}");
        }
    }

    // The CLOSING `---` is the front-matter boundary, not a key position. It is all `-`,
    // which `is_id_char` admits, so typing it used to pop the whole front-matter key list.
    #[test]
    fn the_closing_frontmatter_delimiter_is_not_a_key_position() {
        for closer in ["-", "--", "---", "..."] {
            let doc = format!("---\ntitle: Hi\n{closer}");
            assert_eq!(
                ctx(closer, &doc),
                CompletionContext::None,
                "closer: {closer}"
            );
        }
        // A real key position in the same buffer still completes.
        assert_eq!(
            ctx_fm("dat", "---\ntitle: Hi\ndat"),
            CompletionContext::FrontmatterKey { parent: None }
        );
        // And a blank line inside the block still offers keys.
        assert_eq!(
            ctx_fm("", "---\ntitle: Hi\n"),
            CompletionContext::FrontmatterKey { parent: None }
        );
    }

    /// What the cursor's line is decides which vocabularies apply, before any of them is
    /// tried (audit 2026-09-24, scanners #10 and B2): prose completions leaked into code
    /// cells (an `@` in a `{python}` cell offered cross-references), `#|` options were
    /// offered in display blocks and below a cell's code, where the render reads none, and a
    /// ``` inside a `~~~` block ended math completion for the rest of the file.
    #[test]
    fn the_cursors_line_decides_which_vocabulary_applies() {
        // Code in a cell, and a comment: no prose vocabulary at all.
        for (line, doc) in [
            ("x = @fig-", "```{python}\nx = 1\nx = @fig-"),
            ("@fig-", "```{python}\n@fig-"),
            ("s = [@", "```{python}\nx = 1\ns = [@"),
            ("{{< inc", "```{python}\nx = 1\n{{< inc"),
            ("@fig-", "<!--\n@fig-"),
        ] {
            assert_eq!(ctx(line, doc), CompletionContext::None, "{doc:?}");
        }
        // Options only in the leading block of a cell the render runs.
        assert_eq!(ctx("#| ec", "~~~{python}\n#| ec"), option("python"));
        // The keys set above ride along too, so a key is not offered a second time.
        assert_eq!(
            ctx("#| ec", "```{python}\n#| echo: false\n#| ec"),
            CompletionContext::CellOption {
                lang: "python".to_string(),
                set: vec!["echo".to_string()],
            }
        );
        // The enclosing cell's language rides along, so the offer can be filtered by it.
        assert_eq!(ctx("//| na", "```{js}\n//| na"), option("js"));
        for doc in [
            "```python\n#| ec",
            "```{.python}\n#| ec",
            "```{python}\nx = 1\n#| ec",
            "> ```{python}\n> #| ec",
        ] {
            assert_eq!(ctx("#| ec", doc), CompletionContext::None, "{doc:?}");
        }
        // Math is read on markdown lines, whatever a code block above holds.
        assert_eq!(ctx(r"$\al", "~~~\n```\n~~~\n\n$\\al"), math(r"\al"));
        assert_eq!(ctx(r"\al", "```\n$$\n```\n\n\\al"), CompletionContext::None);
    }

    #[test]
    fn cell_option_only_inside_a_code_cell() {
        let doc_in = "```{python}\n#| ec";
        assert_eq!(ctx("#| ec", doc_in), option("python"));
        // Same line, but no open fence above → not a cell option.
        assert_eq!(ctx("#| ec", "#| ec"), CompletionContext::None);
    }

    #[test]
    fn frontmatter_key_value_and_nested_parent() {
        // Key position (bare word, no colon).
        assert_eq!(
            ctx_fm("titl", "---\ntitl"),
            CompletionContext::FrontmatterKey { parent: None }
        );
        // Value position for a closed-set key.
        assert_eq!(
            ctx_fm("format: de", "---\nformat: de"),
            CompletionContext::FrontmatterValue {
                key: "format".to_string(),
                typed: "de".to_string()
            }
        );
        // A key nested under `listing:`.
        assert_eq!(
            ctx_fm("  ec", "---\nlisting:\n  ec"),
            CompletionContext::FrontmatterKey {
                parent: Some("listing".to_string())
            }
        );
        // Outside the front-matter block, a bare word is nothing.
        assert_eq!(ctx("titl", "# Heading\n\ntitl"), CompletionContext::None);
    }

    /// CommonMark ends a line at a lone `\r` too (see `lsp_pos::lines`), and the four
    /// document-prefix scanners must count lines the same way the rest of the server does:
    /// a `split('\n')` read each buffer below as ONE line, so the front matter was prose,
    /// the open fence was invisible, and both ancestor-key walks found nothing.
    #[test]
    fn a_lone_cr_buffer_is_read_as_its_commonmark_lines() {
        // The `---` opener is its own line, so the cursor after it is in front matter.
        assert_eq!(
            ctx_fm("author: ", "---\rtitle: x\rauthor: "),
            CompletionContext::FrontmatterValue {
                key: "author".to_string(),
                typed: String::new()
            }
        );
        // The fence above the cursor's line opened a code cell.
        assert_eq!(ctx("#| ec", "```{python}\r#| ec"), option("python"));
        // `listing:` is the less-indented ancestor key of the current line.
        assert_eq!(
            nested_parent("---\rlisting:\r  ec").as_deref(),
            Some("listing")
        );
        // The YAML list item completes under `bibliography:`, a path-valued key.
        assert_eq!(
            enclosing_path_key("---\rbibliography:\r  - re"),
            Some(PathKind::Bibliography)
        );
    }

    /// The anchors offered after `@` are the ones the page defines (audit 2026-09-24,
    /// scanners #6): a cell's label too, and never one shown in a code sample.
    #[test]
    fn harvest_anchor_ids_offers_what_the_page_defines() {
        let text = "![a](a.png){#fig-a}\n\n```markdown\n![s](s.png){#fig-sample}\n```\n\n\
                    ```{python}\n#| label: fig-cell\nx = 1\n```\n\n![x](i.png){#fig-1}\n\n\
                    ![again](a.png){#fig-a}\n";
        assert_eq!(harvest_anchor_ids(text), ["fig-1", "fig-a", "fig-cell"]);
    }

    /// Every trigger in `detect_context` is decided from the *end* of the line prefix, so its
    /// edges are "one character before the trigger completes" and "one character past the token".
    /// The 2026-07-27 mutation round found 24 survivors across these deciders because the tests
    /// above only ever pass a prefix sitting comfortably in the middle of a context. This table is
    /// written the other way round: every row is an edge, and the rows that expect `None` are the
    /// ones that matter most, since a mutated boundary shows up as a context appearing too early
    /// or lasting too long.
    ///
    /// Written as an explicit table rather than a mechanical sweep on purpose — an expectation
    /// computed from the prefix would just re-derive the implementation and could not fail.
    #[test]
    fn every_completion_trigger_is_pinned_one_character_either_side_of_its_edge() {
        const FM: &str = "---\n"; // an open front-matter block, for the key/value rows
        const CELL: &str = "```{python}\n"; // an open code cell, for the cell-option rows
        // (document text *before* the current line, the line prefix at the cursor, expected)
        let cases: Vec<(&str, &str, CompletionContext)> = vec![
            // --- shortcode NAME: an unfinished `{{<` is a name being typed, not nothing.
            // Both of these used to be `None`, which is what made `{{<` a dead keystroke:
            // an author had to already know the four shortcode names to type one.
            (
                "",
                "{{<",
                CompletionContext::ShortcodeName {
                    typed: String::new(),
                },
            ),
            (
                "",
                "{{< inc",
                CompletionContext::ShortcodeName {
                    typed: "inc".to_string(),
                },
            ),
            // A finished name (space after it) is a path position, not a name position.
            (
                "",
                "{{< include",
                CompletionContext::ShortcodeName {
                    typed: "include".to_string(),
                },
            ),
            (
                "",
                "{{< include ",
                CompletionContext::ShortcodePath {
                    typed: String::new(),
                },
            ),
            // One space past the path token, and the closer, are both outside it.
            ("", "{{< include a ", CompletionContext::None),
            ("", "{{< include a>", CompletionContext::None),
            ("", "{{< inclu x", CompletionContext::None),
            ("", "{{ include x", CompletionContext::None),
            // All three characters of the `{{<` opener are load-bearing and must be checked at
            // their own offsets: a lone `{`, or `{{` with the wrong third character, is not one.
            ("", "{x< include a", CompletionContext::None),
            ("", "{{x include a", CompletionContext::None),
            // A `{` *inside* the path must not be mistaken for the start of a new opener, which
            // is what makes "the last `{{<`" a scan for the whole three-character sequence.
            (
                "",
                "{{< include a{b",
                CompletionContext::ShortcodePath {
                    typed: "a{b".to_string(),
                },
            ),
            // Only the *last* `{{<` can still be an open path token.
            (
                "",
                "{{< include a >}} {{< include b",
                CompletionContext::ShortcodePath {
                    typed: "b".to_string(),
                },
            ),
            // --- citation: open on `[@`, closed by `]`, and the last `[@` wins
            ("", "see [@", CompletionContext::Cite),
            ("", "see [@a]", CompletionContext::None),
            ("", "see [@a] [@b", CompletionContext::Cite),
            // --- xref: a bare `@` is already a context; an email local part never is
            (
                "",
                "@",
                CompletionContext::Xref {
                    typed: String::new(),
                },
            ),
            ("", "a@b", CompletionContext::None),
            // --- div class: needs exactly three colons, then `{.`
            ("", ":::{.", CompletionContext::DivClass),
            ("", "::: {.", CompletionContext::DivClass),
            ("", ":::  {.", CompletionContext::DivClass),
            ("", "::{.", CompletionContext::None),
            ("", ":::{", CompletionContext::None),
            // `{` followed by something that is neither `.` nor an id char: the `.` test and the
            // `{` test are separate rejections, not one.
            ("", ":::{:", CompletionContext::None),
            // Only whitespace before the `{.`: the look-back for the colons must stop at the
            // start of the line rather than walking off it.
            ("", " {.", CompletionContext::None),
            // An indented div opener. The three colons are located relative to the `{`, so
            // each of their offsets has to be counted, not divided. (Four spaces would make
            // the line indented code, which is not a div.)
            ("", "   :::{.", CompletionContext::DivClass),
            // --- cell option: only inside an open fence, and only in key position
            (CELL, "#|", option("python")),
            (CELL, "//| ec", option("python")),
            // Past the key, into the value: no longer a cell-option key position.
            (CELL, "#| ec: 1", CompletionContext::None),
            // The same line with no open fence above it is not a cell option at all.
            ("", "#| ec", CompletionContext::None),
            // --- front matter: the block must be open, and `key:` splits key from value
            (FM, "", CompletionContext::FrontmatterKey { parent: None }),
            (
                FM,
                "format:",
                CompletionContext::FrontmatterValue {
                    key: "format".to_string(),
                    typed: String::new(),
                },
            ),
            // A value is a single token: a space inside it means we are past it.
            (FM, "format: a b", CompletionContext::None),
            (FM, ":", CompletionContext::None),
            (
                "---\nlisting:\n",
                "  echo",
                CompletionContext::FrontmatterKey {
                    parent: Some("listing".to_string()),
                },
            ),
            // A *sibling* key at the same indent sits between the cursor and the parent. The
            // look-back has to step over it and keep going: stopping at an equal indent, or
            // mis-measuring either indent, would report `echo` as the parent instead of `listing`.
            (
                "---\nlisting:\n  echo: true\n",
                "  ca",
                CompletionContext::FrontmatterKey {
                    parent: Some("listing".to_string()),
                },
            ),
            // An indented key in *value* position: the leading whitespace must be skipped before
            // the key is read, or an indented `key:` looks like no key at all.
            (
                "---\nlisting:\n",
                "  echo: tru",
                CompletionContext::FrontmatterValue {
                    key: "echo".to_string(),
                    typed: "tru".to_string(),
                },
            ),
            // A blank line between the parent and the child must not break the look-back.
            (
                "---\nlisting:\n\n",
                "  echo",
                CompletionContext::FrontmatterKey {
                    parent: Some("listing".to_string()),
                },
            ),
            // Indented under a key that is not a recognized nested parent.
            (
                "---\ntitle: x\n",
                "  echo",
                CompletionContext::FrontmatterKey { parent: None },
            ),
            // Below the closing fence the block is shut, so a bare word is prose.
            ("---\ntitle: x\n---\n", "titl", CompletionContext::None),
        ];

        for (before, line_prefix, want) in &cases {
            let doc_prefix = format!("{before}{line_prefix}");
            // A row inside an open front matter is inside a block closed after the cursor
            // line, since core's splitter reads no block that never closes.
            let got = if before.starts_with(FM) && !before[FM.len()..].contains("---") {
                ctx_fm(line_prefix, &doc_prefix)
            } else {
                ctx(line_prefix, &doc_prefix)
            };
            assert_eq!(
                &got, want,
                "line prefix {line_prefix:?} (doc {doc_prefix:?})"
            );
        }
    }

    #[test]
    fn shortcode_path_candidates_sorts_dirs_then_tmd_files() {
        let entries = vec![
            DirEntry {
                name: "intro.tmd".to_string(),
                is_dir: false,
            },
            DirEntry {
                name: "chapters".to_string(),
                is_dir: true,
            },
            DirEntry {
                name: "target".to_string(),
                is_dir: true,
            }, // ignored
            DirEntry {
                name: ".hidden".to_string(),
                is_dir: false,
            },
            DirEntry {
                name: "notes.txt".to_string(),
                is_dir: false,
            }, // non-.tmd
        ];
        let got = shortcode_path_candidates(&entries, "", "partial");
        assert_eq!(
            got,
            vec![
                PathCandidate {
                    value: "chapters/".to_string(),
                    detail: "directory".to_string()
                },
                PathCandidate {
                    value: "intro.tmd".to_string(),
                    detail: "partial".to_string()
                },
            ]
        );
        // A dir prefix in `typed` is preserved on the insert value.
        let got2 = shortcode_path_candidates(
            &[DirEntry {
                name: "a.tmd".to_string(),
                is_dir: false,
            }],
            "sub/a",
            "partial",
        );
        assert_eq!(got2[0].value, "sub/a.tmd");

        // The dotfile policy, in both directions. The `.hidden` entry above cannot show it: a
        // non-`.tmd` file never reaches the output whether the dot filter ran or not, so deleting
        // the filter's negation changed nothing observable and the mutant survived. A dotfile that
        // *is* a `.tmd` is what makes the rule testable.
        let dotted = vec![
            DirEntry {
                name: ".draft.tmd".to_string(),
                is_dir: false,
            },
            DirEntry {
                name: "intro.tmd".to_string(),
                is_dir: false,
            },
        ];
        let values = |typed: &str| -> Vec<String> {
            shortcode_path_candidates(&dotted, typed, "partial")
                .into_iter()
                .map(|c| c.value)
                .collect()
        };
        // Not typing a dot: the dotfile is hidden.
        assert_eq!(values(""), vec!["intro.tmd".to_string()]);
        // Explicitly typing a dot: the dotfile is offered.
        assert_eq!(values(".d"), vec![".draft.tmd".to_string()]);
    }

    /// Every offered path key is a key the tool still has.
    ///
    /// **The defect (Fable audit FA18).** `PATH_KEYS` listed `css` and all three
    /// `include-*` keys, every one of them retired, so completing a value under one
    /// inserted a path the same server's lint then squiggled. Nothing derived the list and
    /// nothing pinned it, which is how it survived two retirement waves.
    ///
    /// Checked against the OFFERED keys, because a key completion does not offer is a key
    /// whose value position the author cannot reach from here either.
    #[test]
    fn path_keys_are_live_front_matter_keys() {
        let offered = taliesin_core::vocab::frontmatter_keys(None).expect("the top-level keys");
        assert!(!offered.is_empty(), "no offered keys, so this pins nothing");
        for (key, _) in PATH_KEYS {
            assert!(
                offered.iter().any(|(k, _)| k == key),
                "`{key}` offers path completion but is not a front-matter key any more \
                 (offered: {offered:?})"
            );
        }
    }

    #[test]
    fn completion_offers_nested_frontmatter_keys() {
        let uri = Url::parse("file:///tmp/tali-lsp-comp-fm.tmd").unwrap();
        // Line 2 is an indented key position under `listing:`.
        let text = "---\nlisting:\n  \n---\n\nBody.\n".to_string();
        let docs = docs_of(&uri, &text);

        let items = complete_at(&docs, &uri, 2, 2);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        let contents = items
            .iter()
            .find(|i| i.label == "contents")
            .unwrap_or_else(|| panic!("expected a `listing:` child key, got {labels:?}"));
        assert!(
            !items.iter().any(|i| i.label == "sort"),
            "a retired sub-key must never be OFFERED: {labels:?}"
        );
        // Every item carries its kind, which is what the editor draws an icon from and
        // sorts by; without one the list degrades to undifferentiated text.
        assert_eq!(
            contents.kind,
            Some(lsp_types::CompletionItemKind::PROPERTY),
            "a front-matter key completes as a property"
        );
    }

    // A front-matter key with a closed value set completes its values. The table this read
    // (`frontmatterValues`) had left the vocabulary with `format:` and `theme:`, and a
    // string-keyed read of a missing JSON key is `Null`, so every value position answered an
    // empty list (audit 2026-09-24, Part K).
    #[test]
    fn a_front_matter_value_position_offers_the_keys_closed_set() {
        let uri = Url::parse("file:///tmp/tali-lsp-fm-values.tmd").unwrap();
        let text = "---\ntoc: \ndraft: t\nlisting:\n  type: \n---\n\nBody.\n";
        let docs = std::collections::HashMap::from([(uri.clone(), text.to_string())]);
        let values =
            |line: u32, character: u32| -> Vec<(String, Option<lsp_types::CompletionItemKind>)> {
                match resolve_completion(&docs, &complete_params(&uri, line, character)) {
                    Some(lsp_types::CompletionResponse::Array(items)) => {
                        items.into_iter().map(|i| (i.label, i.kind)).collect()
                    }
                    other => panic!("expected a completion list, got {other:?}"),
                }
            };
        let v = |s: &str| (s.to_string(), Some(lsp_types::CompletionItemKind::VALUE));
        assert_eq!(values(1, 5), [v("true"), v("false")], "`toc: `");
        assert_eq!(
            values(2, 8),
            [v("true")],
            "`draft: t` narrows to what was typed"
        );
        assert_eq!(values(4, 8), [v("list")], "`listing: type: `");
    }

    // A cell is offered only the options that act on its language, and `label:` only the
    // prefixes that number a cell. Each one withheld is one `render/validate.rs` warns about,
    // so accepting the editor's own suggestion used to draw that warning straight away.
    #[test]
    fn a_cell_offers_only_the_options_that_act_on_it() {
        let uri = Url::parse("file:///tmp/tali-lsp-cell-options.tmd").unwrap();
        let lines = [
            "```{js}",
            "//| ",
            "//| label: ",
            "//| echo: ",
            "```",
            "",
            "```{python}",
            "#| ",
            "#| label: ",
            "```",
            "",
            "# Intro {#",
            "",
            "```{python}",
            "#| echo: false",
            "#| ",
            "```",
            "",
            "```{bash}",
            "#| ",
            "```",
        ];
        let text = format!("{}\n", lines.join("\n"));
        let docs = std::collections::HashMap::from([(uri.clone(), text)]);
        let offered = |line: usize| -> Vec<String> {
            let character = lines[line].len() as u32;
            match resolve_completion(&docs, &complete_params(&uri, line as u32, character)) {
                Some(lsp_types::CompletionResponse::Array(items)) => {
                    items.into_iter().map(|i| i.label).collect()
                }
                None => Vec::new(),
                other => panic!("expected a completion list, got {other:?}"),
            }
        };
        let js = offered(1);
        for key in ["name", "viewof", "input", "label"] {
            assert!(js.iter().any(|l| l == key), "`{key}` on {{js}}: {js:?}");
        }
        assert!(!js.iter().any(|l| l == "echo"), "`echo` on {{js}}: {js:?}");
        let python = offered(7);
        for key in ["echo", "label"] {
            assert!(
                python.iter().any(|l| l == key),
                "`{key}` on {{python}}: {python:?}"
            );
        }
        for key in ["name", "viewof", "input"] {
            assert!(
                !python.iter().any(|l| l == key),
                "`{key}` on {{python}}: {python:?}"
            );
        }
        for line in [2, 8] {
            let mut prefixes = offered(line);
            prefixes.sort();
            assert_eq!(prefixes, ["fig-", "lst-", "tbl-"], "`{}`", lines[line]);
        }
        assert_eq!(offered(3), Vec::<String>::new(), "a value for an inert key");
        // The other side of the shared anchor-prefix list: a prose `{#` still gets them all.
        let mut prose = offered(11);
        prose.sort();
        assert_eq!(prose, ["eq-", "fig-", "lst-", "tbl-"], "prose `{{#`");
        // A key the cell already set is not offered again: render reads the first one.
        let repeated = offered(15);
        assert!(
            !repeated.iter().any(|l| l == "echo"),
            "echo set above: {repeated:?}"
        );
        assert!(repeated.iter().any(|l| l == "label"), "{repeated:?}");
        let bash = offered(19);
        assert!(bash.iter().any(|l| l == "echo"), "{bash:?}");
    }

    // Stepless math completion. The author who knows the symbol is called "alpha" should not
    // also have to know it needs a leading backslash. The edit must REPLACE the bare token:
    // appending would leave `alp\alpha`.
    #[test]
    fn completion_offers_a_math_command_for_a_bare_token() {
        let uri = Url::parse("file:///tmp/tali-lsp-comp-stepless.tmd").unwrap();
        let text = "Let $alp$ stand.\n".to_string();
        let docs = docs_of(&uri, &text);

        // `$` opens at char 4, so char 8 sits just past the `p` of `alp`.
        let items = complete_at(&docs, &uri, 0, 8);
        let alpha = items
            .iter()
            .find(|i| i.label == "\\alpha")
            .unwrap_or_else(|| panic!("a bare `alp` in math should offer `\\alpha`: {items:?}"));
        let Some(lsp_types::CompletionTextEdit::Edit(edit)) = &alpha.text_edit else {
            panic!("the item must carry a text edit, so the typed token is replaced");
        };
        assert_eq!(edit.new_text, "\\alpha");
        assert_eq!(
            (edit.range.start.character, edit.range.end.character),
            (5, 8),
            "the edit must replace the typed `alp` rather than append after it"
        );
    }

    // The vocabulary carries every symbol's glyph, which makes the glyph a legitimate query:
    // an author who can produce `α` should be able to turn it into `\alpha`.
    //
    // `filterText` is load-bearing here rather than decoration. The client re-filters the
    // server's list against the text in the edit range, so an item whose only match is its
    // glyph is dropped by VS CODE even though the server returned it — the failure would look
    // like the server never answered.
    #[test]
    fn completion_finds_a_math_command_by_its_glyph() {
        let uri = Url::parse("file:///tmp/tali-lsp-comp-glyph.tmd").unwrap();
        let text = "Let $α$ stand.\n".to_string();
        let docs = docs_of(&uri, &text);

        // `α` is one UTF-16 unit, so the cursor just past it is char 6.
        let items = complete_at(&docs, &uri, 0, 6);
        let alpha = items
            .iter()
            .find(|i| i.label == "\\alpha")
            .unwrap_or_else(|| panic!("the glyph `α` should find `\\alpha`: {items:?}"));
        assert!(
            alpha
                .filter_text
                .as_deref()
                .is_some_and(|f| f.contains('α')),
            "the glyph must be in filterText or the client drops the item: {:?}",
            alpha.filter_text
        );
    }

    // Same axis for cross-reference ids, which are the higher-traffic half: an author types
    // `@fig` to narrow a long list, and a filter that drops everything (or filters nothing)
    // is equally useless.
    #[test]
    fn completion_filters_xref_targets_by_the_typed_prefix() {
        let uri = Url::parse("file:///tmp/tali-lsp-comp-xref-typed.tmd").unwrap();
        let text = "![A scree plot](img.png){#fig-scree}\n\n$$x = 1$$ {#eq-intro}\n\nSee @fig\n"
            .to_string();
        let docs = docs_of(&uri, &text);

        // Cursor at the end of `See @fig` on line 4.
        let items = complete_at(&docs, &uri, 4, 8);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert!(
            labels.contains(&"fig-scree"),
            "a target matching the typed prefix should survive, got {labels:?}"
        );
        assert!(
            !labels.contains(&"eq-intro"),
            "a target that does not match the typed prefix should be filtered out, got \
             {labels:?}"
        );
    }

    // A target the render has no number for falls back to the generic detail rather than
    // rendering its label with the number missing — "Theorem " with a trailing space is what
    // the guard in `merged_xref_targets` exists to prevent.
    //
    // The case this used to drive was `theorems: numbered: false`, retired 2026-08-02. The
    // live route is now the buffer-anchor half of the union: `harvest_anchor_ids` offers an
    // anchor as soon as it is typed, before anything numbers it — which is also what an
    // author sees mid-edit. (The render's own empty-number arm is defensive rather than
    // document-reachable now: something that is not numbered, such as a `.proof`, registers
    // no xref entry at all rather than an empty one. The arm is kept as such.)
    #[test]
    fn completion_detail_stays_generic_for_a_target_with_no_number() {
        let uri = Url::parse("file:///tmp/tali-lsp-comp-unnumbered.tmd").unwrap();
        // `#fig-key` on a span: a real xref prefix, harvested from the buffer, but attached
        // to nothing the render numbers (a span is not a float). It was `#thm-key` until
        // 2026-08-18; once the seven theorem prefixes were cut, `thm` was no longer a
        // prefix at all, so this went on passing while testing the UNKNOWN-prefix path
        // instead of the one it documents.
        let text = "---\ntitle: T\n---\n\n[anchored]{#fig-key}\n\nSee @\n".to_string();
        let docs = docs_of(&uri, &text);

        // Cursor right after the `@` on line 6.
        let items = complete_at(&docs, &uri, 6, 5);
        let hit = items
            .iter()
            .find(|i| i.label == "fig-key")
            .expect("the unnumbered target's anchor should still be offered");
        assert_eq!(
            hit.detail.as_deref(),
            Some("cross-reference target"),
            "a target with no number must not claim a label"
        );
    }

    // A shortcode path completion inside a subdirectory: the directory prefix decides which
    // directory is listed, and the item is a full `TextEdit` replacing the whole typed path
    // (label/kind/detail/filterText/textEdit), so descending overwrites rather than appends.
    #[test]
    fn completion_offers_a_shortcode_path_inside_a_subdirectory() {
        let dir = TempDir::new();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/part.tmd"), "Shared prose.\n").unwrap();
        let doc = dir.join("book.tmd");
        let text = "{{< include sub/\n".to_string();
        std::fs::write(&doc, &text).unwrap();
        let uri = Url::from_file_path(&doc).unwrap();
        let docs = docs_of(&uri, &text);

        // Cursor at the end of `{{< include sub/` (16 characters) on line 0.
        let items = complete_at(&docs, &uri, 0, 16);
        assert_eq!(
            items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
            vec!["sub/part.tmd"],
            "the subdirectory's own .tmd file is what should be offered"
        );
        let it = &items[0];
        assert_eq!(it.kind, Some(lsp_types::CompletionItemKind::FILE));
        assert_eq!(it.detail.as_deref(), Some("partial"));
        assert_eq!(
            it.filter_text.as_deref(),
            Some("sub/part.tmd"),
            "the filter text must be the full path, or the editor filters the leaf against \
             the whole typed prefix and hides the item"
        );
        match it.text_edit.as_ref().expect("a text edit") {
            lsp_types::CompletionTextEdit::Edit(e) => {
                assert_eq!(e.new_text, "sub/part.tmd");
                assert_eq!(
                    e.range,
                    lsp_types::Range::new(
                        lsp_types::Position::new(0, 12),
                        lsp_types::Position::new(0, 16)
                    ),
                    "the edit replaces the whole typed path, `sub/` included"
                );
            }
            other => panic!("expected a plain edit, got {other:?}"),
        }
    }

    #[test]
    fn completion_offers_xref_targets_with_labels() {
        let uri = Url::parse("file:///tmp/tali-lsp-comp-xref.tmd").unwrap();
        let text = "![A scree plot](img.png){#fig-scree}\n\nSee @\n".to_string();
        let docs = docs_of(&uri, &text);

        // Cursor right after the `@` on line 2.
        let items = complete_at(&docs, &uri, 2, 5);
        let hit = items
            .iter()
            .find(|i| i.label == "fig-scree")
            .expect("the buffer's fig anchor should be offered");
        assert_eq!(
            hit.detail.as_deref(),
            Some("Figure 1"),
            "expected the rendered label+number as detail"
        );
        // The prefix stubs are offered too.
        assert!(
            items.iter().any(|i| i.label == "fig-"),
            "expected the `fig-` stub"
        );
    }

    #[test]
    fn completion_offers_citation_keys_from_the_bib() {
        let dir = TempDir::new();
        std::fs::write(
            dir.join("refs.bib"),
            "@article{smith2020,\n  title = {A Study}\n}\n@book{jones19,\n}\n",
        )
        .unwrap();
        let doc = dir.join("paper.tmd");
        let text = "---\nbibliography: refs.bib\n---\n\nSee [@\n".to_string();
        std::fs::write(&doc, &text).unwrap();
        let uri = Url::from_file_path(&doc).unwrap();
        let docs = docs_of(&uri, &text);

        // Cursor right after `[@` on line 4.
        let items = complete_at(&docs, &uri, 4, 6);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert!(
            labels.contains(&"smith2020") && labels.contains(&"jones19"),
            "expected both citation keys, got {labels:?}"
        );
    }
}
