//! Link rewriting + cross-file link validation: map `.tmd` hrefs to the URL their page is
//! served at, resolve depth-relative hrefs, and the manual-local-link scan used by
//! cross-page validation. `rewrite_tmd_links` is the public entry the dev server applies to
//! each page's body. `use super::*` reaches Page/Block/esc.

use super::*;

/// Map a source rel-path to its built `.html` file (`x.tmd` → `x.html`); a non-source
/// path round-trips unchanged. A file path, not an href: a link names [`served_path`].
pub(super) fn tmd_to_html(rel: &str) -> String {
    match crate::ext::strip_source_ext(rel) {
        Some(stem) => format!("{stem}.html"),
        None => rel.to_string(),
    }
}

/// The URL path a host serves the page file `url` at: an index page at its directory
/// (`posts/x/index.html` → `posts/x/`, the root's at the empty path) and any other page at its name
/// without `.html` (`blog.html` → `blog`). Anything else is unchanged. Cloudflare Pages
/// answers the written name with a 308 to this form, so every link between pages names it.
///
/// Only the whole FILE NAME is an index page. As a bare suffix strip this ate the name of
/// any page whose stem merely ends in "index": `search-index.html` published
/// `https://site/search-` into `<loc>`, `og:url` and the Atom `<id>`/`<link>` alike, so
/// every machine consumer followed a 404 while `--check-only` stayed green.
pub(crate) fn served_path(url: &str) -> &str {
    url.strip_suffix("index.html")
        .filter(|p| p.is_empty() || p.ends_with('/'))
        .or_else(|| url.strip_suffix(".html"))
        .unwrap_or(url)
}

/// `{up}{path}`, or `./` when both are empty: an empty href names the page it sits on, and
/// the link means the index of that page's directory.
fn in_dir(up: &str, path: &str) -> String {
    if up.is_empty() && path.is_empty() {
        "./".to_string()
    } else {
        format!("{up}{path}")
    }
}

/// The attribute value of a link to the page at `url` from a page `up` levels deep (`../`
/// per level): the [`served_path`] of the page's file, percent-encoded
/// ([`super::feed::percent_encode_path`]) before it is escaped, or a `#`, `?`, `%` or space
/// in the name would end the path (`posts/p#1` links to `posts/p`). The one builder of
/// a link to a page by its url: the brand, a listing card, the back link and a cross-page
/// reference all call it.
pub(super) fn page_href(up: &str, url: &str) -> String {
    let path = esc(&super::feed::percent_encode_path(served_path(url)));
    in_dir(up, &path)
}

/// Resolve a config/author href for emission from a page at `up` depth: leave
/// external/absolute/anchor links alone, map an intra-site `.tmd` to the URL its page is
/// served at, and prefix in-tree relative links with the page's `../` depth. A
/// script-bearing scheme (`javascript:`) is blanked first, exactly as a markdown link's is
/// ([`safe_url`]): these are `_site.yml` values emitted onto every page. The result is a
/// URL, not markup; the caller escapes it into its attribute.
///
/// [`safe_url`]: crate::render::safe_url
pub(super) fn resolve_href(href: &str, up: &str) -> String {
    let href = crate::render::safe_url(href, false);
    if href.is_empty()
        || href.starts_with('#')
        || href.starts_with("//")
        || href.contains("://")
        || href.starts_with("mailto:")
        || href.starts_with("tel:")
    {
        return href.to_string();
    }
    // Site-absolute (`/blog.tmd` → `/blog`): no depth prefix.
    if href.starts_with('/') {
        return tmd_href(href);
    }
    // Relative: prefixed with the page's depth.
    served_href(up, href)
}

/// `.tmd` → the URL its page is served at, on an href, preserving any `?query` and
/// `#fragment` (`posts/x/index.tmd#sec` → `posts/x/#sec`).
///
/// **Both suffixes, not just the fragment.** A `post.tmd?v=2` failed `strip_source_ext`,
/// so the href round-tripped unrewritten — and a surviving `.tmd` href is what drives the
/// build's `deploy_referenced_sources` to copy the raw markdown into the deploy (it ships
/// any referenced file the mirror left out). With a `draft: true` target that published the
/// unpublished source, under a green `--check-only --strict`, because `manual_local_links`
/// strips the query before resolving and so saw a link that was fine. `href_matches_page`
/// already split on both characters for the same reason.
pub(super) fn tmd_href(href: &str) -> String {
    served_href("", href)
}

