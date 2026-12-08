//! Full HTML-page assembly: turn a RenderedDoc into a standalone page (the
//! PAGE_TEMPLATE shell, site-chrome wiring, favicon). Split out of mod.rs;
//! `use super::*` reaches the render pipeline + the bundled-asset accessors.

use super::*;
use std::sync::LazyLock;

/// Shared chrome for a page rendered inside a multi-page site: pre-built navbar and
/// footer HTML. Built by `taliesin_core::site` and injected around the page body. Empty
/// fields render nothing.
#[derive(Debug, Clone, Default)]
pub struct SiteCtx {
    pub navbar_html: String,
    /// The `<script>` that wires the navbar (burger, Escape, the TOC move), emitted right
    /// after it. The preview inlines the whole script; a site build swaps it for the
    /// one-line mark and loads the rest from `app.js` ([`SiteCtx::bundled_nav`]).
    pub nav_script: String,
    pub footer_html: String,
    /// The chrome's own `<head>` markup for this page: its OpenGraph/SEO meta and the feed
    /// links. Nothing an author writes reaches it.
    pub head: String,
    /// Markup at the top of the `<body>`: the draft banner on a draft page, else empty.
    pub banner: String,
    /// Site `favicon:` resolved to a path relative to this page's depth (empty if
    /// none configured), emitted as `<link rel="icon">`.
    pub favicon: String,
    /// The site's own name (`_site.yml` `title:`), for the `<title>` suffix; `""` if
    /// unset. Every inner page's `<title>` becomes "{page} · {site}" so a browser tab /
    /// search result names both — see [`title_with_site_suffix`].
    pub site_name: String,
    /// This page is the site's root index (`index.html`); its `<title>` stays the bare
    /// site name (no " · {site}" suffix).
    pub is_home: bool,
}

impl SiteCtx {
    /// This chrome for a site build: the nav toggle runs from the shared `app.js`, so only
    /// the mark that keeps the stacked TOC out of the first paint stays inline (site.css,
    /// `html.tali-nav-wired`). A chrome with no navbar script stays without one.
    fn bundled_nav(&self) -> SiteCtx {
        let nav_script = if self.nav_script.is_empty() {
            String::new()
        } else {
            crate::site::NAV_WIRED_MARK.to_string()
        };
        SiteCtx {
            nav_script,
            ..self.clone()
        }
    }

    /// Wrap a page's reading content in this site's chrome: **the one answer**, for the
    /// static build and the live preview alike. Returns `(body class attribute, body)`.
    ///
    /// It exists because the shell existed twice — once here for the build, once in the dev
    /// server's `site_page_html` — kept equal by comments that asked the next editor to keep
    /// the two "byte-aligned" (FA16). Parity by proofreading is parity until someone edits
    /// one of them; the `lang` a preview painted with drifted from the one it built with
    /// exactly that way.
    ///
    /// What the two callers still supply for themselves is `content`, and only that: the
    /// build passes a rendered `<main id="tali-main">` plus its rendered TOC, the preview
    /// passes the live `<main id="tali-root">` mount plus the empty `<nav id="TOC">` its
    /// client fills in. Where the navbar, the reading column, the TOC rail and the footer
    /// GO is decided here, once.
    ///
    /// A full-width flex column (navbar, a centred content wrapper, footer), so the footer
    /// sits at the bottom of short pages and the chrome lines up with the reading column.
    /// The `has-toc` grid moves onto the wrapper, leaving the body free to be the flex shell.
    pub fn layout(&self, content: &str, has_toc: bool) -> (String, String) {
        let mut main_cls = String::from("tali-site-main");
        if has_toc {
            main_cls.push_str(" has-toc");
        }
        (
            " class=\"tali-site\"".to_string(),
            format!(
                "{nav}{script}\n<div class=\"{main_cls}\">\n{content}</div>\n{footer}\n",
                nav = self.navbar_html,
                script = self.nav_script,
                footer = self.footer_html,
            ),
        )
    }
}

/// Apply the site-name `<title>` suffix policy: an inner page becomes "{title} · {site}"
/// so each browser tab / search result names both the page and the site. The home (root
/// index) and any page already titled exactly the site name stay bare — never "Name ·
/// Name", never a suffix on an empty title or a standalone (no-site) doc. `title` is the
/// already-resolved page `<title>`; the returned string is still unescaped. Shared by the
/// static build (`render_doc_to_page`) and the live site preview so both tabs agree.
pub fn title_with_site_suffix(title: &str, site_name: &str, is_home: bool) -> String {
    let name = site_name.trim();
    if name.is_empty() || is_home || title.is_empty() || title == name {
        title.to_string()
    } else {
        format!("{title} · {name}")
    }
}

/// Every page's language: `<html lang>`, and the Scholar `citation_language` tag
/// (`site/meta.rs`). One value since the `lang:` key was cut on 2026-08-20.
pub(crate) const PAGE_LANG: &str = "en";

