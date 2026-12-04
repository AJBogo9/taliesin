//! Diagnostics on the author's vocabulary and references: unknown keys, options and kinds,
//! located warnings, and the did-you-mean suggestions.

use crate::support::{TempDir, corpus_dir};
use std::path::Path;

/// An unknown callout kind warns (located at the div's opening fence) and still
/// renders with its given class (no render change).
#[test]
fn unknown_callout_kind_warns_and_still_renders() {
    let proj = TempDir::new();
    let src = "# T\n\nIntro.\n\n::: {.callout-nate}\nBody.\n:::\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("callout kind"))
        .expect("a warning for the unknown callout kind");
    assert_eq!(
        w.message,
        "unknown callout kind `nate` (did you mean `note`?)"
    );
    assert_eq!(
        w.line,
        Some(5),
        "located at the opening fence line, got: {w:?}"
    );
    // Render is unchanged: the class is still emitted verbatim.
    assert!(
        doc.body_html().contains("callout-nate"),
        "callout still renders"
    );
}

/// A callout kind this tool does not define still RENDERS unchanged, and only warns: the
/// render pipeline is purely diagnostic even for `important`/`caution`, which it did define
/// until 2026-08-03. The page keeps the class the author wrote; their own CSS can style it.
#[test]
fn a_callout_kind_the_tool_does_not_define_warns_and_still_renders() {
    let proj = TempDir::new();
    let src = "# T\n\nIntro.\n\n::: {.callout-important}\nBody.\n:::\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("callout kind"))
        .expect("a warning for the undefined callout kind");
    assert!(
        w.message.starts_with("unknown callout kind `important`"),
        "got: {}",
        w.message
    );
    assert_eq!(w.line, Some(5), "located at the opening fence line");
    assert!(
        doc.body_html().contains("callout-important"),
        "callout still renders"
    );
}

/// A recognized callout kind is silent.
#[test]
fn recognized_callout_kind_does_not_warn() {
    let proj = TempDir::new();
    let src = "# T\n\n::: {.callout-note}\nUse the thing.\n:::\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    assert!(
        !doc.warnings
            .iter()
            .any(|w| w.message.contains("callout kind")),
        "no callout-kind warning expected, got: {:?}",
        doc.warnings
    );
}

/// A div class and a callout kind are author text inside an attribute, so they are escaped
/// like every other attribute value. They were interpolated raw, so a `"` in either wrote
/// a second attribute: `::: {.callout-note"onclick="alert(1)}` shipped a live `onclick`,
/// the shape the fence-language fix closed at its own site. The generated title a callout
/// takes from its kind is escaped too, so `<b>` in a kind is text, not an element.
#[test]
fn a_quote_in_a_div_class_or_callout_kind_never_writes_an_attribute() {
    let proj = TempDir::new();
    let src = "# T\n\n::: {.callout-note\"onclick=\"alert(1)}\nBody.\n:::\n\n\
               ::: {.callout-x<b>y</b>}\nBody.\n:::\n\n\
               ::: {.callout-note\"onclick=\"alert(3) collapse=\"true\"}\nBody.\n:::\n\n\
               ::: {.a\"onmouseover=\"alert(2)}\nx\n:::\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    let html = doc.body_html();
    let mut classes = Vec::new();
    for tag in taliesin_core::render::tags(&html) {
        for a in taliesin_core::render::attrs(&tag) {
            assert!(
                !a.name.starts_with("on"),
                "an event handler was written: {}",
                tag.text
            );
            if a.name == "class" && a.value.contains('"') {
                classes.push(a.value.to_string());
            }
        }
        assert_ne!(tag.name, "b", "a kind became markup: {html}");
    }
    assert_eq!(
        classes,
        vec![
            "callout callout-note\"onclick=\"alert(1)",
            "callout callout-note\"onclick=\"alert(3) callout-collapse",
            "a\"onmouseover=\"alert(2)",
        ],
        "each class reads back exactly as the author wrote it"
    );
}

