//! Font loading, shaping and layout into positioned glyphs, with selections
//! into the source text, independent of how glyphs are drawn. Layout
//! leaves out paint and transforms, so those can animate without laying
//! text out again.
#![warn(missing_docs)]

mod paragraph;

use kurbo::{Rect, Size};
pub use parley::FontStyle;
use parley::fontique::{Collection, CollectionOptions, SourceCache};
use parley::{
    FontContext, FontFamilyName, GenericFamily, LayoutContext,
    LineHeight, StyleProperty,
};
pub use peniko::FontData;
use std::{fmt, ops::Range, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

pub use paragraph::{
    Affinity, LetterLines, Paragraph, ParagraphGlyph, ParagraphRun,
    TextPosition,
};

/// Continuous weight; the resolved font determines its available range/faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontWeight(f64);
impl FontWeight {
    /// Regular text, 400.
    pub const NORMAL: Self = Self(400.0);
    /// Bold text, 700.
    pub const BOLD: Self = Self(700.0);
    /// A weight of `value`, usually 100 (thin) to 900 (black); layout
    /// clamps it to 1–1000.
    #[must_use]
    pub const fn new(value: f64) -> Self {
        Self(value)
    }
    /// The weight as a number.
    #[must_use]
    pub const fn value(self) -> f64 {
        self.0
    }
}
impl Default for FontWeight {
    fn default() -> Self {
        Self::NORMAL
    }
}
impl From<f64> for FontWeight {
    fn from(value: f64) -> Self {
        Self(value)
    }
}

/// Immutable selection into one exact source snapshot. Byte ranges are validated
/// at construction; after a content edit a selection is inactive until that
/// snapshot is restored, including on backward seeks. No stale offsets are used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRange {
    source: Arc<str>,
    range: Range<usize>,
}
/// Why a [`TextRange`] couldn't be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionError {
    /// The range runs backwards or doesn't start and end on character
    /// boundaries of the source.
    InvalidRange,
    /// The text to find is empty or doesn't occur that many times.
    MissingOccurrence,
}
impl fmt::Display for SelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidRange => "text range must be ordered and lie on UTF-8 boundaries",
            Self::MissingOccurrence => "requested text occurrence does not exist",
        })
    }
}
impl std::error::Error for SelectionError {}
impl TextRange {
    /// The bytes `range` of `source`.
    ///
    /// # Errors
    ///
    /// [`SelectionError::InvalidRange`] if `range` runs backwards or doesn't
    /// lie on character boundaries of `source`.
    pub fn new(
        source: impl Into<Arc<str>>,
        range: Range<usize>,
    ) -> Result<Self, SelectionError> {
        let source = source.into();
        if range.start > range.end
            || source.get(range.clone()).is_none()
        {
            return Err(SelectionError::InvalidRange);
        }
        Ok(Self { source, range })
    }

    /// The `occurrence`th (from 0) appearance of `needle` in `source`.
    ///
    /// # Errors
    ///
    /// [`SelectionError::MissingOccurrence`] if `needle` is empty or occurs
    /// fewer than `occurrence + 1` times.
    pub fn find(
        source: impl Into<Arc<str>>,
        needle: &str,
        occurrence: usize,
    ) -> Result<Self, SelectionError> {
        let source = source.into();
        if needle.is_empty() {
            return Err(SelectionError::MissingOccurrence);
        }
        let (start, matched) = source
            .match_indices(needle)
            .nth(occurrence)
            .ok_or(SelectionError::MissingOccurrence)?;
        let end = start + matched.len();
        Self::new(source, start..end)
    }
    /// Each user-perceived character of `source` (grapheme cluster),
    /// spaces included, in order: "é" and an emoji stay whole.
    pub fn letters(source: &Arc<str>) -> impl Iterator<Item = Self> {
        Self::letter_ranges(source).map(|range| Self {
            source: Arc::clone(source),
            range,
        })
    }

