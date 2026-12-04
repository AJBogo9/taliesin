//! The `{{< input >}}` shortcode and the controls it emits.

use super::*;

#[test]
fn input_slider_shortcode_emits_reactive_control() {
    let doc = render_document_scoped_with_site(
        "{{< input name=\"k\" type=\"slider\" min=\"1\" max=\"10\" value=\"3\" label=\"k\" >}}\n",
        std::path::Path::new("."),
        None,
    );
    let h = doc.body_html();
    assert!(has_tag(&h, "*", &[("class", "tali-input")]), "wrapper: {h}");
    assert!(
        has_tag(&h, "*", &[("data-tali-input", "k")]),
        "named input: {h}"
    );
    assert!(has_tag(&h, "*", &[("type", "range")]), "range control: {h}");
    assert!(
        has_tag(&h, "*", &[("min", "1")])
            && has_tag(&h, "*", &[("max", "10")])
            && has_tag(&h, "*", &[("value", "3")])
    );
    assert!(
        has_element(
            &h,
            "output",
            &[
                ("class", "tali-input-out"),
                ("for", "tali-in-k"),
                ("data-tali-out", "*")
            ],
            "3</output>"
        ),
        "slider readout, tied to its control via for= (PA-M9): {h}"
    );
    assert!(h.contains(">k</label>"), "label: {h}");
}

/// The `data-block-id` of a `tali-input` block, extracted from rendered `body_html`.
fn tali_input_block_id(h: &str) -> String {
    let key = "class=\"tali-input\" data-block-id=\"";
    let i = h.find(key).expect("a tali-input block") + key.len();
    h[i..].split('"').next().unwrap().to_string()
}

#[test]
fn input_control_id_is_position_independent() {
    let p = std::path::Path::new(".");
    let input = "{{< input name=\"rate\" type=\"slider\" min=\"0\" max=\"20\" value=\"8\" >}}\n";
    let top = render_document_scoped_with_site(input, p, None).body_html();
    let shifted =
        render_document_scoped_with_site(&format!("A leading paragraph.\n\n{input}"), p, None)
            .body_html();
    // The control id is derived from the reactive name, not the source line, so it is the
    // same whether the input sits at the top or is shifted down by an edit above.
    assert!(
        has_tag(&top, "*", &[("id", "tali-in-rate")]),
        "name-based control id at top: {top}"
    );
    assert!(
        has_tag(&shifted, "*", &[("id", "tali-in-rate")]),
        "name-based control id when shifted: {shifted}"
    );
    // Therefore the input block's content-hash `data-block-id` is stable across the shift —
    // the invariant a live deck re-mount / incremental diff relies on to keep control state.
    assert_eq!(
        tali_input_block_id(&top),
        tali_input_block_id(&shifted),
        "the input block's data-block-id must be position-independent"
    );
}

#[test]
fn duplicate_input_names_get_deduped_control_ids() {
    let p = std::path::Path::new(".");
    let h = render_document_scoped_with_site(
        "{{< input name=\"rate\" type=\"slider\" >}}\n\n{{< input name=\"rate\" type=\"slider\" >}}\n",
        p, None,
    )
    .body_html();
    // Two controls can bind the same reactive name (e.g. the same control on two slides);
    // their DOM ids must still be unique, so the second dedups with a `-N` suffix.
    assert!(
        has_tag(&h, "*", &[("id", "tali-in-rate")]),
        "first control id: {h}"
    );
    assert!(
        has_tag(&h, "*", &[("id", "tali-in-rate-1")]),
        "second deduped control id: {h}"
    );
}

#[test]
fn input_shortcode_other_types_emit_their_native_control() {
    // `number` and `text` were cut on 2026-12-04: an unknown type, diagnosed, never a field.
    for t in ["number", "text"] {
        let doc = render_document_scoped_with_site(
            &format!("{{{{< input name=\"n\" type=\"{t}\" >}}}}\n"),
            std::path::Path::new("."),
            None,
        );
        assert!(!doc.body_html().contains(&format!("type=\"{t}\"")), "{t}");
        assert!(
            doc.warnings
                .iter()
                .any(|w| w.message.contains("unknown input type")),
            "{t}: {:?}",
            doc.warnings
        );
    }
    let p = std::path::Path::new(".");
    let cb = render_document_scoped_with_site(
        "{{< input name=\"on\" type=\"checkbox\" value=\"true\" >}}\n",
        p,
        None,
    )
    .body_html();
    assert!(
        has_tag(&cb, "*", &[("type", "checkbox")]) && cb.contains(" checked"),
        "checked: {cb}"
    );

    let sel = render_document_scoped_with_site(
        "{{< input name=\"c\" type=\"select\" options=\"a,b,c\" value=\"b\" >}}\n",
        p,
        None,
    )
    .body_html();
    assert!(has_tag(&sel, "select", &[]), "select: {sel}");
    assert!(
        has_element(&sel, "option", &[], "a</option>")
            && has_element(&sel, "option", &[("selected", "*")], "b</option>"),
        "options: {sel}"
    );
}