/// [`tmd_href`] prefixed with `up`. A path that names no source file is kept as written:
/// the author chose it.
fn served_href(up: &str, href: &str) -> String {
    let (path, suffix) = match href.find(['#', '?']) {
        Some(i) => (&href[..i], &href[i..]),
        None => (href, ""),
    };
    match crate::ext::strip_source_ext(path) {
        Some(_) => format!("{}{suffix}", in_dir(up, served_path(&tmd_to_html(path)))),
        None => format!("{up}{href}"),
    }
}

/// Whether a navbar `href` points at `page` (so the item renders active).
///
/// A nav href may carry a `#fragment` or `?query` (an in-page anchor, a cache-bust);
/// the active page is decided by the path alone, so both are stripped before matching
/// (otherwise `tmd_to_html` can't map the `.tmd` and the highlight is silently lost).
pub(super) fn href_matches_page(href: &str, page: &Page) -> bool {
    let h = href.trim_start_matches('/');
    let h = h.split(['#', '?']).next().unwrap_or(h);
    let target = tmd_to_html(h);
    target == page.url || h == page.rel
}

/// Rewrite every intra-site `.tmd` link in rendered HTML to the URL its page is served at,
/// preserving the author's relative/absolute prefix and `#fragment`. External
/// links, data URIs, and non-`.tmd` paths are untouched.
///
/// Only inside an element tag ([`crate::render::rewrite_attr_in_tags`]). This walked the
/// raw string until 2026-08-17, so an inline code span showing `<a href="other.tmd">`
/// published as `other.html`: the page told the reader something they did not write. The
/// two things that kept it from being noticed were accidents of other passes (syntect
/// escapes the quotes in a highlighted fence, smart punctuation curls them in prose), not
/// a rule anyone had stated.
///
/// It still spelled the attribute as a `href="` needle until 2026-08-26, so a hand-written
/// `<a href='other.tmd'>` or `<a href=other.tmd>` was left alone — and a surviving `.tmd`
/// href is what drives the build's `deploy_referenced_sources` to copy that page's raw
/// markdown into the deploy. Reproduced end to end: the link served the author's source,
/// front matter and all, under a green `--check-only`.
pub fn rewrite_tmd_links(html: &str) -> String {
    crate::render::rewrite_attr_in_tags(html, "href", rewrite_one_href)
}

/// Rewrite every relative URL in a finished page that lives at the SITE ROOT to its
/// root-absolute form (`blog` → `/blog`). At the root the two name the same
/// file; the difference is the page a host serves for an unknown nested path, where the
/// browser resolves a relative URL against the directory the reader mistyped.
///
/// For the author's own `404.html` only ([`Site::page_html_external`]): every other
/// page keeps relative URLs, which assume nothing about where the site is deployed. It
/// makes the same root-deploy assumption as the generated 404 ([`Site::not_found_doc`]).
pub(super) fn root_absolute_urls(html: &str) -> String {
    // The one list of URL attributes, and the one reading of a `srcset` candidate list
    // (`a.avif 1x, b.avif 2x`), which also keeps a `data:` URI's own commas inside it.
    let mut html = html.to_string();
    for name in crate::render::URL_ATTRS {
        html = crate::render::rewrite_attr_in_tags(&html, name, |v| {
            if !name.eq_ignore_ascii_case("srcset") {
                return root_absolute(v);
            }
            crate::render::srcset_candidates(v)
                .into_iter()
                .map(|(url, descriptor)| match descriptor {
                    "" => root_absolute(url),
                    d => format!("{} {d}", root_absolute(url)),
                })
                .collect::<Vec<_>>()
                .join(", ")
        });
    }
    html
}

fn root_absolute(v: &str) -> String {
    if v.starts_with('/') || v.starts_with('?') || is_external_or_special(v) || has_scheme(v) {
        v.to_string()
    } else {
        format!("/{}", v.trim_start_matches("./"))
    }
}

