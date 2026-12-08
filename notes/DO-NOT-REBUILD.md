# Do not rebuild / do not re-scope

Split out of [backlog.md](backlog.md) on 2026-08-07, when that file was pruned to the release
critical path only. **Nothing here is a task.** This is the anti-rot register: what shipped, what
was declined, what a measurement refuted, and the known non-defects — kept so a later round does
not rebuild deleted work, re-file a closed ruling, or re-derive an answer that already cost a
session.

**One line per entry.** Detail lives in git, in [AUDITS.md](AUDITS.md), in the dated findings docs
and in [LESSONS.md](LESSONS.md). A batch's date and branch are enough to find its commits. If you
are about to add a paragraph here, it belongs in one of those files instead.

> The pruning that created this file deleted ~38 open items outright, on the owner's instruction:
> everything that was not on the path to publishing. They are recoverable from git
> (`git show 99d781a2:notes/backlog.md`) but are **deliberately not indexed here** — the standing
> rule is that a dropped item comes back only when it actually bites, and it is a higher priority
> then because it bit.

## Known non-defects and operational notes

Each of these was filed as a backlog item and is not a task. Kept because deleting them costs a
session to rediscover.

- **Built pages carry a smaller script set (2026-12-08). Do not "restore parity" with the preview.**
  Reason: owner: performance over analytics, everything should feel instant. A built page has no
  `taliSetTheme` and no stored `tali-theme` override (only the preview dev menu writes one); its
  theme script follows the device, and the canvas and status-bar colours are static metas. A plain
  site page no longer defines `window.taliEnhancers` at parse: `app.js` does. An author script
  that registers at parse without naming `taliEnhance` (a non-deferred `<script src>`) throws
  there; one that names it, or a `{js}` cell, still gets the inline registry. The burger and the
  TOC move run from `app.js`; only the `tali-nav-wired` mark stays inline so the stacked TOC
  never paints first.
- **The navigation fade (item 173) is cut (2026-12-08). Do not re-add `@view-transition`.** Reason:
  owner: performance over analytics, everything should feel instant. Chrome keeps the old page on
  screen until the new one paints, and the fade cost about 300 ms per click. A page change now
  switches at once.
- **Smooth scrolling is cut (2026-12-08). Do not re-add `scroll-behavior: smooth`.** Reason:
  owner: everything should feel instant. On a long post a TOC click glided for up to a
  second, and a link to a section (which Chrome only follows once the page has loaded) glided
  5,000 px for 1.1 s on a throttled phone. A section jump now lands in one frame. The
  preview's own scroll-to-source keeps its explicit smooth scroll; it is an author tool.
- **The bundled web fonts are cut (2026-12-08). Do not re-add Literata, JetBrains Mono or any
  `@font-face` for the body or code.** Reason: owner: performance over analytics, everything should
  feel instant. They were 48 KB per first visit and caused a visible font swap. The body is
  `Georgia, serif` and the code is `ui-monospace, monospace`. KaTeX's math fonts stay.
- **Links between pages name the URL the host serves (2026-12-08). Do not bring back `.html`
  hrefs.** Reason: owner: performance over analytics, everything should feel instant. A click
  on a `.html` link cost a redirect round trip (Cloudflare's 308) before the page request.
  `links::served_path` writes `blog` for `blog.html` and `posts/x/` for `posts/x/index.html`,
  and the preview serves both forms. A site build opened from `file://` no longer navigates
  between pages; a single-file build reports a link to another page as dead, as it did before.
  A single-file build also writes another page's link in served form (`b`, not `b.html`), so
  two single-file builds written into one folder no longer link to each other from disk.
- **A project `.svg` `logo:` is inlined, not an `<img>` (2026-12-08). Do not "simplify" it back.**
  The blog's logo carried its own two-palette `prefers-color-scheme` query, and WebKit answers
  that query as light inside an image document, so every iPhone in dark mode showed it black on
  the dark bar (reproduced in WebKit 26.4 on the live site; Firefox and Chrome were fine; WebKit
  bug 199134). Safari 27 lists a fix, but it reaches only phones that update. Inline, the logo
  draws `currentColor` in the brand link's ink in every engine; `svg.tali-brand-logo
  { font: initial }` stops it inheriting the bold wordmark font. Pinned by
  `a_project_svg_logo_is_inlined_so_it_takes_the_page_ink`.

- **`web-client/` has no unit tests, DELIBERATELY (FA22, ruled 2026-08-18), and the verification
  path is the chrome-devtools MCP loop, not a DOM stub.** The op-application half of the client
  is checked by driving a real preview in a real browser; `tsc` covers the types. Two reasons a
  `node --test` stub was declined: it would need a fake `document`/`Element` whose assertions
  restate the code, and the client's actual defects are browser-LAYOUT defects it structurally
  cannot see — FA21, found and fixed the same day, was native scroll anchoring fighting a
  force-restored `scrollY`, measured only because a real Chrome laid the page out. The client
  also has no build step (`// @ts-check`, one served file), and making one function importable
  would have traded that away for the one test worth writing. Do not re-file "the client has no
  tests" without new evidence that a stub would have caught something real.
- **An unknown cross-reference prefix is SILENT, and that is the decision (2026-08-18).**
  `@thm-x`, `@figg-x` (typo) and `@Fig-x` (wrong case) all render as literal text and report
  nothing. A blanket diagnostic is not available: `parse_xref` cannot tell `@rust-lang` in prose
  from a misspelled reference, so it would false-fire on ordinary writing, and the tool's usual
  did-you-mean misfires too (`thm` is exactly edit distance 2 from `tbl`). This was the open
  question under FA31; the seven theorem prefixes that used to paper over it for seven names went
  with it. Do not re-file "an unknown `@ref` should be diagnosed".
- **No backwards compatibility, ever — the author's standing ruling of 2026-08-17.** *"I have
  no previous users. I want to completely commit to all design decisions that I make with
  taliesin and then rewrite every single document to fit those decisions."* **Design every
  change in the mindset that every Taliesin document will be written after the tool is
  published.** A "someone's existing document still says X" argument is not a reason to keep
  anything; the corpus and the two books are the author's to rewrite. This ruling is what
  retired the `theme:` key below, and it settles the class in advance — do not re-open it per
  feature.
- **`theme:` is CUT (2026-08-17), and with it `_extensions/`, which existed for nothing else.
  There is NO author-facing theme control and must not be one again.** The ruling: *"I don't
  want that taliesin authors are able to force a theme. I only want 'auto' — the theme is
  always chosen based on the reader's device."* The key was not merely unused: a custom theme
  meant two different things at once, because `tokens-dark.css` keys the dark palette on
  `html[data-theme="dark"]`, which outranks a theme file's `:root`. Overriding one of the **17**
  tokens the dark palette re-declares applied in light only; overriding any of the other **28**
  applied in both modes whatever the colour did on a dark ground — silently, either way. The
  feature's own corpus pin (`corpus/theme-css`, deleted with it) set three tokens, all in the
  17, so it was **inert in dark mode** and no test saw it, because every test read the light
  render. **What survives and is NOT the same thing: the preview dev menu's toggle**, a
  READER-side `localStorage` override written only by `web-client/client.js`, which never
  ships in a build — so previewing either mode still works while a built page always follows
  the device. Author control and reader control were always separate; only the first is gone.
  Known limit, recorded so it is not rediscovered as a defect: this removes every *supported*
  way to force a theme, not every way. A raw `<style>` in a document body reaches the built
  page (measured), and closing that would mean breaking raw HTML, which is in the trust model.
- **The four Fable-audit DECIDE calls were answered on 2026-08-17; none is open.** (FD1) `taliesin
  new` is CUT — `init` writes the dated example post the verb used to scaffold, and the CLI is six
  subcommands; do not propose a scaffolding verb again. (FD2) The five retirement registers
  (`RETIRED_KEYS`, `RETIRED_DIV_CLASSES`, `RETIRED_COMMANDS`, `RETIRED_CELL_LANGS`,
  `RETIRED_FLAGS`) are DELETED, both the private-history half and the other-tools half the census
  recommended keeping: *"I want taliesin to be a lean completely separate tool from everything
  else"*. An unknown name now gets a did-you-mean inside edit distance 2, a bare "unknown", or (div
  classes, an open vocabulary) silence. **Do not reintroduce a register or a compatibility note**,
  and do not re-file the known cost: `--host` draws "did you mean `--out`?" because `out` really is
  two edits from `host`. (FD3) The first-run execution notice **stays exactly as it shipped**
  2026-07-29, on the documented Jupyter-style trust model — not a defect, not a re-scope. (FD4)
  CLAUDE.md was cut 524 → 346 lines; what survived is what changes what a session DOES.
