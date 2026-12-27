//! A number, or several in order, set by dragging along a track.
//!
//! - `settings.rs`: what it sets, and how; its builder.
//! - `value.rs`: the numbers, and which it can be.
//! - `parts.rs`: the types it is put together from.
//! - `limits.rs`: how far thumbs can go, and what they push.
//! - `place.rs`: where a number is along the track, and the other way.
//! - `slider.css`: what holds however it looks.
//! - `input.rs`: what people do to it.
//! - Here, the slider, and what its parts are given: their places, and
//!   states that say what is being done. How that looks is all a
//!   stylesheet's.

mod input;
mod limits;
mod parts;
mod place;
mod settings;
mod value;

use std::cell::Cell;
use std::panic::Location;
use std::rc::Rc;
use std::sync::Arc;

use scenery_ui::style::{Class, Part, Styled};
use scenery_ui::ui_events::pointer::PointerId;
use scenery_ui::{
    AsNode, Child, Div, Element, FocusEvent, IntoBinding, IntoNode,
    NodeBuilder, NodeProps, NodeRef, Orientation, ParentBuilder,
    Role, RwSignal, div, text,
};

use parts::{InSlider, Shared};
pub use parts::{SliderThumb, SliderTrack};
use place::Place;
pub use settings::{SliderBuilder, SliderSettings, ThumbCollision};
pub use value::{SliderValue, Step, Tick};

mod css {
    scenery_ui::include_css!("slider.css");
}

/// HTML's `<input type="range">`, and with several thumbs Open UI's
/// `<rangegroup>`.
///
/// It is put together from a [`SliderTrack`] and a [`SliderThumb`] for each
/// number, and set up with [`SliderBuilder`]'s methods. One that is left
/// out isn't there:
///
/// ```
/// use scenery_ui::{NodeBuilder, ParentBuilder, RwSignal, bind};
/// use scenery_ui_primitives::{
///     Slider, SliderBuilder, SliderThumb, SliderTrack,
/// };
///
/// let volume = RwSignal::new(80.0);
/// let one = Slider::new(bind(volume))
///     .aria_label("Volume")
///     .step(5.0)
///     .child(SliderTrack::new())
///     .child(SliderThumb::new());
///
/// // An array has a thumb for each of its numbers.
/// let trim = RwSignal::new([0.0, 10.0]);
/// let two = Slider::new(bind(trim))
///     .aria_label("Trim")
///     .thumb_aria_labels(["Start", "End"])
///     .step_between(1.0)
///     .child(SliderTrack::new())
///     .child([SliderThumb::new(), SliderThumb::new()]);
/// # let _ = (one, two);
/// ```
///
/// It has no look. A class on it styles all of it, as on the web:
///
/// | Part | What it is |
/// | --- | --- |
/// | `::slider-track` | What the thumbs go along |
/// | `::slider-fill` | From the track's start to the thumb, if there is one thumb |
/// | `::slider-fill-over` | The rest of the track then |
/// | `::slider-segment(n)` | With several, from one to the next, counted from 1: the first is before the first thumb. Those between two thumbs are in `:state(interval)` |
/// | `::slider-thumb(n)` | What is dragged |
/// | `::slider-tick`, `::slider-tick-label` | What [`ticks`](SliderBuilder::ticks) adds to the track |
///
/// These say how they are being used:
///
/// | State | Of | When |
/// | --- | --- | --- |
/// | `:state(target)` | thumbs, segments, the two fills | A press where the pointer is would move it. A segment before the first thumb or after the last, or either fill, would have the thumb come there |
/// | `:state(dragging)` | thumbs, segments | It is being moved |
/// | `:state(active)` | thumbs | It is pointed at, moved, or focused by the keyboard |
/// | `:state(joined-start)`, `:state(joined-end)` | thumbs | The one before it, or after it, has the same value |
/// | `:state(vertical)` | the slider | It goes up |
///
/// A press between two thumbs takes both, and what is between them keeps its
/// length; Shift with the arrow keys moves them so too. A press anywhere else
/// brings the nearest thumb. All of the slider's own box hears it, so its
/// `height` is how far from the track a press can be. Thumbs go by its size,
/// so the track should be as long.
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
#[derive(Debug)]
#[must_use]
pub struct Slider<V: SliderValue> {
    settings: SliderSettings<V>,
    node: Div,
}

