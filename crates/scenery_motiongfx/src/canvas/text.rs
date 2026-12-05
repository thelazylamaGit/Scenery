//! [`Text`]: text objects, with real font shaping, and selections of their
//! parts to animate on their own.
use super::{
    Color, Fillable, FontStyle, FontWeight, Handle, Model2d, Node2d,
    Object, Point, SelectionError, Spawn, Strokable, TextAlign,
    TextRange,
};
use crate::{
    Animation, AnimationError, AnimationErrorKind, CompileContext,
    Field, Input, Property, ReturnKey, Step, Timing, World,
    WorldObject,
    animation::{Change, NoCalculation, lower_from, lower_to},
    lower_change, lower_return,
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

super::object::stroke!(Text);

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Text, TextKind;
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
    set fill: Color => new(fill) shared;
    get stroke: Color => new(stroke) shared;
    set stroke_width: f64 => new(stroke_width) shared;
);

impl Fillable for Text {
    type Fill = fields::fill::Marker;
}
impl Strokable for Text {
    type Stroke = fields::stroke::Marker;
    type StrokeWidth = fields::stroke_width::Marker;
}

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

/// The animatable fields of [`TextSelection`]s.
pub mod selection_fields {
    use super::{Color, TextSelection};
    use kurbo::Point;
    crate::canvas::node::markers!(TextSelection;
        fill: Color => new(TextSelection.fill);
        opacity: f64 => new(TextSelection.opacity);
        position: Point => new(TextSelection.transform.position);
        position_x: f64 => new(TextSelection.transform.position.x);
        position_y: f64 => new(TextSelection.transform.position.y);
        scale: f64 => new(TextSelection.transform.scale);
        rotation: f64 => new(TextSelection.transform.rotation);
    );
}

#[derive(Debug, PartialEq, Eq, Hash)]
enum Selector {
    Literal { needle: String, occurrence: usize },
    Range(Range<usize>),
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
#[derive(Clone)]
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
    /// The selection's colour; it starts as the text's fill.
    pub fn fill(
        &self,
    ) -> SelectionProperty<Color, selection_fields::fill::Marker>
    {
        self.property()
    }
    /// The selection's opacity, multiplied by the text's own.
    pub fn opacity(
        &self,
    ) -> SelectionProperty<f64, selection_fields::opacity::Marker>
    {
        self.property()
    }
    /// How far the selection is moved from where layout put it, in the
    /// text's space (y up); it starts at zero.
    pub fn position(
        &self,
    ) -> SelectionProperty<Point, selection_fields::position::Marker>
    {
        self.property()
    }
    /// The x of [`position`](Self::position).
    pub fn position_x(
        &self,
    ) -> SelectionProperty<f64, selection_fields::position_x::Marker>
    {
        self.property()
    }
    /// The y of [`position`](Self::position), up.
    pub fn position_y(
        &self,
    ) -> SelectionProperty<f64, selection_fields::position_y::Marker>
    {
        self.property()
    }
    /// The selection's scale about its own centre; it starts at 1.
    pub fn scale(
        &self,
    ) -> SelectionProperty<f64, selection_fields::scale::Marker> {
        self.property()
    }
    /// The selection's rotation about its own centre, in radians
    /// counterclockwise; it starts at 0.
    pub fn rotation(
        &self,
    ) -> SelectionProperty<f64, selection_fields::rotation::Marker>
    {
        self.property()
    }
    /// Animate the selection's colour to `color`.
    #[track_caller]
    pub fn fill_to<M: Model2d>(
        &self,
        color: impl Into<Color>,
    ) -> Animation<M> {
        self.fill().to(color)
    }
    /// Change the selection's colour instantly.
    #[track_caller]
    pub fn set_fill<M: Model2d>(
        &self,
        color: impl Into<Color>,
    ) -> Animation<M> {
        self.fill().set(color)
    }
}

