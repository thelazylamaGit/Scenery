//! A number, or several in order, set by dragging along a track.
//!
//! - `value.rs`: the numbers, and which it can be.
//! - `place.rs`: where a number is along the track, and the other way.
//! - `slider.css`: what holds however it looks.
//! - `input.rs`: what people do to it.
//! - Here, its settings and its parts, which say in their states what is
//!   being done. How that looks is all a stylesheet's.

mod input;
mod place;
mod value;

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use scenery_ui::style::{Class, Part, Styled};
use scenery_ui::ui_events::pointer::PointerId;
use scenery_ui::{
    Base, Binding, Div, Element, EventCx, FocusEvent, IntoNode,
    NodeBuilder, NodeRef, Number, Orientation, ParentBuilder, Role,
    RwSignal, div, text,
};

use place::Place;
use value::Span;
pub use value::{IntoSliderValue, SliderValue, Step, Tick};

mod css {
    scenery_ui::include_css!("slider.css");
}

/// HTML's `<input type="range">`, and with several thumbs Open UI's
/// `<rangegroup>`: made with [`slider`].
///
/// It lays itself out, and a stylesheet does the rest by its parts:
///
/// | Part | What it is |
/// | --- | --- |
/// | `::slider-track` | What the thumbs go along |
/// | `::slider-fill` | From the track's start to the thumb, if there is one thumb |
/// | `::slider-segment(n)` | With several, from one to the next, counted from 1: the first is before the first thumb. Those between two thumbs are in `:state(interval)` |
/// | `::slider-thumb(n)` | What is dragged |
/// | `::slider-tick`, `::slider-tick-label` | What [`ticks`](Self::ticks) adds |
/// | `::part(thumb-label)` | What [`thumb_label`](Self::thumb_label) adds |
///
/// These say how they are being used:
///
/// | State | Of | When |
/// | --- | --- | --- |
/// | `:state(target)` | thumbs, segments | A press where the pointer is would move it. A segment before the first thumb or after the last, or the track if there is one thumb, would have the thumb come there |
/// | `:state(dragging)` | thumbs, segments | It is being moved |
/// | `:state(active)` | thumbs, their labels | The thumb is pointed at, moved, or focused by the keyboard |
/// | `:state(joined-start)`, `:state(joined-end)` | thumbs | The one before it, or after it, has the same value |
/// | `:state(vertical)` | the slider | It goes up |
///
/// A press between two thumbs takes both, and what is between them keeps its
/// length; Shift with the arrow keys moves them so too. A press anywhere else
/// brings the nearest thumb. All of the slider's own box hears it, so its
/// `height` is how far from the track a press can be.
///
/// Thumbs are centred on their values, so those at one value cover each
/// other. For them to lie side by side, however many they are, set
/// `--slider-thumb-room` on the slider to how long one is along the track.
/// Each then takes that much of it, so they never go past its ends either:
///
/// ```css
/// .range { --slider-thumb-room: 6px; }
/// .range::slider-thumb { width: 6px; height: 16px; }
/// ```
///
/// To lay out the parts otherwise, or to put something in them, take them
/// one by one. Whatever they are put in, a thumb goes by the
/// [`root`](Self::root)'s size, so the track should be as long:
///
/// ```
/// use scenery_ui::{IntoNode, ParentBuilder, RwSignal, bind, div};
/// use scenery_ui_primitives::slider;
///
/// fn trim() -> impl IntoNode {
///     let trim = RwSignal::new([2.0, 8.0]);
///     let s = slider(bind(trim)).max(10.0);
///     s.root()
///         .child(s.track().child(s.segments()))
///         .child(s.thumbs().map(|thumb| thumb.child(div())))
/// }
/// ```
#[must_use]
pub struct Slider<V: SliderValue> {
    model: Rc<Model<V>>,
    /// What its class and handlers are for, until it is taken.
    root: RefCell<Option<Div>>,
}

