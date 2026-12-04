//! The HTML string toolkit in `mod.rs`: the tag walker, the attribute readers and
//! rewriter, `srcset` and `strip_tags`.

use super::*;

#[test]
fn strip_tags_is_quote_aware() {
    // A `>` inside a quoted attribute value must not end the tag early, else the
    // visible text truncates mid-attribute (KaTeX emits `title="…>…"` on inline math).
    assert_eq!(strip_tags(r#"<span title="a > b">hi</span>"#), "hi");
    assert_eq!(
        strip_tags(r#"<a href="x" title="p>q">text</a> tail"#),
        "text tail"
    );
    assert_eq!(strip_tags("<p>plain <em>text</em></p>"), "plain text");
}

#[test]
fn strip_tags_drops_katex_mathml_subtree() {
    // Inline math in a heading must not leak KaTeX's `<math>` subtree — the semantic
    // MathML text plus the raw-TeX `<annotation>` — into the visible text used for TOC
    // labels, callout/tabset titles, figure alt-text and deck slugs. Only the visible
    // `katex-html` glyphs should survive (so `$H_0$` reads once as `H0`, never the
    // tripled `H0H_0H0` with leaked LaTeX).
    let doc = render_document("## Expected rank mean under $H_0$\n");
    let h = &doc.blocks[0].html;
    assert!(
        h.contains("<math"),
        "sanity: KaTeX should emit a <math> subtree: {h}"
    );
    let text = strip_tags(h);
    assert!(
        !text.contains("H_0"),
        "raw TeX leaked from the <annotation> into visible text: {text:?}"
    );
    assert!(
        text.matches("H0").count() <= 1,
        "inline math was duplicated (MathML semantic text + katex-html glyphs): {text:?}"
    );
    assert!(
        text.starts_with("Expected rank mean under"),
        "visible heading text was corrupted: {text:?}"
    );
}

/// [`tags`] answers "what in this finished page is markup", and everything it must NOT
/// answer for is in one place here: prose, a code sample, a comment, a closing tag, the
/// doctype, and the body of a raw-text element.
#[test]
fn the_tag_walker_reads_markup_and_never_text() {
    let html = concat!(
        "<!DOCTYPE html>",
        "<!-- <img src=\"commented.png\"> -->",
        "<p>Write <code>&lt;a href=\"sample.md\"&gt;</code> for a link.</p>",
        "<script>var t = '<a href=\"'+e+'\">';</script>",
        "<style>a[href=\"x\"] { color: red }</style>",
        "<img src=\"real.png\">",
    );
    let names: Vec<&str> = tags(html).map(|t| t.name).collect();
    // The `<script>`/`<style>` tags themselves are markup; what is between them is not.
    // `<p>`, `<code>` and `<img>` are real; the doctype, the comment and `</p>` are not.
    assert_eq!(names, vec!["p", "code", "script", "style", "img"]);

    let values: Vec<_> = tags(html)
        .flat_map(|t| attrs(&t).collect::<Vec<_>>())
        .map(|a| a.value)
        .collect();
    assert_eq!(values, vec!["real.png"], "only the one real reference");

    // A tag really is located where it says it is.
    let img = tags(html).find(|t| t.name == "img").unwrap();
    assert_eq!(&html[img.at..img.at + img.text.len()], img.text);
}

/// [`attrs`] takes an author's hand-written spelling as it comes — raw HTML is in the trust
/// model, so all three value forms are things a `.tmd` may really contain — and reads whole
/// names, so `data-tali-src` is never read as `src`.
#[test]
fn the_attribute_reader_takes_every_value_form_and_whole_names() {
    let html = "<video src='single.mp4' poster=\"double.png\" data-tali-src=\"post.tmd\" \
                width=640 controls></video>";
    let tag = tags(html).next().unwrap();
    let got: Vec<(&str, String)> = attrs(&tag)
        .map(|a| (a.name, a.value.into_owned()))
        .collect();
    let want = [
        ("src", "single.mp4"),
        ("poster", "double.png"),
        ("data-tali-src", "post.tmd"),
        ("width", "640"),
        ("controls", ""),
    ];
    assert_eq!(got, want.map(|(n, v)| (n, v.to_string())));
    // Each attribute is located at its own name, which is what a caller reporting the
    // reference it just read needs.
    for a in attrs(&tag) {
        assert!(html[a.at..].starts_with(a.name), "{a:?}");
    }
}

/// Every attribute knows where its VALUE starts, not just where its name does — which is
/// what lets the rewriter splice a replacement into any of the three quoting forms without
/// re-finding a needle it can only spell one way.
#[test]
fn every_attribute_locates_its_own_value() {
    let html = "<a href='single.tmd' title=\"double\" width=640 hidden>t</a>";
    let tag = tags(html).next().unwrap();
    for a in attrs(&tag) {
        assert_eq!(
            &html[a.value_at..a.value_at + a.raw.len()],
            a.raw,
            "{a:?} does not locate its own value"
        );
    }
    // A valueless attribute has an empty value; it still reports a position inside the tag
    // rather than a stale or out-of-range one.
    let hidden = attrs(&tag).find(|a| a.name == "hidden").unwrap();
    assert!(hidden.value.is_empty() && hidden.value_at <= html.len());
}

/// A value comes back DECODED, the way a browser reads it: `&amp;` is `&`. Every consumer
/// resolves the value against something that is not markup (a file on disk, a page url, an
/// id another element carries), and until 2026-09-24 each was handed the entity-encoded
/// text instead: `![](img/R&D.png)` drew "local asset not found: `img/R&amp;D.png`" and was
/// left out of a portable build, and a link to `R&D.tmd` drew three false broken-link
/// errors. The raw span stays, for the one caller that writes a value back into the page.
#[test]
fn attribute_values_come_back_decoded_and_keep_their_raw_span() {
    let html = "<img src=\"img/R&amp;D.png\" alt='a &quot;b&quot; &#39;c&#x27; &lt;d&gt;' \
                title=x&amp;y name=\"&amp;#38;\" lang=\"&#38;lt;\">";
    let tag = tags(html).next().unwrap();
    let got: Vec<(&str, String, &str)> = attrs(&tag)
        .map(|a| (a.name, a.value.to_string(), a.raw))
        .collect();
    assert_eq!(
        got,
        vec![
            ("src", "img/R&D.png".to_string(), "img/R&amp;D.png"),
            (
                "alt",
                "a \"b\" 'c' <d>".to_string(),
                "a &quot;b&quot; &#39;c&#x27; &lt;d&gt;"
            ),
            ("title", "x&y".to_string(), "x&amp;y"),
            // Decoded ONCE, as HTML does: an encoded reference stays a reference.
            ("name", "&#38;".to_string(), "&amp;#38;"),
            ("lang", "&lt;".to_string(), "&#38;lt;"),
        ]
    );
    assert_eq!(attr_value(&tag, "src").as_deref(), Some("img/R&D.png"));
    assert_eq!(
        attr_values(html, "title").collect::<Vec<_>>(),
        vec!["x&y"],
        "the page-wide reader decodes too"
    );
    // The rewriter hands its callback the RAW span and splices the answer back verbatim, so
    // what it writes is still an encoded value.
    let out = rewrite_attr_in_tags(html, "src", |v| v.replace(".png", ".webp"));
    assert!(out.contains("src=\"img/R&amp;D.webp\""), "{out}");
}

/// The rewriter takes an attribute NAME, so it rewrites whichever quoting form the author
/// wrote — and leaves a differently-named attribute that merely *ends* in that name alone.
///
/// It spelled the attribute as a `name="` needle until 2026-08-26 and so rewrote the
/// double-quoted form only. Two live consequences, both reproduced end to end: a
/// hand-written `<a href='other.tmd'>` kept its `.tmd` href, which drove the build's
/// walker-based scraper to publish that page's raw markdown into the deploy; and a
/// `<div id='dup'>` colliding with a real element was neither renamed nor reported, so the
/// page shipped two elements sharing an id — the outcome `dedup_element_ids` exists to
/// prevent.
#[test]
fn the_attribute_rewriter_reaches_every_quoting_form_and_only_that_name() {
    let html = "<a href=\"a.tmd\">d</a> <a href='b.tmd'>s</a> <a href=c.tmd>u</a> \
                <p data-block-id=\"keep\" data-tali-src=\"src.tmd\">t</p> \
                <code>&lt;a href=\"shown.tmd\"&gt;</code>";
    let out = rewrite_attr_in_tags(html, "href", |v| v.replace(".tmd", ".html"));
    assert!(out.contains("href=\"a.html\""), "double quoted: {out}");
    assert!(out.contains("href='b.html'"), "single quoted: {out}");
    assert!(out.contains("href=c.html"), "unquoted: {out}");
    // `data-tali-src` is a different NAME; the old needle form matched its `src="` suffix.
    assert!(out.contains("data-tali-src=\"src.tmd\""), "{out}");
    assert!(out.contains("data-block-id=\"keep\""), "{out}");
    // Visible text is never markup — the rule `tags` exists for.
    assert!(out.contains("&lt;a href=\"shown.tmd\"&gt;"), "{out}");

    // An `id` rewrite must not see `data-block-id`, which the leading-space needle it
    // replaces only approximated.
    let ids = rewrite_attr_in_tags(
        "<div data-block-id=\"b-1\" id=\"real\">x</div>",
        "id",
        |v| format!("{v}-renamed"),
    );
    assert_eq!(
        ids,
        "<div data-block-id=\"b-1\" id=\"real-renamed\">x</div>"
    );
}

/// The read half: values come back for every quoting form, matched as a whole NAME, from
/// element tags only. This is what six validators and the block diff now share instead of
/// each carrying a `find("id=\"")` of its own.
#[test]
fn the_attribute_value_reader_matches_names_and_skips_text() {
    let html = "<h2 id=\"double\">h</h2><div id='single'>d</div><span id=bare>s</span>\
                <p data-block-id=\"b-abc\">quoting <code>id=\"in-text\"</code></p>\
                <script>var s = '<div id=\"in-script\">';</script>";
    let got: Vec<_> = attr_values(html, "id").collect();
    assert_eq!(got, vec!["double", "single", "bare"]);
    assert_eq!(
        attr_values(html, "data-block-id").collect::<Vec<_>>(),
        ["b-abc"]
    );
}

/// One reading of a `srcset`, shared by every reader of one (the asset gate, both build
/// copiers, the 404 page's root-absolute rewrite), and it is the browser's: a URL is a run
/// of non-whitespace, so a `data:` URI keeps its own commas, a comma right after a URL ends
/// the candidate, and the descriptor runs to the next comma.
#[test]
fn a_srcset_splits_into_candidates_the_way_a_browser_reads_it() {
    assert_eq!(
        srcset_candidates("a.png 1x, b.png 2x"),
        [("a.png", "1x"), ("b.png", "2x")]
    );
    assert_eq!(
        srcset_candidates("  a.png, b.png 2x ,  c.png  640w"),
        [("a.png", ""), ("b.png", "2x"), ("c.png", "640w")]
    );
    assert_eq!(
        srcset_candidates("data:image/png;base64,A,B 2x, c.png"),
        [("data:image/png;base64,A,B", "2x"), ("c.png", "")]
    );
    assert!(srcset_candidates(" , ").is_empty());
    // The URLs an attribute carries: the candidates of a `srcset`, the value of any other
    // URL attribute, nothing for an attribute that holds no URL.
    assert_eq!(
        attr_urls("srcset", "a.png 1x, b.png 2x"),
        ["a.png", "b.png"]
    );
    assert_eq!(attr_urls("SRC", "a b.png"), ["a b.png"]);
    assert!(attr_urls("alt", "x.png").is_empty());
}

/// An HTML comment is one token whatever it holds. `tag_end` read `<!--` as a tag and its
/// text as attribute values, so an apostrophe (`don't`) opened a "quote" that ran to the
/// next one on the page and a `>` (`->`) ended it early. Every reader built on it drifted:
/// the search text dropped the prose after `<!-- don't forget -->` for the rest of its
/// section and published a comment's tail after its `>`, and the citation walk treated the
/// rest of a paragraph as the inside of a tag, so a `[@key]` after the comment stayed raw.
#[test]
fn an_html_comment_is_one_token_whatever_it_contains() {
    let html = "<!-- don't > forget -->after";
    assert_eq!(tag_end(html), Some(html.find("-->").unwrap() + 2));
    assert_eq!(tag_end("<!-->x"), Some(4), "an abruptly closed comment");
    assert_eq!(
        indexable_text("<p>One</p><!-- don't forget -> x --><p>After it</p>"),
        "One After it"
    );
    assert_eq!(strip_tags("<h2>A<!-- it's -->B</h2>"), "AB");

    let dir = TempDir::new();
    std::fs::write(
        dir.join("refs.bib"),
        "@article{key, author = {A. Person}, title = {T}, journal = {J}, year = {2020}}\n",
    )
    .unwrap();
    let doc = crate::render_document_scoped_with_site(
        "---\nbibliography: refs.bib\n---\n\nBefore <!-- don't --> after [@key].\n",
        &dir,
        None,
    );
    let para = &doc.blocks[0].html;
    assert!(
        attr_values(para, "href").any(|h| h == "#ref-key"),
        "the citation after the comment was rendered: {para}"
    );
}

/// A tag the author never closed, and a raw-text element the author never closed, each end
/// the walk instead of wedging it or reading the rest of the document as attributes.
#[test]
fn the_tag_walker_terminates_on_unclosed_markup() {
    assert_eq!(tags("<p>ok</p><img src=\"x.png\"").count(), 1);
    let names: Vec<&str> = tags("<script>var a = 1;<img src=\"x.png\">")
        .map(|t| t.name)
        .collect();
    assert_eq!(
        names,
        vec!["script"],
        "an unclosed script swallows the rest"
    );
    assert_eq!(tags("a < b and c > d").count(), 0, "prose is not markup");
}
