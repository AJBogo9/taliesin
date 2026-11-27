//! The language server's static vocabulary: every closed-set construct taliesin recognizes,
//! with the human description its tooltip shows.
//!
//! Each closed vocabulary is ONE table of [`Term`] rows (name, description, closed values),
//! owned by the module whose validator reads it: the front-matter keys in `frontmatter.rs`,
//! cell options and callout kinds in `render/validate.rs`, shortcodes in `render/extension`.
//! The validator reads the names, completion and hover read the descriptions and values, so
//! a name cannot be accepted without a description or offered without being accepted. Div
//! classes and attributes, cell languages, cross-reference prefixes and math commands keep
//! their own shapes below.
//!
//! `lsp.rs` reads these typed tables in-process (`resolve_completion`, `xref_label`,
//! `frontmatter_key_doc`). They were one `serde_json::Value` until 2026-09-24, the dump
//! format of a `taliesin vocab` verb Wave 2 cut, and a string-keyed read of a key that had
//! left it answered `Null` in silence twice (`theoremKinds`, `frontmatterValues`).
//!
//! The offer is the accepted set except where a vocabulary is open or narrowed on purpose:
//! div classes (an open vocabulary), div attributes (`width` is not offered), cell languages
//! and math commands.

use crate::frontmatter::{EXECUTE_KEYS, HERO_ACTION_KEYS, HERO_KEYS, KNOWN_KEYS, LISTING_KEYS};

pub use crate::math_vocab::MathCommand;

/// One offered name and the description its tooltip shows.
pub type Named = (&'static str, &'static str);

/// One name in a closed vocabulary: what its validator accepts, the description completion
/// and hover show, and the closed value set completion offers after `name:`.
#[derive(Clone, Copy)]
pub(crate) struct Term {
    pub(crate) name: &'static str,
    pub(crate) desc: &'static str,
    /// Empty when the value is free.
    pub(crate) values: &'static [Named],
}

impl Term {
    pub(crate) const fn new(name: &'static str, desc: &'static str) -> Self {
        Term {
            name,
            desc,
            values: &[],
        }
    }

    /// This term with a closed value set.
    pub(crate) const fn with_values(self, values: &'static [Named]) -> Self {
        Term { values, ..self }
    }
}

/// A closed vocabulary, one [`Term`] per name, in the order completion offers them.
#[derive(Clone, Copy)]
pub(crate) struct Vocab(pub(crate) &'static [Term]);

impl Vocab {
    /// Takes `&name` like `slice::contains`, so a call site reads as it did on `&[&str]`.
    pub(crate) fn contains<S: AsRef<str> + ?Sized>(self, name: &S) -> bool {
        let name = name.as_ref();
        self.0.iter().any(|t| t.name == name)
    }

    /// The names, in table order: the did-you-mean candidates.
    pub(crate) fn names(self) -> Vec<&'static str> {
        self.0.iter().map(|t| t.name).collect()
    }

    pub(crate) fn get(self, name: &str) -> Option<&'static Term> {
        self.0.iter().find(|t| t.name == name)
    }

    /// `(name, description)` per row, in table order.
    fn named(self) -> Vec<Named> {
        self.0.iter().map(|t| (t.name, t.desc)).collect()
    }
}

/// Structural fenced-div classes offered to the editor. These are a subset of
/// `render::DIV_FEATURE_CLASSES` (the near-miss anchor for the div-class did-you-mean); the
/// `div_classes_are_a_subset_of_the_validator_vocab` test pins that so the two can't drift.
/// Keep in sync with the `.class` dispatch in `render/divs.rs`.
const DIV_CLASS_NAMES: Vocab = Vocab(&[
    Term::new("column-margin", "Place content in the margin."),
    Term::new(
        "column-page",
        "Widen content past the text column, up to the page width.",
    ),
]);

/// The structural div classes offered, with their descriptions.
pub fn div_classes() -> Vec<Named> {
    DIV_CLASS_NAMES.named()
}