/// A slider that sets `value`, a number from 0 to 100 unless its
/// [`min`](Slider::min) and [`max`](Slider::max) say otherwise, in whole
/// [`step`](Slider::step)s, as HTML's.
///
/// ```
/// use scenery_ui::{NodeBuilder, RwSignal, bind};
/// use scenery_ui_primitives::slider;
///
/// let volume = RwSignal::new(80.0);
/// let one = slider(bind(volume)).aria_label("Volume").step(5.0);
///
/// // An array has a thumb for each of its numbers.
/// let trim = RwSignal::new([0.0, 10.0]);
/// let two = slider(bind(trim))
///     .aria_label("Trim")
///     .thumb_aria_labels(["Start", "End"])
///     .step_between(1.0);
/// # let _ = (one, two);
/// ```
///
/// It is made in a component, as its signals belong to one.
pub fn slider<M, S: IntoSliderValue<M>>(
    value: S,
) -> Slider<S::Value> {
    Slider {
        model: Rc::new(Model::new(value.into_binding())),
        // Its first class, for those it is given to go over.
        root: RefCell::new(Some(div().class(css::root))),
    }
}

type Listener<V> = Box<dyn FnMut(&mut EventCx<'_>, V)>;
type Words = Box<dyn Fn(f64) -> String>;

/// What a slider's parts share.
struct Model<V> {
    value: Binding<V>,
    min: Option<Number>,
    max: Option<Number>,
    step: Step,
    /// The least between two thumbs.
    gap: f64,
    orientation: Orientation,
    /// What assistive technology calls the thumbs.
    names: Vec<Arc<str>>,
    ticks: Vec<Tick>,
    /// What is written by a thumb, and said for its value.
    label: Option<Words>,
    /// What is said instead.
    said: Option<Words>,
    changed: RefCell<Vec<Listener<V>>>,
    committed: RefCell<Vec<Listener<V>>>,
    root: NodeRef,
    /// The track, if thumbs may take room of it.
    track: Option<NodeRef>,
    /// Each thumb, if something looks for them.
    thumbs: Vec<NodeRef>,
    active: RwSignal<Active>,
    drag: Cell<Option<Drag<V>>>,
    /// The thumb that was just pressed, until the slider hears of it.
    pressed: Cell<Option<usize>>,
}

/// What a press takes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    Thumb(usize),
    /// This thumb and the next, with what is between them.
    Interval(usize),
}

impl Held {
    fn moves(self, thumb: usize) -> bool {
        match self {
            Self::Thumb(at) => at == thumb,
            Self::Interval(at) => at == thumb || at + 1 == thumb,
        }
    }
}

/// Which parts are being used, and how.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Active {
    /// The thumb the pointer is over.
    hovered: Option<usize>,
    focused: Option<usize>,
    /// What a press would take, while nothing is.
    target: Option<Held>,
    /// The segment such a press would be in, unless it is on a thumb.
    aimed: Option<usize>,
    dragged: Option<Held>,
}

impl Active {
    fn holds(self, at: usize) -> bool {
        [self.hovered, self.focused].contains(&Some(at))
            || self.dragged.is_some_and(|held| held.moves(at))
    }
}

/// Something being dragged.
#[derive(Clone, Copy)]
struct Drag<V> {
    pointer: Option<PointerId>,
    held: Held,
    /// Where the pointer took it, as [`Pointer::way`].
    start: f64,
    /// What fraction of the way the thumb was then, or is to come.
    base: f64,
    /// What the slider was before.
    from: V,
    /// Whether it stays this thumb. One that others cover may not be the
    /// one meant, which only shows by the way it is first dragged.
    settled: bool,
}

impl<V: SliderValue> Slider<V> {
    /// Its settings, to change.
    ///
    /// # Panics
    ///
    /// If a part of it was made, which has the settings it had.
    #[track_caller]
    fn settings(&mut self) -> &mut Model<V> {
        Rc::get_mut(&mut self.model)
            .expect("a slider is set up before its parts are made")
    }

    /// This slider, going from `min`: a number, or a closure that returns
    /// one, called again when a signal it read changes. Unless it is set
    /// it is 0, or the first of the [stops](Step::Stops).
    #[track_caller]
    pub fn min(mut self, min: impl Into<Number>) -> Self {
        self.settings().min = Some(min.into());
        self
    }

    /// This slider, going to `max`. Takes what [`min`](Self::min) does.
    /// Unless it is set it is 100, or the last of the
    /// [stops](Step::Stops).
    ///
    /// A value past either end is shown there, and stays as it is until a
    /// person changes it.
    #[track_caller]
    pub fn max(mut self, max: impl Into<Number>) -> Self {
        self.settings().max = Some(max.into());
        self
    }

