//! Corpus-wide invariants and the corpus roster.

use crate::support::{
    RenderPage, attr_value, corpus_dir, count_tags, find_tag, has_element, has_tag, markup_only,
    tag_matches,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use taliesin_core::render::tags;

// Corpus-wide invariants: every real document must render and satisfy the
// load-bearing guarantees (a block id + valid sourcepos on every block, ids
// unique, blocks in document order). The corpus is the spec, so this runs the
// whole pipeline over each real `.tmd` rather than synthetic snippets.

fn collect_tmd(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            collect_tmd(&p, out);
        } else if taliesin_core::ext::is_source_path(&p) {
            out.push(p);
        }
    }
}

/// Parse "L:C-L:C" into (start_line, end_line).
fn line_range(sourcepos: &str) -> (usize, usize) {
    let (start, end) = sourcepos.split_once('-').expect("sourcepos has a dash");
    let sl = start
        .split(':')
        .next()
        .unwrap()
        .parse()
        .expect("start line");
    let el = end.split(':').next().unwrap().parse().expect("end line");
    (sl, el)
}

#[test]
fn every_corpus_doc_has_clean_front_matter() {
    // taliesin's front-matter validator must not warn on any real document: a warning
    // here means the allowlist is missing a key the corpus legitimately uses.
    // corpus/diagnostics/ is exempt (it deliberately holds typo'd keys).
    let mut files = Vec::new();
    collect_tmd(&corpus_dir(), &mut files);
    let mut offenders = Vec::new();
    for f in &files {
        if f.components().any(|c| c.as_os_str() == "diagnostics") {
            continue;
        }
        let src = fs::read_to_string(f).unwrap();
        for w in taliesin_core::frontmatter::validate_front_matter(&src) {
            let label = f.strip_prefix(corpus_dir()).unwrap_or(f).display();
            offenders.push(format!("{label}: {}", w.message));
        }
    }
    assert!(
        offenders.is_empty(),
        "front-matter validator warned on corpus docs:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn every_corpus_doc_emits_no_unknown_key_warnings() {
    // taliesin has its own closed vocabulary: every real corpus doc must use only
    // recognized cell options, callout kinds, and config keys, so the validators stay
    // silent. corpus/diagnostics/ is exempt (its exact warnings are pinned in
    // crates/core/tests/it/diagnostics.rs).
    let mut files = Vec::new();
    collect_tmd(&corpus_dir(), &mut files);
    let mut offenders = Vec::new();
    for f in &files {
        if f.components().any(|c| c.as_os_str() == "diagnostics") {
            continue;
        }
        let src = fs::read_to_string(f).unwrap();
        let base = f.parent().unwrap();
        let doc = taliesin_core::render_document_scoped_with_site(&src, base, None);
        for w in doc
            .warnings
            .iter()
            .filter(|w| w.message.starts_with("unknown "))
        {
            let label = f.strip_prefix(corpus_dir()).unwrap_or(f).display();
            offenders.push(format!("{label}: {}", w.message));
        }
    }
    assert!(
        offenders.is_empty(),
        "validator warned on corpus docs (clean the doc or extend the vocabulary):\n{}",
        offenders.join("\n")
    );
}

/// Attributes that make the browser FETCH something, per element. Everything absent from
/// this table may legitimately carry an absolute URL and must not be scanned:
/// `<a href>` is an author's outbound link, `<link rel=canonical href>` is metadata rather
/// than a request, `<meta content>` holds `og:url`, JSON-LD's *body* is full of URLs, and
/// an inline `<svg xmlns="http://www.w3.org/2000/svg">` is an XML namespace that is not a
/// network address at all. Scanning "every http in the page" flags all five and is why
/// this has to be per-element rather than a substring sweep.
const FETCHING: &[(&str, &[&str])] = &[
    ("script", &["src"]),
    ("img", &["src", "srcset"]),
    ("image", &["href", "xlink:href"]), // SVG <image>
    ("iframe", &["src"]),
    ("frame", &["src"]),
    ("embed", &["src"]),
    ("object", &["data"]),
    ("video", &["src", "poster"]),
    ("audio", &["src"]),
    ("source", &["src", "srcset"]),
    ("track", &["src"]),
    ("input", &["src"]),
];

/// The `rel` values on a `<link>` that cause a fetch. `canonical`, `alternate` and
/// `author` deliberately do not: they name a resource without requesting it.
const FETCHING_LINK_RELS: &[&str] = &[
    "stylesheet",
    "preload",
    "modulepreload",
    "prefetch",
    "preconnect",
    "dns-prefetch",
    "icon",
    "shortcut icon",
    "apple-touch-icon",
    "mask-icon",
    "manifest",
];

/// Is `url` a reference the browser would resolve OFF this origin?
fn is_offsite(url: &str) -> bool {
    let u = url.trim();
    // Protocol-relative is the sneaky one: it looks like a path and is a network fetch.
    u.starts_with("//")
        || u.starts_with("http://")
        || u.starts_with("https://")
        // A scheme-ful reference to anything that is not the page itself. `data:` and
        // `blob:` are inline payloads (offline by construction) and are allowed.
        || matches!(u.split_once(':'), Some((s, _))
            if s.len() > 1
                && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                && !matches!(s, "data" | "blob"))
}

/// Read the value of `attr` out of an already-isolated tag's text.
fn tag_attr(tag: &str, attr: &str) -> Option<String> {
    let mut from = 0;
    while let Some(rel) = tag[from..].find(attr) {
        let at = from + rel;
        // A real attribute boundary: preceded by whitespace, followed by `=`.
        let before_ok = at > 0 && tag.as_bytes()[at - 1].is_ascii_whitespace();
        let rest = tag[at + attr.len()..].trim_start();
        if before_ok && let Some(v) = rest.strip_prefix('=') {
            let v = v.trim_start();
            let quote = v.chars().next()?;
            if quote == '"' || quote == '\'' {
                let body = &v[1..];
                return body.find(quote).map(|e| body[..e].to_string());
            }
        }
        from = at + attr.len();
    }
    None
}

/// Every off-origin subresource reference in a built page, as `(element, url)`.
fn offsite_refs(page: &str) -> Vec<(String, String)> {
    subresource_refs(page)
        .into_iter()
        .filter(|(_, u)| is_offsite(u))
        .collect()
}

/// Every subresource reference in a built page, off-origin or not, as `(element, url)`.
///
/// [`offsite_refs`] is this filtered by [`is_offsite`], and the split is what lets the
/// anti-vacuity floor below count what the scanner actually *looked at*. It used to count
/// pages containing `<script` or `<img`, which every built page satisfies through its
/// inlined bundle whether or not a single URL was ever handed to the scanner.
fn subresource_refs(page: &str) -> Vec<(String, String)> {
    let mut hits = Vec::new();
    let mut i = 0;
    while let Some(rel) = page[i..].find('<') {
        let open = i + rel;
        let Some(close_rel) = page[open..].find('>') else {
            break;
        };
        let tag = &page[open..open + close_rel + 1];
        i = open + close_rel + 1;
        let name: String = tag[1..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        let attrs: Vec<&str> = if name == "link" {
            let rel_val = tag_attr(tag, "rel")
                .unwrap_or_default()
                .to_ascii_lowercase();
            if FETCHING_LINK_RELS.contains(&rel_val.trim()) {
                vec!["href", "imagesrcset"]
            } else {
                vec![]
            }
        } else {
            match FETCHING.iter().find(|(n, _)| *n == name) {
                Some((_, a)) => a.to_vec(),
                None => vec![],
            }
        };
        for a in attrs {
            if let Some(v) = tag_attr(tag, a) {
                // `srcset` is a comma-separated candidate list, each `url [descriptor]`.
                for cand in v.split(',') {
                    let url = cand.split_whitespace().next().unwrap_or("");
                    if !url.is_empty() {
                        hits.push((name.clone(), url.to_string()));
                    }
                }
            }
        }
    }
    // CSS fetches too, and an inlined stylesheet is where a font or a background would
    // hide. `@import` and `url(…)` are the two shapes that reach the network.
    for (marker, skip) in [("url(", 4), ("@import", 7)] {
        let mut from = 0;
        while let Some(rel) = page[from..].find(marker) {
            let at = from + rel + skip;
            from = at;
            let rest = page[at..].trim_start();
            // `@import url("x")` and `@import "x"` are both legal. The first is already
            // counted by the `url(` pass above, so skip it here rather than double-count
            // it; only the bare-string form is this pass's to find.
            if marker == "@import" && rest.starts_with("url(") {
                continue;
            }
            let url: String = rest
                .trim_start_matches(['"', '\''])
                .chars()
                .take_while(|c| !matches!(c, '"' | '\'' | ')' | ';' | ' '))
                .collect();
            if !url.is_empty() {
                hits.push(("css".to_string(), url));
            }
        }
    }
    hits
}

#[test]
fn no_built_page_fetches_anything_off_origin() {
    // Item 86. The offline guarantee — "the binary is self-contained; a built page needs
    // no network" used to be asserted only on surfaces that could not witness it for a
    // normal page. Nothing pinned it on the page shape a reader actually gets, which is
    // every page this tool builds.
    //
    // WHAT THIS DOES NOT COVER, stated because an overclaimed gate is worse than none.
    // It reads STATIC subresource references only: markup attributes and CSS `url(` /
    // `@import`. A URL that inlined JavaScript fetches at RUNTIME is invisible to it.
    // Pointing one emitted `<link rel=icon>` at a CDN fails it.
    let mut files = Vec::new();
    collect_tmd(&corpus_dir(), &mut files);
    files.sort();
    assert!(files.len() >= 5, "expected the corpus docs");

    let mut checked = 0usize;
    let mut with_subresources = 0usize;
    for f in &files {
        let label = f
            .strip_prefix(corpus_dir())
            .unwrap_or(f)
            .display()
            .to_string();
        let src = fs::read_to_string(f).unwrap();
        let doc = taliesin_core::render_document_scoped_with_site(&src, f.parent().unwrap(), None);
        let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
        // BOTH shipping modes. `Build` is what gets published; `Preview` ships every
        // enhancer unconditionally (it cannot content-gate against a live edit), so it is
        // the larger surface and the one where a new bundled asset would first appear.
        let body = doc.body_html();
        let built =
            taliesin_core::render_doc_to_page(&doc, stem, None, taliesin_core::AssetMode::Inline);
        let previewed = taliesin_core::assemble_html_page(&taliesin_core::PageParts {
            mode: taliesin_core::OutputMode::Preview,
            ship_katex: true,
            body: &body,
            ..taliesin_core::PageParts::defaults()
        });
        for (mode, page) in [("Build", built), ("Preview", previewed)] {
            let hits = offsite_refs(&page);
            assert!(
                hits.is_empty(),
                "{label} ({mode}): a built page must fetch nothing off-origin, found {hits:?}"
            );
            // The scanner has to be looking at something. A page that hands it zero URLs
            // would pass with the assertion disabled, so count the pages that actually
            // carried a subresource reference and require below that the corpus produced
            // some. Counted off the scanner's own walk, not off `contains("<script")`:
            // every built page inlines a `<script>`, so that proxy was true by
            // construction and floored nothing.
            if !subresource_refs(&page).is_empty() {
                with_subresources += 1;
            }
        }
        checked += 1;
    }
    assert!(checked >= 5, "walked {checked} docs");
    assert!(
        with_subresources >= 5,
        "only {with_subresources} of {checked} built pages carried any subresource at all — \
         the scanner would be passing vacuously"
    );

    // The positive control, and the reason this test can be trusted: the scanner must
    // actually FIRE on the shapes it claims to catch, and must stay silent on the four
    // absolute-URL shapes a correct page legitimately contains.
    let caught = offsite_refs(
        "<script src=\"https://cdn.jsdelivr.net/x.js\"></script>\
         <link rel=\"stylesheet\" href=\"//fonts.example/f.css\">\
         <img srcset=\"local.png 1x, https://cdn.example/2x.png 2x\">\
         <style>@import url(\"https://evil.example/a.css\");</style>\
         <style>@import \"https://evil.example/b.css\";</style>\
         <style>body{background:url('https://cdn.example/bg.png')}</style>",
    );
    assert_eq!(
        caught.len(),
        6,
        "the scanner must catch every off-origin shape, and each exactly once: {caught:?}"
    );
    let allowed = offsite_refs(
        "<a href=\"https://example.com/post\">an outbound link</a>\
         <link rel=\"canonical\" href=\"https://taliesin.sh/p.html\">\
         <meta property=\"og:url\" content=\"https://taliesin.sh/p.html\">\
         <script type=\"application/ld+json\">{\"url\":\"https://taliesin.sh\"}</script>\
         <svg xmlns=\"http://www.w3.org/2000/svg\"><image href=\"inline.png\"/></svg>\
         <img src=\"data:image/png;base64,iVBOR\">",
    );
    assert!(
        allowed.is_empty(),
        "an outbound link, a canonical URL, og:url, JSON-LD and an SVG namespace are not \
         fetches: {allowed:?}"
    );
}

#[test]
fn every_corpus_doc_renders_with_invariants() {
    let mut files = Vec::new();
    collect_tmd(&corpus_dir(), &mut files);
    files.sort();
    assert!(
        files.len() >= 5,
        "expected the corpus docs, found {}",
        files.len()
    );

    for f in &files {
        let label = f
            .strip_prefix(corpus_dir())
            .unwrap_or(f)
            .display()
            .to_string();
        let src = fs::read_to_string(f).unwrap();
        let base = f.parent().unwrap();
        let doc = taliesin_core::render_document_scoped_with_site(&src, base, None);

        assert!(!doc.blocks.is_empty(), "{label}: produced no blocks");

        let mut ids = HashSet::new();
        // Document order holds per SOURCE FILE, for the whole document: every include is a
        // whole file, so a file's blocks splice in as one unbroken ascending run and can
        // never legitimately go backwards. Included files reset to their own line
        // numbering, which is why the tracking is keyed on the file rather than global.
        //
        // This was weakened until 2026-08-17 to re-arm on every alternation of
        // `source_file`, an accommodation for block-level transclusion (item 160): a
        // document pulling `#sec-b` before `#sec-a`. That feature and the one document
        // that used it (`corpus/transclude.tmd`) both went in wave 7, so the weakening
        // guarded nothing and blinded the check to exactly the defect it is here for: a
        // gathered block claiming a span it did not come from shows up as a line going
        // backwards within its file.
        let mut prev_start: std::collections::HashMap<Option<String>, usize> = HashMap::new();
        for b in &doc.blocks {
            assert!(!b.html.is_empty(), "{label}: empty html for block {}", b.id);
            assert!(ids.insert(&b.id), "{label}: duplicate block id {}", b.id);

            // `data-source-file` is relative to the primary document's directory, on
            // every machine. An absolute label ships the author's home directory into
            // published HTML and makes the build machine-dependent.
            if let Some(sf) = b.source_file.as_deref() {
                assert!(
                    !Path::new(sf).is_absolute(),
                    "{label}: absolute source_file {sf:?}"
                );
            }

            // Generated blocks (e.g. the References section) carry no sourcepos.
            if b.sourcepos.is_empty() {
                continue;
            }
            let (sl, el) = line_range(&b.sourcepos);
            assert!(
                sl >= 1,
                "{label}: zero/invalid start line in {}",
                b.sourcepos
            );
            assert!(sl <= el, "{label}: start line after end in {}", b.sourcepos);
            let prev = prev_start.entry(b.source_file.clone()).or_insert(0);
            assert!(
                sl >= *prev,
                "{label}: blocks out of order within {:?} ({sl} after {prev})",
                b.source_file
            );
            *prev = sl;
        }
    }
}

#[test]
fn includes_are_resolved_with_origin_files() {
    // pca-geometry pulls in _includes/three-scene.tmd via {{< include >}}.
    //
    // A page under a real `_site.yml`, and deliberately so. A loose copy of this post used
    // to live at `corpus/posts/pca-geometry/` (deleted 2026-08-09 as a duplicate) and its
    // nearest project marker was the repository's own `.git`, so the same assertion aimed
    // there passed only inside a checkout and failed in any export, vendored copy or
    // `docker COPY` without VCS metadata. That is not a hypothetical: it is what kept the
    // unmutated cargo-mutants baseline red (its scratch copy carries no `.git`), which
    // blocked the mutation re-run outright. What bounds this page is the project the author
    // declared rather than a fact about the checkout.
    let dir = corpus_dir().join("tech-blog/posts/pca-geometry");
    let src = fs::read_to_string(dir.join("index.tmd")).unwrap();
    // The entry point the commands use, not the library-only one. Rendering via
    // `render_document_scoped_with_site` here asserted something true of the library and
    // false of the product: `build <this page>` dropped the include and warned while this
    // test stayed green (PP-3).
    let doc = taliesin_core::render_single_doc(&src, &dir);

    let body = doc.body_html();
    assert!(
        !body.contains("{{< include"),
        "include shortcode leaked into output"
    );

    // some blocks must now originate from the included file, with their own lines
    let from_include: Vec<_> = doc
        .blocks
        .iter()
        .filter(|b| {
            b.source_file
                .as_deref()
                .is_some_and(|f| f.contains("three-scene"))
        })
        .collect();
    assert!(
        !from_include.is_empty(),
        "expected blocks sourced from the included three-scene.tmd"
    );

    // Every include label is relative to the primary document's directory. An absolute
    // label would ship the author's home directory into published HTML, make two machines
    // produce different bytes, and break the click-to-source round trip (the companion
    // resolves the label against the doc's dir, and generates the reverse-sync key the
    // same way). `three-scene.tmd` is reached through `../../`, the case that regressed.
    let labels: Vec<&str> = from_include
        .iter()
        .filter_map(|b| b.source_file.as_deref())
        .collect();
    assert!(
        labels
            .iter()
            .all(|f| *f == "../../_includes/three-scene.tmd"),
        "include label must be primary-doc-relative, got {labels:?}"
    );

    // the single-page report pulls in subsections; every subsection contributes blocks
    let report = corpus_dir().join("single-page-report");
    let rsrc = fs::read_to_string(report.join("index.tmd")).unwrap();
    let rdoc = taliesin_core::render_document_scoped_with_site(&rsrc, &report, None);
    assert!(!rdoc.body_html().contains("{{< include"));
    let included_files: HashSet<_> = rdoc
        .blocks
        .iter()
        .filter_map(|b| b.source_file.clone())
        .collect();
    assert!(
        included_files.len() >= 5,
        "expected blocks from several subsection files, got {included_files:?}"
    );
}

/// EVERY corpus document must resolve its includes when built **on its own**, which is
/// what `taliesin build <file.tmd>` does and what a reader copying one example does.
///
/// The test above renders one named page, which is how a loose copy of that same post
/// (`corpus/posts/pca-geometry/`, deleted 2026-08-09) went uncovered and rotted: a
/// standalone build shipped the literal `{{< include ../../_includes/three-scene.tmd >}}`
/// as text plus three "couldn't load" boxes where the 3D figures belong, because a single
/// invoked document is confined to its own directory (PT-2, see `includes.rs`)
/// so `../../` escapes. A named-page test cannot see the document nobody named. Sweeping
/// every doc through the single-doc entry point is what makes that unmissable.
/// The gate on the preview's dependency set ([`taliesin_core::reads`]). The preview rebuilds
/// an open page when a file its render read changes, and it learns what was read only from
/// the read sites that note it: one that stopped noting would silently stop that page
/// updating. So on every corpus document, what a render records must hold every file
/// another reader says the page uses: each `{{< include >}}` that put a block on the page,
/// each `.bib` it resolves, each local image it shows.
#[test]
fn every_corpus_doc_records_the_files_its_render_reads() {
    let mut files = Vec::new();
    collect_tmd(&corpus_dir(), &mut files);
    let (mut includes, mut bibs, mut images) = (0, 0, 0);
    for f in &files {
        // Partials are pulled into a page, never rendered on their own.
        if f.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|s| s.starts_with('_') && s != "_")
        }) {
            continue;
        }
        let label = f
            .strip_prefix(corpus_dir())
            .unwrap_or(f)
            .display()
            .to_string();
        let src = fs::read_to_string(f).unwrap();
        let dir = f.parent().unwrap();
        let (doc, recorded) = taliesin_core::reads::record(|| {
            let doc = taliesin_core::render_single_doc(&src, dir);
            taliesin_core::diagnostics::validate_local_assets(&doc.blocks, dir);
            doc
        });
        let abs = |p: &Path| taliesin_core::includes::absolutize(p);
        let mut want: Vec<(&str, PathBuf)> = Vec::new();
        for b in &doc.blocks {
            if let Some(sf) = &b.source_file {
                want.push(("include", abs(&dir.join(sf))));
            }
            for tag in taliesin_core::render::tags(&b.html) {
                if !tag.name.eq_ignore_ascii_case("img") {
                    continue;
                }
                let Some(src) = taliesin_core::render::attrs(&tag)
                    .find(|a| a.name.eq_ignore_ascii_case("src"))
                    .map(|a| a.value.to_string())
                else {
                    continue;
                };
                if src.is_empty() || src.starts_with('/') || src.contains(':') {
                    continue; // remote, root-absolute or a data: URI: no file of the page's
                }
                let path = taliesin_core::render::asset_fs_path(&src);
                want.push(("image", abs(&dir.join(path))));
            }
        }
        for bib in taliesin_core::render::bibliography_files(&src, dir) {
            want.push(("bibliography", abs(&bib)));
        }
        for (kind, path) in &want {
            match *kind {
                "include" => includes += 1,
                "image" => images += 1,
                _ => bibs += 1,
            }
            assert!(
                recorded.contains_key(path),
                "{label}: its render reads the {kind} {} but did not record it, so the \
                 preview would not rebuild the page when it changes",
                path.display()
            );
        }
    }
    // Anti-vacuity: the gate is only worth anything if the corpus exercises each kind.
    assert!(
        includes >= 2 && bibs >= 2 && images >= 2,
        "the corpus should exercise every kind: {includes} includes, {bibs} \
         bibliographies, {images} images"
    );
}

