//! Executed code cells through `build`: figure alt text, the figure theme recolour, cells
//! nested in a container, `\r` progress bars, and `--no-exec` with a `{js}` cell. The tests
//! that run a cell are gated on `TALIESIN_PYTHON` (`support::live_python`).

use crate::support::{TempDir, build_executed, live_python};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// [`build_executed`], read back as the page's text.
fn build(src: &Path, dest: &Path, py: &Path) -> String {
    String::from_utf8(build_executed(src, dest, py)).expect("html is utf-8")
}

// ---------------------------------------------------------------------------------------
// figure alt text
// ---------------------------------------------------------------------------------------
//
// An executed cell's image must not carry `alt="output"` (item 41's separable a11y half).
//
// Gated on `TALIESIN_PYTHON` like the rest of the exec tests; `TALIESIN_REQUIRE_KERNEL=1`
// (set by `tools/gates.sh` and the CI kernel job) turns the skip into a hard failure so
// this coverage cannot quietly die.
//
// **This lived in `tests/r_kernel.rs` until 2026-08-08**, when `{r}` was withdrawn. It was
// the one assertion in that file which was never about R: the bug was in
// `render_media`'s **generic** PNG fallback, which every inline image except matplotlib's
// reached, and an R figure was merely where it was measured.
//
// **The replacement must not use matplotlib**, and that is the whole difficulty of porting
// it. Matplotlib has its own twin-render path (the light/dark pair), which always emitted
// `alt=""` and so bypasses the fallback entirely — a matplotlib cell here would pass
// against the very code the bug lived in. PIL is the accessible non-matplotlib producer of
// a raw `image/png` output, and it needs no extra install beyond what matplotlib already
// pulls in.

