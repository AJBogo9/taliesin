# Taliesin backlog

Open tasks only: delete an item when it lands. What must not be rebuilt or re-filed is in
[DO-NOT-REBUILD.md](DO-NOT-REBUILD.md). Item numbers are stable and never reused. Older notes,
audits and the roadmap are in git (`git show 30b8c1cd:notes/<file>`).

## Open items

100. **Confirm `AJBogo9/taliesin-old` is gone, then delete this item.** It held the un-rewritten
     history that ruling D-8 forbids keeping on GitHub. On 2026-09-24 `gh repo view
     AJBogo9/taliesin-old` could not resolve it and `gh repo list AJBogo9 --visibility private`
     listed only `taliesin-private-archive`, so it looks deleted; the author confirms.

228. **Tables default to the text column; the wide band becomes opt-in** (owner request,
     2026-10-10). `base.css` lists `table` among the band occupants, so every top-level table is
     fitted up to the band and spills past the prose on both sides. The owner wants the measure
     as the default. Touch points: drop `table` from the two `:is()` occupant lists (the
     `grid-column: var(--tali-band-span)` rule and the `justify-self: var(--tali-band-anchor)`
     rule), rewrite the "A `table` is fitted" paragraph of the FILLED versus FITTED comment, and
     drop `("table", "a data table")` from the occupant assertion in
     `crates/core/tests/layout_escapes.rs` (its `--tali-band-anchor` message names a table too).
     The opt-in should already exist: a table inside `::: {.column-page}` is a child of a filled
     band div, so it fits up to the band; check where it sits (it may hug the band's left edge
     rather than centre). The comment's cost measurement (36 of 39 tables squeezed at the
     measure, 2026-08-19) was taken on the four taliesin.sh sites, which are gone; the blog is
     what this change affects now. After it lands, delete the two bare `::: {}` wrappers in
     tech-blog's `site/projects/taliesin/index.tmd`, which work around this today.

230. **Comment pass** (owner approved 2026-11-27). About a third of the render pipeline
     is comments, many telling a decision's history ("used to X until 2026-08-15"), which git holds.
     Keep each comment's reason and any invariant it guards; drop the history. No behaviour change.

231. **Split the files that hold two or three jobs**:
     `render/mod.rs` (orchestrator; bundled assets; HTML string toolkit), `kernel.rs` (transport;
     output buffering and HTML), `build.rs` (args; orchestration; output tree), `site/mod.rs` (link
     checks; listings), `serve/mod.rs` (server plumbing; CLI
     helpers), `includes.rs` (expansion; the publication rule). Moves only, so lower priority.

232. **Test-suite architecture pass** (audit 2026-12-04). The tests (1,644 Rust tests, about 58k
     lines, 60% of the Rust) grew fix by fix and never had the code's accretion pass: tests sit
     where they were written, every integration test file is its own binary (75 in all),
     helpers were copied, and one property is often pinned at three layers. No behaviour
     change; a test is deleted only together with its feature (the ordering rule).
     - **The target is the placement rule** in CLAUDE.md under "Gates".
     - **Hazards first** (test code only):
       - Every live-kernel test takes its interpreter from `testutil::live_python()`, which
         fails under `TALIESIN_REQUIRE_KERNEL`. Today 14 tests in `exec.rs` and 3 in
         `serve_site/mod.rs` skip green whatever the gate says, and `kernel.rs` repeats the
         check inline in each test.
       - One temp dir with Drop cleanup per crate, replacing over 50 helpers and inline copies,
         most of which leak their dir when an assert fails.
       - `exec.rs`'s hang-probe script becomes `exec sleep 300`, so `kill_on_drop` kills the
         sleep and no orphan holds the build lock.
       - The 60 ms median in `a_save_reaches_its_open_page_without_a_fixed_wait`
         (`serve_site/mod.rs`) moves to live-edit-bench, which measures the same path.
       - Find why live-kernel tests lose their kernel when three suites run at once
         (2026-12-04: two copies of the server bin plus a core suite; `ZmqError ... Not
         connected to peers` in five `kernel.rs` tests, a kernel gone before an `exec.rs`
         cell ran, and "an owned kernel has a pid"). Not a port clash: `start_with_retry`
         re-rolls those. `.githooks/pre-push` runs the workspace suite without the build
         lock, so a push next to another suite meets it.
     - **One integration binary per crate** (`tests/it/main.rs`, a module per topic), after the
       hazards. `gate_script.rs` walks `crates/` and the canary grep accepts a module prefix;
       re-run `./tools/gates.sh` to confirm. `crates/core/tests/cwd.rs` stays a binary of its
       own: its tests move the process working directory.
     - **Moves**, alongside 231 (both move code):
       - `render/tests.rs` (260 tests, one flat list in the order they were written): the ~85
         that read bundled CSS/JS and never render go to one theme-assets module with one
         stylesheet reader; ~55 single-module tests go next to their module (tag walker, divs,
         line passes, `strip_tags`, `humanize_date`); the rest become topic `mod`s.
       - `lsp.rs` keeps its ~20 session tests (lifecycle, cancel, coalescing, partials,
         watchers). The ~33 that test a provider through a JSON-RPC session become direct
         calls next to the provider.
       - `serve/mod.rs::protocol_contract` splits by subject; its `client.js`/CSS greps join the
         assets module.
       - Repo checks (`gate_script`, `output_exception`, `third_party`, the repo scans in
         `retired_names`, the README check, `kernel_start_is_retried`, `lsp_source_hygiene`, the
         watcher-glob check against `client.ts`) become one `repo` module.
       - Server files merge by verb: the three kernel-missing files (one fixture), the three
         exit-code files (`strict_robustness`, `error_severity_fails_build`,
         `structured_build_errors`), the six `build --out` files, and the small CLI files
         (`help_cli`, `version`, `init_cli`, `doctor_cli`, `missing_input_suggests`).
     - **Overlaps to fold** into one primary test each: theme control removed (4 tests),
       duplicate ids (4), the leading-h1 title fallback (3), argument grammar per verb (one table
       across verbs), reproducibility (4 tests, one shared tree comparison), the lone-CR tests in
       six `lsp_*` files (ban `.lines()` in `lsp_source_hygiene` too, then keep `lsp_pos`'s test
       and one wiring test). `exec.rs` tests that start a kernel to check planning or event order
       (`cell_state_reuses_earlier_cells_and_reruns_only_the_edited_last_cell`, the progress-sink
       tests) move to the fake-kernel planner.
     - **Leftovers**: the search-index prose in `build_reproducibility.rs`, `19-book-outline.js` in
       `render/tests.rs`, the dead `_extensions`/`expected` skips in `corpus.rs` and
       `corpus_manifest.rs`, book names in fixtures, and `dx11_tests` plus the audit ids in test
       names and comments (with 230).
     - **Decided 2026-12-04** (the owner delegated these):
       - Delete the `Suggestion` severity together with its tests. Nothing has emitted it since
         2026-08-20; only `lint.rs`'s hand-built values keep it alive. `--strict` stays
         accepted: plain `build --strict` still fails on warnings, and with `--check-only` it
         then changes nothing, so the tech-blog's gate (`build site --check-only --strict`)
         keeps working. Drop "fail on advice" from the help text and CLAUDE.md's command list.
       - Delete the gone-pins for CSS that was never a vocabulary term (`sepia_is_gone…`,
         `the_dev_menu_lost_the_five_panels…`, `…cut_12_landed`).
       - No more HTML snapshots: the byte diff of the built blog taken at each cut does that job.
     - Not planned: tests for `web-client/` (ruled FA22), or a sweep over the 590 `.contains(`
       checks in `render/tests.rs`. Convert a check to `render::tags` / `render::attrs` when it
       moves and it asserts an element or attribute.
     - **Start after `cut/unused` merges.** The counts above are from main at a41da7b9. That
       branch deletes `hero.rs`, `xref_cell_label_targets.rs` and `out_dir_mermaid.rs` and edits
       about twenty more test files, so re-count before starting.