/// A typo'd cell option produces a located, click-to-source warning; the cell still
/// renders. (No kernel needed: the cell renders as source, and validation runs in the
/// render pass regardless of execution.)
#[test]
fn typo_cell_option_warns_with_location() {
    let proj = TempDir::new();
    let src = "# Title\n\nIntro.\n\n```{python}\n#| eccho: false\nprint(1)\n```\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("`eccho`"))
        .expect("a warning for the misspelled cell option");
    assert_eq!(
        w.message,
        "unknown cell option `eccho` (did you mean `echo`?)"
    );
    // The fence ```{python} is on line 5, so the option (next line) is line 6.
    assert_eq!(w.line, Some(6), "got: {w:?}");
}

/// A cell using only recognized options is silent.
#[test]
fn recognized_cell_options_do_not_warn() {
    let proj = TempDir::new();
    let src =
        "# T\n\n```{python}\n#| echo: false\n#| label: fig-x\n#| fig-cap: Cap\nprint(1)\n```\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    assert!(
        !doc.warnings
            .iter()
            .any(|w| w.message.contains("cell option")),
        "no cell-option warnings expected, got: {:?}",
        doc.warnings
    );
}

/// An option the cell's language never reads draws a located warning. The language comes
/// from the fence, so the same `echo: false` that hides a `{python}` cell's source is
/// reported on a `{js}` cell, whose source the page never shows while it runs.
#[test]
fn an_option_the_cell_language_never_reads_warns_with_location() {
    let proj = TempDir::new();
    let src =
        "# T\n\n```{python}\n#| echo: false\nx = 1\n```\n\n```{js}\n//| echo: false\nx\n```\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    let inert: Vec<_> = doc
        .warnings
        .iter()
        .filter(|w| w.message.contains("has no effect"))
        .map(|w| (w.message.as_str(), w.line))
        .collect();
    assert_eq!(
        inert,
        vec![(
            "`echo` has no effect on a `{js}` cell: a running `{js}` cell never shows its source",
            Some(9)
        )],
        "only the {{js}} cell's echo is inert, got: {:?}",
        doc.warnings
    );
}

/// A cell whose role is a listing (`label: lst-` or an `lst-cap`, where a `fig-` label or a
/// `fig-cap` wins) shows its source whatever `echo` says, in every language, so `echo` is
/// reported there with the listing as the reason. A figure or plain `{python}` cell reads
/// `echo`, so the same line is silent on each.
#[test]
fn echo_on_a_listing_is_reported_in_any_language_and_nowhere_else() {
    let proj = TempDir::new();
    let src = "# T\n\n```{js}\n//| label: lst-a\n//| echo: false\nconst JSSECRET = 1;\n```\n\n\
               ```{python}\n#| lst-cap: A listing\n#| echo: false\nPYSECRET = 2\n```\n\n\
               ```{python}\n#| label: fig-a\n#| lst-cap: Not a listing\n#| echo: false\nx = 1\n```\n\n\
               ```{python}\n#| echo: false\ny = 1\n```\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    let html: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        html.contains("JSSECRET") && html.contains("PYSECRET"),
        "a listing shows its source despite `echo: false`: {html}"
    );
    let inert: Vec<_> = doc
        .warnings
        .iter()
        .filter(|w| w.message.contains("has no effect"))
        .map(|w| (w.message.as_str(), w.line))
        .collect();
    let why = "`echo` has no effect on a listing: a listing always shows its source";
    assert_eq!(
        inert,
        [(why, Some(5)), (why, Some(11))],
        "got: {:?}",
        doc.warnings
    );
}

