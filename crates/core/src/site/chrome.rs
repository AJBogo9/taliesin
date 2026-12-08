//! Site chrome: the navbar, footer and back-to-listing link HTML, plus the bundled
//! social-icon glyphs. Split out of
//! mod.rs; `page_chrome()` there calls these per page (`use super::*` reaches
//! Page/NavItem + the link helpers).

use super::*;

/// Tiny idempotent script that makes the mobile burger keyboard- and
/// screen-reader-operable: it toggles the button's `aria-expanded` and a
/// `.tali-nav-open` class on the `.tali-nav-links` menu (the CSS reveals the menu on
/// that class instead of the old `:checked` selector), and closes the menu on
/// Escape, when a nav link is followed, or on a tap outside it. On a phone that tap lands
/// on the dimmed area site.css draws under the open panel, which belongs to the header, so
/// the listener sits on the header: iOS Safari sends no click to a document listener for a
/// tap on an element without one. The `data-nav-wired` guard makes it safe
/// to re-run when the live preview re-injects the navbar on hot reload.
///
/// It **also carries the page TOC into the panel below 60rem** (2026-09-11). Under that
/// width `#TOC` drops out of its sticky rail, and it used to stack above the article as a
/// 45vh internal scroller — a screenful of navigation between the navbar and the first
/// sentence of every page long enough to earn a TOC. The burger is the control a reader
/// already opens to navigate, so the contents go in there and the article starts at the
/// top of the viewport.
///
/// Three things this deliberately is not:
///
/// - **Not a copy.** The node is MOVED. A second copy would put two `id="TOC"` elements in
///   one document and hand `toc-spy.js` — which collects `#TOC a[href^='#']` — two entries
///   per heading, so a highlight would land on whichever copy it reached first.
/// - **Not one-way.** `matchMedia` is re-consulted on `change`, and the original parent and
///   next sibling are captured up front, so widening the window puts `#TOC` back in its
///   grid track *ahead of the post-nav* rather than appending it after. Restoring by
///   `appendChild` would swap those two on every resize across the breakpoint.
/// - **Not the 2026-08-04 Contents pill.** That was a floating launcher, a pull-up sheet
///   and a drag grip: three new affordances. This adds none — and the standing "do not
///   re-add" from that cut is specifically the bare 42x5 px grip, which has nothing to
///   attach to here.
///
/// Two ordering constraints, both load-bearing. The TOC lookup sits AFTER all three
/// handlers are attached, because most pages (every listing, every short
/// one) have no `#TOC` and a `return` above the wiring would leave all of them with a dead
/// burger button. And it is **deferred to `DOMContentLoaded`**: this script is emitted
/// inside `<header>`, so it runs when the parser reaches it — before `<main>` and the
/// `#TOC` after it exist. Without the wait the lookup found null on every page and the
/// whole relocation was dead code in the build while its string assertions passed. The
/// `else` branch runs it immediately when the document is already parsed, which is the
/// case a chrome re-inject after load would hit.
///
/// The no-JS path needs no branch here — site.css's stacked-block rule is scoped
/// `.tali-site-main.has-toc > #TOC`, so it stops matching on its own once the node moves.
///
/// The wait has a cost the move alone does not cover: until `DOMContentLoaded`, which on
/// a slow phone waits for the deferred scripts to download, the stacked block is laid
/// out and painted above the article, and the move then pulls the article back up. That
/// was a layout shift of 0.23 on a 390px phone (2026-11-13). So the script marks `<html>`
/// with `tali-nav-wired` as soon as it runs, which is before `#TOC` is parsed, and
/// site.css keeps the stacked block out of the flow under that mark. The mark means
/// "this script will place the TOC", so a page with no navbar (a standalone document) or
/// with JS off never gets it, and its stacked block stays.
///
/// Where it runs: the preview inlines it right after the navbar ([`inline_nav_script`], carried
/// in `SiteCtx::nav_script`). A site build ships it inside the shared `app.js`
/// ([`crate::render::site_app_js`]), which defers past parse and runs before
/// `DOMContentLoaded`, so the lookup above still finds `#TOC`. The build keeps only the
/// one-line mark inline (`SiteCtx::bundled_nav`), because the mark has to precede the first
/// paint of the stacked block. The script is idempotent, so it sets the mark again.
pub(crate) const NAV_TOGGLE_SCRIPT: &str = "<script>(function(){var b=document.getElementById('tali-nav-toggle'),m=document.getElementById('tali-nav-links');if(!b||!m||b.dataset.navWired)return;b.dataset.navWired='1';document.documentElement.classList.add('tali-nav-wired');function set(o){b.setAttribute('aria-expanded',o?'true':'false');m.classList.toggle('tali-nav-open',o);}b.addEventListener('click',function(){set(b.getAttribute('aria-expanded')!=='true');});m.addEventListener('click',function(e){if(e.target.closest('a'))set(false);});var h=b.closest('.tali-site-nav');if(h)h.addEventListener('click',function(e){if(b.getAttribute('aria-expanded')==='true'&&!b.contains(e.target)&&!m.contains(e.target))set(false);});document.addEventListener('keydown',function(e){if(e.key==='Escape'&&b.getAttribute('aria-expanded')==='true'){set(false);b.focus();}});var q=window.matchMedia('(max-width: 60rem)');function toc(){var t=document.getElementById('TOC');if(!t)return;var home=t.parentNode,after=t.nextSibling,lab=document.createElement('p');lab.className='tali-nav-toc-label';lab.textContent='On this page';function place(){if(q.matches===(t.parentNode===m))return;if(q.matches){m.appendChild(lab);m.appendChild(t);}else{if(lab.parentNode)lab.parentNode.removeChild(lab);home.insertBefore(t,after);}document.documentElement.classList.toggle('tali-toc-in-nav',q.matches);}place();q.addEventListener('change',place);}if(document.readyState==='loading'){document.addEventListener('DOMContentLoaded',toc);}else{toc();}})();</script>";

/// [`NAV_TOGGLE_SCRIPT`] without its tags, for the shared `app.js`.
pub(crate) fn nav_toggle_js() -> &'static str {
    NAV_TOGGLE_SCRIPT
        .trim_start_matches("<script>")
        .trim_end_matches("</script>")
}

/// The class the nav script and the build's inline mark both set; site.css keys the
/// stacked-TOC rule on it.
pub(crate) const NAV_WIRED_MARK: &str =
    "<script>document.documentElement.classList.add('tali-nav-wired')</script>";

/// Resolve a `_site.yml` asset path (`logo:` and `favicon:`) for a page whose depth prefix
/// is `up`. A project-relative path gets the `../` climb back to the site root; a
/// site-absolute (`/brand.svg`) or external (`https://…`, `//cdn/…`) source is left exactly
/// as written, since prefixing those produces a path that resolves nowhere. Never
/// rewritten to a page's served URL (`blog`, `posts/x/`): this is an image, not a page
/// link, so `resolve_href` is the wrong helper.
///
/// `favicon:` shipped before this guard existed and prefixed unconditionally, so
/// `favicon: /brand.svg` on a nested page emitted `..//brand.svg` and 404'd — which is the
/// one case an author writes a site-absolute path *for*. Both keys name a project asset,
/// so both go through here.
pub(super) fn site_asset_href(src: &str, up: &str) -> String {
    if src.starts_with('/') || src.starts_with("//") || src.contains("://") {
        src.to_string()
    } else {
        format!("{up}{src}")
    }
}

