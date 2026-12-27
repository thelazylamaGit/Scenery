//! Buttons of which one is on.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use scenery_ui::style::Part;
use scenery_ui::{
    AsNode, Binding, Child, Div, Element, EventCx, Focusgroup,
    IntoNode, NodeBuilder, NodeProps, NodeRef, ParentBuilder, Role,
    RwSignal, bind, bind_with, div,
};

use crate::on_off::without_enter;

mod css {
    scenery_ui::include_css!("radio.css");
}

type Listener<T> = Box<dyn FnMut(&mut EventCx<'_>, &T)>;

/// What a choice of one of several, such as a [`RadioGroup`], can be given
/// as. What it is decides who may change it, as for every property that is
/// [bindable](scenery_ui::IntoBindable):
///
/// - **a value** is what it starts as;
/// - **a closure** that returns one goes one way. What it returns is on and
///   nothing else, so a click shows once `on_change` has made it so;
/// - **a [`Binding`]**, from [`bind`] or [`bind_with`], goes both ways.
///
/// `M` tells the kinds apart, so callers never name it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't be what is chosen",
    note = "it takes a value that is `Clone` and `PartialEq`, a closure \
            that returns one, or a binding: `bind(signal)`"
)]
pub trait IntoChoice<M> {
    /// What is chosen.
    type Value;

    /// How the choice is read and set.
    fn into_binding(self) -> Binding<Self::Value>;
}

/// [`IntoChoice`]'s marker for values.
#[derive(Debug)]
pub struct Fixed(());

impl<T: Clone + PartialEq + Send + Sync + 'static> IntoChoice<Fixed>
    for T
{
    type Value = T;

    fn into_binding(self) -> Binding<T> {
        bind(RwSignal::new(self))
    }
}

/// [`IntoChoice`]'s marker for closures.
#[derive(Debug)]
pub struct Follows(());

impl<T, F> IntoChoice<Follows> for F
where
    T: Clone + PartialEq + 'static,
    F: Fn() -> T + 'static,
{
    type Value = T;

    fn into_binding(self) -> Binding<T> {
        bind_with(self, |_| {})
    }
}

/// [`IntoChoice`]'s marker for bindings.
#[derive(Debug)]
pub struct Bound(());

impl<T> IntoChoice<Bound> for Binding<T> {
    type Value = T;

    fn into_binding(self) -> Self {
        self
    }
}

/// A choice of one of several, by the [`Radio`]s in it: Bits UI's
/// `RadioGroup`, and HTML's radio buttons of one `name`.
///
/// Tab stops at it once, at what is chosen. The arrow keys go through the
/// others and choose the one they come to. Give it an
/// [`aria_label`](NodeBuilder::aria_label) that says what is chosen.
///
/// ```
/// use scenery_ui::{
///     NodeBuilder, ParentBuilder, RwSignal, bind, label,
/// };
/// use scenery_ui_primitives::{Radio, RadioGroup};
///
/// #[derive(Clone, Copy, PartialEq)]
/// enum Fit {
///     Contain,
///     Cover,
/// }
///
/// let fit = RwSignal::new(Fit::Contain);
/// let choice = |name, fit| {
///     label().child(Radio::new(fit)).child(name)
/// };
/// let group = RadioGroup::new(bind(fit))
///     .aria_label("Fit")
///     .child(choice("Contain", Fit::Contain))
///     .child(choice("Cover", Fit::Cover));
/// # let _ = group;
/// ```
///
/// For none to be chosen at first, choose an `Option`:
/// `Radio::new(Some(fit))`.
#[must_use]
pub struct RadioGroup<T> {
    node: Div,
    chosen: Binding<T>,
    on_change: Vec<Listener<T>>,
}

/// What a group gives the radio buttons in it.
struct Group<T> {
    chosen: Binding<T>,
    on_change: Rc<RefCell<Vec<Listener<T>>>>,
}

impl<T> Clone for Group<T>
where
    Binding<T>: Clone,
{
    fn clone(&self) -> Self {
        Self {
            chosen: self.chosen.clone(),
            on_change: Rc::clone(&self.on_change),
        }
    }
}

impl<T: Clone + PartialEq + 'static> RadioGroup<T> {
    /// A group in which what has the value `chosen` is on: a value to
    /// start with, a closure that returns one, or a binding, by `bind` or
    /// `bind_with`. See [`IntoChoice`].
    pub fn new<M>(chosen: impl IntoChoice<M, Value = T>) -> Self {
        Self {
            node: div(),
            chosen: chosen.into_binding(),
            on_change: Vec::new(),
        }
    }

    /// Calls `f` when a person chooses another, with its value. What a
    /// program sets isn't told. A binding has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &T) + 'static,
    ) -> Self {
        self.on_change.push(Box::new(f));
        self
    }
}

impl<T> fmt::Debug for RadioGroup<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RadioGroup")
            .field("node", &self.node)
            .finish_non_exhaustive()
    }
}

impl<T> AsNode for RadioGroup<T> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl<T> ParentBuilder for RadioGroup<T> {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.node.children_mut()
    }
}

impl<T: Clone + PartialEq + 'static> IntoNode for RadioGroup<T> {
    fn into_element(self) -> Element {
        div()
            .focusgroup(Focusgroup::Radiogroup)
            .provide_context(Group {
                chosen: self.chosen,
                on_change: Rc::new(RefCell::new(self.on_change)),
            })
            .merge(self.node)
            .into_element()
    }
}

/// One of the buttons of a [`RadioGroup`]: HTML's `<input type="radio">`.
///
/// A stylesheet finds it as `:checked` while it is on, and what shows in it
/// only then as `::checkmark`. What is put in it goes in that. It has no
/// text, so put it in a [`label`](scenery_ui::label()), which a click on
/// chooses it too.
///
/// It can be in anything that is in the group.
///
/// # Panics
///
/// When it is put in a tree, if it is in no group whose values are of its
/// type.
#[derive(Debug)]
#[must_use]
pub struct Radio<T> {
    node: Div,
    value: T,
}

impl<T: Clone + PartialEq + 'static> Radio<T> {
    /// A radio button that chooses `value`.
    pub fn new(value: T) -> Self {
        Self { node: div(), value }
    }
}

impl<T> AsNode for Radio<T> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl<T> ParentBuilder for Radio<T> {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.node.children_mut()
    }
}

impl<T: Clone + PartialEq + 'static> IntoNode for Radio<T> {
    fn into_element(mut self) -> Element {
        let root = NodeRef::new();
        let mark = div()
            .class(css::checkmark)
            .part_of(root, Part::Checkmark)
            .child(std::mem::take(self.children_mut()));
        let value = self.value;
        let finish = move |group: Option<Group<T>>, node| {
            let Group { chosen, on_change } = group.expect(
                "a radio button is in a group of values of its type",
            );
            let (now, own) = (chosen.clone(), value.clone());
            without_enter(div())
                .class(css::radio)
                .node_ref(root)
                .role(Role::RadioButton)
                .aria_checked(move || now.get() == own)
                .on_click(move |cx| {
                    if chosen.get() == value {
                        return;
                    }
                    chosen.set(value.clone());
                    for f in &mut *on_change.borrow_mut() {
                        f(cx, &value);
                    }
                })
                .child(mark)
                .merge(node)
        };
        self.node.with_context(finish).into_element()
    }
}