/// Which classes read a given fenced-div attribute.
enum DivScope {
    /// A div carrying no feature class. `layout-ncol` also wins over the width escapes in
    /// the dispatch chain (it is tested second, right after the callout arm), but offering it
    /// on a `.column-page` would recommend silently replacing the escape with a grid — a
    /// footgun, not a feature — so it is offered only where it is the intended gesture.
    Generic,
    /// Every `callout-<kind>`.
    Callouts,
}

/// One offered fenced-div ATTRIBUTE (`key=value` inside `::: {…}`), and which classes
/// actually read it.
///
/// **The per-class narrowing is the whole point.** `render/divs.rs` dispatches on class in an
/// if-else chain, so an attribute is not a property of divs in general: `collapse=` is read
/// only inside the callout arm, and offering it on a `.column-page` would have the editor
/// recommend a no-op. Front matter had its own version of that failure until 2026-08-20,
/// when the one recognized-but-inert key (`csl:`) was withdrawn rather than kept
/// offered-but-excluded, and `UNSUPPORTED_KEYS` went with it.
///
/// `width` is deliberately ABSENT. `validate::validate_column_width` warns that the
/// equal-width grid ignores it, so completing it would recommend the exact thing `check`
/// flags.
pub struct DivAttribute {
    pub name: &'static str,
    pub description: &'static str,
    /// The value half as an LSP snippet body: `$1` for free text, `${1|a,b|}` for a closed set.
    value: &'static str,
    scope: &'static [DivScope],
    /// A value that must CHANGE the rendered HTML, for [`tests::every_div_attribute_is_live`].
    /// `icon` needs `false` exactly: any other value takes the default branch and renders
    /// identically, so a laxer probe would pass while proving nothing.
    ///
    /// Test-only, but it lives on the struct rather than in a side table so a new attribute
    /// cannot be added WITHOUT one — a missing probe would silently skip the liveness gate
    /// for exactly the entry nobody has checked yet.
    #[cfg_attr(not(test), allow(dead_code))]
    probe: &'static str,
}

/// The attribute vocabulary, derived from the `attrs.get(…)` dispatch in `render/divs.rs`.
/// An attribute no branch reads is a no-op the editor must not recommend, which
/// [`tests::every_div_attribute_is_live`] enforces by rendering every pair below.
const DIV_ATTRIBUTES: &[DivAttribute] = &[
    DivAttribute {
        name: "title",
        description: "Heading text for the box (else a leading heading, else the kind).",
        value: "$1",
        scope: &[DivScope::Callouts],
        probe: "T",
    },
    DivAttribute {
        name: "collapse",
        description: "Fold into a `<details>`: `true` starts closed, `false` starts open.",
        value: "${1|true,false|}",
        scope: &[DivScope::Callouts],
        probe: "true",
    },
    DivAttribute {
        name: "layout-ncol",
        description: "Lay the div's content out as an N-column grid.",
        value: "$1",
        scope: &[DivScope::Generic],
        probe: "3",
    },
];

impl DivAttribute {
    /// The class names this attribute is offered on. **Empty means "a div with no feature
    /// class"** ([`DivScope::Generic`]), which is how the editor reads it — no entry below
    /// mixes `Generic` with a named class, so the two readings cannot collide.
    pub fn classes(&self) -> Vec<String> {
        let mut out = Vec::new();
        for s in self.scope {
            match s {
                DivScope::Generic => {}
                DivScope::Callouts => out.extend(
                    crate::render::CALLOUT_KINDS
                        .names()
                        .into_iter()
                        .map(|k| format!("callout-{k}")),
                ),
            }
        }
        out
    }

    /// The completion's insert text: `name="value"`, the value an LSP snippet body.
    pub fn snippet(&self) -> String {
        format!("{}=\"{}\"", self.name, self.value)
    }
}

/// The fenced-div attributes offered, each narrowed to the classes that read it.
pub fn div_attributes() -> &'static [DivAttribute] {
    DIV_ATTRIBUTES
}