impl Site {
    /// The content of the brand link (`.tali-nav-brand`): the configured `logo:` (a project
    /// `.svg` inline, any other image as an `<img>`), else the escaped brand text.
    ///
    /// **One image slot, no knobs.** The logo *replaces* the wordmark rather than sitting
    /// beside it — a logo file almost always already carries the name, and "both" would
    /// immediately need a second key to turn the text off. Size and position are the
    /// stylesheet's job (`.tali-brand-logo` caps the height against the bar), so a branded
    /// project is one `logo:` line and nothing else.
    ///
    /// `text` names the link either way: it is the visible label without a logo, and the
    /// image's `alt` (or the inline logo's `aria-label`) with one, so the link keeps an
    /// accessible name. A blank/absent project title falls back to `Home` (what the website
    /// brand already prints) rather than shipping `alt=""` on an image that *is* the link.
    fn brand_content(&self, text: &str, up: &str) -> String {
        // A script-bearing scheme is blanked like a markdown image's ([`safe_url`]), which
        // leaves no logo, so the wordmark stands in.
        //
        // [`safe_url`]: crate::render::safe_url
        let Some(src) = self
            .config
            .logo
            .as_deref()
            .map(|v| crate::render::safe_url(v.trim(), true))
            .filter(|v| !v.is_empty())
        else {
            return esc(text);
        };
        let label = match text.trim() {
            "" => "Home",
            t => t,
        };
        if let Some(svg) = self.inline_svg_logo(src, label) {
            return svg;
        }
        format!(
            "<img class=\"tali-brand-logo\" src=\"{}\" alt=\"{}\" />",
            esc(&site_asset_href(src, up)),
            esc(label)
        )
    }

