//! A site build's cell figures as files instead of inline `data:` images.
//!
//! The kernel emits a matplotlib figure as a light and a dark `<img>` pair, each carrying
//! its PNG as base64 (`crates/server/src/kernel.rs`). Every reader downloads both copies
//! inside the HTML. A built page's theme follows the device, so a `<picture>` with a dark
//! `<source>` picks the copy the stylesheet would have shown, and only a dark-mode reader
//! fetches the dark file. The preview and a single-file build keep the inline images: they
//! have no `_assets/` to write into.
//!
//! This is a pass over finished page HTML, read through [`super::tags`] and
//! [`super::attrs`] so a code sample that shows a `data:` image is never touched.

use super::image_meta::{base64_decode, png_size};
use super::{Tag, attrs, html_escape, tags};

const PNG_PREFIX: &str = "data:image/png;base64,";

/// The dark source applies on screen only, so a printed page takes the light copy, as a
/// built page prints light today.
const DARK_MEDIA: &str = "screen and (prefers-color-scheme: dark)";

/// Replace each cell figure in `html` that carries a PNG as a `data:` URI with a file.
///
/// `store(bytes, ext)` writes the file (once per content) and returns the href the page
/// links. A light/dark pair (`img.tali-fig-light` straight followed by `img.tali-fig-dark`)
/// becomes one `<picture>`; a lone `img.tali-fig` becomes a plain `<img>`. Both keep the
/// light image's other attributes (`alt`, `title`, `data-*`, a `width`/`height` already
/// stated) and gain the PNG's own `width`/`height` when absent, plus lazy loading on every figure but the first.
///
/// Anything else is left byte for byte: an image without the `tali-fig` class, a
/// non-PNG `data:` URI, a dark image without its light partner, a PNG that does not decode.
pub fn externalize_figures(html: &str, store: &mut dyn FnMut(&[u8], &str) -> String) -> String {
    let imgs: Vec<Tag<'_>> = tags(html)
        .filter(|t| t.name.eq_ignore_ascii_case("img"))
        .collect();
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;
    let mut i = 0;
    let mut placed = 0;
    while i < imgs.len() {
        let tag = &imgs[i];
        let Some(light) = Figure::read(tag) else {
            i += 1;
            continue;
        };
        let end = tag.at + tag.text.len();
        // The dark image must follow the light one with nothing but whitespace between.
        let dark = imgs.get(i + 1).and_then(|next| {
            let dark = Figure::read(next).filter(|d| d.theme == Theme::Dark)?;
            html.get(end..next.at)?
                .trim()
                .is_empty()
                .then_some((dark, next.at + next.text.len()))
        });
        // the first figure may sit in the first viewport: it loads at once, the rest lazily
        let lazy = placed > 0;
        let (replacement, spliced_to, consumed) = match (&light.theme, dark) {
            (Theme::Light, Some((dark, dark_end))) => {
                let img = light.img(store, lazy);
                // matplotlib's tight bbox differs per theme, so the dark file has its own box.
                // An author-stated size on the dark image wins, as it does on the light one.
                let stated = |n: &str| {
                    attrs(dark.tag)
                        .find(|a| a.name.eq_ignore_ascii_case(n))
                        .map(|a| html_escape(&a.value))
                };
                let (pw, ph) = png_size(&dark.bytes).unwrap_or_default();
                let dw = stated("width").unwrap_or_else(|| pw.to_string());
                let dh = stated("height").unwrap_or_else(|| ph.to_string());
                let source = format!(
                    "<source media=\"{DARK_MEDIA}\" srcset=\"{}\" width=\"{dw}\" height=\"{dh}\">",
                    store(&dark.bytes, "png")
                );
                (format!("<picture>{source}{img}</picture>"), dark_end, 2)
            }
            (Theme::Plain, _) => (light.img(store, lazy), end, 1),
            // A light or dark image alone has no partner for one plain `<img>` to stand for.
            _ => {
                i += 1;
                continue;
            }
        };
        out.push_str(&html[cursor..tag.at]);
        out.push_str(&replacement);
        cursor = spliced_to;
        placed += 1;
        i += consumed;
    }
    out.push_str(&html[cursor..]);
    out
}

#[derive(PartialEq)]
enum Theme {
    Light,
    Dark,
    Plain,
}

/// One `img.tali-fig` whose `src` is an inline PNG.
struct Figure<'a> {
    tag: &'a Tag<'a>,
    theme: Theme,
    bytes: Vec<u8>,
}

impl<'a> Figure<'a> {
    fn read(tag: &'a Tag<'a>) -> Option<Self> {
        let mut classes = String::new();
        let mut src = None;
        for a in attrs(tag) {
            if a.name.eq_ignore_ascii_case("class") {
                classes = a.value.to_string();
            } else if a.name.eq_ignore_ascii_case("src") {
                src = Some(a.value);
            }
        }
        let has = |c: &str| classes.split_whitespace().any(|t| t == c);
        if !has("tali-fig") {
            return None;
        }
        let theme = match (has("tali-fig-light"), has("tali-fig-dark")) {
            (true, false) => Theme::Light,
            (false, true) => Theme::Dark,
            (false, false) => Theme::Plain,
            (true, true) => return None,
        };
        let bytes = base64_decode(src?.strip_prefix(PNG_PREFIX)?.as_bytes())?;
        png_size(&bytes)?;
        Some(Self { tag, theme, bytes })
    }

