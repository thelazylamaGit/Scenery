//! [`Text`]: text objects, with real font shaping, and selections of their
//! parts to animate on their own.
use super::{
    Color, FontStyle, FontWeight, Handle, Model2d, Node2d, Object,
    Point, SelectionError, Spawn, TextAlign, TextRange,
};
use crate::{
    Animate, Animation, AnimationError, AnimationErrorKind,
    CompileContext, Field, Input, Property, Step, Timing, World,
    WorldObject, animation::Change,
};
use motiongfx::prelude::{Interpolation, ThreadSafe, TrackFragment};
use std::{
    collections::HashMap, marker::PhantomData, ops::Range,
    panic::Location, sync::Arc, time::Duration,
};

type TextKind = scenery_2d::Text;

/// The interpolation marker for `scenery_text`'s types, which the orphan
/// rule requires since neither the trait nor the types are this crate's.
enum TextInterp {}

impl Interpolation<TextInterp> for FontWeight {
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

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Text, TextKind [fill, stroke];
    set content: Arc<str> => discrete(content);
    set font_size: f64 => new(layout.size);
    set font_family: Arc<str> => discrete(layout.family);
    set font_weight: FontWeight => new(layout.weight);
    set font_style: FontStyle => discrete(layout.style);
    set line_height: f64 => new(layout.line_height);
    set letter_spacing: f64 => new(layout.letter_spacing);
    set tabular_numbers: bool => discrete(layout.tabular_numbers);
    set wrap_width: f64 => new(layout.wrap_width);
    set align: TextAlign => discrete(layout.align);
);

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
impl<M: Model2d> super::Filled<M> for TextSelectionHandle {
    fn fill(&self) -> impl Animate<M, Value = Color> {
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
            use kurbo::Point;
            crate::canvas::node::markers!(TextSelection;
                $($name: $value => new(TextSelection.$($path)+);)*);
        }
        impl TextSelectionHandle {
            $(
                $(#[$doc])*
                pub fn $name(
                    &self,
                ) -> SelectionProperty<$value, selection_fields::$name::Marker> {
                    self.property()
                }
            )*
        }
    };
}

