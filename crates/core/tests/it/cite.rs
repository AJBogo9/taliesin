//! Bibliographies: their diagnostics and how entries render.

use crate::support::{TempDir, corpus_dir, find_tag, has_element, has_tag};
use std::fs;
use taliesin_core::render_document_scoped_with_site;

// `.bib` diagnostics (a duplicate key, a missing file) point at the front
// matter's `bibliography:` line so they are click-to-source, not unlocated.

#[test]
fn duplicate_bib_key_warning_points_at_the_bibliography_line() {
    let dir = TempDir::new();
    // Two `@book` entries share the key `dup` — the second wins with a warning.
    fs::write(
        dir.join("refs.bib"),
        "@book{dup, title={First}, year={2001}}\n@book{dup, title={Second}, year={2002}}\n",
    )
    .unwrap();
    // `bibliography:` sits on source line 3 (line 1 = `---`, line 2 = `title:`).
    let src = "---\ntitle: T\nbibliography: refs.bib\n---\n\nSee [@dup].\n";
    let doc = render_document_scoped_with_site(src, &dir, None);

    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("duplicate bibliography key"))
        .expect("expected a duplicate-key warning");
    assert_eq!(
        w.line,
        Some(3),
        "warning should point at `bibliography:` (line 3)"
    );
    assert_eq!(w.file, None, "location is in the previewed doc itself");
}

#[test]
fn missing_bib_file_warning_points_at_the_bibliography_line() {
    let dir = TempDir::new();
    // No refs.bib written: the declared file can't be read.
    let src = "---\ntitle: T\nbibliography: refs.bib\n---\n\nSee [@x].\n";
    let doc = render_document_scoped_with_site(src, &dir, None);

    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("bibliography file not found"))
        .expect("expected a missing-file warning");
    assert_eq!(
        w.line,
        Some(3),
        "warning should point at `bibliography:` (line 3)"
    );
}

#[test]
fn non_bib_bibliography_is_flagged_not_silently_ignored() {
    let dir = TempDir::new();
    // A CSL-YAML/JSON path (not `.bib`) is unsupported; it must warn (located at the
    // `bibliography:` line) rather than silently resolving no citations.
    let src = "---\ntitle: T\nbibliography: refs.yaml\n---\n\nSee [@x].\n";
    let doc = render_document_scoped_with_site(src, &dir, None);

    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("only BibTeX"))
        .expect("expected a non-.bib warning");
    assert!(
        w.message.contains("refs.yaml"),
        "names the path: {}",
        w.message
    );
    assert_eq!(
        w.line,
        Some(3),
        "warning should point at `bibliography:` (line 3)"
    );
}

/// Two `.bib` files are two files: an entry left unclosed at the end of the first cannot
/// swallow the first entry of the second, and the diagnostic names the file it is in.
/// The page's files used to be concatenated and parsed as one text (audit 2026-09-24 G3),
/// so `b1` vanished and the only message was "broken citation: @b1".
#[test]
fn an_unclosed_entry_is_confined_to_its_own_file_and_reported_there() {
    let dir = TempDir::new();
    fs::write(
        dir.join("a.bib"),
        "@article{a1, title={From a}, year={2001}}\n@article{a2, title={Unclosed}, year={2002}\n",
    )
    .unwrap();
    fs::write(
        dir.join("b.bib"),
        "@article{b1, title={First in b}, year={2003}}\n",
    )
    .unwrap();
    let src = "---\ntitle: T\nbibliography: [a.bib, b.bib]\n---\n\nSee [@a2] and [@b1].\n";
    let doc = render_document_scoped_with_site(src, &dir, None);
    let html = doc.body_html();
    assert!(html.contains("First in b"), "b1 resolves:\n{html}");
    assert!(
        !doc.warnings
            .iter()
            .any(|w| w.message.contains("broken citation")),
        "{:?}",
        doc.warnings
    );
    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("not closed"))
        .unwrap_or_else(|| panic!("no unclosed-entry warning: {:?}", doc.warnings));
    assert!(
        w.message.contains("a.bib") && w.message.contains("a2"),
        "{}",
        w.message
    );
    assert_eq!(w.line, Some(3), "located at `bibliography:`");
}

