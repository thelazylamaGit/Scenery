//! [`Text`]: text objects, with real font shaping, and selections of their
//! parts to animate on their own.
use super::{
    Color, FontStyle, FontWeight, Handle, Model2d, Node2d, Object,
    SelectionError, Spawn, TextAlign, TextRange,
};
use crate::{
    Animate, Animation, CompileContext, DeferredTarget, Input,
    ResolveTarget, World, WorldObject,
};
use motiongfx::prelude::Interpolation;
use std::{
    collections::HashMap, ops::Range, panic::Location, sync::Arc,
};

type TextKind = scenery_2d::Text;

impl Interpolation<super::CanvasInterp> for FontWeight {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let (a, b) = (a.value(), b.value());
        Self::new(a + (b - a) * f64::from(t))
    }
}

/// A block of text, its top at its position and its side set by its
/// alignment. Create one with [`Text::new`]. The font defaults to the
/// embedded Fira Sans; share settings between texts with a [`TextStyle`].
/// In the world it is a [`scenery_2d::Text`].
#[derive(Debug)]
pub enum Text {}

impl Node2d for Text {
    type Kind = TextKind;
}

impl Text {
    /// White 24-unit text showing `content` (fixed, or a source to follow).
    pub fn new<M: Model2d>(
        content: impl Into<Input<M, Arc<str>>>,
    ) -> Object<Self, M> {
        Spawn::<Self>::object(TextKind::new("")).content(content)
    }
}

impl<M: 'static> From<f64> for Input<M, FontWeight> {
    fn from(value: f64) -> Self {
        Self::Fixed(value.into())
    }
}

super::fields::properties!(Text {
    impl Fillable;
    impl Strokable;

    #[discrete]
    content: Arc<str>,
    font_size: f64 => layout.size,
    #[discrete]
    font_family: Arc<str> => layout.family,
    font_weight: FontWeight => layout.weight,
    #[discrete]
    font_style: FontStyle => layout.style,
    line_height: f64 => layout.line_height,
    letter_spacing: f64 => layout.letter_spacing,
    #[discrete]
    tabular_numbers: bool => layout.tabular_numbers,
    wrap_width: f64 => layout.wrap_width,
    #[discrete]
    align: TextAlign => layout.align,
});

super::style::partial_style!(Text, TextStyle;
    font_size: f64, fill: Color, opacity: f64, align: TextAlign,
    font_family: Arc<str>, font_weight: FontWeight, font_style: FontStyle,
    line_height: f64, letter_spacing: f64, tabular_numbers: bool,
    wrap_width: f64,
);

impl Handle<Text> {
    /// Change the text instantly.
    #[track_caller]
    pub fn set_content<M: Model2d>(
        self,
        content: impl Into<Arc<str>>,
    ) -> Animation<M> {
        self.content().set(content)
    }
}

// Moving, fading and colouring the selection like an object.
super::node::transformable!(ref [] TextSelectionHandle);
impl<M: Model2d> super::Fillable<M> for TextSelectionHandle {
    type Fill = DeferredTarget<Self, selection_fields::fill::Marker>;
    fn fill(&self) -> Self::Fill {
        Self::fill(self)
    }
}

/// Identifies one selected part of a text.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct SelectionId {
    text: scenery_2d::Id<TextKind>,
    index: usize,
}

impl SelectionId {
    /// The text it selects part of.
    pub fn text(self) -> scenery_2d::Id<TextKind> {
        self.text
    }
    /// Its index among the text's
    /// [`selections`](scenery_2d::Text::selections).
    pub fn index(self) -> usize {
        self.index
    }
}

/// The paint of one selected part of a text.
pub type TextSelection = scenery_2d::Selection;

// Only writing the colour materialises an override. Accessing the
// selection's transform or opacity must leave the underlying paint alone.
impl<M: Model2d> WorldObject<SelectionId, M> for Color {
    fn get(world: &World<M>, id: SelectionId) -> Option<&Self> {
        world
            .model()
            .canvas()
            .get(id.text)?
            .selection_fill(id.index)
    }

    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: SelectionId,
    ) -> Option<&mut Self> {
        let text = world.model_mut().canvas_mut().get_mut(id.text)?;
        let base = text.fill;
        (id.index < text.selections().len()).then(|| {
            text.selection_mut(id.index).fill.get_or_insert(base)
        })
    }
}

impl TextSelectionHandle {
    /// Override the selected colour independently of the surrounding text.
    pub fn fill(
        &self,
    ) -> DeferredTarget<Self, selection_fields::fill::Marker> {
        DeferredTarget::new(self.clone())
    }
}

