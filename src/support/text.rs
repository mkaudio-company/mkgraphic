//! Font fallback, text shaping and glyph outlines, shared by all canvases.
//!
//! Parsing a font and shaping text with it takes much longer than anything
//! else that drawing a string needs, and user interfaces draw the same strings
//! in every frame. The results are therefore cached for the whole process.
//! They are independent of the font size.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::font::{Font, FontDatabase, FontStretch, FontStyle};

/// Number of shaped strings kept before the cache starts over.
const MAX_SHAPED: usize = 4096;

/// Number of glyph outlines kept before the cache starts over.
const MAX_OUTLINES: usize = 8192;

/// A glyph with its position, in units of the font size, relative to the start
/// of the text. As in fonts, y goes up.
#[derive(Debug, Clone, Copy)]
pub(super) struct Glyph {
    pub face: fontdb::ID,
    pub id: ttf_parser::GlyphId,
    pub x: f32,
    pub y: f32,
}

/// A shaped string, in units of the font size.
#[derive(Debug, Default)]
pub(super) struct ShapedText {
    pub glyphs: Vec<Glyph>,
    /// Width of the text, or `None` if no font could be read.
    pub width: Option<f32>,
}

/// Vertical metrics of a font face, in units of the font size.
#[derive(Debug, Clone, Copy)]
pub(super) struct FaceMetrics {
    pub ascent: f32,
    /// Extent below the baseline, positive.
    pub descent: f32,
    pub line_gap: f32,
}