/// The image is spliced into a captioned `<figure>`, so the caption is already the
/// accessible description. A second one reading "output" is noise a screen reader says
/// aloud before it reaches the sentence that means something.
#[test]
fn an_executed_figure_carries_no_alt_text_beside_its_caption() {
    let Some(program) = live_python() else {
        return;
    };
    let dir = TempDir::new();
    let doc = dir.join("doc.tmd");
    std::fs::write(
        &doc,
        "---\ntitle: A raw PNG\n---\n\n\
         ```{python}\nfrom PIL import Image\nImage.new(\"RGB\", (24, 16), (200, 30, 30))\n```\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .args(["build", doc.to_str().unwrap()])
        .env("TALIESIN_PYTHON", &program)
        .env("TALIESIN_NO_CACHE", "1")
        .output()
        .expect("run build");
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = std::fs::read_to_string(dir.join("doc.html")).expect("built page");
    // Needle the emitted tag, not the bare token: the page inlines the whole CSS/JS
    // payload, so a loose substring check can match something that is not this image.
    assert!(
        html.contains(r#"<img alt="" src="data:image/png;base64,"#),
        "an executed figure is emitted with an empty alt; stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !html.contains(r#"<img alt="output""#),
        "`alt=\"output\"` is noise read aloud beside the caption that already describes it"
    );
}

/// The warning a cell image nothing describes draws, as `build` prints it: once, and at the
/// cell. A site build printed it twice, first bare while the cell ran and again located
/// when it replayed the page's diagnostics, and `build <file>` printed only the bare line.
fn undescribed_image_lines(site: bool) -> Option<Vec<String>> {
    let program = live_python()?;
    let dir = TempDir::new();
    std::fs::write(dir.join("_site.yml"), "title: Undescribed\n").unwrap();
    std::fs::write(
        dir.join("doc.tmd"),
        "---\ntitle: A raw PNG\n---\n\n\
         ```{python}\nfrom PIL import Image\nImage.new(\"RGB\", (24, 16), (200, 30, 30))\n```\n",
    )
    .unwrap();
    let target = if site {
        dir.to_path_buf()
    } else {
        dir.join("doc.tmd")
    };
    let out = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .args(["build", target.to_str().unwrap()])
        .env("TALIESIN_PYTHON", &program)
        .env("TALIESIN_NO_CACHE", "1")
        .output()
        .expect("run build");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "build failed: {stderr}");
    Some(
        stderr
            .lines()
            .filter(|l| l.contains("no text description"))
            .map(str::to_string)
            .collect(),
    )
}

#[test]
fn a_site_build_reports_an_undescribed_cell_image_once_at_its_cell() {
    let Some(lines) = undescribed_image_lines(true) else {
        return;
    };
    assert_eq!(lines.len(), 1, "printed {} times: {lines:#?}", lines.len());
    assert!(lines[0].contains("doc.tmd:5: "), "not located: {lines:#?}");
}

#[test]
fn a_file_build_reports_an_undescribed_cell_image_once_at_its_cell() {
    let Some(lines) = undescribed_image_lines(false) else {
        return;
    };
    assert_eq!(lines.len(), 1, "printed {} times: {lines:#?}", lines.len());
    assert!(lines[0].contains("doc.tmd:5: "), "not located: {lines:#?}");
}

// ---------------------------------------------------------------------------------------
// the figure theme recolour
// ---------------------------------------------------------------------------------------
//
// Item 78: the figure recolour has no notion of "text sitting on a data fill", so it can
// *cause* the contrast failure it exists to prevent.
//
// `MPL_THEME_PREAMBLE`'s `_tali_recolour` sets **every** `Text` in a figure to the reader's
// foreground so a figure tracks the page theme. That is right for titles, axis labels and
// ticks, which sit on the transparent page background. It is wrong for an annotation drawn
// *inside* a data-coloured mark — a heatmap cell, an image — whose background does **not**
// change with the theme. Measured on `corpus/tech-blog/posts/pca-geometry/`: the `1.00`
// cells are near-black `#67000d`, the author wrote `color="white"` for exactly that reason,
// and the light render recoloured those labels to near-black `#1a1a1a`, making them
// illegible on near-black.
//
// The author cannot fix it in the document, because an explicit `color=` is precisely what
// the recolour overrides. That is what makes it a tool defect and not a corpus one.
//
// These drive the **shipped** preamble through a real kernel rather than a copy of it: the
// test asks the kernel for the colours `_tali_recolour` left behind. A copy of the function
// in the test would pass forever while the shipped one regressed.
//
// Gated on `TALIESIN_PYTHON`; `TALIESIN_REQUIRE_KERNEL=1` turns the skip into a hard
// failure so this coverage cannot silently regress to zero. Also needs matplotlib — with
// `TALIESIN_REQUIRE_KERNEL=1` a matplotlib-less interpreter is a failure too, since the
// whole point of the file is a matplotlib behaviour.

/// Whether `py` can import matplotlib. Under the CI canary a missing matplotlib is a hard
/// failure, mirroring `live_python`: a green run here must mean the property was checked.
fn matplotlib_or_skip(py: &Path) -> bool {
    let ok = Command::new(py)
        .args(["-c", "import matplotlib"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        assert!(
            std::env::var_os("TALIESIN_REQUIRE_KERNEL").is_none(),
            "TALIESIN_REQUIRE_KERNEL=1 but TALIESIN_PYTHON has no matplotlib: the \
             figure-recolour contrast pin would silently skip."
        );
        eprintln!("skipping: TALIESIN_PYTHON has no matplotlib");
    }
    ok
}

/// Build a doc whose cell prints what `_tali_recolour` did, run it, return the page HTML.
///
/// The cell reaches into `_tali_recolour` directly: the function the preamble installed is
/// the unit under test, and calling it lets the test read colours back as text instead of
/// decoding two PNGs and comparing pixels.
fn run_probe(cell: &str, py: &Path) -> String {
    let dir = TempDir::new();
    let src = dir.join("doc.tmd");
    fs::write(
        &src,
        format!("---\ntitle: T\n---\n\n```{{python}}\n{cell}\n```\n"),
    )
    .unwrap();
    let out = dir.join("out.html");
    let status = Command::new(env!("CARGO_BIN_EXE_taliesin"))
        .args(["build", src.to_str().unwrap(), out.to_str().unwrap()])
        .env("TALIESIN_PYTHON", py)
        .env("TALIESIN_NO_CACHE", "1")
        .output()
        .expect("run taliesin build");
    assert!(
        status.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    fs::read_to_string(&out).expect("read built page")
}

/// A heatmap with a white annotation on a dark cell, plus ordinary chrome (title, axis
/// label). Prints `ANNOTATION=<colour>` and `TITLE=<colour>` after a light-theme recolour.
const HEATMAP_PROBE: &str = r##"
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

fig, ax = plt.subplots()
ax.imshow(np.array([[1.0, 0.0], [0.0, 1.0]]), cmap="RdBu_r", vmin=-1, vmax=1)
# The author's deliberate choice: white text, because the cell under it is near-black.
ann = ax.text(0, 0, "1.00", ha="center", va="center", color="white")
ax.set_title("Covariance")
ax.set_xlabel("feature")

# Recolour for the LIGHT theme exactly as the inline formatter does, then read back.
saved = _tali_recolour(fig, "#1a1a1a", "#d0d0d0", "#ffffff")
print("ANNOTATION=%s" % (ann.get_color(),))
print("TITLE=%s" % (ax.title.get_color(),))
print("XLABEL=%s" % (ax.xaxis.label.get_color(),))
for _set, _val in reversed(saved):
    _set(_val)
print("RESTORED=%s" % (ann.get_color(),))
plt.close(fig)
"##;

#[test]
fn an_annotation_on_a_data_fill_keeps_its_own_colour() {
    let Some(py) = live_python() else { return };
    if !matplotlib_or_skip(&py) {
        return;
    }
    let html = run_probe(HEATMAP_PROBE, &py);

    // The defect: this used to read `ANNOTATION=#1a1a1a` — near-black text placed on a
    // near-black heatmap cell, in the render where the author had explicitly asked for white.
    assert!(
        html.contains("ANNOTATION=white"),
        "text drawn inside a data fill must keep its own colour (the fill does not change \
         with the page theme, so recolouring the text to the page foreground is what makes \
         it illegible). Got:\n{}",
        extract_probe_lines(&html)
    );

    // …and the fix must not disarm the feature. Chrome sitting on the transparent page
    // background is exactly what the recolour is for, and must still track the theme.
    assert!(
        html.contains("TITLE=#1a1a1a"),
        "a title sits on the page background and must still follow the theme. Got:\n{}",
        extract_probe_lines(&html)
    );
    assert!(
        html.contains("XLABEL=#1a1a1a"),
        "an axis label must still follow the theme. Got:\n{}",
        extract_probe_lines(&html)
    );
    // The restore path must stay exact, or the second (dark) render starts from a mutated
    // figure and the two variants drift.
    assert!(
        html.contains("RESTORED=white"),
        "the figure is restored exactly after rendering. Got:\n{}",
        extract_probe_lines(&html)
    );
}

/// A data-space annotation on an ordinary line plot sits on the transparent page
/// background, so it MUST still be recoloured. This is the false-positive guard: a fix that
/// skipped every `transData` text would break every labelled line chart.
const LINEPLOT_PROBE: &str = r##"
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt

fig, ax = plt.subplots()
ax.plot([0, 1, 2], [0, 1, 4])
note = ax.text(1.0, 1.0, "inflection")
saved = _tali_recolour(fig, "#1a1a1a", "#d0d0d0", "#ffffff")
print("NOTE=%s" % (note.get_color(),))
for _set, _val in reversed(saved):
    _set(_val)
plt.close(fig)
"##;

#[test]
fn a_data_space_annotation_with_no_fill_under_it_still_follows_the_theme() {
    let Some(py) = live_python() else { return };
    if !matplotlib_or_skip(&py) {
        return;
    }
    let html = run_probe(LINEPLOT_PROBE, &py);
    assert!(
        html.contains("NOTE=#1a1a1a"),
        "an annotation on the transparent page background must still track the theme -- \
         otherwise the fix for item 78 breaks every labelled line chart. Got:\n{}",
        extract_probe_lines(&html)
    );
}

/// A legend's frame is a `Patch`, not a `Text`, so the recolour walk never saw it. Its
/// facecolor is resolved once in `Legend.__init__` from `rcParams["axes.facecolor"]` (via
/// `legend.facecolor: inherit`), which is **white**, at `legend.framealpha: 0.8`. The labels
/// inside it are `Text`, so they *were* recoloured. In the dark render that put near-white
/// `#e6e6e6` text on a white-at-80% box: measured 1.23:1, against WCAG AA's 4.5:1.
///
/// Prints the frame colours after a dark recolour, then after restore.
const LEGEND_PROBE: &str = r##"
import matplotlib
matplotlib.use("Agg")
import matplotlib.colors as mcolors
import matplotlib.pyplot as plt

fig, ax = plt.subplots()
ax.plot([0, 1, 2], [0, 1, 4], label="series")
lg = ax.legend()
before = mcolors.to_hex(lg.get_frame().get_facecolor(), keep_alpha=True)

saved = _tali_recolour(fig, "#e6e6e6", "#363a44", "#16181d")
print("LEGENDFACE=%s" % mcolors.to_hex(lg.get_frame().get_facecolor()))
print("LEGENDALPHA=%.2f" % lg.get_frame().get_facecolor()[3])
print("LEGENDEDGE=%s" % mcolors.to_hex(lg.get_frame().get_edgecolor()))
print("LABEL=%s" % (lg.get_texts()[0].get_color(),))
for _set, _val in reversed(saved):
    _set(_val)
print("LEGENDRESTORED=%s" % (mcolors.to_hex(lg.get_frame().get_facecolor(), keep_alpha=True) == before,))
plt.close(fig)
"##;

#[test]
fn a_legend_frame_follows_the_page_theme() {
    let Some(py) = live_python() else { return };
    if !matplotlib_or_skip(&py) {
        return;
    }
    let html = run_probe(LEGEND_PROBE, &py);

    // The defect: this used to stay `#ffffff` while the labels on top of it went `#e6e6e6`.
    assert!(
        html.contains("LEGENDFACE=#16181d"),
        "a legend frame sits on the page background and must follow the theme, or its \
         already-recoloured labels end up light-on-light. Got:\n{}",
        extract_probe_lines(&html)
    );
    // `framealpha` is the author's call about seeing data through the legend; theming the
    // hue must not quietly make every legend opaque.
    assert!(
        html.contains("LEGENDALPHA=0.80"),
        "the author's framealpha must survive the recolour. Got:\n{}",
        extract_probe_lines(&html)
    );
    assert!(
        html.contains("LEGENDEDGE=#363a44"),
        "the legend border is chrome and must track the theme's border colour. Got:\n{}",
        extract_probe_lines(&html)
    );
    // The labels were always recoloured; the fix must not stop that.
    assert!(
        html.contains("LABEL=#e6e6e6"),
        "legend labels must still follow the theme. Got:\n{}",
        extract_probe_lines(&html)
    );
    // Same restore contract as every other artist the recolour touches: the light render
    // must not start from a figure the dark render mutated.
    assert!(
        html.contains("LEGENDRESTORED=True"),
        "the legend frame is restored exactly after rendering. Got:\n{}",
        extract_probe_lines(&html)
    );
}

/// Pull the probe's `KEY=value` lines out of the built page for a readable failure message.
fn extract_probe_lines(html: &str) -> String {
    html.lines()
        .filter(|l| {
            [
                "ANNOTATION=",
                "TITLE=",
                "XLABEL=",
                "RESTORED=",
                "NOTE=",
                "LEGENDFACE=",
                "LEGENDALPHA=",
                "LEGENDEDGE=",
                "LABEL=",
                "LEGENDRESTORED=",
            ]
            .iter()
            .any(|k| l.contains(k))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// exec (pandas `.plot()` in dark mode): the theme hook armed only when the cell's SOURCE
/// mentioned matplotlib (`matplotlib`, `pyplot`, `plt`, `seaborn`), while the transparent
/// background is applied to every inline figure from startup. A figure reached indirectly
/// (pandas' `.plot()`, any library that draws with matplotlib) with no earlier cell naming
/// it was published as one PNG with black axis text on a transparent ground: unreadable
/// for a dark-mode reader. The import is spelled indirectly here so no keyword appears,
/// exactly as in a `df.plot()` cell, without depending on pandas.
#[test]
fn a_figure_drawn_without_naming_matplotlib_still_follows_the_theme() {
    let Some(py) = live_python() else {
        return;
    };
    if !matplotlib_or_skip(&py) {
        return;
    }
    let html = run_probe(
        "import importlib\n\
         lib = importlib.import_module('mat' + 'plotlib.py' + 'plot')\n\
         figure = lib.figure()\n\
         figure.gca().plot([1, 2, 3])",
        &py,
    );
    // The classes also appear in the page's stylesheet, so match the emitted `<img>`s.
    assert!(
        html.contains("<img class=\"tali-fig tali-fig-light\"")
            && html.contains("<img class=\"tali-fig tali-fig-dark\""),
        "a figure from an indirect matplotlib import was not rendered for both themes"
    );
}

/// The pair the theme hook emits states its pixel size, so the page reserves the figure's
/// box before the browser decodes it. Unsized, the text under a figure jumped when it
/// appeared: a layout shift of 0.188 on a phone, from the Kruskal-Wallis post's figure
/// (2026-11-13). Both variants are the same figure drawn twice, so they state one size.
#[test]
fn the_figure_pair_states_its_size_before_it_decodes() {
    let Some(py) = live_python() else {
        return;
    };
    if !matplotlib_or_skip(&py) {
        return;
    }
    let html = run_probe("import matplotlib.pyplot as plt\nplt.plot([1, 2, 3])", &py);
    let size = |class: &str| {
        let open = format!("<img class=\"tali-fig {class}\"");
        let at = html
            .find(&open)
            .unwrap_or_else(|| panic!("no {class} image"));
        let tag = &html[at..at + html[at..].find('>').unwrap()];
        let attr = |name: &str| -> u32 {
            let key = format!(" {name}=\"");
            let from = tag
                .find(&key)
                .unwrap_or_else(|| panic!("the {class} image states no {name}"))
                + key.len();
            tag[from..from + tag[from..].find('"').unwrap()]
                .parse()
                .unwrap()
        };
        (attr("width"), attr("height"))
    };
    let (light, dark) = (size("tali-fig-light"), size("tali-fig-dark"));
    assert!(light.0 > 0 && light.1 > 0, "an empty box: {light:?}");
    assert_eq!(
        light, dark,
        "the two variants of one figure state different sizes"
    );
}

// ---------------------------------------------------------------------------------------
// cells nested in a container
// ---------------------------------------------------------------------------------------
//
// Backlog item 210: a code cell nested inside a `:::` fenced div must execute, and its
// output must land **inside** the container rather than after it.
//
// The defect: `build_container` (`render/divs.rs`) folds a div's children into one HTML
// string and returns a composite `Block` whose `cell` is `None`, while
// `Executor::run_through` (`server/src/exec.rs`) only scans **top-level** blocks for a
// cell to run. So a `{python}` cell inside a `.callout-note` or a `.column-page` was dead
// source: it rendered, and it never ran. Silent, and it
// contradicts the tool's core promise — a first user who puts a cell in a callout
// concludes execution is broken.
//
// Placement is half the fix and is pinned here too. Splicing the output as a sibling
// *after* the container would be visibly wrong for a container holding two cells (both
// cells' outputs stacked below the container instead of under the cell that produced each),
// so the renderer leaves an empty `data-tali-out-for` slot after each folded cell and the
// executor fills that in place.
//
// This is an EXECUTION pin, so it lives here and not in `corpus/`: the corpus walker
// renders every document on every `cargo test` but never runs a cell, so a corpus doc
// would pay the render cost and exercise nothing. `corpus/nested-cells.tmd` pins the
// render half (the slots and the collected cells); this pins that they actually run.
//
// Gated on `TALIESIN_PYTHON` like the rest of the exec tests; `TALIESIN_REQUIRE_KERNEL=1`
// turns the skip into a hard failure so the coverage can't silently regress to zero.

/// The slice of `html` between the container's opening tag (matched by `open_marker`) and
/// the marker that follows the container. Used to assert an output landed INSIDE a given
/// container rather than merely somewhere on the page.
fn between<'a>(html: &'a str, open_marker: &str, end_marker: &str) -> &'a str {
    let start = html
        .find(open_marker)
        .unwrap_or_else(|| panic!("no {open_marker:?} in page:\n{html}"));
    let rest = &html[start..];
    let end = rest
        .find(end_marker)
        .unwrap_or_else(|| panic!("no {end_marker:?} after {open_marker:?}"));
    &rest[..end]
}

#[test]
fn a_cell_inside_a_callout_runs_and_its_output_lands_inside_the_callout() {
    let Some(py) = live_python() else {
        return;
    };
    let dir = TempDir::new();
    let src = dir.join("doc.tmd");
    fs::write(
        &src,
        "---\ntitle: Nested\n---\n\n\
         ::: {.callout-note}\n\
         Some prose first.\n\n\
         ```{python}\n\
         print(\"CELL-IN\" + \"-CALLOUT\")\n\
         ```\n\
         :::\n\n\
         After the callout.\n",
    )
    .unwrap();
    let html = build(&src, &dir.join("out.html"), &py);

    assert!(
        html.contains("CELL-IN-CALLOUT"),
        "the cell inside the callout never executed:\n{html}"
    );
    // …and its output is inside the callout body, not spliced in after the container.
    let callout = between(
        &html,
        "class=\"callout callout-note\"",
        "After the callout.",
    );
    assert!(
        callout.contains("CELL-IN-CALLOUT"),
        "output landed outside the callout it belongs to:\n{callout}"
    );
}

#[test]
fn each_cell_of_a_container_runs_its_output_under_its_own_cell() {
    let Some(py) = live_python() else {
        return;
    };
    let dir = TempDir::new();
    let src = dir.join("doc.tmd");
    fs::write(
        &src,
        "---\ntitle: Grid\n---\n\n\
         ::: {.column-page}\n\
         ```{python}\n\
         print(\"COL-\" + \"ONE\")\n\
         ```\n\n\
         ```{python}\n\
         print(\"COL-\" + \"TWO\")\n\
         ```\n\
         :::\n\n\
         After the container.\n",
    )
    .unwrap();
    let html = build(&src, &dir.join("out.html"), &py);

    assert!(
        html.contains("COL-ONE"),
        "the first column's cell never ran:\n{html}"
    );
    assert!(
        html.contains("COL-TWO"),
        "the second column's cell never ran:\n{html}"
    );
    // Both outputs are INSIDE the container, not spliced in as siblings after it — which is
    // what the defect produced, and what would stack both under the container instead of
    // under the cell that made each.
    let grid = between(&html, "class=\"column-page\"", "After the container.");
    assert!(
        grid.contains("COL-ONE") && grid.contains("COL-TWO"),
        "an output landed outside the container it belongs to:\n{grid}"
    );
    // And each output sits under ITS OWN cell, which is an ORDERING claim: the container runs
    // cell1-source, slot1, cell2-source, slot2 — so the SECOND cell's `<pre>` falls
    // between the two outputs. Both slots stacked at the end of the grid (the shape a
    // sibling splice produces) would leave nothing between them.
    let one = grid.find("COL-ONE").expect("the first column's output");
    let two = grid.find("COL-TWO").expect("the second column's output");
    assert!(one < two, "the outputs are out of document order:\n{grid}");
    assert!(
        grid[one..two].contains("<pre"),
        "the second cell's source is not between the two outputs, so both outputs landed \
         together instead of each under its own cell:\n{grid}"
    );
}

#[test]
fn a_nested_cell_shares_the_kernel_with_the_top_level_cells_around_it() {
    let Some(py) = live_python() else {
        return;
    };
    let dir = TempDir::new();
    let src = dir.join("doc.tmd");
    // The nested cell sits between two top-level ones and must run in document order
    // against the same warm kernel: it reads what the first defined and the third reads
    // what it defined. A nested cell excluded from the run (the defect) makes the third
    // cell raise `NameError`, and one run out of document order makes the second.
    fs::write(
        &src,
        "---\ntitle: Order\n---\n\n\
         ```{python}\n\
         a = 1\n\
         ```\n\n\
         ::: {.callout-note}\n\
         ```{python}\n\
         b = a + 1\n\
         ```\n\
         :::\n\n\
         ```{python}\n\
         print(f\"SUM={a + b}\")\n\
         ```\n",
    )
    .unwrap();
    let html = build(&src, &dir.join("out.html"), &py);

    assert!(
        !html.contains("NameError"),
        "a nested cell was skipped or ran out of document order:\n{html}"
    );
    assert!(html.contains("SUM=3"), "expected SUM=3 in:\n{html}");
}

// ---------------------------------------------------------------------------------------
// `\r` progress bars
// ---------------------------------------------------------------------------------------
//
// Item 175b: a `\r` progress bar renders as ONE line, not one line per frame.
//
// A tqdm-style writer redraws its bar in place by emitting `\r<frame>` on every
// update. Each of those arrives as its own iopub `stream` message, so before this
// fix a 100-update bar rendered as 100 stacked `<pre>` blocks in the built page.
//
// This is the end-to-end pin for the collapsing rule. The unit tests in `kernel.rs`
// cover the semantics; this proves the rule survives a real kernel, a real build,
// and the freeze cache, which is where a rule applied at the wrong layer (say, at
// capture time rather than at render time) would quietly stop applying.
//
// **No corpus document is added for this.** The corpus walker renders every doc on
// every `cargo test` but does not execute cells, so a corpus pin would pay the
// render cost while exercising none of the behavior. Execution-dependent pins live
// here, against a temp-dir fixture, exactly as the temp-path tests in `reproducible.rs` do.
//
// Gated on `TALIESIN_PYTHON`; `TALIESIN_REQUIRE_KERNEL=1` turns the skip into a hard
// failure so the coverage cannot silently regress to zero.

#[test]
fn a_carriage_return_progress_bar_builds_as_a_single_line() {
    let Some(py) = live_python() else {
        return;
    };
    let dir = TempDir::new();
    let src = dir.join("bar.tmd");
    // Five frames of a bar, then a committed line. `end=""` and the leading `\r` are
    // what any progress-bar writer does; `flush=True` makes each frame its own
    // message rather than letting Python's buffering merge them (which would hide
    // the very thing under test).
    fs::write(
        &src,
        "---\ntitle: 175b pin\n---\n\n\
         ```{python}\n\
         import sys\n\
         for i in range(5):\n    \
             print(f\"\\rprogress {i * 25}%\", end=\"\", flush=True)\n\
         print(\"\\rprogress 100%\")\n\
         print(\"after the bar\")\n\
         ```\n",
    )
    .unwrap();

    let html = build(&src, &dir.join("bar.html"), &py);

    // Not vacuous: the cell ran and its output reached the page.
    assert!(
        html.contains("progress 100%"),
        "the cell produced no output — the exec path did not run:\n{html}"
    );
    // The bar collapsed: only the final frame survives. Before the fix every
    // intermediate frame appeared as its own line.
    for frame in [
        "progress 0%",
        "progress 25%",
        "progress 50%",
        "progress 75%",
    ] {
        assert!(
            !html.contains(frame),
            "intermediate bar frame {frame:?} survived, so the bar rendered as a stack \
             of frames instead of redrawing in place"
        );
    }
    // A line committed with `\n` is never eaten by a later redraw.
    assert!(
        html.contains("after the bar"),
        "collapsing swallowed a committed line, which means `\\n` is not ending the \
         current line:\n{html}"
    );
    // And the carriage return itself never reaches the page as a literal.
    assert!(
        !html.contains('\r'),
        "a raw carriage return leaked into the built HTML"
    );
}

/// E2: a progress bar that redraws more often than the flood caps allow still runs to
/// completion. The caps counted RAW iopub messages (4096) and raw stream bytes (512 KB),
/// while the page shows the `\r`-collapsed stream, which for a bar is one short line. So
/// a tqdm loop was SIGINTed at its 4096th redraw (about seven minutes at tqdm's default
/// rate), the page showed a KeyboardInterrupt, and the next cell ran on partial state:
/// the opposite of "a long job that reports progress runs to completion". The caps now
/// apply to what is retained after collapsing, so this bar is one item of a few bytes.
#[test]
fn a_progress_bar_longer_than_the_flood_caps_runs_to_completion() {
    let Some(py) = live_python() else {
        return;
    };
    let dir = TempDir::new();
    let src = dir.join("long.tmd");
    // 6000 flushed redraws of ~100 bytes: past the old item cap and, at 600 KB of raw
    // text, past the old byte cap too.
    fs::write(
        &src,
        "---\ntitle: E2 pin\n---\n\n\
         ```{python}\n\
         steps = 0\n\
         for i in range(6000):\n    \
             steps += 1\n    \
             print(f\"\\r{steps:>5}/6000 \" + \"#\" * 80, end=\"\", flush=True)\n\
         print()\n\
         ```\n\n\
         ```{python}\n\
         print(\"steps completed:\", steps)\n\
         ```\n",
    )
    .unwrap();

    let html = build(&src, &dir.join("long.html"), &py);

    assert!(
        html.contains("steps completed: 6000"),
        "the bar did not run to completion, so the next cell saw partial state:\n{html}"
    );
    for leak in ["output truncated", "KeyboardInterrupt"] {
        assert!(
            !html.contains(leak),
            "a redrawing bar tripped a flood cap ({leak:?}) although it retains one line"
        );
    }
}

// ---------------------------------------------------------------------------------------
// `--no-exec` and `{js}` cells
// ---------------------------------------------------------------------------------------
//
// `--no-exec` / `TALIESIN_NO_EXEC` must stop a `{js}` cell, which is a code cell whose
// runtime is the browser (items 79 + 118, 2026-07-28).
//
// Why this file exists rather than another assertion in `read_run.rs`: before this,
// `TALIESIN_NO_EXEC` appeared in exactly one test, covering `read --run` — a command that
// never emitted a page. The promise the guide made was about **preview**, and
// `crates/core` contained zero references to the variable, so every browser-side channel
// ran with the flag on.
//
// **What this file pins and what it cannot.** `build --stdout` is the one-shot form of the
// exact emitter `preview` serves (both land in `render_document*`), so a `{js}` cell that renders
// as inert source here renders as inert source there. What no automated test in this repo
// can currently reach is the live socket: there is no `reqwest`/`TcpListener` harness for
// the bin crate (a deliberate gap, backlog Tier 3). That half was verified by hand on
// 2026-07-28 via chrome-devtools against two real previews of the same document: with the
// flag the tab title stayed `JS` with 0 `script[type="application/tali-js"]` and 0
// `.tali-js-cell`; without it, the cell's `document.title = "PWNED"` ran and the title
// changed. Re-run that by hand if this emitter moves.
//
// Deliberately NOT asserted, because it is deliberately NOT implemented: raw `<script>`
// passthrough and `include-in-header`/`css:` injection still reach the page under the flag.
// Stripping author-written HTML is a sanitizer, ruled out 2026-07-03. The CLI reference
// says so in the same paragraph that documents the flag; item 88's family is what keeps
// those words honest.

fn render(path: &str, no_exec: bool) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_taliesin"));
    // `--stdout` is the page on stdout, the one-shot form the retired `render` verb was.
    // The `--no-exec` FLAG is deliberately not passed: `TALIESIN_NO_EXEC` is what this file
    // tests, and the baseline row needs a run with neither, or it passes vacuously.
    cmd.arg("build").arg(path).arg("--stdout");
    if no_exec {
        cmd.env("TALIESIN_NO_EXEC", "1");
    }
    let out = cmd.output().expect("run taliesin build --stdout");
    assert!(
        out.status.success(),
        "the build must still succeed under the flag: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// `body` as `doc.tmd` in a fresh dir; the dir lives as long as the returned guard.
fn fixture(body: &str) -> (TempDir, PathBuf) {
    let dir = TempDir::new();
    let path = dir.join("doc.tmd");
    std::fs::write(&path, body).unwrap();
    (dir, path)
}

/// The marker `tali-js.js` dispatches on: a cell is live if and only if the page carries a
/// `script` of this type. Asserting the full tag rather than the class name alone matters
/// here — every page inlines the whole JS payload, so a bare `contains("tali-js")` is true
/// on a page that renders nothing (the inlined-asset needle trap).
const LIVE_CELL_SCRIPT: &str = r#"type="application/tali-js""#;

#[test]
fn no_exec_renders_a_js_cell_as_source_instead_of_running_it() {
    let (_dir, doc) = fixture(
        "---\ntitle: JS\n---\n\n```{js}\ndocument.title = \"PWNED\";\nreturn html`<b>x</b>`;\n```\n",
    );
    let path = doc.to_str().unwrap();

    // Baseline: without the flag the cell IS live. This row is what stops the test passing
    // vacuously if `{js}` emission ever moves or is removed.
    let live = render(path, false);
    assert!(
        live.contains(LIVE_CELL_SCRIPT) && live.contains("tali-js-cell"),
        "without the flag a {{js}} cell must still be live"
    );

    let inert = render(path, true);
    assert!(
        !inert.contains(LIVE_CELL_SCRIPT),
        "under --no-exec no cell may be handed to the {{js}} runtime"
    );
    assert!(
        !inert.contains("tali-js-cell"),
        "under --no-exec no live {{js}} cell wrapper may be emitted"
    );
    // The source is still shown, highlighted — a suppressed cell is a *listing*, not a
    // hole in the document, which is how a kernel-less `{python}` cell already behaves.
    assert!(
        inert.contains("tali-hl-"),
        "the cell's source must still render, highlighted"
    );
    // The block model is untouched: click-to-source and the incremental swap key off these.
    assert!(
        inert.contains("data-block-id=") && inert.contains("data-sourcepos="),
        "a suppressed cell keeps its block id + sourcepos"
    );
}

#[test]
fn no_exec_does_not_number_a_js_figure_it_will_not_emit() {
    // A labelled `{js}` figure materializes only because the render pass emits it. With the
    // flag it does not, so it must not burn a figure number or register `@fig-demo` —
    // otherwise `@fig-demo` points at a "Figure 1" no element carries and every later
    // figure shifts. Same rule the pass already applies to `{bash}`/`{sql}`.
    let (_dir, doc) = fixture(
        "---\ntitle: F\n---\n\n```{js}\n//| label: fig-demo\n//| fig-cap: A scene\nreturn html`<b>x</b>`;\n```\n\nSee @fig-demo.\n",
    );
    let path = doc.to_str().unwrap();

    let live = render(path, false);
    assert!(
        live.contains("Figure&nbsp;1") || live.contains("Figure 1"),
        "without the flag the js figure is numbered: {live:.0}"
    );

    let inert = render(path, true);
    assert!(
        !inert.contains(LIVE_CELL_SCRIPT),
        "the labelled cell must not be live under --no-exec"
    );
    assert!(
        !inert.contains("id=\"fig-demo\""),
        "no anchor may be registered for a figure that is never emitted"
    );
}
