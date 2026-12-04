//! An include that cannot be read is reported where it was written, never dropped in
//! silence. (The relative-base include case moves the working directory, so it is in
//! `cwd.rs`.)

mod common;
use common::TempProj;

#[test]
fn unresolvable_include_warns_instead_of_silently_dropping() {
    // A project with a `.git` marker so the containment root is the project root.
    let proj = TempProj::new();
    proj.file(".git", "");
    proj.file(
        "post/index.tmd",
        "---\ntitle: T\n---\n\nIntro.\n\n{{< include ../../../etc/passwd >}}\n\n\
         {{< include missing.tmd >}}\n",
    );

    let src = std::fs::read_to_string(proj.0.join("post/index.tmd")).unwrap();
    let base = proj.0.join("post");
    let doc = taliesin_core::render_document_scoped_with_site(&src, &base, None);

    let msgs: Vec<&str> = doc.warnings.iter().map(|w| w.message.as_str()).collect();
    // The escaping path is refused, located, and reported (not silently dropped).
    let escaping = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("etc/passwd"))
        .expect("a warning for the escaping include");
    assert!(
        escaping.line.is_some(),
        "include warning should be click-to-source (carry a line): {escaping:?}"
    );
    // The missing-file include is also reported.
    assert!(
        msgs.iter().any(|m| m.contains("missing.tmd")),
        "a warning for the not-found include, got: {msgs:?}"
    );
}
