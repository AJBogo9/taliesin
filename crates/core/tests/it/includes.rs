//! How a document's includes and other relative paths resolve, and where they are confined.

use crate::support::TempDir;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(unix)]
use taliesin_core::render_document_scoped_with_site;

// One document must resolve the same `{{< include >}}` whichever command renders it.
//
// PP-3 (2026-07-26 path-parity audit): `build <site>` shipped a page with its include
// expanded while `build <that page>` shipped the same page without it, warning `include
// not resolved (path escapes the project root)`. Two commands, one source, two documents.
//
// The cause is *not* that one caller forgot to infer a root. Confining a single invoked
// document to its own directory is PT-2 (`9359a2c`, the 2026-07-17 release audit): the
// inferred walk stops at the nearest ancestor holding `.git` **or** `_site.yml`, so an
// untrusted `.tmd` dropped anywhere inside a checkout could `../`-climb to a sibling
// repo-local file. Reverting that to fix parity would re-open it.
//
// What reconciles them: **the containment root is the project the document belongs to.**
// `_site.yml` is an author declaring a project boundary, so it widens the root to exactly
// that boundary (which is what the site build already uses, hence parity). `.git` is a
// checkout, not a project the author pointed this tool at, so it never widens a single
// invoked document again (which is what PT-2 bought, hence the escape stays closed).
//
// These tests pin all three edges of that rule, on the product entry point rather than on
// the library one the corpus test used (an include assertion that is true of the library
// and false of the command is the vacuous-test shape one level up). That the preview of a
// document outside any project calls this entry point at all is pinned on the preview's own
// path, in `serve_site`'s `a_loose_document_preview_resolves_includes_as_its_build_does`:
// until 2026-09-24 it did not, and every test here passed.

/// A site project with a shared `_includes/` above the page that pulls from it, which is
/// the shape the corpus blog uses and the shape PP-3 was measured on.
fn site_with_shared_include(proj: &TempDir) {
    proj.file("_site.yml", "title: Parity\n");
    proj.file(
        "_includes/frag.tmd",
        "A shared fragment: PARITY_SENTINEL.\n",
    );
    proj.file(
        "posts/p/index.tmd",
        "---\ntitle: P\n---\n\nIntro.\n\n{{< include ../../_includes/frag.tmd >}}\n",
    );
}