/// The Table arm executes only a kernel language. A `{js}` table cell never runs, so it
/// shows its source whatever `echo` says, and `echo` is reported with that reason. A
/// `{python}` table cell runs and `echo: false` hides its source, so the same line is
/// silent there.
#[test]
fn echo_on_a_table_cell_is_reported_only_where_the_table_arm_ignores_it() {
    let proj = TempDir::new();
    let src = "# T\n\n```{js}\n//| label: tbl-a\n//| echo: false\nconst JSSECRET = 1;\n```\n\n\
               ```{python}\n#| tbl-cap: A table\n#| echo: false\nPYSECRET = 2\n```\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    let html: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        html.contains("JSSECRET") && !html.contains("PYSECRET"),
        "the {{js}} table keeps its source and the {{python}} one hides it: {html}"
    );
    let inert: Vec<_> = doc
        .warnings
        .iter()
        .filter(|w| w.message.contains("has no effect"))
        .map(|w| (w.message.as_str(), w.line))
        .collect();
    assert_eq!(
        inert,
        [(
            "`echo` has no effect on a `{js}` table cell: it never runs, so it always shows its \
             source",
            Some(5)
        )],
        "got: {:?}",
        doc.warnings
    );
}

/// Render reads the first line that sets a key, so a later one is reported on its own line,
/// naming the first by the author's own line number in the author's own file. Through an
/// include, a buffer line would name the wrong line in a real, openable file.
#[test]
fn a_repeated_key_names_the_first_line_in_the_authors_own_file() {
    let proj = TempDir::new();
    proj.file("_site.yml", "title: T\n");
    proj.file(
        "_part.tmd",
        "Para.\n\n```{python}\n#| label: fig-z\n#| label: setup\nx = 1\n```\n",
    );
    let src = "# T\n\nIntro.\n\nMore.\n\n{{< include _part.tmd >}}\n";
    let doc = taliesin_core::render_document_scoped_with_site(src, &proj.0, None);
    let got: Vec<_> = doc
        .warnings
        .iter()
        .filter(|w| w.message.contains("repeated") || w.message.contains("setup"))
        .map(|w| {
            (
                w.message.as_str(),
                w.file.as_deref().is_some_and(|f| f.ends_with("_part.tmd")),
                w.line,
            )
        })
        .collect();
    assert_eq!(
        got,
        [(
            "repeated `label:`: only the first, on line 4, is read",
            true,
            Some(5)
        )],
        "got: {:?}",
        doc.warnings
    );
}

/// A broken cross-reference warning carries the source line of the block that
/// contains the dangling `@ref`, so the dev panel can jump to it.
#[test]
fn broken_crossref_warning_is_located() {
    let proj = TempDir::new();
    let doc = taliesin_core::render_document_scoped_with_site(
        "# Title\n\nIntro.\n\nSee @fig-nope for details.\n",
        &proj.0,
        None,
    );
    // Standalone docs surface broken xrefs via `validate_xrefs` (the server runs it
    // after site-wide resolution); exercise that path directly here.
    let xref_warnings = taliesin_core::cite::validate_xrefs(&doc.blocks, None);
    let located = xref_warnings
        .iter()
        .find(|w| w.message.contains("@fig-nope"))
        .expect("a broken-crossref warning for @fig-nope");
    assert!(
        located.line.is_some(),
        "broken-crossref warning should carry a line, got: {located:?}"
    );
}

/// An unknown-shortcode warning carries the line where the shortcode appears.
#[test]
fn unknown_shortcode_warning_is_located() {
    let proj = TempDir::new();
    let doc = taliesin_core::render_document_scoped_with_site(
        "# Title\n\nIntro.\n\n{{< videoo clip.mp4 >}}\n",
        &proj.0,
        None,
    );
    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("videoo"))
        .expect("an unknown-shortcode warning for `videoo`");
    assert_eq!(w.line, Some(5), "shortcode is on line 5, got: {w:?}");
}