- **Two 2026-08-13 audit findings were refuted and must not be re-filed.** (1) "A block containing a
  `{{< input >}}` reports an end column past the end of its own source line"
  (`render/extension/mod.rs`). (2) "`codeAction`'s quick fix builds a buffer-rewriting
  `WorkspaceEdit` from client-supplied data with no cross-check" (`lsp.rs`) — the "Change to `X`" fix
  returning a `WorkspaceEdit` is the standard LSP contract, is user-invoked rather than
  server-initiated, and is pinned by its own test; it does **not** breach the single-editing-surface
  rule. Confirmed findings from that round are the live queue in
  [2026-08-13-mvp-audit-backlog.md](2026-08-13-mvp-audit-backlog.md).
- **A derived "a retirement note's advice names a live construct" gate was considered on 2026-08-13
  and declined; do not re-file.** (Moot since 2026-08-17: the registers it would have guarded are
  deleted — see the FD2 ruling above. Kept as the record of why it was declined on its own terms.) Measured across `RETIRED_KEYS` + `RETIRED_DIV_CLASSES` +
  `RETIRED_CELL_LANGS`: nine notes name another retired name, and eight are legitimate
  *removed-alongside* context (`.step` ↔ `.scrolly` ↔ `.code-walkthrough`, `.columns` ↔ `.column`,
  `.fade-out`/`.highlight` → `.fragment`) that no wording rule separates from advice — the notes have
  no machine-readable boundary between "removed with X" and "use X instead", and adding a fourth
  field to carry one would raise a retirement above its one line. The ninth (`include`'s
  `#| echo: false`) is a scope collision only a *flattened* register could see, which `CLAUDE.md`
  forbids. So the exception list would be as long as the register it guards, for a class of change
  the finished cut will not produce again. A23, the one real instance (`code-line-numbers`
  recommending `.code-walkthrough`, retired the same day), was fixed by hand instead.
- **The recorded "10 unused offered vocabulary names" tail is stale by eight; do not re-derive it.**
  Re-measured 2026-08-13: `vocab.rs:351-355` filters `UNSUPPORTED_KEYS` (removing `csl`) and
  `:316-324` filters `RETIRED_XREF_PREFIXES` (the seven theorem prefixes), so the real tail is
  **two** — `_site.yml`'s `head:` and `python:`. Every other offered name in `CELL_OPTION_KEYS`,
  `CALLOUT_KINDS`, `INPUT_TYPES`, `DIV_FEATURE_CLASSES`, `LISTING_KEYS` and `HERO_KEYS` is witnessed
  by the shipped read set. **There is no feature tail left to cut.**
- **`corpus/tarn` went with books on 2026-12-04.** Both reasons it was kept on 2026-08-13 are
  gone: the marketing deploy that composed it was dropped on 2026-10-25, and cross-page `@sec-`
  numbering by chapter was a book feature.
- **The cold-build cliff (3,981 ms vs 789 ms warm) is correct as-is.** Kernel *variable* state is
  never cached — the property that makes the freeze cache trustworthy — so a cold start genuinely
  cannot skip work unless the whole document is unchanged. **The waste is inherent to a correctness
  guarantee worth keeping.** Do not "optimise" it.
