//! What the editor reads past the open buffer: the enclosing `_site.yml` project's page
//! registry (the buffer lint and `siteMap`), behind a stat-validated memo, and the anchors one
//! page defines, located in the file the author wrote them in (go-to-definition into a
//! partial).
//!
//! **Why a memo, and not an index.** The registry is read on every keystroke, and a file
//! watcher would put invalidation and background state into a component whose statelessness
//! is why it is reliable. Instead the registry is cached and validated by `stat`ing every
//! page and comparing `(mtime, len)`: a stat is orders of magnitude cheaper than the
//! read-plus-parse it guards, and the failure mode is "rebuilt when it need not have been",
//! never "served stale data".

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A cross-reference anchor one page defines, located where the author wrote it.
pub(crate) struct PageAnchor {
    pub id: String,
    /// The file the author wrote the anchor in: the page, or the `{{< include >}}` partial
    /// when the anchor lives there. Always paired with a line in THAT file's numbering.
    pub path: PathBuf,
    /// 0-based line of the defining site, in `path`'s own numbering (see [`origin_of`]).
    pub line: u32,
}

/// What a page looked like when it was last walked: enough to notice an edit without
/// watching the filesystem.
type Stamp = (PathBuf, Option<std::time::SystemTime>, u64);

/// The stat-validated memo described in the module docs, keyed by project root: `build`
/// runs again only when a page's or `_site.yml`'s `(mtime, len)` stamp moved.
///
/// Keyed rather than single-entry because an editor routinely has files from more than one
/// project open at once (a chapter of the guide beside a corpus document). A single entry
/// would re-walk both whenever the author moved between them, turning the memo into pure
/// overhead exactly when it matters.
pub(crate) struct StatMemo<T> {
    build: fn(&Path) -> T,
    entries: HashMap<PathBuf, (T, Vec<Stamp>)>,
    /// How many real builds have happened. Test-visible so the memo cannot be decoration.
    builds: usize,
}

impl<T> StatMemo<T> {
    fn with(build: fn(&Path) -> T) -> Self {
        Self {
            build,
            entries: HashMap::new(),
            builds: 0,
        }
    }

    /// Builds actually performed. Read by `an_unchanged_project_is_not_re_discovered`;
    /// without it a memo that always missed would
    /// still pass every correctness test.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn builds(&self) -> usize {
        self.builds
    }

    /// The value for `page`'s enclosing project, or `None` when no `_site.yml` sits above it.
    /// Uses the `.git`-crossing walk.
    pub(crate) fn get(&mut self, page: &Path) -> Option<&T> {
        let root = taliesin_core::site::enclosing_site_root_across_git(page.parent()?)?;
        let stamps = stamps_for(&root);
        let fresh = self
            .entries
            .get(&root)
            .is_some_and(|(_, seen)| *seen == stamps);
        if !fresh {
            self.entries
                .insert(root.clone(), ((self.build)(&root), stamps));
            self.builds += 1;
        }
        self.entries.get(&root).map(|(value, _)| value)
    }
}

/// The enclosing project's page registry ([`taliesin_core::Site::discover`]). It sits on the
/// per-keystroke diagnostic path: only the registry knows that `b.html` is a real page and
/// whether the buffer is one, and it is what `siteMap` answers from.
///
/// Validated by the same `(mtime, len)` stamps, so an edit to any page in the project (or to
/// `_site.yml`) rebuilds it and nothing serves a stale registry. The buffer being edited is
/// *not* read from disk (`validate_cross_page_links_for_src` takes the live text), so the
/// author's own unsaved typing never invalidates this.
pub(crate) type SiteCache = StatMemo<taliesin_core::Site>;

impl SiteCache {
    /// Whether a file is a *page* of the project `get` returns is settled by the caller
    /// (`lint::buffer_diagnostics_in_site`), so that one place decides it: an include
    /// partial and a `draft: true` chapter are both inside a project and are both linted
    /// standalone.
    ///
    /// `DraftMode::Exclude` matches `build --check-only`, the parity this whole path claims.
    pub(crate) fn new() -> Self {
        Self::with(taliesin_core::Site::discover)
    }
}