    /// A project `.svg` logo's own markup, renamed for the brand link, or `None` for a logo
    /// that stays an `<img>` (a raster, a remote source, a file the build does not publish).
    ///
    /// **Inline, because an image document cannot see the page's palette.** The page paints
    /// dark from the device's `prefers-color-scheme`, and an `<img>` SVG was meant to follow
    /// with the same query inside it; WebKit answers that query as light inside an image, so
    /// on every iPhone in dark mode the logo painted black on the dark bar (WebKit bug
    /// 199134; Safari 27 lists a fix, which reaches only phones that update). Inline markup
    /// inherits the brand link's `color`, so a logo drawn in `currentColor` takes the page's
    /// ink in both palettes and in every engine, with no palette of its own.
    ///
    /// The XML prolog and anything else before the root `<svg>` is dropped; the root tag
    /// takes `tali-brand-logo` ahead of the author's own class, and `role="img"` with the
    /// site title as its name in place of any the file carried, so the link is named the
    /// same way as with an `<img>`. The rest is the author's file as written, like a raw
    /// HTML block in a page: its `<style>` applies page-wide, and it is trusted like one.
    fn inline_svg_logo(&self, src: &str, label: &str) -> Option<String> {
        let file = self
            .published_asset(src)
            .filter(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("svg")))?;
        let text = std::fs::read_to_string(file).ok()?;
        let root = render::tags(&text).find(|t| t.name.eq_ignore_ascii_case("svg"))?;
        let mut class = String::from("tali-brand-logo");
        let mut attrs = String::new();
        for a in render::attrs(&root) {
            if a.name.eq_ignore_ascii_case("class") {
                for c in a.value.split_whitespace() {
                    class.push(' ');
                    class.push_str(c);
                }
            } else if !["role", "aria-label", "aria-labelledby", "aria-hidden"]
                .iter()
                .any(|n| a.name.eq_ignore_ascii_case(n))
            {
                attrs.push_str(&format!(" {}=\"{}\"", a.name, esc(&a.value)));
            }
        }
        // A self-closing root has no body to carry its close.
        let rest = if root.text.ends_with("/>") {
            "</svg>"
        } else {
            text[root.at + root.text.len()..].trim_end()
        };
        Some(format!(
            "<svg class=\"{}\" role=\"img\" aria-label=\"{}\"{attrs}>{rest}",
            esc(&class),
            esc(label)
        ))
    }

    /// The project file a `_site.yml` asset path (`logo:`, `favicon:`) names, when the build
    /// publishes one there: `None` for an external source and for a path that is no
    /// published file. A root-absolute `/brand.svg` is from the project root, which is where
    /// [`site_asset_href`] points every page at it.
    fn published_asset(&self, v: &str) -> Option<PathBuf> {
        if v.starts_with("//") || v.contains("://") || v.starts_with("data:") {
            return None;
        }
        let path = crate::render::asset_fs_path(v);
        let rel = std::path::Path::new(path.trim_start_matches('/'));
        let reach = crate::includes::Reach::Referenced;
        let below = crate::includes::publishable(&self.root, &self.root, rel, reach).ok()?;
        let file = self.root.join(below);
        file.is_file().then_some(file)
    }

    /// The preview's inline nav-toggle `<script>`.
    pub(super) fn inline_nav_script(&self) -> String {
        NAV_TOGGLE_SCRIPT.to_string()
    }

    /// The site navbar: a brand (site title → home) plus the configured nav
    /// items. `depth` is the current page's path depth so links resolve
    /// relative to it (a post two levels deep prefixes `../../`).
    pub(super) fn navbar_html(&self, current: &Page, depth: usize) -> String {
        let up = "../".repeat(depth);
        let brand_text = self
            .config
            .title
            .clone()
            .unwrap_or_else(|| "Home".to_string());
        let mut s = String::from(
            "<header class=\"tali-site-nav\" data-tali-src=\"_site.yml\"><nav class=\"tali-nav-inner\" aria-label=\"Primary\">",
        );
        s.push_str(&format!(
            "<a class=\"tali-nav-brand\" href=\"{}\">{}</a>",
            page_href(&up, &self.site_home_url()),
            self.brand_content(&brand_text, &up)
        ));
        // A real, focusable button toggles the mobile menu, so keyboard and
        // screen-reader users can open it (the old display:none checkbox + an
        // unfocusable, role-less label was a WCAG 2.1.1 failure). `aria-expanded`
        // reflects open/closed; `aria-controls` points at the menu it reveals. The
        // tiny inline script below wires the click + Escape-to-close; CSS hides the
        // button above 60rem so the desktop bar is unchanged.
        s.push_str(
            "<button type=\"button\" class=\"tali-nav-burger\" id=\"tali-nav-toggle\" \
             aria-label=\"Menu\" aria-expanded=\"false\" aria-controls=\"tali-nav-links\">\
             <span></span><span></span><span></span></button>",
        );
        s.push_str("<div class=\"tali-nav-links\" id=\"tali-nav-links\">");
        for it in &self.config.nav.left {
            s.push_str(&self.nav_link(it, current, &up));
        }
        s.push_str("</div>");
        s.push_str("</nav></header>");
        s
    }

    fn nav_link(&self, it: &NavItem, current: &Page, up: &str) -> String {
        let Some(href) = it.href.as_deref() else {
            return String::new();
        };
        let label = it.text.as_deref().unwrap_or(href);
        let target = resolve_href(href, up);
        // Active when this nav item points at the current page.
        let active = href_matches_page(href, current);
        // `icon:` shorthand renders a bundled SVG; otherwise the (escaped) label.
        let icon = it.icon.as_deref().and_then(social_icon);
        let mut classes = String::from("tali-nav-link");
        if icon.is_some() {
            classes.push_str(" tali-nav-icon");
        }
        if active {
            classes.push_str(" tali-nav-active");
        }
        let aria = if active { " aria-current=\"page\"" } else { "" };
        // `data-label` carries the text so the CSS can reserve the bold (active)
        // width, keeping the navbar from shifting when the active item bolds. An
        // icon link has no text to bold (and for `{ icon, href }` the `label` is the
        // URL), so it gets an empty `data-label` (no width reservation) + an
        // accessible name: its `text:` when written, else the icon name, as the footer does.
        let (data_label, name_attr) = match &icon {
            Some(_) => (
                String::new(),
                format!(
                    " aria-label=\"{}\"",
                    esc(it.text.as_deref().or(it.icon.as_deref()).unwrap_or("link"))
                ),
            ),
            None => (esc(label), String::new()),
        };
        let content = icon.unwrap_or_else(|| esc(label));
        format!(
            "<a class=\"{classes}\"{aria}{name_attr} href=\"{}\" data-label=\"{}\">{}</a>",
            esc(&target),
            data_label,
            content
        )
    }

    /// Resolve every `nav:` / `footer:` `href` in `_site.yml` against the page registry,
    /// the way [`Site::validate_cross_page_links`] resolves the links in a page body.
    ///
    /// **This is the highest-leverage broken link a project can have and it was the only
    /// class no validator saw**: cross-page validation harvests links out of rendered page
    /// *bodies* (`page_link_facts_from_src`), and chrome hrefs never pass through a page
    /// body — `chrome.rs` emits them straight from the config, onto every page. A single
    /// typo shipped site-wide with `--check-only --strict` green.
    ///
    /// The two collection sites are [`Self::nav_link`] and [`Self::footer_html`]'s group
    /// closure, and this walks the same items they render, so it judges what actually
    /// ships: an item with no `href` is skipped (nav drops it, the footer renders a
    /// `<span>`), and a local `.xml` in the FOOTER is skipped when no feed is generated
    /// because the footer drops that too. The navbar has no such drop rule, which is why a
    /// feed link there is reported when `url:` is unset — nothing else would have said so.
    ///
    /// Located to `_site.yml`, which is the file the author has to edit.
    pub fn validate_chrome_links(&self) -> Vec<Warning> {
        let published: std::collections::HashSet<&str> =
            self.pages.iter().map(|p| p.url.as_str()).collect();
        // Feeds are generated, not pages. `feed_hosts` is the same source `atom_feeds`
        // writes from, so this set is exactly what the build emits (empty without `url:`).
        let feeds: std::collections::HashSet<String> = self
            .feed_hosts()
            .into_iter()
            .map(|(_, path, _)| path)
            .collect();

        let nav = self.config.nav.left.iter();
        let footer = self
            .config
            .footer
            .iter()
            .flat_map(|f| f.left.iter().chain(&f.right));

        let mut out = Vec::new();
        for (item, in_footer) in nav.map(|i| (i, false)).chain(footer.map(|i| (i, true))) {
            // No href: nav_link returns "" and footer_html renders a <span>. Nothing links.
            let Some(href) = item.href.as_deref() else {
                continue;
            };
            // Exactly what `resolve_href` passes through untouched — not this site's to
            // resolve, and never fetched (a network probe would make the gate
            // nondeterministic).
            if href.starts_with('#')
                || href.starts_with("//")
                || href.contains("://")
                || href.starts_with("mailto:")
                || href.starts_with("tel:")
            {
                continue;
            }
            // The page a browser requests: fragment and `?query` dropped, as a body link's are
            // (`manual_local_links`). With the query kept, `wip.tmd?v=1` named no file, fell to
            // the raw-file arm, and passed a nav entry to a draft the deploy does not have.
            let path = href.split(['#', '?']).next().unwrap_or(href);
            if path.is_empty() {
                continue;
            }
            // `%XX` decoded, as the browser requests it: `my%20notes.tmd` is `my notes.tmd`.
            let path = crate::render::percent_decode(path);
            // A site-absolute `/about.tmd` and a relative `about.tmd` name the same page:
            // chrome hrefs are written from the site root, and `resolve_href` supplies each
            // page's own `../` climb.
            let rooted = path.strip_prefix('/').unwrap_or(&path);
            let Some(target) = self.link_target_url("index.html", rooted) else {
                continue; // climbs above the root; unresolvable offline, as for body links
            };
            if published.contains(target.as_str()) || feeds.contains(&target) {
                continue;
            }
            // The footer drops a local `.xml` when no feed is generated, so there is no
            // link on the page to be broken.
            if in_footer && target.ends_with(".xml") {
                continue;
            }
            // A raw file the build publishes: the same judgement the body-link resolver makes.
            if self.raw_file_target(&target) == Some(true) {
                continue;
            }
            let where_ = if in_footer { "footer" } else { "nav" };
            out.push(
                Warning::new(format!(
                    "broken {where_} link: `{href}` resolves to `{target}`, which is no page \
                     in this site — and `_site.yml` chrome ships on every page"
                ))
                .severity(Severity::Error)
                .at(Some("_site.yml".to_string()), 1),
            );
        }
        // `logo:` and `favicon:` name project files every page links, and a typo in either
        // shipped a broken brand image or tab icon site-wide under a clean `--strict`. Held
        // to the build's publication rule; a root-absolute `/brand.svg` is from the project
        // root, which is where `site_asset_href` points every page at it.
        let text = std::fs::read_to_string(self.root.join("_site.yml")).unwrap_or_default();
        for (key, value) in [
            ("logo", &self.config.logo),
            ("favicon", &self.config.favicon),
        ] {
            let Some(v) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) else {
                continue;
            };
            if v.starts_with("//") || v.contains("://") || v.starts_with("data:") {
                continue;
            }
            if self.published_asset(v).is_some() {
                continue;
            }
            out.push(
                Warning::new(format!(
                    "`{key}: {v}` names no file the build publishes, and it ships on every page"
                ))
                .severity(Severity::Error)
                .at(
                    Some("_site.yml".to_string()),
                    super::config::key_line(&text, key).unwrap_or(1) as u32,
                ),
            );
        }
        out
    }

    /// The slim site footer. Footer item text is treated as raw HTML (icon SVGs),
    /// per the trusted-source model. A configured local `.xml` link is dropped
    /// (this build generates no RSS feed).
    pub(super) fn footer_html(&self, depth: usize) -> String {
        let Some(footer) = &self.config.footer else {
            return String::new();
        };
        let up = "../".repeat(depth);
        // With `url:` set, the build generates the feed (`blog.xml` etc.), so a local
        // `.xml` footer link is honest and kept; without it, no feed exists so it is dropped.
        let url_set = self.config.url.is_some();
        let group = |items: &[NavItem]| -> String {
            let mut g = String::new();
            for it in items {
                // `icon:` shorthand → a bundled SVG; otherwise the text is raw HTML
                // (the trusted-source model, so an inline `<svg>` still works).
                let (content, aria) = match it.icon.as_deref().and_then(social_icon) {
                    Some(svg) => {
                        let label = it.text.as_deref().or(it.icon.as_deref()).unwrap_or("link");
                        (svg, format!(" aria-label=\"{}\"", esc(label)))
                    }
                    None => (it.text.clone().unwrap_or_default(), String::new()),
                };
                match it.href.as_deref() {
                    // A configured *local* `.xml` link (e.g. `/blog.xml`) is dropped ONLY
                    // when no feed is generated — i.e. `url:` is unset. With `url:` set the
                    // build emits the feed, so the link is honest and kept. An external
                    // `.xml` URL (http/protocol-relative) is left alone — it's some other
                    // resource, not this site's feed.
                    Some(h)
                        if h.ends_with(".xml")
                            && !url_set
                            && !(h.starts_with("http://")
                                || h.starts_with("https://")
                                || h.starts_with("//")) =>
                    {
                        continue;
                    }
                    Some(h) => {
                        g.push_str(&format!(
                            "<a class=\"tali-foot-item\"{aria} href=\"{}\">{content}</a>",
                            esc(&resolve_href(h, &up))
                        ));
                    }
                    None => g.push_str(&format!("<span class=\"tali-foot-item\">{content}</span>")),
                }
            }
            g
        };
        format!(
            "<footer class=\"tali-site-footer\" data-tali-src=\"_site.yml\"><div class=\"tali-foot-inner\">\
             <div class=\"tali-foot-left\">{}</div>\
             <div class=\"tali-foot-right\">{}</div>\
             </div></footer>",
            group(&footer.left),
            group(&footer.right),
        )
    }
}

