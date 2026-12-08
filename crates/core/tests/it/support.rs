//! Shared helpers for the integration tests: the `it` binary's modules, and `cwd.rs`, which
//! pulls this file in with `#[path]`. Not every binary uses every item, hence the
//! module-wide `dead_code` allow.
#![allow(dead_code)]

use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use taliesin_core::render::{Tag, attrs, tags};

/// The repository root, the workspace dir that holds `crates/`, `corpus/` and `tools/`.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A repo-relative file's text.
pub fn read(rel: &str) -> String {
    let p = repo_root().join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// The repository's `corpus/` directory (the spec documents), resolved relative
/// to the `taliesin-core` crate the test belongs to.
pub fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

/// Where [`RenderPage::render_page`] links the shared bundle: the site build's `_assets/`
/// (a test reads the markup, never these hrefs' depth).
pub const TEST_ASSETS: taliesin_core::ExternalAssets<'static> = taliesin_core::ExternalAssets {
    app_css: "_assets/app.css",
    katex_css: "_assets/katex.css",
    app_js: "_assets/app.js",
    jslibs_js: "_assets/jslibs.js",
};

/// A project's pages as the site build writes them.
pub trait RenderPage {
    /// One page (by rel-path or URL) rendered, finished and wrapped in its chrome linking
    /// `_assets/` (`Site::page_html_external`). `None` when it is no page of the site.
    fn render_page(&self, rel_or_url: &str) -> Option<String>;

    /// The build's last two steps for a rendered `doc`: `Site::finish_blocks`, then the page
    /// in its chrome. Returns the page with the render's and the finish's warnings.
    fn finish_page(
        &self,
        page: &taliesin_core::Page,
        doc: taliesin_core::RenderedDoc,
    ) -> (String, Vec<taliesin_core::render::Warning>);
}

impl RenderPage for taliesin_core::Site {
    fn render_page(&self, rel_or_url: &str) -> Option<String> {
        let page = self.page(rel_or_url)?;
        let src = taliesin_core::includes::read_source(&page.input).ok()?;
        let base = page.input.parent().unwrap_or(&self.root);
        let doc = taliesin_core::render_document_scoped_with_site(
            &src,
            base,
            Some(&self.render_defaults()),
        );
        Some(self.finish_page(page, doc).0)
    }

    fn finish_page(
        &self,
        page: &taliesin_core::Page,
        mut doc: taliesin_core::RenderedDoc,
    ) -> (String, Vec<taliesin_core::render::Warning>) {
        let mut warnings = std::mem::take(&mut doc.warnings);
        doc.toc = self.finish_blocks(page, &mut doc.blocks, &mut warnings, None, doc.toc_explicit);
        (self.page_html_external(page, &doc, TEST_ASSETS), warnings)
    }
}

