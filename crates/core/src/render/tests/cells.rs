//! Code cells: fence languages, `#|` options, `{js}` cells, echo and code folding.

use super::*;

#[test]
fn tmd_code_cell_language_detected() {
    let doc = render_document("```{python}\nprint(1)\n```\n");
    assert!(has_tag(&doc.blocks[0].html, "pre", &[]));
    assert!(has_tag(
        &doc.blocks[0].html,
        "*",
        &[("class", "language-python")]
    ));
}

/// The fence info string is author-controlled text that lands inside a double-quoted
/// attribute, and `code_lang` applies no character filter (it splits on comma/space/tab and
/// returns the raw token), so an unescaped `"` closes the class and everything after it
/// parses as further attributes. The realistic carrier is an included third-party markdown
/// file rather than the author's own typing, which is exactly the trust boundary
/// `safe_url` guards one attribute over on this same emit path.
#[test]
fn a_quote_in_the_fence_language_cannot_open_a_new_attribute() {
    // The three spellings reach two different emitters: a plain fence and a `{lang}` cell
    // both land in `emit.rs`, while a `lst-` label routes to `cell_numbered`'s listing.
    for src in [
        "```x\"onclick=alert(1)//\ncode\n```\n",
        "```{x\"onclick=alert(1)//}\ncode\n```\n",
        "```{x\"onclick=alert(1)//}\n#| label: lst-x\n#| lst-cap: Cap\nprint(1)\n```\n",
    ] {
        let doc = render_document(src);
        let html: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
        // Pin the escaped bytes rather than asking `tags`/`attrs` whether an `onclick`
        // attribute exists: the walker tracks quote state, so the very markup at issue
        // (`class="language-x"onclick=…"`) puts it *inside* a quoted value and it never
        // reports the attribute the browser would parse. On the unescaped emission this
        // assertion fails; the walker's did not.
        assert!(
            html.contains("class=\"language-x&quot;onclick=alert(1)//\""),
            "fence language must reach the class attribute escaped: {html}"
        );
        assert!(
            !html.contains("class=\"language-x\""),
            "an unescaped `\"` closed the class attribute early: {html}"
        );
    }
}

/// A `{js}` cell's source rides inside a `<script>` element, where two sequences are
/// markup whatever JS means by them, both matched case-insensitively by the parser:
/// `</script` closes the element, and `<!--` followed by `<script` enters the state in
/// which `</script>` closes nothing, so the rest of the page is swallowed. Only the
/// lowercase `</script` was escaped: `"</SCRIPT><b>x</b>"` put a real `<b>` in the page
/// and `"<!--<script>"` swallowed everything after the cell. Both are now written as
/// escapes JS reads as the same characters in a string, template or regex literal.
#[test]
fn js_cell_source_can_neither_close_nor_swallow_its_script_element() {
    let src =
        "const a = \"</SCRIPT><b>x</b>\";\nconst b = \"<!--<script>\";\nconst c = `</Script >`;";
    let doc = render_document(&format!("```{{js}}\n{src}\n```\n\nAfter the cell.\n"));
    let html: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    let names: Vec<&str> = tags(&html).map(|t| t.name).collect();
    assert!(
        !names.contains(&"b"),
        "the source wrote an element: {names:?}"
    );
    assert_eq!(
        names.last(),
        Some(&"p"),
        "the paragraph after the cell: {names:?}"
    );
    // The one script element's body, up to the only `</script` (in any case) left.
    let open = tags(&html)
        .find(|t| attr_value(t, "type").as_deref() == Some("application/tali-js"))
        .expect("the cell's script");
    let body = &html[open.at + open.text.len()..];
    let end = body.to_ascii_lowercase().find("</script").expect("closed");
    let body = &body[..end];
    assert!(!body.contains("<!--"), "{body}");
    // Undoing the two escapes gives the author's source back, character for character.
    assert_eq!(
        body.replace("<\\/", "</").replace("\\x3C", "<"),
        format!("{src}\n")
    );
}