impl<V: SliderValue> Slider<V> {
    /// A slider that sets `value`, a number from 0 to 100 unless its
    /// [`min`](SliderBuilder::min) and [`max`](SliderBuilder::max) say
    /// otherwise, in whole [`step`](SliderBuilder::step)s, as HTML's.
    ///
    /// It is made in a component, as its signals belong to one.
    ///
    /// An array of no numbers doesn't compile:
    ///
    /// ```compile_fail,E0080
    /// use scenery_ui_primitives::Slider;
    ///
    /// let none = Slider::new([0.0_f64; 0]);
    /// ```
    pub fn new<M>(value: impl IntoBinding<M, Value = V>) -> Self {
        const {
            assert!(
                V::COUNT > 0,
                "a slider sets at least one number"
            );
        }
        Self {
            settings: SliderSettings::new(value.into_binding()),
            node: div(),
        }
    }
}

impl<V: SliderValue> SliderBuilder for Slider<V> {
    type Value = V;

    fn settings_mut(&mut self) -> &mut SliderSettings<V> {
        &mut self.settings
    }
}

impl<V: SliderValue> AsNode for Slider<V> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl<V: SliderValue> ParentBuilder for Slider<V> {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.node.children_mut()
    }
}

impl<V: SliderValue> IntoNode for Slider<V> {
    fn into_element(self) -> Element {
        let model = Rc::new(Model::new(self.settings));
        model.root().merge(self.node).into_element()
    }
}

/// What a slider's parts share.
struct Model<V: SliderValue> {
    settings: SliderSettings<V>,
    root: NodeRef,
    /// The track, if thumbs may take room of it.
    track: Option<NodeRef>,
    /// The thumb of each number, while it has one.
    thumbs: Box<[NodeRef]>,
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
    moved: bool,
}

/// The number CSS has for what is at `at`, from 1.
fn numbered(at: usize) -> u16 {
    u16::try_from(at + 1).unwrap_or(u16::MAX)
}

impl<V: SliderValue> Model<V> {
    /// Whether it is a group of sliders, rather than one.
    const SEVERAL: bool = V::COUNT != 1;

    fn new(settings: SliderSettings<V>) -> Self {
        Self {
            settings,
            root: NodeRef::new(),
            track: Self::SEVERAL.then(NodeRef::new),
            thumbs: (0..V::COUNT).map(|_| NodeRef::new()).collect(),
            active: RwSignal::new(Active::default()),
            drag: Cell::new(None),
            pressed: Cell::new(None),
        }
    }

    fn is_vertical(&self) -> bool {
        self.settings.orientation == Orientation::Vertical
    }

    /// Whether thumb `at` and the next have the same value.
    fn meets_next(&self, at: usize) -> bool {
        let value = self.settings.value.get();
        at + 1 < V::COUNT && value.number(at) == value.number(at + 1)
    }