/// An `@string` macro nothing defines is reported, located, instead of silently printing
/// its name as the field's text (audit 2026-09-24, bibtex #20). BibTeX's predefined month
/// macros (`month = jan`) are defined, so they draw nothing.
#[test]
fn an_undefined_string_macro_is_reported_at_the_bibliography_line() {
    let dir = TempDir::new();
    fs::write(
        dir.join("refs.bib"),
        "@article{k, title={T}, journal=nosuch, month=jan, year=2020}\n",
    )
    .unwrap();
    let src = "---\ntitle: T\nbibliography: refs.bib\n---\n\nSee [@k].\n";
    let doc = render_document_scoped_with_site(src, &dir, None);
    let hits: Vec<_> = doc
        .warnings
        .iter()
        .filter(|w| w.message.contains("not defined"))
        .collect();
    assert_eq!(hits.len(), 1, "{:?}", doc.warnings);
    assert!(
        hits[0].message.contains("`nosuch`") && hits[0].message.contains("refs.bib"),
        "{}",
        hits[0].message
    );
    assert_eq!(hits[0].line, Some(3));
}

/// A `.bib` saved in Latin-1 (older JabRef and BibDesk defaults) exists, so "not found"
/// sent the author hunting for a typo in a path that was right (audit 2026-09-24, bibtex
/// #9). It is named for what it is. Decoding Latin-1 is not a feature: the fix is to save
/// the file as UTF-8.
#[test]
fn a_bib_that_is_not_utf8_is_reported_as_such_not_as_missing() {
    let dir = TempDir::new();
    // `M\xfcller` is "Müller" in Latin-1, and invalid as UTF-8.
    fs::write(
        dir.join("refs.bib"),
        b"@article{k, author={M\xfcller, Hans}, title={T}, year={2020}}\n",
    )
    .unwrap();
    let src = "---\ntitle: T\nbibliography: refs.bib\n---\n\nSee [@k].\n";
    let doc = render_document_scoped_with_site(src, &dir, None);
    assert!(
        !doc.warnings.iter().any(|w| w.message.contains("not found")),
        "{:?}",
        doc.warnings
    );
    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("not valid UTF-8"))
        .unwrap_or_else(|| panic!("{:?}", doc.warnings));
    assert!(w.message.contains("refs.bib"), "{}", w.message);
    assert_eq!(w.line, Some(3));
}

// Lane C `.bib` rendering fixes, pinned against real corpus documents:
//   1. LaTeX accents -> Unicode        (Müller / Schölkopf / Erdős / Rényi)
//   2. corporate / brace-protected authors render whole
//   3. `@string` macro resolution + substitution
//   4. `@inbook` / `@incollection` render `booktitle` + `pages`
//   5. a manual `# References` heading suppresses the auto one (no duplicate)
//
// Plus a HARD byte-stable guard: an existing IEEE corpus citation (the
// `em-algorithm` post's References block) must remain BYTE-IDENTICAL, so the
// fixes above can't silently perturb already-correct output.

/// Render a corpus post (resolving its includes) and return the body HTML.
fn render_post(rel: &str) -> String {
    let path = corpus_dir().join(rel);
    let base = path.parent().unwrap();
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {rel}: {e}"));
    render_document_scoped_with_site(&src, base, None).body_html()
}

/// Slice out the single `<section class="tali-references">…</section>` block.
fn references_section(html: &str) -> &str {
    let start = find_tag(html, "section", &[("class", "tali-references")])
        .expect("no References section rendered")
        .at;
    let end = html[start..]
        .find("</section>")
        .map(|e| start + e + "</section>".len())
        .expect("unterminated References section");
    &html[start..end]
}

// ---------------------------------------------------------------------------
// HARD MERGE GATE: existing IEEE output is byte-stable.
// ---------------------------------------------------------------------------

