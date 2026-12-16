//! Prepare LaTeX equations once for drawing and selecting their parts.
#![warn(missing_docs)]

use kurbo::{BezPath, Rect};
use mathrax::{
    DiagnosticLevel, DisplayItem, FontFace, RenderOptions,
};
use peniko::{Blob, Color, FontData};
use std::{
    fmt,
    ops::Range,
    sync::{Arc, LazyLock},
};

const FONT: &[u8] = include_bytes!("../fonts/latinmodern-math.otf");

// A stable blob identity lets renderers reuse glyphs across equations.
static FONT_DATA: LazyLock<FontData> =
    LazyLock::new(|| FontData::new(Blob::new(Arc::new(FONT)), 0));
static FACE: LazyLock<Result<FontFace<'static>, mathrax::Error>> =
    LazyLock::new(|| FontFace::from_slice(FONT, 0));

/// The sizing and spacing conventions of an equation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathStyle {
    /// A standalone equation with full-size fractions and limits.
    Display,
    /// Compact spacing and scripts for a surrounding paragraph.
    Inline,
}

/// A positioned glyph in the equation's font.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// Font glyph index.
    pub id: u32,
    /// Ink bounds relative to the equation baseline.
    pub bounds: Rect,
    /// Horizontal origin from the left edge.
    pub x: f32,
    /// Baseline relative to the equation baseline, increasing downwards.
    pub y: f32,
}

/// Geometry in paint order, relative to the left end of the baseline.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    /// Adjacent glyphs with the same size and colour.
    Run {
        /// Layout units per em.
        size: f32,
        /// Each glyph contributes one primitive to the source map.
        glyphs: Vec<Glyph>,
    },
    /// A filled rectangle, for example a fraction rule.
    Rect(Rect),
    /// A filled outline, for example a cancellation mark.
    Path(Arc<BezPath>),
}

/// Geometry sharing one optional colour override.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Original colour if specified by LaTeX, otherwise use the object's fill.
    pub color: Option<Color>,
    /// Positioned drawing data.
    pub geometry: Geometry,
}

/// A visible expression, possibly containing other expressions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// UTF-8 bytes of the expression in the original input.
    pub source: Range<usize>,
    /// Paint order counting each glyph, rectangle and path separately.
    pub primitives: Range<usize>,
}

/// A typeset equation with metrics for embedding it in a paragraph.
#[derive(Debug)]
pub struct PreparedMath {
    /// Original LaTeX without math delimiters.
    pub source: Arc<str>,
    /// Font shared by every glyph in this equation.
    pub font: FontData,
    /// Advance along the baseline.
    pub width: f32,
    /// Distance above the baseline.
    pub ascent: f32,
    /// Distance below the baseline.
    pub descent: f32,
    /// Bounds of visible ink in baseline coordinates.
    pub ink: Rect,
    /// Geometry in paint order.
    pub items: Vec<Item>,
    /// Source mappings with children preceding enclosing expressions.
    pub parts: Vec<Part>,
}

impl PreparedMath {
    /// Finds the distinct primitive indices contained in a source selection.
    ///
    /// Select whole tokens. A range cutting through a token excludes it.
    /// Invalid byte ranges return an empty selection. Resolve selections
    /// during preparation so that sampling can reuse the indices.
    #[must_use]
    pub fn select(&self, range: Range<usize>) -> Vec<usize> {
        if self.source.get(range.clone()).is_none() {
            return Vec::new();
        }
        let mut indices = Vec::new();
        for part in &self.parts {
            if range.start <= part.source.start
                && part.source.end <= range.end
            {
                indices.extend(part.primitives.clone());
            }
        }
        indices.sort_unstable();
        indices.dedup();
        indices
    }
}

/// An equation that could not be prepared for rendering.
#[derive(Debug)]
pub struct MathError {
    /// Offending LaTeX bytes, if the typesetter identified them.
    pub source: Option<Range<usize>>,
    message: String,
}

impl MathError {
    fn new(message: impl ToString) -> Self {
        Self {
            source: None,
            message: message.to_string(),
        }
    }
}

impl fmt::Display for MathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for MathError {}

