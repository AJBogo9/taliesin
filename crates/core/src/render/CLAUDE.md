# render/ — parse → block model → HTML emission

Module map:
- `mod.rs`    the render pipeline (`render_internal_impl` orchestrator), bundled-asset consts/accessors, the shared-state mutators (id/slug/xref dedup), small helpers
- `model.rs`  data types: `Cell`, `Block`, `RenderedDoc`, `SiteDefaults`
- `cell_extract.rs` cell-option parsing (`#|`/`//|`/`%%|` directive + leaf parsers)
- `cell_numbered.rs` numbered `{js}`/figure/listing emitters + `numbered_caption` (interpolate the orchestrator's `attrs`; never build data-attrs)
- `page.rs`   full HTML-page assembly (the `PAGE_TEMPLATE` shell, `SiteCtx` wiring, favicon)
- `emit.rs`   per-block HTML (server-side highlight, the `code-fold` `<details>`)
- `divs.rs`   `:::` fenced divs (callouts, the `column-page` width escape)
- `figure.rs` numbered figures + captions
- `theme.rs`  `theme_head` and the preview's pre-paint script; also the built pages' script and head (`theme_head_for(mode)`) (the `--tali-*` palettes are `assets/css/tokens.css` and `tokens-dark.css`)
- `extension/` shortcode expansion (`{{< input >}}`)
- `client_lang.rs` the `{js}` cell: `is_client_lang`, `JS_CELL_MIME`, `JS_CELL_CLASS`, `has_js_cells`
- `validate.rs` the closed body vocabularies (cell options, callout kinds, div classes) + did-you-mean
- `image_meta.rs` intrinsic image dimensions, a post-emission pass over a block's finished HTML
- `figure_files.rs` a site build's cell figures as `_assets/fig.<hash>.png` files, a dark-mode `<picture>` for a light/dark pair, a post-pass over the finished page (`build.rs` supplies the store)
- `text.rs`   visible-text extraction (a page's `# H1` title, a cross-reference's heading title)
- `workers.rs` the parked big-stack threads every render runs on
- `tests/`    `mod.rs`'s test module. `tests/mod.rs` holds the shared helpers and the tests of
  `mod.rs`'s own small functions; `bundled_assets.rs` every "the bundled CSS/JS says X" check,
  with the one stylesheet reader; `markup.rs` the HTML string toolkit (`tags`, `attrs`,
  `strip_tags`); the rest are topic modules that render documents (`block_model`, `cells`,
  `device_theme`, `fenced_divs`, `figures`, `footnotes`, `front_matter`, `headings`, `inputs`,
  `line_passes`, `markdown`, `math`, `page_assembly`, `title_block`)

Conventions:
- Submodules use `use super::*` and **can see mod.rs's private items** (a child sees its
  parent's privates). The reverse is not true: to use a submodule's item from mod.rs or a
  sibling, `pub use` / `pub(crate) use` it in `mod.rs`.
- Every emitted block carries `data-block-id` (content hash) + `data-sourcepos`; preserve
  them — the incremental block-swap, click-to-source, and corpus invariants depend on it
  (`tests/block_model.rs` + `crates/core/tests/it/corpus.rs`).
- **Two line coordinate systems, and the TYPE keeps them apart.** A post-include BUFFER
  line is a `BufLine` (`model.rs`) — comrak's sourcepos, the `:::` span scan, `buf_start`,
  what `group_divs` matches spans in. `map_origin`/`map_span` are the way out: they return
  the author's own file and a plain line number, and past that point there is one
  coordinate system, so the source side stays a bare `usize`. `BufLine` has no `Display`
  and no conversion, so it cannot reach a `data-sourcepos` or a `Warning::at` without
  `.get()` unwrapping it by hand. A block's `data-sourcepos` range must also stay inside
  one file's numbering — `map_span` clamps a block that comrak merged across an include
  boundary back to the file it starts in.
- `dedup_element_ids` runs LAST of the id-assigning passes and is the only thing standing
  between a repeated author-written `{#id}` and two elements sharing it. It renames the
  repeat; the first keeps the author's spelling.
- Bundled assets (`KATEX_CSS`, `BASE_CSS`, `code-enhance.js`, …) are `include_str!`'d in `mod.rs`.
- Where a render test goes: a test that calls one module's function goes in that module's
  inline `mod tests`; a check that reads bundled CSS or JS and renders nothing goes in
  `tests/bundled_assets.rs` and reads a sheet through its reader; a test that renders a
  document goes in the topic module under `tests/`. It asserts an element or attribute
  through `has_tag`/`has_element`/`find_tag` in `tests/mod.rs` (`tests/it/support.rs` has
  the same set), not a `contains` on the markup.
