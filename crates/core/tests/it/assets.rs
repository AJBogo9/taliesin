//! The bundled stylesheets, the shipped SVGs and the corpus's 3D scene helper.

use crate::support::{has_tag, repo_root};
use std::fs;
use std::path::{Path, PathBuf};

// Layout escapes after the reading grid (2026-08-15): `::: {.column-page}` is a NAMED GRID
// COLUMN, not a centring formula, so what this file pins is that there is one grid, that the
// escape spans the wider band, and that the band preserves the cap the formula carried. The
// three near-identical copies this file used to compare against each other are gone, and
// comparing them was the whole reason it was long.
//
// **Why these pins are on the stylesheet source rather than a rendered page.** The escape
// has no render path at all — it is a plain class on a plain block, which is the whole point
// of the design — so every load-bearing decision lives in CSS. Asserting on a rendered page
// would also walk straight into the inlined-asset trap: every Taliesin page inlines the whole
// stylesheet, so `page.contains(".column-page")` is true on a page that renders no escape.

fn css(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/css")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{} unreadable: {e}", p.display()))
}

/// The sheet with every `/* … */` stripped, for the checks that assert an ABSENCE. A
/// stylesheet that explains why a spelling was abandoned necessarily contains that spelling,
/// so a bare `!contains` fires on the explanation and the gate can only be satisfied by
/// deleting the reason. Same failure as reading the occupant list out of the comment above
/// it, in the other direction.
fn decls(name: &str) -> String {
    let src = css(name);
    let mut out = String::with_capacity(src.len());
    let mut rest = src.as_str();
    while let Some(open) = rest.find("/*") {
        out.push_str(&rest[..open]);
        rest = match rest[open..].find("*/") {
            Some(close) => &rest[open + close + 2..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

fn render(src: &str) -> taliesin_core::RenderedDoc {
    taliesin_core::render_document_scoped_with_site(src, Path::new("."), None)
}

/// The escape must reach the page as an ordinary block, carrying the block attributes every
/// emitted block owes (`corpus.rs` enforces the general rule; this is the specific one), and
/// it may not trip the closed-vocabulary did-you-mean that fires on a misspelled `:::` class.
#[test]
fn the_escape_class_renders_as_a_plain_block_and_is_known_vocabulary() {
    let doc = render("---\ntitle: T\n---\n\n::: {.column-page}\nWide.\n:::\n");
    let body = doc.body_html();

    assert!(
        has_tag(&body, "*", &[("class", "column-page")]),
        "`::: {{.column-page}}` must emit a block carrying that class: {body}"
    );
    assert!(
        body.contains("data-block-id") && body.contains("data-sourcepos"),
        "an escape is a normal block, so it keeps click-to-source and the incremental \
         swap: {body}"
    );
    assert!(
        doc.warnings.is_empty(),
        "the class is in the live vocabulary, so it may not warn: {:?}",
        doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );

    // The control: the gate is only a gate if a near-miss still warns.
    let typo = render("---\ntitle: T\n---\n\n::: {.column-pag}\nOops.\n:::\n");
    assert!(
        typo.warnings
            .iter()
            .any(|w| w.message.contains("column-pag")),
        "a near-miss must still be caught: {:?}",
        typo.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );
}

/// The escape is a grid span. If it ever goes back to computing a margin, this fails.
///
/// `pre` shares the span with the author's opt-in class, and that is the point rather than a
/// convenience: at the measure a code block fits 55 columns inside its own padding against
/// PEP 8's 79, so code that did not opt into anything still has to leave the prose column.
#[test]
fn the_escape_is_a_grid_span_not_an_arithmetic() {
    let base = css("base.css");
    assert!(
        base.contains("grid-column: var(--tali-band-span); }"),
        "the band\'s occupants must take one named span through the one token"
    );
    assert!(
        !decls("base.css").contains("margin-left: calc("),
        "an escape computed from a margin is the formula this grid replaced"
    );
}

/// EVERY WRAPPING OF A CODE BLOCK REACHES THE BAND, not just a top-level fence. This is the
/// regression that motivated the 2026-08-19 pass: the occupant list named `pre` alone, and
/// `> :is(…)` is a CHILD combinator, so a `#| code-fold: true` cell (inside `<details>`), a
/// `#| lst-label:` listing (inside `<figure>`) and every cell output (inside `.tali-output`)
/// silently rendered at the bare measure — 55 columns. Measured at 1600px before the fix:
/// `corpus/tech-blog/posts/em-algorithm` rendered its folded cell 640px wide with 546px of
/// content behind a horizontal scrollbar, on a page whose other code blocks were 960px.
///
/// A unit test cannot see a scrollbar, so what is pinned is the list. Each name here is a
/// wrapper the renderer really emits (`render::emit` for the fold, `render::figure` for the
/// listing, `render::divs::output_slot` for the output slot).
#[test]
fn every_wrapping_of_a_code_block_reaches_the_band() {
    let base = css("base.css");
    // Read the SELECTOR only, never the comment above it: `pre` is a substring of "prevent"
    // and a prose gate that its own explanation satisfies is not a gate.
    let at = base
        .find("grid-column: var(--tali-band-span); }")
        .expect("the occupant rule exists");
    let head = &base[..at];
    let start = head
        .rfind("> :is(")
        .expect("the occupant list is an `:is()` argument list");
    let rule = &head[start..];
    for (name, why) in [
        ("pre", "a top-level fence"),
        (".column-page", "the author\'s opt-in escape"),
        ("details.tali-code-fold", "a `#| code-fold: true` cell"),
        ("figure.tali-listing", "a `#| lst-label:` listing"),
        (".tali-output", "a cell\'s output"),
        ("table", "a data table"),
    ] {
        assert!(
            rule.contains(name),
            "`{name}` ({why}) must be in the band\'s occupant list, or it renders at the \
             55-column measure:\n{rule}"
        );
    }
}

/// A CODE BOX IS AS WIDE AS ITS CODE AND NO WIDER. The band is a CEILING, not a size: a box
/// takes its longest line, floored at the measure so a two-line snippet still lines up with
/// the prose, and capped at the band. Filling was the rule until 2026-08-19 and made a
/// `author: "Ada Lovelace"` snippet a 1136px slab.
///
/// Two things are pinned because both were bugs in the fitting attempt this reinstates.
/// The floor is `40rem` and NOT `var(--tali-measure)`: the token is `32em` OF THE BODY FACE
/// and an `em` inside a `pre` is the MONO size (18.4px), so the token resolved to 589px
/// against the 640px it names. And it is `min()`ed against `100%`, because a bare 40rem
/// min-width outranks `max-width` (CSS 2.2 section 10.4) and would overhang every viewport
/// narrower than the measure.
#[test]
fn a_code_box_is_as_wide_as_its_code_and_no_wider() {
    let base = css("base.css");
    assert!(
        base.contains("width: max-content; min-width: min(40rem, 100%); max-width: 100%; }"),
        "a code box must be fitted to its content, floored at the converted measure and \
         capped at the band"
    );
    assert!(
        !decls("base.css").contains("min-width: var(--tali-measure)"),
        "the floor must be the CONVERTED measure: `em` inside a `pre` is the mono size, so \
         the token resolves to 589px and silently means something else here"
    );
}

/// ...but the author's own escape and a diagram's frame stay FILLED, and the two reasons are
/// different. `.column-page` is the author writing "make this wide", which fitting would
/// refuse. A diagram figure is the box that BOUNDS an oversized diagram, so fitting it to its
/// contents would be circular and would restore the clipping the band was widened to fix.
///
/// Both rely on `justify-self`'s own default rather than a declaration, so what this checks
/// is an ABSENCE: neither may appear in the fitted rule's selector.
#[test]
fn the_author_escape_and_a_diagram_frame_still_fill_the_band() {
    let base = css("base.css");
    let at = base
        .find("width: max-content; min-width: min(40rem, 100%); max-width: 100%; }")
        .expect("the fitted rule exists");
    let head = &base[..at];
    let start = head
        .rfind("> :is(")
        .expect("the fitted rule selects an `:is()` list");
    let selector = &head[start..];
    for name in [".column-page", "figure.tali-figure"] {
        assert!(
            !selector.contains(name),
            "`{name}` must NOT be fitted; it fills the band:\n{selector}"
        );
    }
    for name in [
        "pre",
        "details.tali-code-fold",
        "figure.tali-listing",
        ".tali-output",
    ] {
        assert!(
            selector.contains(name),
            "`{name}` must be fitted to its content:\n{selector}"
        );
    }
}

/// THE BAND IS ONE WIDTH IN TWO POSITIONS. The side tracks are re-split rather than resized,
/// so a code block is the same size on a page with a margin note as on one without and only
/// its anchor moves. Pinned on the spellings because both are `calc()` over the same token:
/// a number parsed out of either one could agree with this test while disagreeing with the
/// band it is supposed to be half of.
#[test]
fn both_positions_of_the_band_are_the_same_width() {
    let tokens = css("tokens.css");
    let base = css("base.css");
    // Free page: the band straddles the measure, so each side is half of what is left over.
    // 40rem is `--tali-measure` (32em of the 1.25rem body) converted once, as tokens.css
    // already does for the note tracks — an `em` here would resolve against the root 16px.
    for side in ["--tali-side-l", "--tali-side-r"] {
        assert!(
            tokens.contains(&format!("{side}: calc((var(--tali-band) - 40rem) / 2);")),
            "{side} must be derived from --tali-band, not stated"
        );
    }
    // Beside a margin note the right side is the note's, so the whole remainder goes left.
    assert!(
        base.contains("--tali-side-l: calc(var(--tali-band) - 40rem); --tali-side-r: 0;"),
        "the note branch must move the SAME remainder to one side, not shrink the band"
    );
    assert!(
        base.contains("--tali-band-span: bleed-start / text-end;")
            && tokens.contains("--tali-band-span: bleed-start / bleed-end;"),
        "the two spans are the two positions; one of them is missing"
    );
    assert!(
        base.contains("--tali-band-anchor: end;") && tokens.contains("--tali-band-anchor: center;"),
        "a fitted box (a `table`) anchors to the prose, and which edge depends on the branch"
    );
}

/// The margin column is reserved ON DEMAND, and that is what frees the right side band.
/// It used to be reserved on every non-rail page whether or not the page had a note: 2 of
/// the 46 pages the four sites publish carry one (measured 2026-08-19), so 44 pages held
/// 20rem + 3.75rem for nobody and no code block could have it.
///
/// The polarity is load-bearing and is why this asserts `:has()` rather than `:not(:has())`.
/// The DEFAULT must be the free band and the reservation the addition, so that an engine
/// without `:has()` drops this rule and renders a note over a wide block — visible — rather
/// than dropping the opposite rule and silently collapsing the band on every page.
#[test]
fn the_margin_column_is_reserved_only_where_a_note_exists() {
    let base = css("base.css");
    assert!(
        base.contains(":has(.tali-sidenote) {\n      --tali-note-w: 20rem;"),
        "the margin column\'s tracks must engage behind `:has()`, on the page\'s own content"
    );
    assert!(
        !decls("base.css").contains(":not(:has(.tali-sidenote"),
        "the inverted spelling makes a missing `:has()` collapse the band instead of the \
         margin column; the default must be the free band"
    );
}

/// One grid, every container mode. The modes this file used to enumerate — single
/// document, `body.has-toc`, `.tali-site-main`, `.tali-site-main.has-toc` — no longer each
/// need an answer: the grid lives inside `<main>`, so the container above it
/// only decides how much room it gets, never where a block sits inside it. What is left to
/// pin is that no container reintroduces a width of its own.
#[test]
fn no_container_owns_the_measure_any_more() {
    let base = css("base.css");
    let site = css("site.css");
    assert!(
        base.contains("grid-template-columns: var(--tali-prose-cols)"),
        "the reading grid must be declared in base.css"
    );
    let at = site
        .find(".tali-site-main {")
        .expect("no `.tali-site-main {` rule in site.css");
    let block = &site[at..at + 220];
    assert!(
        block.contains("max-width: none"),
        "site.css's `.tali-site-main {{` must not own a width: the grid does. Owning one is \
         what made a site page render 63.7 characters against a single document's 67.0, \
         because the container's border-box padding was drawn inside the measure.\n{block}"
    );
}

// The shared `makeScene3D` helper must not paint a theme-blind slab.
//
// The helper used to default to `bgColor = 0x111827, alpha = false` and then
// `setClearColor(bgColor, alpha ? 0 : 1)`, so every caller that did not opt into
// `alpha: true` cleared to an opaque dark rectangle. On a light page that is a black
// slab: measured on the showcase Lorenz canvas at `body` background `rgb(255,255,255)`,
// `readPixels` returned `[11,15,26,255]`. The same held for the three `pca-geometry`
// scenes (`[17,24,39,255]`, the `0x111827` default).
//
// The fix is that transparency is not a knob: the canvas is always transparent and the
// page background (which already flips with the theme via `--tali-*`) shows through. So
// this pins the *construct*, not a caller's opt-in, in every copy of the helper the walk
// below finds, plus the two properties that made the knob's absence safe:
//
// * no caller anywhere passes a clear colour (the knob is gone, not merely defaulted);
// * the helper's DOM chrome is token-driven, so it flips instead of shipping a fixed
//   dark chip on white.
//
// The copies of `three-scene.tmd` are **discovered by walking the corpus**, not listed.
// That is the fix for a real defect: the list used to name four paths while five files
// existed, and a copy under a duplicated corpus post drifted unpinned under a gate whose
// own assertion claimed it covered every copy. One copy is left
// (`corpus/tech-blog/_includes/`).

/// Every copy of the `makeScene3D` helper, as (repo-relative path, source), found by
/// walking rather than by a hand-kept list — see this file's header for why.
fn helper_copies() -> Vec<(String, String)> {
    let root = repo_root();
    let mut copies: Vec<(String, String)> = all_docs()
        .into_iter()
        .filter(|(_, src)| src.contains("makeScene3D"))
        .filter(|(p, _)| p.ends_with("three-scene.tmd"))
        .map(|(p, src)| {
            let rel = Path::new(&p)
                .strip_prefix(&root)
                .map(|r| r.display().to_string())
                .unwrap_or(p);
            (rel, src)
        })
        .collect();
    copies.sort();
    // A rename must not silently make this file vacuous.
    assert!(
        !copies.is_empty(),
        "expected at least one copy of the helper, found none"
    );
    copies
}

/// Every `.tmd` under `corpus/`: the documents that can call the helper. Skips build
/// output (`_freeze/`, `_site/`) and anything unreadable.
fn all_docs() -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.filter_map(Result::ok).collect();
        entries.sort_by_key(std::fs::DirEntry::path);
        for e in entries {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if name != "_freeze" && name != "_site" {
                    walk(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "tmd")
                && let Ok(src) = fs::read_to_string(&p)
            {
                out.push((p.display().to_string(), src));
            }
        }
    }
    let mut out = Vec::new();
    walk(&repo_root().join("corpus"), &mut out);
    assert!(
        out.len() > 40,
        "expected the corpus walk to find the .tmd documents, found {}",
        out.len()
    );
    out
}

/// The renderer is constructed transparent, unconditionally. This is the exact line that
/// regressed: `alpha` was an option defaulting to `false`, so forgetting it painted a slab.
#[test]
fn every_three_scene_helper_builds_a_transparent_canvas() {
    for (rel, src) in helper_copies() {
        assert!(
            src.contains("new THREE.WebGLRenderer({ antialias: true, alpha: true })"),
            "{rel} must construct the renderer with `alpha: true` unconditionally; \
             a caller-supplied `alpha` is how the dark slab shipped"
        );
        assert!(
            src.contains("renderer.setClearAlpha(0);"),
            "{rel} must clear to a fully transparent buffer"
        );
        // The opaque path and its knob are gone, not merely defaulted differently.
        assert!(
            !src.contains("setClearColor"),
            "{rel} still calls setClearColor; the canvas must never clear to a colour, \
             because no fixed colour is right in both light and dark"
        );
        assert!(
            !src.contains("bgColor"),
            "{rel} still offers a `bgColor` option; a clear-colour knob is a theme-blind \
             slab waiting to be re-armed by the next scene"
        );
    }
}

/// The knob being gone from the helper is only half of it: no document may still pass one.
/// A caller that passes `bgColor:` is either dead config or (before the fix) the bug.
#[test]
fn no_document_asks_a_three_scene_for_a_background_colour() {
    let offenders: Vec<String> = all_docs()
        .into_iter()
        .filter(|(_, src)| src.contains("bgColor"))
        .map(|(p, _)| p)
        .collect();
    assert!(
        offenders.is_empty(),
        "these documents still pass a clear colour to makeScene3D:\n  {}",
        offenders.join("\n  ")
    );
}

/// The helper's own DOM chrome (the Fullscreen button) was a hard-coded
/// `rgba(30,30,30,.75)` / `#ddd` / `#555` chip: unreadable-by-design on a light page and
/// unable to follow a theme toggle. It must be built from `--tali-*` tokens instead — and
/// since 2026-08-15 from an OPAQUE one, in the theme's own label face since 2026-09-23,
/// because it is chrome and spec §3 allows it neither a blur nor a face of its own.
#[test]
fn the_three_scene_fullscreen_button_is_token_driven() {
    for (rel, src) in helper_copies() {
        let at = src
            .find("const btnStyle = [")
            .unwrap_or_else(|| panic!("{rel}: no btnStyle block; this pin must be re-aimed"));
        let end = src[at..]
            .find("].join(\";\");")
            .unwrap_or_else(|| panic!("{rel}: unterminated btnStyle block"));
        let style = &src[at..at + end];

        for needle in [
            // Opaque as of 2026-08-15. This needled the translucent
            // `color-mix(… 78%, transparent)` ground, which was only ever legible because a
            // `backdrop-filter: blur(4px)` sat behind it — the last blur in the tree, and
            // banned by spec §3. With the blur gone the translucency is not an effect, it is
            // the WebGL canvas showing through the control that sits on it.
            "background:var(--tali-bg)",
            "color:var(--tali-fg)",
            // The button inherits no font (it is a `<button>`), so without this its label
            // rendered in the UA's Arial on a page that owns two faces. It is a label, so it
            // is the reading face at the label size.
            "font:var(--tali-font-body)",
            "font-size:.85rem",
            "border:1px solid var(--tali-border-strong)",
            "border-radius:var(--tali-radius)",
        ] {
            assert!(
                style.contains(needle),
                "{rel}: the Fullscreen button must carry `{needle}`, so it flips with the theme"
            );
        }
        assert!(
            !style.contains("uppercase") && !style.contains("letter-spacing"),
            "{rel}: the Fullscreen button label is set in the case it reads, untracked:\n{style}"
        );
        assert!(
            !style.contains('#') && !style.contains("rgba(") && !style.contains("rgb("),
            "{rel}: the Fullscreen button still carries a raw colour literal:\n{style}"
        );
    }
}

// Every SVG the corpus and the bundled assets ship must actually render in an `img` element.
//
// Item 74's `logo:` shipped two brand SVGs that returned HTTP 200 and were copied into the
// build correctly, and still painted a broken-image glyph on the forward-facing blog: each
// carried an explanatory CSS comment that mentioned a tag name in angle brackets. An SVG
// `style` element is **XML, not HTML** — it is not an implicit CDATA section — so that bare
// `<` opened a tag, the closing `</style>` mismatched, and the browser refused the whole
// document. `naturalWidth` was 0 while `fetch` reported `200 image/svg+xml`, which is why
// every existing check passed: "the file exists and is served" is not "the file renders".
//
// These are dependency-free structural checks, not a full XML parse (the workspace has no
// direct XML parser and one is not worth adding for this). They cover the two properties an
// `<img src="…svg">` actually needs, and the second is the exact defect above.

/// Every tracked `.svg` under the document roots, excluding generated output.
fn shipped_svgs() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for top in ["corpus", "crates/core/assets"] {
        walk(&root.join(top), &mut found);
    }
    found.sort();
    assert!(
        found.len() >= 5,
        "the SVG walk found only {} files — it is looking in the wrong place, and a pin that \
         scans nothing passes vacuously",
        found.len()
    );
    found
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        // `_site`/`_freeze` are build output: they are copies, so a failure there is
        // a duplicate of the source failure and fixing it means fixing the source.
        if p.is_dir() {
            if !matches!(name.as_ref(), "_site" | "_freeze" | "node_modules") {
                walk(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "svg") {
            out.push(p);
        }
    }
}

/// An SVG in an `img` element gets no size from CSS alone; without a `viewBox` the browser
/// has nothing to scale, and `.tali-brand-logo`'s `width: auto` collapses it.
#[test]
fn every_shipped_svg_declares_a_viewbox() {
    for path in shipped_svgs() {
        let text = std::fs::read_to_string(&path).expect("read svg");
        assert!(
            text.contains("viewBox"),
            "{}: an SVG loaded through an img element needs a viewBox to have an intrinsic \
             size; without one it renders 0-wide",
            path.display()
        );
    }
}

/// The defect item 74 shipped: markup-significant characters inside a `style` element.
///
/// In HTML a `<style>` body is raw text; in XML — which is what an SVG document is — it is
/// ordinary parsed content, so `<` starts a tag and `&` starts an entity. A CSS comment that
/// mentions a tag name therefore destroys the file. Nothing else in the tree catches this:
/// the renderer passes SVGs through untouched, the asset copier only checks existence, and
/// `check` never opens them.
#[test]
fn no_shipped_svg_puts_markup_characters_in_a_style_element() {
    for path in shipped_svgs() {
        let text = std::fs::read_to_string(&path).expect("read svg");
        let mut rest = text.as_str();
        while let Some(open) = rest.find("<style") {
            let after_open = &rest[open..];
            let body_start = after_open.find('>').expect("unclosed <style tag") + 1;
            let body_len = after_open[body_start..]
                .find("</style>")
                .unwrap_or_else(|| panic!("{}: <style> is never closed", path.display()));
            let body = &after_open[body_start..body_start + body_len];

            for (ch, what) in [('<', "angle bracket"), ('&', "ampersand")] {
                assert!(
                    !body.contains(ch),
                    "{}: a bare {what} inside a <style> element makes the SVG un-parseable as \
                     XML, so the browser renders a broken image even though the file exists \
                     and is served as image/svg+xml. Spell tag names out in words.\nstyle \
                     body:\n{body}",
                    path.display()
                );
            }
            rest = &after_open[body_start + body_len..];
        }
    }
}

/// `.tali-thm-style-remark` was the only kind-specific style selector among the theorem
/// kinds cut on 2026-08-03 (`example` and `proposition` reused the surviving
/// `definition`/`plain` styles), so it is the one CSS leftover the `.{name}` derivation
/// cannot see.
///
/// This test also carried the `@exm-`/`@prp-`/`@rem-` half of that retirement, which
/// asserted the prefixes STAYED in `cite::XREF_LABELS` so a stray reference would error
/// rather than degrade to literal text. That was a backwards-compatibility argument, the
/// author ruled it void, and all seven theorem prefixes were deleted on 2026-08-18. The
/// replacement pin is `cite::tests::a_withdrawn_theorem_prefix_is_no_longer_read_at_all`,
/// which asserts the opposite outcome on purpose.
#[test]
fn the_cut_theorem_kinds_leave_no_style_selector_behind() {
    let css = taliesin_core::render::base_css();
    assert!(
        !css.contains(".tali-thm-style-remark"),
        "`.tali-thm-style-remark` selector rule survives in base.css"
    );
}