/// The languages offered for a ` ```{lang} ` cell, as `(name, description)`.
///
/// Two of these have behaviour and the rest are highlighting. The split is not cosmetic —
/// `render::executes_to_kernel` decides whether a cell can produce a numbered float, and the
/// completion marks the executed ones by asking it — so `kernel_languages_are_offered` pins
/// that every language it accepts is in this table.
pub const CELL_LANGUAGES: &[Named] = &[
    (
        "python",
        "Executed by a Jupyter kernel; output is spliced in.",
    ),
    (
        "js",
        "Reactive cell, run in the reader's browser (no kernel).",
    ),
    ("mermaid", "Diagram rendered at build time."),
    ("bash", "Highlighted only; not executed."),
    ("sql", "Highlighted only; not executed."),
    ("julia", "Highlighted only; not executed."),
    ("rust", "Highlighted only; not executed."),
];

/// The `@`-prefixes offered to an author and to an agent: [`XREF_LABELS`] entire, as
/// `(prefix, label)`, with no filter. It used to subtract a `RETIRED_XREF_PREFIXES` list of
/// seven theorem prefixes the renderer still resolved a label for but nothing could define a
/// target for; those tuples were deleted on 2026-08-18, so "what resolves" and "what is
/// offered" are the same slice.
///
/// [`XREF_LABELS`]: crate::cite::XREF_LABELS
pub fn xref_prefixes() -> &'static [Named] {
    crate::cite::XREF_LABELS
}

/// The nested front-matter blocks whose children have their own vocabulary, as `(path,
/// keys)`. `hero.actions` is a path into `hero:` (one entry of its `actions:` list), not a
/// parent word.
const NESTED: &[(&str, Vocab)] = &[
    ("execute", EXECUTE_KEYS),
    ("listing", LISTING_KEYS),
    ("hero", HERO_KEYS),
    ("hero.actions", HERO_ACTION_KEYS),
];

/// The front-matter keys offered at the top level (`parent` is `None`) or inside a nested
/// block (`"execute"`, `"hero.actions"`, …), or `None` for a parent with no vocabulary.
///
/// Every known key is offered. There was an exclusion here until 2026-08-20, for the one key
/// taliesin recognized but ignored (`csl:`) -- completing it would have been the tool
/// recommending a no-op. That key was withdrawn rather than kept inert, so the set and the
/// offer are the same thing again.
pub fn frontmatter_keys(parent: Option<&str>) -> Option<Vec<Named>> {
    match parent {
        None => Some(KNOWN_KEYS.named()),
        Some(p) => NESTED
            .iter()
            .find(|(k, _)| *k == p)
            .map(|(_, keys)| keys.named()),
    }
}

/// The top-level keys whose immediate children have their own vocabulary (`execute`,
/// `listing`, `hero`).
pub fn nested_parents() -> impl Iterator<Item = &'static str> {
    NESTED.iter().map(|(k, _)| *k).filter(|k| !k.contains('.'))
}

/// The value set of a boolean key.
pub(crate) const ON_OFF: &[Named] = &[("true", "Turn it on."), ("false", "Turn it off.")];

/// The closed value set of front-matter key `key`, or `&[]` when its value is free. A key is
/// matched by name at any depth, which is sound because each name occurs once across the
/// front-matter tables: `cache` only under `execute:`, `type` only under `listing:`,
/// `primary` only in a `hero.actions` entry.
pub fn frontmatter_values(key: &str) -> &'static [Named] {
    std::iter::once(KNOWN_KEYS)
        .chain(NESTED.iter().map(|(_, keys)| *keys))
        .find_map(|keys| keys.get(key))
        .map_or(&[], |t| t.values)
}

/// The `#|` cell options offered, with their descriptions.
pub fn cell_options() -> Vec<Named> {
    crate::render::CELL_OPTION_KEYS.named()
}

/// The closed value set of cell option `key`, or `&[]` when it has none.
pub fn cell_option_values(key: &str) -> &'static [Named] {
    crate::render::CELL_OPTION_KEYS
        .get(key)
        .map_or(&[], |t| t.values)
}