#[derive(Default)]
struct Cache {
    /// Faces for characters, by primary face.
    faces: HashMap<(fontdb::ID, char), fontdb::ID>,
    shaped: HashMap<fontdb::ID, HashMap<Box<str>, Arc<ShapedText>>>,
    shaped_count: usize,
    outlines: HashMap<(fontdb::ID, u16), Option<Arc<tiny_skia::Path>>>,
    metrics: HashMap<fontdb::ID, Option<FaceMetrics>>,
    /// Primary faces of the fonts that [`text_width`] was called with.
    primary: HashMap<Option<Font>, Option<fontdb::ID>>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

fn to_fontdb_style(style: FontStyle) -> fontdb::Style {
    match style {
        FontStyle::Normal => fontdb::Style::Normal,
        FontStyle::Italic => fontdb::Style::Italic,
        FontStyle::Oblique => fontdb::Style::Oblique,
    }
}

fn to_fontdb_stretch(stretch: FontStretch) -> fontdb::Stretch {
    match stretch {
        FontStretch::UltraCondensed => fontdb::Stretch::UltraCondensed,
        FontStretch::ExtraCondensed => fontdb::Stretch::ExtraCondensed,
        FontStretch::Condensed => fontdb::Stretch::Condensed,
        FontStretch::SemiCondensed => fontdb::Stretch::SemiCondensed,
        FontStretch::Normal => fontdb::Stretch::Normal,
        FontStretch::SemiExpanded => fontdb::Stretch::SemiExpanded,
        FontStretch::Expanded => fontdb::Stretch::Expanded,
        FontStretch::ExtraExpanded => fontdb::Stretch::ExtraExpanded,
        FontStretch::UltraExpanded => fontdb::Stretch::UltraExpanded,
    }
}

/// Resolves the fontdb face matching `font`, falling back to generic
/// sans-serif at regular weight if none is given. This is the "primary" font
/// for a piece of text; any characters it doesn't cover (e.g.
/// Korean/Japanese/Chinese text with a Latin-only primary font) fall back
/// per-character - see [`resolve_face_for_char`].
pub(super) fn primary_face(font_db: &FontDatabase, font: Option<&Font>) -> Option<fontdb::ID> {
    let default = Font::default();
    let font = font.unwrap_or(&default);

    let family = match font.family() {
        f if f.eq_ignore_ascii_case("serif") => fontdb::Family::Serif,
        f if f.eq_ignore_ascii_case("monospace") => fontdb::Family::Monospace,
        f if f.eq_ignore_ascii_case("cursive") => fontdb::Family::Cursive,
        f if f.eq_ignore_ascii_case("fantasy") => fontdb::Family::Fantasy,
        f if f.eq_ignore_ascii_case("sans-serif") => fontdb::Family::SansSerif,
        f => fontdb::Family::Name(f),
    };

    font_db.inner().query(&fontdb::Query {
        families: &[family],
        weight: fontdb::Weight(font.weight().value()),
        stretch: to_fontdb_stretch(font.stretch()),
        style: to_fontdb_style(font.style()),
    })
}

/// Widely-installed fonts with broad non-Latin coverage (CJK, Hangul,
/// etc.), tried - in order - before falling back to a brute-force scan of
/// every font loaded on the system. Order only matters for tie-breaking
/// when more than one would work; whichever actually has the glyph wins.
const FALLBACK_FAMILIES: &[&str] = &[
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Noto Sans CJK JP",
    "Noto Sans CJK KR",
    "PingFang SC",
    "PingFang TC",
    "PingFang HK",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Apple SD Gothic Neo",
    "Malgun Gothic",
    "Microsoft YaHei",
    "Microsoft JhengHei",
    "SimSun",
    "Yu Gothic",
    "Meiryo",
    "Noto Sans",
    "Noto Sans Symbols",
    "Noto Sans Symbols2",
    "Arial Unicode MS",
];

/// Calls `f` with the parsed face, or returns `None` if it can't be read.
fn with_face<T>(
    font_db: &FontDatabase,
    face_id: fontdb::ID,
    f: impl FnOnce(&ttf_parser::Face) -> T,
) -> Option<T> {
    font_db
        .inner()
        .with_face_data(face_id, |data, index| {
            ttf_parser::Face::parse(data, index)
                .ok()
                .map(|face| f(&face))
        })
        .flatten()
}

/// True if `face_id` has a glyph for `ch` (i.e. isn't going to render as
/// `.notdef`/tofu).
fn face_has_glyph(font_db: &FontDatabase, face_id: fontdb::ID, ch: char) -> bool {
    with_face(font_db, face_id, |face| face.glyph_index(ch).is_some()).unwrap_or(false)
}

/// Resolves which font face to use for a single character: the primary
/// (requested/selected) font if it covers `ch`, otherwise the first one
/// that does, tried among a short list of broad-coverage candidates and
/// then every other loaded font as a last resort. Results are memoized
/// process-wide since the same characters (spaces, common CJK syllables/
/// ideographs, punctuation) recur constantly.
fn resolve_face_for_char(font_db: &FontDatabase, primary: fontdb::ID, ch: char) -> fontdb::ID {
    if let Some(&id) = cache().lock().unwrap().faces.get(&(primary, ch)) {
        return id;
    }

    let fallback_families = FALLBACK_FAMILIES.iter().filter_map(|family| {
        font_db.inner().query(&fontdb::Query {
            families: &[fontdb::Family::Name(family)],
            ..Default::default()
        })
    });
    let id = std::iter::once(primary)
        .chain(fallback_families)
        .chain(font_db.inner().faces().map(|face| face.id))
        .find(|&id| face_has_glyph(font_db, id, ch))
        // Nothing on the system has this glyph; fall back to the primary font
        // (renders `.notdef`, same as if no fallback logic existed at all).
        .unwrap_or(primary);
    cache().lock().unwrap().faces.insert((primary, ch), id);
    id
}

/// Splits `text` into maximal runs of consecutive characters that resolve
/// to the same font face, so mixed-script strings (e.g. English text with
/// a Korean word in it) render correctly even though no single font may
/// cover every character.
fn text_runs<'a>(
    font_db: &FontDatabase,
    primary: fontdb::ID,
    text: &'a str,
) -> Vec<(fontdb::ID, &'a str)> {
    let mut runs: Vec<(fontdb::ID, &str)> = Vec::new();
    let mut start = 0;
    for (i, ch) in text.char_indices() {
        let face_id = resolve_face_for_char(font_db, primary, ch);
        let end = i + ch.len_utf8();
        match runs.last_mut() {
            Some((id, run)) if *id == face_id => *run = &text[start..end],
            _ => {
                start = i;
                runs.push((face_id, &text[start..end]));
            }
        }
    }
    runs
}

