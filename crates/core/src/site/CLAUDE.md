# site/ — multi-page projects (websites + books)

A directory with a `_site.yml` is a `Site`. `chapters:` present ⇒ a **book** (one centred
reading column; the chapter list is an off-canvas drawer summoned from a slim sticky
`.tali-book-topbar`); otherwise a **website** (top navbar).

Module map:
- `mod.rs`        the `Site` type + its `impl` (`discover`, `discover_document`,
                  `discover_registry`, page render, listings, `hero:` blocks)
- `discovery.rs`  the `.tmd` page filesystem walk (`website_pages`) and `discovery_digest`,
                  what discovery reads of a page (its front matter and leading `# H1`): the
                  preview re-discovers only on a save that moves it
- `chapter.rs`    book-chapter section numbering (`number_sections`, which the render
                  calls; nothing else numbers a heading)
- `links.rs`      `.tmd`→`.html` href rewrite (`rewrite_tmd_links`, pub) + cross-page link validation
- `chrome.rs`     navbar / footer / post-nav / book sidebar HTML + social-icon glyphs
                  (a second `impl Site`, methods `pub(super)` so `page_chrome()` calls them)
- `frontmatter.rs` what discovery keeps of a page's front matter (`FrontInfo`, read from
                  `crate::frontmatter::FrontMatter`)
- `config/`       `_site.yml` → `SiteConfig` (flat native schema; the only path)
- `bibliography.rs` the project-wide `bibliography:`, resolved once at discovery against the
                  site root and laid **under** each page's own; plus the hygiene check of
                  the shared files (`validate_shared_bibliography`)
- `book.rs` `fanout.rs` `feed.rs` `meta.rs` `search.rs` `seo.rs` `xref.rs`

Conventions:
- Submodules use `use super::*`; expose an item to `mod.rs`/siblings via a `pub(crate) use`
  re-export in `mod.rs` (parents can't see a child's private items).
- One project per `Site`. Nothing is composed into another project's output.