/// The pieces a caller supplies to [`assemble_html_page`]. Everything that
/// differs between the two HTML shells (the static build and the live preview) lives
/// here; the page skeleton + `<head>` ordering live once in [`assemble_html_page`],
/// `<html lang="en">` included: nothing sets a page's language since the `lang:`
/// front-matter key was cut on 2026-08-20, which makes build/preview parity on it
/// structural. (FA16 was that parity broken: the preview hardcoded `en` while the build
/// read the front matter, so a `lang: fi` page previewed as English.) The empty defaults
/// (`extra_head`/`scripts_*` = `""`) reproduce the static build; the dev servers
/// fill those slots with their live machinery (dev menu, websocket client).
pub struct PageParts<'a> {
    /// How the page is emitted: live `Preview` (ship everything) or static `Build`
    /// (content-gate enhancers). The preview sets `Preview`; every built page `Build`.
    pub mode: OutputMode,
    /// Already HTML-escaped `<title>` text.
    pub title: &'a str,
    /// A pre-built `<link rel="icon" …>` (inlined data URI, a path, or a route).
    pub favicon: &'a str,
    /// Also ship the multi-page site chrome CSS (navbar / footer).
    pub with_site_css: bool,
    /// Ship the KaTeX stylesheet. The static build sets this only when the page
    /// has math; a live preview always sets it (a doc can gain math any edit).
    pub ship_katex: bool,
    /// Preview-only `<head>` additions (the dev-menu CSS); `""` for the build.
    /// Non-empty values should end with a newline.
    pub extra_head: &'a str,
    /// A `<body>` attribute string including its leading space (e.g. ` class="…"`),
    /// or `""`.
    pub body_class: &'a str,
    /// Markup appended to the `<head>`: the page's meta (see [`SiteCtx::head`]).
    pub head: &'a str,
    /// Markup at the top of the `<body>`, ahead of the chrome (see [`SiteCtx::banner`]).
    pub before_body: &'a str,
    /// The body region: chrome + content (build/site) or the live `#tali-root`.
    pub body: &'a str,
    /// Scripts emitted *before* the shared enhancer registry (the static
    /// click-to-source logger, or the live `window.TALIESIN_*` globals).
    pub scripts_pre: &'a str,
    /// Scripts emitted *after* it (the static `taliEnhanceCode` call + TOC scripts,
    /// or the live websocket client).
    pub scripts_post: &'a str,
    /// How framework CSS/JS is delivered (inline blobs, or links to `_assets/`).
    pub assets: AssetMode<'a>,
}

impl<'a> PageParts<'a> {
    /// Every field at a safe default so a construction site sets only what it varies and
    /// ends with `..PageParts::defaults()`. Adding a new `PageParts` field is then a
    /// one-line edit here instead of at every hand-rolled call site (the three live/build
    /// assemblers used to drift, which once shipped a title-consistency bug).
    pub fn defaults() -> PageParts<'a> {
        PageParts {
            mode: OutputMode::Build,
            title: "",
            favicon: "",
            with_site_css: false,
            ship_katex: false,
            extra_head: "",
            body_class: "",
            head: "",
            before_body: "",
            body: "",
            scripts_pre: "",
            scripts_post: "",
            assets: AssetMode::Inline,
        }
    }
}

/// The framework stylesheet an [`AssetMode::Inline`] page carries, minified once per
/// process. The multi-page build has always run these same constants through
/// [`crate::minify_css`] on its way into `_assets/app.<hash>.css`; the single-file `build`
/// and the live preview inlined them raw, so a prose page shipped 274,966 bytes with 41,823
/// of them developer comments. Minifying is byte-identical work either way; what changed is
/// only that the inline path now does it too.
///
/// Split in two (this blob and the site chrome below) rather than one blob per
/// `with_site_css` value, so the ~186 KB shared half is not held twice. The seam is safe:
/// the last constant here ends in `}` and a minified stylesheet starts with a selector, so
/// `minify_css`'s token-fusion rule has nothing to fuse across the join.
static INLINE_APP_CSS: LazyLock<String> = LazyLock::new(|| {
    crate::minify_css(&format!(
        "{TOKENS_CSS}{TOKENS_DARK_CSS}{BASE_CSS}{DARK_CSS}"
    ))
});
/// The multi-page site chrome (navbar / footer), appended when `with_site_css`.
static INLINE_SITE_CSS: LazyLock<String> = LazyLock::new(|| crate::minify_css(SITE_CSS));

/// Whether this page must carry the vendored `{js}` libraries (d3 + Observable Plot).
///
/// **Unconditional in [`OutputMode::Preview`], content-gated in a static build.** Both call
/// sites used to ask `has_js_cells(p.body)` alone, and in a live preview that body is
/// whatever the page had when the tab loaded — so the edit that adds a page's FIRST `{js}`
/// cell hot-swapped a cell calling `Plot.plot(...)` into a document whose head had no Plot.
/// Measured: `typeof d3` was `"undefined"` on that edit and `"object"` only after a manual
/// reload (audit finding 04). It is the same reasoning [`code_scripts_for`] already applies
/// to the enhancers, and the same reasoning behind always-on KaTeX in preview: a document
/// can gain any construct on an edit, and gating races the live mount.
///
/// The cost is bounded and lands on the right side. Preview is a loopback dev server, the
/// ~490 KB is already on disk and inlined from the binary, and it buys correctness on the
/// one edit that most needs it. A static [`OutputMode::Build`] stays gated: that is the
/// page a reader downloads, and the gate is sound there because the body is final.
fn needs_js_libs(body: &str, mode: OutputMode) -> bool {
    matches!(mode, OutputMode::Preview) || has_js_cells(body)
}

