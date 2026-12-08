//! The phone menu behind the navbar burger, run in node against stub elements: the toggle
//! shipped as the last part of the site's `app.js`.

use crate::support::node;

/// A tap anywhere outside the open menu closes it. On a phone that tap lands on the dimmed
/// area site.css draws under the panel, which belongs to the header, so the click arrives
/// at the header with the header itself as its target. A tap inside the panel closes it
/// only when it follows a link, and the burger still toggles: its click bubbles to the
/// header too, and must not be read as a tap outside.
#[test]
fn a_tap_outside_the_open_menu_closes_it() {
    let app = taliesin_core::site_app_js();
    let nav = app.rsplit("\n;\n").next().unwrap();
    assert!(
        nav.contains("getElementById('tali-nav-toggle')"),
        "the nav toggle is no longer the last part of app.js:\n{nav}"
    );
    let script = format!(
        r#"
const vm = require('vm');
function el(tag, cls, parent) {{
  const attrs = {{}}, listeners = {{}}, classes = new Set(cls ? cls.split(' ') : []);
  const e = {{
    tagName: tag, parentNode: parent, dataset: {{}},
    classList: {{
      add: (c) => classes.add(c),
      toggle: (c, on) => (on ? classes.add(c) : classes.delete(c)),
      contains: (c) => classes.has(c),
    }},
    setAttribute: (n, v) => {{ attrs[n] = String(v); }},
    getAttribute: (n) => (n in attrs ? attrs[n] : null),
    addEventListener: (t, f) => {{ (listeners[t] = listeners[t] || []).push(f); }},
    listeners,
    focus: () => {{}},
    contains(o) {{ for (let n = o; n; n = n.parentNode) if (n === e) return true; return false; }},
    closest(sel) {{
      for (let n = e; n; n = n.parentNode) {{
        if (sel.startsWith('.') ? n.classList.contains(sel.slice(1)) : n.tagName === sel.toUpperCase()) return n;
      }}
      return null;
    }},
  }};
  return e;
}}
const header = el('HEADER', 'tali-site-nav', null);
const inner = el('NAV', 'tali-nav-inner', header);
const burger = el('BUTTON', 'tali-nav-burger', inner);
burger.setAttribute('aria-expanded', 'false');
const menu = el('DIV', 'tali-nav-links', inner);
const link = el('A', 'tali-nav-link', menu);
const label = el('P', 'tali-nav-toc-label', menu);
const root = el('HTML', '', null);
const document = {{
  readyState: 'complete', documentElement: root, listeners: {{}},
  getElementById: (id) => ({{ 'tali-nav-toggle': burger, 'tali-nav-links': menu }}[id] || null),
  addEventListener: (t, f) => {{ (document.listeners[t] = document.listeners[t] || []).push(f); }},
  createElement: (t) => el(t.toUpperCase(), '', null),
}};
function tap(target) {{
  const e = {{ target, key: '' }};
  for (let n = target; n; n = n.parentNode) (n.listeners.click || []).forEach((f) => f(e));
  (document.listeners.click || []).forEach((f) => f(e));
  return burger.getAttribute('aria-expanded') + '/' + menu.classList.contains('tali-nav-open');
}}
const sandbox = {{ document, window: {{ matchMedia: () => ({{ matches: true, addEventListener: () => {{}} }}) }} }};
vm.runInNewContext({src}, sandbox);
console.log(JSON.stringify([
  tap(burger), tap(header),
  tap(burger), tap(inner),
  tap(burger), tap(label), tap(link),
  tap(burger), tap(burger),
  tap(header),
]));
"#,
        src = serde_json::to_string(nav).unwrap(),
    );
    let Some(got) = node(&script) else {
        return;
    };
    let got: Vec<String> = serde_json::from_str(&got).unwrap();
    let open = "true/true";
    let shut = "false/false";
    assert_eq!(
        got,
        [
            open, shut, // the dimmed area (the header itself) closes it
            open, shut, // so does the bar around the burger
            open, open, shut, // a tap in the panel closes it only on a link
            open, shut, // the burger's own click is not a tap outside
            shut, // a tap outside a closed menu does nothing
        ],
        "taps: burger, scrim, burger, bar, burger, panel label, panel link, burger, burger, scrim"
    );
}