    /// This slider, with only the values `step` allows: those that far
    /// apart, [`Step::Any`], or those in an array or a `Vec`. Unless it is
    /// set they are 1 apart.
    #[track_caller]
    pub fn step(mut self, step: impl Into<Step>) -> Self {
        self.settings().step = step.into();
        self
    }

    /// This slider, whose thumbs stay at least `gap` apart. Without it
    /// they can have the same value, but never pass each other.
    #[track_caller]
    pub fn step_between(mut self, gap: f64) -> Self {
        self.settings().gap = gap.max(0.0);
        self
    }

    /// This slider, across, or up from its least at the bottom.
    #[track_caller]
    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.settings().orientation = orientation;
        self
    }

    /// This slider, whose thumbs assistive technology calls `labels`, from
    /// the first. It calls the others by their place: "Minimum" and
    /// "Maximum" of two, or "Value 1 of 3".
    ///
    /// For several thumbs. One is called as the slider is, by its
    /// [`aria_label`](NodeBuilder::aria_label).
    #[track_caller]
    pub fn thumb_aria_labels<L: Into<Arc<str>>>(
        mut self,
        labels: impl IntoIterator<Item = L>,
    ) -> Self {
        self.settings().names =
            labels.into_iter().map(Into::into).collect();
        self
    }

    /// This slider, with what `label` returns for a thumb's value written
    /// by the thumb. Assistive technology says it for the value too.
    ///
    /// The label has the thumb as its anchor, so a stylesheet says where
    /// it goes, and when it shows. This has it above the thumb wherever
    /// that is; `justify-self: anchor-center` would keep it within the
    /// slider's ends instead:
    ///
    /// ```css
    /// .trim::part(thumb-label) {
    ///   bottom: anchor(top);
    ///   left: anchor(center);
    ///   translate: -50%;
    ///   white-space: nowrap;
    ///   visibility: hidden;
    /// }
    /// .trim::part(thumb-label):state(active) { visibility: visible; }
    /// ```
    ///
    /// One that shows is part of its thumb to the pointer.
    #[track_caller]
    pub fn thumb_label<L: Into<String>>(
        mut self,
        label: impl Fn(f64) -> L + 'static,
    ) -> Self {
        let model = self.settings();
        model.label =
            Some(Box::new(move |value| label(value).into()));
        if model.thumbs.is_empty() {
            model.thumbs.push(NodeRef::new());
        }
        self
    }

    /// This slider, with what `text` returns for a thumb's value said by
    /// assistive technology, and not written: "3 seconds", say.
    #[track_caller]
    pub fn aria_value_text<L: Into<String>>(
        mut self,
        text: impl Fn(f64) -> L + 'static,
    ) -> Self {
        self.settings().said =
            Some(Box::new(move |value| text(value).into()));
        self
    }

    /// This slider, with a mark at each of `ticks`: numbers, or pairs of a
    /// number and what is written by it. They only show: for thumbs to go
    /// to them alone, give the same numbers to [`step`](Self::step).
    #[track_caller]
    pub fn ticks<T: Into<Tick>>(
        mut self,
        ticks: impl IntoIterator<Item = T>,
    ) -> Self {
        self.settings().ticks =
            ticks.into_iter().map(Into::into).collect();
        self
    }

    /// Calls `f` with the value each time a person changes it, so all the
    /// way through a drag: HTML's `input` event. What a program sets isn't
    /// told. A binding has been set by then.
    #[track_caller]
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, V) + 'static,
    ) -> Self {
        self.settings().changed.get_mut().push(Box::new(f));
        self
    }

    /// Calls `f` with the value when a person is done changing it: when a
    /// thumb is let go of somewhere else, or at each key. HTML's `change`
    /// event, for what is to happen once, such as a step to undo.
    #[track_caller]
    pub fn on_commit(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, V) + 'static,
    ) -> Self {
        self.settings().committed.get_mut().push(Box::new(f));
        self
    }
}