impl Handle<Text> {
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
        let found = match &self.query.selector {
            Selector::Literal { needle, occurrence } => {
                TextRange::find(content.clone(), needle, *occurrence)
            }
            Selector::Range(range) => {
                TextRange::new(content.clone(), range.clone())
            }
        };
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
    #[track_caller]
    fn change<M, A>(&self, target: Change<T, A>) -> Animation<M>
    where
        M: Model2d,
        T: Clone + ThreadSafe,
        A: Fn(&T) -> T + Clone + ThreadSafe,
    {
        Animation::from_step(SelectionStep {
            property: self.clone(),
            target,
        })
    }
    /// Animate to a target calculated from the value at the change's start.
    #[track_caller]
    pub fn to_with<M, A>(&self, target: A) -> Animation<M>
    where
        M: Model2d,
        T: Clone + ThreadSafe,
        A: Fn(&T) -> T + Clone + ThreadSafe,
    {
        self.change(Change::With(target))
    }
    /// Animate to `value`.
    #[track_caller]
    pub fn to<M: Model2d>(self, value: impl Into<T>) -> Animation<M>
    where
        T: Clone + ThreadSafe,
    {
        self.change::<M, NoCalculation<T>>(Change::To(value.into()))
    }
    /// Animate from `start` to the value at the change's start. If this
    /// is the selection's first change of this field in time, it holds
    /// `start` from the beginning of the scene, so letters waiting for a
    /// staggered entrance stay hidden or out of place until their turn.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::ms;
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let title = scene.add(Text::new("Hi"));
    /// let letters = title.letters(&scene);
    /// let mut compiled = scene.compile([flow(
    ///     ms(100),
    ///     letters.iter().map(|letter| letter.opacity().from(0.0)),
    /// )]);
    /// compiled.sample(ms(0));
    /// // The second letter waits, hidden, for its turn.
    /// assert_eq!(compiled[title].selections()[1].opacity, 0.0);
    /// ```
    #[track_caller]
    pub fn from<M: Model2d>(self, start: impl Into<T>) -> Animation<M>
    where
        T: Clone + ThreadSafe,
    {
        self.change::<M, NoCalculation<T>>(Change::From(start.into()))
    }
    /// Replace the value instantly at the point where this is scheduled.
    #[track_caller]
    pub fn set<M: Model2d>(self, value: impl Into<T>) -> Animation<M>
    where
        T: Clone + ThreadSafe,
    {
        self.to(value).over(Duration::ZERO)
    }
    /// Animate by adding `delta` to the value at the change's start.
    #[track_caller]
    pub fn offset<M: Model2d, D: Copy + ThreadSafe>(
        self,
        delta: D,
    ) -> Animation<M>
    where
        T: Clone + ThreadSafe + std::ops::Add<D, Output = T>,
    {
        self.to_with(move |previous: &T| previous.clone() + delta)
    }
    /// Animate by multiplying the value at the change's start by `factor`.
    #[track_caller]
    pub fn multiply<M: Model2d, D: Copy + ThreadSafe>(
        self,
        factor: D,
    ) -> Animation<M>
    where
        T: Clone + ThreadSafe + std::ops::Mul<D, Output = T>,
    {
        self.to_with(move |previous: &T| previous.clone() * factor)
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
            Ok(property) => match &self.target {
                Change::To(value) => {
                    lower_to(context, property, value.clone(), timing)
                }
                Change::With(calculate) => lower_change(
                    context,
                    property,
                    calculate.clone(),
                    timing,
                ),
                Change::From(start) => lower_from(
                    context,
                    property,
                    start.clone(),
                    timing,
                ),
            },
            Err(error) => {
                context.report(AnimationError {
                    location: timing.location(),
                    kind: AnimationErrorKind::Target(Arc::new(error)),
                });
                TrackFragment::silent(Duration::ZERO)
            }
        }
    }

    // `lower` already reported a selection that doesn't resolve.
    fn back_key(
        &self,
        context: &mut CompileContext<'_, M>,
    ) -> Option<ReturnKey> {
        self.property.resolve(context).ok().map(ReturnKey::of)
    }

    fn lower_back(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        match self.property.resolve(context) {
            Ok(property) => lower_return(context, property, timing),
            Err(_) => TrackFragment::new(),
        }
    }
}