- **Do NOT grow `corpus/` toward real-world document shapes.** Two external documents
  (`rust-lang/book` + a real Quarto book) contain what `corpus/` has nowhere: `lang,attr` fences
  (734 occurrences), ` ```console ` (209), links with a non-`.tmd` extension (128), a `SUMMARY.md`
  chapter spine, **112 pages in one flat directory** (the largest corpus project is 14), and chapter
  files with **no front matter at all**. Only the two that earned a pin got one (127, 128, shipped
  2026-07-28); the rest are recorded so a later round does not re-derive them.
- **A companion e2e `EMFILE` failure is an inotify limit, not the code.**
  `fs.inotify.max_user_instances` was the kernel default of 128 while the desktop session held ~154;
  raised to 512 via `/etc/sysctl.d/99-inotify.conf`. The same limit throttles `taliesin preview`'s
  watchers: if previews stop hot-reloading, or VS Code refuses to start, check
  `find /proc/*/fd -lname 'anon_inode:inotify' | wc -l` against
  `/proc/sys/fs/inotify/max_user_instances` before suspecting the code.
- **Two companion e2e list-continuation tests are pre-existing failures** (27 pass / 2 fail at
  `origin/main`), and they fail at load ~2-3.4, not the "load ~6-7" once recorded. Treat both
  `pressEnterAfter` tests as unreliable at any load and **always compare against an alternating
  baseline run**, never a recorded number. The e2e runs `target/debug/taliesin`, which `cargo test`
  does **not** rebuild — `cargo build --bin taliesin` before believing any e2e result.
- **Moving the cursor into another chapter moves the preview to that chapter** (item 150,
  2026-07-30), on the passive path, not only on the explicit reveal. Deliberate: a preview showing a
  chapter you are not editing is stale, and the yank the reveal/mark split guards against is a
  cursor in the page *already* on screen, which still never navigates. If it turns out wrong, the
  answer is a better default, not a knob.
- **`crates/server/Cargo.toml` does not list tokio's `process` feature** though `kernel.rs` /
  `warm_pool.rs` / `exec.rs` all use it; it compiles only via feature unification. Pre-existing and
  load-bearing — a dependency trim can break the build in a way that reads as unrelated.
- **A *hanging* (not missing) interpreter costs ~161 s recovery** and is unhandled, downstream of
  the bounded `interp_id` probe in the warm-pool forkserver READY wait plus kernel-start retries.
  `kernel::tests::transient_start_errors_retry_but_missing_interpreter_does_not` shows the *missing*
  case is handled and the hanging one is not. Needs its own exec/kernel ruling if revived.
- **The M4 test's `sleep 300` stand-in kernel survives ~2 of 8 full-suite runs**, only when the
  build is cold. Measured, unexplained, argued test-only. Worth an hour only if a real kernel is
  ever seen outliving its pool.
- **Bare `@key` (D72) is declined**, not deferred: the diagnostic already ships, so nothing renders
  wrong silently, which makes it a feature question and not a defect. Edits
  `crates/core/src/cite/`; needs sign-off if revived.

## Tier 3 — demand-driven, and what was deliberately not filed

- **Dogfood: migrate the FL-weather book to Taliesin.** **Explicitly declined 2026-07-29** as
  unnecessary, kept only because the *class* of defect it would surface is real (the same class the
  external-document audit found). Revive on a concrete portability doubt, not on capacity.
- **Deliberately NOT filed** (2026-07-31 survey §5): the al-folio / academicpages **publications
  list** (a `.bib` rendered as a page with per-entry PDF/code/bibtex badges). It is the
  personal-homepage job, distinct from `cite_this.rs`'s outbound single-page citation, and filing it
  would widen scope on speculation. Revisit only if the author wants Taliesin to host their own
  academic homepage.

## Audit lenses: see the index

[AUDITS.md](AUDITS.md) is the round index and a *record*, not a menu. Its head carries the standing
rule from the 2026-09-24 round: no whole-repo round until that round's Parts A to C land,
diff-scoped review by default, unvetted leads expire after 14 days. The lens slate and the FV
family this section used to rank are in this file's git history.

## Quarto catalog (policy, not a task)

**Owner ruling 2026-07-16: no sweep. Triage an area on demand, when you next work that area.** Before
consulting it read the triage doc's "three layers" section
([2026-07-16-quarto-catalog-triage.md](2026-07-16-quarto-catalog-triage.md)): the entries are the
asset and were well-grounded on 2026-07-03, but the heading status is degenerate and the executive
summary is misleading. A skeptic verdict is evidence, never a ruling (its "drop Atom feeds" verdict
was overruled; Atom shipped with autodiscovery).

## Do not re-add / re-scope

### Shipped

**Several entries below describe features as they shipped and were cut later. Do not rebuild
them:** `lsp_refs.rs` and `lsp_select.rs` (cut wave 10, 2026-08-09), the MCP server with its
resources and prompts (cut wave 2, 2026-08-08), `taliesin features` and `features_cli.rs` (cut
wave 2), debug mode (cut wave 3, 2026-08-08), the `TAL-*` diagnostic codes (cut wave 9,
2026-08-08), `taliesin new` (cut 2026-08-17), books (cut 2026-12-04), cross-page references
(cut 2026-12-04), Mermaid diagrams (cut 2026-12-04), subtitles and page authors (cut
2026-12-04), the `hero:` banner (cut 2026-12-04), `#| include` (cut 2026-12-04),
`execute:` with `#| cache` (cut 2026-12-04), nav `right:`, footer `center:` and four social
icons (cut 2026-12-04), the project-wide `bibliography:` (cut 2026-12-04) and the `tip` and
`warning` callouts with callout `title=` and `collapse="false"` (cut 2026-12-04),
`{layout-ncol=N}` (cut 2026-12-04), the `number` and `text` inputs (cut 2026-12-04), figure
`width=`, `height=` and `dark=` (cut 2026-12-04), `code-fold: show` (cut 2026-12-04),
`.column-margin` (cut 2026-12-04) and `@sec-` references (cut 2026-12-04).

- **2026-12-08 hover prefetch, an own fallback** (owner: performance over analytics, everything
  should feel instant): `assets/js/hover-prefetch.js` prefetches a page link after 65 ms of
  pointer rest (a touch `pointerdown` at once) where `speculationrules` is unsupported. It is
  our own small script, not the third-party instant.page module, and ships in site builds only
  (`site_app_js()`), useful because HTML is now cacheable for five minutes.
- **2026-12-08 prerender returns** (owner: performance over analytics, everything should feel
  instant): a site build's speculation rule is `prerender` at `moderate` eagerness, not `prefetch`.
  The old objection (a prerendered page runs its `{js}` cells for a visit that may never happen)
  is answered by `whenActive` in `tali-js.js`, which holds the cells until `prerenderingchange`;
  a page that is not prerendering starts as before. Do not re-cut it on that objection, and do not
  drop the gate. instant.page and the CDN preconnects stay out.
- **2026-12-04 `@sec-` references were cut** (owner ruling 2026-12-04: build the smallest
  product; no blog page cites a section). `sec` is gone from `XREF_LABELS`, so `@sec-x` is
  literal text that reports nothing, like any unknown prefix, and a heading's `{#sec-x}` is a
  plain id that a `[text](#sec-x)` link reaches. Gone with it: the flat section numbering, the
  hoisting of a heading's id onto a callout title, and `sec` in the editor's completion and
  grammar. **Do not re-add numbered section references.**

- **2026-12-04 `.column-margin` was cut** (owner ruling 2026-12-04: build the smallest
  product; no blog page has one). A footnote is the margin note: it floats into the same
  column, which is reserved only on a page that has one. A leftover `::: {.column-margin}` is
  a custom-class div, silent and unstyled, like any class Taliesin does not own. Gone with it:
  its CSS (the grid placement, the shared note typography, the print reset), its editor
  completion and its half of the escapes page. **Do not re-add an authored margin aside.**

- **2026-12-04 `code-fold: show` was cut** (owner ruling 2026-12-04: build the smallest
  product; every folded cell on the blog uses `code-fold: true`). `true` is the one value that
  folds, into a `<details>` that starts closed; `show` now leaves the listing unfolded, as any
  other value always did. **Do not re-add a start-open fold.**

- **2026-12-04 figure `width=`, `height=` and `dark=` were cut** (owner ruling 2026-12-04:
  build the smallest product; no figure on any blog branch sets one). None is read: a figure is
  its image at its intrinsic size (which the build still measures for `width`/`height`
  attributes), one `<img>`, centred. Gone with them: the inline `style`, the
  `tali-img-light`/`tali-img-dark` pair and its CSS, `corpus/media/themed-figure.tmd` and
  `corpus/render-fixes/`. **Do not re-add a per-figure size or theme variant.**

- **2026-12-04 the `number` and `text` input types were cut** (owner ruling 2026-12-04: build
  the smallest product; the blog's one `{{< input >}}` page uses `slider`, `select` and
  `checkbox`). Either is an unknown input type, diagnosed, and builds no control. A `{js}` cell
  that wants another field builds it and binds it through `viewof`, as the Fourier post does.
  `readValue` in `tali-js.js` lost its `number` branch with them. **Do not re-add an input
  type no page uses.**

- **2026-12-04 `{layout-ncol=N}` was cut** (owner ruling 2026-12-04: build the smallest
  product; no branch of the blog writes one). A `layout-ncol` div is a plain div now, its
  children stacked. It had replaced `.columns`/`.column` on 2026-08-02. Gone with it: the
  grid arm of `render/divs.rs`, `.tali-layout` and the editor's one generic-div attribute (with
  `DivScope::Generic`). `corpus/media/gallery.tmd` went with it. **Do not re-add a column
  grid.**

- **2026-12-04 the `tip` and `warning` callout kinds, callout `title=` and `collapse="false"`
  were cut** (owner ruling 2026-12-04: build the smallest product; every blog callout on every
  branch is `.callout-note`, titled by a leading `## ` heading, folded with `collapse="true"` or
  not at all). `note` is the one kind; another kind renders with its class and the
  unknown-kind diagnostic. A title is a leading heading, and only `collapse="true"` folds. The
  `--tali-callout-tip`/`-warning` tokens stay: the status colours and `.tali-stderr` use them.
  **Do not re-add a callout kind or a second way to title one.**

- **2026-12-04 the project-wide `bibliography:` in `_site.yml` was cut** (owner ruling
  2026-12-04: build the smallest product; ten blog posts cite, and each names its own
  `references.bib`). It is an unknown config key, and a page that cites declares its own
  `.bib`. Gone with it: `site/bibliography.rs` (`resolve_shared`, `shared_for_single_doc`,
  `validate_shared_bibliography`), `Site::bibliography`, `SiteDefaults::bibliography`,
  `Bibliography::overlay`, the "nothing in the project's `.bib` loaded" advice and
  `corpus/shared-bib`. **Do not re-add a bibliography layer a page inherits.**

- **2026-12-04 nav `right:`, footer `center:` and the x/twitter, mastodon, bluesky and email
  icons were cut** (owner ruling 2026-12-04: build the smallest product; the blog's `_site.yml`,
  the same on every branch, writes nav `left:`, footer `left:` and `right:`, and the github,
  linkedin and rss icons). A cut section is an unknown section and a cut icon an unknown icon.
  Gone with them: `Navbar::right`, `Footer::center` and the `.tali-nav-spacer` and
  `.tali-foot-center` markup and CSS. **Do not re-add a chrome slot or an icon no site uses.**

- **2026-12-04 `execute:` and `#| cache` were cut** (owner ruling 2026-12-04: build the smallest
  product; no branch of the blog sets either). `execute:` is an unknown front-matter key and
  `cache` an unknown cell option. Every cell a cold kernel runs without error is persisted to
  `_freeze/`. A cell that reads a file the key cannot see picks up a changed file through
  "Restart kernel" or `TALIESIN_NO_CACHE=1`. Gone with them: `EXECUTE_KEYS`,
  `FrontMatter::exec_cache`, `Cell::cache`, `first_uncacheable` and `plan`'s
  uncacheable-tail rules. **Do not re-add a per-cell or per-page cache opt-out.**

- **2026-12-04 the `#| include` cell option was cut** (owner ruling 2026-12-04: build the
  smallest product; no branch of the blog sets it). It is an unknown cell option. A setup cell
  that prints nothing hides with `#| echo: false`, and a cell with output the reader should not
  see does not belong on the page. Gone with it: the hidden-cell branches of the figure, table
  and listing arms, `unreferenceable_hidden_label`, the executor's hidden-failure diagnostic,
  the bridge-only `_freeze` entries and their `:hidden` key, and `Output::Bridge` (the `define()`
  blob is ordinary rich output again). **Do not re-add a run-but-hide-everything option.**

- **2026-12-04 the `hero:` banner was cut** (owner ruling 2026-12-04: build the smallest
  product; the blog's home page dropped its `hero:` on 2026-10-29 and no branch sets one). `hero:`
  is an unknown front-matter key. A landing page is a page: its title block, or
  `title-block-style: none` and its own prose. Gone with it: `HeroSpec`, `HERO_KEYS`,
  `HERO_ACTION_KEYS` and the action-key lint, the masthead CSS and the `btn-primary`/`btn-lg`
  buttons. The outline `a.btn btn-outline-secondary btn-sm` stays: the blog's project pages
  write it by hand. **Do not re-add a front-matter page header.**

- **2026-12-04 subtitles and page-level authors were cut** (owner ruling 2026-12-04: build the
  smallest product; no branch of the blog sets `subtitle:` or a page `author:`). Both are
  unknown front-matter keys now. The byline, the Scholar `citation_author` tag and the feed's
  `<author>` take the one trimmed name in `_site.yml`'s `author:`. Gone with them: `author.rs`
  and its structured spelling (`name`, `affiliation`, `url`, `equal`, `contribution`), the list
  spelling, the affiliation line, the equal-contribution note, the Author Contributions
  appendix and their CSS. **Do not re-add per-page authors or an author schema.**

- **2026-12-04 Mermaid diagrams were cut** (owner ruling 2026-12-04: build the smallest product;
  no branch of the blog draws one). A `{mermaid}` cell or a ```` ```mermaid ```` fence is now a
  plain highlighted code block, and `%%|` is no longer a cell-option prefix. Gone with it: the
  vendored `mermaid.min.js` (3.5 MB), its loader, its four deliveries (inline, `--out` sibling,
  `_assets/mermaid.<hash>.js`, the preview's `/_taliesin/mermaid.min.js` route),
  `TALIESIN_MERMAID_URL`, the diagram CSS and the print-from-dark inversion. A diagram is an
  image the author draws in a tool made for it. **Do not re-vendor a diagram engine.**

- **2026-12-04 cross-page references were cut** (owner ruling 2026-12-04: build the smallest
  product, and no reference in any blog branch crosses a page). An `@fig-`/`@tbl-`/`@eq-`/`@lst-`
  resolves only on its own page (its includes count as the page); another page's anchor is a
  broken reference. To point at another page's figure, write a link,
  `[Figure 2](other.tmd#fig-x)`, which the cross-page link check validates. Gone with it: the
  project-wide registry (`Site::xref_targets`), its source scan and numbers-only render harvest,
  `refresh_xrefs` on every preview save, the moved-anchor rebuild, `discover_registry`,
  `site/fanout.rs`, and the LSP's project anchor walk (go-to-definition and hover now reach the
  page and its partials only). An executed caption's `@ref` resolves against the page's own
  numbers (`cite::resolve_xref_markers`). **Do not re-add a project-wide reference registry.**

- **2026-12-04 books were cut** (owner ruling 2026-11-27: only the blog, a website, is real).
  `chapters:` is an unknown `_site.yml` key, every project is a website that builds to `_site/`,
  and figures, tables, equations and sections number flat. Gone with it: `site/book.rs`,
  `site/chapter.rs`, the topbar, chapter drawer and pager, the `tali-book-*` CSS, the focus trap
  (the drawer was its last caller), `_book/`, `corpus/demo-book` and `corpus/tarn`. **Do not re-add
  a book format, chapter numbering or a chapter drawer.**

- **2026-11-13 search stays in books and goes from websites** (owner ruling; superseded
  2026-11-27, when search was cut from books too). A `_site.yml`
  project without `chapters:` has no search button, no `search-index.js`, no
  `TALIESIN_SEARCH_URL` and no Cmd-K binding, in `build` and the preview alike, and a standalone
  document ships no palette either. The owner: "It is more important in books, but I feel like my
  website has good enough navigation and so little content that you don't need the search bar."
  The blog has 19 pages and readers reach them through the nav and listings. Books keep all of it.
  **Do not re-add a search button or index to websites**, and do not let a corpus document pin one.
- **2026-11-13 chronological "read next" links for listing members were rebuilt and dropped the
  same day** (branch `fix/reading-layout`, commit 05156670; the owner reaffirmed the 2026-07-12
  ruling in 3c5f2d29). Date order between topic-diverse posts is meaningless and over-promises,
  and it also attached arbitrary links to project pages. Onward links are written by hand in a
  post's own text where a real connection exists. **Do not cherry-pick or build 05156670.**
- **2026-11-13 the Scholar block returned in minimal form, and `no-referrer` became preview-only**
  (owner request, on new evidence). The owner's analytics show Google Scholar sending readers to
  `/posts/Kruskal-Wallis-test/`, which Scholar indexed while the blog was built with Quarto; after
  wave 3 (758341d8) the live page carried no `citation_*` tags. A page with a title, a calendar
  `date:` and an author now carries five: `citation_title`, `citation_author`,
  `citation_publication_date` (`YYYY/MM/DD`), `citation_fulltext_html_url` (the `og:url`, only
  with `url:`) and `citation_language`. The author follows the 2026-08-02 page→site chain and never
  reaches the site title, and a dated page's byline falls back to the site author as well, because
  Scholar wants the name visible near the title. **Not restored, and not to be rebuilt on this
  evidence:** the Cite-this box, `doi:`/`venue:` (and the journal, institution and arXiv tags), the
  JSON-LD and `<link rel="canonical">`. `<meta name="referrer" content="no-referrer">` now ships in
  the preview only: its threat (281d5b89) was the preview's session token leaking through
  `Referer`, a built page has no token, and the tag made every linked site, the owner's GitHub
  included, count the blog's readers as direct traffic. A build leaves the policy to the host's
  header. (The `--host` token was cut on 2026-08-09, so the preview's tag guards no token today.)
- **2026-08-07 the devtooling frontier round, tiers 1-2 in one batch** (owner instruction: implement
  216, 217, 220, 222-226 rather than drop them). Detail in
  [2026-08-07-devtooling-frontier-audit.md](2026-08-07-devtooling-frontier-audit.md), which now
  carries a STATUS banner naming what is left of it (**item 221 and nothing else**). Four new
  modules rather than more `lsp.rs`, which is finding 9's advice taken without doing finding 9.
  - **216** `textDocument/references` (`lsp_refs.rs`) — the project-wide answer `taliesin/projectRefs`
    already computed, on the standard method. The open buffer wins for its own file, so an unsaved
    reference is in the list and a just-deleted one is not. Plus `textDocument/selectionRange`
    (`lsp_select.rs`): word → sentence → paragraph → **the folds `foldingRange` already draws** →
    document. Reusing the fold extents is what stops it being a second segmentation.
  - **217** `textDocument/codeLens` — **CUT WHOLE 2026-08-09 (wave R6); do not rebuild it.** Wave
    13 cut `taliesin run` out from under its ▶ Run Cell · Run Above buttons, leaving one ⚡ cached
    label shipped as a `Command` with an empty name, and the ground on record for keeping it —
    that `runcell.ts` proved a TypeScript lens would regrow in its place — was spent, because that
    file had already gone with the verb. `exec::cell_cache_keys` was extracted for it and went too.
    The 2026-07-18 DX audit's "make caching legible" item is **open again**, and the honest place
    for it is the preview, not the editor.
  - **220** the `check --explain` cause+fix went into the **hover**, under the token's own answer.
    Since 2026-11-27 hover repeats no diagnostic at all: VS Code shows a squiggle's message in
    the same hover box, so the echo printed it twice. **Do not re-add it.**
  - **222** the 3.17 pull model (`lsp_diag.rs`). **Push or pull, never both** — a pull client keeps
    those results in its own collection, so a server doing both doubles every finding. `resultId` is
    folded out of the project stat stamps + the buffer text, so `vscode-languageclient`'s 2-second
    workspace poll costs one `stat` per page and no render. `decorations.ts`'s `check --strict`
    subprocess-per-save (369 ms) is **deleted**, not extended: the badges read
    `vscode.languages.getDiagnostics()` now.
  - **223** `$/cancelRequest`, batch-scoped (drain before dispatch), which is the right shape for a
    synchronous server: the queue was the cost, not the 167 ms walk — so `workspace/symbol` needed no
    optimising. Plus `$/progress` on the workspace lint, reported per page. **`read_batch` must not
    read past `shutdown`**: `handle_shutdown` reads the channel itself for `exit`, and draining it
    made every clean teardown spend 30 s timing out.
  - **224** MCP `resources` + a `taliesin://diagnostic/{code}` **template** + `prompts` (one per
    `taliesin new` kind, gated on `NEW_KINDS`).
  - **225** `build-state` reaches the terminal (a cold kernel boot is announced; `▸ cell 3/12`), and
    a failed cell is **also** printed as `file:line: error[CODE]: …` — so the run task can finally
    carry `$taliesin`, which `runcell.ts` had recorded as impossible. `TAL-CELL-ERROR` vs
    `TAL-KERNEL` is decided by whether the cell produced output, which is exactly how the catalogue
    draws the line.
  - **226** `packages.rs`: `doctor --format json` emits the full manifest, and `_freeze/` records the
    digest each output was produced under, so a replay that crossed a `pip install --upgrade` says
    so. **The digest is deliberately NOT in the cache key** — that would bust the whole cache on any
    unrelated `pip install`; `#| cache: false` and `TALIESIN_NO_CACHE` remain the escape hatches. No
    `FORMAT_VERSION` bump: an old cache records nothing and is simply not compared.

- **2026-08-07 corpus completeness: `taliesin features corpus` reports 0 unused, and a test now
  enforces it** (closes 207 in full; the owner call was *pin*, not drop). The 15 it reported were
  four different things: **3 vacuous zeroes** (`hero.actions.text/href/primary` — the scanner
  descended one level and `actions:` is a sequence of maps at depth 2), **3 phantom catalogue
  entries** (`prp`/`exm`/`rem` survived in `XREF_LABELS` after the 2026-08-03 theorem retirement,
  reachable by nothing — not a theorem env, not a manual `{#prp-a}`), **2 by-design** (`csl`
  inert, `range` a `slider` alias) and **7 real gaps**. `features_cli.rs`'s
  `every_catalogued_feature_is_pinned_by_a_corpus_document` replaced the test that asserted the
  gap, so a capability landing without its pin doc now FAILS. **Closing the gaps found two
  shipping bugs neither the suite nor any audit had caught, because nothing exercised them:**
  `build --out` never copied `poster=`/`data-src=` assets (a built folder's poster and
  off-theme clip both 404'd, and the missing poster collapsed the element to the UA-default
  150px), and the book brand linked to a hardcoded `index.html` that a book whose `chapters:`
  does not start with `index.tmd` never emits (`corpus/theorem-book/`: dead title link on every
  page, both slots). Also new: `TAL-THM-KIND` — `theorems: shared:` validated its KEY but never
  its VALUES, so `shared: [theorem, lemna]` drew separate counters and `proposition` stayed
  accepted four days after retirement, both with a clean `check`.

- **2026-08-04 `::: {.debug}`, algorithm debug mode** (not a backlog item; requested directly).
  A `#| trace: true` `{python}` cell is recorded with `sys.settrace` in the warm kernel at build
  time; a `//| trace: true` `{js}` cell returns a generator drained client-side and **re-captured**
  when a `//| input:` control changes. One frame contract, two capture adapters, shared chrome in
  `assets/js/debug.js`: transport, a line cursor reusing `.tali-hl-ln-hl`, variables, call stack,
  stdout, four **closed-set** auto data views (numeric array → bars, other array/string → boxes,
  2-D → grid, in-range integer → labelled pointer caret), fullscreen, `.column-page` by default.
  Pinned by `corpus/debug/{sorting,leetcode,dp,custom-view}.tmd`; `site/showcase.tmd` shows binary
  search. **The step index publishes into a hidden `[data-tali-input]`, the same bridge `.scrolly`
  uses**. Stepping is a reactive input driven by a counter instead of scroll position, so no new
  reactive machinery. Load-bearing facts, all learned the hard way: the trace blob lands as a
  **SIBLING** of `.tali-debug` (the executor splices output as the next top-level block, never back
  inside the serialized composite div); `reads` **cannot** come from `settrace` and are derived by a
  per-line `Subscript` scan (an `AugAssign` target counts as a read, a plain `Store` target does
  not); a `line` event fires **before** that line runs, so `frame.line` is the line about to run and
  `frame.changed` describes what the previous one did; the trace rides as an `Output::Rich` blob so
  `_freeze` needed **no** change, but the traced flag had to be folded into the cache key or
  toggling `trace:` replays the old untraced output. `yield_scan.rs` refuses rather than guesses:
  a missed stamp costs a cursor position, an invented one would corrupt the cell. **`yield*` was
  the case the five adversarial tests missed** and it shipped broken through a whole-branch review;
  it now refuses that site. Non-finite floats must not reach `json.dumps` (bare `Infinity` is not
  JSON, and the widget vanished silently on any Dijkstra or DP cell using `float('inf')`).

- **2026-08-02 the adoption report and the two cuts it measures** (202, 203, 204, plus 201 and
  207's policy half, item now closed): `taliesin features <file|dir>` reports what a document uses and what nothing
  uses; `::: {.columns}`/`.column`/`ncol=` are **removed** for `{layout-ncol=N}`; `{{< dataset >}}`
  carries its own annotations and the `datasets:` key is retired. **Do not rebuild `features` on
  `vocab.rs`** (the offered-completions subset: 11 div classes where the validator has 16, and a
  shortcode list missing `input`/`dataset`, so it reports live features as unused) and **do not
  instrument the render to collect it** (the validator walk only sees divs that missed every
  feature class, and the warm incremental render is not a thing to tax for a report). **Do not
  re-file 204 as "derive it instead"** — its filed cause was false; the derivable half was already
  derived and the move was about shape, not redundancy. A withdrawn div class needs
  `RETIRED_DIV_CLASSES`: div classes are an OPEN vocabulary, so without it a leftover `.columns`
  gets **silence**, not a wrong hint (verified by mutation). A retirement trips **eight** gates,
  not six.
- **2026-08-02 the author-reported band + the scholar-block gate** (194-200): `citation_*` follows
  the page→site `author:` chain the Cite-this box and the JSON-LD already did (and stops at the site
  author, never the site title); the enlarged lightbox image closes the viewer; the top
  reading-progress bar, the mobile handle's bare grip and **sepia** are all deleted; the companion
  sidebar collapses; the project outline is in `chapters:` order. **Do not re-add the reading bar**
  (it duplicates the native scrollbar — ruling 2026-08-01, reversing 2026-07-06; `frac()` and
  `taliInitReadingProgress` stay, the resume pill and the book "Continue reading" slot live in the
  same function), **the TOC grip** (a bare 42x5 px bar is what read as "drag me"), or **sepia**
  (the a11y argument was made, considered and overruled). **Do not extend lightbox click-to-close
  to the video or the mermaid box** — a `<video>` click belongs to the native control bar and
  `.tali-lb-svg` is a pannable scroller. Withdrawing a theme needs **no migration code**:
  `theme.rs` validates the stored `tali-theme` against the allowed list and anything else reads as
  `auto`. 197's open design question was ruled in the build: a page `chapters:` never names is
  KEPT, flagged `listed: false` and grouped under `Unlisted`, while a website reports `book: false`
  and keeps path order. **`showCollapseAll` is unobservable from any extension API** (VS Code
  registers the per-view `collapseAll` command for every tree pane regardless; the tree view was
  later cut), the probe traps are in [LESSONS.md](LESSONS.md), and
  `crates/server/tests/reader_chrome_browser.rs` is where a reader-chrome browser pin goes.
- **2026-08-01 margin sidenotes + structured authors** (183, 184): a `[^note]` renders beside the
  line that cites it and there is **no gathered endnote section** (one copy, or all four text
  projections report every note twice). **Do not re-file the print fragmentation** — an in-flow
  printed note splits its paragraph at the marker; the fix is `float: footnote` in the print track
  (159) and it is recorded in `base.css`. **Do not "restore" the indexed affiliation form**: 184
  writes affiliations as NAMES and derives the superscripts, on purpose, so there is no
  `affiliations:` key and no index to desync. **Do not "simplify" the affiliation numbers back to a
  list marker** (an inline `<li>` has none). A pre-existing rail collision was fixed with it: on the
  two TOC grid modes any right-margin float, `.column-margin` included, drew on the rail's rows.
  Method lessons in [LESSONS.md](LESSONS.md); five of the two items' filed claims were false.
- **2026-08-04 `{pyodide}` WITHDRAWN** (MVP scope pass): client-side Python and its vendored
  15.7 MiB Pyodide+NumPy payload are **deleted**: runtime, enhancer, both cargo features, the
  corpus pin, the guide section, three `gates.sh` canaries and ~1,570 LOC of tests. **Do not
  re-add it.** The ruling was not size (item 205's cargo feature had already made a default build
  pay nothing): it was that the payload can only ever ship the stdlib + NumPy, since the tool does
  no network fetch, so the one workload that justifies a WASM CPython (`scipy`/`sklearn`) was
  designed out, leaving work `{js}` already does at zero marginal bytes. Adoption at withdrawal:
  author 0 / manual 1 / pin 1, and the marketing site never mentioned it. A withdrawn **cell
  language** needs a `RETIRED_CELL_LANGS` entry (`diagnostics/code_lang.rs`) for the same reason a
  div class needs `RETIRED_DIV_CLASSES`: fence languages are an OPEN vocabulary, so without one an
  author gets the generic "check the spelling", which is *wrong*: the spelling was right and the
  capability is gone.
- **2026-08-01 layout escapes** (181): there are **FIVE container modes, not three** (single-doc
  `body`, `body.has-toc`, `.tali-site-main`, `.tali-site-main.has-toc`, `.tali-book-main`). **Do
  not "simplify" the two TOC grids back to page-centred** — the rail is text with no background, so
  an escape grows LEFT there, right edge flush to the prose. `overflow-x: clip`, never `hidden`
  (which makes `<html>` a scroll container and kills every sticky element).
- **2026-07-31 print/PDF track** (159): `taliesin pdf` renders a typeset PDF *from the built HTML*
  via paged.js + CDP. **paged.js is load-bearing, not a fallback** (Chrome 150 implements `@page`
  margin boxes and `counter(page)` but NOT `string-set` or `target-counter()`, measured), it
  **cannot be driven from the Chrome CLI** (`--print-to-pdf` truncates at 2 pages at every
  `--virtual-time-budget`), and `auto: false` fires `config.after` **before** any pagination — stamp
  completion from the `preview()` promise. `eager_media()` exists because a paginated render never
  scrolls, so `loading="lazy"` images never load.
- **2026-07-31 reader affordances** (171, 172, 173, 56's backlinks half): live-HTTP mounts coverage,
  `publish --init`, the three C-READ/C-NAV affordances, and the first cross-chapter references either
  dogfooded book has carried. **Do not re-file C-READ-2's data half** (it is `{{< dataset >}}`, item
  176) and **do not re-file 173**. `corpus/tech-blog/custom.css` was deleted (finishing the
  2026-07-11 audit's `#custom-css-mostly-dead` prescription); item 173's `@view-transition` was cut
  2026-12-08 (see above); **do not re-add the two dropped prefetch mechanisms** (instant.page and CDN preconnects). *Reopened in part 2026-09-23:* the
  drop's reason (redundant with hover previews) died with 762a75f8, so a site build ships its own
  same-origin `prefetch` rule (`render/page.rs` `SPECULATION_RULES`); instant.page and CDN
  preconnects stay out. The
  rule became `prerender` on 2026-12-08 (see that entry above).
- **2026-07-30 long-running cells** (175a + 175b): a cell is capped on **silence**
  (`TALIESIN_CELL_SILENCE`, default 600 s) instead of wall-clock, and a running cell **streams its
  output**. **Do not re-add a wall-clock default** on the theory that runaways are unguarded: a
  streaming runaway never goes silent, and one that keeps printing new output is caught by the
  output caps. One that only redraws a line with `\r` is caught by neither, by design since
  2026-09-24: the caps count what the page keeps, and a progress bar that must run to completion
  keeps one line. It runs until the author stops it or sets `TALIESIN_CELL_TIMEOUT`, the same
  bargain as a long job that reports progress. Consecutive chunks of one
  stream now merge into a single output (measured: zero drift across the whole corpus).
- **2026-07-30 image optimization** (169): the build derives AVIF rungs behind a `_freeze/img/` cache
  and wraps the byte-identical `<img>` in a `<picture>`. **Do not re-file the WebP half** —
  `image-webp` encodes lossless only, so AVIF is the only pure-Rust lossy encoder. **Never depend on
  `ravif` directly** (it enables rav1e's `asm` feature, which hard-fails the release runners); use
  `image`'s own `avif` feature. `sweep_stale` deletes every output not in `keep`, and keep entries
  must be normalized — `image_derivatives_survive_the_sweep.rs` is the only test that catches it.
- **2026-07-30 editor scope completion** (`FEATURE-IDEAS.md` Session 3 ideas 75-80, 85): the editor
  scope is **CLOSED**. Ideas **67, 72, 74 and 83 were CUT on measured evidence** and **81 by owner
  ruling**; the only editor-surface idea still open anywhere is **86**, filed as item 175(d). The
  engine floor is `^1.101.0` with **`@types/vscode` pinned EXACTLY** (a caret resolves to latest and
  reopens the gap a test now closes).
- **2026-07-30 editor authoring gestures** (ideas 73, 84, 82): six paste/drop gestures,
  rename-repairs-references in both directions, clickable `file:line:` in the terminal. Two custom
  requests (`taliesin/insertEdit`, `taliesin/renameFileEdits`) hold every piece of `.tmd` knowledge;
  the TypeScript owns only the clipboard, the file write and undo grouping. **Do not re-file the
  ideas** or re-derive the four corrections written back into the ideas file. A pasted image lands
  *beside* the document (measured: 24 image refs beside vs 7 in a subdirectory).
- **2026-07-30 editor commands + dev panel** (165, 166, 162, 161): section move / heading promote,
  Format Document, the dev menu's edit annotations and the draft's per-section pass. **166's recorded
  blocker was rot** (`BlockOp::SetMeta` had always handled line shifts); the prose *reflow* is
  declined on measured grounds instead — 86 of 174 corpus documents are hand-wrapped, so there is no
  house style to enforce. `ctrl+shift+k` deliberately shadows `editor.action.deleteLines`.
- **2026-07-30 LSP editor ergonomics** (178, 177): inlay hints, folding, document highlight, selection
  ranges, plus visible math delimiters, with **zero new TypeScript** — the capabilities reach
  Zed/Neovim/Helix too. `didChange` is coalesced in a 120 ms window (measured: one publish on the
  largest guide page is 33 ms in a debug build, so debouncing alone sufficed and the anchor scan got
  no memo); `pending` is a **list**, or an edit to B discards the diagnostics owed to A.
- **2026-07-30 transclusion, datasets, site preview** (179, 180, 176, 160, 150): a chapter under a
  `_site.yml` previews as its *project*. **180 is closed by ruling** — all three inlay-hint kinds
  stay on by default.
- **2026-07-29/30 site bibliography + SEO board correction** (163, 168): `bibliography:` in
  `_site.yml`, merged UNDER each page's own, plus the unused-entry lint (site-wide by necessity).
  **168 was already shipped and the entry was rot** — `sitemap.xml`, `robots.txt` and the JSON-LD all
  emit; **grep `site/seo.rs` first.** `render_single_doc` now reads the nearest `_site.yml`'s key, so
  `preview post.tmd` and `preview <dir>` render one document.
- **2026-07-29 explorable cluster** (153-157): the cell-language registry with `{glsl}` as its proof,
  the `num` global (**keep it curated** — what a *drawing* cell needs, not a numeric library),
  `animate` + `point`, `tali.state`, and `tali.tex` / `tali.table` (**not** KaTeX-the-parser; only
  its CSS + fonts are bundled). The `animate` tick is a `type="number"` field, not `type="hidden"` —
  the latter hands every downstream cell the *string*. Two coverage illusions were deleted rather
  than shipped (the `animate` control was later retired).
- **2026-07-29 ruled-and-built batch** (101, 122, 71, 78, 149's buildable half, 18's doc halves, 41's
  `alt` half, 150's risk half): `LICENSE-OUTPUT-EXCEPTION.md` is an **additional permission under
  AGPL §7** covering what Taliesin *emits* (deliberately **no** per-asset licence headers); `check`
  names the interpreter it would use and still spawns nothing; both deck-on-touch behaviours; figure
  text on a data fill keeps its own colour.
- **2026-07-29 the demand tail's "LSP for language intelligence" line was DELETED as stale, not
  promoted** — `taliesin lsp` exists, the companion was rewritten as a thin client over it on
  2026-07-28, and the `#| label:` completion drift it cited is closed and pinned. **Do not re-file
  it.**
- **2026-07-29 first-hour + positioning** (144, 151, 87, 88, 94, 95, 96, 135, 136): eight CLI /
  diagnostic / LSP residuals, the two lying ui-audit probes, the first-run execution notice, and
  `docs/guide/using/choosing.tmd`. **Three filed causes were false.**
- **2026-07-29 `taliesin build site` no longer 404s its own CTA:** `site/build.sh` builds all 8
  projects into one tree, and **the ordering is load-bearing** — the parent build's `sweep_stale`
  deletes anything under the output dir it did not write, so a mount built first is silently swept
  away, and re-running `taliesin build site` alone afterwards puts you back to the broken tree.
  Pinned by `site_build_script.rs`.
- **2026-07-28 block model + docs gate** (138, 146, 143's path half): every block has exactly one root
  element; prose is gated against the tree rather than a needle list. **`notes/` is excluded from
  that gate and must stay excluded** — it is a dated record. (`docs/superpowers/` was the other
  exclusion until R6-1 deleted it on 2026-08-09.)
- **2026-07-28 deck harness** (112, 125, 113, 111): `deck.js` has a browser test; deck content is
  auditable at 0 violations across 100% of slides. It found **two shipped layout defects on its first
  run**, neither visible to any emission test. The eleven deck shapes 113 listed stay deliberately
  unbuilt.
- **2026-07-28 honesty + build cost** (91, 110, 115, 119, 126, 134, 143): `chromiumoxide` is an opt-in
  `headless-js` feature, off by default; not linting `draft:` pages is **ruled correct** and the
  defect was the silence; the ACR is published; the live detection list is in LESSONS.md.
- **2026-07-28 verified sweep** (85, 86, 97, 98, 99, 114, 123, 130): a `theme:` extension bundle is
  contained; no built page fetches off-origin; a shortcode source is a path, not a URL; both
  `jsconfig.json` include lists are globbed.
- **2026-07-28 critique-round client/LSP/manifest** (139, 140, 141, 142): rename validates the new
  name; `toc_html` stopped double-escaping an explicit heading id; the Cmd-K palette locks the
  background scroller; the web manifest stops shipping Taliesin's brand. **The splash colour is
  deliberately one light value** — a manifest cannot express an OS-conditional colour.
- **2026-07-28 reader cost** (150's Phase B half, 137, 124): the body typeface ships as
  content-hashed files, not base64 in the render-blocking sheet (**125 KB gzipped off every page's
  critical path**); the three conditional blobs are written only when something links them.
- **2026-07-28 publication readiness** (84, 89, 90, 92, 93): `tools/gates.sh`, `CONTRIBUTING.md` with
  the inbound relicensing grant, `ci.yml` + `release.yml` **guarded inert until the repo is public**,
  the measured install expectation and platform matrix, and "Coming from Quarto".
- **2026-07-28 launch blockers** (79-82, 109, 117, 118, 120, 121, 127, 128): `mounts:` is contained;
  `check` does not spawn a project-supplied interpreter; `--no-exec` covers `{js}`; a deck in a site
  is validated; comma fences highlight; a migrated link gets a did-you-mean. **`--no-exec` is
  deliberately NOT a sanitizer** (2026-07-03 CSP ruling).
- **2026-07-28 item 83 — the five pre-relicence MIT tags are deleted** (owner-approved; none had ever
  been pushed). All five commits stay reachable from `main`. **Never tag before the licence is
  settled**, and cut a release tag only from a tree whose `LICENSE` matches `Cargo.toml`.
- **2026-07-27 item 76 — a book has no right-rail TOC** (owner ruling, reversing 2026-07-06). The gate
  is `Site::page_toc`, ahead of the page's own `toc:`. **Do not re-scope as "give books their TOC
  back" or as "delete the rail everywhere"** — websites and single documents keep it.
- **2026-07-27 item 77** (the 72-75 residuals): shortcode arguments linted against a closed
  vocabulary; `TAL-SHORTCODE` is its own WARNING family; `favicon:` resolves like `logo:`. **A book
  with neither title nor logo still emits no brand link, deliberately.**
- **2026-07-27 mutation campaign** (58-69): every measured survivor in `crates/core`'s five
  post-07-18 files, the ten `crates/server` files and `lsp_nav.rs` is triaged and pinned. **Do not
  re-run it against the same scope.** Method in [LESSONS.md](LESSONS.md).
- **2026-07-27 item 66** (`404.html` links the shared `_assets/` bundle; its hrefs are root-absolute
  on purpose) and **item 67** (the `~/.local/bin/taliesin` launcher exits early for `__complete` only,
  24.3 s → 0.024 s per tab press; **`completions` is deliberately NOT exempt**).
- **2026-07-26 deck weight + headless bounding** (52, 55): a site deck went 4.6 MB → 7 KB via a
  separate `deck.<hash>.{css,js}` pair. **A deck cannot link the page's `app.js`** — `search.js` would
  steal Cmd-K. The standalone artifact stays 4.4 MB and self-contained on purpose.
- **2026-07-26 path parity** (50, 51, 57): `render_single_doc` decides the single-document containment
  root once (nearest `_site.yml`, **never `.git`**); `TOC_SHEET_MARKUP` is the one copy all four
  assemblers emit. **Do not re-scope as "give the single-file build the inferred root"** — that is a
  revert of `9359a2c`.
- **2026-07-26, earlier**: migration UX (53, 54); the mobile batch (42-49); owner rulings 24, 17 (book
  breadcrumb ruled **no**) and 2 (deck presenter tools declined); reporting surfaces 39, 40; demand
  probe #4 (`corpus/analyst`); AP1-R1 and DOCS-2/3/4/5.
- **2026-07-25 and earlier, closed:** AP7-1..5 (a11y), AP3-1, AP11-1 (`TAL-KERNEL`), DIAG-1, DOCS-1,
  AP3-3, PA-M3, PA-M13, PA-H1's residuals, the backlink-context + resume batch, book wayfinding, the
  hardening batch, book-level `theorems:`, live-executor mounts (F-04), book-aware `read`, AP8-1's
  output scrub, DET-1, the DX audit batch, `taliesin lsp`, DX17(a)+(b), the deck audit, the polish
  audit batch, the PMF builds, corpus coverage, the machine-facing audit, AI-native packaging, the
  R/Python ANSI leak, ungraceful-death reaping, and the `assets/js` `tsc` gate.

### Numbers retained, never reused

Each closed by a ruling or folded into another item, kept so a later round does not re-derive them.
**189 was issued twice** and the collision was fixed 2026-08-01: `{{< pdf >}}` + `license:` (Tier 3,
filed 2026-07-31) **keeps** 189, because
[2026-07-31-research-publishing-survey.md](2026-07-31-research-publishing-survey.md) names it as
"189 in Tier 3" and that file is a dated record that must not be rewritten. The scholar-block item
(filed 2026-08-01, P1) was the later claimant and **became 194**. This is the one sanctioned
exception to "never renumbered": two live items sharing a number is worse than one moving.
**25** — the pre-public flip procedure, folded into **100** (its options (a)/(b)/(c) were settled by
that ruling). **116** — the positional cascade vs a Python DAG, CLOSED, do not build; reactivity is
marimo's well-made claim while reproducibility is unclaimed by anyone, so tell the cascade story
instead. **132**/**133** — R8's value-stream pricing; a deck's defects are found by an *audience*,
the latest and most expensive point in the stream. **145** — retired into 137. **147** — retired
into 101. **151** — closed 2026-07-29. **182** — hover previews for citations and cross-refs; **filed
2026-07-31 against a false measurement and deleted 2026-08-01 unbuilt**, because `site/hover.rs` +
`code-enhance/12-link-preview.js` shipped it on 2026-07-06 (server-rendered, cross-page, with section
headings deliberately excluded).

