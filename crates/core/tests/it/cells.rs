//! Code cells: the `{js}` runtime and its reactive graph, and the cells a container hands
//! to the executor.

use crate::support::{corpus_dir, has_tag};
use std::process::Command;
use taliesin_core::OutputMode;
use taliesin_core::render::{
    Block, CELL_OUT_SLOT_ATTR, JS_CELL_MIME, JS_CELL_PARAMS, code_scripts_for, executes_to_kernel,
    has_js_cells, is_client_lang,
};

// The `{js}` cell, the one language whose kernel is the reader's browser (backlog item
// 153), pinned at the seams it crosses.
//
// | seam                          | what it pins                                         |
// |-------------------------------|------------------------------------------------------|
// | the mime handshake            | Rust's `<script type>` is what `tali-js.js` looks up  |
// | the disjointness rule         | a `{js}` cell never reaches `exec.rs`                 |
// | the `{js}` asset gate         | a prose page ships neither runtime nor libraries      |
// | inline vs External globals    | a global present in preview and absent in the build   |
// | `reactive.rs::runtime_defines`| the dangling-input warning is not suppressed wholesale |

fn render(src: &str) -> taliesin_core::RenderedDoc {
    taliesin_core::render_document_scoped_with_site(src, std::path::Path::new("."), None)
}

const CHART: &str = "```{js}\nreturn document.createElement(\"p\");\n```\n";

// ---------------------------------------------------------------------------
// the language itself
// ---------------------------------------------------------------------------

/// The render and the client runtime must agree on the MIME, because it is the only thing
/// they share: Rust writes `<script type=…>` and `tali-js.js` looks the cell up by exactly
/// that string. A typo on either side is a cell that silently never mounts.
#[test]
fn the_cell_mime_is_looked_up_by_the_client_runtime() {
    let runtime = include_str!("../../assets/js/tali-js.js");
    assert!(
        runtime.contains(JS_CELL_MIME),
        "`{{js}}` cells are written as `{JS_CELL_MIME}` but the client runtime never looks \
         that mime up"
    );
}

/// The editor wraps each `{js}` cell in a function over these names (`lsp_cells.rs`), so a
/// renamed or added parameter in the runtime has to change the const too, or the editor
/// types a name the cell never receives.
#[test]
fn the_cell_parameters_are_the_ones_the_runtime_passes() {
    let runtime = include_str!("../../assets/js/tali-js.js");
    let calls: Vec<&str> = runtime.split("new AsyncFunction(").skip(1).collect();
    assert_eq!(calls.len(), 1, "expected one AsyncFunction constructor");
    let args: Vec<&str> = calls[0][..calls[0].find(')').expect("a closing paren")]
        .split(',')
        .map(str::trim)
        .collect();
    let mut want: Vec<String> = JS_CELL_PARAMS.iter().map(|p| format!("\"{p}\"")).collect();
    want.push("src".into());
    assert_eq!(args, want);
}

/// A client-side language's kernel is the browser, so it must never be in the set the
/// executor will try to run. The two sets being disjoint is what keeps `{js}` out of
/// `exec.rs` without `exec.rs` having to know it exists.
#[test]
fn client_langs_never_reach_a_kernel() {
    assert!(is_client_lang("js"), "`js` runs in the browser");
    assert!(
        !executes_to_kernel("js"),
        "`js` is a client-side language and must not be in the executable set"
    );
    assert!(
        !is_client_lang("python"),
        "`python` runs against a kernel, not in the browser"
    );
}

// The `--no-exec` half lives in `crates/server/tests/it/cells.rs`,
// beside the `{js}` case it generalizes. `no_exec_in_force` reads a process-wide env var,
// so it has to be driven through a subprocess: setting it in-process would leak into every
// other test sharing this binary and make their results depend on scheduling order.

// ---------------------------------------------------------------------------
// asset gates
// ---------------------------------------------------------------------------

/// The one gate for the cell runtime and the ~490 KB of d3 + Plot: open on a `{js}` page,
/// shut on a prose page.
#[test]
fn the_runtime_and_the_drawing_libraries_are_gated_on_a_js_cell() {
    assert!(has_js_cells(&render(CHART).body_html()));
    assert!(!has_js_cells(&render("Just prose.\n").body_html()));
}

/// A `{js}` page in a static Build ships the shared runtime; a prose page ships none of it.
/// `code_scripts_for` opens every gate in Preview, so only the Build arm can catch a gate
/// that has stopped closing.
#[test]
fn a_build_of_a_cell_page_ships_the_runtime_and_a_prose_page_does_not() {
    let scripts = code_scripts_for(&render(CHART).body_html(), OutputMode::Build);
    assert!(
        scripts.contains("tali-js cell error:"),
        "the shared runtime must ship for a page with client cells"
    );

    let prose = code_scripts_for(&render("Just prose.\n").body_html(), OutputMode::Build);
    assert!(!prose.contains("tali-js cell error:"));
}

