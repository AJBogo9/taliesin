//! The keyboard-scroll enhancer (`assets/js/code-enhance/16-scroll-a11y.js`), run in node
//! against stub elements that log every layout read and every attribute write.

use crate::support::node;

const SCRIPT: &str = include_str!("../../assets/js/code-enhance/16-scroll-a11y.js");

/// One scan measures every `<pre>` and `<table>` before it tags any of them. A write between
/// two reads makes the browser lay the page out again for the next read, once per block: on
/// a long math post that cost about 100 ms of a throttled phone's main thread. The second
/// scan (a resize that narrows nothing) undoes only what the first one added.
#[test]
fn scroll_regions_are_measured_before_any_is_tagged() {
    let script = format!(
        r#"
const vm = require('vm');
let log = [];
let enhance = null;
function el(tag, sw, cw) {{
  const attrs = {{}};
  return {{
    tagName: tag, sw, cw, attrs,
    get scrollWidth() {{ log.push('read'); return this.sw; }},
    get clientWidth() {{ log.push('read'); return this.cw; }},
    hasAttribute: (n) => n in attrs,
    getAttribute: (n) => (n in attrs ? attrs[n] : null),
    setAttribute: (n, v) => {{ log.push('write'); attrs[n] = String(v); }},
    removeAttribute: (n) => {{ log.push('write'); delete attrs[n]; }},
    querySelector: () => null,
  }};
}}
const els = [el('PRE', 500, 300), el('TABLE', 900, 300), el('PRE', 200, 300)];
const sandbox = {{
  window: {{
    taliEnhancers: {{ register: (f) => {{ enhance = f; }} }},
    addEventListener: () => {{}},
  }},
  document: {{ querySelectorAll: () => els }},
  requestAnimationFrame: () => 0,
}};
vm.runInNewContext({src}, sandbox);
const scan = () => {{
  log = [];
  enhance(sandbox.document);
  return log.lastIndexOf('read') < log.indexOf('write');
}};
const first = scan();
const tagged = els.map((e) => Object.assign({{}}, e.attrs));
els[0].sw = 300; // the first block no longer overflows
const second = scan();
console.log(JSON.stringify({{ first, second, tagged, after: els.map((e) => e.attrs) }}));
"#,
        src = serde_json::to_string(SCRIPT).unwrap(),
    );
    let Some(got) = node(&script) else {
        return;
    };
    let got: serde_json::Value = serde_json::from_str(&got).unwrap();
    assert_eq!(
        got["first"], true,
        "the first scan wrote before it finished reading"
    );
    assert_eq!(
        got["second"], true,
        "the second scan wrote before it finished reading"
    );
    assert_eq!(
        got["tagged"],
        serde_json::json!([
            {"tabindex": "0", "role": "region", "aria-label": "Scrollable code", "data-scroll-a11y": ""},
            {"tabindex": "0", "aria-label": "Scrollable table", "data-scroll-a11y": ""},
            {}
        ])
    );
    assert_eq!(
        got["after"],
        serde_json::json!([
            {},
            {"tabindex": "0", "aria-label": "Scrollable table", "data-scroll-a11y": ""},
            {}
        ])
    );
}