233. **`corpus/tech-blog/index.tmd` has drifted from the blog's home page** (found 2026-12-04).
     The corpus copy is a title only; the blog's `site/index.tmd` sets `title-block-style: none`,
     lists the four newest posts (`listing:` with `max-items: 4`) and opens with an `.intro` div
     and a photo. So the home page's listing is not under test. Bring the front matter and the
     listing across, leave the photo out (the corpus carries no large media), and check what
     `crates/core/tests/tech_blog.rs` asserts about the home page.

## Code cells: kept by review, not built yet

From the 2026-09-24 code-cell DX brainstorm, whose parked ideas (each with a revive trigger)
are in `git show 30b8c1cd:notes/2026-09-24-code-cell-dx-brainstorm.md`. Each of these is small,
and each problem was confirmed in the code on 2026-09-24:

- **Stop at the first failing Python cell.** Later cells get a NOT_RUN "the cell at X raised"
  placeholder. Measured: one typo gave 3 tracebacks. Two corrections from review: keep the
  failed cell in `ran`, and do not count a truncation marker as a failure. The audit session
  declined it as a behaviour change, so it is the author's call.
- **Name the exception in the cell-error line** (`NameError: name 'grid' is not defined`), and
  in `--format json`. The file and line are there now; the text is not.
- **`//# sourceURL=` per `{js}` cell**, named after `//| name` or its ordinal, with no padding,
  so DevTools stack frames and breakpoints name the cell.
- **Dev-panel cell-error rows open the cell in the editor** (`openSource`, `client.js`), the
  same way diagnostic rows do.
- **Delete `tali.container` and `tali.invalidation` from `makeApi`.** They duplicate the cell's
  parameters and have zero uses.
- **A `TaliCell` typedef on `makeApi`**, checked by the assets `tsc` gate and served to the
  shadow, so `tali.` completes members. Today `tali` is a parameter typed `any`.
- **Grammar:** map markdown-basics' embedded languages (Ctrl+/ in a ```` ```sh ```` fence gives
  `#`, not `<!--`), and remove the alias rot (`javascript|ojs` painted as a live `{js}` cell,
  `\.?`) along with the dotted `{.lang}` read.
- **`doctor`'s install line spells `uv pip install --python ...`** when the venv is a uv venv.
- **Blog:** replace the six hand-built slider/select `viewof` cells with `{{< input >}}`, and
  add one line to the blog's CLAUDE.md so the pattern does not come back.
- **An author-side Claude Code hook** in the blog's settings that runs
  `taliesin build <file> --check-only --format json` on every `.tmd` an agent edits
  (about 0.25 s).