### Decided against

- **2026-09-24 code-cell DX brainstorm, killed after adversarial review.** Detail, the parked
  ideas and their revival triggers are in
  [2026-09-24-code-cell-dx-brainstorm.md](2026-09-24-code-cell-dx-brainstorm.md). Do not re-file:
  - an inspector for a `{js}` cell's discarded return value: DevTools already does it;
  - stderr as an author-only channel dropped from builds: it strips truncation markers and real
    warnings from published pages;
  - a pre-run check of `{python}` imports against the interpreter: a second interpreter path with
    known false positives, and `_freeze/` restores upstream cells anyway;
  - "why did this cell re-run": the warming chip and the per-cell badges already say it;
  - runtime failures pushed into the editor from TypeScript: a second diagnostics publisher
    outside Rust;
  - a `viewof` value that survives editing its own cell: `{{< input >}}` already keeps it;
  - an ETA and an OS notification for long runs: no post runs longer than 3 s;
  - defaulting `{js}` cells to `echo: false`: `echo` is inert there (the inert-option warning
    says so);
  - keeping auto-import edits from forwarded completions: they are off in Pylance's default;
  - formatting a cell through the shadow: the author's layout is deliberate, and a reformat
    re-runs every downstream cell.
- **`listing: type: grid`** (cut 2026-09-24): its CSS went on 2026-08-15 with the ruled-list
  redesign, after which it rendered exactly like `list` while the guide promised tiled cards.
  The parser no longer reads it (`parse_listing_spec_no_longer_reads_type_grid`); a listing is
  one ruled list, and `list` is the only value that shows thumbnails.