/// Assemble a complete HTML page from its parts: the single source of truth for
/// the page skeleton (`<!DOCTYPE>`, the `<head>` ordering, the body frame, the
/// shared enhancer scripts) shared by the static build and both live-preview
/// servers. Keeping it here means a new meta tag, a bundled stylesheet, or a head
/// reordering happens once instead of in three hand-rolled templates.
pub fn assemble_html_page(p: &PageParts) -> String {
    let theme_init = theme_head_for(p.mode);
    let scripts_pre = p.scripts_pre;
    let scripts_post = p.scripts_post;
    // Skip-to-content link: the first focusable thing in the body, so a keyboard /
    // screen-reader user can jump past the chrome to the reading region. Emitted
    // server-side (works with JS off) whenever the body carries the focusable
    // `<main id="tali-main">` (build + site pages always do; the live `#tali-root`
    // mount does not — the runtime `taliInitSkipLink` synthesizes the pair there).
    // A second link to the in-page TOC, on pages that have one (AP7-5). The TOC is a
    // sticky sidebar visible the whole time, but it is emitted AFTER the reading column so
    // it lands at tab stop 56 of 62 on a chapter: a keyboard user has to traverse a
    // 10,000 px chapter — every heading anchor and every code copy button — to put focus
    // in a list of links that never left the screen. Screen-reader users already had a way
    // (the `doc-toc` landmark is in the rotor); this is for keyboard-only users who are
    // not running AT, where the skip link is the only mechanism there is. Ordered after
    // "Skip to content" because reading is the common intent.
    // Decided by the elements' ids through the walker: a `toc: false` page whose text SHOWS
    // `<nav id="TOC">` used to get a skip link to an anchor that is not there.
    let has_id = |id: &str| attr_values(p.body, "id").any(|v| v == id);
    let skip_link = match (has_id("tali-main"), has_id("TOC")) {
        (true, true) => {
            "<a class=\"tali-skip\" href=\"#tali-main\">Skip to content</a>\n\
             <a class=\"tali-skip tali-skip-toc\" href=\"#TOC\">Skip to table of contents</a>\n"
        }
        (true, false) => "<a class=\"tali-skip\" href=\"#tali-main\">Skip to content</a>\n",
        _ => "",
    };
    // The head CSS block + framework script tags differ by asset mode; the body frame,
    // skip link, theme bootstrap, and passed-in pre/post scripts are identical.
    // The enhancer registry, emitted in <head> AHEAD of `{head}`.
    //
    // `01-registry.js` defines `window.taliEnhancers` / `taliEnhanceCode`. An author's raw
    // `<script>` that calls `window.taliEnhancers.register(fn)` runs at parse, so the registry
    // has to be defined before it or the call throws. It is emitted in `<head>`, ahead of the
    // page body. `01-registry.js` opens with `if (window.taliEnhancers) return;`, so a later
    // bundled copy (the inline bundle, or app.js on a page that inlined it) no-ops.
    //
    // A site build (External) loads the registry from the deferred `app.js` and inlines it
    // only where something runs before that file does: a `{js}` cell (its runtime registers
    // at parse) or markup that names the registry. The text test over-approximates on
    // purpose: a code sample that mentions `taliEnhancers` costs one inline copy. The
    // single-file build and the preview have no `app.js` to defer to and keep it inline.
    let registry_inline = match &p.assets {
        AssetMode::Inline => true,
        AssetMode::External(_) => {
            has_js_cells(p.body)
                || [p.head, p.body, p.before_body]
                    .iter()
                    .any(|m| m.contains("taliEnhance"))
        }
    };
    let enhancer_registry = if registry_inline {
        format!("<script>{REGISTRY_JS}</script>\n")
    } else {
        String::new()
    };
    let (style_block, katex_block, js_head_html, framework_scripts) = match &p.assets {
        AssetMode::Inline => {
            let site_css: &str = if p.with_site_css {
                &INLINE_SITE_CSS
            } else {
                ""
            };
            let style_block = format!("<style>{}{site_css}</style>", *INLINE_APP_CSS);
            // KaTeX is NOT run through the minifier here. It is generated from the
            // already-minified `katex.min.css` with the fonts inlined as base64, which the
            // minifier copies verbatim: measured 2026-08-09, minifying it saved 1 byte of
            // 369,347 and would have cost a second 369 KB resident to hold the result.
            let katex_block = if p.ship_katex {
                format!("\n<style>{KATEX_CSS}</style>")
            } else {
                String::new()
            };
            // Native `{js}` cells need the vendored d3 + Plot libs in <head>; the
            // enhancer itself rides in the framework scripts below.
            let js_head_html = if needs_js_libs(p.body, p.mode) {
                js_cell_head()
            } else {
                String::new()
            };
            let framework_scripts = code_scripts_for(p.body, p.mode);
            (style_block, katex_block, js_head_html, framework_scripts)
        }
        AssetMode::External(a) => {
            let style_block = format!("<link rel=\"stylesheet\" href=\"{}\">", a.app_css);
            let katex_block = if p.ship_katex {
                format!(
                    "\n<link rel=\"stylesheet\" href=\"{}\">{}",
                    a.katex_css,
                    katex_face_preloads(a.katex_css, p.body)
                )
            } else {
                String::new()
            };
            let js_head_html = if needs_js_libs(p.body, p.mode) {
                format!("<script src=\"{}\" defer></script>", a.jslibs_js)
            } else {
                String::new()
            };
            // The `{js}`-cell runtime stays INLINE even in External mode, exactly as on the
            // inline path. It runs each cell via `new AsyncFunction(..., src)`, and a dynamic
            // `import()` in that body resolves relative to the SCRIPT that ran the constructor:
            // inlined here it anchors to the page, so a cell's `import("./helper.js")` resolves
            // page-relative; folded into the shared `/_assets/app.js` it would wrongly resolve
            // against `/_assets/` (a 404). That page-relative anchoring is the ONLY reason it is
            // inline: it registers with `window.taliEnhancers` directly at parse (the registry is
            // emitted inline just below, ahead of the deferred app.js, so it already exists by the
            // time this runs), and the deferred jslibs (d3/Plot) have executed by the
            // DOMContentLoaded mount, so the cells still see `window.d3` / `Plot`.
            //
            // Gated on [`has_js_cells`].
            let tali_js_inline = if has_js_cells(p.body) {
                format!("\n<script>{TALIESIN_JS}</script>")
            } else {
                String::new()
            };
            // The registry is inline only where `enhancer_registry` says so; otherwise the
            // deferred app.js defines it from its own `01-registry` copy, before its feature
            // scripts (02-16) register. Where it was inlined, that copy no-ops on
            // `if (window.taliEnhancers) return;`. app.js stays deferred (non-blocking). On DOMContentLoaded, STATIC_ENHANCE calls
            // `taliEnhanceCode` = registry.run, running every registered enhancer (core +
            // tali-js + any extension); the deferred jslibs (d3/Plot) have executed by then, so
            // `{js}` cells still run correctly.
            let framework_scripts = format!(
                "<script src=\"{}\" defer></script>{tali_js_inline}\n{SPECULATION_RULES}",
                a.app_js
            );
            (style_block, katex_block, js_head_html, framework_scripts)
        }
    };
    // `no-referrer` came in with the 2026-07-02 hardening (281d5b89), against the PREVIEW
    // server's session token leaking through `Referer`. A built page has no token, and the
    // tag made every site it links to, the owner's own repositories included, count its
    // visitors as direct traffic. So the preview keeps it and a build leaves the policy to
    // the host's `Referrer-Policy` header, else the browser default
    // (strict-origin-when-cross-origin: the origin only, never the path, to another site).
    let referrer = match p.mode {
        OutputMode::Preview => "<meta name=\"referrer\" content=\"no-referrer\" />\n",
        OutputMode::Build => "",
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="{PAGE_LANG}">
<head>
{GENERATOR_BANNER}<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
{referrer}<meta name="generator" content="Taliesin" />
<title>{title}</title>
{favicon}
{theme_init}
{style_block}{katex_block}
{js_head}
{enhancer_registry}{head}
{extra_head}</head>
<body{body_class}>
{skip_link}{before_body}
{body}
{scripts_pre}
{code_scripts}
{scripts_post}

</body>
</html>
"#,
        title = p.title,
        favicon = p.favicon,
        theme_init = theme_init,
        style_block = style_block,
        katex_block = katex_block,
        js_head = js_head_html,
        enhancer_registry = enhancer_registry,
        head = p.head,
        extra_head = p.extra_head,
        body_class = p.body_class,
        before_body = p.before_body,
        body = p.body,
        scripts_pre = scripts_pre,
        code_scripts = framework_scripts,
        scripts_post = scripts_post,
    )
}

