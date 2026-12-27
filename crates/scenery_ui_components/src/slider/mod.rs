//! A slider with a look.

use std::rc::Rc;

use scenery_ui::{
    AsNode, Binding, Div, Element, IntoNode, NodeBuilder, NodeProps,
    NodeRef, ParentBuilder, Role, div, text,
};
use scenery_ui_primitives::{
    self as primitives, IntoSliderValue, SliderBuilder,
    SliderSettings, SliderThumb, SliderTrack, SliderValue,
};

mod css {
    scenery_ui::include_css!("slider.css");
}

const LABEL: &str = "thumb-label";

/// HTML's `<input type="range">`, or Open UI's `<rangegroup>`, with the
/// theme's look: it sets a number, or an array with a thumb for each of its
/// numbers.
///
/// It behaves as [`scenery_ui_primitives::Slider`], which it is made of,
/// and is set up by the same [methods](SliderBuilder):
///
/// ```
/// use scenery_ui::{NodeBuilder, RwSignal, bind};
/// use scenery_ui_components::{Slider, SliderBuilder};
///
/// let trim = RwSignal::new([1.5, 8.0]);
/// let trim = Slider::new(bind(trim))
///     .aria_label("Trim")
///     .thumb_aria_labels(["Start", "End"])
///     .max(10.0)
///     .step(0.1)
///     .step_between(0.5)
///     .thumb_label(|value| format!("{value:.1}s"));
/// # let _ = trim;
/// ```
///
/// It is as wide as what it is in, or as tall if it goes up. One thumb hangs
/// over the ends by half its size, and what is written by its ticks hangs
/// below: leave room for them with a margin.
///
/// Another look is rules for its [parts](primitives::Slider), and for
/// `::part(thumb-label)`, which [`thumb_label`](Self::thumb_label) adds:
///
/// ```css
/// .loud::slider-fill { background: var(--destructive); }
///
/// /* What a press would move, and what is being moved. */
/// .loud::slider-thumb:state(target) { background: white; }
/// .loud::slider-segment:state(dragging) { background: white; }
/// ```
///
/// Segments are drawn in their `color`, and thicken in it when used. How far
/// from the track it can be pressed is its own `height`, or its `width` if it
/// goes up. These variables, set on it, are for the rest:
///
/// | Variable | For |
/// | --- | --- |
/// | `--slider-track` | How thick its track is |
/// | `--slider-thumb-width`, `--slider-thumb-height` | How large its thumbs are |
/// | `--slider-thumb-radius` | How round they are |
/// | `--slider-thumb-room` | How much of the track each of several takes: its size, so that those at one value lie side by side. With `0px` they cover each other |
#[derive(Debug)]
#[must_use]
pub struct Slider<V: SliderValue> {
    slider: primitives::Slider<V>,
    value: Binding<V>,
    label: Option<Label>,
}

/// What is written by a thumb for its value.
struct Label(Rc<dyn Fn(f64) -> String>);

impl std::fmt::Debug for Label {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str("a label")
    }
}

impl<V: SliderValue> Slider<V> {
    /// A slider that sets `value`: a number from 0 to 100 unless its
    /// [`min`](SliderBuilder::min) and [`max`](SliderBuilder::max) say
    /// otherwise.
    ///
    /// It is made in a component, as its signals belong to one.
    pub fn new<M>(value: impl IntoSliderValue<M, Value = V>) -> Self {
        let value = value.into_binding();
        Self {
            slider: primitives::Slider::new(value.clone())
                .class(css::slider)
                .parts(&[LABEL]),
            value,
            label: None,
        }
    }

    /// This slider, with what `label` returns for a thumb's value written by
    /// the thumb while it is pointed at, moved or focused by the keyboard.
    ///
    /// Assistive technology says it for the value too. For that to be
    /// something else, set
    /// [`thumb_aria_value_text`](SliderBuilder::thumb_aria_value_text)
    /// after it.
    pub fn thumb_label<L: Into<String>>(
        mut self,
        label: impl Fn(f64) -> L + 'static,
    ) -> Self {
        let label: Rc<dyn Fn(f64) -> String> =
            Rc::new(move |value| label(value).into());
        let value_text = Rc::clone(&label);
        self.label = Some(Label(label));
        self.thumb_aria_value_text(move |value| value_text(value))
    }
}

impl<V: SliderValue> SliderBuilder for Slider<V> {
    type Value = V;

    fn settings_mut(&mut self) -> &mut SliderSettings<V> {
        self.slider.settings_mut()
    }
}

impl<V: SliderValue> AsNode for Slider<V> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.slider.props_mut()
    }
}

impl<V: SliderValue> IntoNode for Slider<V> {
    fn into_element(self) -> Element {
        let slider = self.slider.child(SliderTrack::new());
        let thumbs = 0..V::COUNT;
        let Some(Label(label)) = self.label else {
            let thumbs = thumbs.map(|_| SliderThumb::new());
            return slider.child(thumbs).into_element();
        };
        let root = NodeRef::new();
        let thumbs = thumbs.map(|at| {
            let (value, label) =
                (self.value.clone(), Rc::clone(&label));
            let words = move || label(value.get().number(at));
            SliderThumb::new()
                .class(css::thumb)
                .child(thumb_label(root, words))
        });
        slider.node_ref(root).child(thumbs).into_element()
    }
}

fn thumb_label(
    slider: NodeRef,
    words: impl Fn() -> String + 'static,
) -> Div {
    // Said for the thumb's value already.
    let words = text(words).role(Role::GenericContainer);
    div().class(css::label).part_of(slider, LABEL).child(words)
}