- **The reader's code download** (C-READ-2's code half, `render/repro.rs`): **cut 2026-08-14 on the
  owner's call, out of scope for the MVP.** The whole feature went — the module, the `.tali-repro`
  CSS, the search-index skip and `REPRO_BLOCK_ID` with it, plus the manual's "Running it yourself"
  section (now a bullet in `reading.tmd`'s cut record). It worked and was well argued; it was still
  permanent chrome on every computational page offering source the page already shows. **Do not
  re-add it**, and note the whole of C-READ-2 is now closed (its data half was `{{< dataset >}}`,
  itself removed 2026-08-02).
- **"Adjacent slides bleed into the deck's letterbox" (DT-5, filed and RETRACTED 2026-07-27):**
  **false — the letterbox is empty.** The probe intersected each neighbour with the **viewport**
  instead of with its **clipping ancestor**. **Do not re-file it from a rect measurement**; the only
  valid evidence is a rendered pixel.
- **Deck presenter tools** (one-command publish, laser/spotlight, auto-advance): declined 2026-07-22
  and **re-declined 2026-07-26** on the same grounds — no real speaker ask. Revive only when the
  author actually presents from Taliesin. (`footer:`/`logo:` from that item did ship.)
- **A prose reflow / hard-wrap formatter** (2026-07-30, item 166): 86 of 174 corpus documents are
  hand-wrapped and 379 prose lines pass 100 columns, so there is no house style to enforce. The
  render-identical subset shipped instead, gated by `formatting_the_whole_corpus_renders_identical_html`.
- **WS op-message batching** (declined 2026-07-25 **on measurement, premise confirmed**): the worst
  case is 55 ops in one frame, but a warm edit is 32.2 ms of which the diff is 0.94 ms, so batching
  saves ~220 bytes on a 32,303-byte payload. Reopen only if render cost drops far enough that framing
  is measurable.
- **Item 29's reduction residuals R1 + T2** (closed 2026-07-25 without code): R1's `text_content` /
  `indexable_text` fork is deliberate and equalizing them would leak raw entities into `llms.txt`;
  T2's "three modules pre-scan" is partly rotted.
- **Deck-motion, whole item** (detail: [2026-07-24-deck-motion-audit.md](2026-07-24-deck-motion-audit.md)):
  Option A + residuals shipped; **(3) no-change** ruled; **(4) Option C (shared-element FLIP)
  declined — do not re-cost it a third time**. A coverage-weighted refinement of (5) measured *worse*.
- **A separate per-page outline artifact for the book drawer** (declined 2026-07-25 while building
  it): the index it would duplicate is already lazy-loaded on every page.
- **`drawer-typeahead`** (declined 2026-07-25): Cmd-K plus the drawer's collapsible outline covers it,
  and a second search-like box beside a Search button is a discoverability smell.
- **A "~N min read" label on a book chapter** (2026-07-25): `prose::word_count` excludes fenced code
  and math, so a code-heavy chapter is understated — and reading code is *slower* than prose, so the
  error goes into a promise about the reader's time in the wrong direction. (`is_article` is
  test-pinned; do not touch it.)