#[test]
fn every_corpus_doc_resolves_its_includes_when_built_alone() {
    /// Drop `<code>`/`<pre>` subtrees, so a document that *shows* the include syntax
    /// as an example is not mistaken for one that failed to expand it.
    fn strip_code(html: &str) -> String {
        let mut out = String::with_capacity(html.len());
        let mut rest = html;
        while let Some(open) = rest.find("<code").or_else(|| rest.find("<pre")) {
            out.push_str(&rest[..open]);
            let close_tag = if rest[open..].starts_with("<code") {
                "</code>"
            } else {
                "</pre>"
            };
            match rest[open..].find(close_tag) {
                Some(rel) => rest = &rest[open + rel + close_tag.len()..],
                None => return out,
            }
        }
        out.push_str(rest);
        out
    }

    let mut files = Vec::new();
    collect_tmd(&corpus_dir(), &mut files);
    let mut leaked = Vec::new();
    let mut checked = 0;
    for f in &files {
        let Ok(src) = fs::read_to_string(f) else {
            continue;
        };
        if !src.contains("{{< include") {
            continue;
        }
        // Partials (`_includes/…`) are pulled INTO a page, never built on their own —
        // the site walker skips any `_`-prefixed segment and so does this.
        if f.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|s| s.starts_with('_') && s != "_")
        }) {
            continue;
        }
        let dir = f.parent().unwrap();
        // The product entry point for one invoked file, not the library-only one: an
        // include assertion true of the library and false of the command is exactly the
        // vacuous shape this file has been bitten by before.
        let doc = taliesin_core::render_single_doc(&src, dir);
        checked += 1;
        // The leaked directive is ESCAPED in the body (`{{&lt; include …`), so a needle
        // for the raw `{{< include` matches nothing and passes on a broken page — this
        // assertion was written that way first and stayed green with the bug in place.
        // Code has to come out first: a document that *documents* the syntax in code
        // spans has literal content there, not an unresolved directive.
        let body = strip_code(&doc.body_html());
        let leaked_text = body.contains("{{&lt; include") || body.contains("{{< include");
        let warned = doc
            .warnings
            .iter()
            .any(|w| w.message.contains("include not resolved"));
        if leaked_text || warned {
            leaked.push(
                f.strip_prefix(corpus_dir())
                    .unwrap_or(f)
                    .display()
                    .to_string(),
            );
        }
    }
    // Guard against the sweep silently matching nothing (a renamed shortcode, a moved
    // corpus): this assertion is only worth anything if it actually rendered documents.
    //
    // The floor was 3 until 2026-09-11, when the tech-blog lost BOTH of its include users
    // in one sync with the live blog: `publications.tmd` became a listing over
    // `publications/`, and `cv.tmd` was deleted outright. What is left is
    // `single-page-report/index.tmd` and `tech-blog/posts/pca-geometry/index.tmd`.
    //
    // Lowering a floor to accommodate a deletion is the move this file's own history warns
    // about, so: the number is 2 because 2 is what the corpus HAS, not to make a red test
    // green, and the guard still does its one job. It exists to catch the sweep matching
    // NOTHING — a renamed shortcode drops this to 0 and still fails loudly — and the two
    // survivors sit in different projects, so it takes two unrelated edits to hollow out.
    // If it ever reaches 1, do not lower it again: that is the signal to ask whether the
    // product path `render_single_doc` still has a witness at all.
    assert!(
        checked >= 2,
        "expected several corpus docs to use `{{{{< include >}}}}`, walked {checked}"
    );
    assert!(
        leaked.is_empty(),
        "these corpus docs ship an unresolved `{{{{< include >}}}}` when built on their \
         own (a reader copying one gets literal shortcode text): {leaked:?}"
    );
}