/// Typesets a complete LaTeX math expression with Latin Modern Math.
///
/// # Examples
///
/// ~~~
/// use scenery_math::{layout, MathStyle};
/// let eq = layout("a^2 + b^2 = c^2", 96.0, MathStyle::Display)?;
/// assert_eq!(eq.select(6..9), [3, 4]);
/// # Ok::<(), scenery_math::MathError>(())
/// ~~~
///
/// # Errors
///
/// Returns an error for sizes below one unit or non-finite sizes, invalid
/// LaTeX, unsupported commands, missing glyphs or invalid paint data.
pub fn layout(
    source: impl Into<Arc<str>>,
    size: f32,
    style: MathStyle,
) -> Result<PreparedMath, MathError> {
    // The layout engine clamps sizes below one. Avoid silently changing metrics.
    if !size.is_finite() || size < 1.0 {
        return Err(MathError::new(
            "math size must be finite and at least one",
        ));
    }
    let source = source.into();
    let options = RenderOptions {
        font_size: size,
        display_style: match style {
            MathStyle::Inline => mathrax::DisplayStyle::Inline,
            MathStyle::Display => mathrax::DisplayStyle::Display,
        },
        color: None,
    };
    let face = FACE.as_ref().map_err(MathError::new)?;
    let (list, parts) = mathrax::layout_latex(
        &source, face, &options,
    )
    .map_err(|e| {
        let mut error = MathError::new(&e);
        if let mathrax::Error::ParseError {
            span: Some(span), ..
        } = e
        {
            error.source = Some(span.start..span.end);
        }
        error
    })?;
    if let Some(d) = list
        .diagnostics
        .into_iter()
        .find(|d| d.level == DiagnosticLevel::Unsupported)
    {
        return Err(MathError {
            source: d.span.map(|s| s.start..s.end),
            message: d.message,
        });
    }
    let items = list
        .items
        .into_iter()
        .map(|item| convert(item, face))
        .collect::<Result<_, _>>()?;
    let parts = parts
        .into_iter()
        .map(|p| Part {
            source: p.span.start..p.span.end,
            primitives: p.primitives,
        })
        .collect();
    let b = list.ink_bounds;
    Ok(PreparedMath {
        source,
        font: FONT_DATA.clone(),
        width: list.metrics.advance_width,
        ascent: list.metrics.ascent,
        descent: list.metrics.descent,
        ink: Rect::new(
            b.min_x.into(),
            b.min_y.into(),
            b.max_x.into(),
            b.max_y.into(),
        ),
        items,
        parts,
    })
}

fn convert(
    item: DisplayItem,
    face: &FontFace<'_>,
) -> Result<Item, MathError> {
    let (geometry, color) = match item {
        DisplayItem::GlyphRun {
            font_size,
            glyphs,
            color,
            ..
        } => {
            let glyphs = glyphs
                .into_iter()
                .map(|g| Glyph {
                    id: g.glyph_id.into(),
                    bounds: {
                        let m = face.glyph_metrics(
                            ttf_parser::GlyphId(g.glyph_id),
                            font_size,
                        );
                        Rect::new(
                            (g.x + m.x_min).into(),
                            (g.y - m.ascent).into(),
                            (g.x + m.x_max).into(),
                            (g.y + m.descent).into(),
                        )
                    },
                    x: g.x,
                    y: g.y,
                })
                .collect();
            (
                Geometry::Run {
                    size: font_size,
                    glyphs,
                },
                color,
            )
        }
        DisplayItem::Rect {
            x,
            y,
            width,
            height,
            color,
        } => (
            Geometry::Rect(Rect::new(
                x.into(),
                y.into(),
                (x + width).into(),
                (y + height).into(),
            )),
            color,
        ),
        DisplayItem::Path { d, color } => {
            let path =
                BezPath::from_svg(&d).map_err(MathError::new)?;
            (Geometry::Path(Arc::new(path)), color)
        }
    };
    let color = color
        .map(|s| {
            peniko::color::parse_color(&s).map(|c| c.to_alpha_color())
        })
        .transpose()
        .map_err(MathError::new)?;
    Ok(Item { geometry, color })
}
