//! Font loading, shaping and layout into positioned glyphs, with selections
//! into the source text, independent of how glyphs are drawn. Layout
//! leaves out paint and transforms, so those can animate without laying
//! text out again.
#![warn(missing_docs)]

mod family;
pub mod fonts;
mod paragraph;
#[cfg(debug_assertions)]
mod warn;

pub use family::FontFamily;
use kurbo::{Rect, Size};
pub use parley::FontStyle;
use parley::fontique::{
    Collection, CollectionOptions, FamilyId, SourceCache,
};
use parley::{
    FontContext, FontFamilyName, GenericFamily, LayoutContext,
    LineHeight, StyleProperty,
};
use peniko::Blob;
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
    /// The weight as fonts have it.
    fn in_range(self) -> f32 {
        self.0.clamp(1.0, 1000.0) as f32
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
    /// The font families to use, best first. After them come the font
    /// system's [own](FontSystem::set_family), then `system-ui` and
    /// `sans-serif`; the default names none.
    pub family: FontFamily,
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
            family: FontFamily::default(),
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

/// A font file, held once however many statics refer to it: not a `const`,
/// of which every crate using it would hold a copy, and not only in an
/// array, which would keep all the files for one.
macro_rules! font_file {
    ($data:ident, $file:literal) => {
        static $data: [u8; include_bytes!($file).len()] =
            *include_bytes!($file);
    };
}
font_file!(REGULAR, "../fonts/FiraSans-Regular.ttf");
font_file!(BOLD, "../fonts/FiraSans-Bold.ttf");
font_file!(ITALIC, "../fonts/FiraSans-Italic.ttf");
font_file!(BOLD_ITALIC, "../fonts/FiraSans-BoldItalic.ttf");

/// Fira Sans, the file of its regular style. A program holds only the
/// styles it uses.
pub static FIRA_SANS_REGULAR: &[u8] = &REGULAR;
/// Fira Sans, the file of its bold style.
pub static FIRA_SANS_BOLD: &[u8] = &BOLD;
/// Fira Sans, the file of its italic style.
pub static FIRA_SANS_ITALIC: &[u8] = &ITALIC;
/// Fira Sans, the file of its bold italic style.
pub static FIRA_SANS_BOLD_ITALIC: &[u8] = &BOLD_ITALIC;
/// Every style of Fira Sans, for [`FontSystem::bundled`].
pub static FIRA_SANS: [&[u8]; 4] =
    [&REGULAR, &BOLD, &ITALIC, &BOLD_ITALIC];

/// What text is set in when the families it names are missing, or lack a
/// letter: as browsers do.
const LAST_RESORTS: [GenericFamily; 2] =
    [GenericFamily::SystemUi, GenericFamily::SansSerif];

/// The fonts text is laid out with: the ones registered, and the system's
/// if it was made [with them](Self::with_system_fonts). It starts with
/// none, and text without any draws nothing. [`fonts::snapshot`] is one
/// with the application's.
///
/// ```
/// use scenery_text::{FIRA_SANS_REGULAR, FontSystem, LayoutStyle};
///
/// let mut fonts = FontSystem::new();
/// // As a program would its own, with `include_bytes!`.
/// fonts.register_font(FIRA_SANS_REGULAR);
/// let style = LayoutStyle {
///     family: "'Fira Sans', sans-serif".into(),
///     ..LayoutStyle::default()
/// };
/// assert!(fonts.layout("Hello".into(), &style).size.width > 0.0);
/// ```
pub struct FontSystem {
    fonts: FontContext,
    layouts: LayoutContext<()>,
    /// The files registered, and the first family in each.
    files: Vec<(Blob<u8>, FamilyId)>,
    /// What text is set in after the families it names.
    family: FontFamily,
    /// And after those.
    fallback: FontFamily,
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
            files: self.files.clone(),
            family: self.family.clone(),
            fallback: self.fallback.clone(),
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
        Self {
            fonts: FontContext {
                collection: Collection::new(CollectionOptions {
                    shared: false,
                    system_fonts: false,
                }),
                source_cache: SourceCache::default(),
            },
            layouts: LayoutContext::new(),
            files: Vec::new(),
            family: FontFamily::default(),
            fallback: FontFamily::default(),
            revision: 0,
        }
    }

    /// The fonts installed on this computer, by their names and as what
    /// `system-ui`, `monospace` and the like stand for. They also draw the
    /// letters and emoji other fonts lack.
    #[cfg(feature = "system-fonts")]
    #[must_use]
    pub fn with_system_fonts() -> Self {
        let mut fonts = Self::new();
        fonts.load_system_fonts();
        fonts
    }

    /// Adds the fonts installed on this computer, as
    /// [`with_system_fonts`](Self::with_system_fonts) has them.
    #[cfg(feature = "system-fonts")]
    pub fn load_system_fonts(&mut self) {
        self.fonts.collection.load_system_fonts();
        self.revision += 1;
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

    /// Adds the fonts in `bytes` (a font file's contents), to be named by
    /// their family. Returns false when it holds no readable fonts. Layouts
    /// made before are rebuilt on next use, since their key includes the
    /// [`revision`](Self::revision). A file it already has isn't added
    /// again.
    ///
    /// Without the system's fonts, the first registered also stands for
    /// `system-ui`, and so draws text whose own families are missing.
    pub fn register_font(
        &mut self,
        bytes: impl AsRef<[u8]> + Send + Sync + 'static,
    ) -> bool {
        let Some(first) = self.add(Blob::new(Arc::new(bytes))) else {
            return false;
        };
        if !self.has_last_resort() {
            self.fonts.collection.append_generic_families(
                GenericFamily::SystemUi,
                std::iter::once(first),
            );
            self.revision += 1;
        }
        true
    }

    /// Adds the fonts in `file`, unless it has them, and returns the first
    /// one's family; `None` if it holds no readable fonts.
    fn add(&mut self, file: Blob<u8>) -> Option<FamilyId> {
        if let Some(&(_, family)) = self
            .files
            .iter()
            .find(|(has, _)| has.data() == file.data())
        {
            return Some(family);
        }
        let added =
            self.fonts.collection.register_fonts(file.clone(), None);
        let &(family, _) = added.first()?;
        self.files.push((file, family));
        self.revision += 1;
        Some(family)
    }

    fn family_name(&mut self, family: FamilyId) -> Option<String> {
        self.fonts.collection.family_name(family).map(str::to_owned)
    }

    /// The family of `font`, if it is from a registered file.
    #[cfg(debug_assertions)]
    fn registered_family(
        &mut self,
        font: &FontData,
    ) -> Option<String> {
        let &(_, family) = self
            .files
            .iter()
            .find(|(file, _)| file.id() == font.data.id())?;
        self.family_name(family)
    }

    /// Sets the families text is set in when it names none, or none that
    /// has a letter.
    pub fn set_family(&mut self, family: impl Into<FontFamily>) {
        self.family = family.into();
        self.revision += 1;
    }

    /// Whether there are any fonts to draw text with.
    #[must_use]
    pub fn has_fonts(&mut self) -> bool {
        !self.files.is_empty() || self.has_last_resort()
    }

    /// Whether `system-ui` or `sans-serif` stands for a font.
    fn has_last_resort(&mut self) -> bool {
        LAST_RESORTS.into_iter().any(|generic| {
            self.fonts
                .collection
                .generic_families(generic)
                .next()
                .is_some()
        })
    }

    /// Changes when fonts are added or the default is set: whenever layouts
    /// may come out differently.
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
        let families: Vec<_> =
            [&style.family, &self.family, &self.fallback]
                .into_iter()
                .flat_map(|list| {
                    FontFamilyName::parse_css_list(list.as_str())
                        .map_while(Result::ok)
                })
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
            style.weight.in_range(),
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
        let paragraph = Paragraph::new(
            builder.build(source),
            source,
            style.align,
            style.wrap_width,
        );
        #[cfg(debug_assertions)]
        if !source.is_empty() {
            warn::check(self, style, &paragraph);
        }
        paragraph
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
