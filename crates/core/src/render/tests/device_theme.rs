//! The reader's device picks the palette: both ship, the pre-paint script follows the
//! OS, and no page or document can force one.

use super::*;

/// The reader's device is the only input to the theme. Three reader controls, a front-matter
/// key and the dev menu's wiring in the head script each used to offer another way in; this
/// pins every one shut, and pins the one toggle left (the preview dev menu's) where it lives.
#[test]
fn the_device_is_the_only_theme_control() {
    // The pre-paint script resolves the mode from the device. Its OS-change listener is
    // registered UNCONDITIONALLY: it used to be skipped whenever front matter forced a
    // mode, and that state is exactly what no longer exists.
    let head = theme_head();
    assert!(
        head.contains("prefers-color-scheme"),
        "the pre-paint script must resolve the mode from the device"
    );

    // No document can force a mode. This is the PARSER-side pin for the 2026-08-17 cut:
    // dropping a name from `KNOWN_KEYS` alone would merely make it *diagnosed* while the
    // resolver went on honouring it. So both halves: `theme:` is reported as a key this tool
    // does not have, and every page embeds the SAME pre-paint script whatever the front
    // matter says (`theme_head_for` takes the output mode, never a document).
    let forced = "---\ntitle: x\ntheme: dark\n---\n\nProse.\n";
    let doc = render_document(forced);
    assert!(
        doc.warnings.iter().any(|w| w.message.contains("theme")),
        "`theme:` must be reported as a key this tool does not have: {:?}",
        doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );
    let built = theme_head_for(OutputMode::Build);
    for src in [forced, "Prose.\n"] {
        assert!(
            render_html_page(src, "doc").contains(&built),
            "every page must embed the one unforced pre-paint script"
        );
    }

    // No page carries a reader control. THREE used to, each through a different door,
    // which is why all three are pinned at once: the Settings gear (server-rendered by
    // `site::chrome`), its floating fallback plus the Theme row (two code-enhance
    // fragments), and the Cmd-K palette's "Toggle light / dark theme" action.
    let page = render_html_page("# Title\n\nProse to read.\n", "doc");
    for gone in [
        "data-tali-settings",
        "tali-rmenu",
        "taliInitReaderMenu",
        "taliInitReaderPrefs",
        "taliGetThemeChoice",
    ] {
        assert!(
            !page.contains(gone),
            "a built page must carry no reader theme control, found `{gone}`"
        );
    }
    // The head script keeps none of the picker's read-backs and none of the dev menu's
    // toggle wiring: until 2026-08-16 every BUILT page carried `taliToggleTheme` and
    // `taliWireThemeToggles`, which matched nothing on a page that ships no client.
    for gone in [
        "taliGetThemePref",
        "taliGetThemeChoice",
        "choice: choice()",
        "taliToggleTheme",
        "taliWireThemeToggles",
        "data-tali-theme-toggle",
    ] {
        assert!(
            !head.contains(gone),
            "the pre-paint script must carry no picker or toggle wiring, found `{gone}`"
        );
    }

    // The one toggle left is the preview dev menu's. BOTH halves: `taliSetTheme` stays in
    // the head script (it owns the stored override and the repaint), and the preview client
    // creates and wires the button. Deleting the head copy without the client copy would
    // remove the only theme control left anywhere.
    assert!(
        head.contains("window.taliSetTheme"),
        "theme_head still owns the stored override and the repaint"
    );
    let client =
        std::fs::read_to_string(repo_root().join("web-client/client.js")).expect("client.js");
    for needle in ["data-tali-theme-toggle", "taliSetTheme", "tali:themechange"] {
        assert!(
            client.contains(needle),
            "the preview client must both create and wire the toggle: missing `{needle}`"
        );
    }
}