    /// Byte ranges of extended grapheme clusters, including whitespace.
    pub fn letter_ranges(
        source: &str,
    ) -> impl Iterator<Item = Range<usize>> + '_ {
        source
            .grapheme_indices(true)
            .map(|(at, s)| at..at + s.len())
    }

    /// Each word of `source`, by Unicode word boundaries, without the
    /// spaces and punctuation between them.
    pub fn words(source: &Arc<str>) -> impl Iterator<Item = Self> {
        Self::word_ranges(source).map(|range| Self {
            source: Arc::clone(source),
            range,
        })
    }

    /// Byte ranges of Unicode words, excluding intervening punctuation and spaces.
    pub fn word_ranges(
        source: &str,
    ) -> impl Iterator<Item = Range<usize>> + '_ {
        source
            .unicode_word_indices()
            .map(|(at, s)| at..at + s.len())
    }

    /// The text this range selects from.
    #[must_use]
    pub fn source(&self) -> &Arc<str> {
        &self.source
    }
    /// The selected bytes of [`source`](Self::source).
    #[must_use]
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }
    /// Whether this selects any of `range` in `source`; always false for
    /// another source, such as the text after an edit.
    #[must_use]
    pub fn overlaps(
        &self,
        source: &str,
        range: &Range<usize>,
    ) -> bool {
        self.source.as_ref() == source
            && self.range.start < range.end
            && range.start < self.range.end
    }
}

/// How the lines of a block line up with each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    /// Along the block's left edge.
    #[default]
    Left,
    /// Centred.
    Center,
    /// Along the block's right edge.
    Right,
}

/// Layout inputs only. Transform, fill, opacity and selection paint are absent.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutStyle {
    /// The font families to use, best first, as CSS's `font-family` lists
    /// them: names, and generic ones such as `system-ui` and `monospace`.
    /// Each letter is drawn with the first that has it, and `system-ui` and
    /// `sans-serif` are tried after them all.
    pub family: Arc<str>,
    /// Font size in layout units per em.
    pub size: f64,
    /// Font weight.
    pub weight: FontWeight,
    /// Upright or italic.
    pub style: FontStyle,
    /// Baseline spacing as a multiple of font size.
    pub line_height: f64,
    /// Extra space after each character, in layout units.
    pub letter_spacing: f64,
    /// Request equal-width digits (OpenType `tnum`) so changing numbers do not
    /// shift neighbouring glyphs. Fonts without `tnum` keep their default digits.
    pub tabular_numbers: bool,
    /// Zero means unconstrained width.
    pub wrap_width: f64,
    /// Whether to break a word too long for a line of its own, which
    /// otherwise reaches past the width.
    pub break_words: bool,
    /// How lines line up; the block's width is its longest line's.
    pub align: TextAlign,
}
impl Default for LayoutStyle {
    fn default() -> Self {
        Self {
            family: "system-ui".into(),
            size: 24.0,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
            line_height: 1.3,
            letter_spacing: 0.0,
            tabular_numbers: false,
            wrap_width: 0.0,
            break_words: false,
            align: TextAlign::Left,
        }
    }
}
impl LayoutStyle {
    /// Check numeric inputs before passing them to the font layout engine.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        [
            self.size,
            self.weight.value(),
            self.line_height,
            self.letter_spacing,
            self.wrap_width,
        ]
        .into_iter()
        .all(|value| (value as f32).is_finite())
            && self.size > 0.0
            && self.line_height > 0.0
            && self.wrap_width >= 0.0
    }
}
/// One positioned glyph, in layout coordinates (y down).
#[derive(Clone, Debug)]
pub struct Glyph {
    /// The glyph's ID in its run's font.
    pub id: u32,
    /// Where its origin is, horizontally.
    pub x: f32,
    /// Where its baseline is.
    pub y: f32,
    /// The source bytes it draws: a whole cluster, so a ligature's glyphs
    /// share their letters' range.
    pub source: Range<usize>,
    /// Its cluster's advance and line box (not an ink-tight bound).
    pub bounds: Rect,
}

/// Glyphs that share a font, size and variation.
#[derive(Clone, Debug)]
pub struct GlyphRun {
    /// The font the glyphs are from.
    pub font: FontData,
    /// The font size, in layout units per em.
    pub font_size: f32,
    /// The font's variation coordinates, normalised (empty for a font
    /// without variations).
    pub normalized_coords: Vec<i16>,
    /// The glyphs, in visual order.
    pub glyphs: Vec<Glyph>,
}

/// Laid-out text: positioned glyphs, ready for any renderer.
#[derive(Clone, Debug)]
pub struct PreparedText {
    /// The text that was laid out.
    pub source: Arc<str>,
    /// Its glyphs, run by run, line by line.
    pub runs: Vec<GlyphRun>,
    /// The size of the laid-out block.
    pub size: Size,
}
impl PreparedText {
    /// Advance/line boxes, in layout coordinates. A partial ligature selection
    /// includes its full cluster; this is not an ink-tight outline bound.
    #[must_use]
    pub fn selection_bounds(
        &self,
        selection: &TextRange,
    ) -> Option<Rect> {
        self.runs
            .iter()
            .flat_map(|r| &r.glyphs)
            .filter(|g| selection.overlaps(&self.source, &g.source))
            .map(|g| g.bounds)
            .reduce(|a, b| a.union(b))
    }
}