/// Whether `v` opens with a URL scheme (`javascript:`, `sms:`, `about:`), read the way a
/// browser reads one: letters, digits, `+`, `.` or `-` up to a `:` that comes before any
/// `/`, `?` or `#`. [`is_external_or_special`] lists only the schemes the other rewriters
/// meet; prefixing an unlisted one with `/` would turn it into a path.
fn has_scheme(v: &str) -> bool {
    let end = v.find(['/', '?', '#']).unwrap_or(v.len());
    v[..end].split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    })
}

/// Whether a link value must be left untouched by the site rewriters: an in-page anchor
/// (`#`), protocol-relative (`//`), absolute-scheme (`://`), or a non-http special scheme
/// (`data:`/`mailto:`/`tel:`/`vscode:`). Shared by every URL rewriter in the site pipeline
/// so they can't silently diverge when a new scheme is added.
pub(super) fn is_external_or_special(val: &str) -> bool {
    val.starts_with('#')
        || val.starts_with("//")
        || val.contains("://")
        || val.starts_with("data:")
        || val.starts_with("mailto:")
        || val.starts_with("tel:")
        || val.starts_with("vscode:")
}

pub(super) fn rewrite_one_href(val: &str) -> String {
    // Only touch in-site links (skip external/anchor/data); rewrite the `.tmd`
    // path component, keeping prefix + fragment intact.
    if is_external_or_special(val) {
        return val.to_string();
    }
    // `.tmd`→served URL on the path component, fragment preserved (a non-`.tmd` path
    // round-trips unchanged).
    tmd_href(val)
}

/// Whether a block's *leading element* carries the id `id` (so a `::: {#x}` placeholder
/// matches, but a code sample or prose that merely contains the text `id="x"` in its body
/// does not). Read through the one tag walker: `id` is an attribute NAME, so the
/// `data-block-id` every block carries is not one, the value is read in any quoting and
/// decoded, and a comment before the element is not its leading tag.
pub(super) fn block_tag_has_id(html: &str, id: &str) -> bool {
    crate::render::tags(html)
        .next()
        .and_then(|tag| crate::render::attr_value(&tag, "id"))
        .is_some_and(|value| value == id)
}