#[test]
fn a11y_chrome_emits_landmarks_and_a_skip_link() {
    // A page with a TOC emits the skip-link + focusable <main> SERVER-SIDE (works
    // with JS off) and a distinguishable TOC landmark. ---
    //
    // Every needle below is checked against the page's MARKUP, with the inlined script and
    // style bodies blanked (`markup_only`). Without that, `06-skip-link.js` quotes
    // `<main id="tali-main" tabindex="-1">` in its opening comment and `base.css` carries
    // the `.tali-skip` rule, so this test stayed green with the server-side `tabindex`
    // dropped. Mutation-checked in both directions on 2026-08-17.
    let page = markup_only(&taliesin_core::render_doc_to_page(
        &taliesin_core::render_document(
            "---\ntitle: \"T\"\ntoc: true\n---\n\n# One\n\nbody\n\n## Two\n\nmore\n",
        ),
        "fallback",
        None,
        taliesin_core::AssetMode::Inline,
    ));
    // Skip-to-content link is the first thing in the body, before JS runs.
    assert!(
        has_tag(&page, "*", &[("class", "tali-skip")])
            && has_tag(&page, "*", &[("href", "#tali-main")]),
        "server-side skip-to-content link missing"
    );
    // The content container is a focusable <main id="tali-main">.
    assert!(
        has_tag(&page, "main", &[("id", "tali-main"), ("tabindex", "-1")]),
        "server-side focusable <main id=tali-main> missing"
    );
    // The TOC is a distinguishable landmark (named + role) for screen-reader landmark nav.
    assert!(
        has_tag(&page, "*", &[("role", "doc-toc")])
            && has_tag(&page, "*", &[("aria-label", "Table of contents")]),
        "TOC landmark must carry role + an aria-label"
    );
    // AP7-5: and it is REACHABLE from the keyboard without walking the whole chapter. The
    // TOC is a sticky sidebar visible the whole time, but it is emitted after the reading
    // column, so on a real chapter it was tab stop 58 of 72 — behind every heading anchor
    // and every code copy button. The landmark rotor already covered screen-reader users;
    // this is for keyboard-only users not running AT, for whom the skip link is the only
    // mechanism. `tabindex="-1"` so the link lands focus IN the nav (as `<main>` does)
    // rather than merely near it, without adding a tab stop.
    assert!(
        has_tag(&page, "*", &[("href", "#TOC")]) && page.contains("Skip to table of contents"),
        "a page with a TOC must offer a skip link to it"
    );
    assert!(
        has_tag(&page, "nav", &[("id", "TOC"), ("tabindex", "-1")]),
        "the TOC landmark must be programmatically focusable for that link to land in it"
    );

    // ...and a page WITHOUT a TOC offers only the one link: a skip link to a target that
    // does not exist is worse than no skip link, since it spends a tab stop going nowhere.
    let no_toc = markup_only(&taliesin_core::render_doc_to_page(
        &taliesin_core::render_document("---\ntitle: \"T\"\n---\n\nbody only\n"),
        "fallback",
        None,
        taliesin_core::AssetMode::Inline,
    ));
    assert!(
        has_tag(&no_toc, "*", &[("href", "#tali-main")]),
        "the skip-to-content link is unconditional"
    );
    assert!(
        !no_toc.contains("href=\"#TOC\""),
        "no TOC on the page means no skip link to one"
    );
}

