//! Test-only helpers shared across the server crate's `#[cfg(test)]` modules.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A fresh empty directory under the system temp dir, removed on drop. A failing assert
/// unwinds through the drop too, so the directory never outlives its test. Derefs to its
/// (canonical) path, so `dir.join(..)` and `&dir` as a `&Path` work.
#[derive(Debug)]
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("tali-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(std::fs::canonicalize(&path).unwrap())
    }

    /// A temp dir holding `files`, each `(relative path, contents)`.
    pub fn with_files(files: &[(&str, &str)]) -> TempDir {
        let dir = TempDir::new();
        for (rel, text) in files {
            dir.file(rel, text);
        }
        dir
    }

    /// Write `rel` (parent dirs included) and hand the dir back for chaining.
    pub fn file(&self, rel: &str, contents: impl AsRef<[u8]>) -> &Self {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
        self
    }
}

impl std::ops::Deref for TempDir {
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

impl AsRef<std::ffi::OsStr> for TempDir {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.0.as_os_str()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Parse a serialized websocket message back into JSON for assertions.
pub fn parse(s: String) -> Value {
    serde_json::from_str(&s).unwrap()
}

/// The interpreter a live-kernel test runs against: `TALIESIN_PYTHON`, or `None` to skip.
/// Under `TALIESIN_REQUIRE_KERNEL` a missing interpreter fails the test instead of
/// skipping it, so a gate that asked for the live-kernel tests cannot pass without them.
pub fn live_python() -> Option<std::path::PathBuf> {
    if let Some(py) = std::env::var_os("TALIESIN_PYTHON") {
        return Some(py.into());
    }
    assert!(
        std::env::var_os("TALIESIN_REQUIRE_KERNEL").is_none(),
        "TALIESIN_REQUIRE_KERNEL is set but TALIESIN_PYTHON is unset: this live-kernel test \
         would skip. Point TALIESIN_PYTHON at a python with ipykernel."
    );
    eprintln!("SKIPPED (no live kernel): set TALIESIN_PYTHON to run this test.");
    None
}

/// The LSP resolvers called directly, as `handle_request` calls them, for the provider tests
/// beside each provider: no session, only the open-buffer map a session would hold.
pub mod lsp {
    use lsp_types::{
        CompletionItem, CompletionParams, CompletionResponse, GotoDefinitionParams,
        GotoDefinitionResponse, Hover, HoverContents, HoverParams, Position,
        TextDocumentIdentifier, TextDocumentPositionParams, Url,
    };
    use std::collections::HashMap;

    /// The open buffers a session holds, keyed by URI.
    pub type Docs = HashMap<Url, String>;

    /// One open buffer, `text` at `uri`.
    pub fn docs_of(uri: &Url, text: &str) -> Docs {
        HashMap::from([(uri.clone(), text.to_string())])
    }

    fn at(uri: &Url, line: u32, character: u32) -> TextDocumentPositionParams {
        TextDocumentPositionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            position: Position::new(line, character),
        }
    }

    pub fn goto_params(uri: &Url, line: u32, character: u32) -> GotoDefinitionParams {
        GotoDefinitionParams {
            text_document_position_params: at(uri, line, character),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        }
    }

    pub fn hover_params(uri: &Url, line: u32, character: u32) -> HoverParams {
        HoverParams {
            text_document_position_params: at(uri, line, character),
            work_done_progress_params: Default::default(),
        }
    }

    pub fn complete_params(uri: &Url, line: u32, character: u32) -> CompletionParams {
        CompletionParams {
            text_document_position: at(uri, line, character),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        }
    }

    /// Go-to-definition at a position: `None` when the token points nowhere, which the
    /// editor surfaces as a no-op.
    pub fn definition_at(
        docs: &Docs,
        uri: &Url,
        line: u32,
        character: u32,
    ) -> Option<GotoDefinitionResponse> {
        crate::lsp::resolve_definition(docs, &goto_params(uri, line, character))
    }

    /// Hover at a position: `None` when there is nothing to show, which is a real outcome:
    /// a hover that appears where none should is how a wrong lookup shows up.
    pub fn hover_raw_at(docs: &Docs, uri: &Url, line: u32, character: u32) -> Option<Hover> {
        crate::lsp::resolve_hover(docs, &hover_params(uri, line, character))
    }

    /// Hover at a position, failing when there is none.
    pub fn hover_at(docs: &Docs, uri: &Url, line: u32, character: u32) -> Hover {
        hover_raw_at(docs, uri, line, character).expect("a hover (got null)")
    }

    /// Completion at a position: `None` when no completion applies, which is distinct from
    /// an empty item list.
    pub fn complete_raw_at(
        docs: &Docs,
        uri: &Url,
        line: u32,
        character: u32,
    ) -> Option<Vec<CompletionItem>> {
        crate::lsp::resolve_completion(docs, &complete_params(uri, line, character)).map(
            |r| match r {
                CompletionResponse::Array(items) => items,
                CompletionResponse::List(l) => l.items,
            },
        )
    }

    /// Completion at a position, failing when no completion applies.
    pub fn complete_at(docs: &Docs, uri: &Url, line: u32, character: u32) -> Vec<CompletionItem> {
        complete_raw_at(docs, uri, line, character).expect("a completion list (got null)")
    }

    /// The Markdown string of a hover's contents.
    pub fn hover_markdown(h: &Hover) -> String {
        match &h.contents {
            HoverContents::Markup(m) => m.value.clone(),
            other => panic!("expected markup hover, got {other:?}"),
        }
    }
}