/// Where each publishable page of the project rooted at `root` is served: `rel` (the source
/// path, project-relative, POSIX) paired with `url`.
///
/// The companion's only structural question about a project — *where is this document
/// served?* — asked so the preview webview opens at the page the author is editing rather
/// than at the home page. It must be answered here and not in TypeScript: `.tmd`→`.html`,
/// `index` handling and the draft exclusion all live in Rust, and a
/// second implementation over there is exactly what the LSP rewrite existed to delete. This
/// was `taliesin map --format json`, spawned once per preview, until Wave 2 cut the verb; the
/// same registry now answers in-process off [`SiteCache`].
///
/// `None` when `root` encloses no project, or a project with no pages — both of which the
/// client reads as "fall back to the single-file preview".
pub(crate) fn site_map(sites: &mut SiteCache, root: &Path) -> Option<serde_json::Value> {
    // `_site.yml` rather than `root` itself: `SiteCache::get` is keyed on a *page* and walks
    // up from its parent.
    let site = sites.get(&root.join("_site.yml"))?;
    if site.pages.is_empty() {
        return None;
    }
    let pages: Vec<serde_json::Value> = site
        .pages
        .iter()
        .map(|p| serde_json::json!({ "rel": p.rel, "url": p.url }))
        .collect();
    Some(serde_json::json!({ "pages": pages }))
}

/// `(path, mtime, len)` for every page, in `collect_pages` order so two runs compare equal.
///
/// `_site.yml` is stamped alongside the pages because every rule that reads the project config
/// changes what a page's diagnostics should say without the page itself changing.
fn stamps_for(root: &Path) -> Vec<Stamp> {
    let mut inputs = vec![root.join("_site.yml")];
    taliesin_core::site::collect_pages(root, &mut inputs);
    inputs
        .into_iter()
        .map(|p| {
            let meta = std::fs::metadata(&p).ok();
            let mtime = meta.as_ref().and_then(|m| m.modified().ok());
            let len = meta.map(|m| m.len()).unwrap_or(0);
            (p, mtime, len)
        })
        .collect()
}

/// The cross-reference anchors `page` defines in `text` (its live buffer), its includes
/// resolved first, so an anchor authored in an `_includes/` partial is found as the render
/// finds it, then located back to the partial by [`origin_of`], because that is where the
/// author has to go to change it. First definition wins, as in the render.
pub(crate) fn page_anchors(page: &Path, text: &str) -> Vec<PageAnchor> {
    let base = page.parent().unwrap_or_else(|| Path::new("."));
    // The source map is kept, not discarded: `anchor_sites` counts lines in the EXPANDED
    // buffer, which is the page's own numbering only until the first `{{< include >}}`
    // shifts everything below it.
    let (src, origins) = taliesin_core::includes::resolve(text, base);
    let mut seen = std::collections::HashSet::new();
    let mut anchors = Vec::new();
    for (id, buffer_line, _) in crate::lsp_nav::anchor_sites(&src) {
        if seen.insert(id.clone()) {
            let (path, line) = origin_of(page, base, &origins, buffer_line as usize + 1);
            anchors.push(PageAnchor {
                id,
                path,
                // The source map reports a 1-based line; everything on the LSP wire is
                // 0-based.
                line: line.saturating_sub(1) as u32,
            });
        }
    }
    anchors
}