/// The `em-algorithm` post cites a single `@book` with no accents, no `@string`,
/// no manual heading — i.e. output untouched by any Lane C fix. Snapshot it
/// EXACTLY so a regression in the accent/string/heading paths is caught.
#[test]
fn ieee_corpus_reference_output_is_byte_stable() {
    let html = render_post("tech-blog/posts/em-algorithm/index.tmd");
    let refs = references_section(&html);
    assert_eq!(
        refs,
        "<section class=\"tali-references\" data-block-id=\"tali-references\">\
         <h2>References</h2>\
         <div id=\"ref-bishop2006pattern\" class=\"csl-entry\">\
         [1] C. M. Bishop, <em>Pattern Recognition and Machine Learning</em>. Springer, 2006.\
         </div></section>",
        "IEEE corpus citation output changed (byte-stable gate)"
    );
}

/// A second byte-stable gate over entries that exercise the author paths the
/// single-`em-algorithm` snapshot does NOT: a single-brace `{First Last}` author
/// (`{Umar Jamil}` -> "U. Jamil", must keep initializing) and a double-brace
/// corporate author (`{{Wikipedia contributors}}` -> rendered whole). These two
/// posts caught a real regression during this lane, so they are pinned exactly.
/// (The title ending in `!` pinned "easily!,”" until the 2026-09-24 audit, bibtex #16:
/// IEEE keeps the title's own mark and adds no comma after it.)
#[test]
fn single_and_double_brace_author_corpus_output_is_byte_stable() {
    let elbo = references_section(&render_post(
        "tech-blog/posts/evidence-lower-bound/index.tmd",
    ))
    .to_string();
    assert_eq!(
        elbo,
        "<section class=\"tali-references\" data-block-id=\"tali-references\"><h2>References</h2>\
         <div id=\"ref-bishop2006pattern\" class=\"csl-entry\">\
         [1] C. M. Bishop, <em>Pattern Recognition and Machine Learning</em>. Springer, 2006.</div>\
         <div id=\"ref-jamil2023vae\" class=\"csl-entry\">\
         [2] U. Jamil, \u{201c}Variational Autoencoder - Model, ELBO, loss function and maths \
         explained easily!\u{201d} 2023. [Online]. Available: \
         <a href=\"https://www.youtube.com/watch?v=iwEzwTTalbg\">\
         https://www.youtube.com/watch?v=iwEzwTTalbg</a>. YouTube video, accessed March 31, 2026.\
         </div></section>",
        "single-brace First-Last author output changed (byte-stable gate)"
    );

    let kw = references_section(&render_post(
        "tech-blog/posts/Kruskal-Wallis-test/index.tmd",
    ))
    .to_string();
    assert_eq!(
        kw,
        "<section class=\"tali-references\" data-block-id=\"tali-references\"><h2>References</h2>\
         <div id=\"ref-wiki_anova\" class=\"csl-entry\">\
         [1] Wikipedia contributors, \u{201c}Analysis of variance,\u{201d} 2025. [Online]. \
         Available: <a href=\"https://en.wikipedia.org/wiki/Analysis_of_variance\">\
         https://en.wikipedia.org/wiki/Analysis_of_variance</a>. Accessed: 2026-04-25.</div>\
         <div id=\"ref-bobbitt2020dunns\" class=\"csl-entry\">\
         [2] Z. Bobbitt, \u{201c}Dunn's Test for Multiple Comparisons,\u{201d} 2020. [Online]. \
         Available: <a href=\"https://www.statology.org/dunns-test/\">\
         https://www.statology.org/dunns-test/</a>. Accessed: 2026-04-25.</div></section>",
        "double-brace corporate author output changed (byte-stable gate)"
    );
}

// ---------------------------------------------------------------------------
// Corpus pin: cite-coverage exercises every fix in one rendered document.
// ---------------------------------------------------------------------------