impl Site {
    /// Where the site brand points: the website's home page.
    ///
    /// A directory-walked website has no required entry file — `corpus/debug/` is four pages named
    /// `sorting`/`leetcode`/`dp`/`custom-view` and nothing else — so a hardcoded
    /// `index.html` was a dead brand link on every page of it. Prefer a real `index.html`
    /// (every other site in the repo has one, and keeps exactly its old behaviour),
    /// otherwise fall back to the first page in the site's own order.
    fn site_home_url(&self) -> String {
        if self.pages.iter().any(|p| p.url == "index.html") {
            return "index.html".to_string();
        }
        self.pages
            .first()
            .map(|p| p.url.clone())
            .unwrap_or_else(|| "index.html".to_string())
    }

    /// The "back to listing" link a website page opens with: returns to the single
    /// listing page this page belongs to (e.g. "← Blog"), or `None` when it belongs to
    /// none or is ambiguously covered by several. It is a BLOCK, the page's first (see
    /// `expand_page`), so it sits in the reading grid's text track above the title and
    /// the preview mounts it like any other block. It used to close the page from the
    /// chrome's post-nav slot, a sibling of the reading grid rather than an item of it,
    /// which left it at the window's edge once the measure moved into that grid.
    pub(super) fn listing_backnav_block(&self, page: &Page) -> Option<Block> {
        let owner = self.listing_owner(page)?;
        let up = "../".repeat(page.url.matches('/').count());
        let id = "tali-backnav";
        // The arrow is decorative (the `<nav>` label carries the direction), so it is
        // hidden from the accessibility tree; a screen reader reads just the title.
        let html = format!(
            "<nav class=\"tali-listing-backnav\" data-block-id=\"{id}\" \
             aria-label=\"Back to listing\"><a class=\"tali-back-link\" href=\"{}\">\
             <span class=\"tali-back-glyph\" aria-hidden=\"true\">\u{2190}</span> {}</a></nav>",
            page_href(&up, &owner.url),
            esc(owner.title.as_deref().unwrap_or_default())
        );
        Some(Block {
            id: id.to_string(),
            sourcepos: String::new(),
            source_file: None,
            html,
            cell: None,
            nested: Vec::new(),
        })
    }
}