/// A broken citation (a `@key` with a bibliography present but no matching entry)
/// carries the line of the block where the citation appears.
#[test]
fn broken_citation_warning_is_located() {
    let proj = TempDir::new();
    proj.file(
        "refs.bib",
        "@article{real, title={Real}, author={A}, year={2020}, journal={J}}\n",
    );
    let doc = taliesin_core::render_document_scoped_with_site(
        "---\nbibliography: refs.bib\n---\n\n# Title\n\nFirst para.\n\nSee [@missingkey] here.\n",
        &proj.0,
        None,
    );
    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("@missingkey"))
        .expect("a broken-citation warning for @missingkey");
    assert!(
        w.line.is_some(),
        "broken-citation warning should carry a line, got: {w:?}"
    );
}

// Pins taliesin's schema validators to corpus/diagnostics/typos.tmd: rendering it
// must produce exactly the expected click-to-source "unknown key" warnings, one per
// deliberately-misspelled key (front-matter top-level + nested, callout kind, cell
// option). This is the corpus pin for the nested-schema-validation epic.

#[test]
fn typos_doc_warns_exactly_on_each_unknown_key() {
    let dir = corpus_dir().join("diagnostics");
    let src = std::fs::read_to_string(dir.join("typos.tmd")).unwrap();
    let doc = taliesin_core::render_document_scoped_with_site(&src, &dir, None);
    let msgs: Vec<&str> = doc.warnings.iter().map(|w| w.message.as_str()).collect();

    let expected = [
        "unknown front-matter key `descripton` (did you mean `description`?)",
        "unknown listing key `max-itemz` (did you mean `max-items`?)",
        "unknown callout kind `nate` (did you mean `note`?)",
        "unknown cell option `labl` (did you mean `label`?)",
        "unknown div class `column-pag` (did you mean `column-page`?)",
        // No near neighbour, so no guess: `theorems` is far from every live key, and a
        // wrong rename is worse than none. An unknown PARENT key also takes its whole
        // nested block with it — one warning, not one per child, because the author
        // deletes the block rather than each line of it.
        "unknown front-matter key `theorems`",
    ];
    for e in expected {
        assert!(
            msgs.contains(&e),
            "missing warning:\n  {e}\ngot:\n{msgs:#?}"
        );
    }
    // No EXTRA "unknown ..." warnings beyond the pinned ones.
    let unknown = doc
        .warnings
        .iter()
        .filter(|w| w.message.starts_with("unknown "))
        .count();
    assert_eq!(
        unknown,
        expected.len(),
        "unexpected unknown-key warnings:\n{msgs:#?}"
    );

    // The body validators are click-to-source (located at the offending line).
    let cell = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("`labl`"))
        .unwrap();
    assert!(
        cell.line.is_some(),
        "cell-option warning should be located: {cell:?}"
    );
    let callout = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("`nate`"))
        .unwrap();
    assert!(
        callout.line.is_some(),
        "callout warning should be located: {callout:?}"
    );
    let div = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("`column-pag`"))
        .unwrap();
    assert!(
        div.line.is_some(),
        "div-class warning should be located: {div:?}"
    );

    // PL2: an empty `::: {.input name="k"}` div (reaching for a div instead of the shortcode)
    // renders nothing and is dropped — it must warn, located, pointing at the shortcode.
    let empty = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("empty `.input`"))
        .expect("an empty `.input` feature div must warn");
    assert!(
        empty.line.is_some() && empty.message.contains("{{< input"),
        "empty-div warning is located + points at the shortcode: {empty:?}"
    );
}

// Pins the did-you-mean suggestions on broken references to
// `corpus/diagnostics/refs.tmd`: a near-miss `@fig-` cross-reference and a
// near-miss `[@key]` citation each name the target the author meant, while a
// reference nothing resembles keeps its plain message.
//
// The two halves reach the author by different routes, which is why both are asserted
// here: a broken citation is warned by `render` (it lands in `doc.warnings`), whereas a
// broken cross-reference is warned by `cite::validate_xrefs`, which the servers call
// separately, after the cells have run.

