# site/ — websites

A directory with a `_site.yml` is a `Site`: a website with a top navbar. Each page resolves
its own cross-references; nothing is computed across pages but listings, feeds, the nav and
the cross-page link check.

Module map:
- `mod.rs`        the `Site` type + its `impl` (`discover`, `discover_document`, page render,
                  listings)
- `discovery.rs`  the `.tmd` page filesystem walk (`website_pages`) and `discovery_digest`,
                  what discovery reads of a page (its front matter and leading `# H1`): the
                  preview re-discovers only on a save that moves it
- `links.rs`      `.tmd`→served-URL href rewrite (`served_path`: `blog`, `posts/x/`;
                  `rewrite_tmd_links`, pub) + cross-page link validation
- `chrome.rs`     navbar / footer HTML + social-icon glyphs
                  (a second `impl Site`, methods `pub(super)` so `page_chrome()` calls them)
- `frontmatter.rs` what discovery keeps of a page's front matter (`FrontInfo`, read from
                  `crate::frontmatter::FrontMatter`)
- `config/`       `_site.yml` → `SiteConfig` (flat native schema; the only path)
- `xref.rs`       the anchors one page's source defines (`scan_page_anchors`), for the editor
- `feed.rs` `meta.rs` `seo.rs`

Conventions:
- Submodules use `use super::*`; expose an item to `mod.rs`/siblings via a `pub(crate) use`
  re-export in `mod.rs` (parents can't see a child's private items).
- One project per `Site`. Nothing is composed into another project's output.