/// Prerender a sibling page when the reader shows interest in its link, so the click lands
/// on a page that is already loaded. The owner's call (2026-12-08) is that performance
/// outranks analytics: every navigation should feel instant.
///
/// `moderate` starts on a hover of about 200 ms or a pointer press, so a reader who only
/// scrolls past links costs nothing. A site that counts page requests at the edge counts a
/// prerender as a view, which is the price of the choice.
///
/// The old objection was that a prerendered page runs its `{js}` cells for a visit that may
/// never happen. That is answered in the page itself: `tali-js.js` holds its start until
/// `prerenderingchange`, when the reader opens the page, so a prerendered page loads
/// without running a cell.
///
/// The `where` clause takes same-origin paths without a dot. A site build links a page by
/// the URL the host serves, so a dot marks a file (a feed, a PDF, an image). In-page
/// anchors, downloads and new-tab links are never page navigations here.
///
/// Only [`AssetMode::External`] ships it, which is the multi-page site build and nothing
/// else. A single-file page has no sibling pages, and the live preview must never carry it:
/// there every prerender would make the dev server render the hovered page. Browsers
/// without speculation rules ignore the tag.
const SPECULATION_RULES: &str = r##"<script type="speculationrules">{"prerender":[{"where":{"and":[{"href_matches":"/*"},{"not":{"href_matches":"/*.*"}},{"not":{"selector_matches":"[download], [target=_blank], [href^=\"#\"]"}}]},"eagerness":"moderate"}]}</script>"##;

/// Run the client enhancers once on load (the static page has no websocket client
/// to call them after a mount).
const STATIC_ENHANCE: &str = "<script>document.addEventListener('DOMContentLoaded',function(){window.taliEnhanceCode&&window.taliEnhanceCode(document.body);});</script>";

/// Resolve the `<title>` text, in order of how deliberately the author chose it:
///
/// 1. the document's own front-matter `title:`;
/// 2. in a site, the page's title as discovery read it;
/// 3. the document's leading `# H1`, which is what the author called the page;
/// 4. the caller's last resort, which standalone is only the file stem.
///
/// Steps 2 and 3 swap on `in_site`, and that is the whole subtlety: standalone the
/// fallback is a filename, so any heading beats it; in a site the fallback is an authored
/// title, so it beats the heading. Before step 3 existed, a front-matter-less document
/// rendered `<title>the-file-stem</title>` standalone and `<title></title>` in a site,
/// where `og:title` then quietly borrowed the site's own name.
fn resolve_title(doc: &RenderedDoc, fallback_title: &str, in_site: bool) -> String {
    let fallback = (!fallback_title.is_empty()).then_some(fallback_title);
    let h1 = leading_h1_text(&doc.blocks);
    let ranked = if in_site {
        [fallback, h1.as_deref()]
    } else {
        [h1.as_deref(), fallback]
    };
    doc.title
        .as_deref()
        .into_iter()
        .chain(ranked.into_iter().flatten())
        .next()
        .unwrap_or("")
        .to_string()
}

/// The display-ready `<title>` for a page in a site: [`resolve_title`]'s ranking, then the
/// site-name suffix ([`title_with_site_suffix`]). The whole title policy behind one call,
/// because it has three consumers that MUST agree — the static build (`render_doc_to_page`),
/// the live preview's server-rendered `<title>`, and the `full_render` websocket message,
/// which the client assigns straight to `document.title`.
///
/// They didn't agree. The websocket sent the doc's raw front-matter title, so on arrival it
/// overwrote a correct server-rendered tab with a worse one: `/blog.html` lost its " ·
/// {site}" suffix, and a titleless chapter (no front-matter `title:`, only an `# H1`) went
/// all the way down to the client's own "Taliesin" default. Composing the two halves per
/// caller is what let a caller compose only one of them, so don't: call this.
///
/// Takes `site_name`/`is_home` rather than a [`SiteCtx`] so a caller that only wants a
/// title needn't build the whole page chrome to get one; [`Site::page_title`] is the
/// entry point for those.
pub(crate) fn site_page_title(
    doc: &RenderedDoc,
    fallback_title: &str,
    site_name: &str,
    is_home: bool,
) -> String {
    let resolved = resolve_title(doc, fallback_title, true);
    title_with_site_suffix(&resolved, site_name, is_home)
}

