//! Prototypes of an editable text's storage, to choose one before it is
//! built: one string shaped whole, against a list of paragraphs each with
//! its own layout, with the first in the list or beside it. Both keep a
//! caret and an undo step that typing folds into, and answer an edit with
//! where the caret is drawn.
use std::ops::Range;
use std::sync::Arc;

use parley::editing::{Cursor, PlainEditor};
use parley::{
    Affinity, Alignment, AlignmentOptions, FontContext, FontFamily,
    Layout, LayoutContext, LineHeight, StyleProperty,
};
use scenery_text::{FontSystem, LayoutStyle, PreparedText};

/// The font size, in pixels.
pub const SIZE: f32 = 16.0;
/// Baseline spacing, as a multiple of the font size.
pub const LINE: f32 = 1.3;
/// A multi-line field's width, which its paragraphs wrap to.
pub const WIDTH: f32 = 400.0;

/// What goes in a short field: 22 letters.
pub const SHORT: &str = "Buy oat milk and bread";

/// `count` paragraphs of about 90 letters, two lines each at [`WIDTH`].
pub fn long(count: usize) -> String {
    let all: Vec<String> = (0..count)
        .map(|at| {
            format!(
                "Paragraph {at} says a little about what is planned \
                 for the day, and about who is doing it."
            )
        })
        .collect();
    all.join("\n")
}

/// The fonts and scratch space layouts are made with.
pub struct Fonts {
    pub fonts: FontContext,
    pub layouts: LayoutContext<()>,
}

impl Default for Fonts {
    fn default() -> Self {
        let mut fonts = FontContext::new();
        // Beside the crates, where `ab.sh` puts the harness.
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../crates/scenery_text/fonts/FiraSans-Regular.ttf"
        ));
        fonts.collection.register_fonts(bytes.to_vec().into(), None);
        Self {
            fonts,
            layouts: LayoutContext::new(),
        }
    }
}

/// Shapes `text` with the properties `FontSystem::layout` sets, and breaks
/// it to `width`.
pub fn shape(
    fonts: &mut Fonts,
    text: &str,
    width: Option<f32>,
) -> Layout<()> {
    let mut builder = fonts.layouts.ranged_builder(
        &mut fonts.fonts,
        text,
        1.0,
        false,
    );
    builder.push_default(FontFamily::named("Fira Sans"));
    builder.push_default(StyleProperty::FontSize(SIZE));
    builder.push_default(LineHeight::FontSizeRelative(LINE));
    let mut layout = builder.build(text);
    layout.break_all_lines(width);
    layout.align(Alignment::Left, AlignmentOptions::default());
    layout
}

/// The typing an undo takes back at once.
#[derive(Default)]
pub struct Step {
    at: usize,
    inserted: String,
}

/// What an undo needs of typing: folded into the last step if it goes on
/// from it.
#[derive(Default)]
pub struct History {
    done: Vec<Step>,
}

impl History {
    fn typed(&mut self, at: usize, text: &str) {
        match self.done.last_mut() {
            Some(step) if step.at + step.inserted.len() == at => {
                step.inserted.push_str(text);
            }
            _ => self.done.push(Step {
                at,
                inserted: text.to_owned(),
            }),
        }
    }
}

/// One paragraph, and its layout once it has one.
#[derive(Default)]
pub struct Paragraph {
    pub text: String,
    pub layout: Option<Layout<()>>,
}

impl Paragraph {
    fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            layout: None,
        }
    }
}

/// How the paragraphs are kept.
pub trait Paragraphs: Default {
    fn of(text: &str) -> Self;
    fn len(&self) -> usize;
    fn get(&self, at: usize) -> &Paragraph;
    fn get_mut(&mut self, at: usize) -> &mut Paragraph;
}

/// All in a list.
#[derive(Default)]
pub struct Listed(Vec<Paragraph>);

