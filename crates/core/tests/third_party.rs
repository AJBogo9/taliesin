use std::path::Path;

/// taliesin's OWN (AGPL-3.0) bundled scripts. Everything else in `assets/js/` is a
/// vendored third party that MUST be attributed by filename in THIRD_PARTY.md.
/// Adding a new vendored lib without documenting it fails `vendored_js_is_attributed`.
// (code-enhance.js is now authored as per-feature fragments under the
// `code-enhance/` subdirectory, which the non-recursive read_dir below skips.)
const OWN_JS: &[&str] = &["tali-js.js"];

fn third_party_md() -> String {
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(core.join("../../THIRD_PARTY.md"))
        .expect("THIRD_PARTY.md should exist at the repo root")
}

#[test]
fn vendored_js_is_attributed() {
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    let doc = third_party_md();
    let js_dir = core.join("assets/js");
    // Every name in OWN_JS must still be a file. An entry is an EXEMPTION from the
    // attribution assertion below, so once the script it named is deleted the entry becomes
    // a filename a future vendored bundle could arrive under and be waved through with no
    // THIRD_PARTY.md row. That is not hypothetical: a deleted script's name was left here
    // after wave 5, and three more after wave 7 — inert each time, and inert is one `git mv`
    // away from a licence hole. Stat each name directly rather than intersecting with the
    // walk below, so a future non-`.js` entry cannot pass silently.
    for own in OWN_JS {
        assert!(
            js_dir.join(own).is_file(),
            "OWN_JS names `{own}`, which no longer exists in assets/js. An entry for a \
             deleted script is a filename a future vendored bundle could be silently \
             exempted from attribution under -- delete it with the script."
        );
    }
    for entry in std::fs::read_dir(&js_dir).expect("assets/js should exist") {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        if !name.ends_with(".js") || OWN_JS.contains(&name.as_str()) {
            continue;
        }
        assert!(
            doc.contains(&name),
            "vendored asset `{name}` is not attributed in THIRD_PARTY.md \
             (document it, or add it to OWN_JS if it is taliesin's own)"
        );
    }
}

#[test]
fn removed_deps_are_not_listed() {
    let doc = third_party_md();
    // `Pyodide` covers the whole withdrawn stack: the vendored CPython/WASM runtime went
    // with it, and so did NumPy's wheel and the CPython build inside it. Listing all three
    // keeps a half-reverted re-vendor (bytes back, attribution stale, or the reverse) red.
    // `paged.js` went with the print track on 2026-08-08; its bundle, its version gate and
    // its verbatim MIT notice in `assets/js/LICENSES.md` went in the same commit, so a
    // stale row here would attribute a library this repository no longer redistributes.
    // `PowerShell` is the vendored `.sublime-syntax` grammar, deleted 2026-08-09 with the
    // whole `assets/syntaxes/` directory. It is the one entry here that was never a
    // *dependency*: it was redistributed source, so a stale row would be a licence claim
    // about bytes this binary no longer carries. `Mermaid` went on 2026-12-04, with its
    // vendored bundle and its notice in `assets/js/LICENSES.md`.
    for gone in [
        "reveal.js",
        "highlight.js",
        "Pyodide",
        "NumPy",
        "CPython",
        "paged.js",
        "PowerShell",
        "Mermaid",
        "mermaid",
    ] {
        assert!(
            !doc.contains(gone),
            "THIRD_PARTY.md still lists removed dependency `{gone}`"
        );
    }
}
