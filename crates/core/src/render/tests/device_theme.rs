//! The reader's device picks the palette: both ship, the pre-paint script follows the
//! OS, and no page or document can force one.

use super::*;

#[test]
fn a_built_page_ships_no_reader_facing_theme_control() {
    // The device decides the theme and nothing a reader can reach may override it. THREE
    // controls used to, each through a different door, which is why this pins all three at
    // once rather than trusting any one deletion: the Settings gear (server-rendered by
    // `site::chrome`), its floating fallback plus the Theme row (two code-enhance
    // fragments), and the Cmd-K palette's "Toggle light / dark theme" action — that last
    // one self-gated on a global `theme_head` ships in every page, so it was offered on
    // every static build, and removing only the gear would have left it standing.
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
}

#[test]
fn the_pre_paint_script_follows_the_device_and_nothing_can_force_it() {
    // The device is the only input to the resolved mode. The OS-change listener is
    // registered UNCONDITIONALLY: it used to be skipped whenever front matter forced a
    // mode, and that state is exactly what no longer exists, so a surviving guard would
    // be a branch that can never be taken.
    let head = theme_head();
    assert!(
        head.contains("prefers-color-scheme"),
        "the pre-paint script must resolve the mode from the device"
    );
    // The picker's read-backs. `taliGetThemePref` had NO consumer anywhere in the tree even
    // before this change; `taliGetThemeChoice` had exactly one, the Theme row.
    for dead in ["taliGetThemePref", "taliGetThemeChoice"] {
        assert!(
            !head.contains(dead),
            "`{dead}` existed only for the picker's read-back and must not survive it"
        );
    }
    assert!(
        !head.contains("choice: choice()"),
        "the tali:themechange detail carried `choice` only so the picker could re-sync"
    );
}

#[test]
fn a_document_cannot_force_its_theme_because_the_key_is_gone() {
    // The PARSER-side pin for the 2026-08-17 cut, which is the only thing that says a read
    // is really gone: dropping a name from `KNOWN_KEYS` alone would merely make it
    // *diagnosed* while the resolver went on honouring it — `listing: sort:` answered
    // "deleted" for eleven days while `parse_listing_spec` kept reversing the cards.
    //
    // So this asserts both halves. `theme:` is no longer a known key (an author who writes
    // one is told, rather than being silently ignored), and every page embeds the SAME
    // pre-paint script whatever the front matter says. `theme_head()` takes no argument,
    // so there is no per-document input a mode could enter through at all.
    let doc = render_document("---\ntitle: x\ntheme: dark\n---\n\nProse.\n");
    assert!(
        doc.warnings.iter().any(|w| w.message.contains("theme")),
        "`theme:` must be reported as a key this tool does not have: {:?}",
        doc.warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );
    let script = theme_head();
    for src in ["---\ntitle: x\ntheme: dark\n---\n\nProse.\n", "Prose.\n"] {
        assert!(
            render_html_page(src, "doc").contains(&script),
            "every page must embed the one unforced pre-paint script"
        );
    }
}

#[test]
fn the_dev_menu_toggle_is_wired_in_the_preview_client_not_the_head_script() {
    // `theme_head` defined `taliToggleTheme`, `taliWireThemeToggles` and two inline SVG
    // icons until 2026-08-16, and every BUILT page carried them. Only the preview client
    // ever creates the `[data-tali-theme-toggle]` they look for, and a build ships no
    // client, so on a published page that wiring ran once, matched nothing and returned:
    // 1,693 bytes (537 gzipped, 6% of a page) that could not fire.
    //
    // BOTH halves are pinned. Deleting the head-script copy without landing the client copy
    // silently removes the only theme control left anywhere, and no other test would notice.
    let head = theme_head();
    for gone in [
        "taliToggleTheme",
        "taliWireThemeToggles",
        "data-tali-theme-toggle",
    ] {
        assert!(
            !head.contains(gone),
            "theme_head must not carry the dev menu's toggle wiring, found `{gone}` — it \
             belongs in web-client/client.js, beside the button it wires"
        );
    }
    // `taliSetTheme` is the whole boundary and stays here: it owns the stored override and
    // the repaint. The client reads the current mode off `html[data-theme]`, which `apply`
    // writes, so nothing private has to cross over.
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