/// Its parts.
impl<V: SliderValue> Slider<V> {
    /// The slider itself, with its classes and handlers, for the rest to go
    /// in.
    ///
    /// # Panics
    ///
    /// If it was taken before.
    #[track_caller]
    pub fn root(&self) -> Div {
        let root = self.root.take();
        let root = root.expect("a slider has one root");
        let model = &self.model;
        let hears = Rc::clone(model);
        let root = root
            .node_ref(model.root)
            .parts(&["thumb-label"])
            .state("vertical", model.is_vertical())
            .on_pointer(move |cx, event| hears.point(cx, event));
        if Model::<V>::SEVERAL {
            return root.role(Role::Group);
        }
        model.control(root, 0)
    }

    /// What the thumbs go along.
    pub fn track(&self) -> Div {
        let model = &self.model;
        let track = model.part(Part::SliderTrack, css::track);
        let Some(named) = model.track else {
            let active = model.active;
            return track.state("target", move || {
                active.get().aimed.is_some()
            });
        };
        let room = || place::track_padding(V::COUNT);
        let track = track.node_ref(named);
        if model.is_vertical() {
            track.padding_top(room()).padding_bottom(room())
        } else {
            track.padding_left(room()).padding_right(room())
        }
    }

    /// The part of the track up to the thumb; none if there are several.
    pub fn fill(&self) -> Option<Div> {
        let one = !Model::<V>::SEVERAL;
        one.then(|| self.model.stretch(Part::SliderFill, 0))
    }

    /// The parts of the track before, between and after the thumbs; none if
    /// there is only one.
    pub fn segments(&self) -> impl Iterator<Item = Div> + use<V> {
        let model = Rc::clone(&self.model);
        let count =
            if Model::<V>::SEVERAL { V::COUNT + 1 } else { 0 };
        (0..count).map(move |at| {
            let part = Part::SliderSegment(numbered(at));
            let active = model.active;
            let segment =
                model.stretch(part, at).state("target", move || {
                    active.get().aimed == Some(at)
                });
            if !(1..V::COUNT).contains(&at) {
                return segment;
            }
            let held = Some(Held::Interval(at - 1));
            segment
                .state("interval", true)
                .state("dragging", move || {
                    active.get().dragged == held
                })
        })
    }

    /// What is dragged: one for each of the slider's numbers.
    pub fn thumbs(&self) -> impl Iterator<Item = Div> + use<V> {
        let model = Rc::clone(&self.model);
        (0..V::COUNT).map(move |at| model.thumb(at))
    }

    /// What is written by each thumb, if
    /// [something](Self::thumb_label) is.
    pub fn thumb_labels(&self) -> impl Iterator<Item = Div> + use<V> {
        let model = Rc::clone(&self.model);
        let count = if model.label.is_some() { V::COUNT } else { 0 };
        (0..count).map(move |at| model.thumb_label(at))
    }

    /// The marks of its [`ticks`](Self::ticks).
    pub fn tick_marks(&self) -> impl Iterator<Item = Div> + use<V> {
        let model = Rc::clone(&self.model);
        (0..model.ticks.len())
            .map(move |at| model.at_tick(Part::SliderTick, at))
    }

    /// What is written by those of its [`ticks`](Self::ticks) that have
    /// something.
    pub fn tick_labels(&self) -> impl Iterator<Item = Div> + use<V> {
        let model = Rc::clone(&self.model);
        (0..model.ticks.len()).filter_map(move |at| {
            let words = Arc::clone(model.ticks[at].label.as_ref()?);
            let label = model.at_tick(Part::SliderTickLabel, at);
            // Marks along the way, which the value says all of.
            let words = text(words).role(Role::GenericContainer);
            Some(label.child(words))
        })
    }
}

/// The number CSS has for what is at `at`, from 1.
fn numbered(at: usize) -> u16 {
    u16::try_from(at + 1).unwrap_or(u16::MAX)
}

impl<V: SliderValue> Model<V> {
    /// Whether it is a group of sliders, rather than one.
    const SEVERAL: bool = V::COUNT != 1;

