// Native interactive `{js}` cells — a tiny enhancer that replaces the vendored
// 440 KB Observable runtime. Each `{js}` cell is emitted (render/mod.rs) as a
// `<script type="application/tali-js">` carrying the author's JS plus a sibling
// target `<div>`; this enhancer runs the source with a small scope and mounts a
// returned DOM node into the target. Plot + d3 are vendored globals (window.Plot,
// window.d3); Three.js is dynamically `import()`ed by the cell itself.
//
// The corpus's whole reactive surface is single-input fan-out (one input -> a few
// sink cells; intermediate helpers are pure), so there is no dataflow engine here:
// inputs are plain DOM elements and a sink re-runs when a named input fires. Cell
// kinds (from `//|` options):
//   //| viewof: NAME  -> returns a DOM input; registered as input NAME, mounted.
//   //| name: NAME    -> return value stored in the shared scope as NAME.
//   //| input: A, B   -> sink: re-runs when input/define A or B changes.
//   (none)            -> one-shot: runs once; re-runs when a Python define lands.
//
// Cell scope: { get(n), set(n,v), value(n), defines, onInput(names,cb), container,
// invalidation }. Registered through the taliEnhancers registry;
// idempotent (a `data-tali-ran` guard) so it is safe to re-run after every mount.
//
// `publish` is deliberately absent from that list: it is a language-only hook, passed to a
// language's `setup` as a fourth argument and never placed on the author-facing scope.
//
// The server names the cell in `render/client_lang.rs`: `is_client_lang` decides a fence is
// a `{js}` cell, and its source rides in a `<script type="application/tali-js">`
// (`JS_CELL_MIME`) inside a `.tali-js-cell` wrapper (`JS_CELL_CLASS`). `languages` below
// maps that script type to the function that runs it, and `{js}` is its one entry.
// Everything outside that function (mounting the returned node, publishing `//| name`,
// registering `//| viewof`, the dependency graph, the live region, the error box, teardown)
// is written once against the shared wrapper contract.
(function () {
  "use strict";
  var AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;

  /**
   * A client-side cell language: given the cell's source, its scope api, its parsed
   * `//|` options and the language-only hooks, return the thing that runs it. `run` is
   * called once on mount and again on every scheduled re-run; `dispose` (optional) is
   * called when the cell is torn down. A language never mounts the returned value itself —
   * the shared wrapper does.
   *
   * `hooks` carries what a LANGUAGE may do and author source may not. It is a separate
   * argument precisely because `api` is passed through to author cell source verbatim.
   * @typedef {(src: string, api: any, opts: {name: string|null, viewof: string|null,
   *   inputs: string[], kind: string}, hooks: {publish: (n: string, v: any) => Promise<void>})
   *   => {run: () => any, dispose?: () => void}} TaliLangSetup
   */
  /** @type {Record<string, TaliLangSetup>} */
  var languages = {};

  /**
   * @typedef {Object} TaliJsCell
   * @property {string} kind
   * @property {() => Promise<void>} run
   * @property {string | null} defines
   * @property {string[]} inputs
   * @property {HTMLElement} container
   * @property {() => void} dispose
   * @property {{name: string, cb: () => void}[]} listeners
   */
  /**
   * @typedef {Object} TaliJsGraph
   * @property {Record<string, TaliJsCell[]>} consumers
   * @property {TaliJsCell[]} order
   * @property {TaliJsCell[]} cyclic
   */
  /**
   * @typedef {Object} TaliJsRuntime
   * @property {Record<string, any>} scope
   * @property {Record<string, HTMLElement>} inputs
   * @property {Record<string, any>} defines
   * @property {Record<string, Set<() => void>>} listeners
   * @property {TaliJsCell[]} cells
   * @property {Record<string, Record<string, any>>} state
   * @property {TaliJsGraph} [graph]
   * @property {string[]} dropped names a teardown unpublished since the last mount
   */

  // Per-page singleton. Reset implicitly on navigation/reload; on a full re-mount
  // the fresh DOM has no `data-tali-ran` guards, so every cell re-runs and rebuilds.
  /** @returns {TaliJsRuntime} */
  function rt() {
    if (!window.__talijs) {
      window.__talijs = {
        scope: {}, inputs: {}, defines: {}, listeners: {}, cells: [], dropped: [],
      };
    }
    return /** @type {TaliJsRuntime} */ (window.__talijs);
  }

  /** @param {any} el @returns {any} */
  function readValue(el) {
    if (!el) return undefined;
    if (el.type === "checkbox") return el.checked;
    if (el.type === "range") return el.valueAsNumber;
    if (el.value !== undefined) return el.value;
    return undefined;
  }

  // --- shareable control state in the URL fragment --------------------------
  // `{{< input >}}` controls persist their values to the URL fragment as
  // `name=value&...`, so a link captures the current view and reopening it (or a
  // live-swap) restores every control + its downstream cells. A plain anchor
  // fragment (`#heading`, no `=`) is left untouched, so heading / footnote / xref
  // links still work; the first control change then replaces it with state.
  function parseInputFragment() {
    /** @type {Record<string, string>} */
    var out = {};
    var h = (location.hash || "").replace(/^#/, "");
    var q = h;
    if (q.indexOf("=") < 0) return out; // a plain anchor, not control state
    q.split("&").forEach(function (kv) {
      var i = kv.indexOf("=");
      if (i < 0) return;
      try {
        out[decodeURIComponent(kv.slice(0, i))] = decodeURIComponent(kv.slice(i + 1));
      } catch (e) {}
    });
    return out;
  }
  /** @param {any} el @param {string} val */
  function applyInputValue(el, val) {
    if (!el) return;
    if (el.type === "checkbox") el.checked = val === "true" || val === "1" || val === "on";
    else el.value = val;
  }
  function syncInputFragment() {
    /** @type {string[]} */
    var parts = [];
    document.querySelectorAll("[data-tali-input]").forEach(function (el) {
      var n = el.getAttribute("data-tali-input");
      if (!n) return;
      parts.push(encodeURIComponent(n) + "=" + encodeURIComponent(String(readValue(el))));
    });
    var url = "#" + parts.join("&");
    // replaceState: change the URL without scrolling or spamming history on every tick.
    try {
      history.replaceState(null, "", url);
    } catch (e) {
      location.hash = url.replace(/^#/, "");
    }
  }

  /** @param {TaliJsRuntime} r @param {string} name @param {HTMLElement | null} el */
  function registerInput(r, name, el) {
    if (!el) return;
    r.inputs[name] = el;
    el.addEventListener("input", function () {
      // Re-run the transitive-downstream closure of this input, in dependency order
      // (the cells that consume `name`, then whatever consumes their derived names).
      scheduleFrom(r, name);
      // Still fire any callbacks registered manually via the public `tali.onInput` API.
      var set = r.listeners[name];
      if (set) set.forEach(function (fn) { fn(); });
    });
  }

  // Ingest `<script type="tali-define">` blobs (the Python `define` bridge): set
  // the named values, then re-run every mounted cell: a define can land after
  // the cells first ran (live preview executes Python after the page mounts). Returns
  // that pass, or null when no define landed, so `enhance` can run its own passes after it.
  /** @returns {Promise<void> | null} */
  function bindDefines() {
    var r = rt();
    var changed = false;
    document.querySelectorAll('script[type="tali-define"]:not([data-tali-bound])').forEach(function (s) {
      s.setAttribute("data-tali-bound", "1");
      try {
        var obj = JSON.parse(s.textContent || "{}");
        // The Python bridge emits Observable's `{contents:[{name,value}]}` shape;
        // also accept a flat `{name: value}` map.
        var pairs = /** @type {Array<{ name: string, value: any }>} */ (
          Array.isArray(obj.contents)
            ? obj.contents
            : Object.keys(obj).map(function (k) { return { name: k, value: obj[k] }; })
        );
        pairs.forEach(function (p) { r.defines[p.name] = p.value; });
        changed = true;
      } catch (e) {
        console.error("tali-js: malformed define blob", e);
      }
    });
    // Defines usually land once (cold load) or on kernel restart; re-run every
    // cell (sequentially, in dependency order) so inputs whose range depends on a define
    // (e.g. a slider sized by history.length) and name-helpers reading defines
    // rebuild before what reads them. It ran `r.cells` in MOUNT order, which a live edit
    // reshuffles, so a sink could run before the producer it reads and keep the old
    // product; graph order also leaves cyclic cells showing their diagnostic.
    return changed ? runSequentially((r.graph || buildGraph(r)).order) : null;
  }

  /**
   * `owned` is the calling cell's own registration list: every `onInput` callback is
   * recorded on it as well as in the shared `r.listeners` map, so `teardownIn` can take
   * the cell's callbacks back out again. Without that record the two are indistinguishable
   * — a Set of anonymous closures says nothing about which cell put them there — and a
   * torn-down cell's callback fired forever against detached DOM (one more copy per edit).
   * @param {TaliJsRuntime} r @param {HTMLElement} container
   * @param {() => (Promise<void> | null)} getInv
   * @param {{name: string, cb: () => void}[]} owned
   */
  function makeApi(r, container, getInv, owned) {
    return {
      /** @param {string} n */
      get: function (n) { return r.scope[n]; },
      /** @param {string} n @param {any} v */
      set: function (n, v) { r.scope[n] = v; },
      /** @param {string} n */
      value: function (n) {
        return r.inputs[n] ? readValue(r.inputs[n]) : r.defines[n];
      },
      defines: r.defines,
      /** @param {string | string[]} names @param {() => void} cb */
      onInput: function (names, cb) {
        (Array.isArray(names) ? names : [names]).forEach(function (n) {
          (r.listeners[n] = r.listeners[n] || new Set()).add(cb);
          owned.push({ name: n, cb: cb });
        });
      },
      container: container,
      get invalidation() { return getInv(); },
    };
  }

  // AP7-2. A `//| input:` sink is a region of the document that rewrites itself as a
  // consequence of the reader operating a control somewhere else on the page. Driving a
  // slider from the keyboard changed six output regions on `corpus/reactive/inputs.tmd`
  // with every live region on the page empty and no `.tali-js-out` carrying `aria-live`
  // (7 of 7): a screen-reader user heard the slider value and was told nothing about the
  // document that changed under it. This is the explorable-explanation feature, the most
  // web-native thing the tool does, and it was silent.
  //
  // Marked from the FIRST run's output, so the region is already live before the reader
  // can change anything, and only when that output is TEXT. A chart is the common sink and
  // it has nothing useful to speak: re-reading an SVG's tick labels on every arrow-key tick
  // is worse than silence, and a region that cries wolf gets turned off. (Measured on built
  // `corpus/descent`: one of its three sink regions carries Plot's injected stylesheet as
  // its text, so marking every sink live would announce raw CSS.) Text sinks are exactly
  // the ones whose new content IS the answer the reader is looking for, so they are
  // `atomic` — "k doubled (transitively) = 16" reads as one sentence, not as a diff.
  //
  // Idempotent, and never downgrades: a cell that painted text once keeps its live region
  // even if a later run is empty (an empty region announces nothing anyway).
  /** @param {Element | null} container */
  function markLiveIfTextual(container) {
    if (!container || container.getAttribute("aria-live")) return;
    if (container.querySelector("svg, canvas, img, video, iframe")) return;
    if (!(container.textContent || "").trim()) return;
    container.setAttribute("aria-live", "polite");
    container.setAttribute("aria-atomic", "true");
  }

  // Render a failure into the cell's output container. In the live preview (client.js
  // defines taliOpenPageSource) show the full stack so the author can debug; in
  // built/published output degrade to a terse themed message so a reader never sees a raw
  // `TypeError ... at <anonymous>` leak. The full error always reaches console.error.
  /** @param {HTMLElement} container @param {any} e */
  function showCellError(container, e) {
    var pre = document.createElement("pre");
    pre.className = "tali-js-error";
    pre.textContent = (typeof window.taliOpenPageSource === "function")
      ? String((e && e.stack) || e)
      : "This interactive element couldn't load.";
    container.replaceChildren(pre);
  }

  /** @param {HTMLElement} script */
  function setupCell(script) {
    var r = rt();
    // const so the null-guard below survives into the async run()/dispose closures.
    const container = document.getElementById(script.getAttribute("data-target") || "");
    if (!container) return;
    var setup = languages[script.getAttribute("type") || ""];
    if (!setup) return;
    var src = script.textContent || "";
    var name = script.getAttribute("data-name") || null;
    var viewof = script.getAttribute("data-viewof") || null;
    var inputs = (script.getAttribute("data-inputs") || "")
      .split(",").map(function (s) { return s.trim(); }).filter(Boolean);
    var kind = viewof ? "input" : (inputs.length ? "sink" : "once");

    // Per-run invalidation: resolve the prior run's promise before re-running, so
    // cells can tear down Three.js renderers / RAF loops / listeners on re-run.
    // The same `resolveInv` is also fired by the cell's `dispose()` (below) when its
    // block is edited away / unmounted, so DOM removal triggers author teardown too
    // — not only a re-run does. Without that, editing a `{js}`/Three.js cell (which
    // changes its content-hash block id, so the client replaces the node) would
    // detach the old renderer with its `invalidation.then(...)` cleanup never run,
    // leaking a WebGL context + RAF loop on every edit.
    var resolveInv = /** @type {((value?: unknown) => void) | null} */ (null);
    var currentInv = /** @type {Promise<any> | null} */ (null);
    function freshInv() {
      if (resolveInv) { resolveInv(); }
      currentInv = new Promise(function (res) { resolveInv = res; });
      return currentInv;
    }
    /** @type {{name: string, cb: () => void}[]} */
    var listeners = [];
    var api = makeApi(r, container, function () { return currentInv; }, listeners);
    // Hand the source to the registered language. `setup` is where a language does its
    // one-time work — compiling the author's JS into an AsyncFunction, linking a shader
    // program — so it is the first thing that can fail, and a failure here used to escape
    // `enhance`'s forEach and take the rest of the page's cells with it (a `{js}` cell with
    // a SyntaxError never reached the run-time catch below, because the throw was at
    // construction). Now a bad cell shows its own error box and its siblings still mount.
    /** @type {{run: () => any, dispose?: () => void}} */
    var impl;
    try {
      impl = setup(src, api, { name: name, viewof: viewof, inputs: inputs, kind: kind }, {
        // Publish a value that arrived AFTER this cell's `run()` resolved, and re-run the
        // cells that consume it. The shared wrapper publishes a cell's RETURN value and the
        // scheduler orders everything, which is correct for a synchronous language; a
        // language whose value is genuinely asynchronous (one that must boot a runtime
        // before it can execute) has no such moment.
        //
        // A FOURTH ARGUMENT rather than a method on `api`, and that is the whole safety
        // design: `api` is handed verbatim to author cell source as `tali` (see the
        // `application/tali-js` registration below), so anything on it — or on its
        // prototype — is author-reachable. A cell that could publish to a name it also
        // declares as an `//| input:` would create a feedback edge `buildGraph` never saw
        // and never cycle-checked, recursing without a guard: the reactive VM this project
        // has refused three times. Passing the capability to the LANGUAGE instead means
        // author source cannot reach it by any route, including a deliberate prototype
        // walk. A masking shield on `api` was tried first and leaked through
        // `Object.getPrototypeOf(tali).publish`.
        publish: function (n, v) { r.scope[n] = v; return scheduleFrom(r, n); },
      });
    } catch (e) {
      console.error("tali-js cell error:", e);
      showCellError(container, e);
      script.setAttribute("data-tali-done", "1");
      return;
    }

    // `run` is async and AWAITED by the processing loops, so a `//| name:` helper's
    // value is in the shared scope before a later cell reads it via tali.get() — the
    // cross-cell contract OJS got from its module graph, without a reactive engine.
    //
    // `disposed` is set when the cell's block is edited away. A run still awaiting then
    // must not publish: a slow first save's value used to land after the fast second
    // save's and win the shared scope for good, and an async `viewof` registered a
    // detached control, so the slider on screen drove nothing.
    var disposed = false;
    async function run() {
      if (disposed) return;
      freshInv();
      try {
        var node = await impl.run();
        if (disposed) return;
        // The returned value is arbitrary author output; `na` reads its duck-typed
        // `.value` / `.querySelector` (an input control, a wrapper, or neither).
        var na = /** @type {any} */ (node);
        if (node instanceof Node) {
          /** @type {HTMLElement} */ (container).replaceChildren(node);
          if (viewof) {
            // the cell may return the control itself or a labeled wrapper around it
            var ctrl = na.value !== undefined ? node
              : (na.querySelector ? na.querySelector("input, select, textarea") : null);
            registerInput(r, viewof, ctrl);
          }
        }
        if (name) {
          r.scope[name] = (node instanceof Node && na.value !== undefined) ? na.value : node;
        }
        if (kind === "sink") { markLiveIfTextual(container); }
      } catch (e) {
        if (disposed) return;
        console.error("tali-js cell error:", e);
        showCellError(/** @type {HTMLElement} */ (container), e);
      } finally {
        // A finished run, whether or not it painted. `data-tali-ran` is stamped at
        // registration (before the cell body runs), and a cell may legitimately emit
        // no DOM (a `//| name:` value publisher, an `//| input:` effect), so neither
        // that attribute nor "the output div has children" says the cell is done.
        // This one does, which is what a screenshot harness has to wait on.
        script.setAttribute("data-tali-done", "1");
      }
    }

    // `defines` is the name this cell publishes (a `//| name` value or a `//| viewof`
    // input); `inputs` are the names it consumes. The dependency graph (buildGraph) is
    // built from these, so a `//| input:` sink re-runs through the graph, not a per-input
    // listener — which is what makes transitive chains (n -> squared -> here) work.
    var cell = {
      kind: kind,
      run: run,
      defines: name || viewof,
      inputs: inputs,
      container: container,
      // Every `tali.onInput` callback this cell registered, so teardown can take them
      // back out of the shared `r.listeners` map (see `makeApi`).
      listeners: listeners,
      // Resolve the outstanding `invalidation` (running the author's
      // `invalidation.then(() => renderer.dispose())` teardown) so the cell can be
      // dropped, then let the LANGUAGE tear down whatever the author cannot see (a WebGL
      // context held by an `import()`ed three.js renderer). Idempotent: nulls the resolver
      // so a later dispose is a no-op.
      dispose: function () {
        disposed = true;
        if (resolveInv) { resolveInv(); resolveInv = null; }
        if (impl.dispose) impl.dispose();
      },
    };
    // In DOCUMENT order, not mount order: a block re-mounted by an edit would otherwise
    // move its cell to the end, and the graph's tie-break (authoring order wherever no
    // edge decides) would drift from the page edit by edit.
    var at = r.cells.findIndex(function (c) {
      return !!c.container &&
        !!(c.container.compareDocumentPosition(container) & Node.DOCUMENT_POSITION_PRECEDING);
    });
    if (at < 0) r.cells.push(cell);
    else r.cells.splice(at, 0, cell);
    return cell;
  }

  // Tear down + drop every cell whose container is inside (or is) `node`: resolve its
  // `invalidation` so author cleanup runs (renderer.dispose / cancelAnimationFrame /
  // removeEventListener), then splice it out of `r.cells` so the push-only list can't
  // accumulate stale cells across edits. Also unregister any input the cell published,
  // so a re-mount re-registers a live element rather than firing a detached one, and drop
  // the `tali.onInput` callbacks it registered. Called by the client BEFORE it detaches an
  // outgoing block (Update/Remove).
  //
  // The callbacks are the half that has no other owner. `r.cells` and `r.inputs` are both
  // keyed by something teardown can find again; `r.listeners` is a name -> Set-of-closures
  // map that nothing else indexes, so before the cell recorded its own registrations
  // (`makeApi`) there was no way to tell which of them belonged to the block going away.
  // Measured before this: three edits to a `{js}` cell that calls `tali.onInput` left
  // `cells.length` correctly at 2 and `listeners.k.size` at 4, so one slider event ran the
  // callback four times, three of them painting DOM that was no longer in the document.
  // The cost was permanent for the session and grew with every edit.
  /** @param {Node | null} node */
  function teardownIn(node) {
    if (!node || !window.__talijs) return;
    var r = /** @type {TaliJsRuntime} */ (window.__talijs);
    /** @type {TaliJsCell[]} */
    var kept = [];
    r.cells.forEach(function (c) {
      var inside = c.container && (c.container === node || (node.contains && node.contains(c.container)));
      if (inside) {
        try { if (c.dispose) c.dispose(); } catch (e) { console.error("tali-js: cell teardown failed", e); }
        (c.listeners || []).forEach(function (l) {
          var set = r.listeners[l.name];
          if (!set) return;
          set.delete(l.cb);
          // An emptied name would otherwise sit in the map forever, keyed by an input the
          // edit may have deleted along with the cell.
          if (!set.size) delete r.listeners[l.name];
        });
        if (c.defines && r.inputs[c.defines] && c.container.contains(r.inputs[c.defines])) {
          delete r.inputs[c.defines];
        }
        if (c.defines) r.dropped.push(c.defines);
      } else {
        kept.push(c);
      }
    });
    if (kept.length !== r.cells.length) {
      r.cells = kept;
      delete r.graph; // the dependency graph is stale once cells are removed
    }
    // A `{{< input >}}` control is not a cell, so the loop above never saw it: without this
    // a deleted control stayed registered, detached, and its consumers kept its last value.
    var el0 = /** @type {Element} */ (node);
    var controls = el0.querySelectorAll ? [...el0.querySelectorAll("[data-tali-input]")] : [];
    if (el0.matches && el0.matches("[data-tali-input]")) controls.push(el0);
    controls.forEach(function (el) {
      var n = el.getAttribute("data-tali-input");
      if (n && r.inputs[n] === el) {
        delete r.inputs[n];
        r.dropped.push(n);
      }
    });
  }

  // Resolve EVERY outstanding invalidation and drop the whole runtime, so a
  // `full_render` (which blows away `#tali-root` wholesale) doesn't leak the prior
  // page's WebGL contexts / RAF loops and doesn't re-push duplicate cells onto a
  // never-reset `r.cells`. The next `enhance()` lazily rebuilds a fresh `window.__talijs`.
  function resetRuntime() {
    var r = /** @type {TaliJsRuntime | null} */ (window.__talijs);
    if (!r) return;
    (r.cells || []).forEach(function (c) {
      try { if (c.dispose) c.dispose(); } catch (e) { console.error("tali-js: cell teardown failed", e); }
    });
    window.__talijs = null;
  }

  // `{js}` itself: the author's source becomes an async function over the drawing globals.
  //
  // Author source receives `api` verbatim as `tali`. That is safe because the one
  // capability author source must not have — `publish`, which SCHEDULES a downstream pass —
  // is not on `api` at all; it is a language-only hook passed as `setup`'s fourth argument.
  languages["application/tali-js"] = function (src, api) {
    var fn = new AsyncFunction("tali", "Plot", "d3", "container", "invalidation", src);
    return {
      run: function () {
        return fn(api, window.Plot, window.d3, api.container, api.invalidation);
      },
    };
  };

  // Public API for the live-preview client (web-client/client.js): two teardown hooks, one
  // for a block about to be replaced/removed and one before a full re-mount.
  window.taliJs = window.taliJs || {};
  window.taliJs.teardown = teardownIn;
  window.taliJs.reset = resetRuntime;

  // Run a list of cells in document order, awaiting each — so `//| name:` outputs
  // are stored before dependent cells run.
  /** @param {TaliJsCell[]} cells */
  async function runSequentially(cells) {
    for (var i = 0; i < cells.length; i++) await cells[i].run();
  }

  // Build (and cache on `r`) the cell dependency graph: a name -> consumers map plus a
  // global topological order via Kahn's algorithm over `producer.defines -> consumer`
  // edges. Cells left over after Kahn's are in a dependency cycle -> diagnosed (and then
  // excluded from scheduling). Rebuilt whenever fresh cells mount.
  /** @param {TaliJsRuntime} r @returns {TaliJsGraph} */
  function buildGraph(r) {
    var cells = r.cells;
    /** @type {Record<string, TaliJsCell[]>} */
    var consumers = {}; // define-name -> [cells listing it in `inputs`]
    cells.forEach(function (c) {
      c.inputs.forEach(function (n) { (consumers[n] = consumers[n] || []).push(c); });
    });
    /** @type {Map<TaliJsCell, number>} */
    var indeg = new Map();
    cells.forEach(function (c) { indeg.set(c, 0); });
    cells.forEach(function (c) {
      if (c.defines) (consumers[c.defines] || []).forEach(function (cc) {
        indeg.set(cc, (indeg.get(cc) || 0) + 1);
      });
    });
    // Kahn's algorithm taking the EARLIEST ready cell each step (`r.cells` is in document
    // order), so authoring order holds wherever no edge decides.
    var queue = cells.filter(function (c) { return indeg.get(c) === 0; });
    /** @type {TaliJsCell[]} */
    var order = [];
    while (queue.length) {
      var c = /** @type {TaliJsCell} */ (queue.shift());
      order.push(c);
      if (c.defines) (consumers[c.defines] || []).forEach(function (cc) {
        indeg.set(cc, (indeg.get(cc) || 0) - 1);
        if (indeg.get(cc) === 0) {
          queue.push(cc);
          queue.sort(function (a, b) { return cells.indexOf(a) - cells.indexOf(b); });
        }
      });
    }
    var cyclic = cells.filter(function (c) { return order.indexOf(c) < 0; });
    cyclic.forEach(function (c) {
      console.error("tali-js: dependency cycle involving", c.defines || "(unnamed cell)");
      if (c.container) {
        var pre = document.createElement("pre");
        pre.className = "tali-js-error";
        pre.textContent = "tali-js: dependency cycle involving `" + (c.defines || "this cell") + "`";
        c.container.replaceChildren(pre);
      }
    });
    r.graph = { consumers: consumers, order: order, cyclic: cyclic };
    return r.graph;
  }

  // The cells transitively downstream of one or more changed names, in topological order.
  // BFS over the consumers map, following each hit cell's own `defines` (so n -> squared ->
  // ... chains are followed). Cyclic cells are excluded (they never enter `order`, and show
  // their diagnostic instead). Takes a LIST of seeds so a mount that republishes several
  // names is one merged pass: a consumer fed by two of them must still run exactly once.
  /** @param {TaliJsRuntime} r @param {string[]} seeds @returns {TaliJsCell[]} */
  function downstreamInOrder(r, seeds) {
    var g = r.graph || buildGraph(r);
    /** @type {Set<TaliJsCell>} */
    var hit = new Set();
    var q = seeds.slice();
    while (q.length) {
      var n = /** @type {string} */ (q.shift());
      (g.consumers[n] || []).forEach(function (c) {
        if (!hit.has(c)) { hit.add(c); if (c.defines) q.push(c.defines); }
      });
    }
    return g.order.filter(function (c) { return hit.has(c); });
  }

  // The cells a mount leaves STALE: everything downstream of a name the freshly-mounted
  // cells publish, minus those cells themselves.
  //
  // A re-mount makes only the EDITED block fresh. So changing a `//| name:` producer's body
  // (`** 2` -> `** 3`) re-ran that one cell and nothing else: it republished `squared` into
  // the shared scope and its consumers went on painting the value the OLD code produced,
  // until the reader happened to move a slider and `scheduleFrom` swept them up. A preview
  // displaying a page that contradicts its own source.
  //
  // Excluding `mounted` is what keeps this from being a re-run of the whole graph on every
  // mount: on a COLD load every cell is fresh, so the seeds' entire closure is the fresh set
  // itself and this correctly returns nothing. (For the same reason it is one merged pass
  // rather than a `scheduleFrom` per seed, which would re-run a shared consumer once per
  // producer feeding it, repainting charts and rebuilding `import()`ed renderers for no
  // change in what they display.)
  //
  // `names` are the other ways a mount changes what a name means without re-mounting its
  // consumers: an `{{< input >}}` control bound fresh (its default or name was edited), and
  // a name a teardown unpublished (a renamed `viewof`, a deleted control). Seeding only
  // from re-mounted producers left `k = 3` under a slider now reading 8.
  /**
   * @param {TaliJsRuntime} r @param {TaliJsCell[]} mounted @param {string[]} [names]
   * @returns {TaliJsCell[]}
   */
  function staleAfterMount(r, mounted, names) {
    /** @type {string[]} */
    var seeds = (names || []).slice();
    mounted.forEach(function (c) { if (c.defines) seeds.push(c.defines); });
    if (!seeds.length) return [];
    /** @type {Set<TaliJsCell>} */
    var already = new Set(mounted);
    return downstreamInOrder(r, seeds).filter(function (c) { return !already.has(c); });
  }

  // What a mount runs, in order: the freshly mounted cells in DEPENDENCY order, then the
  // cells the mount left stale. The fresh cells used to run in document order, so a
  // consumer written above its producer read `undefined` on every load and in the built
  // page, while the live preview (which re-runs consumers after a producer re-mounts)
  // showed the right value. Cyclic cells are in no `order`, so they keep their diagnostic.
  /**
   * @param {TaliJsRuntime} r @param {TaliJsCell[]} fresh @param {string[]} names
   * @returns {{fresh: TaliJsCell[], stale: TaliJsCell[]}}
   */
  function mountPlan(r, fresh, names) {
    var g = r.graph || buildGraph(r);
    var first = g.order.filter(function (c) { return fresh.indexOf(c) >= 0; });
    return { fresh: first, stale: staleAfterMount(r, first, names) };
  }

  // Re-run exactly the closure downstream of `name`, once each, in dependency order — a
  // single controlled pass (NOT cascading listener fires, which would be a reactive VM).
  //
  // Returns the pass's promise. Every caller ignores it, so an input change is
  // fire-and-forget; it was awaited by the `animate` tick's frame pump, which was retired
  // on 2026-08-03 along with the `pending` map that parked it.
  /** @param {TaliJsRuntime} r @param {string} name @returns {Promise<void>} */
  function scheduleFrom(r, name) {
    var cells = downstreamInOrder(r, [name]);
    return cells.length ? runSequentially(cells) : Promise.resolve();
  }

  /** @param {ParentNode | null} [root] */
  function enhance(root) {
    var defined = bindDefines(); // ingest any define blobs already present before running cells
    var r = rt();
    /** @type {string[]} */
    var bound = [];
    // Register declarative `{{< input >}}` controls (static HTML tagged data-tali-input) as
    // named reactive inputs, BEFORE cells run so their value is available on first run.
    // Reuses the same registerInput path as `//| viewof` cells; the change event fires the
    // existing scheduleFrom (transitive-downstream re-run). Live-swap re-registers via the
    // :not(...) guard. A sibling [data-tali-out] (the slider readout) tracks the value.
    var frag = parseInputFragment();
    /** @type {NodeListOf<HTMLElement>} */ (
      (root || document).querySelectorAll("[data-tali-input]:not([data-tali-input-bound])")
    ).forEach(function (el) {
        el.setAttribute("data-tali-input-bound", "1");
        var name = el.getAttribute("data-tali-input");
        if (!name) return;
        bound.push(name);
        // Hydrate from the URL fragment BEFORE cells run, so a shared link restores the
        // control (and its downstream cells) on first paint.
        if (Object.prototype.hasOwnProperty.call(frag, name)) applyInputValue(el, frag[name]);
        registerInput(r, name, el);
        // Persist to the fragment on every change (shareable/deep-linkable state).
        el.addEventListener("input", syncInputFragment);
        // const so the null-guard survives into the `upd` input closure.
        const out = el.parentNode && el.parentNode.querySelector("[data-tali-out]");
        if (out) {
          var upd = function () { out.textContent = String(readValue(el)); };
          el.addEventListener("input", upd);
          upd();
        }
      });
    /** @type {TaliJsCell[]} */
    var fresh = [];
    // Every registered client-side language in ONE document-order pass, so a page mixing
    // two languages still mounts its cells in the order they were authored (which is the
    // producer-before-consumer convention the initial run relies on). Selecting per
    // language would group by language instead, and a cell reading a `//| name:` published
    // by a later-selected cell of another language would read undefined on first paint.
    var selector = Object.keys(languages)
      .map(function (m) { return 'script[type="' + m + '"]:not([data-tali-ran])'; })
      .join(",");
    /** @type {NodeListOf<HTMLElement>} */ (
      (root || document).querySelectorAll(selector)
    ).forEach(function (s) {
      s.setAttribute("data-tali-ran", "1");
      var c = setupCell(s);
      if (c) fresh.push(c);
    });
    if (fresh.length) buildGraph(r); // (re)derive the graph + diagnose cycles
    // Read off the graph we just built, BEFORE anything runs, so the closure is decided
    // against one consistent snapshot rather than against whatever a mid-pass teardown
    // leaves behind. Then the passes are chained: a stale consumer reads its producer's
    // value out of the shared scope, so it must not start until that producer has resolved,
    // and neither pass may interleave with a define's pass over the cells already mounted.
    var plan = mountPlan(r, fresh, bound.concat(r.dropped.splice(0)));
    Promise.resolve(defined)
      .then(function () { return runSequentially(plan.fresh); })
      .then(function () { return runSequentially(plan.stale); });
  }

  // A page the browser prerenders loads and parses like any other, but nobody is looking
  // at it yet, and its cells must not run (they fetch, draw and may take seconds). The
  // start waits for `prerenderingchange`, which fires when the reader opens the page, and
  // runs once. A page that is not prerendering, or a browser without
  // `document.prerendering`, starts on every call as before. This runs at DOMContentLoaded
  // or later, so activation before DOMContentLoaded finds `prerendering` already false.
  /** @param {(root?: ParentNode | null) => void} fn */
  function whenActive(fn) {
    var waiting = false;
    /** @param {ParentNode | null} [root] */
    return function (root) {
      // `prerendering` is not in the DOM typings yet
      if (!(/** @type {any} */ (document)).prerendering) return fn(root);
      if (waiting) return;
      waiting = true;
      document.addEventListener("prerenderingchange", function () { fn(document); }, { once: true });
    };
  }

  var start = whenActive(enhance);
  if (window.taliEnhancers && window.taliEnhancers.register) {
    window.taliEnhancers.register(start);
  } else {
    document.addEventListener("DOMContentLoaded", function () { start(document); });
  }
})();