impl<M: Model2d> WorldObject<SelectionId, M> for TextSelection {
    fn get(world: &World<M>, id: SelectionId) -> Option<&Self> {
        world
            .model()
            .canvas()
            .get(id.text)?
            .selections()
            .get(id.index)
    }
    fn get_mut(
        world: &mut World<M>,
        id: SelectionId,
    ) -> Option<&mut Self> {
        let text = world.model_mut().canvas_mut().get_mut(id.text)?;
        (id.index < text.selections().len())
            .then(|| text.selection_mut(id.index))
    }
}

// Declares each selection field once: its marker in `selection_fields`
// and its `TextSelectionHandle` accessor, documented by the entry's doc
// comment.
macro_rules! selection_fields {
    ($($(#[$doc:meta])* $name:ident: $value:ty => ($($path:tt)+);)*) => {
        /// The animatable fields of [`TextSelection`]s.
        pub mod selection_fields {
            use super::{Color, TextSelection};
            crate::canvas::node::markers!(Color; fill: Color => new(Color););
            use kurbo::Point;
            crate::canvas::node::markers!(TextSelection;
                $($name: $value => new(TextSelection.$($path)+);)*);
        }
        impl TextSelectionHandle {
            $(
                $(#[$doc])*
                pub fn $name(
                    &self,
                ) -> DeferredTarget<Self, selection_fields::$name::Marker> {
                    DeferredTarget::new(self.clone())
                }
            )*
        }
    };
}

selection_fields! {
    /// The selection's opacity, multiplied by the text's own.
    opacity: f64 => (opacity);
    /// How far the selection is moved from where layout put it, in the
    /// text's space (y up); it starts at zero.
    position: Point => (transform.position);
    /// The x of [`position`](Self::position).
    position_x: f64 => (transform.position.x);
    /// The y of [`position`](Self::position), up.
    position_y: f64 => (transform.position.y);
    /// The selection's scale about its own centre; it starts at 1.
    scale: f64 => (transform.scale);
    /// The selection's rotation about its own centre, in radians
    /// counterclockwise; it starts at 0.
    rotation: f64 => (transform.rotation);
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Selector {
    #[cfg(feature = "math")]
    Part(usize),
    Literal {
        needle: Arc<str>,
        occurrence: usize,
    },
    Range(Range<usize>),
}

impl Selector {
    fn resolve(
        &self,
        text: &TextKind,
    ) -> Result<TextRange, SelectionError> {
        let source = text.content.clone();
        match self {
            Self::Literal { needle, occurrence } => {
                #[cfg(feature = "math")]
                if let Some(m) = &text.math {
                    let range = m
                        .occurrences(needle)
                        .nth(*occurrence)
                        .ok_or(SelectionError::MissingOccurrence)?;
                    return TextRange::new(source, range);
                }
                TextRange::find(source, needle, *occurrence)
            }
            #[cfg(feature = "math")]
            Self::Part(i) => {
                let range = text
                    .math
                    .as_ref()
                    .and_then(|m| m.part(*i))
                    .ok_or(SelectionError::MissingOccurrence)?;
                TextRange::new(source, range)
            }
            Self::Range(range) => {
                TextRange::new(source, range.clone())
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Query {
    text: scenery_2d::Id<TextKind>,
    selector: Selector,
}

/// Each query resolved while compiling.
#[derive(Default)]
struct Selections(HashMap<Query, SelectionId>);

/// Part of a text to animate, from `text.select(..)`. The text is searched
/// when the scene compiles, and only if an animation uses the selection;
/// `compile` reports a selection that isn't found, with its line.
#[derive(Clone, Debug)]
pub struct TextSelectionHandle {
    query: Query,
    location: &'static Location<'static>,
}

impl<T: Node2d<Kind = TextKind>> Handle<T> {
    /// The first occurrence of `needle` in the text's starting content.
    #[track_caller]
    pub fn select(self, needle: &str) -> TextSelectionHandle {
        self.select_nth(needle, 0)
    }
    /// The `occurrence`-th (from 0) occurrence of `needle`. Selections of
    /// the same characters share one colour and opacity.
    #[track_caller]
    pub fn select_nth(
        self,
        needle: &str,
        occurrence: usize,
    ) -> TextSelectionHandle {
        self.selection(Selector::Literal {
            needle: needle.into(),
            occurrence,
        })
    }
    /// A byte range of the content; it must fall on character boundaries.
    #[track_caller]
    pub fn select_range(
        self,
        range: Range<usize>,
    ) -> TextSelectionHandle {
        self.selection(Selector::Range(range))
    }
}
#[cfg(feature = "math")]
impl Handle<super::Math> {
    /// Select an explicit group by its zero-based index.
    #[track_caller]
    pub fn part(self, index: usize) -> TextSelectionHandle {
        self.selection(Selector::Part(index))
    }
}
/// Text that returns selections alongside its handle when inserted.
/// Finish styling before calling [`Object::with_letters`] or [`Object::with_words`].
#[must_use = "add the text to a scene to get its selections"]
pub struct SplitText<
    M: Model2d,
    const LETTERS_FIRST: bool,
    const BOTH: bool = false,
>(Object<Text, M>);

impl<M: Model2d, const L: bool, const B: bool> Clone
    for SplitText<M, L, B>
{
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<M: Model2d, const L: bool, const B: bool> std::fmt::Debug
    for SplitText<M, L, B>
{
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_tuple("SplitText").field(&self.0).finish()
    }
}

impl<M: Model2d> Object<Text, M> {
    /// Return the text handle and its non-whitespace grapheme clusters.
    /// Request both splits to receive them in call order.
    ///
    /// # Panics
    ///
    /// If the text content is bound to a source.
    ///
    /// # Examples
    ///
    /// ```
    /// use scenery_motiongfx::canvas::prelude::*;
    /// let mut scene = Scene::new();
    /// let (title, letters, words) = scene.add(
    ///     Text::new("Hi you").with_letters().with_words(),
    /// );
    /// assert_eq!(letters.len(), 5);
    /// scene.compile([words[1].fade_in(), letters[0].shift_y(10.)]);
    /// ```
    #[track_caller]
    pub fn with_letters(self) -> SplitText<M, true> {
        self.split()
    }

    /// Return the text handle and its Unicode words, excluding spaces
    /// and punctuation between words. See [`Self::with_letters`].
    ///
    /// # Panics
    ///
    /// If the text content is bound to a source.
    #[track_caller]
    pub fn with_words(self) -> SplitText<M, false> {
        self.split()
    }

    #[track_caller]
    fn split<const L: bool>(self) -> SplitText<M, L> {
        assert!(
            !self.is_bound(motiongfx::path!(
                Spawn::<Text>.kind.content
            )),
            "splitting text requires fixed content"
        );
        SplitText(self)
    }
}

impl<M: Model2d> SplitText<M, true> {
    /// Also return words after the letters.
    pub fn with_words(self) -> SplitText<M, true, true> {
        SplitText(self.0)
    }
}

impl<M: Model2d> SplitText<M, false> {
    /// Also return letters after the words.
    pub fn with_letters(self) -> SplitText<M, false, true> {
        SplitText(self.0)
    }
}

type Parts = Box<[TextSelectionHandle]>;

impl Handle<Text> {
    fn parts(
        self,
        source: &str,
        letters: bool,
        location: &'static Location<'static>,
    ) -> Parts {
        let select = |range| TextSelectionHandle {
            query: Query {
                text: self.id,
                selector: Selector::Range(range),
            },
            location,
        };
        if letters && source.is_ascii() {
            // CRLF is the only multi-byte ASCII grapheme. Both bytes
            // are skipped, just like the whitespace cluster below.
            source
                .bytes()
                .enumerate()
                .filter(|&(_, byte)| {
                    !char::from(byte).is_whitespace()
                })
                .map(|(index, _)| select(index..index + 1))
                .collect()
        } else if letters {
            TextRange::letter_ranges(source)
                .filter(|r| {
                    !source[r.clone()].trim_start().is_empty()
                })
                .map(select)
                .collect()
        } else {
            TextRange::word_ranges(source).map(select).collect()
        }
    }
}

impl<M: Model2d, const L: bool> crate::Insert<crate::Scene<M>>
    for SplitText<M, L>
{
    type Output = (Handle<Text>, Parts);
    #[track_caller]
    fn insert(
        self,
        scene: &mut crate::Scene<M>,
        parent: Option<super::NodeId>,
    ) -> Self::Output {
        let title = self.0.insert(scene, parent);
        let source = &scene.model().canvas()[title.id].content;
        (title, title.parts(source, L, Location::caller()))
    }
}

impl<M: Model2d, const L: bool> crate::Insert<crate::Scene<M>>
    for SplitText<M, L, true>
{
    type Output = (Handle<Text>, Parts, Parts);
    #[track_caller]
    fn insert(
        self,
        scene: &mut crate::Scene<M>,
        parent: Option<super::NodeId>,
    ) -> Self::Output {
        let title = self.0.insert(scene, parent);
        let source = &scene.model().canvas()[title.id].content;
        (
            title,
            title.parts(source, L, Location::caller()),
            title.parts(source, !L, Location::caller()),
        )
    }
}

impl<T: Node2d<Kind = TextKind>> Handle<T> {
    #[track_caller]
    fn selection(self, selector: Selector) -> TextSelectionHandle {
        TextSelectionHandle {
            query: Query {
                text: self.id,
                selector,
            },
            location: Location::caller(),
        }
    }
}

impl TextSelectionHandle {
    fn lookup<M: Model2d>(
        &self,
        model: &mut M,
        read_only: bool,
    ) -> Result<SelectionId, SelectionTargetError> {
        let Some(text) = model.canvas().get(self.query.text) else {
            return Err(SelectionTargetError {
                description: format!(
                    "text selection {:?}: text object does not exist ({})",
                    self.query, self.location
                ),
                cause: None,
            });
        };
        let content = text.content.clone();
        let found = self.query.selector.resolve(text);
        let range = found.map_err(|error| SelectionTargetError {
            description: format!(
                "text selection {:?} in {:?}: {} ({})",
                self.query.selector, content, error, self.location
            ),
            cause: Some(error),
        })?;
        // Different queries that resolve to the same range share one
        // selection: `select` returns the existing one.
        let text = model
            .canvas_mut()
            .get_mut(self.query.text)
            .expect("found above");
        let index = if read_only {
            text.reserve_selection(range)
        } else {
            text.select(range)
        };
        let id = SelectionId {
            text: self.query.text,
            index,
        };
        Ok(id)
    }
}

// Expand only after all writers have resolved, including enclosing ranges
// first mentioned by later animation steps. The graph keeps concrete keys.
fn inherited_reads<M: Model2d>(
    world: &World<M>,
    sources: &[crate::BindingDependency],
    bound: &dyn Fn(&crate::BindingDependency) -> bool,
    reads: &mut Vec<crate::BindingDependency>,
) -> Result<(), crate::BindingError> {
    use crate::BindingDependency;
    'source: for source in sources {
        let Some(id) = source.subject::<SelectionId, Color>() else {
            continue;
        };
        let text =
            world.model().canvas().get(id.text).ok_or_else(|| {
                crate::BindingError::MissingProperty(format!(
                    "{id:?}"
                ))
            })?;
        let Some(selection) = text.selections().get(id.index) else {
            return Err(crate::BindingError::MissingProperty(
                format!("{id:?}"),
            ));
        };
        // A bound fill overrides its parent for the entire movie.
        if selection.fill.is_some() || bound(source) {
            continue;
        }
        for index in text.ordered_selection_parents(id.index) {
            let parent = BindingDependency::object::<
                SelectionId,
                Color,
            >(SelectionId {
                text: id.text,
                index,
            });
            let permanent = bound(&parent)
                || text.selections()[index].fill.is_some();
            reads.push(parent);
            if permanent {
                continue 'source;
            }
        }
        reads.push(BindingDependency::property(
            Handle::<Text>::new(id.text).fill().property(),
        ));
    }
    Ok(())
}

impl<M: Model2d> ResolveTarget<M> for TextSelectionHandle {
    type Id = SelectionId;
    type Error = SelectionTargetError;

    fn resolve(
        &self,
        model: &mut M,
    ) -> Result<SelectionId, SelectionTargetError> {
        self.lookup(model, false)
    }

    fn resolve_read(
        &self,
        model: &mut M,
        plan: &mut crate::BindingPlan<World<M>>,
    ) -> Result<SelectionId, SelectionTargetError> {
        plan.inherited_reads = Some(inherited_reads::<M>);
        self.lookup(model, true)
    }

    fn resolve_animation(
        &self,
        context: &mut CompileContext<'_, M>,
    ) -> Result<SelectionId, SelectionTargetError> {
        context.bake = Some(|scene, registry| {
            scene.bake_inherited::<SelectionId, Color>(
                registry,
                |world, id| {
                    world.model().canvas()[id.text].selections()
                        [id.index]
                        .fill
                        .is_none()
                },
                |world, id| {
                    world.model_mut().canvas_mut()[id.text]
                        .selection_mut(id.index)
                        .fill = None
                },
            )
        });
        if let Some(&id) =
            context.cache::<Selections>().0.get(&self.query)
        {
            return Ok(id);
        }
        let id = self.resolve(context.model_mut())?;
        context
            .cache::<Selections>()
            .0
            .insert(self.query.clone(), id);
        Ok(id)
    }
}

/// A text selection that could not be resolved when the scene compiled.
/// The message includes the [`SelectionError`], which [`Self::cause`]
/// returns for inspection.
#[derive(Debug)]
pub struct SelectionTargetError {
    description: String,
    cause: Option<SelectionError>,
}

impl SelectionTargetError {
    /// Why the selection didn't match, or `None` if its text object is
    /// not in this scene.
    pub fn cause(&self) -> Option<&SelectionError> {
        self.cause.as_ref()
    }
}

impl std::fmt::Display for SelectionTargetError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(&self.description)
    }
}

impl std::error::Error for SelectionTargetError {}
