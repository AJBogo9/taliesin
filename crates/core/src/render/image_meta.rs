//! Intrinsic dimensions and loading hints for local raster images, and dimensions for the
//! PNGs an executed cell embeds as data URIs ([`size_embedded_pngs`]).
//!
//! **Why this is a post-emission pass and not part of the emitters.** Two places emit an
//! `<img>`: [`super::emit`]'s inline-image arm and [`super::figure`]'s `<figure>`. Neither is
//! reachable from a `base_dir` — they are free functions inside comrak's recursive AST walk,
//! and threading a path through `emit_node`/`emit_children` would touch every call site to
//! serve two of them. The orchestrator already establishes the alternative one line away
//! (`shift_heading_html`): transform a block's finished HTML before it becomes a [`Block`],
//! where `base_dir` is in scope. One pass then covers both emitters with the same shape the
//! build's own `local_refs` scanner uses.
//!
//! `data-block-id` is a content hash of the **source**, so rewriting emitted HTML here leaves
//! it stable; the block model, the diff and click-to-source are untouched.
//!
//! **Why `width`/`height` at all.** They reserve the image's box before its bytes arrive, so
//! the text below it does not jump when it loads. That is worth having in the *preview* too,
//! which is why it lives in core rather than in the build beside the AVIF transcode: the
//! preview must keep predicting the built page.

use std::path::Path;

/// Extensions whose intrinsic size we can read. Exactly the decoders enabled on the `image`
/// dependency, and no more: `.svg` has no reliable intrinsic pixel size, and `.avif` decoding
/// is deliberately absent because it would mean dav1d (C).
const RASTER_EXT: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// Rewrites `<img>` tags across a document's blocks, in document order.
///
/// Stateful because of the LCP rule below: "the first image" is a property of the document,
/// not of the block, so one annotator is threaded across the whole block walk.
pub(super) struct ImageAnnotator {
    seen_first: bool,
}

impl ImageAnnotator {
    pub(super) fn new() -> Self {
        Self { seen_first: false }
    }

    /// Annotate every qualifying local raster `<img>` in one block's `html`.
    ///
    /// Adds intrinsic `width`/`height` always. The **first** image in the document is left
    /// eager and marked `fetchpriority="high"`; every later one gets `loading="lazy"` and
    /// `decoding="async"`. Lazy-loading an above-the-fold image *delays* LCP rather than
    /// improving it, so a blanket `loading="lazy"` would be a regression dressed as an
    /// optimization.
    pub(super) fn annotate(&mut self, html: &str, base: &Path) -> String {
        splice_img_attrs(html, |tag| self.attrs_for(tag, base))
    }

    /// The attribute string to splice into `tag`, or `None` to leave it alone.
    fn attrs_for(&mut self, tag: &super::Tag<'_>, base: &Path) -> Option<String> {
        // An author-set `width=` owns the box; a second one would be ambiguous.
        if super::attr_value(tag, "width").is_some() {
            return None;
        }
        let src = super::attr_value(tag, "src")?;
        let (w, h) = intrinsic_size(&src, base)?;
        let hints = if self.seen_first {
            " loading=\"lazy\" decoding=\"async\""
        } else {
            // Eager, and hinted as the likely LCP element.
            " fetchpriority=\"high\""
        };
        self.seen_first = true;
        Some(format!(" width=\"{w}\" height=\"{h}\"{hints}"))
    }
}

/// `width`/`height` for each `data:image/png` `<img>` in an executed cell's output, read
/// from the PNG's own header.
///
/// An executed figure is a data URI, so [`ImageAnnotator`], which measures files, never
/// sees it. Its bytes are in the page, but the browser decodes them after the first
/// layout, and without a box the text below jumped when the figure appeared: a layout
/// shift of 0.188 on a phone, from the matplotlib figure of the Kruskal-Wallis post
/// (2026-11-13). The size stated is the PNG's pixel size, which is the size the browser
/// shows a data URI at anyway; `img { height: auto }` and `max-width: 100%` still scale
/// it down, so the attributes only fix the box's aspect ratio before the decode.
///
/// The executor runs this as it wraps a cell's output, not where the kernel makes it, so
/// an output replayed from `_freeze` is sized too and the cache format does not move. An
/// image that already states a `width` or `height` (`Image(width=)`'s metadata) keeps it.
pub fn size_embedded_pngs(html: &str) -> String {
    splice_img_attrs(html, |tag| {
        if super::attr_value(tag, "width").is_some() || super::attr_value(tag, "height").is_some() {
            return None;
        }
        let (w, h) = png_data_uri_size(&super::attr_value(tag, "src")?)?;
        Some(format!(" width=\"{w}\" height=\"{h}\""))
    })
}

