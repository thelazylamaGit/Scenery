//! What a slider sets, and how.

use std::cell::RefCell;
use std::fmt;
use std::sync::Arc;

use scenery_ui::{Binding, EventCx, Number, Orientation};

use super::value::{SliderValue, Step, Tick};

type Listener<V> = Box<dyn FnMut(&mut EventCx<'_>, V)>;
type Words = Box<dyn Fn(f64) -> String>;

/// What a thumb does to the next when it is moved up to it, or to the
/// [least gap](SliderBuilder::step_between) from it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ThumbCollision {
    /// Pushes it along, and that one the next. They stay where they were
    /// pushed to.
    #[default]
    Push,
    /// Stops there, so that nobody changes one number by another: for the
    /// ends of a clip, say.
    Stop,
}

/// What a slider that sets a `V` is told by [`SliderBuilder`]'s methods.
pub struct SliderSettings<V: SliderValue> {
    pub(super) value: Binding<V>,
    pub(super) min: Option<Number>,
    pub(super) max: Option<Number>,
    pub(super) step: Step,
    pub(super) step_between: f64,
    pub(super) thumb_collision: ThumbCollision,
    pub(super) orientation: Orientation,
    pub(super) thumb_aria_labels: Vec<Arc<str>>,
    pub(super) ticks: Vec<Tick>,
    pub(super) thumb_aria_value_text: Option<Words>,
    pub(super) on_change: RefCell<Vec<Listener<V>>>,
    pub(super) on_commit: RefCell<Vec<Listener<V>>>,
}

impl<V: SliderValue> SliderSettings<V> {
    pub(super) fn new(value: Binding<V>) -> Self {
        Self {
            value,
            min: None,
            max: None,
            step: Step::default(),
            step_between: 0.0,
            thumb_collision: ThumbCollision::default(),
            orientation: Orientation::Horizontal,
            thumb_aria_labels: Vec::new(),
            ticks: Vec::new(),
            thumb_aria_value_text: None,
            on_change: RefCell::default(),
            on_commit: RefCell::default(),
        }
    }
}

impl<V: SliderValue> fmt::Debug for SliderSettings<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SliderSettings")
            .field("thumbs", &V::COUNT)
            .field("min", &self.min)
            .field("max", &self.max)
            .field("step", &self.step)
            .field("step_between", &self.step_between)
            .field("thumb_collision", &self.thumb_collision)
            .field("orientation", &self.orientation)
            .finish_non_exhaustive()
    }
}

/// How a slider is set up, whatever it looks like: the methods of this
/// crate's [`Slider`](super::Slider), and of any made on it.
///
/// One made on it has them by saying where its settings are, as with
/// [`Styled`](scenery_ui::style::Styled).
pub trait SliderBuilder: Sized {
    /// What it sets.
    type Value: SliderValue;

    /// Its settings, to change.
    fn settings_mut(&mut self) -> &mut SliderSettings<Self::Value>;

    /// This slider, going from `min`: a number, or a closure that returns
    /// one, called again when a signal it read changes. Unless it is set
    /// it is 0, or the first of the [stops](Step::Stops).
    fn min(mut self, min: impl Into<Number>) -> Self {
        self.settings_mut().min = Some(min.into());
        self
    }

    /// This slider, going to `max`. Takes what [`min`](Self::min) does.
    /// Unless it is set it is 100, or the last of the
    /// [stops](Step::Stops).
    ///
    /// A value past either end is shown there, and stays as it is until a
    /// person changes it.
    fn max(mut self, max: impl Into<Number>) -> Self {
        self.settings_mut().max = Some(max.into());
        self
    }

    /// This slider, with only the values `step` allows: those that far
    /// apart, [`Step::Any`], or those in an array or a `Vec`. Unless it is
    /// set they are 1 apart.
    fn step(mut self, step: impl Into<Step>) -> Self {
        self.settings_mut().step = step.into();
        self
    }

    /// This slider, whose thumbs stay at least `gap` apart. Without it
    /// they can have the same value, but never pass each other.
    fn step_between(mut self, gap: f64) -> Self {
        self.settings_mut().step_between = gap.max(0.0);
        self
    }

    /// This slider, whose thumbs [push](ThumbCollision::Push) each other
    /// along, as they do by default, or [stop](ThumbCollision::Stop). It is
    /// the same for a drag, keys and assistive technology.
    fn thumb_collision(mut self, collision: ThumbCollision) -> Self {
        self.settings_mut().thumb_collision = collision;
        self
    }

    /// This slider, across, or up from its least at the bottom.
    fn orientation(mut self, orientation: Orientation) -> Self {
        self.settings_mut().orientation = orientation;
        self
    }

    /// This slider, whose thumbs assistive technology calls `labels`, from
    /// the first. It calls the others by their place: "Minimum" and
    /// "Maximum" of two, or "Value 1 of 3".
    ///
    /// For several thumbs. One is called as the slider is, by its
    /// [`aria_label`](scenery_ui::NodeBuilder::aria_label).
    fn thumb_aria_labels<L: Into<Arc<str>>>(
        mut self,
        labels: impl IntoIterator<Item = L>,
    ) -> Self {
        self.settings_mut().thumb_aria_labels =
            labels.into_iter().map(Into::into).collect();
        self
    }

    /// This slider, with what `text` returns for a thumb's value said by
    /// assistive technology, and not written: "3 seconds", say.
    fn thumb_aria_value_text<L: Into<String>>(
        mut self,
        text: impl Fn(f64) -> L + 'static,
    ) -> Self {
        self.settings_mut().thumb_aria_value_text =
            Some(Box::new(move |value| text(value).into()));
        self
    }

    /// This slider, with a mark at each of `ticks`: numbers, or pairs of a
    /// number and what is written by it. They only show: for thumbs to go
    /// to them alone, give the same numbers to [`step`](Self::step).
    fn ticks<T: Into<Tick>>(
        mut self,
        ticks: impl IntoIterator<Item = T>,
    ) -> Self {
        self.settings_mut().ticks =
            ticks.into_iter().map(Into::into).collect();
        self
    }

    /// Calls `f` with the value each time a person changes it, so all the
    /// way through a drag: HTML's `input` event. What a program sets isn't
    /// told. A binding has been set by then.
    fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, Self::Value) + 'static,
    ) -> Self {
        self.settings_mut().on_change.get_mut().push(Box::new(f));
        self
    }

    /// Calls `f` with the value when a person is done changing it: when a
    /// thumb is let go of somewhere else, or at each key. HTML's `change`
    /// event, for what is to happen once, such as a step to undo.
    fn on_commit(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, Self::Value) + 'static,
    ) -> Self {
        self.settings_mut().on_commit.get_mut().push(Box::new(f));
        self
    }
}
