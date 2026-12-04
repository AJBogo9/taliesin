//! CommonMark output: blocks, escaping, lists, links, raw HTML and URL schemes.

use super::*;

#[test]
fn heading_and_paragraph_become_blocks() {
    let doc = render_document("# Title\n\nHello *world*.\n");
    assert_eq!(doc.blocks.len(), 2);
    assert!(leading_tag_is(&doc.blocks[0].html, "h1", &[]));
    assert!(
        extract_attr(&doc.blocks[0].html, "data-sourcepos").is_some_and(|v| v.starts_with("1:1-"))
    );
    assert!(
        extract_attr(&doc.blocks[0].html, "data-block-id").is_some_and(|v| v.starts_with("b-"))
    );
    assert!(has_element(&doc.blocks[1].html, "em", &[], "world</em>"));
}

#[test]
fn html_is_escaped_in_text() {
    let doc = render_document("a < b & c\n");
    assert!(doc.blocks[0].html.contains("a &lt; b &amp; c"));
}

#[test]
fn table_uses_thead_th_and_tbody_td() {
    let doc = render_document("| A | B |\n|---|--:|\n| 1 | 2 |\n");
    let h = &doc.blocks[0].html;
    assert!(leading_tag_is(h, "table", &[]), "got: {h}");
    // Header cells carry `scope="col"` (PA-M6) so AT pairs each data cell with its column.
    assert!(
        h.contains("<thead><tr><th scope=\"col\">A</th><th scope=\"col\""),
        "got: {h}"
    );
    assert!(h.contains("<tbody><tr><td>1</td>"), "got: {h}");
    assert!(
        h.contains("text-align: right"),
        "alignment from |--:| missing: {h}"
    );
}

/// ONE escaper, for text and attributes alike, and it escapes `"`. Text escaped without it
/// can spell `name="value"` byte for byte, which is how a code sample showing
/// `<div id="x">` was read as markup by every substring scan (FA11-FA13), and why the
/// favicon, sitting in an attribute, could be handed the text escaper and break out of
/// its quotes.
#[test]
fn text_and_attributes_share_one_escaper_that_escapes_the_quote() {
    assert_eq!(
        html_escape("a=\"b\" & <c>"),
        "a=&quot;b&quot; &amp; &lt;c&gt;"
    );
    assert_eq!(escape_attr("a=\"b\" & <c>"), html_escape("a=\"b\" & <c>"));
    let doc = render_document("Write `<div id=\"x\">` here.\n");
    assert!(
        has_element(
            &doc.blocks[0].html,
            "code",
            &[],
            "&lt;div id=&quot;x&quot;&gt;</code>"
        ),
        "{}",
        doc.blocks[0].html
    );
    // A figure's image carries `alt=""`: its `<figcaption>` is the description, and an alt
    // repeating it was read twice by a screen reader (audit images #9). So no caption text
    // is ever escaped into an attribute, and the alt the walker reads back is empty.
    let fig = render_document("![R&D, a < b](a.png){#fig-a}\n");
    let img = fig
        .blocks
        .iter()
        .flat_map(|b| tags(&b.html).collect::<Vec<_>>())
        .find(|t| t.name == "img")
        .expect("the figure's image");
    assert_eq!(attr_value(&img, "alt").as_deref(), Some(""));
}

#[test]
fn html_block_attrs_injected_into_leading_tag() {
    let doc = render_document("<div class=\"demo\">\nhi\n</div>\n");
    let h = &doc.blocks[0].html;
    assert!(
        has_tag(h, "div", &[("class", "demo"), ("data-block-id", "*")]),
        "got: {h}"
    );
    // the wrapper-div double-emit bug must not reappear
    assert!(
        !h.contains("<div data-block-id"),
        "should inject, not wrap: {h}"
    );
}

#[test]
fn raw_html_block_is_passed_through() {
    // ```{=html}``` is Pandoc raw-passthrough: its body is emitted
    // verbatim, not escaped as a code listing.
    let src =
        "```{=html}\n<audio controls><source src=\"x.wav\" type=\"audio/wav\"></audio>\n```\n";
    let html = render_document(src).body_html();
    assert!(
        has_tag(&html, "audio", &[("controls", "*")]),
        "raw <audio> HTML was not passed through"
    );
    assert!(!html.contains("&lt;audio"), "raw HTML was escaped");
    assert!(
        !html.contains("language-=html"),
        "raw block was treated as a code cell"
    );
}

#[test]
fn empty_and_whitespace_inputs_do_not_panic() {
    assert!(render_document("").blocks.is_empty());
    assert!(render_document("   \n\n\t\n").blocks.is_empty());
}

#[test]
fn nested_lists_render_with_nesting() {
    let doc = render_document("- a\n    - b\n    - c\n- d\n");
    let h = &doc.blocks[0].html;
    assert!(leading_tag_is(h, "ul", &[]), "got: {h}");
    assert!(
        h.contains("<li>a<ul><li>b</li><li>c</li></ul></li>"),
        "got: {h}"
    );
}

#[test]
fn ordered_list_start_attribute_preserved() {
    let doc = render_document("3. third\n4. fourth\n");
    assert!(leading_tag_is(&doc.blocks[0].html, "ol", &[]));
    assert!(
        has_tag(&doc.blocks[0].html, "*", &[("start", "3")]),
        "got: {}",
        doc.blocks[0].html
    );
}