/// Resolve `target` (a path relative to the file at `from_rel`) to a site-root-
/// relative path: e.g. (`posts/em/index.tmd`, `thumbnail.webp`) → `posts/em/thumbnail.webp`.
pub(super) fn join_rel(from_rel: &str, target: &str) -> String {
    if target.starts_with('/') {
        return target.trim_start_matches('/').to_string();
    }
    let dir = match from_rel.rsplit_once('/') {
        Some((d, _)) => d,
        None => "",
    };
    let mut parts: Vec<&str> = if dir.is_empty() {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// Like [`join_rel`] but returns `None` when `target` climbs *above* the file's directory
/// (`../` past the site root). A root-escaping link points at a sibling project the
/// single-site registry can't see, so the cross-page link checker skips it rather than
/// false-flag a legitimate cross-project link.
pub(super) fn join_rel_in_root(from_rel: &str, target: &str) -> Option<String> {
    if target.starts_with('/') {
        return Some(target.trim_start_matches('/').to_string());
    }
    let dir = from_rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let mut parts: Vec<&str> = if dir.is_empty() {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?; // None when the link climbs above the site root
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

/// `.html`→source-extension candidates on a url path (`x.html` → `x.tmd`, one per
/// [`crate::ext::ACCEPTED_SOURCE_EXTS`]), so the checker can test whether a link target is
/// backed by a source file on disk, in any accepted spelling. A non-`.html` path yields no
/// candidates (there is nothing to probe).
pub(super) fn html_to_tmd(url: &str) -> Vec<String> {
    match url.strip_suffix(".html") {
        Some(stem) => crate::ext::ACCEPTED_SOURCE_EXTS
            .iter()
            .map(|ext| format!("{stem}.{ext}"))
            .collect(),
        None => Vec::new(),
    }
}

/// Every `id` attribute value in a block's HTML, added to `out` (the page's anchor set for
/// the cross-page link check). Read through the one walker, like every other consumer of
/// finished HTML: the needle this used to scan for also matched `data-block-id="…"`, so
/// every block's content hash was registered as a linkable anchor, and it matched inside
/// prose and code samples that merely showed the attribute.
pub(super) fn collect_html_ids(html: &str, out: &mut std::collections::HashSet<String>) {
    out.extend(crate::render::attr_values(html, "id").map(std::borrow::Cow::into_owned));
}

/// Manual relative `<a href>` links in a block's HTML, as `(path, Option<fragment>)`.
/// External (`http(s)://`, `//`, `mailto:`, `tel:`), data-URI, empty, bare in-page
/// `#frag`, and cross-reference (`tali-xref`) links are skipped — the cross-page checker
/// only resolves intra-site file links (anchors handled per target page). The path keeps
/// its authored form (`other.tmd`, `../sec/page.html`); the fragment is split off.
pub(super) fn manual_local_links(html: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    for tag in crate::render::tags(html) {
        if !tag.name.eq_ignore_ascii_case("a") || tag.text.contains("tali-xref") {
            continue; // not a link, or a cross-reference validated separately
        }
        let Some(val) = crate::render::attr_value(&tag, "href") else {
            continue;
        };
        // Skip external / non-file / bare-anchor links.
        if val.is_empty() || is_external_or_special(&val) {
            continue;
        }
        let (path, frag) = match val.split_once('#') {
            Some((p, f)) => (p, Some(f)),
            None => (&*val, None),
        };
        // Strip a `?query` so a cache-busting / signed link (`page.tmd?v=2`) still
        // resolves to its page instead of false-flagging — mirrors the single-doc
        // checker (`diagnostics::validate_local_links`).
        let path = &path[..path.find('?').unwrap_or(path.len())];
        if !path.is_empty() {
            // `%XX` decoded: the file the browser requests (`my%20notes.tmd` is the page
            // `my notes.tmd`). The fragment stays as written; the anchor check tries both.
            out.push((
                crate::render::percent_decode(path),
                frag.map(str::to_string),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn served_path_drops_html_and_index() {
        assert_eq!(served_path("index.html"), "");
        assert_eq!(served_path("posts/x/index.html"), "posts/x/");
        assert_eq!(served_path("blog.html"), "blog");
        assert_eq!(served_path("search-index.html"), "search-index");
        assert_eq!(served_path("style.css"), "style.css");
    }

    #[test]
    fn a_page_href_names_the_served_url_at_every_depth() {
        assert_eq!(page_href("", "blog.html"), "blog");
        assert_eq!(page_href("../../", "index.html"), "../../");
        assert_eq!(page_href("", "index.html"), "./");
        assert_eq!(page_href("../../", "posts/y/index.html"), "../../posts/y/");
    }

    #[test]
    fn an_author_tmd_link_is_rewritten_to_the_served_url() {
        assert_eq!(tmd_href("posts/x/index.tmd#sec"), "posts/x/#sec");
        assert_eq!(resolve_href("/blog.tmd", "../"), "/blog");
    }

    /// A link to the index of the directory it sits in is `./`, never the empty href: with
    /// the path empty, `index.tmd#sec` would name a section of the page the link is on.
    #[test]
    fn a_link_to_its_own_directory_index_is_dot_slash() {
        assert_eq!(tmd_href("index.tmd#sec"), "./#sec");
        assert_eq!(resolve_href("index.tmd", ""), "./");
        assert_eq!(resolve_href("index.tmd", "../"), "../");
        assert_eq!(resolve_href("/index.tmd", "../"), "/");
    }

    #[test]
    fn tmd_urls_map_to_html_and_the_retired_ext_is_not_a_source_link() {
        assert_eq!(tmd_to_html("blog.tmd"), "blog.html");
        assert_eq!(tmd_to_html("index.tmd"), "index.html");
        assert_eq!(
            tmd_to_html("posts/intro/index.tmd"),
            "posts/intro/index.html"
        );
        assert_eq!(tmd_to_html("style.css"), "style.css");
        // `.qmd` is no longer an accepted source extension: it round-trips unchanged,
        // it does NOT map to `.html`.
        assert_eq!(tmd_to_html("blog.qmd"), "blog.qmd");
        assert_eq!(
            tmd_to_html("posts/em-algorithm/index.qmd"),
            "posts/em-algorithm/index.qmd"
        );
    }

    #[test]
    fn link_rewrite_preserves_prefix_and_fragment() {
        let html = r##"<a href="blog.tmd">b</a> <a href="../KL-divergence/index.tmd#sec-x">k</a> <a href="/projects.tmd">p</a> <a href="talk.qmd">t</a> <a href="https://x.com/a.qmd">ext</a> <a href="#local">l</a>"##;
        let out = rewrite_tmd_links(html);
        assert!(out.contains("href=\"blog\""));
        assert!(out.contains("href=\"../KL-divergence/#sec-x\""));
        assert!(out.contains("href=\"/projects\""));
        assert!(
            out.contains("href=\"talk.qmd\""),
            "a .qmd href is no longer a source link: it must NOT rewrite to .html"
        );
        assert!(
            out.contains("href=\"https://x.com/a.qmd\""),
            "external untouched"
        );
        assert!(out.contains("href=\"#local\""), "anchor untouched");
    }

    /// A code sample showing an href is text the reader is meant to read verbatim.
    ///
    /// **The defect (Fable audit FA12).** The rewrite was a raw `find("href=\"")` over
    /// finished page HTML with no tag-versus-text state, so an inline code span containing
    /// `<a href="other.tmd">` displayed as `other.html` in the built page. What kept it off
    /// most pages was two accidents rather than a rule: syntect escapes the quotes inside a
    /// highlighted fence, and smart punctuation curls them in prose.
    #[test]
    fn an_href_shown_inside_code_is_not_rewritten() {
        // Exactly what the escaper emits for an inline code span: `<`/`>` escaped, `"` not.
        let html = r##"<p>Write <code>&lt;a href="other.tmd"&gt;</code> and get <a href="other.tmd">o</a>.</p>"##;
        let out = rewrite_tmd_links(html);
        assert!(
            out.contains(r##"<code>&lt;a href="other.tmd"&gt;</code>"##),
            "the displayed sample must survive verbatim: {out}"
        );
        assert!(
            out.contains(r##"<a href="other">"##),
            "the real link must still rewrite: {out}"
        );
    }

    /// Nor must the author's choice of quotes.
    ///
    /// The rewrite spelled the attribute as a `href="` needle until 2026-08-26, so a
    /// hand-written `<a href='other.tmd'>` or `<a href=other.tmd>` kept its `.tmd` href —
    /// and a surviving `.tmd` href is exactly what drives `deploy_referenced_sources` to
    /// copy that page's raw markdown into the deploy. Reproduced end to end against the
    /// release binary: the built site served `other.tmd`, front matter and all, and the
    /// link went to the source instead of the page, under a green `--check-only`.
    #[test]
    fn every_quoting_form_of_a_source_href_is_rewritten() {
        let html = "<a href=\"a.tmd\">d</a> <a href='b.tmd'>s</a> <a href=c.tmd>u</a>";
        let out = rewrite_tmd_links(html);
        assert!(out.contains("href=\"a\""), "{out}");
        assert!(out.contains("href='b'"), "single-quoted: {out}");
        assert!(out.contains("href=c>"), "unquoted: {out}");
        assert!(!out.contains(".tmd"), "no source href may survive: {out}");
        // The delimiters the author chose are preserved, not normalized.
        assert!(!out.contains("href=\"b\""), "{out}");
    }

    /// A `?query` on a source href must not defeat the rewrite. It did until 2026-08-13
    /// (only `#` was split off), and the surviving `.tmd` href then drove the build's
    /// `deploy_referenced_sources` to copy the raw markdown into the deploy — publishing a
    /// `draft: true` page's unpublished source, under a green `--check-only --strict`.
    #[test]
    fn a_query_string_does_not_defeat_the_tmd_rewrite() {
        assert_eq!(tmd_href("post.tmd?v=2"), "post?v=2");
        assert_eq!(tmd_href("post.tmd?v=2#sec-x"), "post?v=2#sec-x");
        // A `?` inside the fragment belongs to the fragment; the earliest delimiter wins.
        assert_eq!(tmd_href("post.tmd#sec-x?y"), "post#sec-x?y");
        // A non-source path with a query still round-trips unchanged.
        assert_eq!(tmd_href("style.css?v=2"), "style.css?v=2");
        let out = rewrite_tmd_links(r##"<a href="secret.tmd?v=2">s</a>"##);
        assert!(out.contains("href=\"secret?v=2\""), "{out}");
        assert_eq!(resolve_href("blog.tmd?v=2", "../"), "../blog?v=2");
    }

    #[test]
    fn root_absolute_urls_rewrites_relative_urls_and_nothing_else() {
        let html = r##"<link href="_assets/a.css"><a href="./x.html">x</a><a href='b.html'>b</a>
            <a href="/c.html">c</a><a href="#top">t</a><a href="?q=1">q</a>
            <a href="https://e.com/d">d</a><a href="mailto:a@b.c">m</a>
            <a href="javascript:void(0)">j</a><a href="sms:+358">s</a><a href="a/b:c.html">p</a>
            <img src="data:image/png;base64,AAAA" srcset="data:image/png;base64,A,B 2x">
            <source srcset="img/a.avif 1x, img/b.avif 2x"><video poster="p.png"></video>
            <pre><code>&lt;a href="shown.html"&gt;</code></pre>"##;
        let out = root_absolute_urls(html);
        for want in [
            r#"href="/_assets/a.css""#,
            r#"href="/x.html""#,
            "href='/b.html'",
            r#"href="/c.html""#,
            r##"href="#top""##,
            r#"href="?q=1""#,
            r#"href="https://e.com/d""#,
            r#"href="mailto:a@b.c""#,
            r#"href="javascript:void(0)""#,
            r#"href="sms:+358""#,
            // A colon after the first slash is part of the path, not a scheme.
            r#"href="/a/b:c.html""#,
            r#"src="data:image/png;base64,AAAA""#,
            r#"srcset="data:image/png;base64,A,B 2x""#,
            r#"srcset="/img/a.avif 1x, /img/b.avif 2x""#,
            r#"poster="/p.png""#,
            // A code sample that shows an href is text, not a link.
            r#"&lt;a href="shown.html"&gt;"#,
        ] {
            assert!(out.contains(want), "missing {want} in {out}");
        }
    }

    #[test]
    fn resolve_href_handles_depth_and_externals() {
        assert_eq!(resolve_href("blog.tmd", "../../"), "../../blog");
        assert_eq!(resolve_href("/blog.tmd", "../"), "/blog");
        assert_eq!(resolve_href("https://x.com", "../"), "https://x.com");
        assert_eq!(resolve_href("#top", "../"), "#top");
        // `.qmd` is no longer an accepted source extension: a `.qmd` href round-trips
        // unchanged (still depth-prefixed / absolute-marked), it does NOT map to `.html`.
        assert_eq!(resolve_href("blog.qmd", "../../"), "../../blog.qmd");
        assert_eq!(resolve_href("/blog.qmd", "../"), "/blog.qmd");
    }

    #[test]
    fn join_rel_in_root_resolves_and_rejects_escapes() {
        // In-site sibling + nested resolve to a site-root-relative url.
        assert_eq!(
            join_rel_in_root("posts/x/index.html", "../y/index.html").as_deref(),
            Some("posts/y/index.html")
        );
        assert_eq!(
            join_rel_in_root("index.html", "about.html").as_deref(),
            Some("about.html")
        );
        assert_eq!(
            join_rel_in_root("index.html", "/abs.html").as_deref(),
            Some("abs.html")
        );
        // A link climbing ABOVE the site root (a sibling project) is rejected, so the
        // cross-page checker skips it rather than false-flag a legitimate cross-project link.
        assert_eq!(
            join_rel_in_root("index.html", "../internals/index.html"),
            None
        );
        assert_eq!(
            join_rel_in_root("guide/index.html", "../../escape.html"),
            None
        );
    }

    #[test]
    fn manual_local_links_skips_external_anchor_and_xref() {
        let html = r##"<a href="other.tmd">o</a> <a href="page.html#sec">p</a> <a href="https://x.com">e</a> <a href="#top">t</a> <a href="x.html" class="tali-xref">r</a>"##;
        let links = manual_local_links(html);
        assert_eq!(
            links,
            vec![
                ("other.tmd".to_string(), None),
                ("page.html".to_string(), Some("sec".to_string()))
            ]
        );
    }

    #[test]
    fn html_to_tmd_yields_the_tmd_candidate_only() {
        // A `.html` link target is backed by its `.tmd` source only — `.tmd` is now the
        // only accepted source extension, so `.qmd` is no longer a candidate.
        assert_eq!(html_to_tmd("blog.html"), vec!["blog.tmd".to_string()]);
        assert_eq!(html_to_tmd("style.css"), Vec::<String>::new());
    }

    #[test]
    fn manual_local_links_strips_query_string_keeps_fragment() {
        // A cache-busting / signed link must resolve to its page, not false-flag.
        let html = r##"<a href="report.tmd?v=2">q</a> <a href="dash.html?token=abc#sec">d</a>"##;
        let links = manual_local_links(html);
        assert_eq!(
            links,
            vec![
                ("report.tmd".to_string(), None),
                ("dash.html".to_string(), Some("sec".to_string()))
            ]
        );
    }

    #[test]
    fn block_tag_has_id_requires_a_real_id_attribute_not_a_data_block_id_suffix() {
        // A listing target `::: {#intro}` is found by scanning each block's leading tag for
        // the author id. `data-block-id="…"` ends in `id="…"`, so a bare `id="X"` needle
        // substring-matched it — a block whose content-hash id happened to equal the listing
        // id would falsely bind. A real `id` attribute is always space-separated, so match on
        // the word boundary (mirrors the same leading-tag-only check for any ` id="` attribute).
        assert!(block_tag_has_id(
            r#"<div id="intro" class="x">c</div>"#,
            "intro"
        ));
        assert!(block_tag_has_id(
            r#"<figure data-block-id="b-abc" data-sourcepos="1:1-2:3" id="intro">c</figure>"#,
            "intro"
        ));
        // The false positive: the searched id equals a block's data-block-id value.
        assert!(!block_tag_has_id(
            r#"<div data-block-id="intro" data-sourcepos="1:1-1:2">c</div>"#,
            "intro"
        ));
        // Body text that merely contains `id="intro"` outside the leading tag never matches.
        assert!(!block_tag_has_id(
            r#"<p>a code sample: <code>id="intro"</code></p>"#,
            "intro"
        ));
        // Read as an attribute, however it is written (audit 2026-09-24, B3): an author's
        // raw placeholder in single quotes, an id holding a character reference, and a
        // placeholder a comment precedes are all the element's own id.
        assert!(block_tag_has_id(r#"<div id='intro'></div>"#, "intro"));
        assert!(block_tag_has_id(r#"<div id="r&amp;d"></div>"#, "r&d"));
        assert!(block_tag_has_id(
            r#"<!-- the cards go here --><div id="intro"></div>"#,
            "intro"
        ));
    }

    #[test]
    fn active_nav_href_matches_page_ignoring_fragment_and_query() {
        // `href_matches_page` only reads `rel`/`url`; a minimal fixture is enough.
        fn page_fixture(rel: &str, url: &str) -> Page {
            Page {
                input: std::path::PathBuf::from(rel),
                rel: rel.to_string(),
                url: url.to_string(),
                title: None,
                date: None,
                description: None,
                card_image: None,
                card_image_alt: None,
                categories: Vec::new(),
                listings: Vec::new(),
                draft: false,
            }
        }
        let blog = page_fixture("blog.tmd", "blog.html");
        // Plain hrefs still match (regression guard).
        assert!(href_matches_page("blog.tmd", &blog));
        assert!(href_matches_page("/blog.tmd", &blog));
        assert!(href_matches_page("blog.html", &blog));
        // A `#fragment` on the nav href must not lose the active highlight — the active
        // page is decided by the path alone (a fragment is a within-page location).
        assert!(href_matches_page("blog.tmd#recent", &blog));
        assert!(href_matches_page("blog.html#recent", &blog));
        // A `?query` (cache-bust / signed link) likewise.
        assert!(href_matches_page("blog.html?v=2", &blog));
        assert!(href_matches_page("blog.tmd?utm=x#recent", &blog));
        // A different page must NOT match, fragment or no.
        assert!(!href_matches_page("about.tmd", &blog));
        assert!(!href_matches_page("about.tmd#recent", &blog));
    }
}
