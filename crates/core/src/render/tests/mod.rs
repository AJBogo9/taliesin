//! The render module's tests. This file holds the helpers the topic modules share and the
//! tests of `mod.rs`'s own small functions. Each topic module renders documents for one
//! subject; `bundled_assets` reads the shipped CSS and JS without rendering.

use super::*;
use crate::testutil::TempDir;

mod block_model;
mod bundled_assets;
mod cells;
mod device_theme;
mod fenced_divs;
mod figures;
mod footnotes;
mod front_matter;
mod headings;
mod inputs;
mod line_passes;
mod markdown;
mod markup;
mod math;
mod page_assembly;
mod title_block;

/// The page `build <file.tmd>` writes for a finished doc: standalone, everything inline.
fn built_page(doc: &RenderedDoc, fallback_title: &str) -> String {
    render_doc_to_page(doc, fallback_title, None, AssetMode::Inline)
}

/// [`built_page`] for a source string.
fn render_html_page(src: &str, fallback_title: &str) -> String {
    built_page(&render_document(src), fallback_title)
}

/// Read the value of an HTML attribute off a block's LEADING start tag (e.g. `id="..."`).
///
/// Bounded to that one tag, and matched as a name, through [`tags`]/[`attrs`]: a bare
/// `find(" id=\"")` over a whole block would answer with an id from an element nested
/// inside it, or from a code sample merely showing one — and would miss an author's
/// single-quoted spelling of the real thing.
fn extract_attr(html: &str, name: &str) -> Option<String> {
    let tag = tags(html).next()?;
    attr_value(&tag, name).map(std::borrow::Cow::into_owned)
}

/// Whether `tag` is a `name` element (any element for `"*"`) carrying every `(attr, value)`
/// pair. A value of `"*"` matches any value, a valueless attribute included.
fn tag_matches(tag: &Tag<'_>, name: &str, want: &[(&str, &str)]) -> bool {
    (name == "*" || tag.name.eq_ignore_ascii_case(name))
        && want
            .iter()
            .all(|(k, v)| attr_value(tag, k).is_some_and(|got| *v == "*" || got == *v))
}

/// The first opening tag in `html` that [`tag_matches`], read through the tag walker, so
/// prose or a code sample that only SHOWS the markup never answers.
fn find_tag<'a>(html: &'a str, name: &str, want: &[(&str, &str)]) -> Option<Tag<'a>> {
    tags(html).find(|t| tag_matches(t, name, want))
}

/// Whether `html` has an element [`find_tag`] would find.
fn has_tag(html: &str, name: &str, want: &[(&str, &str)]) -> bool {
    find_tag(html, name, want).is_some()
}

/// How many such elements `html` has.
fn count_tags(html: &str, name: &str, want: &[(&str, &str)]) -> usize {
    tags(html).filter(|t| tag_matches(t, name, want)).count()
}

/// Whether `html` has such an element whose content starts with `content` (text, or the
/// markup nested first inside it).
fn has_element(html: &str, name: &str, want: &[(&str, &str)], content: &str) -> bool {
    tags(html)
        .any(|t| tag_matches(&t, name, want) && html[t.at + t.text.len()..].starts_with(content))
}

/// Whether the first tag in `html` (a block's root) [`tag_matches`].
fn leading_tag_is(html: &str, name: &str, want: &[(&str, &str)]) -> bool {
    tags(html)
        .next()
        .is_some_and(|t| tag_matches(&t, name, want))
}

fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every `.tmd` under `dir`, skipping committed build output (`_site/`) and the
/// freeze cache.
fn collect_tmd(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if p.is_dir() {
            if !matches!(name.as_str(), "_site" | "_freeze" | ".git") {
                collect_tmd(&p, out);
            }
        } else if name.ends_with(".tmd") {
            out.push(p);
        }
    }
}

#[test]
fn humanize_date_formats_iso_and_passes_through_everything_else() {
    assert_eq!(humanize_date("2026-04-14"), "14 April 2026"); // day un-padded
    assert_eq!(humanize_date("2026-05-01"), "1 May 2026");
    assert_eq!(humanize_date("2026-12-31"), "31 December 2026");
    // Non-ISO values are shown verbatim, never mangled.
    assert_eq!(humanize_date("Spring 2026"), "Spring 2026");
    assert_eq!(humanize_date("2026-13-01"), "2026-13-01"); // bad month
    assert_eq!(humanize_date("2026-04-14T09:00"), "2026-04-14T09:00"); // carries a time
    assert_eq!(humanize_date("26-4-14"), "26-4-14"); // not a 4-digit year
}

/// The `.bib` files a directly opened page cites from, for the editor (audit 2026-09-24,
/// bibtex #10): the page's own in the order it lists them, read as YAML from a front matter whose lines end at a lone `\r`
/// too, and only paths the render would read.
#[test]
fn bibliography_files_are_the_pages_own_in_order() {
    let dir = TempDir::new();
    std::fs::create_dir_all(dir.join("posts")).unwrap();
    std::fs::write(dir.join("_site.yml"), "title: S\n").unwrap();
    let base = dir.join("posts");
    let src = "---\rtitle: P\rbibliography: [a.bib, refs.json, b.bib]\r---\r\rBody.\r";
    let root = crate::includes::absolutize(&dir);
    assert_eq!(
        bibliography_files(src, &base),
        vec![root.join("posts/a.bib"), root.join("posts/b.bib")]
    );
}