/// `js_cell_head` (inline) and `js_cell_libs_js` (External/site) are the same set of
/// drawing globals reached two ways. A global added to one and not the other is a cell
/// that works in preview and is `undefined` in the built site — which nothing else here
/// would notice, since both paths render identical BODY html.
#[test]
fn the_inline_and_external_js_globals_agree() {
    let external = taliesin_core::js_cell_libs_js();
    // One marker per global the cell scope hands a `{js}` cell, each a literal that exists
    // only in that library's own source (never in a comment about it).
    for (global, marker) in [("d3", "d3.min.js"), ("Plot", "@observablehq/plot")] {
        assert!(
            external.contains(marker),
            "`{global}` is a `{{js}}` drawing global on the inline path but is missing from \
             the External jslibs bundle — cells would work in preview and be undefined in \
             the built site"
        );
    }
}

// ---------------------------------------------------------------------------
// the diagnostic
// ---------------------------------------------------------------------------

/// The reactive graph check is a `check`-time diagnostic over the block model, not a
/// render warning, so it is driven directly here.
fn dangling(src: &str) -> Vec<String> {
    let doc = render(src);
    taliesin_core::diagnostics::validate_js_reactive_graph(&doc.blocks)
        .into_iter()
        .map(|w| w.message)
        .filter(|m| m.contains("unknown reactive input"))
        .collect()
}

/// The baseline row, without which every assertion below could pass on a diagnostic that
/// had simply stopped working. A table-shaped probe whose every cell is negative is a
/// broken probe until a known-positive row proves otherwise.
#[test]
fn a_js_only_page_still_reports_its_dangling_input() {
    assert_eq!(
        dangling("```{js}\n//| input: nope\nreturn 1;\n```\n").len(),
        1,
        "the known-positive row: the check itself must work"
    );
}

/// A kernel cell suppresses the check only when it calls `define(` with names a static read
/// cannot know. Spelled `lang != "js"` the check went silent on any page carrying a second
/// client language, spelled "any kernel cell" on every real blog post in the corpus, and
/// spelled "any cell that calls `define(`" on every post that uses the bridge, which is
/// precisely where a typo'd input hides best. `define` is `def define(**kwargs)`, so a
/// keyword call names exactly what it publishes.
#[test]
fn only_a_define_with_unknowable_names_suppresses_the_dangling_input_check() {
    let keyword =
        dangling("```{python}\ndefine(x=1)\n```\n\n```{js}\n//| input: x, nope\nreturn 1;\n```\n");
    assert!(
        keyword.len() == 1 && keyword[0].contains("`nope`"),
        "a keyword define resolves `x` and leaves `nope` reported: {keyword:?}"
    );

    let suppressed =
        dangling("```{python}\ndefine(**d)\n```\n\n```{js}\n//| input: nope\nreturn 1;\n```\n");
    assert!(
        suppressed.is_empty(),
        "a splat's names are unknowable, so it keeps the check suppressed: {suppressed:?}"
    );

    let reported =
        dangling("```{python}\nx = 1\n```\n\n```{js}\n//| input: nope\nreturn 1;\n```\n");
    assert!(
        reported.iter().any(|m| m.contains("`nope`")),
        "a cell that defines nothing must not suppress it: {reported:?}"
    );
}

// Editing a `//| name:` producer used to leave its consumers painting the OLD code's value.
//
// A save re-mounts only the BLOCK that changed, so `enhance` saw exactly one fresh cell and
// ran exactly that cell. Changing `corpus/reactive/graph.tmd`'s `squared` producer from
// `** 2` to `** 3` therefore republished `squared` into the shared scope while the sink
// paragraph below it went on displaying the square, until the reader happened to move the
// slider and `scheduleFrom` swept the sink up as a side effect. The live preview, whose
// whole promise is a correct block-level incremental update, was displaying a page that
// contradicted its own source.
//
// `staleAfterMount` is the decision that closes that hole, and it is a decision the fix can
// get wrong in BOTH directions: too little and the consumer stays stale, too much and every
// cold page load re-runs its whole graph on top of the initial pass. So this pins the rule
// by running the shipped function itself in node against stand-in cells (the
// `only_a_textual_sink_becomes_a_live_region` pattern), never a copy that can drift from
// what ships.

/// A named function, sliced out of the shipped bundle at its closing two-space-indent brace.
fn extract(name: &str) -> String {
    let src = include_str!("../../assets/js/tali-js.js");
    let head = format!("function {name}(");
    let mut start = src
        .find(&head)
        .unwrap_or_else(|| panic!("tali-js.js defines {name}"));
    if src[..start].ends_with("async ") {
        start -= "async ".len();
    }
    let end = src[start..]
        .find("\n  }\n")
        .unwrap_or_else(|| panic!("{name} closes at two-space indent"))
        + start
        + "\n  }\n".len();
    src[start..end].to_string()
}