#[test]
fn website_renders_with_toc_anchored_headings_and_numbered_figures() {
    // single-page-report is a single-page website, assembled from `subsections/`
    // includes; the assertions below exercise TOC,
    // heading anchors, and document-order figure numbering on that one page.
    let dir = corpus_dir().join("single-page-report");
    let src = fs::read_to_string(dir.join("index.tmd")).unwrap();
    let doc = taliesin_core::render_document_scoped_with_site(&src, &dir, None);
    let page =
        taliesin_core::render_doc_to_page(&doc, "report", None, taliesin_core::AssetMode::Inline);

    // toc: true -> a TOC nav + the sidebar layout, with anchor-linked entries.
    assert!(
        has_tag(&page, "*", &[("id", "TOC")]),
        "the report should render a table of contents"
    );
    assert!(
        has_tag(&page, "*", &[("class", "has-toc")]),
        "missing toc layout"
    );
    assert!(
        has_element(&page, "a", &[("href", "#introduction")], "Introduction</a>"),
        "TOC entry missing"
    );
    // Headings carry matching anchor ids. This titled page has a `<h1 class="title">`
    // title block, so heading demotion (#11) renders its body `# Introduction` as <h2>
    // (one <h1> per page); the anchor id is text-derived and unchanged.
    assert!(
        has_tag(&page, "h2", &[("id", "introduction")]),
        "heading anchor missing"
    );

    // The three labelled image figures render as numbered <figure>s, attrs not
    // leaked. They are Figures 4–6: three earlier `#| fig-cap:` code cells take
    // numbers 1-3 (counted in document order, even though those
    // R cells aren't executed here, so their output isn't shown).
    assert!(
        !page.contains("{#fig-"),
        "figure attribute block leaked into output"
    );
    assert!(
        has_tag(&page, "*", &[("id", "fig-model-hierarchical")]),
        "figure id missing"
    );
    for n in 4..=6 {
        assert!(
            page.contains(&format!("Figure&nbsp;{n}</span>:")),
            "missing 'Figure {n}:' caption"
        );
    }
    // The labelled image figure resolves to its number via the registry.
    assert!(has_tag(&page, "*", &[("id", "fig-model-hierarchical")]));
}