    fn name(&self, at: usize) -> Arc<str> {
        if let Some(name) = self.settings.thumb_aria_labels.get(at) {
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
        let model = || Rc::clone(self);
        let (min_model, max_model, now_model) =
            (model(), model(), model());
        let (key_model, access_model) = (model(), model());
        let active = self.active;
        let node = node
            .role(Role::Slider)
            .focusable(true)
            .aria_orientation(self.settings.orientation)
            .aria_value_min(move || {
                min_model
                    .reach(&min_model.settings.value.get(), at)
                    .min
            })
            .aria_value_max(move || {
                max_model
                    .reach(&max_model.settings.value.get(), at)
                    .max
            })
            .aria_value_now(move || {
                now_model.settings.value.get().number(at)
            })
            .on_key(move |cx, event| key_model.key(cx, at, event))
            .on_access(move |cx, asked| {
                access_model.asked(cx, at, asked)
            })
            .on_focus(move |_, event| {
                let shown = matches!(
                    event,
                    FocusEvent::Gained { visible: true }
                );
                note(active, |a| a.focused = shown.then_some(at));
            });
        if self.settings.thumb_aria_value_text.is_none() {
            return node;
        }
        let model = model();
        node.aria_value_text(move || {
            let value = model.settings.value.get().number(at);
            let value_text =
                model.settings.thumb_aria_value_text.as_ref();
            value_text.map_or_else(String::new, |value_text| {
                value_text(value)
            })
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
        let active = self.active;
        let part = part
            .state("target", move || active.get().aimed == Some(at));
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

    /// The slider itself, for the rest to go in.
    fn root(self: &Rc<Self>) -> Div {
        let model = Rc::clone(self);
        let shared: Rc<dyn Shared> = Rc::<Self>::clone(self);
        let root = div()
            .class(css::root)
            .node_ref(self.root)
            .provide_context(InSlider(shared))
            .state("vertical", self.is_vertical())
            .on_pointer(move |cx, event| model.point(cx, event));
        if Self::SEVERAL {
            return root.role(Role::Group);
        }
        self.control(root, 0)
    }

    /// The parts of the track before, between and after several thumbs.
    fn segment(self: &Rc<Self>, at: usize) -> Div {
        let part = Part::SliderSegment(numbered(at));
        let active = self.active;
        let segment = self.stretch(part, at);
        if !(1..V::COUNT).contains(&at) {
            return segment;
        }
        let held = Some(Held::Interval(at - 1));
        segment
            .state("interval", true)
            .state("dragging", move || active.get().dragged == held)
    }

    fn at_tick(self: &Rc<Self>, part: Part, at: usize) -> Div {
        let model = Rc::clone(self);
        self.placed(self.part(part, css::tick), move || {
            let value = model.settings.ticks[at].value;
            Place::mark(model.span().fraction(value), V::COUNT)
        })
    }
}

impl<V: SliderValue> Shared for Model<V> {
    fn track(self: Rc<Self>) -> Div {
        let track = self.part(Part::SliderTrack, css::track);
        let track = if let Some(named) = self.track {
            let room = || place::track_padding(V::COUNT);
            let track = track
                .node_ref(named)
                .child((0..=V::COUNT).map(|at| self.segment(at)));
            if self.is_vertical() {
                track.padding_top(room()).padding_bottom(room())
            } else {
                track.padding_left(room()).padding_right(room())
            }
        } else {
            track
                .child(self.stretch(Part::SliderFill, 0))
                .child(self.stretch(Part::SliderFillOver, 1))
        };
        let ticks = &self.settings.ticks;
        let marks = (0..ticks.len())
            .map(|at| self.at_tick(Part::SliderTick, at));
        let labels =
            ticks.iter().enumerate().filter_map(|(at, tick)| {
                let words = Arc::clone(tick.label.as_ref()?);
                let label = self.at_tick(Part::SliderTickLabel, at);
                // Marks along the way, which the value says all of.
                let words = text(words).role(Role::GenericContainer);
                Some(label.child(words))
            });
        track.child(marks).child(labels)
    }

    fn thumb(self: Rc<Self>, made_at: &Location<'_>) -> Div {
        let free = |thumb: &NodeRef| thumb.get_untracked().is_none();
        let Some(at) = self.thumbs.iter().position(free) else {
            panic!(
                "a slider has a `SliderThumb` for each of its numbers, \
                 and the one made at {made_at} is more than its {}",
                V::COUNT
            );
        };
        let (place_model, pointer_model) =
            (Rc::clone(&self), Rc::clone(&self));
        let active = self.active;
        // The one before it may have gone while it was used.
        note(active, |a| {
            a.hovered.take_if(|on| *on == at);
            a.focused.take_if(|on| *on == at);
        });
        let part = Part::SliderThumb(numbered(at));
        let thumb = self
            .placed(self.part(part, css::thumb), move || {
                place_model.place(at)
            })
            .node_ref(self.thumbs[at])
            .state("active", move || active.get().holds(at))
            .state("target", move || {
                active.get().target.is_some_and(|it| it.moves(at))
            })
            .state("dragging", move || {
                active.get().dragged.is_some_and(|it| it.moves(at))
            })
            .on_pointer(move |_, event| {
                pointer_model.point_at(at, event)
            });
        if !Self::SEVERAL {
            return thumb;
        }
        let (start, end) = (Rc::clone(&self), Rc::clone(&self));
        let before = at.checked_sub(1);
        self.control(thumb, at)
            .aria_label(self.name(at))
            .state("joined-start", move || {
                before.is_some_and(|at| start.meets_next(at))
            })
            .state("joined-end", move || end.meets_next(at))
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