/// The regular, bold, italic and bold italic files of Fira Sans, to
/// [register](FontSystem::register_font) where text should look the same
/// on every computer. A program that doesn't use them doesn't hold them.
// Not a `const`, of which every crate using it would hold a copy.
pub static FIRA_SANS: [&[u8]; 4] = [
    include_bytes!("../fonts/FiraSans-Regular.ttf"),
    include_bytes!("../fonts/FiraSans-Bold.ttf"),
    include_bytes!("../fonts/FiraSans-Italic.ttf"),
    include_bytes!("../fonts/FiraSans-BoldItalic.ttf"),
];

/// What text is set in when the families it names are missing, or lack a
/// letter: as browsers do.
const LAST_RESORTS: [GenericFamily; 2] =
    [GenericFamily::SystemUi, GenericFamily::SansSerif];

/// The fonts text is laid out with: the ones registered, and the system's
/// if it was made [with them](Self::with_system_fonts). It starts with
/// none, and text without any draws nothing.
///
/// ```
/// use scenery_text::{FIRA_SANS, FontSystem, LayoutStyle};
///
/// let mut fonts = FontSystem::new();
/// // As a program would its own, with `include_bytes!`.
/// fonts.register_font(FIRA_SANS[0]);
/// let style = LayoutStyle {
///     family: "'Fira Sans', sans-serif".into(),
///     ..LayoutStyle::default()
/// };
/// assert!(fonts.layout("Hello".into(), &style).size.width > 0.0);
/// ```
pub struct FontSystem {
    fonts: FontContext,
    layouts: LayoutContext<()>,
    revision: u64,
}
impl fmt::Debug for FontSystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontSystem")
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

// The layout context is scratch space, so a clone starts its own.
impl Clone for FontSystem {
    fn clone(&self) -> Self {
        Self {
            fonts: self.fonts.clone(),
            layouts: LayoutContext::new(),
            revision: self.revision,
        }
    }
}

impl Default for FontSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl FontSystem {
    /// No fonts, until some are registered.
    #[must_use]
    pub fn new() -> Self {
        Self::with_options(CollectionOptions {
            shared: false,
            system_fonts: false,
        })
    }

    /// The fonts installed on this computer, by their names and as what
    /// `system-ui`, `monospace` and the like stand for. They also draw the
    /// letters and emoji other fonts lack.
    #[cfg(feature = "system-fonts")]
    #[must_use]
    pub fn with_system_fonts() -> Self {
        Self::with_options(CollectionOptions {
            shared: false,
            system_fonts: true,
        })
    }

    /// Only the fonts in `files`, each a font file's contents, such as
    /// [`FIRA_SANS`].
    ///
    /// # Panics
    ///
    /// If one holds no readable fonts.
    #[must_use]
    pub fn bundled(
        files: impl IntoIterator<Item = &'static [u8]>,
    ) -> Self {
        let mut system = Self::new();
        for (index, file) in files.into_iter().enumerate() {
            assert!(
                system.register_font(file),
                "font file {index} holds no readable fonts"
            );
        }
        system
    }

    fn with_options(options: CollectionOptions) -> Self {
        Self {
            fonts: FontContext {
                collection: Collection::new(options),
                source_cache: SourceCache::default(),
            },
            layouts: LayoutContext::new(),
            revision: 0,
        }
    }

    /// Adds the fonts in `bytes` (a font file's contents), to be named by
    /// their family. Returns false when it holds no readable fonts. Layouts
    /// made before are rebuilt on next use, since their key includes the
    /// [`revision`](Self::revision).
    ///
    /// Without the system's fonts, the first registered also stands for
    /// `system-ui`, and so draws text whose own families are missing.
    pub fn register_font(
        &mut self,
        bytes: impl AsRef<[u8]> + Send + Sync + 'static,
    ) -> bool {
        let added = self
            .fonts
            .collection
            .register_fonts(peniko::Blob::new(Arc::new(bytes)), None);
        let Some(&(first, _)) = added.first() else {
            return false;
        };
        if !self.has_last_resort() {
            self.fonts.collection.append_generic_families(
                GenericFamily::SystemUi,
                std::iter::once(first),
            );
        }
        self.revision += 1;
        true
    }

