//! Projects: `_site.yml`, the project chrome, and a page rendered in its project.

use crate::support::{RenderPage, TempDir, has_element, has_tag};
use std::path::Path;
use taliesin_core::Site;

// The native flat `_site.yml` schema: parsing, the `icon:` shorthand, and typo
// validation.

/// A throwaway site project: `_site.yml` = `config`, plus a minimal `index.tmd`
/// (so `Site::discover` always has a home page).
fn site(config: &str) -> TempDir {
    let d = TempDir::new();
    d.file("_site.yml", config);
    d.file("index.tmd", "---\ntitle: Home\n---\n\n# Hi\n");
    d
}

#[test]
fn native_flat_config_parses_nav_footer_and_icon() {
    let d = site(
        "title: \"My Site\"\n\
         nav:\n  - { text: Home, href: index.tmd }\n\
         footer:\n  left: \"© 2026\"\n  right:\n    - { icon: github, href: \"https://github.com/x\" }\n",
    );
    let site = Site::discover(&d.0);
    assert_eq!(site.config.title.as_deref(), Some("My Site"));
    assert_eq!(site.config.nav.left.len(), 1, "nav list -> left side");
    assert!(
        site.warnings.is_empty(),
        "clean config: {:?}",
        site.warnings
    );

    let html = site.render_page("index.tmd").expect("renders");
    assert!(html.contains("My Site"), "brand from title");
    assert!(
        has_tag(&html, "*", &[("aria-label", "github")])
            && has_tag(&html, "*", &[("viewBox", "0 0 16 16")]),
        "icon: github should render the bundled SVG"
    );
}

/// An icon link's accessible name is its `text:` when the author wrote one, in the navbar as
/// in the footer. The navbar used to name it by the icon alone, so one item read "github" in
/// the header and "Source code on GitHub" in the footer.
#[test]
fn an_icon_link_is_named_by_its_text_in_the_navbar_and_the_footer() {
    let item = "{ icon: github, text: \"Source code on GitHub\", href: \"https://github.com/x\" }";
    let d = site(&format!(
        "title: T\nnav:\n  left:\n    - {item}\nfooter:\n  right:\n    - {item}\n"
    ));
    let site = Site::discover(&d.0);
    let html = site.render_page("index.tmd").expect("renders");
    let names: Vec<String> = taliesin_core::render::tags(&html)
        .filter(|t| t.name.eq_ignore_ascii_case("a"))
        .filter(|t| {
            taliesin_core::render::attrs(t)
                .any(|a| a.name == "href" && a.value == "https://github.com/x")
        })
        .map(|t| {
            taliesin_core::render::attrs(&t)
                .find(|a| a.name == "aria-label")
                .map_or_else(String::new, |a| a.value.to_string())
        })
        .collect();
    assert_eq!(
        names,
        ["Source code on GitHub", "Source code on GitHub"],
        "the navbar and footer links carry one name"
    );
}

/// The raw-injection family is gone entirely: **inert and diagnosed**, all three of them.
/// `body-start:`/`body-end:` went on 2026-08-02 and `head:`, the last one, on 2026-08-18 at
/// still-zero adoption. An author who leaves any of them in a `_site.yml` must not be left
/// believing their markup still ships, which is why the silence half and the diagnostic half
/// are asserted together — dropping the key from the known set alone would have produced a
/// diagnostic while the parser went on injecting.
#[test]
fn the_retired_raw_injection_slots_are_inert_and_diagnosed() {
    let d = TempDir::new();
    d.file(
        "_site.yml",
        "title: T\n\
         head:\n  text: '<meta name=\"probe-head\" content=\"1\">'\n\
         body-start:\n  text: '<span id=\"probe-body-start\"></span>'\n\
         body-end:\n  text: '<span id=\"probe-body-end\"></span>'\n",
    );
    d.file("index.tmd", "---\ntitle: Home\n---\n\n# Content Anchor\n");
    let site = Site::discover(&d.0);
    let html = site.render_page("index.tmd").expect("renders");

    // Positive control: the page rendered, so an empty-needle search is not what passes.
    assert!(html.contains("Content Anchor"), "the page still renders");
    for probe in ["probe-head", "probe-body-start", "probe-body-end"] {
        assert!(
            !html.contains(probe),
            "a retired injection slot must inject nothing, found {probe}"
        );
    }

    // And it must say so, rather than dropping the markup in silence.
    for key in ["head", "body-start", "body-end"] {
        assert!(
            site.warnings
                .iter()
                .any(|w| w.message.contains(&format!("`{key}`"))),
            "no diagnostic for the inert `{key}`: {:?}",
            site.warnings
        );
    }
}

