//! The box that holds other nodes, and the HTML elements that are one.

use scenery_ui_style::Tag;

use super::{
    Child, Element, ElementKind, IntoNode, NodeBuilder, NodeProps,
    ParentBuilder,
};
use crate::bindable::IntoBindable;
use crate::event::EventCx;
use crate::popup::{Kind, Popover};
#[cfg(feature = "reactive")]
use crate::reactive::context::Finish;

/// An empty box to put other nodes in.
pub fn div() -> Div {
    Div::default()
}

/// A box that holds other nodes, as HTML's `div`; made with [`div`].
#[derive(Debug, Default)]
#[must_use]
pub struct Div {
    pub(crate) props: NodeProps,
    pub(crate) children: Vec<Child>,
}

holds_props!(Div);

impl Div {
    /// This div, there only while it is open, and then over everything
    /// in its window: HTML's `popover`. `popover` is what closes it.
    ///
    /// It stays where it is in the tree, so it inherits from what it is
    /// in, whose handlers hear its events, but nothing it is in clips or
    /// scrolls it. Closed, it is `display: none`; open, it is
    /// `position: fixed` in the middle of the window, unless its style
    /// says otherwise. `:popover-open` and `::backdrop` style it.
    ///
    /// [`popover_target`](NodeBuilder::popover_target) has a button open it, or
    /// [`open`](Self::open) a signal, or
    /// [`Ui::show_popover`](crate::Ui::show_popover) anything.
    pub fn popover(mut self, popover: Popover) -> Self {
        self.props.set_popup(Kind::Popover(popover));
        self
    }

    /// This popover, open or not: a `bool` to start with, a closure that
    /// returns one, called again when a signal it read changes, or a
    /// binding, which is also set when it closes by itself:
    /// `open(bind(shown))`. See [`IntoBindable`].
    ///
    /// A div that isn't said to be a [`popover`](Self::popover) becomes
    /// a [`Popover::Auto`].
    pub fn open<M>(
        mut self,
        open: impl IntoBindable<bool, M>,
    ) -> Self {
        self.props.set_open(open.into_bindable().0);
        self
    }

    /// Calls `f` when this popover has opened or closed, by whatever
    /// did it, with whether it is open now.
    pub fn on_toggle(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.props.add_handler(|h| h.on_toggle(f));
        self
    }

    /// This div, giving `context` to all in it that ask for one of its type
    /// by [`with_context`](Self::with_context), however deep they are and
    /// whenever they are put there.
    ///
    /// For the root of a component made of several parts, so that whoever
    /// puts them together needn't pass anything from one to the other.
    #[cfg(feature = "reactive")]
    pub fn provide_context<T: 'static>(mut self, context: T) -> Self {
        let extra = self.props.extra.get_or_insert_default();
        extra.contexts.push(Box::new(context));
        self
    }

    /// This div, finished by `finish` when it is put in a tree. That is
    /// given the `T` the nearest of the nodes it is in
    /// [provides](Self::provide_context), or `None`, and this div with all
    /// that was set on it.
    ///
    /// For a part of a component, which is made before what it goes in.
    /// `finish` runs once, so what the part shows is to follow signals.
    /// With [`merge`](ParentBuilder::merge) what is set here goes under what
    /// the part's user set.
    ///
    /// ```
    /// use scenery_ui::{
    ///     Div, IntoNode, NodeBuilder, ParentBuilder, RwSignal, div,
    /// };
    ///
    /// /// What a set of tabs shares with those in it.
    /// #[derive(Clone, Copy)]
    /// struct Tabs {
    ///     chosen: RwSignal<u32>,
    /// }
    ///
    /// fn tabs() -> Div {
    ///     div().provide_context(Tabs {
    ///         chosen: RwSignal::new(0),
    ///     })
    /// }
    ///
    /// fn tab(number: u32) -> Div {
    ///     div().with_context(move |tabs: Option<Tabs>, tab| {
    ///         let chosen = tabs.expect("a tab is in tabs").chosen;
    ///         div()
    ///             .focusable(true)
    ///             .aria_selected(move || chosen.get() == number)
    ///             .on_click(move |_| chosen.set(number))
    ///             .merge(tab)
    ///     })
    /// }
    ///
    /// fn view() -> impl IntoNode {
    ///     tabs().child(tab(0).child("One")).child(tab(1).child("Two"))
    /// }
    /// # let mut h = scenery_ui::harness::Harness::new();
    /// # let root = h.root();
    /// # h.ui_mut().mount_view(root, view).unwrap();
    /// ```
    #[cfg(feature = "reactive")]
    pub fn with_context<T: Clone + 'static>(
        mut self,
        finish: impl FnOnce(Option<T>, Self) -> Self + 'static,
    ) -> Self {
        let extra = self.props.extra.get_or_insert_default();
        extra.finishes.push(Finish::new(finish));
        self
    }
}

impl ParentBuilder for Div {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        &mut self.children
    }
}

impl IntoNode for Div {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Div,
            props: self.props,
            children: self.children,
        }
    }
}

/// A heading of the first level, as HTML's `h1`: what a window is about.
///
/// It has no look of its own. A stylesheet's `h1 { .. }` gives all of
/// them one.
pub fn h1() -> Div {
    div().tag(Tag::H1)
}

/// A heading of the second level, as HTML's `h2`.
///
/// It has no look of its own. A stylesheet's `h2 { .. }` gives all of
/// them one.
pub fn h2() -> Div {
    div().tag(Tag::H2)
}

/// A heading of the third level, as HTML's `h3`.
///
/// It has no look of its own. A stylesheet's `h3 { .. }` gives all of
/// them one.
pub fn h3() -> Div {
    div().tag(Tag::H3)
}

/// A heading of the fourth level, as HTML's `h4`.
///
/// It has no look of its own. A stylesheet's `h4 { .. }` gives all of
/// them one.
pub fn h4() -> Div {
    div().tag(Tag::H4)
}

/// A heading of the fifth level, as HTML's `h5`.
///
/// It has no look of its own. A stylesheet's `h5 { .. }` gives all of
/// them one.
pub fn h5() -> Div {
    div().tag(Tag::H5)
}

/// A heading of the sixth level, as HTML's `h6`.
///
/// It has no look of its own. A stylesheet's `h6 { .. }` gives all of
/// them one.
pub fn h6() -> Div {
    div().tag(Tag::H6)
}

/// A line between two things, as HTML's `hr`.
///
/// It has no look of its own. A stylesheet's `hr { .. }` gives all of
/// them one.
pub fn hr() -> Div {
    div().tag(Tag::Hr)
}

/// An item of a [`ul`], as HTML's `li`, without a bullet.
///
/// It has no look of its own. A stylesheet's `li { .. }` gives all of
/// them one.
pub fn li() -> Div {
    div().tag(Tag::Li)
}

/// A paragraph, as HTML's `p`.
///
/// It has no look of its own. A stylesheet's `p { .. }` gives all of
/// them one.
pub fn p() -> Div {
    div().tag(Tag::P)
}

/// A list of [`li`]s, as HTML's `ul`.
///
/// It has no look of its own. A stylesheet's `ul { .. }` gives all of
/// them one.
pub fn ul() -> Div {
    div().tag(Tag::Ul)
}