fn messages(warnings: &[taliesin_core::render::Warning]) -> Vec<&str> {
    warnings.iter().map(|w| w.message.as_str()).collect()
}

#[test]
fn near_miss_references_suggest_the_intended_target() {
    let dir = corpus_dir().join("diagnostics");
    let src = std::fs::read_to_string(dir.join("refs.tmd")).unwrap();
    let doc = taliesin_core::render_document_scoped_with_site(&src, &dir, None);

    let xrefs = taliesin_core::cite::validate_xrefs(&doc.blocks, None);
    let xref_msgs = messages(&xrefs);
    for expected in [
        "broken cross-reference: @fig-reslts (did you mean `@fig-results`?)",
        "broken cross-reference: @fig-nonexistent (no such figure/table/\u{2026})",
    ] {
        assert!(
            xref_msgs.contains(&expected),
            "missing warning:\n  {expected}\ngot:\n{xref_msgs:#?}"
        );
    }
    assert_eq!(xrefs.len(), 2, "unexpected xref warnings:\n{xref_msgs:#?}");

    let cite_msgs = messages(&doc.warnings);
    for expected in [
        "broken citation: @bishop2006patern (did you mean `@bishop2006pattern`?)",
        "broken citation: @nosuchkey (not in the bibliography)",
    ] {
        assert!(
            cite_msgs.contains(&expected),
            "missing warning:\n  {expected}\ngot:\n{cite_msgs:#?}"
        );
    }

    // Every suggestion is click-to-source: the point is to jump to the typo.
    for w in xrefs.iter().filter(|w| w.message.contains("did you mean")) {
        assert!(w.line.is_some(), "unlocated suggestion: {}", w.message);
    }
}

// Item 128 (2026-07-28). A migrated document's internal links keep the extension the old
// tool used, and both link validators reported them as flatly broken while the renamed
// source sat in the same directory.
//
// Measured: **118 of 123** link errors on `rust-lang/book` (`.md`) and **10 of 11** on a real
// Quarto book (`.qmd`) were this one shape — `creators.qmd` reported broken with
// `creators.tmd` a page in the same site. That is a triage pass a stranger pays before any
// real work starts, on a project that is otherwise fine (item 133's pricing).
//
// The deliverable is a **suggestion, not a rewrite**, and the third row below is why: a `.md`
// link may point at a real shipped `.md` file, so rewriting would break a working link. The
// suggestion also lifts into the structured `suggestion.replacement` an agent or an editor
// quick fix applies, which is where the value actually lands.

/// A project whose links carry foreign extensions, with the renamed sources present and one
/// genuinely-shipped `.md` beside them.
fn fixture() -> TempDir {
    let dir = TempDir::new();
    std::fs::write(dir.join("_site.yml"), "title: Migrated\n").unwrap();
    std::fs::write(
        dir.join("index.tmd"),
        "---\ntitle: Intro\n---\n\nSee [creators](creators.qmd) and [one](ch01.md),\n\
         plus [notes](notes.md) which is a real file, and [gone](nowhere.qmd).\n",
    )
    .unwrap();
    for page in ["creators", "ch01"] {
        std::fs::write(
            dir.join(format!("{page}.tmd")),
            format!("---\ntitle: {page}\n---\n\nHi.\n"),
        )
        .unwrap();
    }
    std::fs::write(dir.join("notes.md"), "# real markdown\n").unwrap();
    dir
}

fn single_doc_warnings(dir: &Path) -> Vec<String> {
    let path = dir.join("index.tmd");
    let src = std::fs::read_to_string(&path).unwrap();
    let doc = taliesin_core::render_single_doc(&src, dir);
    taliesin_core::diagnostics::validate_local_links(&doc.blocks, dir)
        .iter()
        .map(|w| w.message.clone())
        .collect()
}

