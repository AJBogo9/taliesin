//! The hover-prefetch fallback (`assets/js/hover-prefetch.js`), run in node against a stub
//! DOM with fake timers. It must treat the same links as page links as the speculation rule
//! in `render/page.rs`, so the two cases below are the contract between them.

use crate::support::node;

const SCRIPT: &str = include_str!("../../assets/js/hover-prefetch.js");

/// Run the shipped script in a sandbox and evaluate `body` (JS) there. `env` is JS that
/// runs first and may set `supports`, `saveData` or `linkPrefetch` (whether a `<link>`
/// supports `rel=prefetch`). `body` sees `hover(href, ms)`, `touch(href)`,
/// `plain(href, extra)`, `links()` (the prefetch links, in order) and `fetched` (the URLs
/// fetched instead, in order).
fn run(env: &str, body: &str) -> Option<String> {
    let script = format!(
        r#"
const vm = require('vm');
let timers = [], nextId = 1, now = 0;
const listeners = {{}};
const appended = [];
let linkPrefetch = true;
const fetched = [];
const sandbox = {{
  URL,
  location: {{ href: 'https://s/posts/a/#top', origin: 'https://s' }},
  navigator: {{}},
  HTMLAnchorElement: class {{}},
  HTMLScriptElement: {{ supports: () => false }},
  document: {{
    head: {{ appendChild: (l) => appended.push(l) }},
    createElement: (t) => ({{
      tag: t,
      relList: {{ supports: (r) => linkPrefetch && r === 'prefetch' }},
    }}),
    addEventListener: (n, f) => {{ (listeners[n] = listeners[n] || []).push(f); }},
  }},
  fetch: (u) => {{ fetched.push(u); return Promise.resolve({{ blob: () => Promise.resolve(null) }}); }},
  setTimeout: (f, ms) => {{ const id = nextId++; timers.push({{ id, f, at: now + ms }}); return id; }},
  clearTimeout: (id) => {{ timers = timers.filter((t) => t.id !== id); }},
}};
{env}
vm.runInNewContext({src}, sandbox);
const fire = (name, ev) => (listeners[name] || []).forEach((f) => f(ev));
const advance = (ms) => {{
  now += ms;
  const due = timers.filter((t) => t.at <= now);
  timers = timers.filter((t) => t.at > now);
  due.forEach((t) => t.f());
}};
const anchor = (href, extra) => {{
  const svg = extra && extra.svg;
  const a = svg ? {{}} : new sandbox.HTMLAnchorElement();
  // an SVG <a> has an SVGAnimatedString for `href`, and is not an HTMLAnchorElement
  return Object.assign(a, {{
    href: svg ? {{ baseVal: href }} : new URL(href, 'https://s/posts/a/').href,
    target: '',
    hasAttribute: function (n) {{ return n in this.attrs; }},
    attrs: {{}},
  }}, extra || {{}});
}};
const target = (a) => ({{ closest: (sel) => (sel === 'a[href]' ? a : null) }});
const hover = (href, ms, extra) => {{
  const a = anchor(href, extra);
  fire('pointerover', {{ target: target(a), pointerType: 'mouse' }});
  advance(ms);
  fire('pointerout', {{ target: target(a), pointerType: 'mouse' }});
}};
const touch = (href) => fire('pointerdown', {{ target: target(anchor(href)), pointerType: 'touch' }});
const links = () => appended.map((l) => l.rel + ' ' + l.href);
{body}
"#,
        src = serde_json::to_string(SCRIPT).unwrap(),
    );
    node(&script)
}

#[test]
fn hover_prefetch_fetches_page_links_only() {
    let Some(got) = run(
        "",
        r#"
hover('/blog', 65);
hover('/blog', 65);            // same URL again: nothing new
hover('../b/#sec', 65);        // relative, hash dropped
hover('/blog.xml', 65);
hover('/files/x.pdf', 65);
hover('mailto:x@y.z', 65);
hover('https://other/page', 65);
hover('#top', 65);
hover('/posts/a/', 65);        // the current page
hover('/posts/a/#later', 65);  // the current page, other hash
hover('/dl', 65, { attrs: { download: '' } });
hover('/blank', 65, { target: '_blank' });
hover('/svg', 65, { svg: true }); // an SVG <a>: no throw, no prefetch
hover('/short', 64);           // left before 65 ms
touch('/tapped');              // no delay
console.log(JSON.stringify(links()));
"#,
    ) else {
        return;
    };
    assert_eq!(
        got,
        r#"["prefetch https://s/blog","prefetch https://s/posts/b/","prefetch https://s/tapped"]"#
    );
}

#[test]
fn hover_prefetch_stays_off_where_it_is_not_wanted() {
    for env in [
        "sandbox.HTMLScriptElement.supports = (t) => t === 'speculationrules';",
        "sandbox.navigator.connection = { saveData: true };",
    ] {
        let Some(got) = run(
            env,
            "hover('/blog', 65); touch('/tapped'); console.log(links().length + ' ' + fetched.length + ' ' + Object.keys(listeners).length);",
        ) else {
            return;
        };
        assert_eq!(got, "0 0 0", "env: {env}");
    }
}

/// Safari supports neither speculation rules nor `<link rel=prefetch>` (off by default
/// through Safari 27), so there the script fetches the page into the HTTP cache itself, on
/// the same hover and touch signals, and the click that follows finds it there.
#[test]
fn hover_prefetch_fetches_the_page_where_link_prefetch_is_off() {
    let Some(got) = run(
        "linkPrefetch = false;",
        r#"
hover('/blog', 65);
hover('/blog', 65);   // same URL again: nothing new
hover('/short', 64);  // left before 65 ms
touch('/tapped');
console.log(JSON.stringify([links(), fetched]));
"#,
    ) else {
        return;
    };
    assert_eq!(got, r#"[[],["https://s/blog","https://s/tapped"]]"#);
}
