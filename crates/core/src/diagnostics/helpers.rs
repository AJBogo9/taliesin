//! HTML / sourcepos helpers shared by more than one validator family.

/// Every value of the attribute called `name` (e.g. `"id"`) found in `html`, appended to
/// `out`. [`crate::render::attr_values`] is the one reader — see there for why a validator
/// may not spell this as a `name="` needle of its own.
pub(crate) fn collect_attr_values<'a>(
    html: &'a str,
    name: &'a str,
    out: &mut std::collections::HashSet<std::borrow::Cow<'a, str>>,
) {
    out.extend(crate::render::attr_values(html, name));
}

/// Whether `v` is a local file reference, i.e. not external, an in-page anchor, a data
/// URI, or a non-file scheme. The one definition: the build's file mirror asks it too.
pub fn is_local_ref(v: &str) -> bool {
    !v.is_empty()
        && !v.starts_with('#')
        && !v.starts_with("//")
        && !v.contains("://")
        && !v.starts_with("data:")
        && !v.starts_with("mailto:")
        && !v.starts_with("tel:")
        && !v.starts_with("vscode:")
        && !v.starts_with("javascript:")
}

/// The heading level (1..=6) of a block whose HTML opens with `<h1>`..`<h6>`, else `None`.
///
/// The renderer's own definition, re-exported rather than re-derived: this module carried a
/// third copy that accepted `<h1abc` and `<h7`, and a heading test that disagrees with the
/// renderer about what a heading is prices every outline diagnostic wrong.
pub(crate) use crate::render::block_heading_level as heading_level;
