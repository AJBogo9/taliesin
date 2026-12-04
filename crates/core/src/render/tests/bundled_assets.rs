//! What the bundled CSS and JS say, read from the shipped sources without rendering a
//! document. Every check of the form "the bundled CSS/JS says X" belongs here, and reads
//! a stylesheet through the one reader below.

use super::*;

// The stylesheet reader: every check below slices a sheet through these, so a slicing bug
// is fixed in one place.

/// The declaration block of the rule whose selector text is `selector` (everything from the
/// `{` that follows it up to the matching `}`). `selector` must include its trailing `{` so
/// `pre, code {` cannot be answered by `pre, code, table, .katex {`.
fn rule_block<'a>(css: &'a str, selector: &str) -> &'a str {
    let i = css
        .find(selector)
        .unwrap_or_else(|| panic!("no rule `{selector}` in css"));
    let rest = &css[i + selector.len()..];
    let end = rest.find('}').expect("an unterminated rule");
    &rest[..end]
}

/// The value a rule gives `prop`, or `None` when it does not set it. Longhand only: this
/// does not expand the `font` shorthand, which is deliberate — the shorthand's own
/// ordering trap (it resets what precedes it) is what the callers are checking.
fn declaration_in<'a>(css: &'a str, selector: &str, prop: &str) -> Option<&'a str> {
    let block = rule_block(css, selector);
    let needle = format!("{prop}:");
    // Guard against `font-size:` answering a request for `size:`: a declaration starts at
    // the block's head or just after a `;`.
    block
        .match_indices(&needle)
        .find(|(i, _)| {
            block[..*i]
                .chars()
                .next_back()
                .is_none_or(|c| c == ';' || c.is_whitespace())
        })
        .map(|(i, _)| {
            let v = &block[i + needle.len()..];
            v.split(';').next().unwrap_or(v).trim()
        })
}

/// The body of the first `@media <query> {` block in `css`, by brace matching.
///
/// Returns `None` when the query is absent, which is the failure these tests are for.
fn media_block<'a>(css: &'a str, query: &str) -> Option<&'a str> {
    let at = css.find(&format!("@media {query}"))?;
    let open = at + css[at..].find('{')?;
    let mut depth = 0usize;
    for (i, c) in css[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&css[open + 1..open + i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Pull the first `#rrggbb` after `needle` in `css` (the color a rule sets).
fn color_after<'a>(css: &'a str, needle: &str) -> &'a str {
    let i = css
        .find(needle)
        .unwrap_or_else(|| panic!("no `{needle}` in css"));
    let rest = &css[i + needle.len()..];
    let h = rest.find('#').expect("a hex color after the rule");
    &rest[h..h + 7]
}

/// The hex value of `token` inside the first block after `selector` in `css`. The block
/// matters: a stylesheet can define `--tali-bg` more than once (a `:root` and a themed
/// override), so a first-match scan would silently compare against the wrong palette.
fn token_hex_in(css: &str, selector: &str, token: &str) -> String {
    let block = css
        .find(selector)
        .unwrap_or_else(|| panic!("no `{selector}` block in the token CSS"));
    color_after(&css[block..], &format!("{token}:")).to_ascii_lowercase()
}

/// Read a numeric token value out of a sheet, e.g. `--tali-band: 71rem;` → 71.0.
fn token_len(css: &str, tok: &str, unit: &str) -> f64 {
    let v = css
        .split(tok)
        .nth(1)
        .unwrap_or_else(|| panic!("{tok} is defined"))
        .split(';')
        .next()
        .unwrap()
        .trim()
        .to_string();
    v.trim_end_matches(unit)
        .parse()
        .unwrap_or_else(|_| panic!("{tok} must be a `{unit}` length, got `{v}`"))
}

/// A `rem` (or unitless-`0`) length in px, against the 16px UA root. `base.css` declares no
/// `html { font-size }`, so `rem` is the UA root everywhere.
fn rem_px(v: &str) -> f64 {
    v.trim()
        .strip_suffix("rem")
        .unwrap_or_else(|| panic!("expected a `rem` length, got `{v}`"))
        .parse::<f64>()
        .unwrap_or_else(|_| panic!("expected a `rem` length, got `{v}`"))
        * 16.0
}

/// WCAG relative luminance of an sRGB `#rrggbb` color.
fn wcag_luminance(hex: &str) -> f64 {
    let h = hex.trim_start_matches('#');
    let ch = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap() as f64 / 255.0;
    let lin = |c: f64| {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(ch(0)) + 0.7152 * lin(ch(2)) + 0.0722 * lin(ch(4))
}

fn wcag_contrast(fg: &str, bg: &str) -> f64 {
    let (a, b) = (wcag_luminance(fg), wcag_luminance(bg));
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// Composite `color-mix(in srgb, C pct%, transparent)` over `bg`: what a callout title bar
/// actually renders as.
fn mix_over(fg: &str, pct: f64, bg: &str) -> String {
    let ch = |h: &str, i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap() as f64;
    let a = pct / 100.0;
    let (f, b) = (fg.trim_start_matches('#'), bg.trim_start_matches('#'));
    let c = |i: usize| (ch(f, i) * a + ch(b, i) * (1.0 - a)).round() as u8;
    format!("#{:02x}{:02x}{:02x}", c(0), c(2), c(4))
}

#[test]
fn code_enhance_bundle_matches_fragments_in_order() {
    // CODE_ENHANCE_JS is concat!'d from the ordered per-feature fragments under
    // assets/js/code-enhance/ (no separators). Re-read them here, sorted by name
    // (the numeric prefix == load order), and assert the concatenation matches the
    // emitted const — so a new fragment that is not wired into the concat!, a
    // reordering, or a dropped include fails loudly instead of silently shipping a
    // broken/incomplete reader layer.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/js/code-enhance");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .expect("assets/js/code-enhance should exist")
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "js"))
        .collect();
    paths.sort();
    let joined: String = paths
        .iter()
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    assert_eq!(
        joined, CODE_ENHANCE_JS,
        "the code-enhance/ fragments (in filename order) must tile exactly into \
         CODE_ENHANCE_JS — update the concat! in mod.rs when adding/reordering fragments"
    );
}

/// Does a tsc `include`/`exclude` pattern cover `path` (project-relative)? Supports the
/// one wildcard form these configs use: `*` matching within a single path segment.
///
/// Deliberately minimal. It exists so the gate below can assert coverage **per file**
/// against a *globbed* config, rather than degrading to "the config mentions a `*`
/// somewhere" — which would be a drift test that cannot fail, the thing this file's own
/// rule forbids.
fn tsc_pattern_covers(pattern: &str, path: &str) -> bool {
    let (pat_segs, path_segs): (Vec<&str>, Vec<&str>) =
        (pattern.split('/').collect(), path.split('/').collect());
    if pat_segs.len() != path_segs.len() {
        return false;
    }
    pat_segs
        .iter()
        .zip(&path_segs)
        .all(|(pat, seg)| match pat.split_once('*') {
            Some((head, tail)) => {
                seg.starts_with(head) && seg.ends_with(tail) && seg.len() >= head.len() + tail.len()
            }
            None => pat == seg,
        })
}

#[test]
fn every_code_enhance_fragment_is_in_the_type_check_gate() {
    // A fragment added to the concat! but not reached by `jsconfig.json` ships unchecked
    // while the `tsc` gate still reports success. Found by adding one: `18-media.js` had
    // been outside the gate since it landed. Read the config mechanically rather than
    // trusting one assertion per file — the same lesson the CLI help gate learned (nine
    // undocumented flags where the audit had filed two).
    //
    // The config is GLOBBED now (item 98), which is what makes a new fragment covered on
    // arrival instead of on remembering — but this test still checks every fragment
    // individually, against the include patterns *and* the excludes. Asserting merely that
    // a `*` appears would pass for a glob pointing at the wrong directory.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/js");
    let cfg: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("jsconfig.json")).unwrap())
            .expect("jsconfig.json is valid JSON");
    let patterns = |key: &str| -> Vec<String> {
        cfg[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (includes, excludes) = (patterns("include"), patterns("exclude"));
    assert!(
        !includes.is_empty(),
        "jsconfig.json declares an include list"
    );

    let mut names: Vec<String> = std::fs::read_dir(dir.join("code-enhance"))
        .expect("assets/js/code-enhance should exist")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".js"))
        .collect();
    names.sort();
    assert!(!names.is_empty(), "the fragment directory cannot be empty");
    for name in &names {
        let rel = format!("code-enhance/{name}");
        assert!(
            includes.iter().any(|p| tsc_pattern_covers(p, &rel)),
            "assets/js/jsconfig.json must cover {rel}, or it ships type-unchecked"
        );
        assert!(
            !excludes.iter().any(|p| tsc_pattern_covers(p, &rel)),
            "{rel} is covered by an include but cancelled by an exclude, which is worse \
             than not listing it: it looks checked and is not"
        );
    }

    // The matcher must be able to say NO, or every assertion above is free.
    assert!(tsc_pattern_covers(
        "code-enhance/*.js",
        "code-enhance/19-book-outline.js"
    ));
    assert!(!tsc_pattern_covers("code-enhance/*.js", "deck.js"));
    assert!(!tsc_pattern_covers(
        "*.js",
        "code-enhance/19-book-outline.js"
    ));
    assert!(tsc_pattern_covers("*.min.js", "d3.min.js"));
    assert!(!tsc_pattern_covers("*.min.js", "deck.js"));
}

#[test]
fn build_mode_content_gates_separate_enhancers() {
    // Pure prose: a static build keeps code-enhance.js (the reader menu + a11y layer
    // that every page benefits from) but drops the `{js}` enhancer it can't use.
    let prose = code_scripts_for("<p>Just prose.</p>", OutputMode::Build);
    assert!(
        prose.contains("function taliCopyText"),
        "build keeps code-enhance.js"
    );
    assert!(
        !prose.contains("a tiny enhancer that replaces the vendored"),
        "no tali-js.js on a prose page"
    );
    // A page that actually carries a `{js}` cell gets the enhancer in a build.
    let cell = code_scripts_for(
        "<script type=\"application/tali-js\">1</script>",
        OutputMode::Build,
    );
    assert!(
        cell.contains("a tiny enhancer that replaces the vendored"),
        "a {{js}} cell ships tali-js.js"
    );

    // Preview ships the enhancer regardless of body (a doc can gain any construct on
    // an edit — same reasoning as KaTeX/d3 always-on in preview). Gating is Build-only.
    let preview = code_scripts_for("<p>Just prose.</p>", OutputMode::Preview);
    assert!(
        preview.contains("a tiny enhancer that replaces the vendored"),
        "preview ships tali-js.js unconditionally"
    );
}

/// Cell output is bounded in CSS, so one runaway cell cannot take the page's scrollbar
/// hostage. Three shapes, three deliberate decisions: a `<pre>` and a table SCROLL, an image
/// is SCALED, and print lifts every bound (paper has no scrollbar, and a clipped traceback
/// on paper is unrecoverable).
#[test]
fn cell_output_is_bounded_and_the_bound_lifts_in_print() {
    let css = BASE_CSS;
    // Per RULE, not "the token appears somewhere": three rules use it, so a whole-file
    // search still passes with the `<pre>` bound deleted — which is the one that matters
    // most (a runaway traceback is the case this exists for).
    let pre_rule = css
        .split(".tali-output > pre {")
        .nth(1)
        .and_then(|s| s.split("\n  .tali-output > table").next())
        .expect("the output pre rule exists");
    assert!(
        pre_rule.contains("max-height: var(--tali-output-max);"),
        "a runaway <pre> is bounded by the token, not a literal: {pre_rule}"
    );
    assert!(
        css.contains(".tali-output > table { display: block; max-height: var(--tali-output-max); overflow: auto; }"),
        "a long result table is bounded too, not just a <pre>"
    );
    assert!(
        css.contains("max-height: var(--tali-output-max); object-fit: contain;"),
        "an image is scaled to its bound, not scrolled"
    );
    // The bound must NOT be `hidden="until-found"`: its reveal is Chrome-only, and the
    // fallback elsewhere is `display: none`, which makes a traceback uncopyable and drops it
    // from print. Strip comments first — the rule's own comment explains that choice by
    // naming the thing it rejects, and a raw substring search matches the explanation.
    let declarations: String = css
        .split("/*")
        .map(|s| s.split_once("*/").map(|(_, rest)| rest).unwrap_or(s))
        .collect();
    let out_rules = declarations
        .split(".tali-output")
        .skip(1)
        .collect::<String>();
    assert!(
        !out_rules.contains("until-found"),
        "cell output must not be hidden with until-found"
    );
    assert!(
        css.contains(".tali-output > pre, .tali-output > table, .tali-output img {\n      max-height: none; overflow: visible; }"),
        "print lifts every --tali-output-max-bounded output pane"
    );
}

/// The output `<pre>`'s fade is a NEW vertical one. The generic `<pre>`'s horizontal
/// scroll-shadow must be untouched by it — they are different axes on different elements,
/// and the rule this replaced used the `background` shorthand, which had already reset the
/// generic layers on an output `<pre>` anyway.
#[test]
fn the_output_fade_is_vertical_and_the_code_fade_stays_horizontal() {
    let css = BASE_CSS;
    let output = css
        .split(".tali-output > pre {")
        .nth(1)
        .and_then(|s| s.split("\n  .tali-output > table").next())
        .expect("the output pre rule exists");
    assert!(
        output.contains("linear-gradient(to bottom,") && output.contains("at top,"),
        "the output fade runs top-to-bottom: {output}"
    );
    assert!(
        output.contains("background-size: 100% 38px"),
        "a vertical fade sizes its bands by height: {output}"
    );
    // The generic `pre` (code INPUT) keeps its horizontal shadow, unchanged.
    let generic = css
        .split("\n  pre { position: relative;")
        .nth(1)
        .and_then(|s| s.split("\n  code {").next())
        .expect("the generic pre rule exists");
    assert!(
        generic.contains("linear-gradient(to right,") && generic.contains("at left,"),
        "code input keeps its left/right scroll shadow: {generic}"
    );
    assert!(
        generic.contains("background-size: 38px 100%"),
        "…sized by width, i.e. still horizontal: {generic}"
    );
}