#[test]
fn reverse_sync_sourcepos_is_total() {
    // Reverse cursor-sync (`highlightAtLine` in web-client/client.js) scans every
    // `[data-sourcepos]` element and matches the strict regex `^(\d+):\d+-(\d+):\d+$`;
    // a non-matching sourcepos is silently skipped (the block becomes cursor-invisible).
    // So EVERY non-empty `data-sourcepos` in the emitted HTML must match that exact
    // format. A GATHERED block (References, the footnotes section) is exempt at block
    // level: it collects content from many scattered lines, so it has no one honest
    // range and carries an empty sourcepos. Its locatable units are nested instead —
    // a footnote `<li>` carries its own definition's `data-sourcepos`, and is scanned
    // by the loop below like any other element.
    let re = |s: &str| -> bool {
        // crude ^(\d+):\d+-(\d+):\d+$ check without the regex crate
        let (a, b) = match s.split_once('-') {
            Some(x) => x,
            None => return false,
        };
        let ok = |p: &str| {
            let mut it = p.split(':');
            let (l, c) = (it.next(), it.next());
            it.next().is_none()
                && l.is_some_and(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))
                && c.is_some_and(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))
        };
        ok(a) && ok(b)
    };
    let mut files = Vec::new();
    collect_tmd(&corpus_dir(), &mut files);
    let mut offenders = Vec::new();
    for f in &files {
        let src = fs::read_to_string(f).unwrap();
        let base = f.parent().unwrap();
        let doc = taliesin_core::render_document_scoped_with_site(&src, base, None);
        // Scan EVERY data-sourcepos="..." in the emitted HTML (what highlightAtLine sees),
        // not just top-level blocks — nested elements inside containers carry their own.
        let html = doc.body_html();
        for sp in tags(&html).filter_map(|t| attr_value(&t, "data-sourcepos")) {
            if !sp.is_empty() && !re(&sp) {
                let label = f.strip_prefix(corpus_dir()).unwrap_or(f).display();
                offenders.push(format!("{label}: sourcepos={sp:?}"));
            }
        }
    }
    offenders.sort();
    offenders.dedup();
    assert!(
        offenders.is_empty(),
        "{} block(s) have a sourcepos that reverse cursor-sync cannot match \
         (must be `L:C-L:C`); fix at the attr-injection seam:\n{}",
        offenders.len(),
        offenders.join("\n")
    );
}