/// The bundled social glyphs for the `icon:` shorthand (Bootstrap Icons, inline
/// SVG using `currentColor`), so a footer/nav link is `{ icon: github, href: … }`
/// instead of a raw `<svg>` blob. `None` for an unknown name (the caller falls
/// back to `text`).
pub(super) fn social_icon(name: &str) -> Option<String> {
    let paths = match name.to_ascii_lowercase().as_str() {
        "github" => {
            "<path d=\"M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27s1.36.09 2 .27c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8\"/>"
        }
        "linkedin" => {
            "<path d=\"M0 1.146C0 .513.526 0 1.175 0h13.65C15.474 0 16 .513 16 1.146v13.708c0 .633-.526 1.146-1.175 1.146H1.175C.526 16 0 15.487 0 14.854zm4.943 12.248V6.169H2.542v7.225zm-1.2-8.212c.837 0 1.358-.554 1.358-1.248-.015-.709-.52-1.248-1.342-1.248S2.4 3.226 2.4 3.934c0 .694.521 1.248 1.327 1.248zm4.908 8.212V9.359c0-.216.016-.432.08-.586.173-.431.568-.878 1.232-.878.869 0 1.216.662 1.216 1.634v3.865h2.401V9.25c0-2.22-1.184-3.252-2.764-3.252-1.274 0-1.845.7-2.165 1.193v.025h-.016l.016-.025V6.169h-2.4c.03.678 0 7.225 0 7.225z\"/>"
        }
        "rss" => {
            "<path d=\"M14 1a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H2a1 1 0 0 1-1-1V2a1 1 0 0 1 1-1zM2 0a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V2a2 2 0 0 0-2-2z\"/><path d=\"M5.5 12a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0m-3-8.5a1 1 0 0 1 1-1c5.523 0 10 4.477 10 10a1 1 0 1 1-2 0 8 8 0 0 0-8-8 1 1 0 0 1-1-1m0 4a1 1 0 0 1 1-1 6 6 0 0 1 6 6 1 1 0 1 1-2 0 4 4 0 0 0-4-4 1 1 0 0 1-1-1\"/>"
        }
        _ => return None,
    };
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\" fill=\"currentColor\" viewBox=\"0 0 16 16\" aria-hidden=\"true\">{paths}</svg>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::Site;
    use crate::testutil::TempDir;

    /// A nav link to a file is judged by the rule the build ships files by: one under a
    /// `.`-prefixed folder exists and is never deployed, so the link is dead on every page.
    #[test]
    fn a_nav_link_to_a_file_the_build_never_publishes_is_broken() {
        let root = TempDir::with_files(&[
            (
                "_site.yml",
                "title: B\nnav:\n  left:\n    - { text: CV, href: .private/cv.pdf }\n    - { text: Slides, href: _files/s.pdf }\n",
            ),
            (".private/cv.pdf", "x"),
            ("_files/s.pdf", "y"),
            ("index.tmd", "---\ntitle: H\n---\n\nx\n"),
        ]);
        let ws = Site::discover(&root).validate_chrome_links();
        assert_eq!(ws.len(), 1, "{ws:?}");
        assert!(ws[0].message.contains(".private/cv.pdf"), "{ws:?}");
    }

    /// `logo:` and `favicon:` ship on every page, and nothing checked either names a file:
    /// a typo published a broken brand image (or a missing tab icon) site-wide under a clean
    /// `--strict`. Each is held to the build's publication rule, located at its own
    /// `_site.yml` line. A file in `_images/` ships (it is referenced), and an external URL
    /// is not ours to check.
    #[test]
    fn a_logo_or_favicon_must_name_a_file_the_build_publishes() {
        let root = TempDir::with_files(&[
            (
                "_site.yml",
                "title: B\nlogo: nope-logo.svg\nfavicon: nope-icon.png\n",
            ),
            ("index.tmd", "---\ntitle: H\n---\n\nx\n"),
        ]);
        let ws = Site::discover(&root).validate_chrome_links();
        let got: Vec<(bool, Option<u32>, Severity)> = ws
            .iter()
            .map(|w| (w.message.contains("nope-"), w.line, w.severity))
            .collect();
        assert_eq!(
            got,
            [
                (true, Some(2), Severity::Error),
                (true, Some(3), Severity::Error)
            ],
            "{ws:?}"
        );
        assert!(ws.iter().all(|w| w.file.as_deref() == Some("_site.yml")));

        let root = TempDir::with_files(&[
            (
                "_site.yml",
                "title: B\nlogo: _images/logo.svg\nfavicon: https://cdn.example.com/i.png\n",
            ),
            ("_images/logo.svg", "<svg/>"),
            ("index.tmd", "---\ntitle: H\n---\n\nx\n"),
        ]);
        let ws = Site::discover(&root).validate_chrome_links();
        assert!(ws.is_empty(), "{ws:?}");
    }

    /// Every `href`/`src` the rendered pages carry, decoded, plus every tag carrying an
    /// event-handler attribute, all read through the walker.
    fn links_and_handlers(html: &str) -> (Vec<String>, Vec<String>) {
        let mut links = Vec::new();
        let mut handler = Vec::new();
        for tag in crate::render::tags(html) {
            for a in crate::render::attrs(&tag) {
                if a.name.to_ascii_lowercase().starts_with("on") {
                    handler.push(tag.text.to_string());
                }
                if matches!(a.name, "href" | "src") {
                    links.push(a.value.to_string());
                }
            }
        }
        (links, handler)
    }

    /// Chrome config and file names are author data emitted into attributes on every
    /// page, and each such value is escaped and, for a link, scheme-checked like a markdown
    /// link (`safe_url`). They were interpolated raw: a `"` in a nav or footer href, or in a
    /// page's file name (brand, card, back link, cross-page reference), wrote a live event
    /// handler; `javascript:` in a nav href or `logo:` shipped as written;
    /// `window.TALIESIN_PAGE_URL` broke its script; and a time in `date:` made the Atom feed
    /// unparseable.
    #[test]
    fn chrome_values_and_file_names_are_escaped_and_scheme_checked() {
        let root = TempDir::with_files(&[
            (
                "_site.yml",
                "title: S\nurl: https://ex.com\nfavicon: 'fav\"x.svg'\n\
                     logo: 'javascript:alert(9)'\nnav:\n  left:\n    - text: Evil\n      \
                     href: 'javascript:alert(1)'\n    - text: Quote\n      \
                     href: 'q\"onmouseover=\"alert(2).tmd'\nfooter:\n  right:\n    - text: F\n      \
                     href: 'f\"onfocus=\"alert(3).html'\n",
            ),
            (
                "blog\"&.tmd",
                "---\ntitle: Blog\nlisting:\n  contents: posts\n---\n\nx\n",
            ),
            (
                "posts/a\"b&c.tmd",
                "---\ntitle: Post\ndate: \"2026-01-02T09:30 & <later>\"\n---\n\n\
                     ## One {#sec-one}\n\nBody.\n",
            ),
        ]);
        let site = Site::discover(&root);
        let blog = site.render_page("blog\"&.tmd").expect("the listing page");
        let post = site.render_page("posts/a\"b&c.tmd").expect("the post");
        for (name, html) in [("blog", &blog), ("post", &post)] {
            let (links, handler) = links_and_handlers(html);
            assert!(handler.is_empty(), "{name}: an event handler: {handler:?}");
            assert!(
                !links.iter().any(|l| l.contains("javascript:")),
                "{name}: a script URL shipped: {links:?}"
            );
        }
        let (links, _) = links_and_handlers(&blog);
        for want in [
            "blog%22&",                   // the brand
            "q\"onmouseover=\"alert(2)",  // the nav item, as a (broken) path
            "f\"onfocus=\"alert(3).html", // the footer item
            "posts/a%22b&c",              // the listing card
            "fav\"x.svg",                 // the favicon
        ] {
            assert!(links.iter().any(|l| l == want), "{want} missing: {links:?}");
        }
        let (links, _) = links_and_handlers(&post);
        assert!(
            links.iter().any(|l| l == "../blog%22&"),
            "back link: {links:?}"
        );

        let feeds = site.atom_feeds();
        let (_, xml) = feeds.first().expect("the listing's feed");
        assert!(
            xml.contains("<updated>2026-01-02T09:30 &amp; &lt;later&gt;</updated>"),
            "{xml}"
        );
        assert!(!xml.contains("<later>"), "{xml}");
    }

    /// A page's href is built from its file name, which can hold URL syntax: `#` starts a
    /// fragment, `?` a query, `%` an escape and a space ends nothing but is no URL byte. So
    /// each is percent-encoded wherever a link is built from a file name (the brand, a
    /// listing card, the back link), or
    /// `posts/p#1` links to `posts/p` with a
    /// fragment `1` and the reader gets a 404.
    #[test]
    fn a_file_name_with_url_syntax_is_percent_encoded_in_every_href() {
        let root = TempDir::with_files(&[
            (
                "_site.yml",
                "title: W\nnav:\n  left:\n    - text: X\n      href: https://example.com\n",
            ),
            (
                "the blog.tmd",
                "---\ntitle: Blog\nlisting:\n  contents: posts\n---\n\nx\n",
            ),
            (
                "posts/p#1.tmd",
                "---\ntitle: P\ndate: 2026-01-02\n---\n\n## One {#sec-one}\n\nBody.\n",
            ),
            (
                "posts/q?x 100%.tmd",
                "---\ntitle: Q\ndate: 2026-01-01\n---\n\nQ.\n",
            ),
        ]);
        let site = Site::discover(&root);
        let blog = site.render_page("the blog.tmd").expect("the listing page");
        let (links, _) = links_and_handlers(&blog);
        for want in [
            "posts/p%231",          // a listing card
            "posts/q%3Fx%20100%25", // another
        ] {
            assert!(links.iter().any(|l| l == want), "{want} missing: {links:?}");
        }
        // The brand points at the first page, there being no `index.tmd`.
        let brand = crate::render::tags(&blog)
            .find(|t| crate::render::attr_value(t, "class").as_deref() == Some("tali-nav-brand"))
            .and_then(|t| crate::render::attr_value(&t, "href").map(|h| h.into_owned()));
        assert_eq!(brand.as_deref(), Some("posts/p%231"), "the brand");
        let post = site.render_page("posts/p#1.tmd").expect("the post");
        let (links, _) = links_and_handlers(&post);
        assert!(
            links.iter().any(|l| l == "../the%20blog"),
            "back link: {links:?}"
        );
    }

    #[test]
    fn footer_honors_local_xml_feed_link_when_url_set() {
        let root = TempDir::with_files(&[
            (
                "_site.yml",
                "title: Blog\nurl: https://ex.com\nfooter:\n  right:\n    - { icon: rss, href: blog.xml }\n",
            ),
            ("index.tmd", "---\ntitle: Home\n---\n\nx\n"),
        ]);
        let site = Site::discover(&root);
        let html = site.render_page("index.tmd").unwrap();
        assert!(
            html.contains("href=\"blog.xml\""),
            "feed link honored with url: {html}"
        );
    }

    #[test]
    fn footer_still_drops_local_xml_without_url() {
        let root = TempDir::with_files(&[
            (
                "_site.yml",
                "title: Blog\nfooter:\n  right:\n    - { icon: rss, href: blog.xml }\n",
            ),
            ("index.tmd", "---\ntitle: Home\n---\n\nx\n"),
        ]);
        let site = Site::discover(&root);
        let html = site.render_page("index.tmd").unwrap();
        assert!(
            !html.contains("blog.xml"),
            "no feed generated → link dropped: {html}"
        );
    }

    // --- `logo:` — the brand image (item 74) ---------------------------------------------
    //
    // The website navbar was text-only, so a branded site was impossible. `logo:` reaches
    // the brand link, and that is the only place it lands: one image slot, no size/position
    // sub-keys (`.tali-brand-logo` in site.css owns the sizing).
    //
    // Needle the WHOLE `<a …><img …></a>` construct in these, never a bare `logo`
    // substring: every page inlines the entire CSS + JS payload, so a loose `contains`
    // is satisfied by the stylesheet rule alone and passes on a page that renders no
    // logo at all.

    fn site_with(config: &str) -> String {
        let root = TempDir::with_files(&[
            ("_site.yml", config),
            ("index.tmd", "---\ntitle: Home\n---\n\nx\n"),
        ]);
        let site = Site::discover(&root);
        site.render_page("index.tmd").unwrap()
    }

    #[test]
    fn website_brand_renders_the_configured_logo_inside_the_brand_link() {
        let html = site_with("title: Acme Research\nlogo: brand.png\n");
        assert!(
            html.contains(
                "<a class=\"tali-nav-brand\" href=\"./\">\
                 <img class=\"tali-brand-logo\" src=\"brand.png\" alt=\"Acme Research\" /></a>"
            ),
            "the navbar brand must wrap the configured logo, with the site title as its \
             alt (the link's accessible name):\n{html}"
        );
        // The wordmark is REPLACED, not doubled: a logo file already carries the name, and
        // emitting both would immediately need a second key to turn the text off.
        assert!(
            !html.contains(">Acme Research</a>"),
            "the brand text must not also render beside the logo:\n{html}"
        );
    }

    #[test]
    fn website_brand_falls_back_to_the_title_text_without_a_logo() {
        let html = site_with("title: Acme Research\n");
        assert!(
            html.contains("<a class=\"tali-nav-brand\" href=\"./\">Acme Research</a>"),
            "with no `logo:` the brand stays exactly the escaped title text:\n{html}"
        );
        assert!(
            !html.contains("<img class=\"tali-brand-logo\""),
            "an unconfigured project must emit no brand image at all:\n{html}"
        );
    }

    /// A project `.svg` logo is written into the navbar as markup, not loaded through an
    /// `<img>`: an image document cannot see the page's palette (WebKit answers
    /// `prefers-color-scheme` inside one as light on a dark page), while inline markup draws
    /// `currentColor` in the brand link's ink. The XML prolog goes, the root tag takes the
    /// logo class and the site title as its name, and the author's own `class` stays.
    #[test]
    fn a_project_svg_logo_is_inlined_so_it_takes_the_page_ink() {
        let root = TempDir::with_files(&[
            ("_site.yml", "title: Acme Research\nlogo: brand.svg\n"),
            ("index.tmd", "---\ntitle: Home\n---\n\nx\n"),
            ("posts/deep.tmd", "---\ntitle: Deep\n---\n\ny\n"),
            (
                "brand.svg",
                "<?xml version=\"1.0\"?>\n<!-- exported -->\n<svg \
                 xmlns=\"http://www.w3.org/2000/svg\" class=\"mark\" viewBox=\"0 0 10 10\" \
                 width=\"10\" height=\"10\" role=\"presentation\" aria-label=\"old\">\
                 <path fill=\"currentColor\" d=\"M0 0h10v10z\"/></svg>\n",
            ),
        ]);
        let site = Site::discover(&root);
        let svg = "<svg class=\"tali-brand-logo mark\" role=\"img\" aria-label=\"Acme Research\" \
                   xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\" width=\"10\" \
                   height=\"10\"><path fill=\"currentColor\" d=\"M0 0h10v10z\"/></svg>";
        for rel in ["index.tmd", "posts/deep.tmd"] {
            let html = site.render_page(rel).unwrap();
            assert!(
                html.contains(&format!("\">{svg}</a>")),
                "{rel}: the brand link must hold the logo's own markup, renamed by the site \
                 title:\n{html}"
            );
            assert!(
                !html.contains("<img class=\"tali-brand-logo\"") && !html.contains("<?xml"),
                "{rel}: no image element and no XML prolog in the page:\n{html}"
            );
        }
    }

    /// A directory-walked site has no required entry file, so a site
    /// whose pages are simply named something else got a dead brand link on every page.
    /// `corpus/debug/` is exactly that (`sorting`/`leetcode`/`dp`/`custom-view`, no
    /// `index.tmd`) and every one of its four pages linked "home" to a 404.
    #[test]
    fn the_site_brand_links_to_the_first_page_when_there_is_no_index() {
        let root = TempDir::with_files(&[
            ("_site.yml", "title: Exhibit\n"),
            ("alpha.tmd", "---\ntitle: Alpha\n---\n\nx\n"),
            ("beta.tmd", "---\ntitle: Beta\n---\n\ny\n"),
        ]);
        let site = Site::discover(&root);
        let beta = site.render_page("beta.tmd").unwrap();
        assert!(
            !beta.contains("<a class=\"tali-nav-brand\" href=\"./\">"),
            "no page emits index.html, so the brand must not point at it:\n{beta}"
        );
        assert!(
            beta.contains("<a class=\"tali-nav-brand\" href=\"alpha\">"),
            "the brand points at the first page, the site's actual home:\n{beta}"
        );
    }

    #[test]
    fn a_logo_resolves_relative_to_the_page_depth_but_leaves_an_absolute_src_alone() {
        // Same depth rule `favicon:` uses: a project-relative path is written from the
        // site root, so a nested page has to climb back out or the image 404s in `_site/`.
        let root = TempDir::with_files(&[
            ("_site.yml", "title: Acme\nlogo: brand.png\n"),
            ("index.tmd", "---\ntitle: Home\n---\n\nx\n"),
            ("posts/deep.tmd", "---\ntitle: Deep\n---\n\ny\n"),
        ]);
        let site = Site::discover(&root);
        let deep = site.render_page("posts/deep.tmd").unwrap();
        assert!(
            deep.contains("<img class=\"tali-brand-logo\" src=\"../brand.png\" alt=\"Acme\" />"),
            "a page one level down must climb back to the logo:\n{deep}"
        );
        // A site-absolute or external source is written as the author meant it: prefixing
        // `../` there produces a path that resolves nowhere.
        assert_eq!(site_asset_href("/brand.svg", "../"), "/brand.svg");
        assert_eq!(
            site_asset_href("https://cdn.example/brand.svg", "../"),
            "https://cdn.example/brand.svg"
        );
        assert_eq!(
            site_asset_href("//cdn.example/b.svg", "../"),
            "//cdn.example/b.svg"
        );
    }

    #[test]
    fn a_favicon_resolves_by_depth_but_leaves_a_site_absolute_or_external_one_alone() {
        // Item 77 residual: `favicon:` predates `logo:`'s guard and prefixed
        // unconditionally, so `favicon: /brand.svg` on a nested page emitted
        // `../brand.svg` and 404'd — the author writes a site-absolute path precisely
        // BECAUSE they want one path that works from every depth. Both keys name a
        // project asset, so both resolve the same way.
        let root = TempDir::with_files(&[
            ("_site.yml", "title: Acme\nfavicon: icon.svg\n"),
            ("index.tmd", "---\ntitle: Home\n---\n\nx\n"),
            ("posts/deep.tmd", "---\ntitle: Deep\n---\n\ny\n"),
        ]);
        let site = Site::discover(&root);
        let deep = site.page("posts/deep.tmd").unwrap().clone();
        let home = site.page("index.tmd").unwrap().clone();
        // The project-relative case is unchanged: still climbs out per page depth.
        assert_eq!(site.page_chrome(&home).favicon, "icon.svg");
        assert_eq!(site.page_chrome(&deep).favicon, "../icon.svg");

        for (written, expect_deep) in [
            ("/brand.svg", "/brand.svg"),
            ("https://cdn.example/i.png", "https://cdn.example/i.png"),
            ("//cdn.example/i.png", "//cdn.example/i.png"),
        ] {
            let root = TempDir::with_files(&[
                (
                    "_site.yml",
                    &format!("title: Acme\nfavicon: \"{written}\"\n"),
                ),
                ("index.tmd", "---\ntitle: Home\n---\n\nx\n"),
                ("posts/deep.tmd", "---\ntitle: Deep\n---\n\ny\n"),
            ]);
            let site = Site::discover(&root);
            let deep = site.page("posts/deep.tmd").unwrap().clone();
            assert_eq!(
                site.page_chrome(&deep).favicon,
                expect_deep,
                "`favicon: {written}` must survive a nested page unprefixed"
            );
        }
    }

    #[test]
    fn a_blank_title_still_leaves_the_logo_link_an_accessible_name() {
        // The logo IS the link's content, so `alt=""` would leave a link with no
        // accessible name at all — the failure a decorative empty alt is correct for
        // everywhere else.
        let html = site_with("title: \"  \"\nlogo: brand.png\n");
        assert!(
            html.contains("<img class=\"tali-brand-logo\" src=\"brand.png\" alt=\"Home\" />"),
            "a blank project title must fall back to a real name, never `alt=\"\"`:\n{html}"
        );
        assert!(
            !html.contains("class=\"tali-brand-logo\" src=\"brand.png\" alt=\"\""),
            "a meaningful brand image must never ship an empty alt:\n{html}"
        );
    }

    // --- the page TOC rides in the burger panel at narrow widths (2026-09-11) ----------
    //
    // Below 60rem the on-page TOC used to drop out of the sticky rail and stack ABOVE the
    // article as a 45vh internal scroller, which put a screenful of navigation between the
    // navbar and the first sentence of every page that has one. It now moves INTO the
    // burger panel — the control a reader already opens to navigate — so the article starts
    // at the top of the viewport and the contents are one tap away.
    //
    // This is NOT a rebuild of the mobile Contents pill cut on 2026-08-04: that was a
    // floating launcher plus a pull-up sheet plus a drag grip, all new chrome. This adds no
    // affordance at all, and the one standing "do not re-add" (the bare 42x5 px grip) has
    // nothing to attach to here.

    #[test]
    fn the_page_toc_moves_into_the_burger_panel_where_the_rail_cannot_fit() {
        let js = NAV_TOGGLE_SCRIPT;
        // Gated on the SAME width at which the rail collapses (site.css's `has-toc` block).
        // A narrower gate would strand the stacked block in the gap between the two; a wider
        // one would steal the TOC off the desktop rail.
        assert!(
            js.contains("matchMedia('(max-width: 60rem)')"),
            "the relocation is not gated on the width where the rail collapses:\n{js}"
        );
        assert!(
            js.contains("getElementById('TOC')"),
            "the script never reaches for the page TOC:\n{js}"
        );
        // MOVED, never copied. A second copy would put two `id=\"TOC\"` nodes in one document
        // and hand `toc-spy.js` (which collects `#TOC a[href^='#']`) two entries per heading,
        // so every scrollspy highlight would land on whichever copy it happened to reach.
        assert!(
            !js.contains("cloneNode"),
            "the TOC is being copied, which duplicates id=\"TOC\" and doubles every \
             scrollspy entry:\n{js}"
        );
        // The desktop rail must come back on the way up. `#TOC` is a grid TRACK CHILD of
        // `.tali-site-main` with a following sibling (the back-to-listing nav), so restoring
        // it by appending would re-order those two; the original next sibling is captured up
        // front and the node goes back in front of it.
        assert!(
            js.contains("nextSibling"),
            "nothing records where the TOC came from, so widening the window cannot put it \
             back in its grid track ahead of the post-nav:\n{js}"
        );
        assert!(
            js.contains("addEventListener('change'"),
            "the placement is decided once at load, so a rotate or a window resize across \
             60rem leaves the TOC on the wrong side:\n{js}"
        );
    }

    #[test]
    fn the_relocated_toc_is_labelled_as_a_different_kind_of_navigation() {
        // The panel now holds two things a reader navigates with, and they are not the same
        // kind: the site links leave the page, the TOC jumps within it. Unlabelled, the
        // headings read as a second helping of site links. The label is a VISIBLE seam
        // only — assistive tech already hears the group as "Table of contents" from
        // `#TOC`'s own `aria-label`, which is why this is a `<p>` and not a heading (a
        // heading would drop a navbar element into the page's heading outline).
        //
        // It is created here rather than server-rendered because it must not exist at
        // desktop widths, where the TOC goes back to its rail and a stray "On this page"
        // would be left sitting in the navbar.
        let js = NAV_TOGGLE_SCRIPT;
        assert!(
            js.contains("On this page"),
            "the TOC joins the site links with nothing separating the two kinds of \
             navigation:\n{js}"
        );
        assert!(
            js.contains("tali-nav-toc-label"),
            "the label carries no class, so site.css cannot draw the seam between the site \
             links and the contents:\n{js}"
        );
        // The label is the panel's own furniture, so it leaves when the TOC does. Without
        // this, widening the window strands it in the navbar above a TOC that has gone back
        // to the rail.
        assert!(
            js.contains("removeChild(lab)"),
            "the label is never taken back out, so it survives in the panel after the TOC \
             returns to its desktop rail:\n{js}"
        );
    }

    #[test]
    fn moving_the_toc_withdraws_the_skip_link_that_pointed_at_it() {
        // `page.rs` emits a second skip link, "Skip to table of contents", because the TOC
        // is rendered AFTER the reading column and so lands around tab stop 56 of 62 — a
        // keyboard user would have to traverse the whole article to reach a list of links
        // that never left the screen.
        //
        // Both halves of that reasoning die when the TOC moves into the panel, and one of
        // them dies dangerously: the link now points INTO A CLOSED `display: none` menu, so
        // activating it focuses nothing. (The other half is merely obsolete — in the panel
        // the TOC sits a couple of stops after the burger, which is what the link existed to
        // shortcut.)
        //
        // The gate is the CLASS, not a media query, and that distinction is the test: with
        // JS off the TOC never moves, stays stacked above the article, and is still late in
        // the tab order — so the link must survive exactly there.
        let js = NAV_TOGGLE_SCRIPT;
        assert!(
            js.contains("documentElement.classList.toggle('tali-toc-in-nav'"),
            "nothing marks the document while the TOC is in the panel, so the skip link \
             cannot be withdrawn only in the case where its target is hidden:\n{js}"
        );
        // Toggled with the SAME predicate that decides the move, so the mark can never
        // disagree with where the node actually is.
        assert!(
            js.contains("toggle('tali-toc-in-nav',q.matches)"),
            "the mark is set independently of the move, so the two can drift out of \
             agreement:\n{js}"
        );
    }

    #[test]
    fn the_toc_lookup_waits_for_a_parsed_document() {
        // Caught in a browser, not by a unit test: the burger was appearing at the new
        // width but the TOC never moved. This script is emitted INSIDE `<header>`, by
        // `navbar_html`, and runs the moment the parser reaches it — at which point `<main>`
        // and the `#TOC` that follows it do not exist yet. `getElementById('TOC')` returned
        // null on every page, so the relocation was dead code in the shipped build while
        // every string assertion about it passed.
        //
        // The button and the menu are exempt because they PRECEDE the script in the same
        // header; only the TOC lives further down the document.
        let js = NAV_TOGGLE_SCRIPT;
        assert!(
            js.contains("readyState"),
            "the TOC lookup runs at parse time, before `#TOC` exists further down the \
             document, so it always finds null:\n{js}"
        );
        assert!(
            js.contains("DOMContentLoaded"),
            "nothing re-runs the lookup once the document is parsed:\n{js}"
        );
        // `readyState` alone is not the fix: the script must still run immediately when the
        // document is ALREADY parsed, which is the case the live preview hits when it
        // re-injects chrome after load.
        assert!(
            js.contains("else{toc();}"),
            "the lookup only ever runs from the DOMContentLoaded branch, so a script \
             evaluated after parsing (a hot-reload re-inject) never places the TOC:\n{js}"
        );
    }

    #[test]
    fn the_page_is_marked_before_the_toc_is_parsed() {
        // site.css keeps the stacked TOC out of the flow under `tali-nav-wired`, so the
        // mark has to exist before `#TOC` is first laid out. Set inside `toc()`, which waits
        // for DOMContentLoaded, it would arrive with the move and the article would still
        // jump (CLS 0.23 on a 390px phone, 2026-11-13). Set ahead of the wiring guard, it
        // would mark a page whose burger is missing, and the TOC there would never be
        // placed anywhere.
        let js = NAV_TOGGLE_SCRIPT;
        let mark = js
            .find("documentElement.classList.add('tali-nav-wired')")
            .expect("the script never marks the page, so the stacked TOC is painted first");
        let guard = js.find("b.dataset.navWired='1'").expect("no wiring guard");
        let toc = js.find("function toc()").expect("no toc()");
        assert!(
            guard < mark && mark < toc,
            "the mark is set outside the synchronous wiring, between the guard and toc():\n{js}"
        );
    }

    #[test]
    fn a_page_without_a_toc_still_wires_the_burger() {
        // The TOC block must not be reachable before the burger's own handlers are attached:
        // most pages (every listing, every short one) have no `#TOC` at all,
        // and an early return placed above the wiring would leave those pages with a burger
        // button that does nothing.
        let js = NAV_TOGGLE_SCRIPT;
        let toc_at = js.find("getElementById('TOC')").expect("no TOC lookup");
        for handler in [
            "b.addEventListener('click'",
            "m.addEventListener('click'",
            "document.addEventListener('keydown'",
        ] {
            let at = js
                .find(handler)
                .unwrap_or_else(|| panic!("nav script lost its {handler} handler:\n{js}"));
            assert!(
                at < toc_at,
                "`{handler}` is wired AFTER the TOC lookup, so a page with no TOC can lose \
                 its burger to an early return:\n{js}"
            );
        }
    }

    /// A `_site.yml` href is emitted on EVERY page, so a broken one is the highest-leverage
    /// broken link a project can have — and it was the only link class no validator saw,
    /// because cross-page validation harvests links from rendered page bodies.
    #[test]
    fn a_broken_nav_or_footer_href_is_reported() {
        let root = TempDir::with_files(&[
            (
                "_site.yml",
                "title: Site\nnav:\n  left:\n    - { text: Gone, href: missing.tmd }\n\
                     footer:\n  right:\n    - { text: Nope, href: nope.tmd }\n",
            ),
            ("index.tmd", "---\ntitle: Home\n---\n\nx\n"),
        ]);
        let site = Site::discover(&root);
        let ws = site.validate_chrome_links();
        let joined = ws
            .iter()
            .map(|w| w.message.clone())
            .collect::<Vec<_>>()
            .join(" | ");

        assert!(joined.contains("missing.tmd"), "nav href: {joined}");
        assert!(joined.contains("nope.tmd"), "footer href: {joined}");
        assert_eq!(ws.len(), 2, "one per broken href: {joined}");
        assert!(
            ws.iter().all(|w| w.file.as_deref() == Some("_site.yml")),
            "located to the file the author must edit: {ws:?}"
        );
    }

    /// The three ways a chrome href is legitimately not a page. Each of these shipped in a
    /// real `_site.yml` before the validator existed, so each is a false positive the
    /// validator would otherwise invent.
    #[test]
    fn a_working_nav_or_footer_href_is_not_reported() {
        let root = TempDir::with_files(&[
            (
                "_site.yml",
                "title: Site\nurl: https://ex.com\n\
                     nav:\n  left:\n    - { text: About, href: about.tmd }\n\
                     \x20   - { text: Code, href: \"https://github.com/x/y\" }\n\
                     \x20   - { text: Mail, href: \"mailto:a@b.c\" }\n\
                     \x20   - { text: Top, href: \"#top\" }\n\
                     \x20   - { text: Data, href: data.csv }\n\
                     \x20   - { text: NoHref }\n",
            ),
            ("index.tmd", "---\ntitle: Home\n---\n\nx\n"),
            ("about.tmd", "---\ntitle: About\n---\n\nx\n"),
            ("data.csv", "a,b\n"),
        ]);
        let site = Site::discover(&root);
        let ws = site.validate_chrome_links();
        assert!(
            ws.is_empty(),
            "a real page, an absolute URL, a mailto, a bare fragment, a raw asset on disk \
             and an href-less item are all fine: {ws:?}"
        );
    }

    /// Feeds are generated, not pages, so a feed link resolves against what the build
    /// emits. With no `url:` no feed is written at all — and the navbar, unlike the
    /// footer, has no drop rule, so it ships a link to a file that will not exist.
    #[test]
    fn a_feed_href_is_judged_against_the_feeds_the_build_writes() {
        let files = |cfg: &str| {
            vec![
                ("_site.yml".to_string(), cfg.to_string()),
                (
                    "index.tmd".to_string(),
                    "---\ntitle: Home\nlisting:\n  contents: posts\n  feed: true\n---\n\nx\n"
                        .to_string(),
                ),
                (
                    "posts/a.tmd".to_string(),
                    "---\ntitle: A\ndate: 2026-01-01\n---\n\nx\n".to_string(),
                ),
            ]
        };
        fn borrow(v: &[(String, String)]) -> Vec<(&str, &str)> {
            v.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect()
        }

        let with_url = files(
            "title: Blog\nurl: https://ex.com\nnav:\n  left:\n    - { text: RSS, href: index.xml }\n",
        );
        let root = TempDir::with_files(&borrow(&with_url));
        let ws = Site::discover(&root).validate_chrome_links();
        assert!(ws.is_empty(), "the build writes index.xml: {ws:?}");

        let no_url = files("title: Blog\nnav:\n  left:\n    - { text: RSS, href: index.xml }\n");
        let root = TempDir::with_files(&borrow(&no_url));
        let ws = Site::discover(&root).validate_chrome_links();
        assert_eq!(
            ws.len(),
            1,
            "without `url:` no feed is written, so the nav link 404s: {ws:?}"
        );

        // The footer DROPS a local `.xml` when no feed is generated, so there is nothing
        // to report there — flagging it would name a link the page does not carry.
        let footer =
            files("title: Blog\nfooter:\n  right:\n    - { icon: rss, href: index.xml }\n");
        let root = TempDir::with_files(&borrow(&footer));
        let ws = Site::discover(&root).validate_chrome_links();
        assert!(
            ws.is_empty(),
            "the footer drops it, so it is not broken: {ws:?}"
        );
    }
}