#[test]
fn links_images_and_blockquotes_render() {
    let link = render_document("[text](https://example.com \"t\")\n");
    assert!(has_element(
        &link.blocks[0].html,
        "a",
        &[("href", "https://example.com"), ("title", "t")],
        "text</a>"
    ));

    let img = render_document("![alt text](/img.png)\n");
    assert!(has_tag(
        &img.blocks[0].html,
        "img",
        &[("src", "/img.png"), ("alt", "alt text")]
    ));

    let quote = render_document("> quoted line\n");
    assert!(leading_tag_is(&quote.blocks[0].html, "blockquote", &[]));
    assert!(quote.blocks[0].html.contains("quoted line"));
}

#[test]
fn attribute_values_are_escaped() {
    let doc = render_document("[x](https://e.com?a=1&b=\"2\")\n");
    let h = &doc.blocks[0].html;
    assert!(
        h.contains("&amp;"),
        "ampersand should be escaped in href: {h}"
    );
    assert!(h.contains("&quot;"), "quote should be escaped in href: {h}");
}

#[test]
fn dangerous_url_schemes_are_neutralized() {
    // Taliesin renders comrak's AST with raw-HTML passthrough, which also bypasses
    // comrak's safe-mode URL sanitizer, so the markdown link/image path must reject
    // script-bearing schemes itself. The trusted author can still use raw HTML; this
    // is the safe default for any not-fully-authored markdown (a third-party README,
    // an `{{< include >}}`d fragment, a future multi-author surface).
    let link = render_document("[click](javascript:alert)\n");
    let lh = &link.blocks[0].html;
    assert!(
        !lh.contains("javascript:"),
        "javascript: URL leaked into a link href: {lh}"
    );

    let img = render_document("![x](vbscript:evil)\n");
    let ih = &img.blocks[0].html;
    assert!(
        !ih.contains("vbscript:"),
        "vbscript: URL leaked into an img src: {ih}"
    );

    // `data:text/html` is an XSS vector in a link; an inline `data:image` is a
    // legitimate image, so it is allowed in the image context only.
    let data_link = render_document("[x](data:text/html;base64,PHNjcmlwdD4=)\n");
    assert!(
        !data_link.blocks[0].html.contains("data:text/html"),
        "data:text/html leaked into a link href: {}",
        data_link.blocks[0].html
    );
    let data_img = render_document("![x](data:image/png;base64,iVBORw0KGgo=)\n");
    assert!(
        data_img.blocks[0]
            .html
            .contains("data:image/png;base64,iVBORw0KGgo="),
        "a legitimate inline data:image was dropped: {}",
        data_img.blocks[0].html
    );

    // `data:image/svg+xml` is NOT a safe inline raster: SVG can embed `<script>`/`onload`,
    // so it is an XSS vector even in an image context and must be neutralized like
    // `data:text/html`, not passed through like png/gif/jpeg/webp/avif. `is_safe_data_image`
    // deliberately omits it; pin that, so re-adding svg to the allow-list can't slip by.
    let svg_img = render_document(
        "![x](data:image/svg+xml;base64,PHN2Zz48c2NyaXB0PmFsZXJ0KDEpPC9zY3JpcHQ+PC9zdmc+)\n",
    );
    assert!(
        !svg_img.blocks[0].html.contains("data:image/svg+xml"),
        "script-bearing data:image/svg+xml leaked into an img src: {}",
        svg_img.blocks[0].html
    );

    // Ordinary schemes, relative paths, and fragments are untouched.
    let ok = render_document("[a](https://ex.com) [b](/rel) [c](#frag) [d](mailto:x@y.z)\n");
    let oh = &ok.blocks[0].html;
    assert!(
        has_tag(oh, "*", &[("href", "https://ex.com")]),
        "https dropped: {oh}"
    );
    assert!(
        has_tag(oh, "*", &[("href", "/rel")]),
        "relative path dropped: {oh}"
    );
    assert!(
        has_tag(oh, "*", &[("href", "#frag")]),
        "fragment dropped: {oh}"
    );
    assert!(
        has_tag(oh, "*", &[("href", "mailto:x@y.z")]),
        "mailto dropped: {oh}"
    );
}

#[test]
fn unicode_text_is_preserved() {
    let doc = render_document("naïve café — ψ ∈ ℂ, Σ over 𝒩\n");
    assert!(doc.blocks[0].html.contains("naïve café — ψ ∈ ℂ, Σ over 𝒩"));
}

#[test]
fn special_chars_in_inline_code_are_escaped_not_interpreted() {
    let doc = render_document("use `a < b && c` here\n");
    let h = &doc.blocks[0].html;
    assert!(
        has_element(h, "code", &[], "a &lt; b &amp;&amp; c</code>"),
        "got: {h}"
    );
}

#[test]
fn unterminated_fence_warns_located() {
    // Batch 5: a `:::` open with no matching close silently dropped its wrapper. It
    // must raise a click-to-source warning at the open line, and still render the
    // content (unwrapped) rather than swallow it.
    let doc = render_document("::: {.callout-note}\nBody with no close.\n");
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.message.contains("unterminated") && w.line == Some(1)),
        "unterminated fence should warn at line 1, got: {:?}",
        doc.warnings
    );
    assert!(
        doc.body_html().contains("Body with no close."),
        "the content must still render, not be swallowed"
    );
    // A properly closed fence raises no such warning.
    let ok = render_document("::: {.callout-note}\nBody.\n:::\n");
    assert!(
        !ok.warnings
            .iter()
            .any(|w| w.message.contains("unterminated")),
        "a closed fence must not warn"
    );
}