/// PA-C5, half two: the pre-paint head script sets the canvas (and the mobile `theme-color`)
/// from its own `BG` map, because it runs BEFORE any stylesheet parses — that is the whole
/// point of it, and it is why the values cannot be `var(--tali-bg)`. Unlocked, a token change
/// showed up as a one-frame flash of the OLD background on every navigation, which is exactly
/// the bug the script exists to prevent.
#[test]
fn the_pre_paint_canvas_map_tracks_the_theme_tokens() {
    let head = super::theme::theme_head();
    // Each row names the selector its OWN file keys the palette on. `tokens-dark.css` has
    // no `:root` block: it is `html[data-theme="dark"]` throughout, and naming `:root` here
    // matched a mention inside a comment that happened to sit directly above the real
    // block. Editing that comment (wave 11) is what surfaced it.
    for (mode, css, selector) in [
        ("dark", TOKENS_DARK_CSS, "html[data-theme=\"dark\"]"),
        ("light", TOKENS_CSS, ":root"),
    ] {
        let want = token_hex_in(css, selector, "--tali-bg");
        // Matched as the map entry (`dark: '#16181d'`), so a hex that merely appears somewhere
        // else in the script cannot satisfy it.
        let entry = format!("{mode}: '{want}'");
        assert!(
            head.to_ascii_lowercase().contains(&entry),
            "the pre-paint BG map must read `{entry}` (from `--tali-bg`); it does not"
        );
    }
}

/// Every text colour the theme ships is scored, in both palettes. The floors are WCAG 2.x:
/// 4.5:1 for text, 3:1 for a control boundary. A decorative separator is deliberately below
/// both — it is not a control and not text.
///
/// APCA is deliberately absent. It is a different model on the WCAG 3 research track, and a
/// guessed Lc is worse than an absent one.
#[test]
fn every_text_colour_is_scored_in_both_palettes() {
    // The grounds are READ, never spelled. A literal here scores against whatever the ground
    // happened to be on the day the test was written, so a retune of `--tali-bg` or
    // `--tali-code-bg` leaves every assertion green while the page it describes loses real
    // contrast. DEMONSTRATED 2026-08-15: with `--tali-code-bg` swapped from #F4F1EB to
    // #6E6A60, this test and its three neighbours all passed on a page whose comment token
    // then sat at 1.00:1 against its own ground.
    for (theme, css) in [("light", TOKENS_CSS), ("dark", TOKENS_DARK_CSS)] {
        let bg = color_after(css, "--tali-bg:");
        let code_bg = color_after(css, "--tali-code-bg:");
        let on_page = |tok: &str| wcag_contrast(color_after(css, tok), bg);
        for (tok, floor) in [("--tali-fg:", 7.0), ("--tali-muted:", 4.5)] {
            let c = on_page(tok);
            assert!(
                c >= floor,
                "{theme}: {tok} is {c:.2}:1 on the page, needs {floor}:1"
            );
        }
        let inline = wcag_contrast(color_after(css, "--tali-inline-code:"), code_bg);
        assert!(
            inline >= 4.5,
            "{theme}: inline code is {inline:.2}:1 on the code ground"
        );
        let strong = on_page("--tali-border-strong:");
        assert!(
            strong >= 3.0,
            "{theme}: --tali-border-strong is {strong:.2}:1; a control boundary needs 3:1"
        );
        let underline = on_page("--tali-underline:");
        assert!(
            underline >= 3.0,
            "{theme}: --tali-underline is {underline:.2}:1; a non-text decoration needs 3:1. \
             It is painted (`text-decoration-color`), and it is the ONLY cue distinguishing a \
             link from body text since --tali-link is byte-identical to --tali-fg."
        );
    }
}

/// The dark palette is DESIGNED, not inverted. The tell of an inversion is a muted tier that
/// mirrors the light one's lightness; here muted stays bright on purpose, because in this
/// theme the secondary register is carried by size, position or italic rather than by
/// lightness. Assert it did not drift dark.
#[test]
fn the_dark_muted_tier_is_not_a_lightness_mirror() {
    let c = wcag_contrast(color_after(TOKENS_DARK_CSS, "--tali-muted:"), "#14130f");
    assert!(
        c >= 9.0,
        "dark muted is only {c:.2}:1. A mirrored muted grey lands near 6.7:1 and reads as \
         dimmed rather than as a different voice."
    );
}

/// R1: `--tali-accent` (and its fill/on-accent partners) is kept as a token name but carries
/// no hue of its own — the theme has no chrome accent colour, so the token is redefined as
/// the ink (`--tali-accent`/`--tali-accent-fill`) or the paper (`--tali-on-accent`). Asserted
/// as a RELATIONSHIP to `--tali-fg`/`--tali-bg`, not a repeated literal, so this still holds
/// if the ink/paper are ever retuned and fails the moment a distinct hue is reintroduced.
#[test]
fn the_accent_family_carries_no_hue_of_its_own_in_either_palette() {
    for (theme, css) in [("light", TOKENS_CSS), ("dark", TOKENS_DARK_CSS)] {
        let ink = color_after(css, "--tali-fg:").to_ascii_lowercase();
        let paper = color_after(css, "--tali-bg:").to_ascii_lowercase();
        for tok in ["--tali-accent:", "--tali-accent-fill:"] {
            let got = color_after(css, tok).to_ascii_lowercase();
            assert_eq!(
                got, ink,
                "{theme}: {tok} is {got}, not the ink ({ink}) — a hue was reintroduced"
            );
        }
        let on_accent = color_after(css, "--tali-on-accent:").to_ascii_lowercase();
        assert_eq!(
            on_accent, paper,
            "{theme}: --tali-on-accent is {on_accent}, not the paper ({paper}) — a hue was \
             reintroduced"
        );
    }
}

/// `.sr-only` is aliased to `.tali-sr-only` in base.css so a site that hand-writes the conventional
/// screen-reader class (e.g. a footer icon label) hides it with no per-site custom.css. Guards the
/// tech-blog landmine: without the alias, deleting custom.css un-hides the footer social labels.
#[test]
fn base_css_aliases_the_conventional_sr_only_class() {
    assert!(
        BASE_CSS.contains(".sr-only"),
        "base.css must alias `.sr-only`, not only define `.tali-sr-only`"
    );
}

/// Cross-document view transitions ship in the BUNDLE, so every multi-page project gets a
/// crossfade between pages without authoring a stylesheet (C-NAV-1; promoted out of the
/// blog's `custom.css`).
///
/// **The assertion is the NESTING, not the presence.** `@view-transition` opts navigation
/// in, so the only way to honor `prefers-reduced-motion` is to not opt in — there is
/// nothing a `reduce` override could override. A future edit that unnests the at-rule
/// would still "contain @view-transition" while silently animating for a reader who asked
/// for no motion, so this walks back from the at-rule to the query that must enclose it.
#[test]
fn cross_document_view_transitions_ship_bundled_and_respect_reduced_motion() {
    // The RULE, not the token: the comment above it names `@view-transition` in prose, and
    // a bare-token search finds that first and then walks back to the wrong media query.
    let at = BASE_CSS
        .find("@view-transition {")
        .expect("base.css declares @view-transition");
    let enclosing = BASE_CSS[..at]
        .rfind("@media")
        .expect("@view-transition sits inside a media query");
    assert!(
        BASE_CSS[enclosing..at].starts_with("@media (prefers-reduced-motion: no-preference)"),
        "the nearest enclosing query must be the reduced-motion opt-in, got: {}",
        &BASE_CSS[enclosing..at]
    );
    assert!(
        BASE_CSS[at..].starts_with("@view-transition { navigation: auto; }"),
        "same-origin navigation is what opts in: {}",
        &BASE_CSS[at..(at + 60).min(BASE_CSS.len())]
    );
}

/// The UI-boundary token must clear the WCAG 1.4.11 3:1 floor against BOTH surfaces a control
/// can sit on: the page background and the code background (a `kbd` and the copy button sit on
/// code-bg). The hairline `--tali-border` stays decorative and is deliberately not checked.
#[test]
fn border_strong_clears_the_ui_boundary_floor_on_both_surfaces() {
    // Both grounds are read from the palette, not spelled — see
    // `every_text_colour_is_scored_in_both_palettes` for the demonstration of why.
    for (theme, css) in [("light", TOKENS_CSS), ("dark", TOKENS_DARK_CSS)] {
        let bg = color_after(css, "--tali-bg:");
        let code_bg = color_after(css, "--tali-code-bg:");
        let c = color_after(css, "--tali-border-strong:");
        let (a, b) = (wcag_contrast(c, bg), wcag_contrast(c, code_bg));
        assert!(
            a >= 3.0 && b >= 3.0,
            "{theme} --tali-border-strong {c}: {a:.2} on {bg}, {b:.2} on {code_bg} (need 3.0 on both)"
        );
    }
}

/// Citations and cross-references must not signal "link" with colour alone: against body text the
/// link tone is 1.93:1 in dark, the default theme. WCAG 1.4.1.
#[test]
fn xref_links_carry_a_non_colour_affordance() {
    let i = BASE_CSS.find(".tali-xref {").expect("the .tali-xref rule");
    let rule = &BASE_CSS[i..i + 160];
    assert!(
        rule.contains("text-decoration: underline"),
        "xref/citation links must be underlined, not colour-only: {rule}"
    );
}

/// A theme that does not override `--tali-flash` inherits the `:root` value, which is how the
/// live-edit pulse once painted an indigo wash onto a warm page. Pin that every theme that is
/// not the root defines its own.
#[test]
fn every_theme_defines_its_own_flash_tint() {
    assert!(
        TOKENS_CSS.contains("--tali-flash:"),
        "the light root defines it"
    );
    assert!(
        TOKENS_DARK_CSS.contains("--tali-flash:"),
        "dark must define it too, rather than inheriting the light value"
    );
}