#[test]
fn unknown_native_key_is_warned_with_a_suggestion() {
    // `favicn` is a typo of `favicon`
    let d = site("title: \"S\"\nfavicn: x.svg\n");
    let site = Site::discover(&d.0);
    assert!(
        site.warnings
            .iter()
            .any(|w| w.message.contains("favicn") && w.message.contains("favicon")),
        "expected a did-you-mean warning, got: {:?}",
        site.warnings
    );
}

#[test]
fn logo_is_a_known_key_but_a_typo_of_it_still_warns() {
    // Registering `logo:` has to move BOTH ways: the real key must stop drawing the
    // unknown-key diagnostic, and a near-miss must still draw it (a key added to the
    // parser but not to NATIVE_KEYS warns on correct config; one added to neither is
    // silently inert).
    let d = site("title: \"S\"\nlogo: brand.svg\n");
    let s = Site::discover(&d.0);
    assert!(
        !s.warnings.iter().any(|w| w.message.contains("logo")),
        "a correctly spelled `logo:` must not be diagnosed: {:?}",
        s.warnings
    );
    let d = site("title: \"S\"\nlogos: brand.svg\n");
    let s = Site::discover(&d.0);
    assert!(
        s.warnings
            .iter()
            .any(|w| w.message.contains("logos") && w.message.contains("logo")),
        "expected a did-you-mean warning for `logos`, got: {:?}",
        s.warnings
    );
}

#[test]
fn legacy_shaped_config_is_no_longer_parsed_and_warns() {
    // The compat shim is gone: the native flat schema is the only path. A
    // legacy nested config no longer translates; its nested values are not
    // lifted, and its now-unknown top-level keys warn.
    let d = site(
        "project:\n  type: website\nwebsite:\n  title: \"Old\"\n  navbar:\n    left:\n      - { text: Home, href: index.tmd }\n",
    );
    let site = Site::discover(&d.0);
    assert_eq!(
        site.config.title, None,
        "a nested `website.title` must not be parsed by the native schema"
    );
    assert!(
        site.config.nav.left.is_empty(),
        "a nested `website.navbar` must not be parsed by the native schema"
    );
    // The native typo validator flags the unrecognized top-level keys.
    assert!(
        site.warnings.iter().any(|w| w.message.contains("project")),
        "expected an unknown-key warning for `project`, got: {:?}",
        site.warnings
    );
    assert!(
        site.warnings.iter().any(|w| w.message.contains("website")),
        "expected an unknown-key warning for `website`, got: {:?}",
        site.warnings
    );
}

// A document discovered for itself gets no project chrome. `preview <file>` used to wrap a
// lone .tmd in a site header carrying a brand link to itself labelled "Home", a burger over
// an empty nav, a search button and a site footer, none of which `build <file>` has ever
// emitted. A page of a project discovered for itself (`build <file>`) is the same case: the
// build writes that one page, so the project's navigation would link pages it never wrote.

fn corpus(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus")
        .join(rel)
}

#[test]
fn a_lone_document_is_marked_standalone() {
    let site = Site::discover_document(&corpus("agent/executed-read.tmd"));
    assert!(
        site.standalone,
        "corpus/agent has no _site.yml, so this document belongs to no project"
    );
}

