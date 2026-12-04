//! Standalone-image figures: detect an image-only paragraph as a `<figure>`,
//! emit the numbered figure / figcaption.
//! Split out of the render module; `use super::*` reaches the shared AST types
//! and helpers (AstNode, NodeValue, emit_children, parse_attrs, html escaping).

use super::*;

/// A standalone-image paragraph recognized as a figure.
pub(super) struct FigureParts {
    url: String,
    /// The image's markdown title (`![alt](src "title")`), empty when it has none.
    title: String,
    /// Rendered inline HTML of the caption (the image's alt content).
    caption: String,
    pub(super) attrs: DivAttrs,
}

/// If `node` is a paragraph that is a single image, optionally followed by a
/// `{#id key=val}` attribute block, return its figure parts. Any other content
/// in the paragraph (stray text, a link, a second image) disqualifies it, so it
/// falls through to ordinary inline-image rendering.
pub(super) fn figure_parts<'a>(node: &'a AstNode<'a>) -> Option<FigureParts> {
    let mut image: Option<&'a AstNode<'a>> = None;
    let mut attr_str: Option<String> = None;
    for child in node.children() {
        let d = child.data.borrow();
        match &d.value {
            NodeValue::Image(_) => {
                if image.is_some() {
                    return None;
                }
                drop(d);
                image = Some(child);
            }
            NodeValue::SoftBreak | NodeValue::LineBreak => {}
            NodeValue::Text(t) => {
                let t = t.trim();
                if t.is_empty() {
                    continue;
                }
                match t.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                    Some(a) if attr_str.is_none() => attr_str = Some(a.trim().to_string()),
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    let image = image?;
    let (url, title) = match &image.data.borrow().value {
        NodeValue::Image(link) => (link.url.clone(), link.title.clone()),
        _ => return None,
    };
    let mut caption = String::new();
    emit_children(image, &mut caption);
    let attrs = parse_attrs(attr_str.as_deref().unwrap_or(""));
    // Only a `#fig-` id makes a figure, as the guide documents. An image with alt text and
    // no label used to become "Figure N" too, captioned with its alt: writing good alt text
    // changed the page and shifted every `@fig-` number after it (audit images #9). An
    // unlabelled image stays an image, with its alt.
    if !attrs.id.as_deref().is_some_and(|i| i.starts_with("fig-")) {
        return None;
    }
    Some(FigureParts {
        url,
        title,
        caption,
        attrs,
    })
}

/// Render a recognized figure as a numbered `<figure>` carrying the block data
/// attributes. The image keeps its intrinsic size: `width=`, `height=` and `dark=` were cut on
/// 2026-12-04 at zero use, and none is read.
///
/// A figure is centred, full stop. `fig-align=` was cut on 2026-08-09: it took three values
/// and only `right` had a stylesheet rule to its name. `left` emitted `tali-figure-left`,
/// which no stylesheet has ever defined: it looked right only because left is the inherited
/// default, so the third documented value was a class that did nothing. Removing just that
/// value would have been worse than leaving it: the fallthrough is centre, so a figure the
/// author asked to be left would have silently centred, and a fence attribute has no
/// validator to say otherwise. Nothing in the corpus, the marketing site or either docs book
/// ever set `left` or `right`, and no page documented the attribute, so the whole knob went
/// and the default it was overriding stayed.
pub(super) fn emit_figure(fig: &FigureParts, block_attrs: &str, num: &str) -> String {
    let id_attr = id_attr(fig.attrs.id.as_deref());
    let align_class = " tali-figure-center";
    // `alt=""`: the figcaption is the image's description, so repeating it as alt made a
    // screen reader read the same sentence twice (audit images #9). The executed-figure
    // path has always done this (`kernel::render_media`).
    let alt = "";
    // The markdown title, as an inline image carries it.
    let title = match fig.title.as_str() {
        "" => String::new(),
        t => format!(" title=\"{}\"", escape_attr(t)),
    };
    let img = format!(
        "<img src=\"{}\" alt=\"{alt}\"{title} />",
        escape_attr(safe_url(&fig.url, true))
    );
    // `fig.caption` is already rendered HTML (the image's alt content), so it does not go
    // through `numbered_caption`, which parses markdown — but the generated label is the same
    // span, from the same helper, and like it drops the colon when there is no caption, so
    // the two paths cannot drift.
    let label = super::caption_label("Figure", num);
    let figcap = match fig.caption.trim() {
        "" => label,
        caption => format!("{label}: {caption}"),
    };
    format!(
        "<figure{block_attrs}{id_attr} class=\"tali-figure{align_class}\">\
         {img}\
         <figcaption>{figcap}</figcaption></figure>"
    )
}