    /// Whether there's a font for text whose own families are missing:
    /// there is as soon as there are any fonts.
    fn has_last_resort(&mut self) -> bool {
        LAST_RESORTS.into_iter().any(|generic| {
            self.fonts
                .collection
                .generic_families(generic)
                .next()
                .is_some()
        })
    }

    /// How many times fonts were registered: changes whenever layouts may
    /// come out differently.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Shape and wrap text.
    ///
    /// Invalid numeric styles produce empty output; see `LayoutStyle::is_valid`.
    ///
    /// For text that is wrapped to several widths, edited or selected, keep
    /// a [`paragraph`](Self::paragraph) instead.
    pub fn layout(
        &mut self,
        source: Arc<str>,
        style: &LayoutStyle,
    ) -> PreparedText {
        self.paragraph(&source, style).prepared(source)
    }

    /// Shapes `source` and breaks it into lines, as
    /// [`layout`](Self::layout) does, but keeps what the shaper worked out.
    /// An invalid style gives a paragraph with no lines.
    pub fn paragraph(
        &mut self,
        source: &str,
        style: &LayoutStyle,
    ) -> Paragraph {
        // Animated numeric properties can cross invalid ranges. Do not pass
        // invalid sizes to the shaper; an invalid style produces no glyphs.
        if !style.is_valid() {
            return Paragraph::empty();
        }
        #[cfg(debug_assertions)]
        if !source.is_empty() && !self.has_last_resort() {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                eprintln!(
                    "text isn't drawn, as there are no fonts: \
                     register one, or use the system's"
                );
            });
        }
        let families: Vec<_> =
            FontFamilyName::parse_css_list(&style.family)
                .map_while(Result::ok)
                .chain(LAST_RESORTS.map(Into::into))
                .collect();
        let mut builder = self.layouts.ranged_builder(
            &mut self.fonts,
            source,
            1.0,
            false,
        );
        builder.push_default(parley::FontFamily::from(
            families.as_slice(),
        ));
        builder
            .push_default(StyleProperty::FontSize(style.size as f32));
        builder.push_default(parley::FontWeight::new(
            style.weight.value().clamp(1.0, 1000.0) as f32,
        ));
        builder.push_default(style.style);
        builder.push_default(LineHeight::FontSizeRelative(
            style.line_height as f32,
        ));
        builder.push_default(StyleProperty::LetterSpacing(
            style.letter_spacing as f32,
        ));
        if style.break_words {
            builder.push_default(StyleProperty::OverflowWrap(
                parley::OverflowWrap::BreakWord,
            ));
        }
        if style.tabular_numbers {
            const TABULAR: [parley::FontFeature; 1] =
                [parley::FontFeature {
                    tag: parley::setting::Tag::new(b"tnum"),
                    value: 1,
                }];
            builder.push_default(StyleProperty::FontFeatures(
                (&TABULAR).into(),
            ));
        }
        Paragraph::new(
            builder.build(source),
            source,
            style.align,
            style.wrap_width,
        )
    }
}

/// One cached layout per owning text object. Memory tracks live objects rather
/// than every string ever seen. Paint and transforms do not invalidate it.
#[derive(Clone, Debug, Default)]
pub struct LayoutCache {
    /// The layout and what it was made from; its source is the text's.
    prepared: Option<(PreparedText, LayoutStyle, u64)>,
    builds: usize,
}
impl LayoutCache {
    /// The layout of `source` in `style`, laid out again only if either, or
    /// the registered fonts, changed since the last call. Nothing is cloned
    /// unless it is laid out again.
    pub fn get(
        &mut self,
        fonts: &mut FontSystem,
        source: &Arc<str>,
        style: &LayoutStyle,
    ) -> &PreparedText {
        let current = self.prepared.as_ref().is_some_and(
            |(prepared, laid_out, revision)| {
                *revision == fonts.revision()
                    // The same `Arc` most of the time, so compare the
                    // pointer before the characters.
                    && (Arc::ptr_eq(&prepared.source, source)
                        || prepared.source == *source)
                    && laid_out == style
            },
        );
        if !current {
            self.prepared = Some((
                fonts.layout(Arc::clone(source), style),
                style.clone(),
                fonts.revision(),
            ));
            self.builds += 1;
        }
        &self.prepared.as_ref().expect("laid out above or before").0
    }

    /// How many times this cache laid text out: for tests that check it
    /// reuses layouts.
    #[must_use]
    pub fn builds(&self) -> usize {
        self.builds
    }
    /// The current layout, without performing another key comparison.
    #[must_use]
    pub fn prepared(&self) -> Option<&PreparedText> {
        self.prepared.as_ref().map(|(prepared, ..)| prepared)
    }
}