#[test]
fn single_doc_render_of_a_site_page_resolves_the_same_includes_as_the_site_build() {
    let proj = TempDir::new();
    site_with_shared_include(&proj);
    let base = proj.0.join("posts/p");
    let src = std::fs::read_to_string(base.join("index.tmd")).unwrap();

    // The site build's page render infers the root and finds `_site.yml`.
    let as_site_page = taliesin_core::render_document_scoped_with_site(&src, &base, None);
    // The single-document commands (`build`/`preview`/`check`/`read` of one file).
    let as_single_doc = taliesin_core::render_single_doc(&src, &base);

    assert!(
        as_site_page.body_html().contains("PARITY_SENTINEL"),
        "fixture is wrong: the site path must resolve the include"
    );
    // The assertion that matters is parity, not the token: a per-path `contains` is what
    // let two assemblers drift apart in the first place.
    assert_eq!(
        as_single_doc.body_html(),
        as_site_page.body_html(),
        "one source, two commands, two documents: single-doc warnings were {:?}",
        as_single_doc
            .warnings
            .iter()
            .map(|w| w.message.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_site_page_still_cannot_climb_above_its_own_project() {
    // The widening stops AT the declared boundary. `_site.yml` names the project; the
    // checkout around it is not part of the bargain.
    let proj = TempDir::new();
    site_with_shared_include(&proj);
    proj.file(".git", "");
    proj.file("outside.tmd", "NEIGHBOUR_SENTINEL\n");
    proj.file(
        "site/_site.yml", // the project root is BELOW the checkout marker
        "title: Inner\n",
    );
    proj.file(
        "site/posts/p/index.tmd",
        "---\ntitle: P\n---\n\n{{< include ../../../outside.tmd >}}\n",
    );

    let base = proj.0.join("site/posts/p");
    let src = std::fs::read_to_string(base.join("index.tmd")).unwrap();
    let doc = taliesin_core::render_single_doc(&src, &base);

    assert!(
        !doc.body_html().contains("NEIGHBOUR_SENTINEL"),
        "a climb above `_site.yml` must not resolve just because a `.git` sits higher"
    );
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.message.contains("outside.tmd") && w.line.is_some()),
        "the refusal must be reported and click-to-source, got {:?}",
        doc.warnings
            .iter()
            .map(|w| w.message.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_loose_document_is_confined_to_its_own_directory_despite_an_ancestor_checkout() {
    // PT-2 itself, on the product entry point. No `_site.yml` anywhere, so the document is
    // its own project and the ancestor `.git` grants it nothing.
    let proj = TempDir::new();
    proj.file(".git", "");
    proj.file("sibling.tmd", "REPO_LOCAL_SENTINEL\n");
    proj.file(
        "loose/index.tmd",
        "---\ntitle: L\n---\n\n{{< include ../sibling.tmd >}}\n",
    );

    let base = proj.0.join("loose");
    let src = std::fs::read_to_string(base.join("index.tmd")).unwrap();
    let doc = taliesin_core::render_single_doc(&src, &base);

    assert!(
        !doc.body_html().contains("REPO_LOCAL_SENTINEL"),
        "an ancestor `.git` must not widen a loose document's containment root (PT-2)"
    );
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.message.contains("sibling.tmd")),
        "the refusal must still be reported, got {:?}",
        doc.warnings
            .iter()
            .map(|w| w.message.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn the_single_doc_root_is_the_declared_project_or_the_document_itself() {
    // The rule stated directly, so a regression names the rule rather than a symptom.
    // One checkout, two branches, only one of which declares a project:
    //   <tmp>/.git                the checkout, which must never become a root
    //   <tmp>/proj/_site.yml      a declared project
    //   <tmp>/proj/posts/p/       a page inside it     -> roots at <tmp>/proj
    //   <tmp>/elsewhere/doc/      no project above it  -> roots at itself
    let proj = TempDir::new();
    proj.file(".git", "");
    proj.file("proj/_site.yml", "title: P\n");
    proj.file("proj/posts/p/index.tmd", "x\n");
    proj.file("elsewhere/doc/index.tmd", "x\n");
    let canon = proj.0.canonicalize().unwrap();

    assert_eq!(
        taliesin_core::single_doc_root(&canon.join("proj/posts/p"))
            .canonicalize()
            .unwrap(),
        canon.join("proj"),
        "a page inside a declared project roots at the project"
    );
    let loose = canon.join("elsewhere/doc");
    assert_eq!(
        taliesin_core::single_doc_root(&loose)
            .canonicalize()
            .unwrap(),
        loose,
        "a document with no declared project roots at itself, never at the checkout"
    );
}

// An include that cannot be read is reported where it was written, never dropped in
// silence. (The relative-base include case moves the working directory, so it is in
// `cwd.rs`.)

#[test]
fn unresolvable_include_warns_instead_of_silently_dropping() {
    // A project with a `.git` marker so the containment root is the project root.
    let proj = TempDir::new();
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

// Containment of *symlinked* paths: what the filesystem may resolve a path to, as
// distinct from what the document text may lexically ask for.
//
// Two rules are pinned here, and they pull in opposite directions:
//
// * A symlink whose target leaves the enclosing repository is refused, and that
//   refusal must not depend on how the document was addressed on the command line
//   (the bare-filename case moves the working directory, so it is in `cwd.rs`).
// * A symlink to a sibling directory *inside* the same repository resolves, which is
//   how a book shares one `references.bib` with the `paper/` next to it. A symlink is
//   a filesystem fact placed by whoever owns the checkout, not something the document
//   text can conjure, so the repo is the right unit of first-party trust.

#[cfg(unix)]
fn html(doc: &taliesin_core::RenderedDoc) -> String {
    doc.blocks
        .iter()
        .map(|b| b.html.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
#[cfg(unix)]
fn a_bibliography_symlinked_to_a_sibling_inside_the_repo_resolves() {
    // <repo>/.git
    // <repo>/paper/references.bib          the real file
    // <repo>/book/_site.yml                the narrower lexical root
    // <repo>/book/references.bib -> ../paper/references.bib
    //
    // The lexical root is `book/` (its `_site.yml` stops the walk), so canonicalizing the
    // symlink lands outside it and the bibliography was refused — reported as "not found"
    // for a file that plainly exists, and every reference then rendered as a bare BibTeX
    // key. Sharing one `.bib` across sibling directories of one repo is first-party
    // authoring, not an escape.
    let repo = TempDir::new();
    fs::write(repo.join(".git"), b"").unwrap();
    fs::create_dir_all(repo.join("paper")).unwrap();
    fs::create_dir_all(repo.join("book")).unwrap();
    fs::write(
        repo.join("paper/references.bib"),
        "@article{Fiedler1973, title={Algebraic connectivity of graphs}, \
         author={Fiedler, Miroslav}, year={1973}}\n",
    )
    .unwrap();
    fs::write(repo.join("book/_site.yml"), b"title: Book\n").unwrap();
    symlink("../paper/references.bib", repo.join("book/references.bib")).unwrap();

    let src = "---\ntitle: T\nbibliography: references.bib\n---\n\nSee [@Fiedler1973].\n";
    let doc = render_document_scoped_with_site(src, &repo.join("book"), None);

    let bib_warnings: Vec<&str> = doc
        .warnings
        .iter()
        .map(|w| w.message.as_str())
        .filter(|m| m.contains("bibliograph"))
        .collect();
    assert!(
        bib_warnings.is_empty(),
        "a symlink to a sibling in the same repo is first-party, not an escape; got: {bib_warnings:?}"
    );
    assert!(
        html(&doc).contains("Algebraic connectivity"),
        "the entry must render, not degrade to a bare citation key; got: {}",
        html(&doc)
    );
}

#[test]
#[cfg(unix)]
fn site_discovery_refuses_a_page_symlinked_out_of_the_repository() {
    // Page discovery walks the project directory itself, so it never went through
    // `safe_join` and applied no containment at all: a `.tmd` symlinked out of the tree
    // was walked, rendered, and published as its own page in `_site/`. The walker is
    // held to the same repository boundary as every other resolved path.
    //
    //   <dir>/outside/secret.tmd            out of tree
    //   <dir>/repo/.git
    //   <dir>/repo/paper/appendix.tmd       in-repo, above the site root
    //   <dir>/repo/book/_site.yml           the site root
    //   <dir>/repo/book/index.tmd
    //   <dir>/repo/book/shared.tmd -> ../paper/appendix.tmd    in-repo: a page
    //   <dir>/repo/book/leak.tmd   -> ../../outside/secret.tmd out-of-repo: refused
    let dir = TempDir::new();
    let book = dir.join("repo/book");
    fs::create_dir_all(&book).unwrap();
    fs::create_dir_all(dir.join("repo/paper")).unwrap();
    fs::create_dir_all(dir.join("outside")).unwrap();
    fs::write(dir.join("repo/.git"), b"").unwrap();
    fs::write(
        dir.join("outside/secret.tmd"),
        "# Secret\n\nSECRET-LEAKED-CONTENT\n",
    )
    .unwrap();
    fs::write(dir.join("repo/paper/appendix.tmd"), "# Appendix\n").unwrap();
    fs::write(book.join("_site.yml"), b"title: Book\n").unwrap();
    fs::write(book.join("index.tmd"), "# Home\n").unwrap();
    symlink("../paper/appendix.tmd", book.join("shared.tmd")).unwrap();
    symlink("../../outside/secret.tmd", book.join("leak.tmd")).unwrap();

    let site = taliesin_core::site::Site::discover(&book);
    let rels: Vec<&str> = site.pages.iter().map(|p| p.rel.as_str()).collect();

    assert!(
        !rels.contains(&"leak.tmd"),
        "a page symlinked out of the repository must not be published; got: {rels:?}"
    );
    assert!(
        rels.contains(&"shared.tmd"),
        "a page symlinked to a sibling inside the repository is first-party; got: {rels:?}"
    );
    assert!(rels.contains(&"index.tmd"), "sanity: got {rels:?}");
}

/// A symlinked folder with an ordinary name that leads into a `.`-prefixed path publishes
/// no page from it: page discovery asks the one publication rule
/// (`includes::publishable`), which judges what a link REACHES, not only its name. It
/// tested the link's own name, so `vendor -> ../.private` published every page under it
/// (audit 2026-09-24, WP1 residual).
#[test]
#[cfg(unix)]
fn site_discovery_refuses_a_folder_symlinked_into_a_private_path() {
    let dir = TempDir::new();
    let book = dir.join("book");
    fs::create_dir_all(&book).unwrap();
    fs::create_dir_all(dir.join(".private")).unwrap();
    fs::write(dir.join(".git"), b"").unwrap();
    fs::write(dir.join(".private/secret.tmd"), "# Secret\n").unwrap();
    fs::write(book.join("_site.yml"), b"title: Book\n").unwrap();
    fs::write(book.join("index.tmd"), "# Home\n").unwrap();
    symlink("../.private", book.join("vendor")).unwrap();

    let site = taliesin_core::site::Site::discover(&book);
    let rels: Vec<&str> = site.pages.iter().map(|p| p.rel.as_str()).collect();
    assert_eq!(
        rels,
        ["index.tmd"],
        "no page is published from a private path"
    );
}

#[test]
#[cfg(unix)]
fn site_discovery_terminates_on_a_symlink_loop() {
    // An in-repo symlink pointing back at an ancestor is allowed by the boundary above,
    // so the walker needs its own cycle guard: `is_dir()` follows the link, and every
    // trip through it yields a longer path that still reads. It only stopped when the
    // path outgrew `PATH_MAX`, by which point one real page had been re-discovered a few
    // hundred times over, each copy a separate output page. Canonical directories already
    // walked are now skipped, so the loop is entered exactly once.
    let dir = TempDir::new();
    let book = dir.join("book");
    fs::create_dir_all(book.join("sub")).unwrap();
    fs::write(dir.join(".git"), b"").unwrap();
    fs::write(book.join("_site.yml"), b"title: Book\n").unwrap();
    fs::write(book.join("index.tmd"), "# Home\n").unwrap();
    symlink("..", book.join("sub/up")).unwrap();

    let site = taliesin_core::site::Site::discover(&book);
    let rels: Vec<&str> = site.pages.iter().map(|p| p.rel.as_str()).collect();
    assert!(
        rels.contains(&"index.tmd"),
        "discovery must terminate and still find the real page; got {} pages",
        rels.len()
    );
    assert_eq!(
        rels.len(),
        1,
        "the loop must be walked once, not re-entered per level; got: {rels:?}"
    );
}

#[test]
#[cfg(unix)]
fn a_bibliography_symlinked_outside_the_repo_is_refused_and_says_why() {
    // The widening above stops at the repository. A `.bib` symlinked to somewhere the
    // repo does not reach is still refused — and the diagnostic must name containment
    // rather than claim the file is missing, since "not found" for a file that exists is
    // what hid this failure mode.
    let dir = TempDir::new();
    let repo = dir.join("repo");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join(".git"), b"").unwrap();
    let outside = dir.join("elsewhere.bib");
    fs::write(&outside, "@article{X, title={Out Of Tree}, year={2020}}\n").unwrap();
    symlink(&outside, repo.join("references.bib")).unwrap();

    let src = "---\ntitle: T\nbibliography: references.bib\n---\n\nSee [@X].\n";
    let doc = render_document_scoped_with_site(src, &repo, None);

    assert!(
        !html(&doc).contains("Out Of Tree"),
        "a `.bib` outside the repository must not be read"
    );
    let w = doc
        .warnings
        .iter()
        .find(|w| w.message.contains("bibliograph"))
        .unwrap_or_else(|| panic!("expected a bibliography warning; got {:?}", doc.warnings));
    assert!(
        w.message.contains("outside the project"),
        "the refusal must name containment, not absence; got: {}",
        w.message
    );
}