#[test]
fn footnote_sidenotes_are_locatable() {
    // A note renders beside its own reference, INSIDE the referencing block (owner
    // ruling 2026-08-01: margin placement is the default). So the note's own attributes
    // are the only thing making it click-to-source-able, and the block-level checks
    // above cannot see it — they inspect the referencing block's leading tag, which
    // carries the *paragraph's* sourcepos. Pin the nested unit directly.
    //
    // `data-block-id` is load-bearing and not decorative here: client.js `locatable()`
    // matches `closest("[data-tali-src], [data-block-id]")`, so without it a Ctrl-click
    // on a note walks up to the enclosing paragraph and lands on the paragraph's first
    // line instead of the line the note was written on — silently the wrong line, which
    // is worse than a no-op because it reads as if it worked.
    let mut files = Vec::new();
    collect_tmd(&corpus_dir(), &mut files);
    let mut seen = 0;
    let mut offenders = Vec::new();
    for f in &files {
        let src = fs::read_to_string(f).unwrap();
        let doc = taliesin_core::render_document_scoped_with_site(&src, f.parent().unwrap(), None);
        let html = doc.body_html();
        for tag in tags(&html).filter(|t| tag_matches(t, "span", &[("class", "tali-sidenote")])) {
            seen += 1;
            if attr_value(&tag, "data-block-id").is_none()
                || attr_value(&tag, "data-sourcepos").is_none()
            {
                let label = f.strip_prefix(corpus_dir()).unwrap_or(f).display();
                offenders.push(format!("{label}: {}", tag.text));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "footnote sidenote missing data-block-id/data-sourcepos (Ctrl-click would land \
         on the enclosing paragraph's line):\n{}",
        offenders.join("\n")
    );
    // Guard against the assert above passing vacuously if footnotes leave the corpus.
    assert!(seen > 0, "no footnote sidenote in the corpus to check");
}

#[test]
fn gathered_sections_stay_unlocatable() {
    // The other half of the contract `footnote_lis_are_locatable` pins, and the reason
    // that test can trust its `<li>`s. client.js `locatable()` resolves a Ctrl-click to
    // `closest("[data-tali-src], [data-block-id]")` but SKIPS a block whose sourcepos is
    // not usable (`^[1-9]\d*:\d+`), walking on to a usable ancestor or resolving to
    // nothing at all. That guard is the only thing standing between a gathered section
    // and `openSource()`'s line-1 default, which is silently the wrong line rather than
    // a no-op.
    //
    // So these sections must keep claiming NOTHING. A well-meaning "every block should
    // have a sourcepos" change that stamped `1:1-1:1` on them would satisfy the guard,
    // sail past the block-level checks above, and quietly restore the line-1 landing on
    // every reference and on the footnote section's own chrome. Pin the emptiness.
    //
    // They must also carry no `data-tali-src`: that attribute is the OTHER way to be
    // locatable (an explicit file, for site chrome), and neither section has one.
    let mut files = Vec::new();
    collect_tmd(&corpus_dir(), &mut files);
    let mut seen = 0;
    let mut offenders = Vec::new();
    for f in &files {
        let src = fs::read_to_string(f).unwrap();
        let doc = taliesin_core::render_document_scoped_with_site(&src, f.parent().unwrap(), None);
        let label = f.strip_prefix(corpus_dir()).unwrap_or(f).display();
        // The block model's own view: the generated sections carry an empty sourcepos.
        for b in &doc.blocks {
            if b.id != "tali-references" && b.id != "tali-footnotes" {
                continue;
            }
            seen += 1;
            if !b.sourcepos.is_empty() {
                offenders.push(format!(
                    "{label}: block {} claims sourcepos {:?}; a gathered section has no \
                     honest range, and a non-empty one makes client.js jump to it",
                    b.id, b.sourcepos
                ));
            }
        }
        // The emitted HTML, which is what the client actually reads.
        let html = doc.body_html();
        for id in ["tali-references", "tali-footnotes"] {
            let Some(tag) = find_tag(&html, "*", &[("data-block-id", id)]) else {
                continue;
            };
            if attr_value(&tag, "data-sourcepos").is_some()
                || attr_value(&tag, "data-tali-src").is_some()
            {
                offenders.push(format!("{label}: {}", tag.text));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a gathered section became locatable again; Ctrl-clicking a reference or the \
         footnote section's <hr> would land on line 1:\n{}",
        offenders.join("\n")
    );
    // Guard against a vacuous pass if the corpus loses its citations + footnotes.
    assert!(seen > 0, "no gathered section in the corpus to check");
}

#[test]
fn ids_and_sourcepos_present_on_visible_blocks() {
    // Every visible block element should carry both data attributes. (Raw HTML
    // comment blocks legitimately carry neither — they are emitted verbatim.)
    let src =
        fs::read_to_string(corpus_dir().join("tech-blog/posts/em-algorithm/index.tmd")).unwrap();
    let doc = taliesin_core::render_document(&src);
    for b in &doc.blocks {
        // Raw HTML comments are emitted verbatim; generated blocks (References)
        // have no sourcepos. Both legitimately lack the data attributes.
        if b.html.starts_with("<!--") || b.sourcepos.is_empty() {
            continue;
        }
        assert!(
            b.html.contains("data-block-id=") && b.html.contains("data-sourcepos="),
            "block missing data attributes: {}",
            &b.html[..b.html.len().min(80)]
        );
    }
}

#[test]
fn tech_blog_site_discovers_renders_chrome_and_rewrites_links() {
    use taliesin_core::Site;
    let root = corpus_dir().join("tech-blog");
    let site = Site::discover(&root);

    // The project config parses (navbar items) and every `.tmd` page is found,
    // each mapped to a `.html` output url.
    assert!(
        site.pages.len() >= 10,
        "expected the tech-blog pages, found {}",
        site.pages.len()
    );
    assert!(
        !site.config.nav.left.is_empty(),
        "navbar items should parse from _site.yml"
    );
    for p in &site.pages {
        assert!(p.url.ends_with(".html"), "page url not .html: {}", p.url);
    }

    // A top-level page renders with the site chrome and rewrites its nav links. Markup
    // only: `site.css` is inlined into the page and carries `.tali-site-nav` /
    // `.tali-site-footer` selectors, so the bare class-name needles below were satisfied by
    // the stylesheet whether or not the chrome was emitted.
    let blog = markup_only(&site.render_page("blog.tmd").expect("blog renders"));
    assert!(
        has_tag(&blog, "header", &[("class", "tali-site-nav")]),
        "navbar missing"
    );
    assert!(
        has_tag(
            &blog,
            "nav",
            &[("class", "tali-nav-inner"), ("aria-label", "Primary")]
        ),
        "the website primary nav must be aria-labelled"
    );
    assert!(
        has_tag(&blog, "footer", &[("class", "tali-site-footer")]),
        "footer missing"
    );
    // Mobile nav toggle must stay a real, keyboard/SR-operable <button> (WCAG 2.1.1):
    // never regress to the old display:none `<input type=checkbox>` + role-less label hack.
    assert!(
        has_tag(&blog, "button", &[])
            && has_tag(&blog, "*", &[("class", "tali-nav-burger")])
            && blog.contains("aria-expanded")
            && has_tag(&blog, "*", &[("aria-controls", "tali-nav-links")]),
        "mobile nav toggle must be an aria <button.tali-nav-burger> controlling #tali-nav-links"
    );
    assert!(
        has_tag(&blog, "*", &[("id", "tali-nav-links")]),
        "nav menu must carry the controlled id"
    );
    // The exact old-hack signature (a checkbox input as the toggle) must be gone. (Bare
    // `type="checkbox"` would false-match the unrelated `input[type="checkbox"]` CSS selector.)
    assert!(
        !blog.contains("<input type=\"checkbox\" id=\"tali-nav-toggle\""),
        "mobile nav must not use the inaccessible checkbox-hack toggle"
    );
    assert!(
        has_tag(&blog, "*", &[("href", "blog")]),
        "nav link not rewritten"
    );
    assert!(
        !blog.contains("href=\"blog.tmd\""),
        "raw .tmd nav link leaked"
    );
    // The blog sets `url:`, so the build now generates an Atom feed (`blog.xml`) and the
    // footer's local `.xml` item is honored (feed.rs + chrome.rs). There is still no
    // legacy `feed.xml` path and no RSS-specific discovery <link> (Taliesin emits Atom).
    assert!(!blog.contains("feed.xml"), "no legacy feed.xml path");
    assert!(
        has_tag(&blog, "*", &[("href", "blog.xml")]),
        "footer feed link honored now that a feed is generated"
    );
    assert!(
        !blog.contains("application/rss+xml"),
        "no RSS discovery <link> (Taliesin emits Atom)"
    );

    // A post now carries a single "back to listing" link to the listing that owns it
    // (the Blog page; the home page's recent-posts preview is `max-items`-capped, so it
    // does not count as an owner), and cross-page `.tmd` links are still rewritten to the
    // URL their page is served at. See `tech_blog::post_pages_link_back_to_their_listing`
    // for the full rule.
    let post = site
        .render_page("posts/evidence-lower-bound/index.tmd")
        .expect("post renders");
    assert!(
        has_tag(&post, "nav", &[("class", "tali-listing-backnav")])
            && has_tag(&post, "*", &[("href", "../../blog")])
            && post.contains("</span> Blog</a>"),
        "post should link back to the Blog listing"
    );
    assert!(
        has_tag(&post, "a", &[("href", "../KL-divergence/")]),
        "cross-page .tmd link not rewritten to the served URL"
    );
    assert!(
        !post.contains("../KL-divergence/index.tmd"),
        "raw cross-page .tmd link leaked"
    );

    // OpenGraph meta for sharing, reduced on 2026-08-08 to the five tags an unfurl needs:
    // og:title, og:description, an absolute og:url (the site has a `url:`), og:image from
    // the page's own `image:`, and the twitter card kind. Plus `meta name="description"`,
    // which is what a search result reads. `og:type`, `og:site_name`, `twitter:title`,
    // `twitter:description`, `twitter:image` and `rel="canonical"` went with the rest.
    assert!(
        has_tag(&post, "*", &[("property", "og:title")]),
        "og:title missing"
    );
    assert!(
        has_tag(&post, "*", &[("property", "og:description")]),
        "og:description missing"
    );
    assert!(
        find_tag(&post, "meta", &[("property", "og:url")])
            .and_then(|t| attr_value(&t, "content"))
            .is_some_and(|url| url.starts_with("https://")),
        "absolute og:url missing"
    );
    assert!(
        has_tag(&post, "meta", &[("name", "description")]),
        "meta description missing"
    );
    assert!(
        has_tag(&post, "*", &[("name", "twitter:card")]),
        "twitter card missing"
    );

    // No reading-time estimate: spec §9's cut #12 took it on 2026-08-15, because
    // `word_count` excludes fenced code and math, and reading code is
    // slower than reading prose, so a minutes label is wrong twice in the same direction on
    // exactly the documents this tool exists for. The title block's meta line is the byline
    // and the date.
    assert!(
        !post.contains("tali-read-time") && !post.contains(" min read"),
        "a post must not carry a reading-time estimate"
    );

    // No per-tag archive pages, and a post no longer carries a category strip
    // linking to them.
    let fourier = site
        .render_page("posts/fourier-transform/index.tmd")
        .expect("fourier post renders");
    assert!(
        !fourier.contains("tali-post-cats") && !fourier.contains("categories/mathematics/"),
        "post should not carry a category archive strip"
    );
}

#[test]
fn standalone_doc_carries_opengraph_seo_meta() {
    // A single .tmd (no site) gets text OpenGraph/SEO meta from its own front matter.
    let doc = taliesin_core::render_document(
        "---\ntitle: \"T\"\ndescription: \"D\"\n---\n\n# Hi\n\nbody\n",
    );
    let page =
        taliesin_core::render_doc_to_page(&doc, "fallback", None, taliesin_core::AssetMode::Inline);
    assert!(
        has_tag(&page, "*", &[("property", "og:title"), ("content", "T")]),
        "og:title"
    );
    assert!(
        has_tag(
            &page,
            "*",
            &[("property", "og:description"), ("content", "D")]
        ),
        "og:description"
    );
    assert!(
        has_tag(&page, "*", &[("name", "description"), ("content", "D")]),
        "meta description"
    );
    // PL20: an undated standalone page is a generic `website`, not an `article` (the article
    // gate is a front-matter `date:`, the same gate the reading-time estimate uses).
    assert!(
        has_tag(
            &page,
            "*",
            &[("property", "og:type"), ("content", "website")]
        ),
        "an undated standalone doc is og:type=website, not article"
    );
    assert!(
        has_tag(&page, "*", &[("name", "twitter:card")]),
        "twitter card"
    );
    // A dated doc (a post) IS an article.
    let dated =
        taliesin_core::render_document("---\ntitle: \"T\"\ndate: \"2026-01-01\"\n---\n\nbody\n");
    let dated_page = taliesin_core::render_doc_to_page(
        &dated,
        "fallback",
        None,
        taliesin_core::AssetMode::Inline,
    );
    assert!(
        has_tag(
            &dated_page,
            "*",
            &[("property", "og:type"), ("content", "article")]
        ),
        "a dated standalone doc is og:type=article"
    );

    // A doc with no description omits the description tags but still has og:title.
    let bare = taliesin_core::render_doc_to_page(
        &taliesin_core::render_document("---\ntitle: \"Only\"\n---\n\n# x\n"),
        "fb",
        None,
        taliesin_core::AssetMode::Inline,
    );
    assert!(has_tag(
        &bare,
        "*",
        &[("property", "og:title"), ("content", "Only")]
    ));
    assert!(
        !bare.contains("name=\"description\""),
        "no description tag when absent"
    );
}

#[test]
fn site_auto_gates_on_this_page_toc_by_heading_count() {
    use taliesin_core::Site;
    // tech-blog sets a site-wide `toc: true`. The "on this page" TOC is auto-gated by
    // heading count (NN/g: only long, chunkable pages earn it), so a substantial post
    // keeps the sidebar TOC while a short article reads as one column — with no per-page
    // `toc:` toggling.
    let site = Site::discover(&corpus_dir().join("tech-blog"));

    // A post with 4 section headings (Theory / Key properties / Code demo / Summary; the
    // `#`-prefixed lines inside the {python} cell are code comments, not headings) -> the
    // TOC nav + the has-toc two-column layout (`.tali-site-main has-toc` on a site page).
    let post = site
        .render_page("posts/KL-divergence/index.tmd")
        .expect("KL-divergence post renders");
    // `id="TOC"` is the unambiguous signal: the rendered TOC <nav>. (`has-toc` is unusable
    // here — the bundled CSS ships `.has-toc` selectors, so it is always present.)
    assert!(
        has_tag(&post, "*", &[("id", "TOC")]),
        "a long, chunkable post should keep the auto-gated sidebar TOC"
    );

    // A 2-heading project article (below MIN_TOC_HEADINGS, no listing, no explicit
    // `toc:`) -> a single reading column, no near-empty TOC, despite the site enabling TOCs.
    let short = site
        .render_page("projects/iphone-premium-analysis/index.tmd")
        .expect("project article renders");
    assert!(
        !short.contains("id=\"TOC\""),
        "a short article must not get a near-empty auto-gated TOC"
    );
}

#[test]
fn every_titled_post_emits_exactly_one_h1() {
    // Heading demotion (#11): a post renders its title as the sole <h1>; its body `#`
    // sections demote to <h2>+ so the page keeps a single-<h1> document outline (a11y/SEO).
    let posts_dir = corpus_dir().join("tech-blog/posts");
    let mut posts = Vec::new();
    collect_tmd(&posts_dir, &mut posts);
    assert!(
        !posts.is_empty(),
        "expected posts under {}",
        posts_dir.display()
    );
    for f in &posts {
        let src = fs::read_to_string(f).unwrap();
        let doc = taliesin_core::render_document_scoped_with_site(&src, f.parent().unwrap(), None);
        let n = count_tags(&doc.body_html(), "h1", &[]);
        let label = f.strip_prefix(corpus_dir()).unwrap_or(f).display();
        assert_eq!(n, 1, "{label} should emit exactly one <h1>, found {n}");
    }
}

// The corpus roster: every document under `corpus/` that the suite is entitled to
// believe it swept.
//
// **Why a hand-maintained list.** Every corpus sweep in this crate iterates whatever is on
// disk and floors the count at a handful (`files.len() >= 5` against 60 documents), so a
// deleted document removes coverage without removing a test and every gate stays green.
// CLAUDE.md's ordering rule ("a pin and its docs page are deleted in the SAME commit as
// their feature, never before") is precisely the discipline nothing was enforcing, and the
// scar is on record: `corpus/transclude.tmd` went in wave 7 while `corpus.rs` went on
// citing it by name to justify a weakened ordering check, which then guarded a feature
// that no longer existed.
//
// This is `token_contract.rs`'s philosophy applied to documents: deleting one is fine, and
// it costs exactly one line of deliberate diff in the same commit.

/// Every `.tmd` under `corpus/`, corpus-relative, sorted.
const CORPUS_DOCS: &[&str] = &[
    "agent/executed-read.tmd",
    "analyst/index.tmd",
    "analyst/methods.tmd",
    "callouts/kinds.tmd",
    "descent/index.tmd",
    "diagnostics/a11y.tmd",
    "diagnostics/check-superset.tmd",
    "diagnostics/links.tmd",
    "diagnostics/refs.tmd",
    "diagnostics/typos.tmd",
    "diagnostics/widgets.tmd",
    "highlight.tmd",
    "journal/index.tmd",
    "journal/note.tmd",
    "journal/paper.tmd",
    "layout/dense-output.tmd",
    "layout/escapes.tmd",
    "media/optimized-images.tmd",
    "native-tmd.tmd",
    "nested-cells.tmd",
    "posts/born-machines.tmd",
    "posts/cite-coverage/index.tmd",
    "reactive/graph.tmd",
    "reactive/inputs.tmd",
    "reactive/js-error.tmd",
    "reader/long-read.tmd",
    "reader/preferences.tmd",
    "recipes/csv-figure.tmd",
    "single-page-report/index.tmd",
    "single-page-report/subsections/_complete-pooling-model.tmd",
    "single-page-report/subsections/_data-description.tmd",
    "single-page-report/subsections/_data-modeling.tmd",
    "single-page-report/subsections/_introduction.tmd",
    "single-page-report/subsections/_model-comparison.tmd",
    "single-page-report/subsections/_no-pooling-model.tmd",
    "single-page-report/subsections/_partial-pooling-model.tmd",
    "tech-blog/404.tmd",
    "tech-blog/_includes/three-scene.tmd",
    "tech-blog/blog.tmd",
    "tech-blog/index.tmd",
    "tech-blog/posts/KL-divergence/index.tmd",
    "tech-blog/posts/Kruskal-Wallis-test/index.tmd",
    "tech-blog/posts/a-star/index.tmd",
    "tech-blog/posts/draft-example/index.tmd",
    "tech-blog/posts/em-algorithm/index.tmd",
    "tech-blog/posts/evidence-lower-bound/index.tmd",
    "tech-blog/posts/fourier-transform/index.tmd",
    "tech-blog/posts/pca-geometry/index.tmd",
    "tech-blog/projects.tmd",
    "tech-blog/projects/activity-challenge-bot/index.tmd",
    "tech-blog/projects/bayesian-aviation-safety/index.tmd",
    "tech-blog/projects/iphone-premium-analysis/index.tmd",
    "tech-blog/projects/supercollider-mcp/index.tmd",
    "tech-blog/publications.tmd",
    "tech-blog/publications/knowledge-graph-recommender-systems/index.tmd",
];

fn collect(dir: &Path, root: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            collect(&p, root, out);
        } else if p.extension().is_some_and(|x| x == "tmd") {
            out.push(
                p.strip_prefix(root)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
}

#[test]
fn the_corpus_roster_matches_the_tree() {
    let root = corpus_dir();
    let mut actual = Vec::new();
    collect(&root, &root, &mut actual);
    actual.sort();
    let expected: Vec<String> = CORPUS_DOCS.iter().map(|s| s.to_string()).collect();

    let gone: Vec<&String> = expected.iter().filter(|d| !actual.contains(d)).collect();
    let added: Vec<&String> = actual.iter().filter(|d| !expected.contains(d)).collect();
    assert!(
        gone.is_empty() && added.is_empty(),
        "the corpus roster and the tree disagree.\n\
         DELETED (each one silently removed coverage from every sweep in this crate; \
         confirm the feature it pinned went in the same commit, then drop the line):\n{gone:#?}\n\
         ADDED (paste into CORPUS_DOCS):\n{added:#?}"
    );
    assert_eq!(actual, expected, "the roster must stay sorted");
}

#[test]
fn the_roster_is_sorted_and_unique() {
    let mut sorted = CORPUS_DOCS.to_vec();
    sorted.sort_unstable();
    assert_eq!(CORPUS_DOCS, sorted.as_slice(), "CORPUS_DOCS must be sorted");
    let mut seen = std::collections::BTreeSet::new();
    for d in CORPUS_DOCS {
        assert!(seen.insert(*d), "duplicate roster entry {d}");
    }
}