selection_fields! {
    /// The selection's colour; it starts as the text's fill.
    fill: Color => (fill);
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

#[derive(Debug, PartialEq, Eq, Hash)]
enum Selector {
    #[cfg(feature = "math")]
    Part(usize),
    Literal {
        needle: String,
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

#[derive(Debug, PartialEq, Eq, Hash)]
struct Query {
    text: scenery_2d::Id<TextKind>,
    selector: Selector,
}

/// Each query resolved while compiling.
#[derive(Default)]
struct Selections(HashMap<Arc<Query>, SelectionId>);

/// Part of a text to animate, from `text.select(..)`. The text is searched
/// when the scene compiles, and only if an animation uses the selection;
/// `compile` reports a selection that isn't found, with its line.
#[derive(Clone, Debug)]
pub struct TextSelectionHandle {
    query: Arc<Query>,
    location: &'static Location<'static>,
}

/// The fill or opacity of a [`TextSelectionHandle`], to animate.
pub struct SelectionProperty<T, F> {
    query: Arc<Query>,
    location: &'static Location<'static>,
    marker: PhantomData<fn() -> (T, F)>,
}
impl<T, F> std::fmt::Debug for SelectionProperty<T, F> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("SelectionProperty")
            .field("query", &self.query)
            .field("location", &self.location)
            .finish()
    }
}

impl<T, F> Clone for SelectionProperty<T, F> {
    fn clone(&self) -> Self {
        Self {
            query: self.query.clone(),
            location: self.location,
            marker: PhantomData,
        }
    }
}

impl TextSelectionHandle {
    fn property<T, F: Field<TextSelection, T>>(
        &self,
    ) -> SelectionProperty<T, F> {
        SelectionProperty {
            query: self.query.clone(),
            location: self.location,
            marker: PhantomData,
        }
    }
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
impl Handle<Text> {
    /// Each letter of the text's content in `scene`, in order, to animate
    /// letter by letter; spaces and other whitespace are left out. A
    /// letter is what a reader sees as one character, so "é" or an emoji
    /// is one letter.
    ///
    /// The content is split now, so set it before calling this; content
    /// that follows a signal has none to split until the scene compiles.
    /// Only letters an animation uses become selections.
    ///
    /// # Panics
    ///
    /// If the text is not in `scene`.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::ms;
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let title = scene.add(Text::new("Hi you"));
    /// let letters = title.letters(&scene);
    /// assert_eq!(letters.len(), 5);
    /// scene.compile([flow(
    ///     ms(40),
    ///     letters.iter().map(|letter| {
    ///         all([
    ///             letter.opacity().to(1.0).over(ms(300)),
    ///             letter.position_y().offset(-20.0).over(ms(300)),
    ///         ])
    ///     }),
    /// )]);
    /// ```
    #[track_caller]
    pub fn letters<M: Model2d>(
        self,
        scene: &crate::Scene<M>,
    ) -> Vec<TextSelectionHandle> {
        let content = self.starting_content(scene);
        TextRange::letters(&content)
            .filter(|letter| {
                !content[letter.range()].trim_start().is_empty()
            })
            .map(|letter| {
                self.selection(Selector::Range(letter.range()))
            })
            .collect()
    }
    /// Each word of the text's content in `scene`, in order, to animate
    /// word by word; the spaces and punctuation between words are left
    /// out. Words are split at Unicode word boundaries, so "don't" is one
    /// word.
    ///
    /// The content is split now, as [`letters`](Self::letters) explains.
    ///
    /// # Panics
    ///
    /// If the text is not in `scene`.
    #[track_caller]
    pub fn words<M: Model2d>(
        self,
        scene: &crate::Scene<M>,
    ) -> Vec<TextSelectionHandle> {
        let content = self.starting_content(scene);
        TextRange::words(&content)
            .map(|word| self.selection(Selector::Range(word.range())))
            .collect()
    }
    #[track_caller]
    fn starting_content<M: Model2d>(
        self,
        scene: &crate::Scene<M>,
    ) -> Arc<str> {
        let text =
            scene.model().canvas().get(self.id).unwrap_or_else(
                || panic!("text {:?} is not in this scene", self.id),
            );
        Arc::clone(&text.content)
    }
}
impl<T: Node2d<Kind = TextKind>> Handle<T> {
    #[track_caller]
    fn selection(self, selector: Selector) -> TextSelectionHandle {
        TextSelectionHandle {
            query: Arc::new(Query {
                text: self.id,
                selector,
            }),
            location: Location::caller(),
        }
    }
}

impl<T, F: Field<TextSelection, T>> SelectionProperty<T, F> {
    /// The selection as a property, selecting it in its text the first
    /// time.
    fn resolve<M: Model2d>(
        &self,
        context: &mut CompileContext<'_, M>,
    ) -> Result<
        Property<SelectionId, TextSelection, T>,
        SelectionTargetError,
    > {
        if let Some(&id) =
            context.cache::<Selections>().0.get(&self.query)
        {
            return Ok(F::property(id));
        }
        let Some(text) =
            context.model().canvas().get(self.query.text)
        else {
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
        let index = context
            .model_mut()
            .canvas_mut()
            .get_mut(self.query.text)
            .expect("found above")
            .select(range);
        let id = SelectionId {
            text: self.query.text,
            index,
        };
        context
            .cache::<Selections>()
            .0
            .insert(self.query.clone(), id);
        Ok(F::property(id))
    }
}

/// Animating the selection's field through [`Animate`].
impl<M, T, F> crate::animate::sealed::Build<M>
    for SelectionProperty<T, F>
where
    M: Model2d,
    T: Clone + ThreadSafe,
    F: Field<TextSelection, T>,
{
    type Value = T;
    fn build<A>(self, target: Change<T, A>) -> Animation<M>
    where
        A: Fn(&T) -> T + Clone + ThreadSafe,
    {
        Animation::from_step(SelectionStep {
            property: self,
            target,
        })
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

/// A selection change. The selection resolves against the text content
/// when the scene compiles; failures are reported with this location.
struct SelectionStep<T, F, A> {
    property: SelectionProperty<T, F>,
    target: Change<T, A>,
}

impl<M, T, F, A> Step<M> for SelectionStep<T, F, A>
where
    M: Model2d,
    T: Clone + ThreadSafe,
    F: Field<TextSelection, T>,
    A: Fn(&T) -> T + Clone + ThreadSafe,
{
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        match self.property.resolve(context) {
            Ok(property) => {
                self.target.lower(context, property, timing)
            }
            Err(error) => {
                context.report(AnimationError {
                    location: timing.location(),
                    kind: AnimationErrorKind::Target(Arc::new(error)),
                });
                TrackFragment::silent(Duration::ZERO)
            }
        }
    }
}