#[test]
fn cite_coverage_corpus_doc_renders_all_fixes() {
    let html = render_post("posts/cite-coverage/index.tmd");
    let refs = references_section(&html);

    // Fix 1: LaTeX accents -> composed Unicode in author names. (`Klaus-Robert` keeps
    // both initials, as BibTeX gives them: this line pinned "K. Müller" until the
    // 2026-09-24 audit, bibtex #3.)
    assert!(
        refs.contains("[1] K.-R. Müller and B. Schölkopf,"),
        "accents not composed: {refs}"
    );
    assert!(
        refs.contains("[2] P. Erdős and A. Rényi,"),
        "Erdős/Rényi accents not composed: {refs}"
    );
    // No raw TeX cruft leaked into the section.
    assert!(!refs.contains('\\'), "backslash leaked: {refs}");
    assert!(!refs.contains("{\\"), "brace+macro leaked: {refs}");

    // Fix 2: corporate author renders whole, never initialised.
    assert!(
        refs.contains("[3] World Health Organization,"),
        "corporate author split/initialised: {refs}"
    );
    assert!(!refs.contains("W. H. Organization"), "got: {refs}");

    // Fix 3: `@string{springer = "Springer"}` substituted into book + chapter.
    assert!(
        has_element(
            refs,
            "em",
            &[],
            "Pattern Recognition and Machine Learning</em>. Springer, 2006."
        ),
        "string macro not substituted in book: {refs}"
    );

    // Fix 4: `@incollection` keeps booktitle (italic, "in …") + pages.
    assert!(
        refs.contains(
            "[5] Y. Bengio, \u{201c}Practical Recommendations for Gradient-Based Training,\u{201d} \
             in <em>Neural Networks: Tricks of the Trade</em>, Springer, 2012, pp. 437\u{2013}478."
        ),
        "@incollection booktitle/pages missing: {refs}"
    );

    // Fix 5: the auto <h2>References</h2> is suppressed (manual heading present),
    // and exactly one "References" heading exists in the whole document.
    assert!(
        !refs.contains("<h2>References</h2>"),
        "auto References heading should be suppressed: {refs}"
    );
    // The manual `# References` is body content on a titled page, so heading demotion
    // (#11) renders it as <h2> (one <h1> per page) — the same level as the auto heading.
    assert!(
        has_tag(&html, "h2", &[("id", "references")]),
        "manual References heading missing: {html}"
    );
    let heading_count = html.matches(">References<").count();
    assert_eq!(
        heading_count, 1,
        "expected exactly one References heading, found {heading_count}"
    );

    // Fix 6: a `\url{...}` macro in `howpublished` unwraps to a bare URL (underscores
    // intact), rendered as an Available link — no backslash leaks (asserted above).
    assert!(
        refs.contains(
            "[6] Wikipedia contributors, \u{201c}Analysis of Variance,\u{201d} 2025. \
             [Online]. Available: \
             <a href=\"https://en.wikipedia.org/wiki/Analysis_of_variance\">"
        ),
        "\\url{{}} not unwrapped to a bare URL: {refs}"
    );

    // Fix 7: a quoted single-brace author `"{Ada Lovelace}"` initialises (a person),
    // it is NOT treated as a literal corporate name.
    assert!(
        refs.contains("[7] A. Lovelace,"),
        "quoted single-brace author not initialised: {refs}"
    );
    assert!(!refs.contains("Ada Lovelace,"), "rendered whole: {refs}");

    // Fix 8: a cite key with a `.` resolves (shared cite/bib key charset), so it is
    // numbered in the References, not truncated / dropped as a broken key.
    assert!(
        refs.contains("[8] J. Smith,"),
        "dotted cite key `smith.2020a` did not resolve: {refs}"
    );

    // Fix 9: the front matter loads its bibliography via the INLINE-SEQUENCE form
    // (`bibliography: [references.bib]`); if the seq-parsing path regressed, the bib
    // would not load and every citation above would be a raw key, failing this test.

    // Fix 10: a PAREN-delimited `@inproceedings` renders its booktitle (italic, "in …")
    // + pages — the commonest CS/ML type, previously dropped by the misc fallback.
    assert!(
        refs.contains(
            "[9] A. Vaswani and N. Shazeer, \u{201c}Attention Is All You Need,\u{201d} \
             in <em>Advances in Neural Information Processing Systems</em>, 2017, \
             pp. 5998\u{2013}6008."
        ),
        "@inproceedings booktitle/pages missing or paren entry misparsed: {refs}"
    );

    // Fix 11: the brace entry FOLLOWING the paren-delimited one still resolves — a
    // regression in the paren close-delimiter would cascade-drop every entry past it.
    assert!(
        refs.contains("[10] Y. LeCun,"),
        "entry after a paren-delimited one was cascade-dropped: {refs}"
    );
}
