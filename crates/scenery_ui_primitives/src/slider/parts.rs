//! What a slider is put together from. Each part is made before the slider
//! it goes in, and finds it when it is put there.

use std::panic::Location;
use std::rc::Rc;

use scenery_ui::{
    AsNode, Child, Div, Element, IntoNode, NodeProps, ParentBuilder,
    div,
};

/// What a slider does for its parts, whatever it sets.
pub(super) trait Shared {
    /// What the thumbs go along, with what shows on it.
    fn track(self: Rc<Self>) -> Div;

    /// The thumb of the first number that has none.
    ///
    /// # Panics
    ///
    /// If each has one, naming `made_at`.
    fn thumb(self: Rc<Self>, made_at: &Location<'_>) -> Div;
}

/// How a slider's parts find it.
#[derive(Clone)]
pub(super) struct InSlider(pub(super) Rc<dyn Shared>);

/// A part, until it is put in a slider.
#[derive(Debug)]
struct SliderPart {
    node: Div,
    made_at: &'static Location<'static>,
}

impl SliderPart {
    #[track_caller]
    fn new() -> Self {
        Self {
            node: div(),
            made_at: Location::caller(),
        }
    }

    /// The part called `name`, with what `make` gives it once it is in a
    /// slider, under what its user set. `make` is told where it was made.
    fn into_element(
        self,
        name: &'static str,
        make: impl FnOnce(Rc<dyn Shared>, &Location<'_>) -> Div + 'static,
    ) -> Element {
        let Self { node, made_at } = self;
        let node =
            node.with_context(move |slider: Option<InSlider>, node| {
                let Some(InSlider(slider)) = slider else {
                    panic!(
                        "a `{name}` goes in a `Slider`, and the one made \
                         at {made_at} is in none"
                    );
                };
                make(slider, made_at).merge(node)
            });
        node.into_element()
    }
}

/// What a [`Slider`](super::Slider)'s thumbs go along.
///
/// It makes what a browser would: `::slider-fill` and
/// `::slider-fill-over`, or with several thumbs each
/// `::slider-segment(n)`, then the marks of the slider's
/// [`ticks`](super::SliderBuilder::ticks). What is put in it is over those.
///
/// # Panics
///
/// When put in a tree, if it isn't in a slider.
#[derive(Debug)]
#[must_use]
pub struct SliderTrack {
    part: SliderPart,
}

impl SliderTrack {
    /// A track for the slider it is put in.
    #[track_caller]
    #[expect(
        clippy::new_without_default,
        reason = "a default would name no caller in its panic"
    )]
    pub fn new() -> Self {
        Self {
            part: SliderPart::new(),
        }
    }
}

impl AsNode for SliderTrack {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.part.node.props_mut()
    }
}

impl ParentBuilder for SliderTrack {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.part.node.children_mut()
    }
}

impl IntoNode for SliderTrack {
    fn into_element(self) -> Element {
        self.part
            .into_element("SliderTrack", |slider, _| slider.track())
    }
}

/// What is dragged along a [`Slider`](super::Slider).
///
/// The first in a slider sets its first number, the next its second, and so
/// on. One that is put in later, as by [`show`](scenery_ui::show), sets the
/// first number that has no thumb then.
///
/// What is put in it moves with it, such as a label. It is positioned, so
/// that a stylesheet can place that by its edges:
///
/// ```
/// use scenery_ui::{NodeBuilder, ParentBuilder, RwSignal, bind, div};
/// use scenery_ui_primitives::{Slider, SliderThumb, SliderTrack};
///
/// mod css {
///     scenery_ui::css!(
///         ".label {
///            position: absolute;
///            bottom: 100%;
///            left: 50%;
///            translate: -50%;
///            visibility: hidden;
///          }
///          .thumb:state(active) .label { visibility: visible; }"
///     );
/// }
///
/// # let owner = scenery_ui::harness::Harness::new();
/// let volume = RwSignal::new(80.0);
/// let slider = Slider::new(bind(volume))
///     .child(SliderTrack::new())
///     .child(
///         SliderThumb::new().class(css::thumb).child(
///             div()
///                 .class(css::label)
///                 .child(move || volume.get().to_string()),
///         ),
///     );
/// # let _ = slider;
/// ```
///
/// # Panics
///
/// When put in a tree, if it isn't in a slider, or each of the slider's
/// numbers has a thumb.
#[derive(Debug)]
#[must_use]
pub struct SliderThumb {
    part: SliderPart,
}

impl SliderThumb {
    /// A thumb for the slider it is put in.
    #[track_caller]
    #[expect(
        clippy::new_without_default,
        reason = "a default would name no caller in its panic"
    )]
    pub fn new() -> Self {
        Self {
            part: SliderPart::new(),
        }
    }
}

impl AsNode for SliderThumb {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.part.node.props_mut()
    }
}

impl ParentBuilder for SliderThumb {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.part.node.children_mut()
    }
}

impl IntoNode for SliderThumb {
    fn into_element(self) -> Element {
        self.part.into_element("SliderThumb", |slider, made_at| {
            slider.thumb(made_at)
        })
    }
}