#[test]
fn math_in_option_string_caption_renders_katex() {
    // `$...$` in a `fig-cap:`/`lst-cap:` option string must render as KaTeX, exactly
    // like an image-alt caption does — not survive as literal `$E=mc^2$` text.
    let doc = render_document(
        "```{python}\n#| label: lst-e\n#| lst-cap: \"Energy is $E=mc^2$ ok\"\nprint(1)\n```\n",
    );
    let body = doc.body_html();
    let cap_start = find_tag(&body, "figcaption", &[])
        .expect("no figcaption")
        .at;
    let cap_end = body[cap_start..].find("</figcaption>").unwrap() + cap_start;
    let caption = &body[cap_start..cap_end];
    assert!(
        caption.contains("katex"),
        "caption math not rendered to KaTeX: {caption}"
    );
    assert!(
        !caption.contains("$E=mc^2$"),
        "literal math delimiters leaked into the caption: {caption}"
    );
    // The surrounding prose still renders.
    assert!(
        caption.contains("Energy is"),
        "caption prose lost: {caption}"
    );
}

#[test]
fn spaced_option_directives_are_recognized() {
    // The parser tolerates whitespace between the comment marker and the pipe (`# |`,
    // `// |`); taliesin must too, or the spaced lines leak into the displayed
    // source AND their options (echo/label/...) are silently ignored.
    // Regression: the tech blog's pca-geometry post once wrote `# | label:` / `# | echo: false`.
    // No corpus document uses the spaced form since the 2026-09-23 sync, so this test is its
    // only witness.

    // 1. A spaced option is stripped from echoed source (not left as a comment).
    //    Check the stripped text, since highlighting splits the literal `# |`.
    let warn = render_document("```{python}\n# | warning: false\nprint(1)\n```\n");
    let text = strip_tags(&warn.blocks[0].html);
    assert!(text.contains("print(1)"));
    assert!(
        !text.contains("warning"),
        "spaced option line leaked into source: {text}"
    );

    // 2. A spaced `# | echo: false` is honoured: parsed onto the cell, source hidden.
    let echo = render_document("```{python}\n# | echo: false\nprint(1)\n```\n");
    let b = &echo.blocks[0];
    assert!(
        !b.cell.as_ref().unwrap().echo,
        "spaced echo:false must be parsed onto the cell"
    );
    assert!(
        b.html.contains("tali-cell-hidden") && !b.html.contains("print(1)"),
        "spaced echo:false must hide the source: {}",
        b.html
    );

    // 3. A spaced `# |` label registers the listing + resolves its cross-reference.
    let lst = render_document(
        "See @lst-x.\n\n```{python}\n# | label: lst-x\n# | lst-cap: \"Cap\"\nprint(1)\n```\n",
    );
    let body = lst.body_html();
    assert!(
        has_tag(&body, "*", &[("id", "lst-x")]),
        "spaced label did not register the listing anchor: {body}"
    );
    assert!(
        !strip_tags(&body).contains("lst-cap"),
        "spaced options leaked: {body}"
    );
    assert!(
        has_element(
            &body,
            "a",
            &[("href", "#lst-x"), ("class", "tali-xref")],
            "Listing&nbsp;1</a>"
        ),
        "spaced-label cross-reference did not resolve: {body}"
    );

    // 4. A spaced `// |` js option is parsed (data-name on the live placeholder).
    let js = render_document("```{js}\n// | name: x\nreturn 1;\n```\n");
    let jh = &js.blocks[0].html;
    assert!(
        has_tag(jh, "*", &[("data-name", "x")]),
        "spaced js option not parsed: {jh}"
    );
    assert!(!jh.contains("// |"), "spaced js option line leaked: {jh}");
}

#[test]
fn cell_option_lines_are_dropped() {
    let doc = render_document("```{python}\n#| warning: false\nprint(1)\n```\n");
    let h = &doc.blocks[0].html;
    // (code is highlighted, so its text is split across scope spans)
    assert!(strip_tags(h).contains("print(1)"));
    assert!(!h.contains("#|"), "option lines should be stripped: {h}");

    // `{js}` cells become live placeholders; their `//|` options drive the
    // enhancer (data-* attrs) and are stripped from the emitted source.
    let js = render_document("```{js}\n//| name: x\n//| echo: false\nreturn 1;\n```\n");
    let jh = &js.blocks[0].html;
    assert!(
        has_tag(jh, "*", &[("class", "cell tali-js-cell")]),
        "js cell should be a live placeholder: {jh}"
    );
    assert!(
        has_tag(jh, "*", &[("type", "application/tali-js")])
            && has_tag(jh, "*", &[("data-name", "x")]),
        "js cell missing the tali-js script / parsed option: {jh}"
    );
    assert!(
        !jh.contains("//| name"),
        "option lines should be stripped: {jh}"
    );
}