fn shape_uncached(font_db: &FontDatabase, primary: fontdb::ID, text: &str) -> ShapedText {
    let mut shaped = ShapedText::default();
    for (face_id, run) in text_runs(font_db, primary, text) {
        font_db.inner().with_face_data(face_id, |data, index| {
            let Some(face) = rustybuzz::Face::from_slice(data, index) else {
                return;
            };
            let mut buffer = rustybuzz::UnicodeBuffer::new();
            buffer.push_str(run);
            let output = rustybuzz::shape(&face, &[], buffer);

            let scale = 1.0 / face.units_per_em() as f32;
            let mut x = shaped.width.unwrap_or(0.0);
            for (info, pos) in output.glyph_infos().iter().zip(output.glyph_positions()) {
                shaped.glyphs.push(Glyph {
                    face: face_id,
                    id: ttf_parser::GlyphId(info.glyph_id as u16),
                    x: x + pos.x_offset as f32 * scale,
                    y: pos.y_offset as f32 * scale,
                });
                x += pos.x_advance as f32 * scale;
            }
            shaped.width = Some(x);
        });
    }
    shaped
}

/// Shapes `text`, with the font `primary` as far as that covers it.
pub(super) fn shape(font_db: &FontDatabase, primary: fontdb::ID, text: &str) -> Arc<ShapedText> {
    let cached = |cache: &Cache| cache.shaped.get(&primary)?.get(text).cloned();
    if let Some(shaped) = cached(&cache().lock().unwrap()) {
        return shaped;
    }

    let shaped = Arc::new(shape_uncached(font_db, primary, text));
    let mut cache = cache().lock().unwrap();
    if cache.shaped_count >= MAX_SHAPED {
        cache.shaped.clear();
        cache.shaped_count = 0;
    }
    cache.shaped_count += 1;
    let texts = cache.shaped.entry(primary).or_default();
    texts.insert(text.into(), shaped.clone());
    shaped
}

/// Collects the outline of a glyph, scaled to a font size of one.
struct OutlineBuilder {
    path: tiny_skia::PathBuilder,
    scale: f32,
}

impl ttf_parser::OutlineBuilder for OutlineBuilder {
    // The canvas has y going down, unlike the font.
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(x * self.scale, -y * self.scale);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(x * self.scale, -y * self.scale);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let s = self.scale;
        self.path.quad_to(x1 * s, -y1 * s, x * s, -y * s);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let s = self.scale;
        self.path
            .cubic_to(x1 * s, -y1 * s, x2 * s, -y2 * s, x * s, -y * s);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

/// Returns the outline of a glyph for a font size of one, with y going down,
/// or `None` if there is nothing to draw.
pub(super) fn outline(font_db: &FontDatabase, glyph: &Glyph) -> Option<Arc<tiny_skia::Path>> {
    let key = (glyph.face, glyph.id.0);
    if let Some(path) = cache().lock().unwrap().outlines.get(&key) {
        return path.clone();
    }

    let path = with_face(font_db, glyph.face, |face| {
        let mut builder = OutlineBuilder {
            path: tiny_skia::PathBuilder::new(),
            scale: 1.0 / face.units_per_em() as f32,
        };
        face.outline_glyph(glyph.id, &mut builder)?;
        builder.path.finish().map(Arc::new)
    })
    .flatten();

    let mut cache = cache().lock().unwrap();
    if cache.outlines.len() >= MAX_OUTLINES {
        cache.outlines.clear();
    }
    cache.outlines.insert(key, path.clone());
    path
}

/// Returns the metrics of a face, or `None` if it can't be read.
pub(super) fn face_metrics(font_db: &FontDatabase, face_id: fontdb::ID) -> Option<FaceMetrics> {
    if let Some(&metrics) = cache().lock().unwrap().metrics.get(&face_id) {
        return metrics;
    }

    let metrics = with_face(font_db, face_id, |face| {
        let scale = 1.0 / face.units_per_em() as f32;
        FaceMetrics {
            ascent: face.ascender() as f32 * scale,
            // `ttf_parser`'s `descender()` is negative (below the
            // baseline).
            descent: -(face.descender() as f32) * scale,
            line_gap: face.line_gap() as f32 * scale,
        }
    });
    cache().lock().unwrap().metrics.insert(face_id, metrics);
    metrics
}

/// Returns the width of `text`, in the font of `font`, or in the default font
/// of a canvas. For elements that have to know their size without a canvas.
pub(crate) fn text_width(font: Option<&Font>, size: f32, text: &str) -> f32 {
    let font_db = FontDatabase::system();
    let cached = cache().lock().unwrap().primary.get(&font.cloned()).copied();
    let face = cached.unwrap_or_else(|| {
        let face = primary_face(font_db, font);
        let primary = &mut cache().lock().unwrap().primary;
        primary.insert(font.cloned(), face);
        face
    });
    face_text_width(face, text) * size
}

/// Returns the width of `text`, in units of the font size. Estimates it if
/// there is no font.
pub(super) fn face_text_width(face: Option<fontdb::ID>, text: &str) -> f32 {
    face.and_then(|face| shape(FontDatabase::system(), face, text).width)
        .filter(|&width| width != 0.0)
        .unwrap_or_else(|| text.chars().count() as f32 * 0.6)
}

/// Extent of the drawn shapes of a text above and below its baseline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Ink {
    pub above: f32,
    pub below: f32,
}