/// Splice the attributes `extra` returns into each `<img>` in `html`, leaving every other
/// byte as it was. The one splice both passes share.
fn splice_img_attrs(
    html: &str,
    mut extra: impl FnMut(&super::Tag<'_>) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;
    for tag in super::tags(html) {
        if !tag.name.eq_ignore_ascii_case("img") {
            continue;
        }
        let Some(extra) = extra(&tag) else {
            continue;
        };
        // `tag.text` is `<` through the `>` that closes it. Split off any self-closing
        // slash so `<img … />` stays `… />`. Both the head and the slash are re-spaced
        // from scratch rather than preserved: the two emitters differ in their trailing
        // whitespace (figure.rs leaves one before `/>`, and an empty `{style}` used to
        // leave two), so splicing at the raw offset produced `alt="x"  width="1"` and
        // `"high"/>`.
        let inner = &tag.text[..tag.text.len() - 1];
        let (head, tail) = match inner.trim_end().strip_suffix('/') {
            Some(h) => (h.trim_end(), " /"),
            None => (inner.trim_end(), ""),
        };
        out.push_str(&html[cursor..tag.at]);
        out.push_str(head);
        out.push_str(&extra);
        out.push_str(tail);
        out.push('>');
        cursor = tag.at + tag.text.len();
    }
    out.push_str(&html[cursor..]);
    out
}

/// The pixel size a `data:image/png;base64,` URI states in its IHDR chunk, which a PNG
/// must open with: the 8-byte signature, the chunk's length and type, then width and
/// height as big-endian `u32`s. Those 24 bytes are the first 32 base64 characters, so
/// nothing past them is decoded.
fn png_data_uri_size(src: &str) -> Option<(u32, u32)> {
    let b64 = src.strip_prefix("data:image/png;base64,")?;
    png_size(&base64_decode(b64.get(..32)?.as_bytes())?)
}

/// Standard-alphabet base64 to bytes, four characters to three, with or without trailing
/// `=` padding; `None` on any other character. [`png_data_uri_size`] reads the first 32
/// characters of a URI with it, and a figure file is the whole payload
/// ([`super::figure_files`]).
pub(super) fn base64_decode(chars: &[u8]) -> Option<Vec<u8>> {
    let sextet = |c: u8| -> Option<u32> {
        Some(u32::from(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    };
    let trimmed = chars
        .strip_suffix(b"==")
        .or(chars.strip_suffix(b"="))
        .unwrap_or(chars);
    let mut out = Vec::with_capacity(trimmed.len() / 4 * 3 + 2);
    for group in trimmed.chunks(4) {
        // A lone trailing character carries under 8 bits: not a valid length.
        if group.len() == 1 {
            return None;
        }
        let n = group
            .iter()
            .try_fold(0u32, |n, &c| Some((n << 6) | sextet(c)?))?
            << (6 * (4 - group.len()));
        out.extend_from_slice(&n.to_be_bytes()[1..group.len()]);
    }
    Some(out)
}

/// Width and height from a PNG's own bytes: the IHDR chunk a PNG must open with. `None`
/// for anything else, or a zero side.
pub(super) fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
    let head = bytes.get(..24)?;
    if head[..8] != SIGNATURE || &head[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([head[16], head[17], head[18], head[19]]);
    let h = u32::from_be_bytes([head[20], head[21], head[22], head[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

/// Intrinsic pixel size of a local relative raster `src`, or `None` if it is not one we
/// handle or does not resolve to a readable image under `base`.
///
/// Skipped, each for its own reason: an absolute URL and a protocol-relative `//host/x` are
/// not ours; a `data:` URI is what an executed `{python}` figure is, and the executor
/// sizes it from its own header ([`size_embedded_pngs`]); a root-absolute `/x.png` has no
/// meaning relative to `base` (the build's asset scanner skips it for the same reason); a
/// non-raster extension has no intrinsic pixel size to state.
fn intrinsic_size(src: &str, base: &Path) -> Option<(u32, u32)> {
    use image::ImageDecoder;
    use image::metadata::Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    if src.is_empty() || src.starts_with('/') || src.contains("://") || src.starts_with("data:") {
        return None;
    }
    // The shared resolution step (`asset_fs_path`): a query or fragment is addressing, not
    // path, and `%XX` is decoded, so `my%20pic.png` is measured as the file the preview
    // serves for it rather than left without a box.
    let path = super::asset_fs_path(src);
    let ext = Path::new(&path)
        .extension()
        .and_then(|s| s.to_str())?
        .to_ascii_lowercase();
    if !RASTER_EXT.contains(&ext.as_str()) {
        return None;
    }
    // Header read only: no decode, measured in microseconds. The decoder is chosen from the
    // bytes, so a JPEG saved as `.png` is still measured, and the EXIF orientation is read
    // with the header: a phone photo stores its pixels sideways and asks to be shown rotated
    // a quarter turn (orientations 5 to 8), so the box the reader sees is the header's
    // transposed. Reserving the header's box was a 373 px layout shift on a portrait photo.
    let file = base.join(&path);
    crate::reads::probe(&file);
    let mut decoder = image::ImageReader::open(&file)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let (w, h) = decoder.dimensions();
    Some(match decoder.orientation() {
        Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) => (h, w),
        _ => (w, h),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    /// A real PNG of the given size, written under a per-test temp dir.
    fn fixture(dir: &Path, name: &str, w: u32, h: u32) {
        std::fs::create_dir_all(dir).unwrap();
        let buf = image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]));
        buf.save(dir.join(name)).unwrap();
    }

    #[test]
    fn intrinsic_dimensions_are_emitted_for_a_local_raster_image() {
        let d = TempDir::new();
        fixture(&d, "a.png", 640, 480);
        let got = ImageAnnotator::new().annotate(r#"<img src="a.png" alt="x" />"#, &d);
        assert!(
            got.contains(r#"width="640""#) && got.contains(r#"height="480""#),
            "expected intrinsic size in: {got}"
        );
        assert!(got.ends_with("/>"), "self-closing form must survive: {got}");
    }

    #[test]
    fn the_first_image_is_eager_and_later_ones_are_lazy() {
        // Lazy-loading the LCP image delays it. The first image in the DOCUMENT is the one
        // that must stay eager, which is why the annotator is threaded across blocks rather
        // than constructed per block.
        let d = TempDir::new();
        fixture(&d, "a.png", 64, 64);
        fixture(&d, "b.png", 64, 64);
        let mut ann = ImageAnnotator::new();
        let first = ann.annotate(r#"<img src="a.png" />"#, &d);
        let second = ann.annotate(r#"<img src="b.png" />"#, &d);
        assert!(
            first.contains(r#"fetchpriority="high""#) && !first.contains("loading="),
            "first image must stay eager: {first}"
        );
        assert!(
            second.contains(r#"loading="lazy""#) && second.contains(r#"decoding="async""#),
            "later images must be lazy: {second}"
        );
    }

    /// An `&` in a file name reaches the pass entity-encoded (`R&amp;D.png`), and the file on
    /// disk is `R&D.png`. Reading the encoded text as a path found nothing, so the image lost
    /// its box and the LCP hint moved on to the next image.
    #[test]
    fn an_ampersand_in_a_file_name_still_resolves() {
        let d = TempDir::new();
        fixture(&d, "R&D.png", 64, 32);
        let got = ImageAnnotator::new().annotate(r#"<img src="R&amp;D.png" alt="x" />"#, &d);
        assert_eq!(
            got,
            r#"<img src="R&amp;D.png" alt="x" width="64" height="32" fetchpriority="high" />"#
        );
    }

    #[test]
    fn remote_data_and_root_absolute_sources_are_left_alone() {
        let d = TempDir::new();
        for src in [
            "https://example.com/a.png",
            "//cdn.example.com/a.png",
            "data:image/png;base64,iVBORw0KG",
            "/a.png",
            "diagram.svg",
            "missing.png",
        ] {
            let html = format!("<img src=\"{src}\" />");
            assert_eq!(
                ImageAnnotator::new().annotate(&html, &d),
                html,
                "must not annotate {src}"
            );
        }
    }

    #[test]
    fn an_author_set_width_is_never_overridden() {
        let d = TempDir::new();
        fixture(&d, "a.png", 640, 480);
        let html = r#"<img src="a.png" width="50%" />"#;
        assert_eq!(ImageAnnotator::new().annotate(html, &d), html);
    }

    #[test]
    fn an_element_whose_name_merely_starts_with_img_is_not_an_img_tag() {
        // The first version of this test used `<svg><image href="a.png"/></svg>` and was
        // VACUOUS: SVG spells the attribute `href`, so the `src` lookup already returned None
        // and the test passed with the delimiter guard deleted. It has to be an element that
        // both starts with `img` AND carries a `src` — an image-comparison custom element is
        // the realistic one, and annotating it would inject a raster's pixel dimensions into
        // something that is not an <img>.
        let d = TempDir::new();
        fixture(&d, "a.png", 64, 64);
        for html in [
            r#"<img-compare src="a.png"></img-compare>"#,
            r#"<imgset src="a.png">"#,
            // SVG's own element, kept for the shape even though `href` alone would spare it.
            r#"<svg><image src="a.png" /></svg>"#,
        ] {
            assert_eq!(
                ImageAnnotator::new().annotate(html, &d),
                html,
                "annotated an element that is not an <img>: {html}"
            );
        }
        // The guard must not go too far the other way: these ARE img tags.
        for html in [r#"<img src="a.png">"#, r#"<img/>"#, "<img>"] {
            let got = ImageAnnotator::new().annotate(html, &d);
            if html.contains("src") {
                assert_ne!(got, html, "a real <img> must still be annotated: {html}");
            }
        }
    }

    #[test]
    fn surrounding_markup_and_multiple_images_survive_the_rewrite() {
        let d = TempDir::new();
        fixture(&d, "a.png", 10, 20);
        fixture(&d, "b.png", 30, 40);
        let got = ImageAnnotator::new().annotate(
            r#"<p>lead <img src="a.png" alt="one"> mid <img src="b.png" alt="two"> tail</p>"#,
            &d,
        );
        assert!(
            got.starts_with("<p>lead ") && got.ends_with(" tail</p>"),
            "{got}"
        );
        assert!(got.contains(r#"alt="one" width="10" height="20""#), "{got}");
        assert!(got.contains(r#"alt="two" width="30" height="40""#), "{got}");
    }

    #[test]
    fn the_rewritten_tag_is_exactly_shaped_not_merely_containing_the_attributes() {
        // Pinned as a whole tag, not by `contains`. The first version spliced at the raw
        // offset and emitted `alt="one"  width="10"` (two spaces, from an empty `{style}` in
        // figure.rs) and `fetchpriority="high"/>` (no space before the slash). Every
        // `contains`-style assertion in this file passed on that output.
        let d = TempDir::new();
        fixture(&d, "a.png", 10, 20);
        fixture(&d, "b.png", 30, 40);
        let mut ann = ImageAnnotator::new();
        assert_eq!(
            ann.annotate(r#"<img src="a.png" alt="one" />"#, &d),
            r#"<img src="a.png" alt="one" width="10" height="20" fetchpriority="high" />"#
        );
        // The non-self-closing spelling keeps its own shape.
        assert_eq!(
            ann.annotate(r#"<img src="b.png" alt="two">"#, &d),
            r#"<img src="b.png" alt="two" width="30" height="40" loading="lazy" decoding="async">"#
        );
    }

    #[test]
    fn a_query_string_does_not_hide_the_file() {
        let d = TempDir::new();
        fixture(&d, "a.png", 12, 34);
        let got = ImageAnnotator::new().annotate(r#"<img src="a.png?v=2" />"#, &d);
        assert!(got.contains(r#"width="12""#), "{got}");
    }

    /// `my%20pic.png` is the spelling VS Code inserts for `my pic.png`, and the preview, the
    /// gate and the copiers all decode it; the size read did not, so that image alone got
    /// no box reserved and the text below it jumped when it loaded.
    #[test]
    fn a_percent_encoded_src_still_reserves_its_box() {
        let d = TempDir::new();
        fixture(&d, "my pic.png", 64, 32);
        let got = ImageAnnotator::new().annotate(r#"<img src="my%20pic.png" />"#, &d);
        assert!(got.contains(r#"width="64" height="32""#), "{got}");
    }

    /// A JPEG from a phone stores its pixels sideways and an EXIF orientation that tells
    /// the browser to rotate them, so the image a reader sees is portrait while its header
    /// says landscape. The header's width/height reserved the transposed box (a 373 px
    /// layout shift in the audit). Orientations 5 to 8 swap the two. And the decoder is
    /// chosen from the bytes, so a JPEG saved as `.png` is still measured.
    #[test]
    fn an_exif_rotated_or_misnamed_image_reserves_the_box_the_reader_sees() {
        use image::ImageEncoder;
        let d = TempDir::new();
        let pixels = image::RgbImage::from_pixel(80, 60, image::Rgb([10, 20, 30]));
        let jpeg = |orientation: u16| {
            // A little-endian TIFF block with one IFD entry: 0x0112 Orientation, SHORT.
            let mut exif = vec![
                0x49, 0x49, 0x2A, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0,
            ];
            exif.extend_from_slice(&[0, 0]);
            exif.extend_from_slice(&orientation.to_le_bytes());
            exif.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
            let mut buf = Vec::new();
            let mut enc = image::codecs::jpeg::JpegEncoder::new(&mut buf);
            enc.set_exif_metadata(exif).unwrap();
            enc.write_image(&pixels, 80, 60, image::ExtendedColorType::Rgb8)
                .unwrap();
            buf
        };
        std::fs::write(d.join("upright.jpg"), jpeg(1)).unwrap();
        std::fs::write(d.join("phone.jpg"), jpeg(6)).unwrap();
        std::fs::write(d.join("misnamed.png"), jpeg(1)).unwrap();
        let size = |src: &str| ImageAnnotator::new().annotate(&format!("<img src=\"{src}\">"), &d);

        assert!(size("upright.jpg").contains(r#"width="80" height="60""#));
        assert!(
            size("phone.jpg").contains(r#"width="60" height="80""#),
            "orientation 6 is displayed rotated: {}",
            size("phone.jpg")
        );
        assert!(
            size("misnamed.png").contains(r#"width="80" height="60""#),
            "a JPEG named .png is measured from its bytes: {}",
            size("misnamed.png")
        );
    }

    /// A whole 3x2 PNG, as PIL writes one.
    const PNG_3X2: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAIAAAASFvFNAAAAFUlEQVR4nGM8ISfHwMDAwMDAxAADABMuAQhqwGVhAAAAAElFTkSuQmCC";
    /// The first 40 characters of an 800x300 one: the size is read from the header alone,
    /// and two-byte values that differ catch a width and height read the wrong way round.
    const PNG_800X300_HEAD: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAyAAAAEsCAIAAAC0";

    #[test]
    fn an_embedded_png_is_sized_from_its_own_header() {
        assert_eq!(png_data_uri_size(PNG_3X2), Some((3, 2)));
        assert_eq!(png_data_uri_size(PNG_800X300_HEAD), Some((800, 300)));
    }

    /// Both spellings an executed image arrives in, pinned as whole tags: the matplotlib
    /// pair from the kernel's theme hook, and `render_media`'s self-closing `<img … />`.
    #[test]
    fn both_executed_image_shapes_get_their_box_and_keep_their_shape() {
        let pair = format!(
            "<img class=\"tali-fig tali-fig-light\" alt=\"\" src=\"{PNG_3X2}\">\
             <img class=\"tali-fig tali-fig-dark\" alt=\"\" src=\"{PNG_800X300_HEAD}\">"
        );
        assert_eq!(
            size_embedded_pngs(&pair),
            format!(
                "<img class=\"tali-fig tali-fig-light\" alt=\"\" src=\"{PNG_3X2}\" \
                 width=\"3\" height=\"2\">\
                 <img class=\"tali-fig tali-fig-dark\" alt=\"\" src=\"{PNG_800X300_HEAD}\" \
                 width=\"800\" height=\"300\">"
            )
        );
        assert_eq!(
            size_embedded_pngs(&format!("<img alt=\"\" src=\"{PNG_3X2}\" />")),
            format!("<img alt=\"\" src=\"{PNG_3X2}\" width=\"3\" height=\"2\" />")
        );
    }

    #[test]
    fn an_embedded_image_the_pass_cannot_vouch_for_is_left_alone() {
        for html in [
            // `Image(width=, height=)` already sized it, at the size the author asked for.
            format!("<img alt=\"\" width=\"200\" height=\"120\" src=\"{PNG_3X2}\" />"),
            format!("<img alt=\"\" height=\"120\" src=\"{PNG_3X2}\" />"),
            // Not a PNG, a PNG cut short, and bytes that only claim to be one.
            "<img src=\"data:image/jpeg;base64,/9j/4AAQSkZJRgABAQAAAQABAAD\">".to_string(),
            "<img src=\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUg\">".to_string(),
            "<img src=\"data:image/png;base64,R0lGODlhAQABAIAAAAAAAP8AAAAAAAAAAAAAAAAAAAA\">"
                .to_string(),
            // A file is ImageAnnotator's to measure, and a printed tag is text.
            "<img src=\"plot.png\">".to_string(),
            format!("<pre>&lt;img src=\"{PNG_3X2}\"&gt;</pre>"),
        ] {
            assert_eq!(size_embedded_pngs(&html), html, "must not size: {html}");
        }
    }
}