#[test]
fn a_project_page_built_alone_is_standalone_and_its_project_is_not() {
    let alone = Site::discover_document(&corpus("journal/index.tmd"));
    assert!(
        alone.standalone,
        "a page built on its own publishes nothing its project's nav links to"
    );
    assert!(
        alone.config.title.is_some(),
        "and it is still built with its project's config"
    );
    assert!(
        !Site::discover(&corpus("journal")).standalone,
        "corpus/journal HAS an _site.yml, so its pages keep project chrome"
    );
}

#[test]
fn a_standalone_document_renders_no_site_header_or_footer() {
    let site = Site::discover_document(&corpus("agent/executed-read.tmd"));
    let page = site.pages.first().expect("the one scoped page");
    let ctx = site.page_chrome(page);
    assert_eq!(ctx.navbar_html, "", "no site navbar: {:?}", ctx.navbar_html);
    assert_eq!(ctx.footer_html, "", "no site footer: {:?}", ctx.footer_html);
}

#[test]
fn a_project_page_still_renders_its_header() {
    let site = Site::discover(&corpus("journal"));
    let page = site.pages.first().expect("a page");
    let ctx = site.page_chrome(page);
    assert!(
        ctx.navbar_html.contains("tali-site-nav"),
        "a real project keeps its navbar: {:?}",
        ctx.navbar_html
    );
}

/// The nav script reaches a page through `page_chrome`: the preview's layout carries the whole
/// toggle, and a site build carries only the mark that keeps the stacked TOC out of the first
/// paint (the toggle itself is in `app.js`). If `page_chrome` dropped `nav_script`, the preview
/// would lose its burger and the build would lose the mark.
#[test]
fn the_nav_script_reaches_the_preview_layout_and_the_build_keeps_only_the_mark() {
    let site = Site::discover(&corpus("journal"));
    let page = site.pages.first().expect("a page");
    let ctx = site.page_chrome(page);
    let (_, preview) = ctx.layout("<main></main>\n", false);
    assert!(
        preview.contains("dataset.navWired"),
        "the preview layout lacks the nav toggle: {preview}"
    );

    let doc = taliesin_core::render_document("# T\n\nProse.\n");
    let built = taliesin_core::render_doc_to_page(
        &doc,
        "t",
        Some(&ctx),
        taliesin_core::AssetMode::External(taliesin_core::ExternalAssets {
            app_css: "_assets/a.css",
            katex_css: "_assets/k.css",
            app_js: "_assets/a.js",
            jslibs_js: "_assets/j.js",
        }),
    );
    assert!(built.contains("classList.add('tali-nav-wired')"), "no mark");
    assert!(!built.contains("navWired"), "the toggle must not be inline");
    assert!(taliesin_core::site_app_js().contains("dataset.navWired"));
}

/// The backlink line is the REVERSE of cross-references (a target -> its referrers);
/// the FORWARD direction (a `@fig-x` -> its target) must survive this deletion untouched.
#[test]
fn forward_xrefs_survive_the_backlink_deletion() {
    let proj = TempDir::new();
    proj.file("_site.yml", "title: \"Xrefs\"\n").file(
        "results.tmd",
        "# Results\n\n![The three estimation stages.](pipeline.svg){#fig-pipeline}\n\n\
         It leans on the three stages in @fig-pipeline.\n",
    );
    let site = taliesin_core::Site::discover(&proj.0);
    let results = site.render_page("results.tmd").expect("results renders");
    assert!(
        !results.contains("Referenced by"),
        "results.html still carries a backlink line: {results}"
    );
    assert!(
        !results.contains("tali-backref"),
        "results.html still carries a backref class"
    );
    assert!(
        has_element(
            &results,
            "a",
            &[("href", "#fig-pipeline"), ("class", "tali-xref")],
            "Figure&nbsp;1</a>"
        ),
        "the forward cross-reference to fig-pipeline must still resolve: {results}"
    );
}