/// Returns how far the glyphs of `text` reach, in units of the font size, or
/// `None` if there is nothing to see. `below` is negative if all of the text
/// is above the baseline.
pub(super) fn ink(font_db: &FontDatabase, primary: fontdb::ID, text: &str) -> Option<Ink> {
    shape(font_db, primary, text)
        .glyphs
        .iter()
        .filter_map(|glyph| {
            let bounds = outline(font_db, glyph)?.bounds();
            Some(Ink {
                above: glyph.y - bounds.top(),
                below: bounds.bottom() - glyph.y,
            })
        })
        .reduce(|a, b| Ink {
            above: a.above.max(b.above),
            below: a.below.max(b.below),
        })
}

/// Returns the byte index of the character at `position`, or the length of the
/// text if it is not that long.
pub(crate) fn byte_index(text: &str, position: usize) -> usize {
    text.char_indices()
        .nth(position)
        .map_or(text.len(), |(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    // These assert actual glyph coverage on the *resolved* face, not just
    // that something painted - a missing glyph still renders a visible
    // `.notdef` tofu box, so "some pixels got painted" alone can't tell
    // real script support from silent tofu.
    fn check_coverage(ch: char) {
        let font_db = FontDatabase::system();
        // `None` on a system with no sans-serif font installed at all (e.g. a
        // bare-minimum container image) - a real, if unusual, environment that
        // tests should skip gracefully in rather than hard-panic over, since
        // it's not something this fix can control.
        let Some(primary) = primary_face(font_db, None) else {
            eprintln!("skipping: no sans-serif font installed on this system");
            return;
        };
        let resolved = resolve_face_for_char(font_db, primary, ch);
        assert!(
            face_has_glyph(font_db, resolved, ch),
            "resolved face has no real glyph for {ch:?} - would render as tofu"
        );
    }

    #[test]
    fn resolve_face_for_char_finds_real_korean_coverage() {
        check_coverage('안');
    }

    #[test]
    fn resolve_face_for_char_finds_real_japanese_coverage() {
        check_coverage('こ');
    }

    #[test]
    fn resolve_face_for_char_finds_real_chinese_coverage() {
        check_coverage('你');
    }

    #[test]
    fn fallback_faces_are_kept_apart_by_primary_font() {
        let font_db = FontDatabase::system();
        let sans = primary_face(font_db, None);
        let mono = primary_face(font_db, Some(&Font::monospace()));
        let (Some(sans), Some(mono)) = (sans, mono) else {
            eprintln!("skipping: fonts are missing on this system");
            return;
        };
        for primary in [sans, mono, sans] {
            assert_eq!(resolve_face_for_char(font_db, primary, 'x'), primary);
        }
    }

    #[test]
    fn runs_cover_the_text_in_order() {
        let font_db = FontDatabase::system();
        let Some(primary) = primary_face(font_db, None) else {
            eprintln!("skipping: no sans-serif font installed on this system");
            return;
        };
        let text = "Hello 안녕, こんにちは!";
        let runs = text_runs(font_db, primary, text);
        assert_eq!(runs.iter().map(|run| run.1).collect::<String>(), text);
        assert!(runs.windows(2).all(|pair| pair[0].0 != pair[1].0));
    }
}