    fn new(value: Binding<V>) -> Self {
        // Each can be given focus when the track is pressed.
        let named = if Self::SEVERAL { V::COUNT } else { 0 };
        Self {
            value,
            min: None,
            max: None,
            step: Step::default(),
            gap: 0.0,
            orientation: Orientation::Horizontal,
            names: Vec::new(),
            ticks: Vec::new(),
            label: None,
            said: None,
            changed: RefCell::default(),
            committed: RefCell::default(),
            root: NodeRef::new(),
            track: Self::SEVERAL.then(NodeRef::new),
            thumbs: (0..named).map(|_| NodeRef::new()).collect(),
            active: RwSignal::new(Active::default()),
            drag: Cell::new(None),
            pressed: Cell::new(None),
        }
    }

    fn is_vertical(&self) -> bool {
        self.orientation == Orientation::Vertical
    }

    /// From its least to its most.
    fn span(&self) -> Span {
        let stops = match &self.step {
            Step::Stops(stops) => &stops[..],
            _ => &[],
        };
        let end =
            |set: &Option<Number>, stop: Option<&f64>, other| {
                match set {
                    Some(set) => set.get(),
                    None => stop.copied().unwrap_or(other),
                }
            };
        let min = end(&self.min, stops.first(), 0.0);
        let max = end(&self.max, stops.last(), 100.0);
        // As HTML has it if they are the wrong way round.
        Span {
            min,
            max: max.max(min),
        }
    }

    /// Whether thumb `at` and the next have the same value.
    fn meets_next(&self, at: usize) -> bool {
        let value = self.value.get();
        at + 1 < V::COUNT && value.number(at) == value.number(at + 1)
    }

    /// What thumb `at` can be set to: up to its neighbours, or the gap from
    /// them.
    fn room(&self, value: &V, at: usize) -> Span {
        let Span { min, max } = self.span();
        let before = at.checked_sub(1).map(|b| value.number(b));
        let after = (at + 1 < V::COUNT).then(|| value.number(at + 1));
        Span {
            min: before.map_or(min, |b| min.max(b + self.gap)),
            max: after.map_or(max, |a| max.min(a - self.gap)),
        }
    }

    /// What fraction of the way thumb `at` is.
    fn fraction(&self, at: usize) -> f64 {
        self.span().fraction(self.value.get().number(at))
    }

    fn name(&self, at: usize) -> Arc<str> {
        if let Some(name) = self.names.get(at) {
            return Arc::clone(name);
        }
        match (V::COUNT, at) {
            (2, 0) => "Minimum".into(),
            (2, _) => "Maximum".into(),
            (count, _) => {
                format!("Value {} of {count}", at + 1).into()
            }
        }
    }

    /// `node`, which sets number `at` by keys, and for assistive
    /// technology.
    fn control(self: &Rc<Self>, node: Div, at: usize) -> Div {
        let says = || Rc::clone(self);
        let (least, most, now) = (says(), says(), says());
        let (keys, asks) = (says(), says());
        let active = self.active;
        let node = node
            .role(Role::Slider)
            .focusable(true)
            .aria_orientation(self.orientation)
            .aria_value_min(move || {
                least.room(&least.value.get(), at).min
            })
            .aria_value_max(move || {
                most.room(&most.value.get(), at).max
            })
            .aria_value_now(move || now.value.get().number(at))
            .on_key(move |cx, event| keys.key(cx, at, event))
            .on_access(move |cx, asked| asks.asked(cx, at, asked))
            .on_focus(move |_, event| {
                let shown = matches!(
                    event,
                    FocusEvent::Gained { visible: true }
                );
                note(active, |a| a.focused = shown.then_some(at));
            });
        if self.said.is_none() && self.label.is_none() {
            return node;
        }
        let model = says();
        node.aria_value_text(move || {
            let words = model.said.as_ref().or(model.label.as_ref());
            let value = model.value.get().number(at);
            words.map_or_else(String::new, |words| words(value))
        })
    }
}

/// How its parts are made.
impl<V: SliderValue> Model<V> {
    fn part(&self, part: impl Into<Part>, class: Class) -> Div {
        div()
            .class(class)
            .class(self.is_vertical().then_some(css::vertical))
            .part_of(self.root, part)
    }

    /// `part`, with its start at `place`: from the bottom if it goes up.
    fn placed(
        &self,
        part: Div,
        place: impl Fn() -> Place + 'static,
    ) -> Div {
        let start = move || place().start_inset();
        if self.is_vertical() {
            part.bottom(start)
        } else {
            part.left(start)
        }
    }

