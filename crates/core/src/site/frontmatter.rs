//! What discovery keeps of a page's front matter ([`FrontInfo`]: title, date, description,
//! image, categories, listings, draft), read from the one parse,
//! [`crate::frontmatter::FrontMatter`].

use super::*;

pub(crate) struct FrontInfo {
    pub(crate) title: Option<String>,
    pub(crate) date: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) image: Option<String>,
    /// Front-matter `image-alt`: alt text for the listing card image.
    pub(crate) image_alt: Option<String>,
    pub(crate) categories: Vec<String>,
    pub(crate) listings: Vec<ListingSpec>,
    /// `draft: true`: held out of the published view (`DraftMode::Exclude`: `build` and
    /// `--check-only`): no output, nav or listing entry, and the build reports
    /// it as "not published". The live preview (`DraftMode::Include`) keeps it, badged.
    pub(crate) draft: bool,
}

/// The fields discovery needs from the front matter of the page source `src`, which the
/// caller has read once (it reads the leading `# H1` from the same text). Tolerant: a
/// missing or malformed block just yields defaults. `label` (the page rel) locates any
/// warning (`warnings`) raised while parsing, e.g. a `listing:` with no `contents:`, at
/// the line of the page that wrote it. Only what discovery alone decides is reported here.
pub(crate) fn parse_front_matter(src: &str, label: &str, warnings: &mut Vec<Warning>) -> FrontInfo {
    let fm = crate::frontmatter::FrontMatter::of(src);
    // A warning about a top-level key of this page, at the line that key is written on.
    let at = |key: &str, message: String| {
        let mut w = Warning::new(message);
        w.file = Some(label.to_string());
        w.line = fm.key_line(key);
        w
    };
    let listings = parse_listings(fm.get("listing"), label, &mut |m| {
        warnings.push(at("listing", m))
    });
    let draft = draft_flag(fm.get("draft"), &mut |m| warnings.push(at("draft", m)));
    FrontInfo {
        title: fm.scalar("title"),
        date: fm.scalar("date"),
        description: fm.scalar("description"),
        image: fm.scalar("image"),
        image_alt: fm.scalar("image-alt"),
        categories: fm.list("categories"),
        listings,
        draft,
    }
}

/// The `draft:` flag. Also catches the YAML-1.1 words serde_yaml (which follows YAML 1.2)
/// reads as plain STRINGS (`yes`/`no`/`on`/`off`): without this, `draft: yes` is a string,
/// `as_bool()` is `None`, and the draft silently PUBLISHES. They are coerced with a warning
/// to use canonical `true`/`false`.
///
/// Any other value (`draft: 1`, `y`, `x`, a list) says the author meant *something*, and
/// the tool cannot tell what, so it fails SAFE: the page is held back as a draft and the
/// value is reported. It used to fall back to "not a draft", which published the page,
/// listed it and put it in the feed with no diagnostic. A null `draft:` is unset.
fn draft_flag(v: Option<&serde_yaml::Value>, warn: &mut dyn FnMut(String)) -> bool {
    let v = match v {
        None | Some(serde_yaml::Value::Null) => return false,
        Some(v) => v,
    };
    if let Some(b) = v.as_bool() {
        return b;
    }
    if let Some(s) = v.as_str()
        && let Some(b) = crate::frontmatter::yaml_bool_word(s)
    {
        warn(format!(
            "`draft: {s}` is a string in YAML 1.2, not a boolean \u{2014} use `draft: {b}`"
        ));
        return b;
    }
    let what = match scalar(Some(v)) {
        Some(s) => format!("`draft: {s}` is not a boolean"),
        None => "`draft:` holds a list or a mapping, not a boolean".to_string(),
    };
    warn(format!(
        "{what}, so the page is held back as a draft \u{2014} write `draft: true` or \
         `draft: false`"
    ));
    true
}

/// Parse a `listing:` value: a single map, or a sequence of maps. A map with
/// no `contents:` (nothing to list) is reported through `warn` instead of being silently
/// dropped; `label` (the page rel) names the page in the message.
pub(crate) fn parse_listings(
    v: Option<&serde_yaml::Value>,
    label: &str,
    warn: &mut dyn FnMut(String),
) -> Vec<ListingSpec> {
    let maps: Vec<&serde_yaml::Value> = match v {
        Some(serde_yaml::Value::Sequence(seq)) => seq.iter().collect(),
        Some(map @ serde_yaml::Value::Mapping(_)) => vec![map],
        _ => return Vec::new(),
    };
    let mut specs = Vec::new();
    for m in maps {
        match parse_listing_spec(m) {
            Some(spec) => specs.push(spec),
            // A `listing:` mapping that parsed to nothing lacks `contents:`, so it
            // renders no cards — warn rather than drop it silently.
            None if m.is_mapping() => warn(format!(
                "`{label}`: a `listing:` block has no `contents:` and was skipped (nothing to list)"
            )),
            None => {}
        }
    }
    specs
}

pub(crate) fn parse_listing_spec(v: &serde_yaml::Value) -> Option<ListingSpec> {
    // `contents` is what makes a listing renderable; without it there's nothing
    // to list (and we only support a single directory string for now).
    let contents = scalar(v.get("contents"))?;
    let max_items = v
        .get("max-items")
        .and_then(serde_yaml::Value::as_u64)
        .map(|n| n as usize);
    let ty = scalar(v.get("type"));
    Some(ListingSpec {
        id: scalar(v.get("id")),
        contents,
        with_image: ty.as_deref() == Some("list"),
        max_items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `type: grid` was CUT on 2026-09-24: its CSS went on 2026-08-15, after which it
    /// rendered exactly like `list` while the docs promised tiled cards. The parser must no
    /// longer read it, so a stale `grid` is the default text list, not a second spelling of
    /// `list`; only `list` shows the thumbnails.
    #[test]
    fn parse_listing_spec_no_longer_reads_type_grid() {
        let spec = |ty: &str| {
            let v: serde_yaml::Value =
                serde_yaml::from_str(&format!("contents: posts\ntype: {ty}\n")).unwrap();
            parse_listing_spec(&v).unwrap()
        };
        assert!(!spec("grid").with_image, "`type: grid` is no longer read");
        assert!(spec("list").with_image, "`type: list` keeps the thumbnails");
        assert!(!spec("default").with_image, "`default` stays text-only");
    }
}