/// The brand rests on ONE owned palette. These are the vendor defaults it replaced.
///
/// **The file list is the point.** This test used to scan the five bundled stylesheets, which
/// is exactly the set where the doctrine had already been applied — so it passed while
/// `#4c8dff` and `#4c6ef5` shipped in both favicons, the VS Code icon, the dev-menu CSS and
/// demo documents that plotted with it. A ban that only looks where you already cleaned is not
/// a ban.
#[test]
fn no_vendor_default_colours_remain_anywhere_that_emits_colour() {
    const BANNED: &[(&str, &str)] = &[
        ("#4c8dff", "the old stock light blue"),
        ("#1f6feb", "GitHub Primer's blue"),
        ("#2563eb", "Tailwind blue-600"),
        ("#4c6ef5", "the retired deck's fourth blue"),
        ("#1e293b", "Tailwind slate-800"),
        ("#e2e8f0", "Tailwind slate-200"),
        ("#f9fafb", "Tailwind gray-50"),
        ("#b00020", "Material Design's error red"),
        ("#0645ad", "the old print link blue"),
        ("#9aa0aa", "the retired dark-mode muted"),
        ("#e0a800", "the old callout warning amber"),
        ("#e0566b", "the old callout important red"),
        ("#e8730c", "the old callout caution orange"),
        (
            "#3fb950",
            "GitHub Primer's success green — the dev UI's old `live` dot",
        ),
        (
            "#e5534b",
            "GitHub Primer's danger red — the dev UI's old `error` colour",
        ),
        ("#2bb673", "the dev UI's old `done` cell-state green"),
        ("#cc3333", "the dev UI's old `error` cell-state red"),
        ("#d9a23a", "the dev UI's old `warming`/`warn` amber"),
        (
            "#f4f1eb",
            "the generated cream the white ground left behind in the code ground",
        ),
        ("#fbf9f5", "the retired paper ground"),
        (
            "250, 204, 21",
            "Tailwind yellow-400, the search hit's old colour",
        ),
        ("#6e5414", "the search hit's old hand-picked dark amber"),
        (
            "#c0392b",
            "Flat UI's pomegranate red, the old diagram error banner",
        ),
    ];

    // The dev UI's four status literals had a bounded exemption here until 2026-08-15, when
    // they became `--tali-status-live` / `-warn` / `-error` (three tokens: `warming` and
    // `warn` were the same literal). The exemption is DELETED rather than emptied, and the
    // five hexes join BANNED above — so the ban is strictly WIDER after this than before it.
    //
    // That is what the exemption was for. Its own message said to delete it in the commit
    // that gave these colours real tokens, because an exemption nobody ever removes is how
    // the gap this test exists to close quietly reopens. Two of the five were GitHub Primer's
    // success and danger and had never been on the list at all.
    //
    // Measured before the swap, on the warm paper Plan 1 landed: #3fb950 scored 2.42:1,
    // #2bb673 2.48:1 and #d9a23a 2.18:1 while being used as the alert LABEL, where the floor
    // is 4.5:1. They were dark-UI colours that had never met this ground.

    let root = repo_root();
    let mut checked = 0usize;
    for rel in [
        "crates/core/assets/css/tokens.css",
        "crates/core/assets/css/tokens-dark.css",
        "crates/core/assets/css/base.css",
        "crates/core/assets/css/dark.css",
        "crates/core/assets/css/site.css",
        "crates/server/src/serve/mod.rs",
        "web-client/client.js",
        "web-client/favicon.svg",
        "editor/vscode/icons/tmd.svg",
    ] {
        let p = root.join(rel);
        let text = std::fs::read_to_string(&p)
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .to_ascii_lowercase();
        for (hex, what) in BANNED {
            assert!(
                !text.contains(hex),
                "{rel} still ships {hex} ({what}); route it through the token layer"
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 9, "a file dropped out of the vendor-colour sweep");

    // …and the authored documents, which spec §12.1 named in the widened scope ("`serve/mod.rs`,
    // `client.js`, both favicons, the VS Code icon, **and the demo `.tmd` sources**") and the
    // implementation dropped. Six violations were live behind that gap, one of them two lines
    // below a hex the same commit had just replaced in the same file.
    //
    // A plot colour, a scene colour, an SVG fill: those are DATA, and this theme's one rule
    // carves out room for exactly that. What a document may not do is reach for a retired
    // vendor palette — the tell is the palette, not the fact of colour. The dev UI's old
    // status literals were banned here outright even while they were exempt above; now that
    // the exemption is gone they are simply on BANNED and this reads it directly.
    //
    // `_site/` is skipped: committed build output carries the OLD palette by
    // design and is not edited by hand.
    let mut tmd = Vec::new();
    collect_tmd(&root.join("corpus"), &mut tmd);
    tmd.sort();
    assert!(
        tmd.len() > 40,
        "only {} `.tmd` files found — the document sweep broke, and an empty gate passes \
         forever",
        tmd.len()
    );
    for p in &tmd {
        let rel = p.strip_prefix(&root).unwrap_or(p).display().to_string();
        let text = std::fs::read_to_string(p)
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .to_ascii_lowercase();
        for (hex, what) in BANNED {
            assert!(
                !text.contains(hex),
                "{rel} still ships {hex} ({what}). A plot or scene colour is DATA and may be \
                 coloured — just not out of the palette this theme replaced"
            );
        }
    }

    // The fourth instance of the mark is a raster and is unreachable from here; it has its
    // own gate below.
}

/// The mark's fourth instance, and the one a text sweep structurally cannot see.
///
/// Everything above reads files as UTF-8 and looks for hex strings, which covers both favicons
/// and `tmd.svg` and is blind to `icon.png`, whose colours are bytes in a palette chunk. Spec
/// §12.1 named "the VS Code icon" in the widened scope; what landed covered the SVG one, so the
/// PNG that `package.json:31` actually ships to the marketplace carried Tailwind's slate-800
/// ground, its slate-200 letterform and a 40-step `#4c8dff` ramp through the entire redesign
/// with every gate green. It was the first thing anyone evaluating the companion would have
/// seen.
///
/// **This asserts the palette, not the pixels, and the two are different tests.** Whether the
/// mark is *drawn* well is a thing a person sees. Whether it is drawn out of a vendor palette
/// is a thing only a gate sees, and only this one. Indexed colour is required rather than
/// merely accepted, so that a truecolour re-export carrying no `PLTE` at all cannot make the
/// assertion vacuous, which is the raster form of the same hole this test was written to fix.
#[test]
fn the_marketplace_icon_is_the_mark_in_two_owned_colours() {
    let bytes = |hex: &str| -> [u8; 3] {
        let h = hex.trim_start_matches('#');
        [0, 2, 4].map(|i| u8::from_str_radix(&h[i..i + 2], 16).expect("hex"))
    };
    // READ, never spelled: a literal here is how #FBF9F5 outlived the ground it named.
    let paper = bytes(color_after(TOKENS_CSS, "--tali-bg:"));
    let ink = bytes(color_after(TOKENS_CSS, "--tali-fg:"));

    let rel = "editor/vscode/icons/icon.png";
    let png = std::fs::read(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
    assert_eq!(
        png.get(..8),
        Some(&b"\x89PNG\r\n\x1a\n"[..]),
        "{rel} is not a PNG"
    );

    let (mut dims, mut colour_type, mut palette) = (None, None, None);
    let mut i = 8;
    while i + 12 <= png.len() {
        let len = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
        let Some(body) = png.get(i + 8..i + 8 + len) else {
            panic!("{rel}: chunk at byte {i} runs past the end of the file");
        };
        match &png[i + 4..i + 8] {
            // width, height, bit depth, colour type, …
            b"IHDR" => {
                dims = Some((
                    u32::from_be_bytes(body[0..4].try_into().unwrap()),
                    u32::from_be_bytes(body[4..8].try_into().unwrap()),
                ));
                colour_type = Some(body[9]);
            }
            b"PLTE" => palette = Some(body.to_vec()),
            _ => {}
        }
        i += 12 + len;
    }

    assert_eq!(
        dims,
        Some((128, 128)),
        "{rel} is the 128x128 marketplace icon"
    );
    assert_eq!(
        colour_type,
        Some(3),
        "{rel} must be indexed colour, so its palette is the whole truth about what it paints"
    );
    let palette = palette.unwrap_or_else(|| panic!("{rel}: colour type 3 with no PLTE chunk"));
    assert!(
        !palette.is_empty() && palette.len() % 3 == 0,
        "{rel}: malformed palette of {} bytes",
        palette.len()
    );
    // `as_chunks::<3>()` rather than `chunks_exact(3)`: clippy 1.98 added
    // `chunks_exact_to_as_chunks`, which is deny-by-default here under `-D warnings`.
    // Stable since 1.88, so it also builds on the older toolchain this machine runs.
    for rgb in palette.as_chunks::<3>().0 {
        assert!(
            *rgb == paper || *rgb == ink,
            "{rel} paints #{:02X}{:02X}{:02X}, which is neither the mark's paper nor its ink. \
             Spec §7: one letterform, two colours, no third colour and no gradient",
            rgb[0],
            rgb[1],
            rgb[2]
        );
    }
}

/// Every copy of the mark paints only a palette's ground and ink, read from the token files.
/// A deny list cannot catch a colour that was once valid and then retired.
#[test]
fn every_copy_of_the_mark_paints_only_a_palettes_ground_and_ink() {
    let allowed: Vec<String> = [
        (TOKENS_CSS, "--tali-bg:"),
        (TOKENS_CSS, "--tali-fg:"),
        (TOKENS_DARK_CSS, "--tali-bg:"),
        (TOKENS_DARK_CSS, "--tali-fg:"),
    ]
    .iter()
    .map(|(css, tok)| color_after(css, tok).to_ascii_lowercase())
    .collect();
    for rel in ["web-client/favicon.svg", "editor/vscode/icons/tmd.svg"] {
        let text = std::fs::read_to_string(repo_root().join(rel))
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .to_ascii_lowercase();
        let mut seen = 0;
        for (i, _) in text.match_indices('#') {
            let h = text.get(i..i + 7).unwrap_or("");
            if h.len() == 7 && h[1..].chars().all(|c| c.is_ascii_hexdigit()) {
                seen += 1;
                assert!(
                    allowed.iter().any(|a| a == h),
                    "{rel} paints {h}, not a palette's ground or ink"
                );
            }
        }
        assert!(seen >= 2, "{rel}: found {seen} colours, the scan broke");
    }
}

/// The chrome's half of the spacing scale. `tokens.css` says the scale "lands with the
/// components it measures: Plan 2 for the reading surface, Plan 3 for the chrome"; Plan 2
/// landed its half and gated `base.css`. This is the other half.
///
/// Same scope as its sibling: MARGINS between flow blocks are on `{0.5U, U, 1.5U, 2U, 3U}`,
/// while the internal padding of a small object stays on a quarter-unit sub-multiple, because
/// 0.5U is 15.5px and triples a table row (spec §3's amended row).
#[test]
fn the_chrome_margins_are_on_the_spacing_scale_too() {
    const SCALE: &[&str] = &[".25", ".5", "1.5", "2", "3"];
    for seg in SITE_CSS.split("calc(").skip(1) {
        let expr = seg.split(')').next().unwrap_or("");
        if !expr.contains("var(--tali-u)") {
            continue;
        }
        let factor = expr.split('*').next().unwrap_or("").trim();
        assert!(
            SCALE.contains(&factor) || factor.starts_with('-'),
            "`calc({expr})` uses {factor}U, which is not on the scale {SCALE:?}"
        );
    }
    // A hover that sets a colour the element already has is a rule that does nothing. This
    // one set `--tali-link` on an element already at `--tali-fg`, and the two tokens hold the
    // same value in BOTH palettes — so it was a silent no-op in every theme.
    assert!(
        !SITE_CSS.contains(".tali-nav-brand:hover"),
        "`.tali-nav-brand:hover` sets --tali-link on an element already at --tali-fg, and the \
         two tokens are the same value in both palettes: it changes nothing"
    );
}

/// The sticky bar has one height, `--tali-nav-h`: the offset every `[data-block-id]`
/// scroll-margin and the sticky TOC read.
///
/// And the bar is OPAQUE. `color-mix(… 88%, transparent)` is the residue of a glassmorphic bar
/// after Plan 1 deleted its backdrop-filter; without the blur it is not a translucency effect,
/// it is body text scrolling visibly through the chrome.
#[test]
fn the_sticky_bar_is_opaque_and_has_one_height() {
    assert!(
        !SITE_CSS.contains("88%, transparent"),
        "a sticky bar over scrolling prose is opaque: the blur that made translucency \
         legible was deleted in Plan 1 and only the transparency was left behind"
    );
    // One bar, one height.
    let heights: std::collections::BTreeSet<&str> = SITE_CSS
        .split("--tali-nav-h:")
        .skip(1)
        .map(|s| s.split(';').next().unwrap_or("").trim())
        .collect();
    assert_eq!(
        heights.len(),
        1,
        "--tali-nav-h has {} values {heights:?}; a jumped-to heading would clear the bar by \
         a different amount depending on which one it is under",
        heights.len()
    );
}

/// Spec §12.2's tell probe, applied to the two files that render the preview dev UI.
///
/// The probe has always asserted these things — on the five bundled stylesheets, which is the
/// set where the doctrine had already been applied. That is the same shape of hole §12.1
/// widened the vendor-hex ban for, and it is how a `ui-sans-serif, system-ui` stack survived
/// in `client.js` after Plan 1 removed it from every sheet and gated against it: the gate did
/// not scan the file.
#[test]
fn the_dev_ui_carries_no_generated_design_tells_either() {
    let root = repo_root();
    for rel in ["crates/server/src/serve/mod.rs", "web-client/client.js"] {
        let text = std::fs::read_to_string(root.join(rel))
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .to_ascii_lowercase();
        for (needle, why) in [
            (
                "box-shadow",
                "separation is whitespace, then a ground shift, then a hairline",
            ),
            (
                "backdrop-filter",
                "an opaque ground and a 1px rule read the same",
            ),
            ("system-ui", "the theme owns its faces"),
            ("ui-sans-serif", "the theme owns its faces"),
            (
                "border-radius: 999px",
                "a pill badge is a tell; set the label as text",
            ),
            (
                "sfmono-regular",
                "the mono is JetBrains Mono, through --tali-font-mono",
            ),
        ] {
            assert!(!text.contains(needle), "{rel}: {needle} — {why}");
        }
        // One radius, and it is the token. `50%` (a circle) is the one shape exclusion, and it
        // is bounded by being a single literal value — the same carve-out the sheet probe
        // makes, for the same reason.
        let mut radii: Vec<&str> = Vec::new();
        for seg in text.split("border-radius:").skip(1) {
            let v = seg.split(&[';', '"'][..]).next().unwrap_or("").trim();
            if v != "50%" && !v.starts_with("var(") && !v.is_empty() {
                radii.push(v);
            }
        }
        radii.sort_unstable();
        radii.dedup();
        assert!(
            radii.iter().all(|v| *v == "0"),
            "{rel}: the radius scale drifted: {radii:?}. One token, 2px, objects only"
        );
    }

    // The machine voice replaces the emoji (spec §8). `♿` went with the a11y scanner; these
    // are the ones on badges, rows and tab titles that survived it.
    let client = std::fs::read_to_string(root.join("web-client/client.js")).expect("client.js");
    for glyph in ['⚡', '⏳', '✓', '✕', '●', '⚠', '✗'] {
        assert!(
            !client.contains(glyph),
            "`{glyph}` is still in the dev chrome; the machine voice replaces it (spec §8)"
        );
    }
}

/// The dev UI's status colours are named, scored tokens (spec §8) rather than literals picked
/// for a dark UI and never measured against the paper.
///
/// MEASURED 2026-08-15 on the branch tip, before this commit: `#3fb950` (live) scored 2.42:1
/// on the paper (since replaced by `#FFFFFF`), `#2bb673` (cell done) 2.48:1, and `#d9a23a`
/// 2.18:1 — the last of which is used as TEXT (the alert label and the count badge), where
/// the floor is 4.5:1. Three of the five failed their own floor. That is why §8 says *scored*
/// and not merely *named*.
///
/// Three tokens and not four: `warming` and `warn` were the same literal, so a fourth name
/// would be a second spelling of one value (ruling R1).
#[test]
fn the_dev_ui_paints_status_from_scored_tokens_only() {
    let serve = std::fs::read_to_string(repo_root().join("crates/server/src/serve/mod.rs"))
        .expect("serve/mod.rs");
    // Bounded to the CONST, not to "everything after it": `STATUS_CSS` is a backslash-
    // continued string literal, so every line of it ends in `\` and only its last ends in
    // `";`. Slicing on the const name alone swept the rest of the file, and the first run of
    // this test duly reported `#f00` — a colour in a `#[cfg(test)]` fixture 400 lines below,
    // which is not the dev UI's surface and not this gate's business.
    let mut css = String::new();
    for line in serve
        .lines()
        .skip_while(|l| !l.contains("pub(crate) const STATUS_CSS"))
    {
        css.push_str(line);
        css.push('\n');
        if line.trim_end().ends_with("\";") {
            break;
        }
    }
    assert!(
        css.contains("#tali-controls.tali-dev"),
        "the STATUS_CSS slice is empty or mis-bounded; this gate must not pass by scanning \
         nothing"
    );

    // No literal colour of any kind on the dev UI's own surface. A `#` followed by three or
    // six hex digits is a colour wherever it appears in a stylesheet; there is no legitimate
    // one left once the four status hexes are tokens.
    let mut literals: Vec<String> = Vec::new();
    for (i, _) in css.match_indices('#') {
        let tail: String = css[i + 1..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        // `#tali-progress` and friends are ids, not colours: an id is followed by more
        // identifier characters, a colour by a delimiter.
        let after = css[i + 1 + tail.len()..].chars().next().unwrap_or(' ');
        if (tail.len() == 3 || tail.len() == 6) && !after.is_alphanumeric() && after != '-' {
            literals.push(format!("#{tail}"));
        }
    }
    literals.sort();
    literals.dedup();
    assert!(
        literals.is_empty(),
        "STATUS_CSS still paints literal colours {literals:?}. Every one of them was chosen \
         for a dark UI and none was ever scored against the paper — see the ratios in this \
         test's doc comment. Route them through --tali-status-* or an existing token"
    );

    // `client.js` is the dev UI's other half and paints one surface of its own: the fatal-error
    // overlay, which is a `<style>` element rather than a rule in STATUS_CSS. It was a hardcoded
    // #1b1d23 card with its own red and its own pink-on-dark body text, drawn identically
    // whatever palette the reader had chosen — the one surface that appears when something has
    // ALREADY gone wrong, and the one that ignored them. Only its colours are this gate's
    // business; its geometry and faces answer to the tell probe next door.
    let client =
        std::fs::read_to_string(repo_root().join("web-client/client.js")).expect("client.js");
    let mut overlay: Vec<String> = Vec::new();
    for (i, _) in client.match_indices('#') {
        let tail: String = client[i + 1..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        let after = client[i + 1 + tail.len()..].chars().next().unwrap_or(' ');
        if (tail.len() == 3 || tail.len() == 6) && !after.is_alphanumeric() && after != '-' {
            overlay.push(format!("#{tail}"));
        }
    }
    overlay.sort();
    overlay.dedup();
    assert!(
        overlay.is_empty(),
        "client.js still paints literal colours {overlay:?}; the dev UI has one palette and \
         it is the reader's"
    );

    // The three tokens exist, are declared exactly once, and each derives from the diagnostic
    // colour it shares a meaning with, which is what gets the dark palette right (R2).
    let tokens = std::fs::read_to_string(repo_root().join("crates/core/assets/css/tokens.css"))
        .expect("tokens.css");
    for (name, from) in [
        ("--tali-status-live", "--tali-callout-tip"),
        ("--tali-status-warn", "--tali-callout-warning"),
        ("--tali-status-error", "--tali-callout-important"),
    ] {
        assert_eq!(
            tokens.matches(&format!("{name}:")).count(),
            1,
            "{name} must be declared exactly once, in tokens.css"
        );
        assert!(
            tokens.contains(&format!("{name}: var({from})")),
            "{name} must derive from {from}: spec §8 says the status tokens are SHARED with \
             the diagnostic surfaces, and an alias is what makes tokens-dark.css's override \
             reach both without a second dark block"
        );
        assert!(
            css.contains(&format!("var({name})")),
            "{name} is declared but the dev UI never reads it"
        );
    }
}

/// The syntax palette is OWNED. Four hues in one warm-anchored chroma envelope, mapped onto
/// the six syntect scopes, every one scored on the code ground it actually sits on. Comments
/// are italic as well as coloured, so hue is never the only cue.
#[test]
fn the_syntax_palette_is_owned_and_scored() {
    const GITHUB_PRIMER: &[&str] = &[
        "#646b74", "#0a3069", "#cf222e", "#0550ae", "#8250df", "#953800", // light
        "#8b949e", "#a5d6ff", "#ff7b72", "#79c0ff", "#d2a8ff", "#ffa657", // dark
    ];
    for (name, css) in [("base.css", BASE_CSS), ("dark.css", DARK_CSS)] {
        let lower = css.to_ascii_lowercase();
        for hex in GITHUB_PRIMER {
            assert!(
                !lower.contains(hex),
                "{name} still ships GitHub Primer's {hex}; the syntax palette is owned now"
            );
        }
    }
    // The scope colours live in the page sheets and the ground they sit on lives in the token
    // sheets, so the loop carries both and reads the ground rather than spelling it.
    for (theme, css, tokens) in [
        ("light", BASE_CSS, TOKENS_CSS),
        ("dark", DARK_CSS, TOKENS_DARK_CSS),
    ] {
        let bg = color_after(tokens, "--tali-code-bg:");
        for scope in [
            "tali-hl-comment",
            "tali-hl-string",
            "tali-hl-keyword",
            "tali-hl-constant",
            "tali-hl-entity",
        ] {
            let c = wcag_contrast(color_after(css, scope), bg);
            assert!(
                c >= 4.5,
                "{theme}: .{scope} is {c:.2}:1 on the code ground, needs 4.5:1"
            );
        }
    }
    assert!(
        BASE_CSS.contains(".tali-hl-comment { color: #6E6A60; font-style: italic; }"),
        "the comment scope must stay italic: hue is never the only cue"
    );
    assert!(
        DARK_CSS.contains(
            "html[data-theme=\"dark\"] .tali-hl-comment { color: #8C877C; font-style: italic; }"
        ),
        "the dark comment scope must stay italic too: hue is never the only cue"
    );
}

/// The theme owns TWO faces and no more. `--tali-font-head` was `ui-sans-serif, system-ui`
/// with 20 reads across four files: headings and chrome rendered in whatever the reader's OS
/// shipped, so the page had a different voice on every platform and two of its three voices
/// were not the tool's. Headings now take the body serif; labels take the mono.
#[test]
fn the_theme_owns_exactly_two_faces_and_no_system_ui() {
    for (name, css) in [
        ("tokens.css", TOKENS_CSS),
        ("tokens-dark.css", TOKENS_DARK_CSS),
        ("base.css", BASE_CSS),
        ("dark.css", DARK_CSS),
        ("site.css", SITE_CSS),
    ] {
        assert!(
            !css.contains("--tali-font-head"),
            "{name} still reads --tali-font-head; headings take the body serif now"
        );
        assert!(
            !css.contains("system-ui"),
            "{name} still names system-ui; the theme owns its faces"
        );
    }
    assert!(TOKENS_CSS.contains(r#"--tali-font-body: 1.25rem/1.55 "Literata""#));
    assert!(TOKENS_CSS.contains(r#"--tali-font-mono: "JetBrains Mono""#));
}

/// The geometry and motion scales must describe what the sheets actually contain. The old
/// token file advertised "three roundness tiers, three elevation shadows, two motion
/// durations" while the sheets held three radii, ONE shadow and ONE duration.
#[test]
fn the_geometry_scale_is_one_radius_no_shadows_one_duration() {
    assert_eq!(TOKENS_CSS.matches("--tali-radius").count(), 1);
    assert!(!TOKENS_CSS.contains("--tali-shadow"));
    assert!(!TOKENS_CSS.contains("--tali-dur-slow"));
    for (name, css) in [("base.css", BASE_CSS), ("site.css", SITE_CSS)] {
        assert!(
            !css.contains("box-shadow"),
            "{name} still draws a box-shadow"
        );
        assert!(
            !css.contains("backdrop-filter"),
            "{name} still blurs a sticky bar"
        );
    }
}

/// One `--tali-scrim` token single-sources the "dim behind an overlay" backdrop, which used to
/// carry drifted black alphas per sheet. Folded to one token; no raw scrim literal survives
/// (each literal string was unique to its own backdrop rule). PA-F2.
///
/// **base.css dropped out of the per-sheet loop 2026-08-03**, visual minimalism pass: its only
/// two dimmed-overlay surfaces, the lightbox and the mobile TOC sheet, were both deleted (the
/// second in the same pass that added this note), and nothing else in base.css is a full-screen
/// modal backdrop. The deck's share modal left with the deck engine on 2026-08-08, and
/// site.css's book drawer with books on 2026-12-04, so the preview client's error overlay
/// is the one reader left.
#[test]
fn overlay_backdrops_share_the_scrim_token() {
    assert_eq!(
        TOKENS_CSS.matches("--tali-scrim:").count(),
        1,
        "--tali-scrim must be defined exactly once, in tokens.css :root"
    );
    assert!(
        !SITE_CSS.contains("rgba(0, 0, 0, .38)"),
        "site.css still ships the raw .38 book-drawer scrim; route it through --tali-scrim"
    );
}

/// The motion scale is exactly ONE duration (`--tali-dur`; `--tali-dur-slow` is gone, zero
/// consumers). A bare `.15s` once crept in as an undocumented second value; the guard stays
/// as a shape check, comparing `.15s` against `1.15s` so a distinct literal duration (an
/// intentional special, not part of the scale) is never mistaken for the stray. Neither
/// base.css nor site.css carries either today. PA-S3.
#[test]
fn no_stray_15s_duration_outside_the_motion_scale() {
    assert_eq!(
        BASE_CSS.matches(".15s").count(),
        BASE_CSS.matches("1.15s").count(),
        "base.css has a bare .15s transition; fold it to var(--tali-dur)"
    );
    assert!(
        !SITE_CSS.contains(".15s"),
        "site.css carries a stray .15s duration; fold it to var(--tali-dur)"
    );
}

/// Layout breakpoints are rem, so they scale with the reader's text-zoom; a `640px` width query
/// (the hero in base, one query in site) diverged under zoom. Every `@media` width in base/site
/// is expressed in rem. PA-F4.
#[test]
fn layout_breakpoints_are_rem_not_px() {
    for (sheet, css) in [("base.css", BASE_CSS), ("site.css", SITE_CSS)] {
        for line in css.lines().filter(|l| l.trim_start().starts_with("@media")) {
            assert!(
                !(line.contains("width:") && line.contains("px")),
                "{sheet} has a px width breakpoint (use rem so it scales with text-zoom): {}",
                line.trim()
            );
        }
    }
}

/// The callout family is the reader's semantic vocabulary. Every kind's border must clear the 3:1
/// graphical floor against the page, and body text must stay AA on its title tint: in both
/// themes. (The ICON's own contrast is not a WCAG requirement here: each callout also renders a
/// distinct icon shape and a text title, which puts the icon outside 1.4.11's "required to
/// understand" scope. It is held to 3:1 anyway as a quality bar, but only the two floors below
/// are compliance.)
///
/// `important` and `caution` stopped being author-reachable callout kinds on 2026-08-03,
/// and `tip` and `warning` on 2026-12-04 (`CALLOUT_KINDS`). The `tip` and `warning` tokens
/// stay scored here: the status colours, the copy confirmation and `.tali-stderr` use them.
/// `--tali-callout-important` still exists (`.tali-error`/`.tali-js-error` derive their
/// surface from it) and is scored separately, below.
#[test]
fn callout_family_meets_its_contrast_floors_in_every_theme() {
    for (theme, css, bg, fg) in [
        ("light", TOKENS_CSS, "#ffffff", "#22201a"),
        ("dark", TOKENS_DARK_CSS, "#14130f", "#eae7e0"),
    ] {
        for kind in ["note", "tip", "warning"] {
            let c = color_after(css, &format!("--tali-callout-{kind}:"));
            let border = wcag_contrast(c, bg);
            assert!(
                border >= 3.0,
                "{theme} callout-{kind} border {c}: {border:.2} on {bg} (need 3.0)"
            );
            let pct = if kind == "warning" { 13.0 } else { 12.0 };
            let tint = mix_over(c, pct, bg);
            let body = wcag_contrast(fg, &tint);
            assert!(
                body >= 4.5,
                "{theme} callout-{kind}: body text {body:.2} on its title tint {tint} (need 4.5)"
            );
        }
    }
}

/// The two exec/diagnostic surfaces (`.tali-stderr` derives from `--tali-callout-warning`,
/// `.tali-error`/`.tali-js-error` from `--tali-callout-important`) must stay legible AND
/// distinguishable from EACH OTHER, even though `important` is no longer a reachable callout
/// kind in its own right — it survives as the diagnostic-only error colour, because an error
/// is exactly the kind of DATA this theme's one colour rule carves out room for.
#[test]
fn diagnostic_surfaces_stay_legible_and_distinct_from_each_other() {
    for (theme, css, bg, fg) in [
        ("light", TOKENS_CSS, "#ffffff", "#22201a"),
        ("dark", TOKENS_DARK_CSS, "#14130f", "#eae7e0"),
    ] {
        let warn = color_after(css, "--tali-callout-warning:");
        let err = color_after(css, "--tali-callout-important:");
        assert!(
            wcag_contrast(warn, bg) >= 3.0,
            "{theme} stderr border {warn} fails the 3:1 floor on {bg}"
        );
        assert!(
            wcag_contrast(err, bg) >= 3.0,
            "{theme} error border {err} fails the 3:1 floor on {bg}"
        );
        let warn_tint = mix_over(warn, 13.0, bg);
        let err_tint = mix_over(err, 12.0, bg);
        assert!(
            wcag_contrast(fg, &warn_tint) >= 4.5,
            "{theme} stderr body text fails AA on its tint {warn_tint}"
        );
        assert!(
            wcag_contrast(fg, &err_tint) >= 4.5,
            "{theme} error body text fails AA on its tint {err_tint}"
        );
        assert_ne!(
            warn.to_ascii_lowercase(),
            err.to_ascii_lowercase(),
            "{theme}: stderr and error must not share a hue"
        );
    }
}

/// The exec output + diagnostic boxes (`.tali-stderr`/`.tali-error`/`.tali-js-error`) derive
/// their surface from the callout family (a color-mix of the callout token over the page bg,
/// identical to the matching callout's title tint) instead of per-theme literals. Body text on
/// that tint clears AA in every theme by the callout-contrast test, so no per-theme override is
/// needed and the print token-reset reaches them. Pin both halves so a future edit can't silently
/// re-introduce the ~6 per-theme literals PL12 removed.
#[test]
fn diagnostic_boxes_derive_from_callout_tokens_not_per_theme_literals() {
    assert!(
        BASE_CSS.contains("color-mix(in srgb, var(--tali-callout-warning) 13%, var(--tali-bg))"),
        ".tali-stderr must derive its surface from --tali-callout-warning over the bg"
    );
    assert!(
        BASE_CSS.contains("color-mix(in srgb, var(--tali-callout-important) 12%, var(--tali-bg))"),
        ".tali-error/.tali-js-error must derive their surface from --tali-callout-important"
    );
    // No per-theme (dark) `.tali-stderr`/`.tali-error` override survives.
    for (name, css) in [("dark.css", DARK_CSS), ("base.css", BASE_CSS)] {
        assert!(
            !css.contains("] .tali-stderr {") && !css.contains("] .tali-error {"),
            "{name} must not re-add a per-theme .tali-stderr/.tali-error override"
        );
    }
}

#[test]
fn print_and_high_contrast_blocks_outrank_every_theme_block() {
    // `dark.css` is inlined AFTER `base.css` (see page.rs), so a print/contrast override
    // written as `html[data-theme="dark"]` ties that theme block on specificity (0,1,1) and
    // LOSES on source order: printing from dark mode put #e6e6e6 ink on white paper.
    // Any `html[data-theme=…]` block (0,1,1) likewise outranks a bare `:root` (0,1,0), so a
    // themed page never got the `prefers-contrast: more` boost. A doubled `:root:root`
    // is (0,2,0), which outranks every `html[data-theme=…]` block regardless of order.
    let print_block = &BASE_CSS[BASE_CSS
        .rfind("@media print")
        .expect("the palette-forcing print block")..];
    assert!(
        print_block.contains(":root:root"),
        "the print block must outrank the theme blocks, not tie with them"
    );
    assert!(
        !print_block.contains("html[data-theme=\"dark\"], :root"),
        "the old tie-on-specificity selector is still present in the print block"
    );
    let contrast_block = &BASE_CSS[BASE_CSS
        .find("prefers-contrast: more")
        .expect("the prefers-contrast block")..];
    assert!(
        contrast_block.contains(":root:root"),
        "prefers-contrast: more must reach dark too, not only light"
    );
}

#[test]
fn syntax_comment_token_meets_wcag_aa() {
    // Batch 3b: the comment token was sub-AA (light 4.17) on its code background. Pin
    // >= 4.5:1 against the actual code-block backgrounds so a future palette edit can't
    // silently regress it.
    //
    // The ground is `--tali-code-bg`, READ from each palette rather than spelled: a literal
    // here scores the comment against a ground the page may no longer paint.
    let light_bg = color_after(TOKENS_CSS, "--tali-code-bg:");
    let light = color_after(BASE_CSS, ".tali-hl-comment { color: ");
    assert!(
        wcag_contrast(light, light_bg) >= 4.5,
        "light comment {light} vs {light_bg} = {:.2}",
        wcag_contrast(light, light_bg)
    );
    let dark_bg = color_after(TOKENS_DARK_CSS, "--tali-code-bg:");
    let dark = color_after(DARK_CSS, ".tali-hl-comment { color: ");
    assert!(
        wcag_contrast(dark, dark_bg) >= 4.5,
        "dark comment {dark} vs {dark_bg} = {:.2}",
        wcag_contrast(dark, dark_bg)
    );
}

/// Two fades that mark a target, not motion: under reduced motion the global rule collapses
/// every animation to .001ms, and a fade with fill-mode `forwards` then lands on its
/// transparent end keyframe, so the target is never marked. The preview's click-to-source
/// outline (`tali-hl-flash`) has that shape and went invisible. And on paper, a post's "back
/// to listing" link is chrome like the navbar beside it, a dead word, so it is hidden with it
/// (audit 2026-09-24, WP6 leftovers).
#[test]
fn reduced_motion_keeps_the_target_fades_and_print_drops_the_back_link() {
    let reduce =
        media_block(BASE_CSS, "(prefers-reduced-motion: reduce)").expect("the media block exists");
    assert!(
        reduce.contains("[data-block-id].tali-hl-flash { animation-duration: .7s !important; }"),
        "the click-to-source outline keeps its fade under reduced motion: {reduce}"
    );
    // The print chrome list: the rule that hides the controls also hides the navbar.
    let from = BASE_CSS
        .find("#tali-controls, #tali-diagnostics")
        .expect("the print chrome list");
    let hide = &BASE_CSS[from..from + BASE_CSS[from..].find('{').expect("a rule")];
    assert!(
        hide.contains(".tali-listing-backnav") && hide.contains(".tali-site-nav"),
        "the back link is hidden on paper with the navbar: {hide}"
    );
}

/// PA-F3: keyboard focus on a listing card missed the pointer-hover lift/border/title-tint,
/// so a keyboard reader tabbing the blog got no card affordance. The `:focus-visible` state
/// must mirror the `:hover` one.
#[test]
fn listing_card_gets_a_focus_visible_affordance() {
    assert!(
        SITE_CSS.contains(".tali-card:focus-visible")
            || SITE_CSS.contains(".tali-card:hover, .tali-card:focus-visible"),
        "a listing card must show its hover affordance on keyboard focus too"
    );
}

#[test]
fn h5_and_h6_are_not_dimmer_than_body_text() {
    // SKIM-1: h5/h6 were both `--tali-muted`, making the two DEEPEST headings the
    // lowest-contrast text on the page — lighter than the prose they introduce. It
    // compounds with title-block demotion, which pushes an author's `####` into `<h5>`.
    // h4-h6 became ONE selector list on 2026-08-15 (they had been three byte-identical
    // rules), so this looks up the rule that styles h5 rather than a line that starts with
    // it: the property being guarded is what the rule sets, not how the selector is spelled.
    let css = BASE_CSS;
    let at = css
        .find("\n  h4, h5, h6 {")
        .expect("base.css must style h5 and h6");
    let block = &css[at..at + css[at..].find('}').expect("an unterminated rule")];
    assert!(
        block.contains("h5") && block.contains("h6"),
        "the rule found must be the one that styles both: {block}"
    );
    assert!(
        !block.contains("--tali-muted"),
        "h5/h6 must not render dimmer than body text: {block}"
    );
}

#[test]
fn print_un_collapses_the_nested_toc_lists() {
    // SKIM-1: on screen `#TOC ul ul` is hidden and the scrollspy expands only the active
    // branch. On paper there is no scrollspy and no active section, so a printed page
    // showed 2 of 8 entries and silently dropped the rest.
    // base.css has several `@media print` blocks; the rule may live in any of them.
    assert!(
        BASE_CSS
            .split("@media print")
            .skip(1)
            .any(|blk| blk.contains("#TOC ul ul") && blk.contains("display: block")),
        "a print block must un-collapse #TOC ul ul"
    );
}

#[test]
fn the_scrollspy_derives_its_line_from_scroll_margin_not_the_website_navbar() {
    // SKIM-1: `line()` measured `.tali-site-nav`, so the query returned 0 on any page
    // without that navbar and the highlight lagged a whole section. `scroll-margin-top` is
    // correct under the site chrome and on a standalone page.
    // Match the CODE, not the word: the explanatory comment names the old selector.
    assert!(
        !TOC_SPY_JS.contains("querySelector(\".tali-site-nav\")"),
        "the spy must not measure the website-only navbar"
    );
    assert!(
        TOC_SPY_JS.contains("scrollMarginTop"),
        "the spy must derive its activation line from scroll-margin-top"
    );
}

/// The bundled faces are the two the theme owns, and nothing else. `fonts.css` must name
/// each one exactly as it sits on disk, because `build.rs`'s inliner matches the literal
/// `url(fonts/<name>.woff2)` and SILENTLY leaves an unmatched reference uninlined — which
/// ships a page that fetches a font that is not there.
#[test]
fn the_bundled_faces_are_literata_and_jetbrains_mono() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("assets/fonts")
        .filter_map(|e| {
            let p = e.ok()?.path();
            (p.extension()? == "woff2").then(|| p.file_name()?.to_str().map(String::from))?
        })
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "jetbrains-mono-latin-wght-normal.woff2".to_string(),
            "literata-latin-wght-italic.woff2".to_string(),
            "literata-latin-wght-normal.woff2".to_string(),
        ],
        "the bundled woff2 set changed"
    );
    for n in &names {
        assert!(
            FONTS_CSS_LINKED.contains(&format!("url(fonts/{n})")),
            "fonts.css does not reference {n} in the exact form build.rs inlines"
        );
    }
    // The other direction: disk -> CSS above only proves every file on disk is referenced.
    // A stray `url(fonts/typo.woff2)` added to fonts.css (a name that never landed on disk,
    // or a leftover from a rename) would pass that loop while shipping a page that fetches
    // a font build.rs never inlines. One `@font-face` src per vendored file, no more.
    // (Matches on `"src: url(fonts/"`, not the bare `"url(fonts/"` substring, because the
    // file's own doc comment names that pattern in prose.)
    assert_eq!(
        FONTS_CSS_LINKED.matches("src: url(fonts/").count(),
        names.len(),
        "fonts.css references a different number of fonts than assets/fonts/ holds"
    );
    assert!(
        !FONTS_CSS_LINKED.to_ascii_lowercase().contains("newsreader"),
        "Newsreader is retired; it must not be referenced"
    );
}

/// T6's core half, the KaTeX twin of the test above: [`KATEX_FONT_FILES`] must be exactly
/// the woff2 set vendored on disk, the linked sheet must reference each entry in the
/// exact `url(fonts/<name>)` form [`katex_css_linked_fonts`] rewrites (an unmatched name
/// silently ships a sheet that fetches a face the build never wrote), and the rewrite
/// must leave no woff2 ref behind. The inlined sheet keeps its base64: that is the
/// single-file build's self-containment promise.
#[test]
fn katex_font_files_match_the_vendored_sheet_and_rewrite_cleanly() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/katex/fonts");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("assets/katex/fonts")
        .filter_map(|e| {
            let p = e.ok()?.path();
            (p.extension()? == "woff2").then(|| p.file_name()?.to_str().map(String::from))?
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = KATEX_FONT_FILES
        .iter()
        .map(|(n, _)| n.to_string())
        .collect();
    listed.sort();
    assert_eq!(
        listed, on_disk,
        "KATEX_FONT_FILES drifted from assets/katex/fonts/"
    );
    for (name, _) in KATEX_FONT_FILES {
        assert!(
            KATEX_CSS_LINKED.contains(&format!("url(fonts/{name})")),
            "katex.min.css does not reference {name} in the exact form the rewrite matches"
        );
    }
    // Rewrite with the kind of hashed names a site build uses: every woff2 ref leaves,
    // the sibling href arrives, and no base64 enters. The woff/ttf fallback refs may
    // stay: the woff2 source is listed first in every `src:` list, so a browser never
    // requests them (they dangle identically in the inlined sheet).
    let hrefs: Vec<(&str, String)> = KATEX_FONT_FILES
        .iter()
        .map(|(n, _)| (*n, n.replace(".woff2", ".abcd.woff2")))
        .collect();
    let css = katex_css_linked_fonts(&hrefs);
    assert!(
        !css.contains("data:font"),
        "no base64 face may remain in the linked sheet"
    );
    for (name, href) in &hrefs {
        assert!(
            !css.contains(&format!("url(fonts/{name})")),
            "unrewritten woff2 ref: {name}"
        );
        assert!(
            css.contains(&format!("url({href})")),
            "missing rewritten ref: {href}"
        );
    }
    // And the single-file sheet still carries the faces inline (mode 2 of T6).
    assert!(
        KATEX_CSS.contains("url(data:font/woff2;base64,"),
        "the inlined KaTeX sheet must keep its base64 faces (single-file self-containment)"
    );
}

/// Upstream KaTeX declares no `font-display`, which means `auto`: the browser hides
/// math text until its face arrives. A throttled trace of a site page held it invisible
/// for up to 1.38 s (2026-11-13). The body faces in `fonts.css` already swap. The rule
/// is an edit to the vendored `katex.min.css`, so this is what notices an upgrade that
/// drops it, in both the linked sheet a site ships and the inlined one.
#[test]
fn every_katex_face_swaps_in_rather_than_hiding_the_math() {
    let hrefs: Vec<(&str, String)> = KATEX_FONT_FILES
        .iter()
        .map(|(n, _)| (*n, n.to_string()))
        .collect();
    for (sheet, css) in [
        ("linked", katex_css_linked_fonts(&hrefs)),
        ("inlined", KATEX_CSS.to_string()),
    ] {
        let faces: Vec<&str> = css.split("@font-face{").skip(1).collect();
        assert_eq!(
            faces.len(),
            KATEX_FONT_FILES.len(),
            "{sheet}: one face per font"
        );
        for face in faces {
            let rule = &face[..face.find('}').expect("an unclosed @font-face")];
            assert!(
                rule.contains("font-display:swap"),
                "{sheet}: a KaTeX face hides the math until it loads: {}",
                &rule[..rule.len().min(120)]
            );
        }
    }
}

// Marker literals below are each confirmed present via grep before use (see the Task 1
// report): base.css -> ".tali-title-block", dark.css -> the dark-theme syntax comment
// selector, site.css -> ".tali-site-nav" (site-only chrome), the code-enhance bundle
// -> "function taliCopyText" (defined in 01-registry.js), d3.min.js -> its source-map
// comment header, plot.umd.min.js -> its own header comment.

#[test]
fn shared_site_css_bundles_the_framework_sheets() {
    let css = shared_site_css();
    assert!(css.contains(".tali-title-block"), "base.css missing");
    assert!(
        css.contains("html[data-theme=\"dark\"] .tali-hl-comment"),
        "dark.css missing"
    );
    assert!(css.contains(".tali-site-nav"), "site.css missing");
}

#[test]
fn core_enhance_js_has_our_scripts_not_the_big_libs() {
    let js = core_enhance_js();
    assert!(js.contains("function taliCopyText"), "code-enhance missing");
    // The big vendored libs must NOT be in the always-on core bundle.
    assert!(!js.contains("d3js.org"), "d3 leaked into core");
    // The `{js}`-cell runtime must NOT be bundled into app.js either: it runs cells via
    // `new AsyncFunction`, whose `import()` resolves against the calling script, so folding
    // it into the shared `/_assets/app.js` would break a cell's page-relative
    // `import("./helper.js")`. It stays inline on the page instead (page.rs `tali_js_inline`).
    // `"tali-js cell error:"` is a literal unique to tali-js.js.
    assert!(
        !js.contains("tali-js cell error:"),
        "the {{js}}-cell runtime must stay inline, not in the shared app.js"
    );
}

/// PL10: a `{js}` runtime throw must not leak a raw stack trace to readers of BUILT output.
/// The error box shows the full stack only in the live preview (client.js defines
/// `taliOpenPageSource`); built/published pages get a terse themed message. The full error is
/// always kept in `console.error` for the author.
#[test]
fn js_cell_error_hides_the_stack_trace_in_built_output() {
    let js = TALIESIN_JS;
    assert!(
        js.contains("typeof window.taliOpenPageSource === \"function\"")
            && js.contains("This interactive element couldn't load."),
        "the {{js}}-cell error box must degrade to a terse message when not in the live preview"
    );
    assert!(
        js.contains("console.error(\"tali-js cell error:\", e)")
            && js.contains("String((e && e.stack) || e)"),
        "the full stack must remain in console.error + the preview branch"
    );
}

#[test]
fn jslibs_bundle_carries_its_libs() {
    let libs = js_cell_libs_js();
    assert!(
        libs.contains("d3js.org") && libs.contains("@observablehq/plot"),
        "d3/plot missing"
    );
}

// --- input-capability gating (the 2026-07-26 mobile audit's root cause) --------------
//
// Every decision about whether to show a keyboard hint, a hover-revealed control or a
// presenter tool used to be made from viewport WIDTH or from deck layout MODE. Both are
// proxies for "is this a touch device" and both fail the same way: a phone in landscape,
// or a phone in stepped mode, is treated as a desktop. The fix is the ordinary
// `hover`/`pointer` media features, so these tests assert the rules live INSIDE a
// capability query rather than merely existing somewhere in the sheet.
//
// Needling the bare selector would pass vacuously — every one of these selectors already
// appears in its sheet (that is the bug: it appears UNGATED). So each assertion slices the
// capability block out by brace matching first and needles only inside it. Restoring the
// bug (moving a rule back out of the block) fails the named test.

#[test]
fn media_block_slices_a_balanced_block_and_reports_a_missing_query() {
    // The helper is the load-bearing half of the tests below; a broken slicer would make
    // every one of them pass vacuously (it would report the whole sheet, or nothing).
    let css = "a { x: 1 }\n@media (hover: none) { b { y: 2 } @supports (z: 1) { c { w: 3 } } }\nd { v: 4 }";
    let body = media_block(css, "(hover: none)").expect("query present");
    assert!(body.contains("b { y: 2 }"), "inner rule sliced: {body}");
    assert!(body.contains("c { w: 3 }"), "nested block kept: {body}");
    assert!(!body.contains("d { v: 4 }"), "stopped at the close: {body}");
    assert!(!body.contains("a { x: 1 }"), "did not start early: {body}");
    assert!(
        media_block(css, "(pointer: coarse)").is_none(),
        "absent query"
    );
}

/// Regression pin for a Task 3 fix-round bug (visual minimalism pass, 2026-08-04): deleting
/// the mobile pull-up TOC sheet fixed the single-document layout (base.css's
/// `body.has-toc > #TOC { order: -1; position: static; ... }`, in its own `has-toc`
/// narrow-width block) but missed the SITE layout, which uses a different container
/// (`.tali-site-main.has-toc`, not `body.has-toc`). The sheet used to make `#TOC`
/// `position: fixed`, so its place in the DOM (after `<main>`) never mattered; once the
/// sheet was gone, a site page's on-page TOC rendered below the entire article at narrow
/// widths with no lift to correct it.
///
/// **This pins the CSS RULE'S PRESENCE, not its rendered effect**: it cannot see that the
/// TOC actually paints above the article (that needs a browser; verified by hand at
/// 390x844 and 1440x900 against a built `corpus/tech-blog` page and a `docs/guide` book
/// chapter for this fix). It only proves the declarations a regression would delete are
/// still in the sheet.
#[test]
fn site_toc_gets_the_same_narrow_width_order_lift_as_the_single_document_layout() {
    let block = media_block(SITE_CSS, "(max-width: 60rem)")
        .expect("site.css has no has-toc narrow-width query");
    assert!(
        block.contains(".tali-site-main.has-toc > #TOC"),
        "the site layout's narrow-width block no longer targets its own #TOC:\n{block}"
    );
    assert!(
        block.contains("order: -1"),
        "the lift above <main> is gone, so #TOC (which follows <main> in the DOM) would \
         strand at the bottom of the article again:\n{block}"
    );
    assert!(
        block.contains("position: static"),
        "#TOC would stay sticky/positioned instead of dropping into the in-flow stack:\n{block}"
    );
}

/// The burger and the on-page TOC used to collapse at two DIFFERENT widths: the TOC rail
/// gave up at 60rem, the burger only appeared at 40rem. Between the two, a reader got the
/// worst of both — no burger, and a 45vh block of contents wedged between the navbar and
/// the first sentence. One breakpoint now governs both, which is what lets the TOC move
/// into the panel rather than stack: there is no width where the rail is gone and the
/// panel is not there to receive it.
#[test]
fn the_burger_and_the_on_page_toc_collapse_at_one_breakpoint() {
    let wide = media_block(SITE_CSS, "(max-width: 60rem)")
        .expect("site.css has no narrow-width query at the rail's breakpoint");
    for needle in [
        ".tali-nav-burger",
        ".tali-nav-links",
        ".tali-nav-links.tali-nav-open",
    ] {
        assert!(
            wide.contains(needle),
            "`{needle}` is not in the 60rem block, so the burger does not exist at every \
             width where the TOC rail has collapsed:\n{wide}"
        );
    }
    // The other half, and the half a regression would actually hit: the burger rules must
    // not ALSO remain at 40rem. Two copies would both match on a phone, and the narrower
    // one wins on source order — so a later edit to the 60rem copy would silently do
    // nothing below 640px, which is the only width anyone tests by hand.
    if let Some(narrow) = media_block(SITE_CSS, "(max-width: 40rem)") {
        assert!(
            !narrow.contains(".tali-nav-burger"),
            "the burger rules are declared at BOTH breakpoints; the 40rem copy shadows the \
             60rem one on every phone:\n{narrow}"
        );
    }
}

/// `#TOC` carries rail styling from base.css — `position: sticky`, `max-height: 92vh`, a
/// collapse that hides every nested `ul` but the active branch's. All three are wrong in a
/// dropped-down panel, and all three are id-specificity, so the panel has to out-specify
/// them rather than merely declare after them.
#[test]
fn the_toc_sheds_its_rail_styling_once_it_is_inside_the_panel() {
    let wide = media_block(SITE_CSS, "(max-width: 60rem)").expect("no 60rem block");
    assert!(
        wide.contains(".tali-nav-links #TOC"),
        "nothing restyles the TOC for its life inside the panel, so it keeps a 92vh \
         sticky rail's geometry inside a dropdown:\n{wide}"
    );
    // The collapse is the one that reads as a bug rather than a blemish: `#TOC ul ul` is
    // `display: none` in base.css, so a reader opening the menu to jump to a subsection
    // would find only top-level headings unless the branch happened to be the active one.
    assert!(
        wide.contains(".tali-nav-links #TOC ul ul"),
        "the scrollspy's collapse still applies in the panel, hiding every subsection that \
         is not in the currently-read branch:\n{wide}"
    );
    // A long TOC plus the site links can exceed the viewport, and the panel is
    // `position: absolute` — without its own scroll the overflow is simply unreachable.
    assert!(
        wide.contains("overscroll-behavior"),
        "the panel can overflow the viewport with no way to reach the end, and a scroll \
         inside it chains out to the article behind:\n{wide}"
    );
}

/// The "Skip to table of contents" link must disappear exactly when the TOC is inside the
/// burger panel — where its target is `display: none` and unfocusable — and must SURVIVE
/// the no-JS narrow case, where the TOC never moved and is still stacked late in the tab
/// order. A media query cannot tell those two apart; the class the nav script sets can.
#[test]
fn the_skip_to_toc_link_is_withdrawn_only_when_the_toc_actually_moved() {
    assert!(
        SITE_CSS.contains(".tali-toc-in-nav .tali-skip-toc"),
        "nothing withdraws the skip link, so on a phone it points into a closed menu and \
         focuses nothing"
    );
    // The load-bearing half: gating this on width instead would take the link away from a
    // no-JS reader whose TOC is still sitting at the bottom of the DOM, which is the exact
    // reader it was added for.
    let wide = media_block(SITE_CSS, "(max-width: 60rem)").expect("no 60rem block");
    assert!(
        !wide.contains(".tali-skip-toc"),
        "the skip link is hidden by WIDTH, so a narrow reader with JS off loses it while \
         the TOC is still stranded after the article:\n{wide}"
    );
}

/// The nav script moves `#TOC` into the panel at DOMContentLoaded, and until then the
/// stacked block was laid out above the article: on a throttled 390px phone the article
/// moved from y=93 to y=307 and back, a layout shift of 0.23 (2026-11-13). The stacked
/// block takes no space while the mark the script sets is present, and only then: the
/// mark is absent with JS off and on a page with no navbar, and the stacked rule
/// (`site_toc_gets_the_same_narrow_width_order_lift_…`) is their fallback.
#[test]
fn the_stacked_toc_takes_no_space_on_a_page_whose_script_will_move_it() {
    let wide = media_block(SITE_CSS, "(max-width: 60rem)").expect("no 60rem block");
    assert!(
        wide.contains("html.tali-nav-wired .tali-site-main.has-toc > #TOC { display: none; }"),
        "the stacked TOC is painted above the article until the script moves it, and the \
         article jumps back up when it does:\n{wide}"
    );
    // Hidden by WIDTH alone, the TOC would vanish for a narrow reader with JS off and on a
    // standalone page, where nothing will ever move it into a panel.
    let hidden = ".tali-site-main.has-toc > #TOC { display: none";
    assert_eq!(
        SITE_CSS.matches(hidden).count(),
        SITE_CSS
            .matches(&format!("html.tali-nav-wired {hidden}"))
            .count(),
        "the stacked TOC is hidden somewhere without the script's mark"
    );
}

#[test]
fn hover_revealed_copy_controls_stay_reachable_without_a_hover() {
    // MOB-4: the control sat at `opacity: 0`, revealed only by `:hover`/`:focus-visible`, with
    // no `hover: none` fallback — so on a phone it was invisible (and copy-code is arguably
    // MORE valuable there, with no easy selection across a scrolling `<pre>`).
    let block =
        media_block(BASE_CSS, "(hover: none)").expect("base.css has no input-capability query");
    assert!(
        block.contains(".tali-copy"),
        "copy-code is still hover-only, so it is invisible on touch:\n{block}"
    );
    // Presence is NOT enough, and this half of the test exists because presence passed while
    // the fix did nothing. Both the override and `.tali-copy`'s own `opacity: 0` declaration
    // sit at (0,1,0), so the cascade is decided purely by source order. Assert the block
    // comes LAST.
    let zero_copy = BASE_CSS
        .find(".tali-copy { position: absolute")
        .expect("no .tali-copy base declaration");
    let gate = BASE_CSS
        .find("@media (hover: none) {")
        .expect("no capability block");
    assert!(
        gate > zero_copy,
        "the capability block is above an `opacity: 0` of equal specificity, so the cascade \
         silently discards it (gate at {gate}, .tali-copy at {zero_copy})"
    );
}

#[test]
fn touch_nav_tap_target_grows_without_growing_the_sticky_bar() {
    // MOB-7. The obvious fix is `min-height: 44px` on `.tali-nav-link`, and it is wrong:
    // browser-measured at 844x390 touch, it took the STICKY navbar from 52px to 75px —
    // 13.3% to 19.2% of a landscape phone's viewport. That trades an already-AA-passing
    // 26px target for permanent reading height on the device with the least of it, which
    // is exactly MOB-8's defect in different clothes. The target is expanded by a centred
    // overlay instead, which reaches into the row's existing padding and moves nothing.
    let block = media_block(SITE_CSS, "(hover: none) and (pointer: coarse)")
        .expect("site.css has no input-capability query");
    assert!(
        block.contains(".tali-nav-link::before"),
        "no tap-target overlay on touch nav links:\n{block}"
    );
    let link_rule = rule_block(block, ".tali-nav-link {");
    assert!(
        !link_rule.contains("min-height"),
        "`min-height` on the nav link grows the sticky bar (measured 52px -> 75px); use the \
         overlay:\n{link_rule}"
    );
}

/// A `collapse="true"` callout must show a disclosure caret in BOTH states.
///
/// `.callout-title` is `display: flex`, and a `<summary>` renders the browser's own
/// disclosure marker only at `display: list-item` — so before this rule a collapsed
/// callout was a title bar with no indicator whatsoever, and an OPEN collapsible one
/// was indistinguishable from a plain non-collapsible callout.
///
/// Asserted against BASE_CSS, never a rendered page: every page inlines the whole
/// stylesheet, so a page-level `contains` would pass on a page with no callouts.
#[test]
fn collapsible_callouts_carry_a_disclosure_caret() {
    let sel = ".callout-collapse > details > summary.callout-title";
    assert!(
        BASE_CSS.contains(&format!("{sel}::after")),
        "collapsible callouts need a trailing ::after caret"
    );
    assert!(
        BASE_CSS.contains(&format!("{sel}::-webkit-details-marker")),
        "Safari's native marker must be suppressed too"
    );
    // The caret trails, which is what distinguishes it from the leading `::before`
    // carets on folded code and proofs. Without `margin-left: auto` it would sit
    // flush against the title text instead of at the right edge of the tinted bar.
    let rule = rule_block(BASE_CSS, &format!("{sel}::after"));
    assert!(
        rule.contains("margin-left: auto"),
        "the caret must trail: {rule}"
    );
    assert!(
        rule.contains("rotate(45deg)"),
        "closed state points right: {rule}"
    );
    // Open rotates to point down, exactly like the proof caret.
    assert!(
        BASE_CSS.contains(
            ".callout-collapse > details[open] > summary.callout-title::after { transform: rotate(135deg); }"
        ),
        "open state must rotate the caret down"
    );
}

/// Mean advance of English lowercase text in Literata, in `em`.
///
/// MEASURED 2026-08-15 with the chrome-devtools MCP, on `corpus/analyst/index.tmd` built
/// with `--no-exec` and served statically at an 810px viewport (no mobile breakpoint
/// engages below that; `body { max-width: var(--tali-measure) }` renders its full 640px
/// column, confirmed via `getComputedStyle(document.body).maxWidth === "640px"`), 20px
/// body font, `document.fonts.check('20px Literata')` true (the vendored face, not a
/// fallback). A `white-space: pre` span holding four repeats of a 76-character ordinary
/// English sentence (including its spaces — an alphabet run overstates density, because
/// English is rich in narrow letters) was appended to a live paragraph and measured by
/// `getBoundingClientRect().width`: 9.5500 px/char at 20px = 0.4775 em/char. Stable
/// (identical to four decimal places) across five different paragraphs on the page,
/// re-affirming the brief's own pre-subsetting estimate of 0.4776 to within 0.0001.
///
/// This is a measurement, so it carries its date. The font hash below is what makes it
/// re-measurable rather than merely asserted: change the face and this test fails, which
/// is the point.
const LITERATA_MEAN_ADVANCE_EM: f64 = 0.4775;

/// The measure is pinned in CHARACTERS, because that is what a reader experiences and it is
/// what WCAG 1.4.8 bounds. Before this theme the column was 46rem: measured 96 characters of
/// capacity with filled paragraphs at 80-92, past the 80-character AAA ceiling and far past
/// the comprehension-optimal band.
///
/// This scores the token, which is the **widest** surface it produces: `body` is content-box,
/// so a standalone page's text column is the full 32em. A site page (`.tali-site-main`) is
/// `box-sizing: border-box` with `padding: 2rem 1rem`, so the same token yields a 608px column
/// there — about 63.7 characters, three-and-a-bit narrower and still inside the band. The band, not
/// the single number, is what this pins: both surfaces have to fit in it, so the assertion is
/// written against the wider one.
#[test]
fn the_measure_is_sixty_to_seventy_characters() {
    let em: f64 = {
        let d = TOKENS_CSS
            .split("--tali-measure:")
            .nth(1)
            .expect("--tali-measure is defined in tokens.css");
        let v = d.split(';').next().unwrap().trim();
        v.trim_end_matches("em")
            .parse()
            .unwrap_or_else(|_| panic!("--tali-measure must be in `em`, got `{v}`"))
    };
    let chars = em / LITERATA_MEAN_ADVANCE_EM;
    // The padded site column is the same token minus `2 x 1rem` at a 20px body.
    let padded = (em - 2.0 * 16.0 / 20.0) / LITERATA_MEAN_ADVANCE_EM;
    for (surface, c) in [
        ("a standalone page (content-box `body`)", chars),
        ("a site page (border-box, `padding: 2rem 1rem`)", padded),
    ] {
        assert!(
            (62.0..=72.0).contains(&c),
            "the measure renders {c:.1} characters on {surface}; keep it in 62..=72 \
             (WCAG 1.4.8 caps at 80). Either --tali-measure or the body face moved."
        );
    }
}

/// The advance constant above describes ONE font binary. If the binary changes, the constant
/// is stale and the measure test is measuring nothing. Hash the file so a swap cannot be
/// silent.
#[test]
fn the_body_face_is_the_one_the_measure_was_measured_on() {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/fonts/literata-latin-wght-normal.woff2");
    let bytes = std::fs::read(&p).expect("the vendored body face");
    // FNV-1a: no dependency, and collision resistance is irrelevant here — this only has
    // to notice that somebody replaced the file.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in &bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    assert_eq!(
        (bytes.len(), h),
        (48_072, 0x7176_a838_9de9_bbdb), // <- printed by the first run, 2026-08-15
        "the body face's BYTES changed. Two very different causes, and the likelier one \
         first: (a) `tools/subset-fonts.sh` was re-run and recompressed the same glyph data \
         — woff2 is brotli, so a different brotli or fontTools rewrites every byte while \
         every metric stays identical. Confirm the advance is unchanged and update only this \
         hash. (b) The FACE actually changed, in which case LITERATA_MEAN_ADVANCE_EM is stale: \
         re-measure it in a browser (render a paragraph, divide column width by realized \
         characters per line, divide by font-size) and update it and this hash together, \
         re-dating both."
    );
}

/// `--tali-mono-size` is DERIVED (0.5156 / 0.5625, the two measured x-heights) and must be
/// applied exactly ONCE, or the derivation it encodes is not what any page renders.
///
/// It was applied twice. `emit.rs` always emits `<pre><code>`, both elements match the
/// `pre, code` rule, and `pre > code` reset everything except the size — so the .92em
/// compounded: .92 x .92 = .8464em, **16.93px against the derived 18.4px**, measured in the
/// browser on the built guide (`getComputedStyle(pre > code).fontSize`). The `pre` rule's own
/// `font-size: .9em` hid it in plain sight: same specificity, earlier in the file, so it was
/// dead, and reading it made the size look accounted for.
///
/// Spec §6's "a `pre` at mono 0.92em fits ~58 columns" is computed against the size this
/// asserts, not against the one the compounding produced.
#[test]
fn the_derived_mono_size_is_applied_once_not_compounded() {
    assert_eq!(
        declaration_in(BASE_CSS, "pre, code {", "font-size"),
        Some("var(--tali-mono-size)"),
        "the mono size comes from the derived token"
    );
    assert_eq!(
        declaration_in(BASE_CSS, "pre > code {", "font-size"),
        Some("inherit"),
        "`<pre><code>` is what emit.rs emits, and the inner <code> matches `pre, code` too. \
         Without a reset the derived .92em multiplies itself"
    );
    assert_eq!(
        declaration_in(BASE_CSS, "\n  pre {", "font-size"),
        None,
        "the `pre` rule must not carry a font-size of its own: the later `pre, code` rule \
         has the same specificity and wins, so it is dead — and a dead declaration is how \
         the compounding stayed invisible"
    );
}

/// Labels are set in the case they should read. A label the tool generates (a nav link, a
/// date, a column head, `Figure 1`, the callout kind) is the reading face, set small and
/// muted; it was tracked uppercase mono, which the 2026-09-23 audit confirmed as the
/// generated "technical minimal" label. Negative tracking on display sizes stays legal.
#[test]
fn no_reader_facing_sheet_uppercases_or_tracks_a_label() {
    for (name, css) in [
        ("tokens.css", TOKENS_CSS),
        ("base.css", BASE_CSS),
        ("site.css", SITE_CSS),
    ] {
        let l = css.to_ascii_lowercase();
        assert!(
            !l.contains("text-transform: uppercase"),
            "{name}: text-transform: uppercase. Set the string in the case it should read"
        );
        for seg in l.split("letter-spacing:").skip(1) {
            let v = seg.split(&[';', '}'][..]).next().unwrap_or("").trim();
            assert!(
                v == "normal" || v == "0" || v.starts_with('-'),
                "{name}: letter-spacing: {v}. Positive tracking only exists to open up caps"
            );
        }
    }
}

/// Every chrome label on a built page is ONE small size of the reading face. `.85rem` matches the
/// retired mono label's x-height (.78rem x 0.5625 / 0.5156), so bars keep their height.
#[test]
fn the_tools_labels_are_the_reading_face_set_small() {
    const LABEL: &str = "font: var(--tali-font-body); font-size: .85rem; line-height: 1.2;";
    for (name, css, sel) in [
        ("base.css", BASE_CSS, ".tali-skip {"),
        ("base.css", BASE_CSS, "a.btn {"),
        ("base.css", BASE_CSS, ".tali-title-block .tali-title-meta {"),
        ("base.css", BASE_CSS, "thead th {"),
        ("base.css", BASE_CSS, ".callout-title.callout-kind {"),
        ("base.css", BASE_CSS, "details.tali-code-fold > summary {"),
        ("base.css", BASE_CSS, "#TOC {"),
        ("site.css", SITE_CSS, ".tali-nav-inner {"),
        ("site.css", SITE_CSS, ".tali-foot-inner {"),
        ("site.css", SITE_CSS, ".tali-card-date {"),
    ] {
        let b = rule_block(css, sel);
        assert!(
            b.contains(LABEL),
            "{name} `{sel}` is not the label size of the reading face: `{b}`"
        );
        assert!(
            !b.contains("--tali-font-mono"),
            "{name} `{sel}` still sets a label in the mono"
        );
    }
    // Anchored on the line start: `h4, h5, h6 {` also ends `h1, h2, h3, h4, h5, h6 {`.
    let h4 = rule_block(BASE_CSS, "\n  h4, h5, h6 {");
    assert!(
        !h4.contains("--tali-font-mono") && h4.contains("font-size: 1em;"),
        "h4-h6 are authored headings: the serif at body size, bold from the shared rule. \
         Got `{h4}`"
    );
}

/// A callout title is the author's in two of its three branches (`divs.rs`: `title=`, then a
/// leading heading, then the capitalized kind word), so only the generated branch,
/// `.callout-kind`, is set as a label. An authored title is the body size.
#[test]
fn only_a_generated_callout_kind_is_set_as_a_label() {
    // Anchored on the line start: `.callout-title {` also ends the shared `text-wrap: balance`
    // selector list near the top of the sheet.
    let base = rule_block(BASE_CSS, "\n  .callout-title {");
    assert!(
        base.contains("var(--tali-font-body)") && !base.contains(".85rem"),
        "an authored callout title is the serif at the body size. Got: `{base}`"
    );
    let kind = rule_block(BASE_CSS, ".callout-title.callout-kind {");
    assert!(
        kind.contains("font-size: .85rem;") && kind.contains("font-weight: 600;"),
        "the generated kind word is the label size, bold. Got: `{kind}`"
    );
    // The code-fold summary is one style now: `#| code-summary:` and the "Code" fallback read
    // the same, so the fallback has no rule of its own to drift.
    assert!(
        !BASE_CSS.contains("tali-code-label"),
        "the \"Code\" fallback needs no rule of its own"
    );
}

/// The reading scale is derived against the 1.25rem (20px) body, and the re-derivation that
/// fixed `h1`-`h6` stopped short of the selector beside them: `.tali-title-block .title` was
/// 2.1rem against `h1`'s 2.25rem, so a document's own title rendered smaller than a body `#`
/// heading. Measured in the browser.
///
/// Deliberately an explicit selector list rather than a sweep of every `font-size` in the
/// sheet: the `max-width: 30rem` block steps the title block down against a 16px body, so a
/// sweep would have to model the breakpoint's own body size to say anything true.
#[test]
fn the_serif_reading_scale_never_drops_below_the_body() {
    let body_px = {
        let f = TOKENS_CSS
            .split("--tali-font-body:")
            .nth(1)
            .expect("--tali-font-body is defined")
            .split(';')
            .next()
            .unwrap();
        rem_px(f.trim().split('/').next().unwrap())
    };
    assert_eq!(
        body_px, 20.0,
        "the body is 20px; the scale is derived from it"
    );

    // Newline-anchored, so a compound selector that ends in `h2 {` cannot match.
    for sel in [
        "\n  .tali-title-block .title {",
        "\n  h1 {",
        "\n  h2 {",
        "\n  h3 {",
    ] {
        let v = declaration_in(BASE_CSS, sel, "font-size")
            .unwrap_or_else(|| panic!("`{}` sets a font-size", sel.trim()));
        let px = rem_px(v);
        assert!(
            px >= body_px,
            "`{}` is {px}px against a {body_px}px body. Serif text the reader reads as a \
             heading may not be smaller than the prose it introduces; the small register in \
             this theme is the .85rem label, never a serif heading",
            sel.trim()
        );
    }

    let title =
        rem_px(declaration_in(BASE_CSS, "\n  .tali-title-block .title {", "font-size").unwrap());
    let h1 = rem_px(declaration_in(BASE_CSS, "\n  h1 {", "font-size").unwrap());
    assert!(
        title >= h1,
        "a document's own title is {title}px against h1's {h1}px: a body `#` heading \
         out-sizes the title of the page it is on"
    );

    // A listing title is prose and may not sit under the prose it lists.
    let card = rem_px(
        declaration_in(SITE_CSS, ".tali-card-title {", "font-size")
            .expect(".tali-card-title sets a font-size"),
    );
    assert!(
        card >= body_px,
        "a listing title is {card}px against a {body_px}px body; a title is never smaller \
         than the prose it lists"
    );
}

/// The checklist a reviewer would otherwise have to run by eye, as a gate. Each line is a
/// documented tell of generated or templated design; each is cheap to reintroduce by accident
/// and expensive to notice.
///
/// Static analysis of the bundled sheets, deliberately: a browser smoke test was decided
/// against with evidence on 2026-08-13 (notes/DO-NOT-REBUILD.md) and this must not become one.
#[test]
fn the_bundled_stylesheets_carry_no_generated_design_tells() {
    let sheets = [
        ("tokens.css", TOKENS_CSS),
        ("tokens-dark.css", TOKENS_DARK_CSS),
        ("base.css", BASE_CSS),
        ("dark.css", DARK_CSS),
        ("site.css", SITE_CSS),
    ];
    for (name, css) in sheets {
        let l = css.to_ascii_lowercase();
        for (needle, why) in [
            (
                "box-shadow",
                "separation is whitespace, then a ground shift, then a hairline",
            ),
            (
                "backdrop-filter",
                "an opaque ground and a 1px rule read the same",
            ),
            ("system-ui", "the theme owns its faces"),
            (
                "border-radius: 999px",
                "a pill badge is a tell; set the label as text",
            ),
            ("linear-gradient(135deg", "no decorative gradients"),
            ("translatey(-2px)", "hover may not move anything"),
            ("scale(1.05)", "hover may not move anything"),
        ] {
            assert!(!l.contains(needle), "{name}: {needle} — {why}");
        }
    }

    // Exactly one radius value, and it is small. `border-radius: 50%` (a circle) is the only
    // shape exclusion, and it is safe because it is bounded by construction: exactly one
    // literal value, so it cannot smuggle a pill radius through under a different guise. An
    // `em`-based exclusion (`!v.ends_with("em")`) lived here once and was deleted, not bounded:
    // `ends_with("em")` has no magnitude, so `border-radius: 40em` would have slipped past this
    // gate uncompared and unchecked by any needle (the only radius needle is the literal
    // `999px`) — a hole in the gate whose entire job is to close this one. It protected a case
    // that does not exist in any of the five sheets. If a real em-based radius is ever needed,
    // let this gate fail and add a bounded exclusion then, as a deliberate, reviewed decision —
    // do not restore a bare `ends_with("em")`.
    let mut radii: Vec<&str> = Vec::new();
    for (_, css) in sheets {
        for seg in css.split("border-radius:").skip(1) {
            let v = seg.split(';').next().unwrap_or("").trim();
            if v != "50%" && !v.starts_with("var(") && !v.is_empty() {
                radii.push(v);
            }
        }
    }
    radii.sort_unstable();
    radii.dedup();
    assert!(
        radii.iter().all(|v| {
            // `!important` is stripped before comparing, not admitted as a third allowed
            // value: base.css has one correct `border-radius: 0 !important`, but adding
            // "0 !important" to the allowed set would also let "999px !important" through,
            // which is exactly the tell this gate exists to catch.
            let stripped = v.trim_end_matches("!important").trim();
            stripped == "0" || stripped == "2px"
        }),
        "the radius scale drifted: {radii:?}. One token, 2px, objects only."
    );
}

/// The reading surface's vertical rhythm is the line box. Every margin between flow blocks is
/// a member of `{0.5U, U, 1.5U, 2U, 3U}` — the four-member scale spec §3 first carried could
/// not satisfy its own heading-ratio rule at more than one level, because from four values
/// the only legal pairs are `(2U, 0.5U)` = 4:1 and `(3U, U)` = 3:1 and the second is larger.
///
/// `0.25U` is admitted for the internal padding of a small object (a table cell), which the
/// spec's amended row scopes out of the block scale: `0.5U` is 15.5px and triples a row.
#[test]
fn the_reading_surface_margins_are_on_the_spacing_scale() {
    const SCALE: &[&str] = &[".25", ".5", "1.5", "2", "3"];
    for seg in BASE_CSS.split("calc(").skip(1) {
        let expr = seg.split(')').next().unwrap_or("");
        if !expr.contains("var(--tali-u)") {
            continue;
        }
        let factor = expr.split('*').next().unwrap_or("").trim();
        // `calc(-1 * (…))` is the margin-column pull, not a scale step.
        assert!(
            SCALE.contains(&factor) || factor.starts_with('-'),
            "`calc({expr})` uses {factor}U, which is not on the scale {SCALE:?}"
        );
    }
    // The heading ladder, with the ratios the spec's own rule asks for: 4:1 then 3:1.
    // Anchored on the newline and indent, not a bare `h2 {`, so a compound selector that ends
    // in `h2 {` cannot match: the trap `layout_escapes.rs`'s `rule()` helper carries a comment for.
    for want in [
        "\n  h2 { font-size: 1.6rem; line-height: 1.2; margin: calc(2 * var(--tali-u)) 0 calc(.5 * var(--tali-u)); }",
        "\n  h3 { font-size: 1.3rem; line-height: 1.3; margin: calc(1.5 * var(--tali-u)) 0 calc(.5 * var(--tali-u)); }",
    ] {
        assert!(
            BASE_CSS.contains(want),
            "the prose heading ladder must carry `{}`",
            want.trim()
        );
    }
}

/// Under 480px the body steps 20px -> 16px and every serif size steps with it, by the same
/// factor. It did not: `h1` had no override at all, so a document `.title` (1.7rem = 27.2px)
/// rendered SMALLER than a body `#` (2.25rem = 36px). Author decision, 2026-08-15: the mobile
/// scale is the desktop scale x 0.8, the factor the body already takes. The label size does
/// NOT move: it is a fixed .85rem on every surface and at every width.
#[test]
fn the_mobile_scale_keeps_the_title_above_the_headings() {
    let mobile = BASE_CSS
        .split("@media (max-width: 30rem) {")
        .nth(1)
        .expect("the mobile breakpoint")
        .split("\n  }")
        .next()
        .expect("the block ends");
    let size = |sel: &str| -> f64 {
        mobile
            .split(sel)
            .nth(1)
            .unwrap_or_else(|| panic!("{sel} has no mobile size in:\n{mobile}"))
            .split("font-size:")
            .nth(1)
            .unwrap()
            .split(&['r', ';'][..])
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    };
    let title = size(".tali-title-block .title {");
    let (h1, h2, h3) = (size("h1 {"), size("h2 {"), size("h3 {"));
    assert!(
        title > h1 && h1 > h2 && h2 > h3,
        "the scale must stay ordered: title {title} > h1 {h1} > h2 {h2} > h3 {h3}"
    );
    assert!(
        h3 * 16.0 >= 16.0,
        "no serif heading may sit under the 16px mobile body: h3 is {}px",
        h3 * 16.0
    );
}

/// The breakpoint that engages the margin column is DERIVED, not chosen: it is the sum of the
/// tracks that have to fit. A hand-picked number drifts away from the geometry the moment
/// either token moves, and nothing would say so.
#[test]
fn the_margin_column_breakpoint_is_the_sum_of_its_tracks() {
    // The engaged values live in the media query in base.css, not in tokens.css (which
    // declares the collapsed zero), so they are read from the query itself.
    let engaged = BASE_CSS
        .split("/* ENGAGED */")
        .nth(1)
        .expect("the engagement block is marked `/* ENGAGED */` so this test can find it");
    let note_w = token_len(engaged, "--tali-note-w:", "rem");
    let note_gap = token_len(engaged, "--tali-note-gap:", "rem");
    let measure_rem = token_len(TOKENS_CSS, "--tali-measure:", "em") * 1.25; // em of a 1.25rem body
    let want = 1.0 + measure_rem + note_gap + note_w + 1.0; // two 1rem page gutters
    // The query's value ends at `)`, not at a `;`, so it needs its own read.
    let got: f64 = engaged
        .split("@media (min-width:")
        .nth(1)
        .expect("the engagement block is a min-width query")
        .split(')')
        .next()
        .unwrap()
        .trim()
        .trim_end_matches("rem")
        .parse()
        .expect("the breakpoint is in rem");
    assert!(
        (got - want).abs() < 0.51,
        "the margin column engages at {got}rem but its tracks need {want}rem"
    );
}

/// JetBrains Mono's advance, in `em`. MEASURED 2026-08-15 from the vendored binary with
/// fontTools: `unitsPerEm` 1000, and all 229 non-combining glyphs carry an advance of 600.
/// It is a monospace, so unlike Literata's mean this is exact — but it still describes ONE
/// binary, which is what the hash below is for.
const JETBRAINS_MONO_ADVANCE_EM: f64 = 0.6;

/// A code block must leave the prose measure. At the measure a `pre` fits 55 columns inside
/// its own padding, against PEP 8's 79 and Black's 88 — so the code a reader meets was
/// clipped and scrolled in every render of this design. The grid gives it the band; this
/// asserts the capacity that buys, computed from the tokens rather than asserted in prose.
///
/// The floor is 100 because that is what `--tali-band` is DEFINED as (100 columns plus the
/// `pre`'s own padding, see tokens.css), so this is the arithmetic checking the token's own
/// claim rather than an independent preference. It is deliberately not the corpus's widest
/// line: that would be circular, and it is 106, which this does not fit.
#[test]
fn a_code_block_escapes_the_measure_and_clears_pep8() {
    let measure_em = token_len(TOKENS_CSS, "--tali-measure:", "em"); // 32em OF THE BODY
    let band_rem = token_len(TOKENS_CSS, "--tali-band:", "rem");
    let mono_em = token_len(TOKENS_CSS, "--tali-mono-size:", "em");
    let u_rem = token_len(TOKENS_CSS, "--tali-u:", "rem");

    // The body is 1.25rem, so an `em` of the body face is 20px and a `rem` is 16px. The band
    // is the WHOLE width of the box, not an overhang added to the measure — that is the
    // change this arithmetic tracks.
    let track_px = band_rem * 16.0;
    // `pre`'s padding is .5U on each side, asserted literally so this arithmetic cannot
    // drift away from the sheet it describes.
    assert!(
        BASE_CSS.contains("padding: calc(.5 * var(--tali-u))"),
        "pre's padding must be .5U, which this capacity figure subtracts"
    );
    let content_px = track_px - u_rem * 16.0; // 2 x .5U
    let col_px = JETBRAINS_MONO_ADVANCE_EM * mono_em * 20.0;
    let cols = content_px / col_px;
    let at_measure = (measure_em * 20.0 - u_rem * 16.0) / col_px;
    assert!(
        cols >= 100.0,
        "a code block fits {cols:.0} columns ({at_measure:.0} at the bare measure); the band \
         is defined as 100. Either --tali-band, the mono size or pre's padding moved."
    );
}

/// The advance above describes ONE binary. Same instrument as the body face's pin: hash the
/// file so a swap cannot be silent.
#[test]
fn the_mono_face_is_the_one_the_columns_were_measured_on() {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/fonts/jetbrains-mono-latin-wght-normal.woff2");
    let bytes = std::fs::read(&p).expect("the vendored mono face");
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in &bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    assert_eq!(
        (bytes.len(), h),
        (19_768, 0x9433_d6f3_a3e2_860d),
        "the mono face changed. Re-measure JETBRAINS_MONO_ADVANCE_EM from the binary \
         (fontTools: hmtx advance / head.unitsPerEm), update it and this hash together, \
         and re-date both."
    );
}

/// The width-escape arithmetic has ONE definition. It had three near-identical ones
/// (`.column-page/.column-screen`, `body.has-toc > main :is(…)`, and the `.tali-site-main`
/// twin of the second), plus two narrow-screen re-overrides and two rules that forced margin
/// notes back into the flow beside a TOC rail — seven places that had to agree, and the
/// clipping visible in every render of this design happened where they did not.
///
/// The replacement is a grid with named lines, so a block declares WHICH COLUMN it is in
/// instead of recomputing a centring formula. This test is the anti-drift half: it fails if a
/// second definition reappears.
#[test]
fn the_width_escape_has_exactly_one_definition() {
    for (name, css) in [("base.css", BASE_CSS), ("site.css", SITE_CSS)] {
        for (needle, why) in [
            (
                "--tali-escape-room",
                "the retired per-container escape budget",
            ),
            ("--tali-escape-w", "the retired computed escape width"),
            ("calc(50% - ", "the retired centring formula"),
            // The full-bleed class cut alongside this grid is deliberately NOT checked here.
            // Its tombstone is `every_retired_vocabulary_name_is_gone_unstyled_and_…` in
            // `render::validate`, which asks `css_has_class_selector` — a check that knows a
            // selector from a prefix of a longer name, where a bare `contains` here would
            // also fire on the comment in base.css explaining the removal.
        ] {
            assert!(
                !css.contains(needle),
                "{name} still carries `{needle}` ({why}); the reading grid replaced it"
            );
        }
    }
    // One track list, and every consumer names it rather than repeating it.
    assert_eq!(
        BASE_CSS.matches("--tali-prose-cols:").count(),
        1,
        "the track list must be declared exactly once"
    );
    assert_eq!(
        BASE_CSS
            .matches("grid-template-columns: var(--tali-prose-cols)")
            .count(),
        1,
        "every grid container shares one rule; a second one is a second definition"
    );
    // The preview mounts into `#tali-root` and a build into `#tali-main`; a grid that names
    // only one of them is invisible in exactly the loop the author works in.
    for id in ["#tali-main", "#tali-root"] {
        assert!(
            BASE_CSS.contains(id),
            "the reading grid must cover {id} (build page AND live preview mount)"
        );
    }
}