/// Render a finished [`RenderedDoc`] into a complete HTML page: **the one page assembler**
/// every built page goes through, in [`OutputMode::Build`]. (The live preview assembles
/// its own [`PageParts`], because its body is a websocket-driven mount, not a document.)
///
/// - `site`: the page's chrome inside a project (`Site::page_chrome`), or `None` for a
///   standalone document: the single-file build and both 404 pages.
/// - `assets`: [`AssetMode::Inline`] bakes the framework into the page (the single-file
///   build, the preview's 404); [`AssetMode::External`] links the shared `_assets/` files
///   (the site build, the build's 404, whose caller must hand it **root-absolute** hrefs:
///   a static host serves it for any unknown path at any depth).
pub fn render_doc_to_page(
    doc: &RenderedDoc,
    fallback_title: &str,
    site: Option<&SiteCtx>,
    assets: AssetMode,
) -> String {
    // In a site, name the site on every inner tab ("{page} · {site}"); the home + any
    // page already titled the site name stay bare (see `title_with_site_suffix`).
    let bundled;
    let site = match (site, &assets) {
        (Some(s), AssetMode::External(_)) => {
            bundled = s.bundled_nav();
            Some(&bundled)
        }
        _ => site,
    };
    let resolved = match site {
        Some(s) => site_page_title(doc, fallback_title, &s.site_name, s.is_home),
        None => resolve_title(doc, fallback_title, false),
    };
    let title = resolved.as_str();
    let mut t = String::new();
    escape_html(title, &mut t);
    let body = doc.body_html();
    // Only ship the (large) KaTeX stylesheet when the page actually has math: an element
    // KaTeX rendered, not prose showing one ([`has_class`]). Computed before `body` is moved
    // into the content layout below.
    let ship_katex = has_class(&body, |c| c.starts_with("katex"));
    // With `toc: true`, lay the content beside a sticky table of contents. Name the
    // TOC landmark so a screen reader's landmark list distinguishes it from the other
    // `<nav>`s (navbar / post-nav). `toc_html` already gives it `role="doc-toc"`; the
    // accessible name is added here (its builder lives in mod.rs).
    let toc = if doc.toc {
        // `tabindex="-1"`, like `<main>`, so the skip link below can move focus INTO the
        // landmark rather than merely near it (AP7-5). Not a tab stop.
        toc_html(&doc.blocks).replacen(
            "<nav id=\"TOC\"",
            "<nav id=\"TOC\" tabindex=\"-1\" aria-label=\"Table of contents\"",
            1,
        )
    } else {
        String::new()
    };
    // The scrollspy + mobile TOC sheet ride along only on pages that HAVE a TOC.
    let toc_script = if toc.is_empty() {
        String::new()
    } else {
        match &assets {
            AssetMode::Inline => toc_scripts(),
            // External: the shared toc JS is in app.js.
            AssetMode::External(_) => String::new(),
        }
    };
    // The reading region is always a focusable `<main id="tali-main">`, emitted
    // server-side so the skip-to-content link (added in `assemble_html_page`) and
    // keyboard "skip the chrome" work with JS off. `tabindex="-1"` lets the skip link
    // move focus into it without making it a tab stop. The runtime `taliInitSkipLink`
    // no-ops when this server markup is present (it only synthesizes the pair on the
    // live `#tali-root` mount, which has no `<main>`).
    // A dated post is a self-contained, syndicatable unit, so its reading content is an
    // `<article>` landmark (PA-M2) — the title block, body, and footnotes are all the article.
    // An undated page (listing / section / generic) stays plain `<main>` content. `<article>`
    // is `display:block` like the content it wraps, and no CSS selector targets `main`'s direct
    // children on an article page (the one such rule is gated to listing pages), so this is a
    // semantic-only change with no layout effect.
    let reading = if doc.is_article {
        format!("<article>\n{body}</article>\n")
    } else {
        body
    };
    // Content first (left, wide column), TOC second (right, sticky column).
    let (mut body_class, content) = if toc.is_empty() {
        (
            String::new(),
            format!("<main id=\"tali-main\" tabindex=\"-1\">\n{reading}</main>\n"),
        )
    } else {
        (
            " class=\"has-toc\"".to_string(),
            format!("<main id=\"tali-main\" tabindex=\"-1\">\n{reading}</main>\n{toc}\n"),
        )
    };
    // Site mode: the chrome wrapper, from the one shell the live preview also calls (see
    // [`SiteCtx::layout`]). A standalone doc has no chrome and keeps its bare content.
    let body_content = match site {
        Some(s) => {
            let (cls, wrapped) = s.layout(&content, !toc.is_empty());
            body_class = cls;
            wrapped
        }
        None => content,
    };
    // The `<head>` additions: a site page's chrome meta, then the doc's own; a standalone
    // doc has no chrome, so its OpenGraph/SEO meta comes from its own front matter.
    let (head, banner) = match site {
        Some(s) => (format!("{}{}", s.head, doc.head), s.banner.as_str()),
        None => {
            let meta = social_meta_head(
                doc.title.as_deref(),
                doc.description.as_deref(),
                doc.is_article,
            );
            (format!("{}{meta}", doc.head), "")
        }
    };
    let favicon = match site {
        Some(s) if !s.favicon.is_empty() => favicon_link(&s.favicon),
        // No configured favicon (any project that sets none): fall back
        // to the bundled taliesin mark so the tab has an icon and no /favicon.ico 404.
        _ => default_favicon(),
    };
    assemble_html_page(&PageParts {
        mode: OutputMode::Build,
        title: &t,
        favicon: &favicon,
        with_site_css: site.is_some(),
        ship_katex,
        body_class: &body_class,
        head: &head,
        before_body: banner,
        body: &body_content,
        // A static page is a read-only view with no editor bridge, so it ships no
        // click-to-source handler (that would draw a dead `.tali-hl` outline on every
        // click); it only runs the enhancers once on load. Click-to-source is a
        // live-preview-only feature (client.js wires it to the editor).
        scripts_pre: "",
        scripts_post: &format!("{STATIC_ENHANCE}\n{toc_script}"),
        assets,
        ..PageParts::defaults()
    })
}