/// The callout kinds offered (`note`, not `callout-note`), with their descriptions.
pub fn callout_kinds() -> Vec<Named> {
    crate::render::CALLOUT_KINDS.named()
}

/// The shortcodes offered by name, with their descriptions.
pub fn shortcodes() -> Vec<Named> {
    crate::render::extension::SHORTCODE_NAMES.named()
}

/// The `{{< input type= >}}` control kinds.
pub fn input_types() -> &'static [&'static str] {
    crate::render::INPUT_TYPES
}

/// The math commands offered inside `$…$`. The one vocabulary taliesin does not own the
/// grammar of. It is authoritative anyway because KaTeX is IN the binary: `math_vocab`'s
/// `every_command_renders` renders each entry through `crate::math`, so an offered command
/// that KaTeX cannot parse fails the build instead of shipping a suggestion that renders as
/// a red error span for the reader.
pub fn math_commands() -> &'static [MathCommand] {
    crate::math_vocab::MATH_COMMANDS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The editor's offered div classes must all be near-miss anchors for the div-class
    /// did-you-mean, so a class a user is told exists also gets a "did you mean" when typo'd.
    /// Pins `DIV_CLASS_NAMES ⊆ render::DIV_FEATURE_CLASSES` — add a new class to both or neither.
    #[test]
    fn div_classes_are_a_subset_of_the_validator_vocab() {
        for name in DIV_CLASS_NAMES.names() {
            assert!(
                crate::render::DIV_FEATURE_CLASSES.contains(&name),
                "`{name}` is offered by vocab::div_classes() but missing from \
                 render::DIV_FEATURE_CLASSES (typos of it won't get a did-you-mean)"
            );
        }
    }

    /// Every language `executes_to_kernel` accepts must be OFFERED. That function decides
    /// whether a labelled cell can produce a numbered float, and the completion marks the
    /// executed languages by asking it, so a kernel language missing from the table would
    /// never be offered and nothing else could see it.
    #[test]
    fn kernel_languages_are_offered() {
        let lang = "python";
        assert!(
            crate::render::executes_to_kernel(lang),
            "`{lang}` is expected to be a kernel language"
        );
        assert!(
            CELL_LANGUAGES.iter().any(|(n, _)| *n == lang),
            "kernel language `{lang}` is not offered to the editor"
        );
    }

    /// Every nested parent is itself an offered top-level key, so a retired block (`about:`,
    /// `prose-lint:`, both still offered a nested vocabulary on 2026-08-17 while the linter
    /// squiggled them) cannot keep one.
    #[test]
    fn every_nested_parent_is_an_offered_key() {
        let parents: Vec<&str> = nested_parents().collect();
        assert_eq!(parents, ["execute", "listing", "hero"]);
        for p in parents {
            assert!(
                KNOWN_KEYS.contains(&p),
                "nested parent `{p}` is not a known key"
            );
        }
    }

    /// Every closed front-matter value set holds only values that key's reader accepts, so
    /// completion cannot offer a value the page then ignores.
    #[test]
    fn every_offered_front_matter_value_is_read() {
        let terms = std::iter::once(KNOWN_KEYS)
            .chain(NESTED.iter().map(|(_, keys)| *keys))
            .flat_map(|keys| keys.0);
        for t in terms.filter(|t| t.values == ON_OFF) {
            for (v, _) in t.values {
                let yaml = serde_yaml::Value::String(v.to_string());
                assert!(
                    crate::frontmatter::value_bool(&yaml).is_some(),
                    "`{}: {v}` does not read as a boolean",
                    t.name
                );
            }
        }
        // `title-block-style: none` is the value that hides the title header.
        let emits = |fm: &str| {
            crate::frontmatter::FrontMatter::of(&format!("---\ntitle: T\n{fm}---\n"))
                .emits_title_block()
        };
        assert!(emits("") && !emits("title-block-style: none\n"));
        assert_eq!(
            frontmatter_values("title"),
            &[],
            "a free-text key has no value set"
        );
    }

    /// Render one fenced div and return its HTML with `data-block-id` stripped.
    ///
    /// Stripping is load-bearing, not tidiness: `build_container` derives the block id from
    /// `format!("div:{}", span.attrs)`, so **every** attribute change perturbs the id. Compare
    /// the raw HTML and the liveness gate below passes for an attribute nothing reads —
    /// a vacuous test that looks like a strong one.
    fn div_html(class: &str, attrs: &str) -> String {
        let src = format!("::: {{.{class}{attrs}}}\nBody.\n:::\n");
        let html: String = crate::render::render_document(&src)
            .blocks
            .iter()
            .map(|b| b.html.as_str())
            .collect();
        let needle = " data-block-id=\"";
        let mut out = String::new();
        let mut rest = html.as_str();
        while let Some(i) = rest.find(needle) {
            out.push_str(&rest[..i]);
            let after = &rest[i + needle.len()..];
            match after.find('"') {
                Some(j) => rest = &after[j + 1..],
                None => {
                    rest = "";
                    break;
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// **Every offered div attribute must actually do something on every class it is offered
    /// on.** This is what makes `DIV_ATTRIBUTES` authoritative rather than a wish list, the
    /// same role `math_vocab::every_command_renders` plays for math: an attribute the renderer
    /// ignores is a no-op the editor would be recommending, and the author would sit there
    /// wondering why `collapse="true"` did nothing to their lemma.
    ///
    /// It earned its place immediately — the first draft of this table gave `collapse` to
    /// every theorem kind, and this test showed only `proof` had a collapse branch (both are
    /// gone now, but the gate is what found it).
    #[test]
    fn every_div_attribute_is_live() {
        for a in DIV_ATTRIBUTES {
            let classes = a.classes();
            // An empty scope is `Generic`: a div with no feature class, where the dispatch
            // chain falls through to the generic arm.
            let targets = if classes.is_empty() {
                vec!["tali-probe-generic".to_string()]
            } else {
                classes
            };
            for class in targets {
                let plain = div_html(&class, "");
                let with = div_html(&class, &format!(" {}=\"{}\"", a.name, a.probe));
                assert_ne!(
                    plain, with,
                    "`{}=` is offered on `.{class}` but changes nothing there: \
                     the editor would be recommending a no-op",
                    a.name
                );
            }
        }
    }

    /// The negative direction, for the narrowings most easily got wrong. Without these
    /// the table could widen back to "every attribute on every div" and `every_div_attribute_is_live`
    /// would still pass — it only checks the pairs the table already claims.
    #[test]
    fn narrowed_div_attributes_are_no_ops_off_their_class() {
        for (class, attr, probe) in [
            // `layout-ncol` is offered on a plain div only: the callout arm is tested FIRST
            // in the dispatch chain, so it wins and the grid never fires.
            ("callout-note", "layout-ncol", "3"),
            // Callout attributes on a width escape: it falls through to the generic arm,
            // which reads neither.
            ("column-page", "collapse", "true"),
            ("column-page", "title", "T"),
        ] {
            assert_eq!(
                div_html(class, ""),
                div_html(class, &format!(" {attr}=\"{probe}\"")),
                "`{attr}=` is expected to be inert on `.{class}`; if this now works, \
                 widen DIV_ATTRIBUTES instead of deleting this case"
            );
        }
    }

    /// Every attribute names a real class. A scope pointing at a class the renderer does
    /// not dispatch on would be offered where it can never fire, and
    /// `every_div_attribute_is_live` would catch it only by the render diff — this says so
    /// directly.
    #[test]
    fn div_attribute_classes_are_real() {
        use crate::render::{CALLOUT_KINDS, DIV_FEATURE_CLASSES};
        for a in DIV_ATTRIBUTES {
            for class in a.classes() {
                let known = DIV_FEATURE_CLASSES.contains(&class.as_str())
                    || CALLOUT_KINDS
                        .names()
                        .iter()
                        .any(|k| class == format!("callout-{k}"));
                assert!(
                    known,
                    "`{}=` is offered on `.{class}`, which is not a class the renderer knows",
                    a.name
                );
            }
        }
    }
}