- **Flipping a book chapter's label to prefer `title:` over its `# H1`** (resolved 2026-07-25):
  measured across every book in the repo, only 3 of 48 chapters differ and in 2 the `# H1` is the
  *better* nav label. Resolved as documentation, not code.
- **CAD-as-code** (`{openscad}` / CadQuery cell → live 3-D preview; researched 2026-07-23, NOT built):
  technically feasible and legally green, killed on **demand**. **Do not bundle openscad-wasm (GPL).**
  Five named revisit triggers in [2026-07-23-cad-as-code-research.md](2026-07-23-cad-as-code-research.md).
- **2026-07-22 rulings:** DX16 update-nudge = **skip** (a version check is network egress that
  undercuts the offline-first identity); cross-ref label i18n = **defer**; item 9's design questions
  documented as intentional.
- **2026-07-12 wishlist cut to `FEATURE-IDEAS.md`** (revive only when a corpus doc needs one):
  cross-revision diff, repro manifest, List-of-Figures/Tables/Theorems, interactive tables,
  line-level code xrefs, image `dark=`. Reader text-size/line-spacing controls declined (a11y-exempt
  substrate in `14-reader-prefs.js`).
- **TODO / FIXME surfacing** (owner ruled 2026-07-10): no `level` concept exists, so a TODO warning
  would fail `check` on every draft. If revived, a preview-only `Diagnostic::info` beats re-plumbing
  a real `level`, and the scan must NOT reuse `prose::strip_inline`.