    /// The `<img>` for this figure: its own attributes, the file as `src`.
    fn img(&self, store: &mut dyn FnMut(&[u8], &str) -> String, lazy: bool) -> String {
        let href = store(&self.bytes, "png");
        let mut img = format!("<img class=\"tali-fig\" src=\"{href}\"");
        let (mut has_w, mut has_h) = (false, false);
        for a in attrs(self.tag) {
            match a.name.to_ascii_lowercase().as_str() {
                "class" | "src" | "loading" | "decoding" => continue,
                "width" => has_w = true,
                "height" => has_h = true,
                _ => {}
            }
            img.push_str(&format!(" {}=\"{}\"", a.name, html_escape(&a.value)));
        }
        if !has_w && !has_h {
            // `read` checked the header, so the size is there.
            let (w, h) = png_size(&self.bytes).unwrap_or_default();
            img.push_str(&format!(" width=\"{w}\" height=\"{h}\""));
        }
        if lazy {
            img.push_str(" loading=\"lazy\"");
        }
        img.push_str(" decoding=\"async\">");
        img
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A PNG header plus padding: `png_size` reads the IHDR only.
    fn png(w: u32, h: u32, tag: u8) -> Vec<u8> {
        let mut b = vec![
            0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', 0, 0, 0, 13,
        ];
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&[tag; 7]);
        b
    }

    fn b64(bytes: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in bytes.chunks(3) {
            let n = (u32::from(c[0]) << 16)
                | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
                | u32::from(*c.get(2).unwrap_or(&0));
            for k in 0..=c.len() {
                s.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
            }
            s.push_str(&"=".repeat(3 - c.len()));
        }
        s
    }

    fn uri(bytes: &[u8]) -> String {
        format!("{PNG_PREFIX}{}", b64(bytes))
    }

    /// A store that keeps files by content, as the build's does.
    fn run(html: &str) -> (String, BTreeMap<String, Vec<u8>>, usize) {
        let mut files = BTreeMap::new();
        let mut calls = 0;
        let out = externalize_figures(html, &mut |bytes, ext| {
            calls += 1;
            let name = format!("fig.{:x}.{ext}", crate::hash::fnv1a_bytes(bytes));
            files.insert(name.clone(), bytes.to_vec());
            format!("_assets/{name}")
        });
        (out, files, calls)
    }

    fn pair(light: &[u8], dark: &[u8], extra: &str) -> String {
        format!(
            "<div class=\"tali-output\"><img class=\"tali-fig tali-fig-light\" alt=\"Plot\"{extra} \
             src=\"{}\"><img class=\"tali-fig tali-fig-dark\" alt=\"Plot\"{extra} src=\"{}\"></div>",
            uri(light),
            uri(dark)
        )
    }

    #[test]
    fn a_light_dark_pair_becomes_one_picture() {
        let (light, dark) = (png(600, 400, 1), png(592, 410, 2));
        let (out, files, _) = run(&pair(&light, &dark, ""));
        assert!(!out.contains("data:image"), "{out}");
        assert_eq!(files.len(), 2);
        let tags: Vec<_> = tags(&out).collect();
        let names: Vec<_> = tags.iter().map(|t| t.name).collect();
        assert_eq!(names, ["div", "picture", "source", "img"], "{out}");
        let get =
            |t: &Tag<'_>, n: &str| attrs(t).find(|a| a.name == n).map(|a| a.value.into_owned());
        let light_href = format!("_assets/fig.{:x}.png", crate::hash::fnv1a_bytes(&light));
        let dark_href = format!("_assets/fig.{:x}.png", crate::hash::fnv1a_bytes(&dark));
        assert_eq!(get(&tags[2], "srcset"), Some(dark_href));
        assert_eq!(get(&tags[2], "media").as_deref(), Some(DARK_MEDIA));
        assert_eq!(get(&tags[2], "width").as_deref(), Some("592"));
        assert_eq!(get(&tags[2], "height").as_deref(), Some("410"));
        let img = &tags[3];
        assert_eq!(get(img, "src"), Some(light_href));
        assert_eq!(get(img, "class").as_deref(), Some("tali-fig"));
        assert_eq!(get(img, "alt").as_deref(), Some("Plot"));
        assert_eq!(get(img, "width").as_deref(), Some("600"));
        assert_eq!(get(img, "height").as_deref(), Some("400"));
        assert_eq!(get(img, "loading"), None, "the first figure is not lazy");
        assert_eq!(get(img, "decoding").as_deref(), Some("async"));
        // the pair stays inside its own container
        assert!(out.ends_with("</picture></div>"), "{out}");
    }