/// A LEADING DOT means display-only: `{.python}` is "the display form for a
/// non-executing block" (docs/guide/using/formats.tmd). Only bare `{python}` executes.
/// The cell gate used to test `starts_with('{')` alone, and `code_lang` strips the dot,
/// so `{.python some-attr="x"}` became an executable cell — it warmed a kernel and spliced
/// an output block under an illustrative snippet. The corpus deck authored exactly that
/// shape over an undefined `values`, so a live kernel baked a real NameError traceback into
/// a slide. Invisible to the kernel-free corpus tests, which only assert the static
/// highlight markup.
#[test]
fn a_leading_dot_fence_is_display_only_and_never_executes() {
    let doc = render_document("```{.python code-line-numbers=\"1|2-3\"}\ntotal = 0\n```\n");
    let b = &doc.blocks[0];
    assert!(
        b.cell.is_none(),
        "a `{{.python}}` fence is display-only and must not become an executable cell"
    );
    // It must still render AS python: the dot only suppresses execution, not highlighting.
    // Assert the highlighter's own class prefix, not `language-python`: that class is
    // emitted whether or not highlighting ran, so it cannot witness this claim. (This
    // assertion previously read `contains("qhl-") || contains("language-python")`; the
    // prefix was renamed to `tali-hl-` long ago, so the first disjunct was dead and the
    // whole check rode on the second, which is furniture.)
    assert!(
        b.html.contains("tali-hl-"),
        "the dot form must still be syntax-highlighted as python: {}",
        b.html
    );
    // The bare form is unaffected: it is the executable one.
    let exec = render_document("```{python}\ntotal = 0\n```\n");
    assert!(
        exec.blocks[0].cell.is_some(),
        "a bare `{{python}}` fence is still an executable cell"
    );
}

#[test]
fn echo_false_hides_source_but_keeps_the_cell() {
    // echo:false hides the source; the cell stays (so the executor still runs
    // it) and its output (added by the executor) is unaffected.
    let echo = render_document("```{python}\n#| echo: false\nprint(1)\n```\n");
    let b = &echo.blocks[0];
    assert!(
        b.cell.is_some(),
        "cell metadata must survive so the executor runs it"
    );
    assert!(
        !b.html.contains("print(1)"),
        "echo:false must hide the source: {}",
        b.html
    );
    assert!(
        b.html.contains("tali-cell-hidden"),
        "expected a hidden marker: {}",
        b.html
    );

    // A plain cell still shows its source.
    let plain = render_document("```{python}\nprint(1)\n```\n");
    assert!(
        strip_tags(&plain.blocks[0].html).contains("print(1)"),
        "default cell shows source"
    );
}

/// `echo: false` hides only the SOURCE; the output, and with it the anchor, still renders,
/// so a labelled figure cell under it stays referenceable and draws no warning.
#[test]
fn an_echo_false_figure_cell_still_registers_its_anchor() {
    let doc = render_document(
        "```{python}\n#| label: fig-quiet\n#| fig-cap: Source hidden\n#| echo: false\nplot(1)\n\
         ```\n\nSee @fig-quiet.\n",
    );
    let body: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        has_tag(&body, "*", &[("href", "#fig-quiet")]) && body.contains("Figure&nbsp;1"),
        "an `echo: false` figure must stay referenceable: {body}"
    );
    assert!(
        !doc.warnings
            .iter()
            .any(|w| w.message.contains("cross-referenc")),
        "{:?}",
        doc.warnings
    );
}

#[test]
fn js_cell_emits_native_wire_format_with_options() {
    // A native `{js}` cell is a live placeholder: a target div + an
    // `application/tali-js` script carrying the source, with `//|` options as data-*.
    let d = render_document("```{js}\n//| name: signalX\nreturn [1, 2, 3];\n```\n");
    let h = &d.blocks[0].html;
    assert!(
        has_tag(h, "*", &[("class", "cell tali-js-cell")]),
        "js placeholder: {h}"
    );
    assert!(
        has_tag(h, "script", &[("type", "application/tali-js")])
            && has_tag(h, "*", &[("data-name", "signalX")]),
        "tali-js script + name option: {h}"
    );
    assert!(!h.contains("ojs"), "no OJS vocabulary remains: {h}");

    let v =
        render_document("```{js}\n//| viewof: n\nreturn document.createElement(\"input\");\n```\n");
    assert!(
        has_tag(&v.blocks[0].html, "*", &[("data-viewof", "n")]),
        "viewof option: {}",
        v.blocks[0].html
    );

    let s = render_document("```{js}\n//| input: n, m\nreturn container;\n```\n");
    assert!(
        has_tag(&s.blocks[0].html, "*", &[("data-inputs", "n,m")]),
        "input option: {}",
        s.blocks[0].html
    );
}