impl Paragraphs for Listed {
    fn of(text: &str) -> Self {
        // To size: collecting alone would leave room for four.
        let count = 1 + text.matches('\n').count();
        let mut all = Vec::with_capacity(count);
        all.extend(text.split('\n').map(Paragraph::new));
        Self(all)
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn get(&self, at: usize) -> &Paragraph {
        &self.0[at]
    }
    fn get_mut(&mut self, at: usize) -> &mut Paragraph {
        &mut self.0[at]
    }
}

/// The first beside a list of the rest, so one needs no list.
#[derive(Default)]
pub struct FirstInline {
    first: Paragraph,
    rest: Vec<Paragraph>,
}

impl Paragraphs for FirstInline {
    fn of(text: &str) -> Self {
        let mut all = text.split('\n').map(Paragraph::new);
        Self {
            first: all.next().unwrap(),
            rest: all.collect(),
        }
    }
    fn len(&self) -> usize {
        1 + self.rest.len()
    }
    fn get(&self, at: usize) -> &Paragraph {
        match at {
            0 => &self.first,
            _ => &self.rest[at - 1],
        }
    }
    fn get_mut(&mut self, at: usize) -> &mut Paragraph {
        match at {
            0 => &mut self.first,
            _ => &mut self.rest[at - 1],
        }
    }
}

/// An editable text kept as paragraphs.
#[derive(Default)]
pub struct Editor<P> {
    pub paragraphs: P,
    pub caret: usize,
    pub history: History,
    pub width: Option<f32>,
}

impl<P: Paragraphs> Editor<P> {
    pub fn new(text: &str, width: Option<f32>) -> Self {
        Self {
            paragraphs: P::of(text),
            caret: 0,
            history: History::default(),
            width,
        }
    }

    /// The paragraph `offset` is in, and where in it.
    fn position(&self, offset: usize) -> (usize, usize) {
        let mut start = 0;
        for at in 0..self.paragraphs.len() {
            let len = self.paragraphs.get(at).text.len();
            if offset <= start + len {
                return (at, offset - start);
            }
            start += len + 1;
        }
        panic!("past the end");
    }

    /// Types `text`, with no line break in it, and says which paragraphs
    /// it touched.
    pub fn insert(&mut self, text: &str) -> Range<usize> {
        let (at, offset) = self.position(self.caret);
        self.paragraphs.get_mut(at).text.insert_str(offset, text);
        self.history.typed(self.caret, text);
        self.caret += text.len();
        at..at + 1
    }

    /// Shapes `touched`, and finds the caret.
    pub fn lay_out(
        &mut self,
        fonts: &mut Fonts,
        touched: Range<usize>,
    ) -> parley::BoundingBox {
        for at in touched {
            let width = self.width;
            let paragraph = self.paragraphs.get_mut(at);
            paragraph.layout =
                Some(shape(fonts, &paragraph.text, width));
        }
        let (at, offset) = self.position(self.caret);
        let layout = self.paragraphs.get(at).layout.as_ref().unwrap();
        Cursor::from_byte_index(layout, offset, Affinity::Upstream)
            .geometry(layout, 1.0)
    }

    /// Shapes every paragraph.
    pub fn lay_out_all(&mut self, fonts: &mut Fonts) {
        self.lay_out(fonts, 0..self.paragraphs.len());
    }
}

/// parley's editor, in the same style.
pub fn plain(text: &str, width: Option<f32>) -> PlainEditor<()> {
    let mut editor = PlainEditor::new(SIZE);
    let styles = editor.edit_styles();
    styles.insert(FontFamily::named("Fira Sans").into());
    styles.insert(LineHeight::FontSizeRelative(LINE).into());
    editor.set_quantize(false);
    editor.set_width(width);
    editor.set_text(text);
    editor
}

/// What a `Text` node does: the whole string laid out by scenery_text.
pub fn whole(
    fonts: &mut FontSystem,
    text: &str,
    width: Option<f32>,
) -> PreparedText {
    fonts.layout(
        Arc::from(text),
        &LayoutStyle {
            size: f64::from(SIZE),
            line_height: f64::from(LINE),
            wrap_width: width.map_or(0.0, f64::from),
            ..LayoutStyle::default()
        },
    )
}