/// A `<link rel="icon">` for the given href, with a `type` inferred from the
/// extension (svg/png/x-icon) so SVG favicons render. Shared by the static build
/// and the live preview.
pub fn favicon_link(href: &str) -> String {
    let ty = match href
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("svg") => " type=\"image/svg+xml\"",
        Some("png") => " type=\"image/png\"",
        Some("ico") => " type=\"image/x-icon\"",
        _ => "",
    };
    let mut h = String::new();
    escape_html(href, &mut h);
    format!("<link rel=\"icon\"{ty} href=\"{h}\" />")
}

/// Preloads for the two KaTeX faces nearly every formula draws, so a math page's fonts are
/// requested with the HTML instead of after the math sheet has arrived and been applied:
/// Main-Regular (digits, operators, brackets) always, Math-Italic only when a formula has a
/// variable. A site build writes the faces beside `katex.<hash>.css` under the names
/// [`katex_font_file`] gives them, so each href is the sheet's own, with the file name
/// swapped.
fn katex_face_preloads(katex_css: &str, body: &str) -> String {
    let dir = &katex_css[..katex_css.rfind('/').map_or(0, |i| i + 1)];
    let mut faces = vec!["KaTeX_Main-Regular.woff2"];
    if has_class(body, |c| c == "mathnormal") {
        faces.push("KaTeX_Math-Italic.woff2");
    }
    faces
        .into_iter()
        .filter_map(|name| KATEX_FONT_FILES.iter().find(|(n, _)| *n == name))
        .map(|(name, bytes)| {
            format!(
                "\n<link rel=\"preload\" href=\"{dir}{}\" as=\"font\" type=\"font/woff2\" crossorigin>",
                katex_font_file(name, bytes)
            )
        })
        .collect()
}

/// The bundled taliesin mark (the T mark, `web-client/favicon.svg`), base64-encoded by
/// `build.rs` for a `data:` URI: the default favicon when a project configures none.
const FAVICON_SVG_BASE64: &str = include_str!(concat!(env!("OUT_DIR"), "/favicon.b64"));