/// A rendered page with the *contents* of every `<script>` and `<style>` blanked, for
/// assertions about the page's own markup.
///
/// A built page inlines the bundled CSS and JS, so a `contains("…")` against the whole
/// page can be satisfied by a comment or a selector inside those assets rather than by
/// anything the renderer emitted. That is not hypothetical: `06-skip-link.js` opens by
/// quoting `<main id="tali-main" tabindex="-1">` verbatim to say what the server already
/// does, so the a11y chrome test passed with the real `<main>` emission commented out, and
/// every `tali-site-nav` / `tali-site-footer` needle is also a selector in `site.css`.
///
/// The tags survive (only their bodies are emptied) so a needle *about* a script or style
/// element (`<script type="application/tali-js">`, `<script src=…>`) still works.
pub fn markup_only(page: &str) -> String {
    let mut out = String::with_capacity(page.len());
    let mut rest = page;
    while let Some((at, tag)) = ["<script", "<style"]
        .iter()
        .filter_map(|t| rest.find(t).map(|i| (i, *t)))
        .min()
    {
        // The open tag itself is markup and is kept whole; only what it wraps goes.
        let Some(open_end) = rest[at..].find('>').map(|i| at + i + 1) else {
            // An unterminated open tag: keep what precedes it, drop the rest unread.
            out.push_str(&rest[..at]);
            rest = "";
            break;
        };
        out.push_str(&rest[..open_end]);
        let close = format!("</{}", &tag[1..]);
        match rest[open_end..].find(&close) {
            Some(i) => rest = &rest[open_end + i..],
            // An unclosed script/style: drop what it swallowed rather than assert on it.
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The decoded value of `tag`'s attribute `name`, read through [`attrs`].
pub fn attr_value<'a>(tag: &Tag<'a>, name: &str) -> Option<std::borrow::Cow<'a, str>> {
    attrs(tag)
        .find(|a| a.name.eq_ignore_ascii_case(name))
        .map(|a| a.value)
}

/// Whether `tag` is a `name` element (any element for `"*"`) carrying every `(attr, value)`
/// pair. A value of `"*"` matches any value, a valueless attribute included.
pub fn tag_matches(tag: &Tag<'_>, name: &str, want: &[(&str, &str)]) -> bool {
    (name == "*" || tag.name.eq_ignore_ascii_case(name))
        && want
            .iter()
            .all(|(k, v)| attr_value(tag, k).is_some_and(|got| *v == "*" || got == *v))
}

/// The first opening tag in `html` that [`tag_matches`], read through the tag walker, so
/// prose, a code sample or an inlined bundle that only SHOWS the markup never answers.
pub fn find_tag<'a>(html: &'a str, name: &str, want: &[(&str, &str)]) -> Option<Tag<'a>> {
    tags(html).find(|t| tag_matches(t, name, want))
}

/// Whether `html` has an element [`find_tag`] would find.
pub fn has_tag(html: &str, name: &str, want: &[(&str, &str)]) -> bool {
    find_tag(html, name, want).is_some()
}

/// How many such elements `html` has.
pub fn count_tags(html: &str, name: &str, want: &[(&str, &str)]) -> usize {
    tags(html).filter(|t| tag_matches(t, name, want)).count()
}

/// Whether `html` has such an element whose content starts with `content` (text, or the
/// markup nested first inside it).
pub fn has_element(html: &str, name: &str, want: &[(&str, &str)], content: &str) -> bool {
    tags(html)
        .any(|t| tag_matches(&t, name, want) && html[t.at + t.text.len()..].starts_with(content))
}

/// Whether the first tag in `html` (a block's root) [`tag_matches`].
pub fn leading_tag_is(html: &str, name: &str, want: &[(&str, &str)]) -> bool {
    tags(html)
        .next()
        .is_some_and(|t| tag_matches(&t, name, want))
}

/// A fresh directory under the system temp dir, removed on drop, so a test that fails an
/// assert cleans up too. Derefs to its path. The same type as `taliesin_core`'s
/// `testutil::TempDir`, which the unit tests use.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "tali-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    /// Write a file (creating parent dirs) relative to the root.
    pub fn file(&self, rel: &str, body: impl AsRef<[u8]>) -> &Self {
        let f = self.0.join(rel);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, body).unwrap();
        self
    }
}

impl Default for TempDir {
    fn default() -> Self {
        Self::new()
    }
}

impl Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Run `script` in node and return its stdout, or `None` when node is absent (which
/// `TALIESIN_REQUIRE_NODE` turns into a failure).
pub fn node(script: &str) -> Option<String> {
    let require = std::env::var_os("TALIESIN_REQUIRE_NODE").is_some();
    let have_node =
        matches!(Command::new("node").arg("--version").output(), Ok(o) if o.status.success());
    if !have_node {
        assert!(
            !require,
            "TALIESIN_REQUIRE_NODE=1 but `node` is unavailable: the node-backed rules \
             cannot run, and skipping them is how this coverage silently dies"
        );
        eprintln!("skipping a node-backed test: node unavailable");
        return None;
    }
    let out = Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .expect("launch node");
    assert!(
        out.status.success(),
        "node failed running the script:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(
        String::from_utf8(out.stdout)
            .expect("utf-8")
            .trim()
            .to_string(),
    )
}