#[test]
fn a_single_doc_check_suggests_the_renamed_source() {
    let dir = fixture();
    let msgs = single_doc_warnings(&dir);
    let joined = msgs.join("\n");

    for (broken, suggested) in [("creators.qmd", "creators.tmd"), ("ch01.md", "ch01.tmd")] {
        let hit = msgs
            .iter()
            .find(|m| m.contains(broken))
            .unwrap_or_else(|| panic!("`{broken}` must still be reported broken:\n{joined}"));
        assert!(
            hit.contains(&format!("did you mean `{suggested}`?")),
            "`{broken}` must point at the renamed source: {hit}"
        );
    }

    // A real shipped `.md` is NOT broken, which is the reason this is a suggestion rather
    // than a rewrite. If this row ever fails, the fix is wrong, not this test.
    assert!(
        !joined.contains("notes.md"),
        "a `.md` link backed by a real file must not be reported at all:\n{joined}"
    );

    // A foreign-extension link with no renamed source behind it stays a bare error: a
    // suggestion nothing backs would be a guess.
    let gone = msgs
        .iter()
        .find(|m| m.contains("nowhere.qmd"))
        .expect("a genuinely missing target is still reported");
    assert!(
        !gone.contains("did you mean"),
        "no suggestion may be invented for a target that does not exist: {gone}"
    );
}

#[test]
fn a_site_check_suggests_the_renamed_source_too() {
    // The two validators are separate code paths answering the same question — the site one
    // resolves through the page registry — so both need the row, or a migration is still a
    // wall of bare errors whichever command the newcomer runs.
    let dir = fixture();
    let site = taliesin_core::Site::discover(&dir);
    let msgs: Vec<String> = site
        .validate_cross_page_links()
        .into_iter()
        .map(|(_rel, w)| w.message)
        .collect();
    let joined = msgs.join("\n");
    for (broken, suggested) in [("creators.qmd", "creators.tmd"), ("ch01.md", "ch01.tmd")] {
        let hit = msgs
            .iter()
            .find(|m| m.contains(broken))
            .unwrap_or_else(|| panic!("`{broken}` must be reported:\n{joined}"));
        assert!(
            hit.contains(&format!("did you mean `{suggested}`?")),
            "the site check must suggest the renamed source: {hit}"
        );
    }
    assert!(
        !joined.contains("notes.md"),
        "a real shipped `.md` is not broken in a site either:\n{joined}"
    );
}

/// A link from a subdirectory must resolve the way the *site* resolves it, not relative to the
/// project root: probing the wrong base would silently drop the suggestion exactly where a
/// real book (chapters in folders) needs it.
#[test]
fn the_suggestion_survives_a_link_from_a_subdirectory() {
    let dir = TempDir::new();
    std::fs::write(dir.join("_site.yml"), "title: Nested\n").unwrap();
    std::fs::write(dir.join("index.tmd"), "---\ntitle: Home\n---\n\nHome.\n").unwrap();
    std::fs::create_dir_all(dir.join("part")).unwrap();
    std::fs::write(
        dir.join("part/one.tmd"),
        "---\ntitle: One\n---\n\nNext: [two](two.qmd).\n",
    )
    .unwrap();
    std::fs::write(dir.join("part/two.tmd"), "---\ntitle: Two\n---\n\nHi.\n").unwrap();

    let site = taliesin_core::Site::discover(&dir);
    let msgs: Vec<String> = site
        .validate_cross_page_links()
        .into_iter()
        .map(|(_rel, w)| w.message)
        .collect();
    let hit = msgs
        .iter()
        .find(|m| m.contains("two.qmd"))
        .unwrap_or_else(|| panic!("the nested link must be reported: {msgs:?}"));
    assert!(
        hit.contains("did you mean `two.tmd`?"),
        "shown as the author wrote it (`two.qmd`, not `part/two.qmd`): {hit}"
    );
}