/// Run `script` in node and return its stdout, or `None` when node is absent (which
/// `TALIESIN_REQUIRE_NODE` turns into a failure).
fn node(script: &str) -> Option<String> {
    let require = std::env::var_os("TALIESIN_REQUIRE_NODE").is_some();
    let have_node =
        matches!(Command::new("node").arg("--version").output(), Ok(o) if o.status.success());
    if !have_node {
        assert!(
            !require,
            "TALIESIN_REQUIRE_NODE=1 but `node` is unavailable: the reactive runtime rules \
             cannot run, and skipping them is how this coverage silently dies"
        );
        eprintln!("skipping reactive_downstream: node unavailable");
        return None;
    }
    let out = Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .expect("launch node");
    assert!(
        out.status.success(),
        "node failed running the extracted rule:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(
        String::from_utf8(out.stdout)
            .expect("utf-8")
            .trim()
            .to_string(),
    )
}

#[test]
fn a_remounted_producer_re_runs_its_consumers_and_only_them() {
    // Stand-in cells: `buildGraph` reads `inputs`, `defines` and `container` (null, so the
    // cycle diagnostic never reaches `document`), and the two downstream passes only ever
    // compare cells by identity.
    let script = format!(
        "{}{}{}\n\
         function cell(id, defines, inputs) {{\n\
           return {{ id: id, defines: defines, inputs: inputs, container: null }};\n\
         }}\n\
         function ids(list) {{ return list.map(function (c) {{ return c.id; }}); }}\n\
         // corpus/reactive/graph.tmd, in document order: a slider, a derived value that\n\
         // consumes it, a sink that consumes the derived value, and an independent pair.\n\
         var n = cell('n', 'n', []);\n\
         var sq = cell('squared', 'squared', ['n']);\n\
         var sink = cell('sink', null, ['squared']);\n\
         var m = cell('m', 'm', []);\n\
         var mSink = cell('m-sink', null, ['m']);\n\
         var r = {{ cells: [n, sq, sink, m, mSink] }};\n\
         buildGraph(r);\n\
         var out = {{\n\
           cold: ids(staleAfterMount(r, r.cells)),\n\
           producerEdited: ids(staleAfterMount(r, [sq])),\n\
           inputEdited: ids(staleAfterMount(r, [n])),\n\
           consumerEdited: ids(staleAfterMount(r, [sink])),\n\
           bothEdited: ids(staleAfterMount(r, [sq, sink])),\n\
         }};\n\
         var a = cell('a', 'a', []);\n\
         var b = cell('b', 'b', []);\n\
         var both = cell('both', null, ['a', 'b']);\n\
         var r2 = {{ cells: [a, b, both] }};\n\
         buildGraph(r2);\n\
         out.diamond = ids(staleAfterMount(r2, [a, b]));\n\
         var x = cell('x', 'x', ['y']);\n\
         var y = cell('y', 'y', ['x']);\n\
         var r3 = {{ cells: [x, y] }};\n\
         buildGraph(r3);\n\
         out.cycleDetected = ids(r3.graph.cyclic);\n\
         out.cycleScheduled = ids(staleAfterMount(r3, [x]));\n\
         console.log(JSON.stringify(out));",
        extract("buildGraph"),
        extract("downstreamInOrder"),
        extract("staleAfterMount"),
    );

    let Some(got) = node(&script) else {
        return;
    };

    // THE BUG. Editing the `//| name: squared` producer's body re-mounts that block alone;
    // the sink consuming `squared` is not fresh, so nothing else re-ran it.
    assert!(
        got.contains(r#""producerEdited":["sink"]"#),
        "a re-mounted producer must re-run its consumers: {got}"
    );
    // Transitively, and in DEPENDENCY order: re-mounting the `//| viewof: n` slider must
    // re-run `squared` before the sink that reads it out of the shared scope, or the sink
    // paints against the value the previous slider published.
    assert!(
        got.contains(r#""inputEdited":["squared","sink"]"#),
        "the closure must be transitive and topologically ordered: {got}"
    );
    // The other direction, which is the half a naive fix gets wrong. On a cold load EVERY
    // cell is fresh, so the seeds' whole closure IS the fresh set: re-running it would
    // repaint every chart and rebuild every `import()`ed renderer on first paint.
    assert!(
        got.contains(r#""cold":[]"#),
        "a cold mount must schedule nothing on top of its own initial pass: {got}"
    );
    // A cell that publishes no name cannot have left anything stale, so editing a sink is
    // one run, not two.
    assert!(
        got.contains(r#""consumerEdited":[]"#),
        "a cell with no `defines` seeds nothing: {got}"
    );
    assert!(
        got.contains(r#""bothEdited":[]"#),
        "a consumer that was itself re-mounted has already run: {got}"
    );
    // Once, not once per producer feeding it: this is why it is one merged pass over all the
    // seeds rather than a `scheduleFrom` call each.
    assert!(
        got.contains(r#""diamond":["both"]"#),
        "a consumer fed by two edited producers runs exactly once: {got}"
    );
    // A cycle is diagnosed and then excluded from scheduling; scheduling it would be the
    // unguarded recursion the cycle check exists to prevent.
    assert!(
        got.contains(r#""cycleDetected":["x","y"]"#) && got.contains(r#""cycleScheduled":[]"#),
        "cyclic cells stay diagnosed and unscheduled: {got}"
    );
}

#[test]
fn the_mount_actually_runs_the_stale_pass_after_the_fresh_one() {
    // `mountPlan` being right is worth nothing if `enhance` does not call it, and no
    // node harness can reach `enhance` (it is DOM-wide). Pin the lines that wire it: the
    // plan is read off the graph BEFORE anything runs, it is seeded with the controls this
    // mount bound and the names a teardown dropped, and the passes are CHAINED (after a
    // define's pass over the cells already mounted), because a stale consumer reads its
    // producer's value out of the shared scope and must not start before that producer's
    // `run()` has resolved.
    let js = include_str!("../../assets/js/tali-js.js");
    for (needle, why) in [
        (
            "var plan = mountPlan(r, fresh, bound.concat(r.dropped.splice(0)));",
            "enhance no longer plans its passes from the graph and the changed names",
        ),
        (
            "Promise.resolve(defined)\n      .then(function () { return runSequentially(plan.fresh); })\n      .then(function () { return runSequentially(plan.stale); });",
            "the fresh and stale passes must be chained after the define pass, not raced",
        ),
        (
            "return changed ? runSequentially((r.graph || buildGraph(r)).order) : null;",
            "a define's re-run must go in dependency order and be handed to enhance",
        ),
    ] {
        assert!(js.contains(needle), "{why}: `{needle}` is gone");
    }
}

/// Audit 2026-09-24 D4 and liveops #6. What a mount runs, decided on stand-in cells.
#[test]
fn a_mount_runs_fresh_cells_in_dependency_order_and_seeds_changed_names() {
    let script = format!(
        "{}{}{}{}\n\
         function cell(id, defines, inputs) {{\n\
           return {{ id: id, defines: defines, inputs: inputs, container: null }};\n\
         }}\n\
         function ids(list) {{ return list.map(function (c) {{ return c.id; }}); }}\n\
         // corpus order a reader can write: the sink ABOVE the producer it reads.\n\
         var n = cell('n', 'n', []);\n\
         var sink = cell('sink', null, ['squared']);\n\
         var sq = cell('squared', 'squared', ['n']);\n\
         var r = {{ cells: [n, sink, sq] }};\n\
         var cold = mountPlan(r, r.cells, []);\n\
         var out = {{ coldFresh: ids(cold.fresh), coldStale: ids(cold.stale) }};\n\
         // An {{{{< input >}}}} control re-bound by an edit, and one a teardown dropped:\n\
         // their consumers were not re-mounted, so they are stale.\n\
         var kSink = cell('k-sink', null, ['k']);\n\
         var r2 = {{ cells: [kSink] }};\n\
         out.rebound = ids(mountPlan(r2, [], ['k']).stale);\n\
         out.coldBound = ids(mountPlan(r2, [kSink], ['k']).stale);\n\
         // No edge between them: authoring order, the earliest ready cell first.\n\
         var p1 = cell('p1', 'x', []), s1 = cell('s1', null, ['x']), p2 = cell('p2', 'y', []);\n\
         var r3 = {{ cells: [p1, s1, p2] }};\n\
         out.tieBreak = ids(buildGraph(r3).order);\n\
         console.log(JSON.stringify(out));",
        extract("buildGraph"),
        extract("downstreamInOrder"),
        extract("staleAfterMount"),
        extract("mountPlan"),
    );
    let Some(got) = node(&script) else {
        return;
    };
    assert!(
        got.contains(r#""coldFresh":["n","squared","sink"]"#),
        "a consumer above its producer must run after it on a cold load: {got}"
    );
    assert!(
        got.contains(r#""coldStale":[]"#) && got.contains(r#""coldBound":[]"#),
        "a cold mount schedules nothing on top of its own pass: {got}"
    );
    assert!(
        got.contains(r#""rebound":["k-sink"]"#),
        "a re-bound control's consumers re-run: {got}"
    );
    assert!(
        got.contains(r#""tieBreak":["p1","s1","p2"]"#),
        "authoring order holds where no edge decides: {got}"
    );
}

/// liveops #7. A define landing after a live edit re-ran `r.cells` in MOUNT order, which
/// an edit reshuffles (the re-mounted producer moves to the end), so the sink ran before
/// the producer it reads and kept the old product; the cyclic cells re-ran too.
#[test]
fn a_define_re_runs_the_mounted_cells_in_dependency_order() {
    let script = format!(
        "{}{}{}\n\
         var ran = [];\n\
         function cell(id, defines, inputs) {{\n\
           return {{ id: id, defines: defines, inputs: inputs, container: null,\n\
             run: function () {{ ran.push(id); return Promise.resolve(); }} }};\n\
         }}\n\
         var blob = {{ textContent: '{{\"z\": 7}}', setAttribute: function () {{}} }};\n\
         globalThis.document = {{ querySelectorAll: function () {{ return [blob]; }} }};\n\
         globalThis.window = globalThis;\n\
         // Mount order after the producer `prod` was edited: it re-registered last.\n\
         window.__talijs = {{ scope: {{}}, inputs: {{}}, defines: {{}}, listeners: {{}}, dropped: [],\n\
           cells: [cell('n', 'n', []), cell('sink', null, ['prod']), cell('a', 'a', ['b']),\n\
                   cell('b', 'b', ['a']), cell('prod', 'prod', ['n'])] }};\n\
         function rt() {{ return window.__talijs; }}\n\
         bindDefines().then(function () {{ console.log(JSON.stringify(ran)); }});",
        extract("bindDefines"),
        extract("buildGraph"),
        extract("runSequentially"),
    );
    let Some(got) = node(&script) else {
        return;
    };
    assert_eq!(
        got, r#"["n","prod","sink"]"#,
        "producer before sink, and the cyclic pair left to its diagnostic"
    );
}

/// liveops #6. A `{{< input >}}` control is not a cell, so teardown never unregistered
/// one: a deleted control stayed in `r.inputs`, detached, and its consumers kept reading
/// its last value.
#[test]
fn tearing_down_a_block_unregisters_the_controls_inside_it() {
    let script = format!(
        "{}\n\
         var ctl = {{ getAttribute: function () {{ return 'k'; }} }};\n\
         var other = {{ getAttribute: function () {{ return 'm'; }} }};\n\
         var block = {{ querySelectorAll: function () {{ return [ctl]; }}, contains: function () {{ return false; }} }};\n\
         globalThis.window = globalThis;\n\
         window.__talijs = {{ scope: {{}}, inputs: {{ k: ctl, m: other }}, defines: {{}}, listeners: {{}},\n\
           cells: [], dropped: [] }};\n\
         teardownIn(block);\n\
         console.log(JSON.stringify({{ inputs: Object.keys(window.__talijs.inputs), dropped: window.__talijs.dropped }}));",
        extract("teardownIn"),
    );
    let Some(got) = node(&script) else {
        return;
    };
    assert_eq!(got, r#"{"inputs":["m"],"dropped":["k"]}"#);
}

/// The runtime a real cell mounts into, reduced to what `setupCell` touches: one output
/// container that records what was painted into it, and a `{js}`-shaped language whose run
/// resolves after `ms` with the cell's source as its value.
fn cell_harness() -> String {
    let fns: String = [
        "rt",
        "readValue",
        "registerInput",
        "makeApi",
        "markLiveIfTextual",
        "showCellError",
        "setupCell",
        "runSequentially",
        "buildGraph",
        "downstreamInOrder",
        "scheduleFrom",
    ]
    .iter()
    .map(|f| extract(f))
    .collect();
    format!(
        "{fns}\n\
         globalThis.window = globalThis;\n\
         globalThis.Node = function () {{}};\n\
         var painted = [];\n\
         var box = {{ replaceChildren: function (n) {{ painted.push(n); }},\n\
           getAttribute: function () {{ return null; }}, querySelector: function () {{ return null; }},\n\
           compareDocumentPosition: function () {{ return 0; }} }};\n\
         globalThis.document = {{ getElementById: function () {{ return box; }},\n\
           createElement: function () {{ return {{}}; }} }};\n\
         var languages = {{ slow: function (src) {{ return {{ run: function () {{\n\
           var v = src === 'NODE' ? Object.assign(new Node(), {{ value: 7 }}) : src;\n\
           return new Promise(function (r) {{ setTimeout(function () {{ r(v); }}, 30); }}); }} }}; }} }};\n\
         function script(name, src) {{\n\
           var a = {{ type: 'slow', 'data-target': 't', 'data-name': name }};\n\
           return {{ textContent: src, getAttribute: function (k) {{ return a[k] || null; }},\n\
             setAttribute: function (k, v) {{ a[k] = v; }} }};\n\
         }}\n"
    )
}

/// Audit 2026-09-24 D3. A cell whose block is replaced while its async run is still
/// awaiting must not publish when that run resolves: a slow first save's value landed
/// after the fast second save's, won the shared scope for good (a producer with no inputs
/// never re-runs), and an async `viewof` registered a detached control so the visible
/// slider drove nothing.
#[test]
fn a_disposed_cell_publishes_nothing_when_its_run_resolves() {
    let script = format!(
        "{}\n\
         var cells = [setupCell(script('data', 'V1')), setupCell(script('el', 'NODE'))];\n\
         var pending = cells.map(function (c) {{ return c.run(); }});\n\
         cells.forEach(function (c) {{ c.dispose(); }});\n\
         Promise.all(pending).then(function () {{\n\
           var s = window.__talijs.scope;\n\
           console.log(JSON.stringify({{ scope: Object.keys(s).filter(function (k) {{ return s[k] !== undefined; }}), painted: painted.length }}));\n\
         }});",
        cell_harness()
    );
    let Some(got) = node(&script) else {
        return;
    };
    assert_eq!(
        got, r#"{"scope":[],"painted":0}"#,
        "a disposed cell's late value must reach neither the scope nor the page"
    );
}

// AP7-2: a `//| input:` sink is a region of the document that rewrites itself when the
// reader operates a control somewhere else on the page, and it used to do so silently.
//
// Driving `corpus/reactive/inputs.tmd`'s slider from the keyboard changed six output
// regions with every live region on the page empty, and no `.tali-js-out` carried
// `aria-live` or `role` (7 of 7). This pins the rule that decides which sinks announce,
// by running the shipped function itself in node against stand-in containers — the whole
// point being that the rule is *selective*, and a version that marks everything is as
// wrong as the version that marked nothing.

/// The `markLiveIfTextual` function, sliced out of the shipped bundle so this test can
/// never drift from what ships (the `deck_qr_golden` pattern).
fn extract_rule() -> String {
    let src = include_str!("../../assets/js/tali-js.js");
    let start = src
        .find("function markLiveIfTextual(")
        .expect("tali-js.js defines markLiveIfTextual");
    let end = src[start..]
        .find("\n  }\n")
        .expect("markLiveIfTextual closes at two-space indent")
        + start
        + "\n  }\n".len();
    src[start..end].to_string()
}

#[test]
fn only_a_textual_sink_becomes_a_live_region() {
    let require = std::env::var_os("TALIESIN_REQUIRE_NODE").is_some();
    let have_node =
        matches!(Command::new("node").arg("--version").output(), Ok(o) if o.status.success());
    if !have_node {
        assert!(
            !require,
            "TALIESIN_REQUIRE_NODE=1 but `node` is unavailable: the reactive live-region \
             rule cannot run, and skipping it is how this coverage silently dies"
        );
        eprintln!("skipping reactive_live_region: node unavailable");
        return;
    }

    // A stand-in for the output container: only the four DOM calls the rule makes.
    let script = format!(
        "{}\n\
         function el(text, sel, live) {{\n\
           var attrs = live ? {{'aria-live': live}} : {{}};\n\
           return {{\n\
             textContent: text,\n\
             querySelector: function (q) {{ return sel ? {{}} : null; }},\n\
             getAttribute: function (k) {{ return attrs[k] || null; }},\n\
             setAttribute: function (k, v) {{ attrs[k] = v; }},\n\
             attrs: attrs,\n\
           }};\n\
         }}\n\
         var cases = {{\n\
           text: el('k doubled (transitively) = 6', false, null),\n\
           graphic: el('0 5 10 15 20', true, null),\n\
           empty: el('   ', false, null),\n\
           already: el('x', false, 'assertive'),\n\
         }};\n\
         var out = {{}};\n\
         Object.keys(cases).forEach(function (k) {{\n\
           markLiveIfTextual(cases[k]);\n\
           out[k] = cases[k].attrs;\n\
         }});\n\
         markLiveIfTextual(null);\n\
         console.log(JSON.stringify(out));",
        extract_rule()
    );

    let out = Command::new("node")
        .arg("-e")
        .arg(&script)
        .output()
        .expect("launch node");
    assert!(
        out.status.success(),
        "node failed running the extracted rule:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let got = String::from_utf8(out.stdout)
        .expect("utf-8")
        .trim()
        .to_string();

    // A text sink announces its new content as one unit: "k doubled (transitively) = 16"
    // reads as a sentence, not as a diff.
    assert!(
        got.contains(r#""text":{"aria-live":"polite","aria-atomic":"true"}"#),
        "a textual sink must become a polite atomic live region: {got}"
    );
    // A chart is the common sink and has nothing useful to speak. Measured on built
    // `corpus/descent`: one of its three sink regions has Plot's injected stylesheet as its
    // text content, so marking every sink live would announce raw CSS on every arrow key.
    assert!(
        got.contains(r#""graphic":{}"#),
        "a graphic sink must stay silent: {got}"
    );
    // Nothing to announce, and never clobber an author/enhancer-set politeness.
    assert!(
        got.contains(r#""empty":{}"#),
        "empty sink stays bare: {got}"
    );
    assert!(
        got.contains(r#""already":{"aria-live":"assertive"}"#),
        "an existing aria-live must not be overwritten: {got}"
    );
}

#[test]
fn a_reactive_sink_is_a_distinct_cell_kind_from_a_one_shot_cell() {
    // The rule is applied per `kind`, so pin that the kinds it keys off still exist and are
    // still derived the same way: `viewof` => input, non-empty `//| input:` => sink,
    // otherwise a `once` cell that never re-runs and therefore must never be live.
    let js = include_str!("../../assets/js/tali-js.js");
    assert!(
        js.contains(r#"var kind = viewof ? "input" : (inputs.length ? "sink" : "once");"#),
        "the cell-kind derivation moved; re-check which cells markLiveIfTextual is applied to"
    );
    assert!(
        js.contains(r#"if (kind === "sink") { markLiveIfTextual(container); }"#),
        "only a sink may be marked live: a `once` cell painting at load would announce on \
         page load, and an `input` cell is the control the reader is already operating"
    );
}

// Backlog item 210, the RENDER half: a `:::` container must hand the executor every code
// cell it folds away, and leave the output slot that lets the executor put each output
// back where the cell sits.
//
// The corpus walker renders but never executes, so this pins what render alone can prove —
// `Block::nested`, the slots, their order, and which cells earn one. That the cells then
// actually run is pinned in `crates/server/tests/it/cells.rs`, which needs a kernel.
//
// The fixture is `corpus/nested-cells.tmd`: one executable cell per container kind
// (callout, custom div, width escape, titled callout, two levels deep) plus a `{js}`
// cell, which must NOT earn a slot.

fn fixture() -> taliesin_core::RenderedDoc {
    let base = corpus_dir();
    let path = base.join("nested-cells.tmd");
    let src = std::fs::read_to_string(&path).expect("corpus/nested-cells.tmd");
    taliesin_core::render_document_scoped_with_site(&src, &base, None)
}

/// Every block that folded a cell away, with its nested cells.
fn containers(doc: &taliesin_core::RenderedDoc) -> Vec<&Block> {
    doc.blocks.iter().filter(|b| !b.nested.is_empty()).collect()
}

fn slot_of(id: &str) -> String {
    format!("{CELL_OUT_SLOT_ATTR}=\"{id}\"></div>")
}

/// One document, one count: six `{python}` cells across five containers (the custom div
/// holds two), and NOT the `{js}` one.
#[test]
fn every_python_cell_in_a_div_reaches_the_executor_and_the_js_one_does_not() {
    let doc = fixture();
    let nested: Vec<&Block> = containers(&doc)
        .into_iter()
        .flat_map(|b| &b.nested)
        .collect();

    assert_eq!(
        nested.len(),
        6,
        "expected the fixture's six folded {{python}} cells, got {:?}",
        nested.iter().map(|b| &b.id).collect::<Vec<_>>()
    );
    for b in &nested {
        let lang = b.cell.as_ref().map(|c| c.lang.as_str());
        assert_eq!(
            lang,
            Some("python"),
            "a folded cell in a language the kernel does not run reached the executor: {b:?}"
        );
    }

    // The `{js}` cell is in a callout of its own and mounts client-side, so that callout
    // folds a cell but hands the executor nothing.
    let js_callout = doc
        .blocks
        .iter()
        .find(|b| b.html.contains("data-tali-js-src") || b.html.contains("tali-js"))
        .expect("the {js} cell's container");
    assert!(
        js_callout.nested.is_empty(),
        "a {{js}} cell never produces a server-side output block, so it must earn no slot: {}",
        js_callout.html
    );
    assert!(
        !js_callout.html.contains(CELL_OUT_SLOT_ATTR),
        "an output slot that can never fill: {}",
        js_callout.html
    );
}

/// Each nested cell's slot sits in the container's own HTML, keyed to that cell's id.
///
/// This is the whole placement contract: the executor finds the slot by the exact literal
/// this asserts, so a renderer that emitted the attribute in a different position (or
/// spelled the id differently) would leave every nested output on the floor — silently,
/// which is the failure mode item 210 was in the first place.
#[test]
fn each_folded_cell_has_an_empty_slot_keyed_to_its_own_id() {
    let doc = fixture();
    let containers = containers(&doc);
    assert!(!containers.is_empty(), "the fixture folded no cells at all");

    for c in containers {
        for cell in &c.nested {
            assert!(
                c.html.contains(&slot_of(&cell.id)),
                "no empty slot for folded cell {} in:\n{}",
                cell.id,
                c.html
            );
            // The slot carries the same `{id}-out` block id a top-level output block would,
            // which is what lets `client.js` stream into a nested cell's output with no
            // second lookup path.
            assert!(
                has_tag(
                    &c.html,
                    "*",
                    &[("data-block-id", format!("{}-out", cell.id).as_str())]
                ),
                "the slot for {} must be addressable as its output block:\n{}",
                cell.id,
                c.html
            );
        }
    }
}

/// A container two levels deep keeps its cell, flattened onto the outermost block.
///
/// `group_divs` closes innermost-first, so the inner container collects its own cell and
/// leaves the slot inside its own HTML; the outer one then takes that list wholesale. The
/// cell has to surface at the top level (the executor scans only top-level blocks) while
/// the slot stays at the depth it was written.
#[test]
fn a_cell_two_containers_deep_surfaces_on_the_outer_block() {
    let doc = fixture();
    let outer = doc
        .blocks
        .iter()
        .find(|b| {
            has_tag(&b.html, "*", &[("class", "column-page")]) && b.html.contains("callout-note")
        })
        .expect("the two-level container");
    assert_eq!(
        outer.nested.len(),
        1,
        "the inner container's cell must surface here: {:?}",
        outer.nested
    );
    assert!(
        outer.nested[0].nested.is_empty(),
        "nested cells are flattened to one level, so an entry carries none of its own"
    );
    // The slot is where the cell was written — inside the inner callout, not after it.
    let slot = outer
        .html
        .find(&slot_of(&outer.nested[0].id))
        .expect("slot");
    let callout_end = outer.html.rfind("callout-body").expect("the inner callout");
    assert!(
        slot > callout_end,
        "the slot escaped the inner callout it belongs to:\n{}",
        outer.html
    );
}

/// The repo scan in `repo.rs` hunts the retired brand's token. That is not the whole brand:
/// the `{{< input >}}` controls emitted DOM ids prefixed `q` + `in` (`qin-k`, `qin-rate`)
/// for a year after the rename, on nine corpus pages including the deck and the
/// `descent` gallery exhibit. The token guard could never see it (it is not that token),
/// and every other assertion lives in the same file as its emitter, so nothing
/// did. Renamed to `tali-in-` on 2026-08-05; this keeps the whole `q`-prefix family out
/// of emitted markup rather than just the one spelling that was found.
#[test]
fn no_q_prefixed_identifier_ships_in_emitted_markup() {
    // A real corpus page, through the entry point that expands shortcodes: `{{< input >}}`
    // is expanded by the include-aware path, so a bare `render_document` leaves the
    // directive as literal text and every needle below passes vacuously.
    let dir = corpus_dir().join("reactive");
    let src = std::fs::read_to_string(dir.join("inputs.tmd")).unwrap();
    let h = taliesin_core::render_document_scoped_with_site(&src, &dir, None).body_html();
    assert!(
        h.contains("tali-in-k"),
        "fixture is wrong: the control id should be name-derived, got {h}"
    );
    for attr in ["id=\"q", "for=\"q", "class=\"q", "data-q"] {
        assert!(
            !h.contains(attr),
            "`{attr}…` is a retired `q`-prefix brand leftover in emitted markup: {h}"
        );
    }
}

/// A prerendered page runs no `{js}` cell until the reader opens it. The shipped
/// `whenActive` gate is run in node against a stand-in document that fires the events.
#[test]
fn a_prerendered_page_starts_its_cells_on_activation() {
    let script = format!(
        "{}\n\
         function world(prerendering) {{\n\
           var listeners = {{}};\n\
           global.document = {{\n\
             prerendering: prerendering,\n\
             addEventListener: function (type, fn) {{ (listeners[type] = listeners[type] || []).push(fn); }},\n\
           }};\n\
           return {{\n\
             fire: function (type) {{ var l = listeners[type] || []; listeners[type] = []; l.forEach(function (f) {{ f(); }}); }},\n\
           }};\n\
         }}\n\
         var out = {{}};\n\
         // loaded while prerendering: DOMContentLoaded starts nothing, activation starts it once\n\
         var w = world(true), n = 0;\n\
         var start = whenActive(function () {{ n++; }});\n\
         start(document); start(document);\n\
         out.beforeActivation = n;\n\
         document.prerendering = false; w.fire('prerenderingchange'); w.fire('prerenderingchange');\n\
         out.afterActivation = n;\n\
         // activation fired before DOMContentLoaded: the start, called at DOMContentLoaded, runs once\n\
         w = world(true); n = 0;\n\
         start = whenActive(function () {{ n++; }});\n\
         document.prerendering = false; w.fire('prerenderingchange');\n\
         out.activatedFirst = n;\n\
         start(document);\n\
         out.thenDomReady = n;\n\
         // an ordinary page, or a browser without document.prerendering: runs at once, every call\n\
         w = world(false); n = 0;\n\
         start = whenActive(function () {{ n++; }});\n\
         start(document); start(document);\n\
         out.ordinary = n;\n\
         console.log(JSON.stringify(out));",
        extract("whenActive"),
    );
    let Some(got) = node(&script) else {
        return;
    };
    assert!(
        got.contains(r#""beforeActivation":0"#) && got.contains(r#""afterActivation":1"#),
        "a prerendered page waits for activation and then starts once: {got}"
    );
    assert!(
        got.contains(r#""activatedFirst":0"#) && got.contains(r#""thenDomReady":1"#),
        "activation before DOMContentLoaded starts once, at DOMContentLoaded: {got}"
    );
    assert!(
        got.contains(r#""ordinary":2"#),
        "a page that is not prerendering starts as before: {got}"
    );
}