    /// Where the middle of thumb `at` is.
    fn place(&self, at: usize) -> Place {
        Place::thumb(self.fraction(at), at, V::COUNT)
    }

    /// A stretch of the track: the one before thumb `at`, or after the
    /// last.
    fn stretch(self: &Rc<Self>, part: Part, at: usize) -> Div {
        let (from, to) = (Rc::clone(self), Rc::clone(self));
        let part = self.part(part, css::span);
        let part = self.placed(part, move || {
            let before = at.checked_sub(1);
            before.map_or(Place::START, |before| from.place(before))
        });
        let end = move || {
            let end = if at < V::COUNT {
                to.place(at)
            } else {
                Place::END
            };
            end.end_inset()
        };
        if self.is_vertical() {
            part.top(end)
        } else {
            part.right(end)
        }
    }

    fn thumb(self: &Rc<Self>, at: usize) -> Div {
        let (place, hears) = (Rc::clone(self), Rc::clone(self));
        let active = self.active;
        let part = Part::SliderThumb(numbered(at));
        let thumb = self
            .placed(self.part(part, css::thumb), move || {
                place.place(at)
            })
            .state("active", move || active.get().holds(at))
            .state("target", move || {
                active.get().target.is_some_and(|it| it.moves(at))
            })
            .state("dragging", move || {
                active.get().dragged.is_some_and(|it| it.moves(at))
            })
            .on_pointer(move |_, event| hears.point_at(at, event));
        let thumb = match self.thumbs.get(at) {
            Some(&named) => thumb.node_ref(named),
            None => thumb,
        };
        if Self::SEVERAL {
            let (start, end) = (Rc::clone(self), Rc::clone(self));
            let before = at.checked_sub(1);
            self.control(thumb, at)
                .aria_label(self.name(at))
                .state("joined-start", move || {
                    before.is_some_and(|at| start.meets_next(at))
                })
                .state("joined-end", move || end.meets_next(at))
        } else {
            thumb
        }
    }

    fn thumb_label(self: &Rc<Self>, at: usize) -> Div {
        let model = Rc::clone(self);
        let words = text(move || {
            let value = model.value.get().number(at);
            let label = model.label.as_ref();
            label.map_or_else(String::new, |label| label(value))
        });
        let (active, hears) = (self.active, Rc::clone(self));
        self.part("thumb-label", css::label)
            .position_anchor(self.thumbs[at])
            // It may be over the thumb, where there is no room beside it.
            .on_pointer(move |_, event| hears.point_at(at, event))
            .state("active", move || active.get().holds(at))
            // Said for the thumb's value already.
            .child(words.role(Role::GenericContainer))
    }

    fn at_tick(self: &Rc<Self>, part: Part, at: usize) -> Div {
        let model = Rc::clone(self);
        self.placed(self.part(part, css::tick), move || {
            let fraction =
                model.span().fraction(model.ticks[at].value);
            Place::mark(fraction, V::COUNT)
        })
    }
}

/// Changes `active`, telling what follows it only if it is another.
fn note(active: RwSignal<Active>, change: impl FnOnce(&mut Active)) {
    let was = active.get_untracked();
    let mut is = was;
    change(&mut is);
    if is != was {
        active.set(is);
    }
}

impl<V: SliderValue> Styled for Slider<V> {
    type Base = Base;

    fn base_mut(&mut self) -> &mut Base {
        self.root.get_mut().get_or_insert_default().base_mut()
    }
}

impl<V: SliderValue> IntoNode for Slider<V> {
    fn into_element(self) -> Element {
        self.root()
            .child(
                self.track()
                    .child(self.fill())
                    .child(self.segments()),
            )
            .child(self.tick_marks())
            .child(self.tick_labels())
            .child(self.thumbs())
            .child(self.thumb_labels())
            .into_element()
    }
}

impl<V: SliderValue> fmt::Debug for Slider<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Model {
            min,
            max,
            step,
            gap,
            orientation,
            ..
        } = &*self.model;
        f.debug_struct("Slider")
            .field("thumbs", &V::COUNT)
            .field("min", min)
            .field("max", max)
            .field("step", step)
            .field("step_between", gap)
            .field("orientation", orientation)
            .finish_non_exhaustive()
    }
}