- **AI-native leftovers declined 2026-07-16:** `check --online` citation resolution, the
  numeric-claim-without-citation hint, and a per-page text/JSON sidecar.
- **Refuted by measurement (do NOT re-scope):** heading demotion **already ships**; `build` does not
  leak forkserver subtrees; the warm pool booting Python on prose-only builds is hygiene, not
  latency; dev attributes are 0.29% of page bytes; a `--version -dirty` marker is
  stale-by-construction; the `assets/css` stale-embed claim did not reproduce (re-verify for
  `assets/js` before any touch-render workaround); include symlink-loop SIGABRT does not exist;
  **decks pass path parity outright**, and `mounts:` differs from direct serving by 4 bytes.
- **`_redirects`/`_headers` preserved, never generated** (`build.rs` treats them as author-placed
  deploy metadata; `crates/server/tests/it/build_output.rs` pins it).
- **Gate the gate:** a drift test that cannot fail is worse than none. Any new drift gate must be
  mutation-checked against exactly the shape it guards.
- **Library outsourcing decided against** (each verified vs the invariants): hayagriva/biblatex,
  schemars, jsonschema, morphdom/idiomorph, similar/dissimilar, clap, owo-colors, slug, html-escape,
  lightningcss/palette, IntersectionObserver/scrollspy libs, deck micro-helpers. Keep `two_face`
  extras filling gaps only (the bundled syntect set is consulted first and must win).
- **Reading-first defaults, research-validated keeps** (do NOT "fix"): serif body for long-form screen
  reading; ~70ch measure `--tali-maxw: 46rem`; right-rail scrollspy + width-gated sidenotes; scroll
  (not pagination) book reading; ship REAL bold/italic faces, never synthesized.
- **2026-07-06 decisions:** book pager stays bottom-only; book page-TOC fix-in-place, keep both nav
  surfaces; xref graph tool removed; focus mode stays ephemeral; deck overview keeps per-slide
  backgrounds; dev-menu + `#tali-progress` + reading-progress bar stay three separate signals
  (**the reading-bar half was REVERSED 2026-08-01 and the bar was DELETED 2026-08-02.** The other
  two signals are unaffected and stay separate.)
- **2026-07-18 PMF re-derivations:** the reader "Cite this" box (D70) was REVIVED and shipped as B1;
  the deck desktop "async handout" reading view stays CUT (do not re-open without a fresh ruling).