/// A `#|` option value is YAML, so a `#` after whitespace starts a comment. The comment
/// used to be part of the value: `#| echo: false  # hide setup` was not the word `false`,
/// so the hidden cell's code was published, and a commented `label:` named no figure.
#[test]
fn a_trailing_yaml_comment_on_a_cell_option_is_a_comment() {
    assert!(!cell_flag_or(
        "#| echo: false  # hide setup\n1",
        "echo",
        true
    ));
    assert!(!cell_flag_or("#| echo: no # x\n1", "echo", true));
    assert_eq!(
        cell_option("#| label: fig-a  # the scatter\n1", "label"),
        Some("fig-a")
    );
    assert_eq!(
        cell_option("#| fig-cap: \"Plot #1\"  # a note\n1", "fig-cap"),
        Some("Plot #1"),
        "a `#` inside quotes is text, the one after the closing quote a comment"
    );
    assert_eq!(
        cell_option("#| fig-cap: \"a # b\"\n1", "fig-cap"),
        Some("a # b")
    );
    assert_eq!(
        cell_option("#| fig-cap: Issue#42 fixed\n1", "fig-cap"),
        Some("Issue#42 fixed"),
        "a `#` with no whitespace before it is text"
    );
    let doc = render_document("```{python}\n#| echo: false  # hide setup\nSECRET = 1\n```\n");
    assert!(
        !doc.blocks.iter().any(|b| b.html.contains("SECRET")),
        "a hidden cell's code is not published: {:?}",
        doc.blocks
    );
}

#[test]
fn captioned_code_listing_is_a_figure_not_a_bare_div() {
    // A `<figcaption>` is only valid inside a `<figure>`; the numbered code listing must
    // wrap as `<figure class="tali-listing">` (valid HTML, and the same float semantics
    // used for `lst-`). The `.tali-listing` margin already zeroes the UA figure
    // indent, so the element swap is style-neutral.
    let doc =
        render_document("```{python}\n#| label: lst-demo\n#| lst-cap: My listing\nx = 1\n```\n");
    let html: String = doc.blocks.iter().map(|b| b.html.as_str()).collect();
    assert!(
        has_tag(&html, "figure", &[]) && has_tag(&html, "*", &[("class", "tali-listing")]),
        "the listing must wrap in a <figure class=\"tali-listing\">: {html}"
    );
    assert!(
        has_tag(&html, "*", &[("class", "tali-listing-caption")]),
        "the numbered caption must survive: {html}"
    );
    assert!(
        !html.contains("<div class=\"tali-listing\""),
        "the listing must no longer be a bare <div> (invalid figcaption): {html}"
    );
}

/// A folded cell's disclosure label is one plain `<summary>`, whether the author wrote
/// `#| code-summary:` or the tool fell back to "Code": both are set as the same label, so
/// the fallback carries no marker class for a rule to hang on.
#[test]
fn a_code_fold_summary_is_one_plain_element() {
    let generated = render_document("```{python}\n#| code-fold: true\nx = 1\n```\n");
    assert!(
        has_element(&generated.blocks[0].html, "summary", &[], "Code</summary>"),
        "the \"Code\" fallback is a plain summary: {}",
        generated.blocks[0].html
    );
    let authored = render_document(
        "```{python}\n#| code-fold: true\n#| code-summary: How the data was generated\nx = 1\n```\n",
    );
    assert!(
        has_element(
            &authored.blocks[0].html,
            "summary",
            &[],
            "How the data was generated</summary>"
        ),
        "`code-summary:` is the author's: {}",
        authored.blocks[0].html
    );
}

/// `code-fold: show` (fold, but start open) was cut on 2026-12-04 at zero use: `true` is the
/// one value that folds, and `show` leaves the listing unfolded like any other value.
#[test]
fn code_fold_show_does_not_fold() {
    let h = &render_document("```{python}\n#| code-fold: show\nx = 1\n```\n").blocks[0].html;
    assert!(!h.contains("<details"), "{h}");
}