pub(super) fn default_favicon() -> String {
    format!(
        "<link rel=\"icon\" type=\"image/svg+xml\" href=\"data:image/svg+xml;base64,{FAVICON_SVG_BASE64}\" />"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Same base.css marker literal Task 1 confirmed present (see render/tests/bundled_assets.rs).
    const MARKER_BASE: &str = ".tali-title-block";
    // A literal unique to tali-js.js (the `{js}`-cell runtime); its presence in the page
    // proves the runtime shipped INLINE (in External mode all other framework JS is a
    // `<script src=...>` link, so raw runtime text in the page == an inline `<script>`).
    const MARKER_TALIJS: &str = "tali-js cell error:";

    #[test]
    fn page_parts_defaults_assemble_a_minimal_page() {
        // The churn-killer: a caller sets only what it varies, the rest comes from defaults().
        let html = assemble_html_page(&PageParts {
            title: "MinimalT",
            body: "<p>hello-min</p>",
            ..PageParts::defaults()
        });
        assert!(html.contains("hello-min"), "body must render: {html}");
        assert!(html.contains("MinimalT"), "title must render");
    }

    #[test]
    fn external_inlines_js_cell_runtime_page_relative() {
        let assemble = |body: &str| {
            let ext = ExternalAssets {
                app_css: "_assets/app.aaaa.css",
                katex_css: "_assets/katex.bbbb.css",
                app_js: "_assets/app.cccc.js",
                jslibs_js: "_assets/jslibs.eeee.js",
            };
            assemble_html_page(&PageParts {
                mode: OutputMode::Build,
                title: "T",
                favicon: "",
                with_site_css: true,
                ship_katex: false,
                extra_head: "",
                body_class: "",
                head: "",
                before_body: "",
                body,
                scripts_pre: "",
                scripts_post: "",
                assets: AssetMode::External(ext),
            })
        };
        // A page WITH a `{js}` cell: the runtime ships inline so `new AsyncFunction`'s
        // `import()` anchors to the page (not `/_assets/`), yet app.js + jslibs stay external.
        let js_html = assemble(
            "<main id=\"tali-main\"><script type=\"application/tali-js\">1</script></main>",
        );
        assert!(
            js_html.contains(MARKER_TALIJS),
            "{{js}}-cell runtime must be inlined on a {{js}} page in External mode"
        );
        // The inline runtime is a bare `<script>` (no `src`, no `defer`): the whole
        // `<script>{TALIESIN_JS}</script>` block is present verbatim.
        assert!(
            js_html.contains(&format!("<script>{TALIESIN_JS}</script>")),
            "the runtime must be a bare inline <script>, not src/defer"
        );
        // The external, deferred app.js (the enhancers) is STILL linked alongside it.
        assert!(
            js_html.contains("<script src=\"_assets/app.cccc.js\" defer></script>"),
            "external app.js must still be linked"
        );
        // The heavy d3/Plot libs stay externalized + deferred (they do no relative import()).
        assert!(js_html.contains("src=\"_assets/jslibs.eeee.js\" defer"));

        // A page WITHOUT `{js}` cells does NOT inline the runtime (but still links app.js).
        let prose_html = assemble("<main id=\"tali-main\"><p>prose only</p></main>");
        assert!(
            !prose_html.contains(MARKER_TALIJS),
            "no {{js}}-cell runtime on a {{js}}-free page"
        );
        assert!(
            prose_html.contains("<script src=\"_assets/app.cccc.js\" defer></script>"),
            "app.js is always linked"
        );
    }

    #[test]
    fn external_assets_link_instead_of_inlining() {
        let ext = ExternalAssets {
            app_css: "_assets/app.aaaa.css",
            katex_css: "_assets/katex.bbbb.css",
            app_js: "_assets/app.cccc.js",
            jslibs_js: "_assets/jslibs.eeee.js",
        };
        let body = "<main id=\"tali-main\"><span class=\"katex\">x</span>\
                    <script type=\"application/tali-js\">1</script></main>";
        let html = assemble_html_page(&PageParts {
            mode: OutputMode::Build,
            title: "T",
            favicon: "",
            with_site_css: true,
            ship_katex: true,
            extra_head: "",
            body_class: "",
            head: "",
            before_body: "",
            body,
            scripts_pre: "",
            scripts_post: "",
            assets: AssetMode::External(ext),
        });
        // Links, not inlined framework CSS.
        assert!(html.contains("<link rel=\"stylesheet\" href=\"_assets/app.aaaa.css\">"));
        assert!(html.contains("href=\"_assets/katex.bbbb.css\""));
        assert!(
            !html.contains(MARKER_BASE),
            "framework CSS must not be inlined in External mode"
        );
        // Scripts as deferred external refs.
        assert!(html.contains("<script src=\"_assets/app.cccc.js\" defer></script>"));
        assert!(html.contains("src=\"_assets/jslibs.eeee.js\" defer"));
    }

    /// A math page preloads the two KaTeX faces nearly every formula draws, from beside the
    /// math sheet, so its math shows in its own font sooner: Main-Regular whenever the page
    /// has math, Math-Italic only when a formula has a variable (`mathnormal`). A math-free
    /// page preloads nothing.
    #[test]
    fn external_math_pages_preload_their_katex_faces() {
        let preloads = |body: &str, ship_katex: bool| -> Vec<String> {
            let html = assemble_html_page(&PageParts {
                with_site_css: true,
                ship_katex,
                body,
                assets: AssetMode::External(ExternalAssets {
                    app_css: "../_assets/app.aaaa.css",
                    katex_css: "../_assets/katex.bbbb.css",
                    app_js: "../_assets/app.cccc.js",
                    jslibs_js: "../_assets/jslibs.eeee.js",
                }),
                ..PageParts::defaults()
            });
            tags(&html)
                .filter(|t| t.name.eq_ignore_ascii_case("link"))
                .filter(|t| attrs(t).any(|a| a.name == "rel" && a.value == "preload"))
                .map(|t| {
                    attrs(&t)
                        .filter(|a| a.name != "rel")
                        .map(|a| format!("{}={}", a.name, a.value))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
        };
        let face = |name: &str| {
            let (_, bytes) = KATEX_FONT_FILES.iter().find(|(n, _)| *n == name).unwrap();
            format!(
                "href=../_assets/{} as=font type=font/woff2 crossorigin=",
                katex_font_file(name, bytes)
            )
        };
        let main = face("KaTeX_Main-Regular.woff2");
        let italic = face("KaTeX_Math-Italic.woff2");

        let variable =
            "<main><span class=\"katex\"><span class=\"mord mathnormal\">x</span></span></main>";
        assert_eq!(preloads(variable, true), [main.clone(), italic]);
        let numbers = "<main><span class=\"katex\"><span class=\"mord\">2</span></span></main>";
        assert_eq!(preloads(numbers, true), [main]);
        let prose = "<main><p>The class mathnormal is only named here.</p></main>";
        assert!(preloads(prose, false).is_empty());
    }

    #[test]
    fn external_omits_conditional_links_when_absent() {
        let ext = ExternalAssets {
            app_css: "a.css",
            katex_css: "k.css",
            app_js: "a.js",
            jslibs_js: "j.js",
        };
        let html = assemble_html_page(&PageParts {
            mode: OutputMode::Build,
            title: "T",
            favicon: "",
            with_site_css: true,
            ship_katex: false,
            extra_head: "",
            body_class: "",
            head: "",
            before_body: "",
            body: "<main id=\"tali-main\"><p>prose only</p></main>",
            scripts_pre: "",
            scripts_post: "",
            assets: AssetMode::External(ext),
        });
        assert!(html.contains("href=\"a.css\""), "app.css always linked");
        assert!(html.contains("src=\"a.js\" defer"), "app.js always linked");
        // Note: a bare `"k.css"` substring check would false-positive on the unrelated
        // theme-bootstrap script's own comment mentioning "dark.css" (which contains
        // "k.css"), so this checks the actual href attribute.
        assert!(
            !html.contains("href=\"k.css\""),
            "no katex link on a math-free page"
        );
        assert!(
            !html.contains("j.js"),
            "no jslibs link on a {{js}}-free page"
        );
    }

    /// The bodies of every `<script type="speculationrules">` in a page, parsed. Found with
    /// the tag walker, not a substring: the inlined bundles are shipped text too.
    fn speculation_rules(html: &str) -> Vec<serde_json::Value> {
        tags(html)
            .filter(|t| t.name.eq_ignore_ascii_case("script"))
            .filter(|t| {
                attrs(t)
                    .any(|a| a.name.eq_ignore_ascii_case("type") && a.value == "speculationrules")
            })
            .map(|t| {
                let body = &html[t.at + t.text.len()..];
                let body = &body[..body.find("</script>").expect("closed script")];
                serde_json::from_str(body).expect("speculation rules are JSON")
            })
            .collect()
    }

    /// A multi-page site build asks the browser to PRERENDER a sibling page once the
    /// reader hovers its link or presses it, so the page is ready before the click. Only
    /// same-origin paths without a dot are page links: a feed, a PDF or an image has a dot,
    /// and an in-page anchor, a download or a new-tab link is never a navigation here.
    ///
    /// Nothing else ships it. A single-file page has no sibling pages, and a live preview
    /// must never: there a prerender would make the dev server render every page the
    /// author hovers.
    #[test]
    fn only_a_site_build_prerenders_sibling_pages_on_hover() {
        let ext = ExternalAssets {
            app_css: "a.css",
            katex_css: "k.css",
            app_js: "a.js",
            jslibs_js: "j.js",
        };
        let body = "<main id=\"tali-main\"><p><a href=\"other.html\">x</a></p></main>";
        let site = assemble_html_page(&PageParts {
            body,
            with_site_css: true,
            assets: AssetMode::External(ext),
            ..PageParts::defaults()
        });
        let rules = speculation_rules(&site);
        assert_eq!(rules.len(), 1, "exactly one rule set on a site page");
        assert_eq!(
            rules[0],
            serde_json::json!({
                "prerender": [{
                    "where": { "and": [
                        { "href_matches": "/*" },
                        { "not": { "href_matches": "/*.*" } },
                        { "not": { "selector_matches": "[download], [target=_blank], [href^=\"#\"]" } },
                    ] },
                    "eagerness": "moderate",
                }]
            })
        );
        assert!(rules[0].get("prefetch").is_none(), "prerender only");

        let single_file = assemble_html_page(&PageParts {
            body,
            ..PageParts::defaults()
        });
        assert!(
            speculation_rules(&single_file).is_empty(),
            "single-file build"
        );
        let preview = assemble_html_page(&PageParts {
            mode: OutputMode::Preview,
            body,
            with_site_css: true,
            ..PageParts::defaults()
        });
        assert!(speculation_rules(&preview).is_empty(), "live preview");
    }

    /// `title_with_site_suffix` goes bare on FOUR independent conditions, and two of them are
    /// easy to confuse: `is_home`, and "this page is already titled exactly the site name".
    /// A home page satisfies both at once, so it can only ever witness the first: `is_home`
    /// short-circuits before `title == name` is ever evaluated.
    ///
    /// The second branch was pinned by exactly one thing, `corpus/tech-blog/cv.tmd`, whose
    /// title was the author's own name and therefore the site's. That document was deleted on
    /// 2026-09-11 to follow the live blog, and CLAUDE.md's ordering rule says the witness moves
    /// in the SAME commit rather than after it. This is that move: the branch now has a test
    /// that cannot be deleted by editing a corpus document. Verified load-bearing by mutation
    /// (dropping `|| title == name` from the guard fails the second case and nothing else).
    #[test]
    fn a_page_titled_exactly_the_site_name_stays_bare_even_when_it_is_not_the_home_page() {
        let site = "Andreas Bogossian";
        // The branch a home page can never reach: NOT home, but identically titled.
        assert_eq!(
            title_with_site_suffix(site, site, false),
            site,
            "an inner page titled exactly the site name must not render `Name · Name`"
        );
        // Home is bare for its own reason, and would pass with the branch above deleted.
        assert_eq!(
            title_with_site_suffix(site, site, true),
            site,
            "home is bare"
        );
        assert_eq!(
            title_with_site_suffix("Blog", site, false),
            format!("Blog · {site}"),
            "a distinct inner page names page + site"
        );
        // The two degenerate inputs, so a missing `title:` or an unnamed site cannot emit a
        // dangling separator.
        assert_eq!(title_with_site_suffix("", site, false), "", "empty title");
        assert_eq!(
            title_with_site_suffix("Blog", "", false),
            "Blog",
            "unnamed site adds nothing"
        );
    }

    /// FA16: the one site shell, tested where it lives.
    ///
    /// `a_page_previews_inside_the_chrome_it_builds_inside` (in the dev server) pins that the
    /// build and the preview call THIS function rather than two hand-aligned twins; by
    /// construction it cannot notice a change made inside the shell, because such a change
    /// moves both sides at once. So the shell's own answers are pinned here: the wrapper a
    /// website gets, and the one conditional class left on its content column (`has-toc`).
    /// There were two until 2026-08-20: `tali-wide`, from `page-layout: full`, went with that
    /// key -- no CSS rule had targeted it since the card grid was removed on 2026-08-15, so the
    /// three pages that set it rendered identically without it.
    #[test]
    fn the_site_shell_wraps_a_website_page() {
        let website = SiteCtx {
            navbar_html: "<nav id=\"bar\"></nav>".into(),
            footer_html: "<footer></footer>".into(),
            ..SiteCtx::default()
        };
        let (class, html) = website.layout("<main>C</main>\n", false);
        assert_eq!(class, " class=\"tali-site\"");
        assert!(
            html.starts_with(
                "<nav id=\"bar\"></nav>\n<div class=\"tali-site-main\">\n<main>C</main>"
            ),
            "navbar, then the content column: {html}"
        );
        assert!(
            html.ends_with("<main>C</main>\n</div>\n<footer></footer>\n"),
            "the footer outside the column: {html}"
        );

        // The TOC rail reserves its column through `has-toc`, the only conditional class left.
        let (_, plain) = website.layout("<main>C</main>\n", true);
        assert!(
            plain.contains("class=\"tali-site-main has-toc\""),
            "{plain}"
        );
        // The parser-side half of the `page-layout: full` cut: the shell can no longer be asked
        // for the class at all, so no front matter can put it back.
        assert!(
            !plain.contains("tali-wide"),
            "`tali-wide` was withdrawn with `page-layout:`: {plain}"
        );
    }
}