    #[test]
    fn a_sized_pair_keeps_its_sizes_and_other_attributes() {
        let (light, dark) = (png(600, 400, 1), png(600, 400, 2));
        let (out, _, _) = run(&pair(
            &light,
            &dark,
            " title=\"T\" data-x=\"1\" width=\"300\" height=\"200\"",
        ));
        let img = tags(&out).find(|t| t.name == "img").unwrap();
        let get = |n: &str| {
            attrs(&img)
                .find(|a| a.name == n)
                .map(|a| a.value.into_owned())
        };
        assert_eq!(get("title").as_deref(), Some("T"));
        assert_eq!(get("data-x").as_deref(), Some("1"));
        assert_eq!(get("width").as_deref(), Some("300"));
        assert_eq!(get("height").as_deref(), Some("200"));
        let source = tags(&out).find(|t| t.name == "source").unwrap();
        let sget = |n: &str| {
            attrs(&source)
                .find(|a| a.name == n)
                .map(|a| a.value.into_owned())
        };
        assert_eq!(sget("width").as_deref(), Some("300"), "{out}");
        assert_eq!(sget("height").as_deref(), Some("200"));
        assert_eq!(out.matches("width=").count(), 2, "{out}");
    }

    #[test]
    fn a_lone_figure_becomes_a_plain_img() {
        let one = png(30, 20, 3);
        let html = format!(
            "<p><img class=\"tali-fig\" alt=\"\" src=\"{}\"></p>",
            uri(&one)
        );
        let (out, files, _) = run(&html);
        assert_eq!(files.len(), 1);
        assert!(!out.contains("<picture"), "{out}");
        let img = tags(&out).find(|t| t.name == "img").unwrap();
        let get = |n: &str| {
            attrs(&img)
                .find(|a| a.name == n)
                .map(|a| a.value.into_owned())
        };
        assert_eq!(get("width").as_deref(), Some("30"));
        assert_eq!(get("loading"), None, "the first figure is not lazy");
        assert_eq!(get("decoding").as_deref(), Some("async"));
        assert!(get("src").unwrap().starts_with("_assets/fig."));
    }

    #[test]
    fn every_figure_after_the_first_is_lazy() {
        let lone = format!(
            "<img class=\"tali-fig\" alt=\"\" src=\"{}\">",
            uri(&png(10, 10, 5))
        );
        let (out, _, _) = run(&format!(
            "{}{}{lone}",
            pair(&png(10, 10, 1), &png(10, 10, 2), ""),
            pair(&png(10, 10, 3), &png(10, 10, 4), ""),
        ));
        let loading: Vec<_> = tags(&out)
            .filter(|t| t.name == "img")
            .map(|t| {
                attrs(&t)
                    .find(|a| a.name == "loading")
                    .map(|a| a.value.into_owned())
            })
            .collect();
        assert_eq!(
            loading,
            [None, Some("lazy".to_string()), Some("lazy".to_string())],
            "{out}"
        );
    }

    #[test]
    fn a_data_uri_shown_as_text_is_left_alone() {
        let html = format!(
            "<pre><code>&lt;img class=\"tali-fig\" src=\"{}\"&gt;</code></pre>",
            uri(&png(3, 2, 0))
        );
        let (out, _, calls) = run(&html);
        assert_eq!(out, html);
        assert_eq!(calls, 0);
    }

    #[test]
    fn a_non_figure_data_uri_is_left_alone() {
        for html in [
            "<img src=\"data:image/svg+xml,%3Csvg%3E%3C/svg%3E\">".to_string(),
            format!("<img alt=\"x\" src=\"{}\">", uri(&png(3, 2, 0))),
            "<img class=\"tali-fig\" src=\"data:image/jpeg;base64,/9j/4AAQ\">".to_string(),
            "<img class=\"tali-fig\" src=\"data:image/png;base64,AAAA\">".to_string(),
            // a light image with no dark partner, and a dark one on its own
            format!(
                "<img class=\"tali-fig tali-fig-light\" src=\"{}\">",
                uri(&png(3, 2, 0))
            ),
            format!(
                "<img class=\"tali-fig tali-fig-dark\" src=\"{}\">",
                uri(&png(3, 2, 0))
            ),
        ] {
            let (out, _, calls) = run(&html);
            assert_eq!(out, html);
            assert_eq!(calls, 0, "{html}");
        }
    }

    #[test]
    fn identical_figures_are_stored_once() {
        let same = png(10, 10, 7);
        let (out, files, _) = run(&format!(
            "{}{}",
            pair(&same, &same, ""),
            pair(&same, &png(10, 10, 8), "")
        ));
        assert_eq!(files.len(), 2, "{files:?}");
        assert!(!out.contains("data:image"));
    }

    #[test]
    fn base64_decodes_every_padding_length() {
        for n in 0..9u8 {
            let bytes: Vec<u8> = (0..n)
                .map(|i| i.wrapping_mul(37).wrapping_add(200))
                .collect();
            assert_eq!(
                base64_decode(b64(&bytes).as_bytes()),
                Some(bytes),
                "{n} bytes"
            );
        }
        assert_eq!(base64_decode(b"A"), None);
        assert_eq!(base64_decode(b"AA!A"), None);
    }
}
