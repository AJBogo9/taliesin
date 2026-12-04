//! Bibliography-vs-citation mismatches: citations with no `bibliography:` declared.
//!
//! The inverse blind spot, a bare `@key` that never became a citation, is found by the
//! citation walk itself (`cite::render`), which already knows what prose is. It lived here
//! as a substring scan of the finished HTML until 2026-09-24, and read a key in an image's
//! `alt`, in inline code or in a comment as a bare one (audit G4).

use crate::frontmatter::FrontMatter;
use crate::render::{Block, Warning};

/// Citations are present (`cite::process` appended the `tali-references` section), the page
/// declares no `bibliography:`, and not one reference resolved, so every reference renders
/// as a raw key with no diagnostic of its own.
///
/// A page that declares one is left to that file's own diagnostics: a file that cannot be
/// read is already `bibliography file not found`, and a key it lacks is `broken citation`,
/// which is the true message even when every citation of a one-citation post is a typo
/// (audit 2026-09-24, bibtex #8).
///
/// The raw-key marker is `cite::process`'s unresolved branch, the only place a reference row
/// contains a `<code>` element.
pub fn citations_without_bibliography(fm: &FrontMatter, blocks: &[Block]) -> Vec<Warning> {
    let Some(refs) = blocks.iter().find(|b| b.id == "tali-references") else {
        return Vec::new();
    };
    let rows = refs.html.matches("class=\"csl-entry\">").count();
    let raw = refs.html.matches("</code></div>").count();
    if rows == 0 || raw < rows {
        return Vec::new();
    }
    if fm.get("bibliography").is_some() {
        return Vec::new();
    }
    vec![Warning::new(
        "citations are present but no `bibliography:` is declared, so every reference renders as a raw key",
    )]
}

// The `csl:` recognized-but-unsupported warning used to live here. It moved to
// `frontmatter::validate_unsupported_keys` so it fires on the RENDER path: this module is
// check-only (nothing under `serve/` calls it), so an author would have kept seeing the
// silence in the preview, which is the surface they actually read.