#[test]
fn both_palettes_ship_on_every_page_and_are_selected_by_data_theme() {
    // Neither built-in palette is ever a per-page override: both ship in every page and the
    // pre-paint script picks one by setting `data-theme`. That is what makes following the
    // device a runtime decision with no rebuild, and it is why removing the picker could
    // not have changed which colours a page carries.
    let page = render_html_page("# T\n\nx\n", "fb");
    assert!(
        page.contains("html[data-theme=\"dark\"]"),
        "scoped dark CSS not shipped"
    );
    assert!(page.contains("--tali-bg: #14130F"), "dark vars missing");
}

#[test]
fn printing_forces_the_light_theme_even_from_dark() {
    // The CSS override above only resets the *tokens*. `dark.css` also recolours the syntax
    // scopes (`.tali-hl-string` -> #a5d6ff, 1.6:1 on white paper), which are NOT tokenised.
    // Swapping `data-theme` to light for the duration of the print job neutralises them: the
    // same trick deck.js already uses. (The diagnostic boxes are now token-derived, so the
    // token reset already reaches those.)
    let head = theme_head();
    assert!(
        head.contains("beforeprint"),
        "the page must drop to the light theme while printing"
    );
    assert!(
        head.contains("afterprint"),
        "the page must restore the reader's theme after printing"
    );
}

/// A built page has no writer of `tali-theme`, so its head script is only the device
/// follower, and the canvas and status-bar colours are static metas. The preview head is the
/// full script, unchanged.
#[test]
fn a_built_page_ships_only_the_device_theme_script() {
    let built = theme_head_for(OutputMode::Build);
    let script_at = built.find("<script>").expect("an inline script");
    let script = &built[script_at..];
    assert!(
        script.ends_with("</script>"),
        "one script element: {script}"
    );
    assert_eq!(script.matches("<script").count(), 1, "one script: {script}");
    assert!(
        script.len() <= 400,
        "the whole <script> element is {} bytes, over the 400 budget",
        script.len()
    );
    // The four behaviours the script keeps: the device decides, an OS flip is followed live,
    // the event carries the mode, and print drops to light and comes back.
    for need in [
        "matchMedia('(prefers-color-scheme: dark)')",
        "q.addEventListener('change',a)",
        "new CustomEvent('tali:themechange',{detail:{mode:m}})",
        "addEventListener('beforeprint',function(){d.dataset.theme='light'})",
        "addEventListener('afterprint',a)",
    ] {
        assert!(
            script.contains(need),
            "built script lost `{need}`: {script}"
        );
    }
    for gone in ["taliSetTheme", "localStorage", "theme-color", "style."] {
        assert!(
            !script.contains(gone),
            "built script must not carry `{gone}`: {script}"
        );
    }

    // The colours are static markup, read from the same two constants as the preview's BG map.
    assert!(has_tag(
        &built,
        "meta",
        &[("name", "color-scheme"), ("content", "light dark")]
    ));
    for (media, hex) in [("light", "#ffffff"), ("dark", "#14130f")] {
        assert!(
            has_tag(
                &built,
                "meta",
                &[
                    ("name", "theme-color"),
                    ("content", hex),
                    ("media", &format!("(prefers-color-scheme: {media})")),
                ]
            ),
            "missing the {media} theme-color meta in {built}"
        );
    }

    // The same markup lands in a built page; the preview keeps its own.
    assert!(render_html_page("Prose.\n", "doc").contains(&built));
    let preview = theme_head_for(OutputMode::Preview);
    assert_eq!(preview, theme_head());
    assert!(!has_tag(&preview, "meta", &[("name", "theme-color")]));
    assert!(preview.contains("window.taliSetTheme"));
    assert!(preview.contains("localStorage"));
}

#[test]
fn the_preview_keeps_the_stored_theme_override() {
    let head = theme_head_for(OutputMode::Preview);
    for need in ["taliSetTheme", "tali-theme", "style.background"] {
        assert!(head.contains(need), "preview head lost `{need}`");
    }
}
