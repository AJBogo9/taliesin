// @ts-check
// Prefetch a page link when the pointer rests on it, for browsers without speculation
// rules (Firefox, Safari). Chrome prerenders from the `speculationrules` script instead.
// Safari has no `<link rel=prefetch>` either (off by default through Safari 27), so there
// the page is fetched into the HTTP cache directly.
// A page link is the same set that rule matches: same origin, no dot in the path, not the
// current page, no `download`, not `target=_blank`.
(function () {
  if (typeof HTMLScriptElement !== "undefined" && HTMLScriptElement.supports && HTMLScriptElement.supports("speculationrules")) return;
  var conn = /** @type {any} */ (navigator).connection;
  if (conn && conn.saveData) return;

  var probe = /** @type {HTMLLinkElement} */ (document.createElement("link"));
  var linkPrefetch = !!(probe.relList && probe.relList.supports && probe.relList.supports("prefetch"));
  var HOVER_MS = 65;
  /** @type {Set<string>} */
  var seen = new Set();
  /** @type {number | undefined} */
  var timer;

  /** @param {EventTarget | null} t @returns {string | null} the page URL to fetch, hash dropped */
  function pageUrl(t) {
    var a = t && /** @type {Element} */ (t).closest && /** @type {Element} */ (t).closest("a[href]");
    // an SVG <a> matches too, but its `href` is not a string
    if (!(a instanceof HTMLAnchorElement)) return null;
    var el = a;
    if (el.hasAttribute("download") || el.target === "_blank") return null;
    var u = new URL(el.href);
    if (u.protocol !== "http:" && u.protocol !== "https:") return null;
    if (u.origin !== location.origin || u.pathname.indexOf(".") !== -1) return null;
    u.hash = "";
    var here = new URL(location.href);
    here.hash = "";
    return u.href === here.href ? null : u.href;
  }

  /** @param {string} href */
  function prefetch(href) {
    if (seen.has(href)) return;
    seen.add(href);
    if (!linkPrefetch) {
      // Read the body so the whole page reaches the HTTP cache the click will read.
      fetch(href).then(function (r) { return r.blob(); }).catch(function () {});
      return;
    }
    var l = document.createElement("link");
    l.rel = "prefetch";
    l.href = href;
    document.head.appendChild(l);
  }

  document.addEventListener("pointerover", function (e) {
    const href = pageUrl(e.target);
    if (!href) return;
    clearTimeout(timer);
    timer = setTimeout(function () { prefetch(href); }, HOVER_MS);
  });
  document.addEventListener("pointerout", function () { clearTimeout(timer); });
  document.addEventListener("pointerdown", function (e) {
    if (/** @type {PointerEvent} */ (e).pointerType !== "touch") return;
    const href = pageUrl(e.target);
    if (href) prefetch(href);
  });
})();
