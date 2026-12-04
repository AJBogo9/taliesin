//! KaTeX math, inline and display, and numbered equations.

use super::*;

#[test]
fn dollar_math_is_rendered_by_katex() {
    let doc = render_document("The value $x^2$ is positive.\n");
    let h = &doc.blocks[0].html;
    assert!(h.contains("katex"), "expected katex markup, got: {h}");
    assert!(
        !h.contains("$x^2$"),
        "raw dollar math should be consumed: {h}"
    );
}

#[test]
fn display_math_block_renders() {
    let doc = render_document("$$\n\\sum_{i=1}^n x_i\n$$\n");
    assert!(
        doc.body_html().contains("katex-display"),
        "got: {}",
        doc.body_html()
    );
}

/// A display-math block whose continuation lines begin with `+`, `-` or `*` must
/// still render as one equation. `math_dollars` is an INLINE extension, so a
/// multi-line `$$…$$` lives inside a paragraph — and CommonMark lets a list marker
/// interrupt a paragraph. Before the fix, comrak split the block into a paragraph
/// plus a `<ul>`: the `$$` shipped as literal text, the math never typeset, and the
/// leading operator was swallowed as the bullet marker, so `a = b - c - d` rendered
/// as "a = b" followed by bullets "c" and "d". Silent corruption of the equation's
/// meaning, which is why this is pinned per marker rather than once.
#[test]
fn display_math_survives_list_marker_continuation_lines() {
    for (marker, src) in [
        (
            "+",
            "$$\n\\mathbb{E}\\left[(y - \\hat f(x))^2\\right]\n  = \\operatorname{Bias}^2\n  + \\operatorname{Var}\n  + \\sigma^2\n$$\n",
        ),
        ("-", "$$\na = b\n  - c\n  - d\n$$\n"),
        ("*", "$$\na = b\n  * c\n$$\n"),
        (
            "aligned+",
            "$$\n\\begin{aligned}\nL &= \\sum_i \\log p(x_i)\\\\\n  + \\lambda \\lVert \\theta \\rVert^2\n\\end{aligned}\n$$\n",
        ),
        ("0-indent-", "$$\na = b\n- c\n$$\n"),
    ] {
        let doc = render_document(src);
        let h = doc.body_html();
        assert!(
            h.contains("katex-display"),
            "[{marker}] expected one display-math block, got: {h}"
        );
        assert!(
            !h.contains("<ul"),
            "[{marker}] continuation line was parsed as a list: {h}"
        );
        assert!(
            !h.contains("$$"),
            "[{marker}] `$$` delimiters leaked as literal text: {h}"
        );
    }
}

/// The masking that fixes the case above must not reach into fenced code, where a
/// `$$` line is literal content (documentation that *shows* display math) and a
/// `-` line is a real list in an example.
#[test]
fn display_math_masking_leaves_fenced_code_alone() {
    let doc = render_document("```\n$$\na = b\n- c\n$$\n```\n");
    let h = doc.body_html();
    assert!(
        h.contains("$$"),
        "code block must keep its literal `$$`: {h}"
    );
    assert!(
        h.contains("- c"),
        "code block must keep its literal `- c`: {h}"
    );
    assert!(
        !h.contains("katex"),
        "nothing inside a code fence may be typeset: {h}"
    );
}

#[test]
fn bare_latex_environment_renders_as_display_math() {
    let doc = render_document("\\begin{align*}\na &= b \\\\\nc &= d\n\\end{align*}\n");
    assert_eq!(doc.blocks.len(), 1);
    let h = &doc.blocks[0].html;
    // rendered as a display-math block (the raw TeX only survives inside
    // KaTeX's <annotation>, which is expected).
    assert!(h.contains("tali-math-block"), "got: {h}");
    assert!(
        h.contains("katex-display"),
        "expected display math, got: {h}"
    );
}

#[test]
fn display_equation_label_becomes_numbered_id() {
    // A display equation labelled `$$ ... $$ {#eq-foo}` consumes the attribute,
    // emits a matching `id`, and gets a number.
    let src = "$$\nX = 1\n$$ {#eq-foo}\n";
    let html = render_document(src).body_html();
    assert!(
        has_tag(&html, "*", &[("id", "eq-foo")]),
        "equation did not get its #eq-foo id"
    );
    assert!(
        !html.contains("{#eq-foo}"),
        "the {{#eq-foo}} attribute leaked as text"
    );
    assert!(
        html.contains("tali-eqn-number"),
        "equation was not numbered"
    );
}
