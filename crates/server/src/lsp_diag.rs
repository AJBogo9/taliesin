//! What a buffer's diagnostics are: one file linted as the page it is, each finding routed to
//! the file it locates into.
//!
//! `publishDiagnostics` is the only transport: the server pushes a buffer's findings as the
//! author types, and an editor showing them is showing what the pre-publish lint would say.
//! A whole-project answer is `build <dir> --check-only`, from a terminal.

use std::path::Path;

/// One buffer's diagnostics, routed by the file each one locates into.
pub(crate) struct RoutedDiagnostics {
    /// Diagnostics located in the buffer itself: what attaches to the open URI.
    pub(crate) own: Vec<lsp_types::Diagnostic>,
    /// Diagnostics located in another file (an include partial), grouped by that file's
    /// canonical path, every range computed against THAT file's text on disk.
    pub(crate) foreign: Vec<(std::path::PathBuf, Vec<lsp_types::Diagnostic>)>,
}

/// Lint one file — an open buffer if the server holds one, otherwise the file on disk — as the
/// site page it actually is.
///
/// The one place a buffer becomes diagnostics, so what the editor squiggles and what
/// `--check-only` reports cannot drift apart. Routed by `Diagnostic::file` because
/// `(source_file, line)` is ONE coordinate pair: a diagnostic located into an include
/// partial carries the PARTIAL's line, and projecting that line onto the parent buffer
/// squiggled an unrelated (clamped) parent line while the partial's URI got nothing.
/// `Warning::file` is doc-base-relative (matching `Block::source_file`), so a foreign
/// file resolves against the buffer's own directory; one that resolves to nothing on
/// disk stays on the buffer, visible, rather than being dropped.
pub(crate) fn diagnose_file(
    sites: &mut crate::lsp_project::SiteCache,
    path: &Path,
    text: &str,
) -> RoutedDiagnostics {
    let lines: Vec<&str> = crate::lsp_pos::lines(text).collect();
    let site = sites.get(path);
    let own_name = path.display().to_string();
    let own_canon = std::fs::canonicalize(path).ok();
    let base = path.parent();
    let mut own = Vec::new();
    let mut groups: Vec<(std::path::PathBuf, Vec<crate::lint::Diagnostic>)> = Vec::new();
    for d in crate::lint::buffer_diagnostics_in_site(path, text, site) {
        let foreign_path = (d.file() != own_name)
            .then(|| {
                let p = Path::new(d.file());
                let joined = if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    base?.join(p)
                };
                std::fs::canonicalize(&joined).ok()
            })
            .flatten()
            .filter(|c| c.is_file() && Some(c) != own_canon.as_ref());
        match foreign_path {
            Some(fp) => match groups.iter().position(|(g, _)| *g == fp) {
                Some(i) => groups[i].1.push(d),
                None => groups.push((fp, vec![d])),
            },
            None => own.push(d.to_lsp(&lines)),
        }
    }
    let foreign = groups
        .into_iter()
        .map(|(fp, diags)| {
            // Clamp ranges against the PARTIAL's own text: clamping the partial's line
            // into the parent buffer was the defect this routing exists to fix.
            let ftext = std::fs::read_to_string(&fp).unwrap_or_default();
            let flines: Vec<&str> = crate::lsp_pos::lines(&ftext).collect();
            let lsp = diags.iter().map(|d| d.to_lsp(&flines)).collect();
            (fp, lsp)
        })
        .collect();
    RoutedDiagnostics { own, foreign }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp::resolve_code_actions;
    use crate::testutil::TempDir;
    use lsp_types::{TextDocumentIdentifier, Url};

    /// The line a squiggle lands on is comrak's line number read against **our** index of the
    /// buffer, so the two have to count lines the same way. CommonMark ends a line at a lone
    /// `\r` and `text.split('\n')` did not: in the buffer below (three CommonMark lines, not
    /// one `\n` in it) the cross-reference error is on line 3, the split saw a single line,
    /// and `to_lsp` clamped the squiggle onto the empty tail of the buffer at zero width.
    #[test]
    fn a_lone_cr_does_not_move_the_line_a_diagnostic_lands_on() {
        let mut sites = crate::lsp_project::SiteCache::new();
        // No `_site.yml` above it, so the buffer is linted standalone and nothing is read
        // from disk; the path only has to be a `.tmd` somewhere.
        let dir = TempDir::new();
        let path = dir.join("doc.tmd");
        let text = "para one\r\rSee @fig-nope for details.\n";
        let diags = diagnose_file(&mut sites, &path, text).own;
        let d = diags
            .first()
            .expect("the broken cross-reference is the diagnostic under test");
        assert_eq!(
            (d.range.start.line, d.range.end.line),
            (2, 2),
            "0-based line of `See @fig-nope …`, got {:?} for {:?}",
            d.range,
            d.message
        );
        assert!(
            d.range.end.character > d.range.start.character,
            "a squiggle the author can see, got {:?}",
            d.range
        );
    }

    /// A diagnostic located into an include partial (`Warning::file` is doc-base-relative)
    /// routes to the partial's canonical path with a range computed against the PARTIAL's
    /// own text, never onto the parent buffer at the partial's line: `(source_file, line)`
    /// is one coordinate pair, and clamping the partial's line into the parent squiggled
    /// an unrelated line.
    #[test]
    fn an_include_partials_diagnostic_routes_to_the_partial_at_its_own_line() {
        let dir = TempDir::new();
        std::fs::create_dir_all(dir.join("subsections")).unwrap();
        let text = "---\ntitle: R\n---\n\n{{< include subsections/_intro.tmd >}}\n";
        std::fs::write(dir.join("index.tmd"), text).unwrap();
        std::fs::write(
            dir.join("subsections/_intro.tmd"),
            "Intro prose.\n\nSee @fig-nope for details.\n",
        )
        .unwrap();
        let parent = std::fs::canonicalize(dir.join("index.tmd")).unwrap();
        let mut sites = crate::lsp_project::SiteCache::new();
        let routed = diagnose_file(&mut sites, &parent, text);
        assert!(
            routed
                .own
                .iter()
                .all(|d| !d.message.starts_with("broken cross-reference:")),
            "the partial's defect must not attach to the parent buffer: {:?}",
            routed.own.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        let (fpath, diags) = routed
            .foreign
            .iter()
            .find(|(p, _)| p.ends_with("subsections/_intro.tmd"))
            .expect("a foreign group for the partial");
        let d = diags
            .iter()
            .find(|d| d.message.starts_with("broken cross-reference:"))
            .unwrap_or_else(|| panic!("no broken xref on {fpath:?}: {diags:?}"));
        assert_eq!(
            d.range.start.line, 2,
            "0-based line of `See @fig-nope` in the partial's own numbering"
        );
    }

    /// A quick fix is built only from OUR diagnostics, and only for the range the editor
    /// asked about.
    ///
    /// `context.diagnostics` is whatever the client chose to echo, across every provider
    /// attached to the buffer. Building an edit from a foreign diagnostic means applying
    /// *our* replacement text at *their* range — in a `.tmd` that is a Pylance diagnostic
    /// inside a `{python}` cell, whose range is real and whose `data` is not ours to read.
    /// And `params.range` was ignored outright, so every fix in the file was offered at
    /// every cursor position.
    #[test]
    fn code_actions_are_scoped_to_our_diagnostics_and_the_requested_range() {
        use lsp_types::{Position, Range};
        let uri = Url::parse("file:///tmp/tali-lsp-ca-scope.tmd").unwrap();
        let ours = |line: u32| lsp_types::Diagnostic {
            range: Range::new(Position::new(line, 0), Position::new(line, 5)),
            source: Some(crate::lint::LSP_SOURCE.to_string()),
            message: "unknown front-matter key `titel`".to_string(),
            data: Some(serde_json::json!({ "replacement": "title" })),
            ..Default::default()
        };
        let ask = |range: Range, diags: Vec<lsp_types::Diagnostic>| {
            resolve_code_actions(&lsp_types::CodeActionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                range,
                context: lsp_types::CodeActionContext {
                    diagnostics: diags,
                    only: None,
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .unwrap_or_default()
        };
        let cursor =
            |line: u32, ch: u32| Range::new(Position::new(line, ch), Position::new(line, ch));

        // The control: our diagnostic, cursor inside it — still one fix, as before.
        assert_eq!(
            ask(cursor(0, 2), vec![ours(0)]).len(),
            1,
            "the fix still works"
        );
        // Touching the token's far edge counts: that is where a cursor lands after typing it.
        assert_eq!(
            ask(cursor(0, 5), vec![ours(0)]).len(),
            1,
            "end boundary is inclusive"
        );

        // Cursor on a different line: nothing on offer.
        assert!(
            ask(cursor(9, 0), vec![ours(0)]).is_empty(),
            "a fix for line 0 must not be offered on line 9"
        );

        // Another provider's diagnostic, at the cursor, carrying a `replacement` key of its
        // own. Not ours, so not ours to fix.
        let theirs = lsp_types::Diagnostic {
            source: Some("Pylance".to_string()),
            ..ours(0)
        };
        assert!(
            ask(cursor(0, 2), vec![theirs.clone()]).is_empty(),
            "another provider's diagnostic must not become a Taliesin quick fix"
        );
        // A diagnostic with no source at all is equally not ours.
        let anonymous = lsp_types::Diagnostic {
            source: None,
            ..ours(0)
        };
        assert!(
            ask(cursor(0, 2), vec![anonymous]).is_empty(),
            "an unattributed diagnostic must not become a Taliesin quick fix"
        );
        // Mixed: only ours survives.
        assert_eq!(ask(cursor(0, 2), vec![theirs, ours(0)]).len(), 1);
    }

    #[test]
    fn code_action_offers_a_quick_fix_for_a_frontmatter_typo() {
        let uri = Url::parse("file:///tmp/tali-lsp-fix.tmd").unwrap();
        let text = "---\ntittle: Hi\n---\n\nBody.\n".to_string();
        // What a publish sends for this buffer.
        let published = diagnose_file(
            &mut crate::lsp_project::SiteCache::new(),
            &uri.to_file_path().unwrap(),
            &text,
        );
        // The front-matter typo diagnostic carries its "did you mean `title`" fix on `data`.
        let diag = published
            .own
            .iter()
            .find(|d| d.data.is_some())
            .expect("a diagnostic carrying a quick-fix")
            .clone();

        // Ask for code actions over that diagnostic's range, echoing it in the context (as a
        // real client does).
        let params = lsp_types::CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range: diag.range,
            context: lsp_types::CodeActionContext {
                diagnostics: vec![diag.clone()],
                only: None,
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let actions = resolve_code_actions(&params).expect("a code action result");
        assert_eq!(actions.len(), 1, "one quick-fix expected, got {actions:?}");
        match &actions[0] {
            lsp_types::CodeActionOrCommand::CodeAction(a) => {
                assert_eq!(a.title, "Change to `title`");
                assert_eq!(a.kind, Some(lsp_types::CodeActionKind::QUICKFIX));
                assert_eq!(a.is_preferred, Some(true));
                // The action carries back the diagnostic it fixes: that is what lets the
                // editor clear the squiggle when the fix is applied, and what scopes the
                // lightbulb to the offending token instead of the whole line.
                let carried = a
                    .diagnostics
                    .as_ref()
                    .expect("the quick-fix must name the diagnostic it resolves");
                assert_eq!(carried.len(), 1);
                assert_eq!(carried[0].range, diag.range);
                assert_eq!(carried[0].message, diag.message);
                let edits = a
                    .edit
                    .as_ref()
                    .and_then(|e| e.changes.as_ref())
                    .and_then(|c| c.get(&uri))
                    .expect("an edit for this document");
                assert_eq!(edits.len(), 1);
                assert_eq!(edits[0].new_text, "title");
                assert_eq!(edits[0].range, diag.range);
            }
            other => panic!("expected a CodeAction, got {other:?}"),
        }
    }
}