/// Map a 1-based **buffer** line of `page`'s expanded source back to the file and 1-based
/// line the author actually wrote it on.
///
/// This is the LSP-side half of the render pipeline's `map_origin`: a location handed to an
/// editor may only ever pair a file with a line in THAT file's numbering. A buffer line put
/// against the page's own path is not a near miss — any include shifts every line below it,
/// so F12 opened a real file at a line the anchor is not on (`corpus/single-page-report`
/// records `fig-model-hierarchical` at buffer line 131 of a 45-line `index.tmd`, which the
/// editor silently clamps to the end).
///
/// An anchor authored inside a partial belongs to that partial: the source map's label is
/// relative to the page's own directory (`data-source-file`'s contract), so it is joined back
/// onto `base` and normalized. With no map entry — an empty document, or a line past its end —
/// the buffer line IS the page's line, because there was nothing to expand.
fn origin_of(
    page: &Path,
    base: &Path,
    origins: &[taliesin_core::includes::LineOrigin],
    buffer_line: usize,
) -> (PathBuf, usize) {
    match origins.get(buffer_line.saturating_sub(1)) {
        Some(o) => (
            o.file.as_ref().map_or_else(
                || page.to_path_buf(),
                |f| taliesin_core::includes::absolutize(&base.join(f)),
            ),
            o.line,
        ),
        None => (page.to_path_buf(), buffer_line),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch directory following the house idiom (no `tempfile` dependency in this crate).
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tali-lspproj-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A two-page project: `index.tmd` defines `fig-one` and references `fig-two`;
    /// `ch/two.tmd` defines `fig-two` and references `fig-one` and a dangling `fig-gone`.
    fn fixture(name: &str) -> PathBuf {
        let root = scratch(name);
        std::fs::write(root.join("_site.yml"), "title: t\n").unwrap();
        std::fs::create_dir_all(root.join("ch")).unwrap();
        std::fs::write(
            root.join("index.tmd"),
            "# Index\n\n![p](i.png){#fig-one}\n\nSee @fig-two.\n",
        )
        .unwrap();
        std::fs::write(
            root.join("ch/two.tmd"),
            "# Two\n\n![t](t.png){#fig-two}\n\n## Deeper\n\nSee @fig-one and @fig-gone.\n",
        )
        .unwrap();
        root
    }

    /// An anchor's recorded location must be in the AUTHOR's coordinate system, not the
    /// post-include buffer's.
    ///
    /// `scan_page_anchors` counts lines in the expanded buffer, so the first
    /// `{{< include >}}` on a page shifts every anchor below it by the whole partial's
    /// length. Pairing that number with the page's own path — the mismatch the
    /// `source_file`/mapped-line rule forbids — sent F12 N lines past the heading, or to
    /// the clamped end of a file with nothing to signal it.
    #[test]
    fn an_anchor_below_an_include_reports_the_authors_own_file_and_line() {
        let root = scratch("include-lines");
        std::fs::write(root.join("_site.yml"), "title: t\n").unwrap();
        std::fs::create_dir_all(root.join("_includes")).unwrap();
        // Five lines, so the shift is unmistakable and no off-by-one can pass by luck.
        std::fs::write(
            root.join("_includes/intro.tmd"),
            "Some intro prose.\n\n![Included](inc.png){#fig-included}\n\nMore prose.\n",
        )
        .unwrap();
        std::fs::write(
            root.join("chapter.tmd"),
            "![Chapter](c.png){#fig-chapter}\n\n{{< include _includes/intro.tmd >}}\n\n\
             ![After](a.png){#fig-after}\n",
        )
        .unwrap();

        let page = root.join("chapter.tmd");
        let anchors = page_anchors(&page, &std::fs::read_to_string(&page).unwrap());
        let at = |id: &str| anchors.iter().find(|a| a.id == id).unwrap();

        // Above the include: unchanged, and the control that proves the fixture is walked.
        let before = at("fig-chapter");
        assert!(before.path.ends_with("chapter.tmd"));
        assert_eq!(before.line, 0, "an anchor above the include is untouched");

        // Below it: the partial is five lines where the directive was one, so the buffer
        // line is 9 while the author's is 5.
        let after = at("fig-after");
        assert!(
            after.path.ends_with("chapter.tmd"),
            "an anchor written in the page belongs to the page: {}",
            after.path.display()
        );
        assert_eq!(
            after.line, 4,
            "`fig-after` is on the 5th line of chapter.tmd (0-based 4); a buffer line would be 8"
        );

        // Inside it: the anchor belongs to the partial that defines it, at the partial's
        // own line. Naming the page here would be a real, openable file at a wrong line.
        let inside = at("fig-included");
        assert!(
            inside.path.ends_with("_includes/intro.tmd"),
            "an anchor authored in a partial must resolve to the partial: {}",
            inside.path.display()
        );
        assert_eq!(
            inside.line, 2,
            "`fig-included` is on the 3rd line of the partial (0-based 2)"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The same property over a real page instead of a fixture: every anchor recorded must
    /// actually be written at the file and line it names.
    ///
    /// `corpus/single-page-report` is the shape that motivated this: seven
    /// `{{< include >}}`s, with three `{#fig-}` anchors inside the third partial, and cells
    /// labelled `#| label: fig-…` inside partials too. So a regression through any other
    /// route than the one above still fails here.
    #[test]
    fn every_recorded_anchor_is_written_where_the_walk_says_it_is() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/single-page-report");
        let page = root.join("index.tmd");
        let mut checked = 0;
        for a in &page_anchors(&page, &std::fs::read_to_string(&page).unwrap()) {
            let body = std::fs::read_to_string(&a.path).unwrap_or_default();
            let line = body.lines().nth(a.line as usize).unwrap_or("");
            let label = taliesin_core::render::option_directive(line)
                .and_then(|o| o.split_once(':'))
                .is_some_and(|(k, v)| k.trim() == "label" && v.trim() == a.id);
            assert!(
                line.contains(&format!("{{#{}", a.id)) || label,
                "`{}` is recorded at {}:{} , which reads {line:?}",
                a.id,
                a.path.display(),
                a.line + 1
            );
            checked += 1;
        }
        assert!(checked > 0, "no anchor in the report to check");
    }

    /// A page's anchors are what defines one on the built page (audit 2026-09-24, scanners
    /// #6c): a cell's `#| label:` too, and never an anchor shown in a sample, commented out
    /// or in indented code.
    #[test]
    fn a_page_defines_its_cell_labels_and_nothing_it_only_shows() {
        let root = scratch("defines");
        std::fs::write(root.join("_site.yml"), "title: t\n").unwrap();
        std::fs::write(
            root.join("two.tmd"),
            [
                "![Two](t.png){#fig-two}",
                "",
                "<!-- ![Old](o.png){#fig-old} -->",
                "",
                "    ![Indented](i.png){#fig-indented}",
                "",
                "```markdown",
                "#| label: fig-shown",
                "```",
                "",
                "```{python}",
                "#| label: fig-cell",
                "x = 1",
                "```",
            ]
            .join("\n"),
        )
        .unwrap();
        let page = root.join("two.tmd");
        let anchors = page_anchors(&page, &std::fs::read_to_string(&page).unwrap());
        let mut got: Vec<(&str, u32)> = anchors.iter().map(|a| (a.id.as_str(), a.line)).collect();
        got.sort_unstable();
        assert_eq!(got, [("fig-cell", 11), ("fig-two", 0)]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The SiteCache's whole reason to exist, and the one property no correctness test can
    /// see: this memo sits on the per-keystroke path, where a full `Site::discover` was
    /// measured at 188 ms against 14 ms for the entire rest of the lint. A cache that always
    /// missed would publish exactly the right diagnostics and make typing unusable.
    #[test]
    fn an_unchanged_project_is_not_re_discovered() {
        let root = fixture("site-memo");
        let probe = root.join("index.tmd");
        let mut cache = SiteCache::new();
        assert!(cache.get(&probe).is_some(), "the fixture is a project");
        assert_eq!(cache.builds(), 1, "the first get must actually discover");
        cache.get(&probe).unwrap();
        assert_eq!(
            cache.builds(),
            1,
            "a second get on an unchanged project re-discovered the whole site"
        );

        // And the other half, or the memo would serve a page registry that no longer
        // matches the tree: an external edit to a page the author is not typing in — which
        // is exactly what `didChangeWatchedFiles` now re-publishes for — must invalidate it.
        std::fs::write(root.join("ch/three.tmd"), "# Three {#sec-three}\n").unwrap();
        cache.get(&probe).unwrap();
        assert_eq!(
            cache.builds(),
            2,
            "a page added to the project must invalidate the site memo"
        );

        // An existing page rewritten with a longer body, so both mtime and length differ.
        std::fs::write(
            root.join("ch/two.tmd"),
            "# Two\n\n![t](t.png){#fig-two}\n\n## Deeper\n\nSee @fig-one.\n\n![q](q.png){#fig-late}\n",
        )
        .unwrap();
        cache.get(&probe).unwrap();
        assert_eq!(
            cache.builds(),
            3,
            "a page changed on disk must invalidate the site memo"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A document with no `_site.yml` above it has no project, and must be linted as the
    /// standalone document it is rather than borrowing an unrelated neighbour's registry.
    #[test]
    fn a_document_outside_any_project_has_no_site() {
        let dir = scratch("site-solo");
        let solo = dir.join("solo.tmd");
        std::fs::write(&solo, "# Solo\n").unwrap();
        let mut cache = SiteCache::new();
        assert!(cache.get(&solo).is_none());
        assert_eq!(cache.builds(), 0, "nothing to discover, nothing discovered");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
