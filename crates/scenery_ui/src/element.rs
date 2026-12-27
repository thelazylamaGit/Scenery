//! Describing nodes before they are made: the builders and [`IntoNode`].

#[cfg(feature = "reactive")]
use std::any::Any;
use std::borrow::Cow;
use std::fmt;
#[cfg(feature = "reactive")]
use std::rc::Rc;
use std::sync::Arc;

use accesskit::{Orientation, Role, Toggled};
use scenery_render::DisplayList;
#[cfg(feature = "reactive")]
use scenery_ui_style::Part;
use scenery_ui_style::{AsNode, Declaration, StyleTarget, Tag};
#[cfg(feature = "reactive")]
use scenery_ui_style::{Follow, FollowTarget};
use ui_events::keyboard::KeyboardEvent;
use ui_events::pointer::PointerEvent;

use crate::access::{Access, AccessEvent, RangePart};
#[cfg(feature = "text-input")]
use crate::bindable::Bindable;
use crate::bindable::{IntoBindable, Source};
#[cfg(feature = "text-input")]
use crate::edit::Lines;
use crate::event::{
    DragEvent, EventCx, FocusEvent, Handlers, InterestEvent,
    ScrollEvent, TextEvent,
};
#[cfg(feature = "text-input")]
use crate::field::Field;
use crate::flags::Flags;
use crate::focusgroup::Focusgroup;
#[cfg(feature = "reactive")]
use crate::popup::PopoverTargetAction;
use crate::popup::{ClosedBy, Kind, Popover, Popup};
#[cfg(feature = "reactive")]
use crate::reactive::{
    NodeRef,
    binding::{Bound, Relation},
    context::Finish,
    region::{Contents, remade},
};
use crate::style::{Class, Style, Styled};
use crate::widget::{PaintCx, Widget};
#[cfg(feature = "reactive")]
use crate::{bindable::Binding, reactive::untrack};

/// A node not yet in a [`Ui`](crate::Ui), with its children: what the
/// builders make, and what [`Ui::mount`](crate::Ui::mount) puts in.
pub struct Element {
    pub(crate) kind: ElementKind,
    pub(crate) props: NodeProps,
    pub(crate) children: Vec<Child>,
}

/// The properties every kind of node has: its style, classes, handlers and
/// what assistive technology is told.
///
/// The methods of [`Styled`] and [`NodeBuilder`] change these. A control
/// made on a node gives them out with [`AsNode`].
#[derive(Debug, Default)]
pub struct NodeProps {
    pub(crate) style: Style,
    pub(crate) classes: Vec<Class>,
    pub(crate) handlers: Handlers,
    /// State it starts with: focusable, a focus scope, disabled.
    pub(crate) flags: Flags,
    /// Which of those were set, on or off, to go over another's.
    pub(crate) explicit_flags: Flags,
    pub(crate) access: Access,
    /// The element it is, if not what its kind is.
    pub(crate) tag: Option<Tag>,
    /// How it opens over the others, if it does.
    pub(crate) popup: Option<Popup>,
    /// What few nodes have, apart so that the rest are small.
    pub(crate) extra: Option<Box<Extra>>,
    /// What of it follows signals.
    #[cfg(feature = "reactive")]
    pub(crate) bindings: Vec<Bound>,
}

/// What few nodes have.
#[derive(Debug, Default)]
pub(crate) struct Extra {
    /// What names it.
    #[cfg(feature = "reactive")]
    pub(crate) refs: Vec<NodeRef>,
    /// The root of the component it is a part of, and which it is.
    #[cfg(feature = "reactive")]
    pub(crate) part_of: Option<(NodeRef, Part)>,
    /// What parts of it may be called, besides CSS's own.
    pub(crate) part_names: &'static [&'static str],
    /// What `:state()` finds it in.
    pub(crate) states: Vec<&'static str>,
    /// How the arrow keys go through what is in it.
    pub(crate) focusgroup: Option<Focusgroup>,
    /// What shows while it has interest.
    pub(crate) tooltip: Option<Tooltip>,
    /// What those in it can ask for.
    #[cfg(feature = "reactive")]
    pub(crate) contexts: Vec<Box<dyn Any>>,
    /// What it is still to be given, when it is put in a tree.
    #[cfg(feature = "reactive")]
    pub(crate) finishes: Vec<Finish>,
}

impl Extra {
    /// Has what `over` says go over this.
    fn merge(&mut self, over: Self) {
        #[cfg(feature = "reactive")]
        {
            self.refs.extend(over.refs);
            self.part_of = over.part_of.or(self.part_of);
            self.contexts.extend(over.contexts);
            self.finishes.extend(over.finishes);
        }
        if !over.part_names.is_empty() {
            self.part_names = over.part_names;
        }
        self.focusgroup = over.focusgroup.or(self.focusgroup);
        self.tooltip = over.tooltip.or(self.tooltip.take());
        self.states.retain(|state| !over.states.contains(state));
        self.states.extend(over.states);
    }
}

impl StyleTarget for NodeProps {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    fn declare(&mut self, declaration: Declaration) {
        #[cfg(feature = "reactive")]
        self.bindings.retain_mut(|bound| bound.leave(&declaration));
        self.style.replace(declaration);
    }
}

#[cfg(feature = "reactive")]
impl FollowTarget for NodeProps {
    fn follow(&mut self, follow: Follow) {
        self.bindings.retain_mut(|b| b.leave_to(&follow));
        self.bindings.push(Bound::Style(follow));
    }
}

impl NodeProps {
    /// Has `add` add to its handlers.
    fn add_handler(
        &mut self,
        add: impl FnOnce(Handlers) -> Handlers,
    ) {
        self.handlers = add(std::mem::take(&mut self.handlers));
    }

    fn merge_style(&mut self, style: Style) {
        #[cfg(feature = "reactive")]
        for declaration in style.declarations() {
            self.bindings
                .retain_mut(|bound| bound.leave(declaration));
        }
        self.style.merge(style);
    }

    /// Has all that `over` sets go over this.
    fn merge(&mut self, over: Self) {
        self.merge_style(over.style);
        #[cfg(feature = "reactive")]
        {
            let states =
                over.extra.as_ref().map_or(&[][..], |e| &e.states);
            self.bindings.retain_mut(|mine| {
                !mine.is_fixed_by(
                    &over.access,
                    over.explicit_flags,
                    states,
                ) && over
                    .bindings
                    .iter()
                    .all(|bound| mine.leave_to_bound(bound))
            });
            if over.popup.is_some() {
                self.bindings
                    .retain(|b| !matches!(b, Bound::Open(_)));
            }
            self.bindings.extend(over.bindings);
        }
        for class in over.classes {
            self.add_class(class);
        }
        self.handlers.append(over.handlers);
        self.flags =
            self.flags.difference(over.explicit_flags) | over.flags;
        self.explicit_flags |= over.explicit_flags;
        self.access =
            std::mem::take(&mut self.access).merge(over.access);
        self.tag = over.tag.or(self.tag);
        self.popup = over.popup.or(self.popup);
        match (&mut self.extra, over.extra) {
            (Some(extra), Some(over)) => extra.merge(*over),
            (extra @ None, over) => *extra = over,
            (Some(_), None) => {}
        }
    }

    #[cfg(feature = "reactive")]
    fn bound(mut self, bound: Bound) -> Self {
        self.bindings.push(bound);
        self
    }

    fn add_class(&mut self, class: Class) {
        #[cfg(feature = "reactive")]
        self.leave_class(class);
        if !self.classes.contains(&class) {
            self.classes.push(class);
        }
    }

    fn add_class_if(&mut self, condition: Condition, class: Class) {
        #[cfg(feature = "reactive")]
        self.leave_class(class);
        #[cfg(feature = "reactive")]
        if let Some(holds) = condition.follows {
            self.bindings.push(Bound::Class(class, holds));
            return;
        }
        if condition.holds {
            self.add_class(class);
        } else {
            self.classes.retain(|held| *held != class);
        }
    }

    /// Leaves whether it has `class` to what says so next.
    #[cfg(feature = "reactive")]
    fn leave_class(&mut self, class: Class) {
        self.bindings.retain(
            |b| !matches!(b, Bound::Class(c, _) if *c == class),
        );
    }

    fn set_state(&mut self, name: &'static str, on: Condition) {
        #[cfg(feature = "reactive")]
        {
            self.bindings.retain(
                |b| !matches!(b, Bound::State(n, _) if *n == name),
            );
            if let Some(on) = on.follows {
                self.bindings.push(Bound::State(name, on));
                return;
            }
        }
        let states = &mut self.extra.get_or_insert_default().states;
        states.retain(|held| *held != name);
        if on.holds {
            states.push(name);
        }
    }

    fn set_disabled(&mut self, disabled: Condition) {
        #[cfg(feature = "reactive")]
        {
            self.bindings
                .retain(|b| !matches!(b, Bound::Disabled(_)));
            if let Some(disabled) = disabled.follows {
                self.bindings.push(Bound::Disabled(disabled));
                return;
            }
        }
        self.set_flag(Flags::DISABLED, disabled.holds);
    }

    fn set_label(&mut self, label: Content) {
        #[cfg(feature = "reactive")]
        {
            self.bindings.retain(|b| !matches!(b, Bound::Label(_)));
            if let Some(label) = label.follows {
                self.bindings.push(Bound::Label(label));
                return;
            }
        }
        self.access.label = Some(label.fixed);
    }

    fn set_toggled(&mut self, toggled: Tristate) {
        #[cfg(feature = "reactive")]
        {
            self.bindings.retain(|b| !matches!(b, Bound::Toggled(_)));
            if let Some(toggled) = toggled.follows {
                self.bindings.push(Bound::Toggled(toggled));
                return;
            }
        }
        self.access.toggled = Some(toggled.fixed);
    }

    fn set_selected(&mut self, selected: Condition) {
        #[cfg(feature = "reactive")]
        {
            self.bindings
                .retain(|b| !matches!(b, Bound::Selected(_)));
            if let Some(selected) = selected.follows {
                self.bindings.push(Bound::Selected(selected));
                return;
            }
        }
        self.access.selected = Some(selected.holds);
    }

    /// Has it say `number` of the one it is for.
    fn set_range(&mut self, what: RangePart, number: Number) {
        #[cfg(feature = "reactive")]
        {
            self.bindings.retain(
                |b| !matches!(b, Bound::Range(w, _) if *w == what),
            );
            if let Some(number) = number.follows {
                self.bindings.push(Bound::Range(what, number));
                return;
            }
        }
        let access = std::mem::take(&mut self.access);
        self.access = what.say(access, number.fixed);
    }

    fn set_value_text(&mut self, text: Content) {
        #[cfg(feature = "reactive")]
        {
            self.bindings
                .retain(|b| !matches!(b, Bound::ValueText(_)));
            if let Some(text) = text.follows {
                self.bindings.push(Bound::ValueText(text));
                return;
            }
        }
        let access = std::mem::take(&mut self.access);
        self.access = access.value_text(text.fixed);
    }

    /// Has it open as `kind`, keeping whether it is.
    fn set_popup(&mut self, kind: Kind) {
        let open = self.popup.is_some_and(|popup| popup.open);
        self.popup = Some(Popup { kind, open });
    }

    /// Has it open and close by `open`; as a popover, if it isn't said
    /// to be anything.
    fn set_open(&mut self, open: Source<bool>) {
        let popup = self.popup.get_or_insert(Popup {
            kind: Kind::Popover(Popover::Auto),
            open: false,
        });
        #[cfg(feature = "reactive")]
        self.bindings.retain(|b| !matches!(b, Bound::Open(_)));
        match open {
            Source::Fixed(open) => popup.open = open,
            #[cfg(feature = "reactive")]
            Source::Follows(open) => {
                self.bindings.push(Bound::Open(open.into()));
            }
            #[cfg(feature = "reactive")]
            Source::Bound(binding) => self.bind_open(binding),
        }
    }

    /// Has whether it is open and `binding` stay the same.
    #[cfg(feature = "reactive")]
    fn bind_open(&mut self, binding: Binding<bool>) {
        let Binding { get, set } = binding;
        let kept = Rc::clone(&get);
        let handlers = Handlers::new().on_toggle(move |cx, open| {
            if untrack(|| kept()) == open {
                return;
            }
            set(open);
            let kept = untrack(|| kept());
            if kept != open {
                let node = cx.node();
                // It wouldn't have it so.
                cx.defer(move |ui| ui.want_open(node, kept, false));
            }
        });
        // First, so that other handlers find it set.
        let others = std::mem::replace(&mut self.handlers, handlers);
        self.handlers.append(others);
        self.bindings.push(Bound::Open(get));
    }

    /// Has it relate to `node` as `relation`, and to no other so.
    #[cfg(feature = "reactive")]
    fn relate(&mut self, relation: Relation, node: NodeRef) {
        self.bindings.retain(
            |b| !matches!(b, Bound::Related(r, _) if *r == relation),
        );
        self.bindings.push(Bound::Related(relation, node));
    }

    fn set_flag(&mut self, flag: Flags, on: bool) {
        self.explicit_flags |= flag;
        self.flags = if on {
            self.flags | flag
        } else {
            self.flags.difference(flag)
        };
    }
}

/// What text shows: a string, or with the `reactive` feature a closure
/// that returns one, called again when a signal it read changes.
pub struct Content {
    /// What it shows first; nothing if it follows a closure.
    fixed: Arc<str>,
    #[cfg(feature = "reactive")]
    follows: Option<Box<dyn Fn() -> Arc<str>>>,
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(feature = "reactive")]
        if self.follows.is_some() {
            return f.write_str("a closure");
        }
        self.fixed.fmt(f)
    }
}

/// What a [`tooltip`](NodeBuilder::tooltip) shows: a string, or with the
/// `reactive` feature a closure that makes nodes, called when it shows and
/// again when a signal it read changes.
pub struct Tooltip(TooltipContent);

enum TooltipContent {
    Text(Arc<str>),
    #[cfg(feature = "reactive")]
    Made(Rc<dyn Fn() -> Child>),
}

impl Tooltip {
    /// What it says, if it is a string.
    pub(crate) fn text(&self) -> Option<&str> {
        match &self.0 {
            TooltipContent::Text(text) => Some(text),
            #[cfg(feature = "reactive")]
            TooltipContent::Made(_) => None,
        }
    }

    /// What goes in its node.
    pub(crate) fn make(&self) -> Child {
        match &self.0 {
            TooltipContent::Text(content) => {
                text(Arc::clone(content)).into_child()
            }
            #[cfg(feature = "reactive")]
            TooltipContent::Made(make) => remade(Rc::clone(make)),
        }
    }
}

impl fmt::Debug for Tooltip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.text() {
            Some(text) => text.fmt(f),
            None => f.write_str("a closure"),
        }
    }
}

#[cfg(feature = "reactive")]
impl<C: IntoChild, F: Fn() -> C + 'static> From<F> for Tooltip {
    fn from(make: F) -> Self {
        let make = move || make().into_child();
        Self(TooltipContent::Made(Rc::new(make)))
    }
}

macro_rules! strings {
    ($($from:ty),+) => {$(
        impl From<$from> for Content {
            fn from(content: $from) -> Self {
                Self {
                    fixed: content.into(),
                    #[cfg(feature = "reactive")]
                    follows: None,
                }
            }
        }

        impl From<$from> for Tooltip {
            fn from(text: $from) -> Self {
                Self(TooltipContent::Text(text.into()))
            }
        }

        impl IntoNode for $from {
            fn into_element(self) -> Element {
                text(self).into_element()
            }
        }
    )+};
}

strings!(&str, String, Box<str>, Arc<str>, Cow<'_, str>);

#[cfg(feature = "reactive")]
impl<V: Into<Arc<str>>, F: Fn() -> V + 'static> From<F> for Content {
    fn from(content: F) -> Self {
        Self {
            fixed: Arc::default(),
            follows: Some(Box::new(move || content().into())),
        }
    }
}

/// Text that follows what it reads: `div().child(move || ..)`.
#[cfg(feature = "reactive")]
impl<V: Into<Arc<str>>, F: Fn() -> V + 'static> IntoNode for F {
    fn into_element(self) -> Element {
        text(self).into_element()
    }
}

/// Whether something holds: a `bool`, or with the `reactive` feature a
/// closure that returns one, called again when a signal it read changes.
pub struct Condition {
    /// Whether it does, unless it follows a closure.
    holds: bool,
    #[cfg(feature = "reactive")]
    follows: Option<Box<dyn Fn() -> bool>>,
}

impl fmt::Debug for Condition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(feature = "reactive")]
        if self.follows.is_some() {
            return f.write_str("a closure");
        }
        self.holds.fmt(f)
    }
}

#[cfg(feature = "reactive")]
impl Condition {
    /// A closure that says whether it holds.
    pub(crate) fn into_closure(self) -> Box<dyn Fn() -> bool> {
        let holds = self.holds;
        self.follows.unwrap_or_else(|| Box::new(move || holds))
    }
}

impl From<bool> for Condition {
    fn from(holds: bool) -> Self {
        Self {
            holds,
            #[cfg(feature = "reactive")]
            follows: None,
        }
    }
}

#[cfg(feature = "reactive")]
impl<F: Fn() -> bool + 'static> From<F> for Condition {
    fn from(holds: F) -> Self {
        Self {
            holds: false,
            follows: Some(Box::new(holds)),
        }
    }
}

/// Whether something is on, off, or partly each: a `bool` or a
/// [`Toggled`], or with the `reactive` feature a closure that returns one,
/// called again when a signal it read changes. ARIA's "tristate".
pub struct Tristate {
    /// What it is, unless it follows a closure.
    fixed: Toggled,
    #[cfg(feature = "reactive")]
    follows: Option<Box<dyn Fn() -> Toggled>>,
}

impl fmt::Debug for Tristate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(feature = "reactive")]
        if self.follows.is_some() {
            return f.write_str("a closure");
        }
        self.fixed.fmt(f)
    }
}

impl From<Toggled> for Tristate {
    fn from(fixed: Toggled) -> Self {
        Self {
            fixed,
            #[cfg(feature = "reactive")]
            follows: None,
        }
    }
}

impl From<bool> for Tristate {
    fn from(on: bool) -> Self {
        Toggled::from(on).into()
    }
}

#[cfg(feature = "reactive")]
impl<V: Into<Toggled>, F: Fn() -> V + 'static> From<F> for Tristate {
    fn from(on: F) -> Self {
        Self {
            fixed: Toggled::False,
            follows: Some(Box::new(move || on().into())),
        }
    }
}

/// A number: an `f64`, or what becomes one, or with the `reactive` feature
/// a closure that returns one, called again when a signal it read changes.
pub struct Number {
    /// What it is, unless it follows a closure.
    fixed: f64,
    #[cfg(feature = "reactive")]
    follows: Option<Box<dyn Fn() -> f64>>,
}

impl Number {
    /// What it is now. A closure reading it follows what it does.
    ///
    /// ```
    /// use scenery_ui::{Number, RwSignal};
    ///
    /// let length = RwSignal::new(8.0);
    /// let max = Number::from(move || length.get());
    /// length.set(12.0);
    /// assert_eq!(max.get(), 12.0);
    /// assert_eq!(Number::from(3).get(), 3.0);
    /// ```
    #[must_use]
    pub fn get(&self) -> f64 {
        #[cfg(feature = "reactive")]
        if let Some(follows) = &self.follows {
            return follows();
        }
        self.fixed
    }
}

impl fmt::Debug for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(feature = "reactive")]
        if self.follows.is_some() {
            return f.write_str("a closure");
        }
        self.fixed.fmt(f)
    }
}

macro_rules! numbers {
    ($($from:ty),+) => {$(
        impl From<$from> for Number {
            fn from(number: $from) -> Self {
                Self {
                    fixed: number.into(),
                    #[cfg(feature = "reactive")]
                    follows: None,
                }
            }
        }
    )+};
}

numbers!(f64, f32, i32, u32);

#[cfg(feature = "reactive")]
impl<V: Into<f64>, F: Fn() -> V + 'static> From<F> for Number {
    fn from(number: F) -> Self {
        Self {
            fixed: 0.0,
            follows: Some(Box::new(move || number().into())),
        }
    }
}

pub(crate) enum ElementKind {
    Div,
    Text(Arc<str>),
    Custom(Box<dyn Widget>),
    Surface,
    #[cfg(feature = "text-input")]
    Field(Box<Field>),
}

impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = match &self.kind {
            ElementKind::Div => f.debug_struct("Div"),
            ElementKind::Text(content) => {
                let mut out = f.debug_struct("Text");
                out.field("content", content);
                out
            }
            ElementKind::Custom(widget) => {
                let mut out = f.debug_struct("Custom");
                out.field("widget", &widget.name());
                out
            }
            ElementKind::Surface => f.debug_struct("Surface"),
            #[cfg(feature = "text-input")]
            ElementKind::Field(_) => f.debug_struct("TextInput"),
        };
        if !self.children.is_empty() {
            out.field("children", &self.children);
        }
        out.finish_non_exhaustive()
    }
}

/// What goes in a div: a node, or with the `reactive` feature nodes that
/// come and go. Any [`IntoChild`] makes one.
pub struct Child(pub(crate) ChildKind);

pub(crate) enum ChildKind {
    Node(Element),
    #[cfg(feature = "reactive")]
    Region(Box<dyn Contents>),
}

#[cfg(feature = "reactive")]
impl Child {
    pub(crate) fn region(contents: Box<dyn Contents>) -> Self {
        Self(ChildKind::Region(contents))
    }
}

impl From<Element> for Child {
    fn from(element: Element) -> Self {
        Self(ChildKind::Node(element))
    }
}

impl fmt::Debug for Child {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            ChildKind::Node(element) => element.fmt(f),
            #[cfg(feature = "reactive")]
            ChildKind::Region(_) => {
                f.write_str("nodes that come and go")
            }
        }
    }
}

/// Anything that can go in a [`Div`]: what describes a node
/// ([`IntoNode`]), and with the `reactive` feature `show` and `each`. A
/// component that returns one of those returns `impl IntoChild`.
pub trait IntoChild {
    /// What this puts in a div.
    fn into_child(self) -> Child;
}

impl<T: IntoNode> IntoChild for T {
    fn into_child(self) -> Child {
        self.into_element().into()
    }
}

impl IntoChild for Child {
    fn into_child(self) -> Child {
        self
    }
}

/// What [`ParentBuilder::child`] takes: one of [`IntoChild`], or any number
/// of the same kind, as an array, an `Option` or an iterator.
///
/// `M` tells the two apart, so callers never name it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't go in a node",
    note = "it takes a node, text, `show` or `each`, or an array, an \
            `Option` or an iterator of one of them"
)]
pub trait IntoChildren<M> {
    /// Puts them after `children`.
    fn add_to(self, children: &mut Vec<Child>);
}

/// [`IntoChildren`]'s marker for one.
#[derive(Debug)]
pub struct One(());

impl<T: IntoChild> IntoChildren<One> for T {
    fn add_to(self, children: &mut Vec<Child>) {
        children.push(self.into_child());
    }
}

/// [`IntoChildren`]'s marker for any number.
#[derive(Debug)]
pub struct Many(());

impl<T> IntoChildren<Many> for T
where
    T: IntoIterator,
    T::Item: IntoChild,
{
    fn add_to(self, children: &mut Vec<Child>) {
        children.extend(self.into_iter().map(IntoChild::into_child));
    }
}

/// Anything that describes a node: the builders, and strings for text.
pub trait IntoNode {
    /// The node this describes.
    fn into_element(self) -> Element;
}

impl IntoNode for Element {
    fn into_element(self) -> Element {
        self
    }
}

/// The style, handlers and state every node has, whatever kind it is.
///
/// Every builder has these. A component made on a builder has them too,
/// with [`Styled`]'s and [`Tailwind`](crate::style::Tailwind)'s, once
/// [`AsNode`] says which node it is:
///
/// ```
/// use scenery_ui::style::{Styled, px};
/// use scenery_ui::{
///     AsNode, Div, Element, IntoNode, NodeBuilder, NodeProps, div,
/// };
///
/// struct Badge {
///     node: Div,
/// }
///
/// impl AsNode for Badge {
///     type Props = NodeProps;
///
///     fn props_mut(&mut self) -> &mut NodeProps {
///         self.node.props_mut()
///     }
/// }
///
/// impl IntoNode for Badge {
///     fn into_element(self) -> Element {
///         self.node.into_element()
///     }
/// }
///
/// let badge = Badge { node: div() }
///     .aria_label("3 new")
///     .border_radius(px(4.0));
/// # let _ = badge;
/// ```
///
/// Methods of your own can go on every node the same way:
///
/// ```
/// use scenery_ui::style::{Styled, px};
/// use scenery_ui::{NodeBuilder, div};
///
/// trait Card: NodeBuilder {
///     /// Looks like a card.
///     fn card(self) -> Self {
///         self.padding(px(12.0)).border_radius(px(8.0))
///     }
/// }
///
/// impl<T: NodeBuilder> Card for T {}
///
/// let panel = div().card().aria_label("Export");
/// # let _ = panel;
/// ```
pub trait NodeBuilder: Styled<Target = NodeProps> {
    /// This node with all `style` sets, over what it had. For
    /// single properties, use [`Styled`]'s methods on the
    /// builder itself.
    fn style(mut self, style: Style) -> Self {
        self.target_mut().merge_style(style);
        self
    }

    /// This node with a stylesheet's class, after those it has;
    /// or with several, or one or none: see
    /// [`include_css!`](crate::include_css).
    ///
    /// ```
    /// use scenery_ui::NodeBuilder;
    /// mod css {
    ///     scenery_ui::css!(
    ///         ".row { height: 28px; }
    ///          .selected { background: #272b34; }"
    ///     );
    /// }
    ///
    /// # let selected = true;
    /// let row = scenery_ui::div()
    ///     .class(css::row)
    ///     .class(selected.then_some(css::selected));
    /// # let _ = row;
    /// let both = scenery_ui::div()
    ///     .class([css::row, css::selected]);
    /// ```
    fn class(
        mut self,
        classes: impl IntoIterator<Item = Class>,
    ) -> Self {
        for class in classes {
            self.target_mut().add_class(class);
        }
        self
    }

    /// This node with a stylesheet's class while `condition`
    /// holds: a `bool`, or a closure, called again when a signal
    /// it read changes. The look then stays in the stylesheet,
    /// where its transitions will be too.
    fn class_if(
        mut self,
        condition: impl Into<Condition>,
        class: Class,
    ) -> Self {
        self.target_mut().add_class_if(condition.into(), class);
        self
    }

    /// This node, in a state of its own while `on` holds, which a
    /// stylesheet finds with `:state(name)`: for what CSS has no
    /// pseudo-class for, such as a number being dragged.
    ///
    /// ```
    /// use scenery_ui::{NodeBuilder, RwSignal, div};
    /// mod css {
    ///     scenery_ui::css!(
    ///         ".field:state(scrubbing) { cursor: none; }"
    ///     );
    /// }
    ///
    /// let scrubbing = RwSignal::new(false);
    /// let field = div()
    ///     .class(css::field)
    ///     .state("scrubbing", move || scrubbing.get());
    /// # let _ = field;
    /// ```
    fn state(
        mut self,
        name: &'static str,
        on: impl Into<Condition>,
    ) -> Self {
        self.target_mut().set_state(name, on.into());
        self
    }

    /// This node, a part of the component whose root is `root`,
    /// which it must be in. A stylesheet reaches it by the root's
    /// classes, without knowing what the component gave it:
    /// `.volume::slider-thumb`, or `.ink::part(area)` for those CSS
    /// has no name for.
    ///
    /// For who writes a component. Its root lists the names of the
    /// latter with [`parts`](Self::parts).
    ///
    /// ```
    /// use scenery_ui::{Div, NodeBuilder, NodeRef, ParentBuilder, div};
    /// mod css {
    ///     scenery_ui::css!(
    ///         ".ink::part(area) { border-radius: 4px; }"
    ///     );
    /// }
    ///
    /// fn color_picker() -> Div {
    ///     let root = NodeRef::new();
    ///     div()
    ///         .node_ref(root)
    ///         .parts(&["area"])
    ///         .child(div().part_of(root, "area"))
    /// }
    ///
    /// let ink = color_picker().class(css::ink);
    /// # let _ = ink;
    /// ```
    #[cfg(feature = "reactive")]
    fn part_of(
        mut self,
        root: NodeRef,
        part: impl Into<Part>,
    ) -> Self {
        let extra = self.target_mut().extra.get_or_insert_default();
        extra.part_of = Some((root, part.into()));
        self
    }

    /// This node, the root of a component whose
    /// [parts](Self::part_of) may be called `names`, besides those
    /// CSS has names for.
    ///
    /// Nothing depends on it, but in a development build a class
    /// given to this node with a rule for another `::part()` is
    /// reported on standard error, as it is misspelt or on the wrong
    /// component.
    fn parts(mut self, names: &'static [&'static str]) -> Self {
        let extra = self.target_mut().extra.get_or_insert_default();
        extra.part_names = names;
        self
    }

    /// This node, able to have keyboard focus or not (as by
    /// default): reached with Tab, in the tree's order, and by
    /// pressing it.
    fn focusable(mut self, focusable: bool) -> Self {
        self.target_mut().set_flag(Flags::FOCUSABLE, focusable);
        self
    }

    /// This node, given focus when the popover or dialog it is
    /// in, or is, opens, or not (as by default): HTML's
    /// `autofocus`. Without one, a dialog gives focus to the
    /// first node in it that can have it, and a popover leaves
    /// it where it is.
    fn autofocus(mut self, autofocus: bool) -> Self {
        self.target_mut().set_flag(Flags::AUTOFOCUS, autofocus);
        self
    }

    /// This node, whose arrow keys go through what can have focus in it, and
    /// which Tab stops at once: HTML's proposed `focusgroup`. Tab comes back
    /// to what had focus last.
    ///
    /// It is a [`role`](Self::role) by its kind, unless it has another. What
    /// is in a popover in it, or in another group, isn't of it.
    ///
    /// ```
    /// use scenery_ui::{Focusgroup, NodeBuilder, ParentBuilder, div};
    ///
    /// let button = || div().focusable(true).on_click(|_| ());
    /// let tools = div()
    ///     .focusgroup(Focusgroup::Toolbar)
    ///     .aria_label("Drawing")
    ///     .child([button().child("Pen"), button().child("Eraser")]);
    /// # let _ = tools;
    /// ```
    fn focusgroup(mut self, kind: Focusgroup) -> Self {
        let props = self.target_mut();
        props.access.role.get_or_insert(kind.role());
        props.extra.get_or_insert_default().focusgroup = Some(kind);
        self
    }

    /// This node, keeping Tab among the nodes in it once one has
    /// focus, or not (as by default). A [`dialog`] does without
    /// it.
    fn focus_scope(mut self, scope: bool) -> Self {
        self.target_mut().set_flag(Flags::FOCUS_SCOPE, scope);
        self
    }

    /// This node, with everything in it, ignoring input or not
    /// (as by default): see
    /// [`Ui::set_disabled`](crate::Ui::set_disabled). Takes a
    /// `bool`, or a closure, called again when a signal it read
    /// changes.
    fn set_disabled(
        mut self,
        disabled: impl Into<Condition>,
    ) -> Self {
        self.target_mut().set_disabled(disabled.into());
        self
    }

    /// This node, as the HTML element `tag` rather than a `div`: what a
    /// stylesheet's `button { .. }` finds, developer tools call it, and
    /// it is to assistive technology unless it has a
    /// [`role`](Self::role).
    ///
    /// It gives the node nothing that the element does, so use what makes
    /// one if there is that, such as [`h1`](crate::h1).
    fn tag(mut self, tag: Tag) -> Self {
        self.target_mut().tag = Some(tag);
        self
    }

    /// This node, told to assistive technology to be a `role`:
    /// a [`Role::CheckBox`], say. One that doesn't say has one
    /// by what it is: see [`Access`].
    fn role(mut self, role: Role) -> Self {
        self.target_mut().access.role = Some(role);
        self
    }

    /// This node, called `label` by assistive technology rather
    /// than by the text in it: for a button that is only an
    /// icon, say. Takes a string, or a closure that returns
    /// one, called again when a signal it read changes.
    fn aria_label(mut self, label: impl Into<Content>) -> Self {
        self.target_mut().set_label(label.into());
        self
    }

    /// This node, told to assistive technology to be ticked or on, or
    /// not: for one whose [`role`](Self::role) is a checkbox, a radio
    /// button or a switch. A button that stays pressed has
    /// [`aria_pressed`](Self::aria_pressed) instead. Takes a `bool`, or a
    /// closure, called again when a signal it read changes; or
    /// [`Toggled::Mixed`] for a checkbox that stands for several of which
    /// only some are ticked.
    ///
    /// With such a role, a stylesheet finds it as `:checked` while it is
    /// on, and a mixed one as `:indeterminate`, as it is what those are
    /// here.
    fn aria_checked(mut self, checked: impl Into<Tristate>) -> Self {
        self.target_mut().set_toggled(checked.into());
        self
    }

    /// This node, a button, told to assistive technology to be pressed or
    /// not, and so to be one that stays so: ARIA's `aria-pressed`. It
    /// looks the same: give it a class or a [`state`](Self::state) for
    /// that. Takes what [`aria_checked`](Self::aria_checked) does.
    fn aria_pressed(mut self, pressed: impl Into<Tristate>) -> Self {
        self.target_mut().set_toggled(pressed.into());
        self
    }

    /// This node, told to assistive technology to be the chosen
    /// one of several, or not: for a tab or an option. Takes a
    /// `bool`, or a closure, called again when a signal it read
    /// changes.
    fn aria_selected(
        mut self,
        selected: impl Into<Condition>,
    ) -> Self {
        self.target_mut().set_selected(selected.into());
        self
    }

    /// This node, for setting or showing a number, told to assistive
    /// technology to be `now`: a slider or a meter, with a
    /// [`role`](Self::role) that says which. It looks the same. Takes
    /// a number, or a closure that returns one, called again when a
    /// signal it read changes.
    ///
    /// With [`on_access`](Self::on_access) it can be changed too.
    fn aria_value_now(mut self, now: impl Into<Number>) -> Self {
        self.target_mut().set_range(RangePart::Now, now.into());
        self
    }

    /// This node, whose [number](Self::aria_value_now) can't be less
    /// than `min`. Takes what that does.
    fn aria_value_min(mut self, min: impl Into<Number>) -> Self {
        self.target_mut().set_range(RangePart::Min, min.into());
        self
    }

    /// This node, whose [number](Self::aria_value_now) can't be more
    /// than `max`. Takes what that does.
    fn aria_value_max(mut self, max: impl Into<Number>) -> Self {
        self.target_mut().set_range(RangePart::Max, max.into());
        self
    }

    /// This node, with `text` said for its
    /// [number](Self::aria_value_now), such as "3 seconds". Takes what
    /// [`aria_label`](Self::aria_label) does.
    fn aria_value_text(mut self, text: impl Into<Content>) -> Self {
        self.target_mut().set_value_text(text.into());
        self
    }

    /// This node, told to assistive technology to go across or up and
    /// down.
    fn aria_orientation(mut self, orientation: Orientation) -> Self {
        let access = std::mem::take(&mut self.target_mut().access);
        self.target_mut().access = access.orientation(orientation);
        self
    }

    /// This node, opening the popover or dialog `popover` when it
    /// is clicked, or closing it if it is open: HTML's
    /// `popovertarget`. No handler is needed, and one can
    /// [prevent](EventCx::prevent_default) it. Assistive
    /// technology is told that it does, and whether it is open.
    ///
    /// ```
    /// use scenery_ui::{
    ///     IntoNode, NodeBuilder, NodeRef, ParentBuilder, Popover, div,
    /// };
    ///
    /// fn file_menu() -> impl IntoNode {
    ///     let menu = NodeRef::new();
    ///     div()
    ///         .child(
    ///             div()
    ///                 .focusable(true)
    ///                 .popover_target(menu)
    ///                 .child("File"),
    ///         )
    ///         .child(
    ///             div()
    ///                 .popover(Popover::Auto)
    ///                 .node_ref(menu)
    ///                 .child("Open…"),
    ///         )
    /// }
    /// ```
    #[cfg(feature = "reactive")]
    fn popover_target(mut self, popover: NodeRef) -> Self {
        self.target_mut().relate(Relation::Opens, popover);
        self
    }

    /// This node, having a click do `action` to its
    /// [`popover_target`](Self::popover_target) rather than open
    /// and close it: HTML's `popovertargetaction`.
    #[cfg(feature = "reactive")]
    fn popover_target_action(
        mut self,
        action: PopoverTargetAction,
    ) -> Self {
        let props = self.target_mut();
        props.access = std::mem::take(&mut props.access)
            .relate(|related| related.action = action);
        self
    }

    /// This node, with a tooltip: what shows by it while the pointer
    /// rests on it or the keyboard has it, or a touch is held on it.
    ///
    /// It is a string, or with the `reactive` feature a closure that
    /// makes any nodes, called when it shows and again when a signal
    /// it read changes.
    ///
    /// It comes and goes as [`interest_for`](Self::interest_for) says,
    /// which goes over it if a node has both: that is for a popover of
    /// your own. A stylesheet has its look as `::tooltip`, for all of
    /// them, or that of a class's nodes. By default it is bare, over
    /// this node, or under where there is no room. The delays are
    /// this node's, which `[interestfor]` finds.
    ///
    /// Assistive technology is told what it says as this node's
    /// description, or its name if it has no other: a string always,
    /// and what a closure makes while it shows. So a node with only an
    /// icon and a closure is to have an
    /// [`aria_label`](Self::aria_label).
    ///
    /// ```
    /// use scenery_ui::{NodeBuilder, ParentBuilder, div};
    /// mod css {
    ///     scenery_ui::css!(
    ///         "[interestfor] { interest-delay-start: 500ms; }
    ///          /* The next shows at once while another does. */
    ///          .tools:has(:interest-source) [interestfor] {
    ///            interest-delay-start: 0s;
    ///          }
    ///          ::tooltip { background: black; margin: 8px; }
    ///          .delete::tooltip { background: darkred; }"
    ///     );
    /// }
    ///
    /// let button = || div().focusable(true).on_click(|_| ());
    /// let tools = div()
    ///     .class(css::tools)
    ///     .child(button().child("Save").tooltip("Ctrl+S"))
    ///     .child(
    ///         button()
    ///             .class(css::delete)
    ///             .child("Delete")
    ///             .tooltip(|| div().child(["For good", "Del"])),
    ///     );
    /// # let _ = tools;
    /// ```
    fn tooltip(mut self, tooltip: impl Into<Tooltip>) -> Self {
        let extra = self.target_mut().extra.get_or_insert_default();
        extra.tooltip = Some(tooltip.into());
        self
    }

    /// This node, opening the popover `target` while the pointer
    /// rests on it or the keyboard has it, or a touch is held on
    /// it: the web's `interestfor`. For menus that open as they are
    /// pointed at, cards, and tooltips that [`tooltip`](Self::tooltip)
    /// doesn't do.
    ///
    /// It opens after the style's
    /// [`interest_delay_start`](crate::style::Styled::interest_delay_start),
    /// and closes once neither this nor the popover, nor what is
    /// opened from it, has had the pointer or the keyboard for
    /// [`interest_delay_end`](crate::style::Styled::interest_delay_end).
    /// Escape closes it at once. One that was opened another way
    /// is left as it is.
    ///
    /// `target` may be any node: it is told with
    /// [`on_interest`](Self::on_interest), and matches
    /// `:interest-target` as this one does `:interest-source`. A
    /// disabled node shows it too, so that a tooltip can say why
    /// it is.
    ///
    /// Assistive technology is told what is in it, as this node's
    /// description if it is only words.
    ///
    /// ```
    /// use scenery_ui::{
    ///     IntoNode, NodeBuilder, NodeRef, ParentBuilder, Popover, div,
    /// };
    ///
    /// fn save_button() -> impl IntoNode {
    ///     let tip = NodeRef::new();
    ///     div()
    ///         .child(
    ///             div()
    ///                 .focusable(true)
    ///                 .interest_for(tip)
    ///                 .child("Save"),
    ///         )
    ///         .child(
    ///             div()
    ///                 .popover(Popover::Hint)
    ///                 .node_ref(tip)
    ///                 .child("Saves the project (Ctrl+S)"),
    ///         )
    /// }
    /// ```
    #[cfg(feature = "reactive")]
    fn interest_for(mut self, target: NodeRef) -> Self {
        self.target_mut().relate(Relation::Interest, target);
        self
    }

    /// This node, called what `title` says by assistive
    /// technology, as a dialog is by its heading: ARIA's
    /// `aria-labelledby`.
    #[cfg(feature = "reactive")]
    fn aria_labelled_by(mut self, title: NodeRef) -> Self {
        self.target_mut().relate(Relation::LabelledBy, title);
        self
    }

    /// This node, told to assistive technology to change what is
    /// in `node`, as a tab does its panel: ARIA's
    /// `aria-controls`.
    #[cfg(feature = "reactive")]
    fn aria_controls(mut self, node: NodeRef) -> Self {
        self.target_mut().relate(Relation::Controls, node);
        self
    }

    /// This node, named by `node_ref` for as long as it is there,
    /// besides any others that name it.
    #[cfg(feature = "reactive")]
    fn node_ref(mut self, node_ref: NodeRef) -> Self {
        let extra = self.target_mut().extra.get_or_insert_default();
        extra.refs.push(node_ref);
        self
    }

    /// Calls `f` when this node is clicked: see
    /// [`Handlers::on_click`].
    fn on_click(
        mut self,
        f: impl FnMut(&mut EventCx<'_>) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_click(f));
        self
    }

    /// Calls `f` with pointer events at this node or below
    /// it: see
    /// [`Handlers::on_pointer`].
    fn on_pointer(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_pointer(f));
        self
    }

    /// Calls `f` with pointer events before the nodes below
    /// see them: see
    /// [`Handlers::on_pointer_capture`].
    fn on_pointer_capture(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_pointer_capture(f));
        self
    }

    /// Calls `f` with keys while this node, or one below
    /// it, has focus: see
    /// [`Handlers::on_key`].
    fn on_key(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_key(f));
        self
    }

    /// Calls `f` with keys before the nodes below see them: see
    /// [`Handlers::on_key_capture`].
    fn on_key_capture(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_key_capture(f));
        self
    }

    /// Calls `f` with text entered at this node or below it: see
    /// [`Handlers::on_text`].
    fn on_text(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &TextEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_text(f));
        self
    }

    /// Calls `f` with what is dragged over this node or
    /// below it: see
    /// [`Handlers::on_drag`].
    fn on_drag(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &DragEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_drag(f));
        self
    }

    /// Calls `f` when this node gains or loses focus: see
    /// [`Handlers::on_focus`].
    fn on_focus(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &FocusEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_focus(f));
        self
    }

    /// Calls `f` when another node shows interest in this one, or
    /// no longer does: see [`Handlers::on_interest`].
    fn on_interest(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &InterestEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_interest(f));
        self
    }

    /// Calls `f` when this node's window was zoomed, with how far it
    /// is now: see [`Handlers::on_zoom`].
    fn on_zoom(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, f64) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_zoom(f));
        self
    }

    /// Calls `f` when assistive technology asks something of this
    /// node, such as to raise its number: see
    /// [`Handlers::on_access`].
    fn on_access(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &AccessEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_access(f));
        self
    }

    /// Calls `f` when what is in this node was scrolled: see
    /// [`Handlers::on_scroll`].
    fn on_scroll(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &ScrollEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_scroll(f));
        self
    }
}

impl<T: Styled<Target = NodeProps>> NodeBuilder for T {}

/// A builder of a node that others go in.
pub trait ParentBuilder: Sized {
    /// What is in it so far.
    fn children_mut(&mut self) -> &mut Vec<Child>;

    /// This node with `child` after its other children: one, or an array,
    /// an `Option` or an iterator of them.
    ///
    /// ```
    /// use scenery_ui::{ParentBuilder, div};
    ///
    /// # let unsaved = true;
    /// let bar = div()
    ///     .child("Title")
    ///     .child(unsaved.then_some("Not saved"))
    ///     .child(["Undo", "Redo"].map(|name| div().child(name)));
    /// # let _ = bar;
    /// ```
    fn child<M>(mut self, child: impl IntoChildren<M>) -> Self {
        child.add_to(self.children_mut());
        self
    }

    /// This node, with all that `over` sets going over what it had, and
    /// what is in `over` after what was in it.
    ///
    /// For who writes a component: what it sets itself can then wait until
    /// the rest is known, and what its user set still wins. Classes stay in
    /// that order, and handlers of both are called, this node's first.
    ///
    /// ```
    /// use scenery_ui::style::{Styled, px};
    /// use scenery_ui::{Div, NodeBuilder, ParentBuilder, Role, div};
    ///
    /// fn close_button(user: Div) -> Div {
    ///     div()
    ///         .role(Role::Button)
    ///         .aria_label("Close")
    ///         .width(px(24.0))
    ///         .merge(user)
    /// }
    ///
    /// // As wide as before, and called something else.
    /// let button = close_button(div().aria_label("Close the panel"));
    /// # let _ = button;
    /// ```
    fn merge(mut self, over: Div) -> Self
    where
        Self: NodeBuilder,
    {
        self.target_mut().merge(over.props);
        self.children_mut().extend(over.children);
        self
    }
}

/// Has builders say that their node is their `props`.
macro_rules! holds_props {
    ($($(#[$cfg:meta])? $builder:ty),+ $(,)?) => {$(
        $(#[$cfg])?
        impl AsNode for $builder {
            type Props = NodeProps;

            fn props_mut(&mut self) -> &mut NodeProps {
                &mut self.props
            }
        }
    )+};
}

holds_props!(
    Div,
    Dialog,
    Label,
    Text,
    Custom,
    Surface,
    #[cfg(feature = "text-input")]
    TextInput,
);

/// A box that holds other nodes, as HTML's `div`; made with [`div`].
#[derive(Debug, Default)]
#[must_use]
pub struct Div {
    pub(crate) props: NodeProps,
    pub(crate) children: Vec<Child>,
}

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

/// A box that opens over everything in its window and keeps the rest out
/// of reach until it closes; made with [`dialog`].
#[derive(Debug)]
#[must_use]
pub struct Dialog {
    props: NodeProps,
    children: Vec<Child>,
}

impl Dialog {
    /// This dialog, open or not: a `bool` to start with, a closure that
    /// returns one, called again when a signal it read changes, or a
    /// binding, which is also set when a person closes it:
    /// `open(bind(asking))`. See [`IntoBindable`].
    pub fn open<M>(
        mut self,
        open: impl IntoBindable<bool, M>,
    ) -> Self {
        self.props.set_open(open.into_bindable().0);
        self
    }

    /// Calls `f` when this dialog has opened or closed, by whatever did
    /// it, with whether it is open now.
    pub fn on_toggle(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.props.add_handler(|h| h.on_toggle(f));
        self
    }

    /// Calls `f` when a person asks for this dialog to close, with Escape
    /// or a press outside it. It stays open if `f`
    /// [prevents](EventCx::prevent_default) that.
    pub fn on_cancel(
        mut self,
        f: impl FnMut(&mut EventCx<'_>) + 'static,
    ) -> Self {
        self.props.add_handler(|h| h.on_cancel(f));
        self
    }

    /// This dialog, closed by a person with `closed_by`:
    /// [`ClosedBy::CloseRequest`] if it doesn't say.
    pub fn closed_by(mut self, closed_by: ClosedBy) -> Self {
        self.props.set_popup(Kind::Dialog(closed_by));
        self
    }
}

impl ParentBuilder for Dialog {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        &mut self.children
    }
}

impl IntoNode for Dialog {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Div,
            props: self.props,
            children: self.children,
        }
    }
}

/// A run of text; made with [`text`], or from a string.
#[derive(Debug)]
#[must_use]
pub struct Text {
    content: Content,
    props: NodeProps,
}

impl IntoNode for Text {
    fn into_element(self) -> Element {
        let Self { content, props } = self;
        #[cfg(feature = "reactive")]
        let props = match content.follows {
            Some(follows) => props.bound(Bound::Text(follows)),
            None => props,
        };
        Element {
            kind: ElementKind::Text(content.fixed),
            props,
            children: Vec::new(),
        }
    }
}

/// A node that is a [`Widget`]; made with [`custom`].
#[must_use]
pub struct Custom {
    widget: Box<dyn Widget>,
    props: NodeProps,
}

impl fmt::Debug for Custom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Custom")
            .field("widget", &self.widget.name())
            .finish_non_exhaustive()
    }
}

impl IntoNode for Custom {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Custom(self.widget),
            props: self.props,
            children: Vec::new(),
        }
    }
}

/// A box the host paints into; made with [`surface`].
#[derive(Debug, Default)]
#[must_use]
pub struct Surface {
    props: NodeProps,
}

impl IntoNode for Surface {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Surface,
            props: self.props,
            children: Vec::new(),
        }
    }
}

/// What a control is called; made with [`label`].
#[derive(Debug)]
#[must_use]
pub struct Label {
    props: NodeProps,
    children: Vec<Child>,
}

impl Label {
    /// This label, for `control` rather than one in it: HTML's `for`.
    ///
    /// ```
    /// use scenery_ui::{
    ///     IntoNode, NodeBuilder, NodeRef, ParentBuilder, div, label,
    ///     text_input,
    /// };
    ///
    /// fn name_row() -> impl IntoNode {
    ///     let name = NodeRef::new();
    ///     div()
    ///         .child(label().label_for(name).child("Name"))
    ///         .child(text_input().node_ref(name))
    /// }
    /// ```
    #[cfg(feature = "reactive")]
    pub fn label_for(mut self, control: NodeRef) -> Self {
        self.props.relate(Relation::Labels, control);
        self
    }
}

impl ParentBuilder for Label {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        &mut self.children
    }
}

impl IntoNode for Label {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Div,
            props: self.props,
            children: self.children,
        }
    }
}

/// Text a person can type into; made with [`text_input`].
#[cfg(feature = "text-input")]
#[derive(Debug)]
#[must_use]
pub struct TextInput {
    value: Bindable<String>,
    placeholder: Arc<str>,
    lines: Lines,
    props: NodeProps,
}

#[cfg(feature = "text-input")]
impl TextInput {
    /// This field, holding `value`: a string to start with, a closure
    /// that returns one, called again when a signal it read changes, or a
    /// binding, which also hears what is typed: `value(bind(name))`. See
    /// [`IntoBindable`].
    pub fn value<M>(
        mut self,
        value: impl IntoBindable<String, M>,
    ) -> Self {
        self.value = value.into_bindable();
        self
    }

    /// This field, showing `placeholder` faintly while it is empty. It
    /// also names the field to assistive technology if it has no
    /// [`aria_label`](NodeBuilder::aria_label).
    pub fn placeholder(
        mut self,
        placeholder: impl Into<Arc<str>>,
    ) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// This field with any number of lines, wrapped to its width: Enter
    /// starts a new one. It is as tall as its text unless its style says
    /// otherwise, and scrolls if that is less.
    pub fn multiline(mut self) -> Self {
        self.lines = Lines::Many;
        self.props.tag = Some(Tag::Textarea);
        self
    }

    /// Calls `f` with the text each time a person changes it, by typing,
    /// deleting, pasting or undoing. What a program sets isn't told. A
    /// binding of its [`value`](Self::value) has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &str) + 'static,
    ) -> Self {
        self.props.add_handler(|h| h.on_change(f));
        self
    }

    /// Calls `f` with the text when Enter is pressed. Not in a
    /// [`multiline`](Self::multiline) field, where that types a line
    /// break.
    pub fn on_submit(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &str) + 'static,
    ) -> Self {
        self.props.add_handler(|h| h.on_submit(f));
        self
    }
}

#[cfg(feature = "text-input")]
impl IntoNode for TextInput {
    fn into_element(self) -> Element {
        let Self {
            value: Bindable(value),
            placeholder,
            lines,
            props,
        } = self;
        let mut field = Box::new(Field::new(lines, &placeholder));
        let props = match value {
            Source::Fixed(value) => {
                field.editor.set_text(&value);
                props
            }
            #[cfg(feature = "reactive")]
            Source::Follows(value) => {
                props.bound(Bound::Value(value))
            }
            #[cfg(feature = "reactive")]
            Source::Bound(binding) => bind_value(props, binding),
        };
        Element {
            kind: ElementKind::Field(field),
            props,
            children: Vec::new(),
        }
    }
}

/// `props`, of a field whose text and `binding` stay the same.
#[cfg(all(feature = "text-input", feature = "reactive"))]
fn bind_value(
    mut props: NodeProps,
    binding: Binding<String>,
) -> NodeProps {
    let Binding { get, set } = binding;
    let (kept, left) = (Rc::clone(&get), Rc::clone(&get));
    let handlers = Handlers::new()
        .on_change(move |cx, typed| {
            set(typed.to_owned());
            let kept = untrack(|| kept());
            if kept != typed {
                let field = cx.node();
                cx.defer(move |ui| ui.correct_value(field, &kept));
            }
        })
        // What was being composed is typed by leaving it.
        .on_focus(move |cx, event| {
            if *event == FocusEvent::Lost {
                let (field, kept) = (cx.node(), untrack(|| left()));
                cx.defer(move |ui| ui.correct_value(field, &kept));
            }
        });
    // First, so that other handlers find it set.
    let others = std::mem::replace(&mut props.handlers, handlers);
    props.handlers.append(others);
    props.bound(Bound::Typed(get))
}

/// An empty box to put other nodes in.
pub fn div() -> Div {
    Div::default()
}

/// A box that asks something of a person before they go on: HTML's
/// `<dialog>`, opened as a modal one.
///
/// Like a [popover](Div::popover) it is there only while it is
/// [`open`](Dialog::open), over everything in its window. While it is,
/// nothing else in the window takes the pointer, has focus or is told to
/// assistive technology; Tab goes round in it, and Escape closes it. It
/// gives focus back when it closes. `:open`, `:modal` and `::backdrop`
/// style it. For a panel that leaves the rest in reach, use a
/// [`Popover::Manual`].
///
/// ```
/// use scenery_ui::{
///     IntoNode, NodeBuilder, NodeRef, ParentBuilder, RwSignal, bind,
///     dialog, div,
/// };
///
/// fn confirm(asking: RwSignal<bool>) -> impl IntoNode {
///     let title = NodeRef::new();
///     dialog()
///         .open(bind(asking))
///         .aria_labelled_by(title)
///         .child(div().node_ref(title).child("Delete the clip?"))
///         .child(
///             div()
///                 .focusable(true)
///                 .on_click(move |_| asking.set(false))
///                 .child("Cancel"),
///         )
/// }
/// ```
pub fn dialog() -> Dialog {
    let mut props = NodeProps {
        tag: Some(Tag::Dialog),
        ..NodeProps::default()
    };
    props.set_popup(Kind::Dialog(ClosedBy::default()));
    Dialog {
        props,
        children: Vec::new(),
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

/// What a control is called, as HTML's `label`: one put in it, or
/// [another](Label::label_for).
///
/// A click on it gives the control focus and clicks it, and assistive
/// technology calls the control by its words. Nothing else is needed for a
/// row that is all to be clicked:
///
/// ```
/// use scenery_ui::{ParentBuilder, label, text_input};
///
/// let name = label().child("Name").child(text_input());
/// # let _ = name;
/// ```
///
/// It is for the first thing in it that can have focus. A click on
/// anything else in it that can is for that alone. Put a control of
/// several parts, such as a slider with two thumbs, beside it instead.
pub fn label() -> Label {
    let mut props = NodeProps {
        tag: Some(Tag::Label),
        ..NodeProps::default()
    };
    props.set_flag(Flags::LABEL, true);
    Label {
        props,
        children: Vec::new(),
    }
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

/// A run of text showing `content`: a string, or a closure that returns
/// one, called again when a signal it read changes.
pub fn text(content: impl Into<Content>) -> Text {
    Text {
        content: content.into(),
        props: NodeProps::default(),
    }
}

/// A field to type a line of text into, as HTML's `<input>`: focusable,
/// and otherwise a box with no look of its own. Its text scrolls inside
/// its padding.
///
/// It has the platform's keys for moving, selecting, deleting, undoing and
/// the clipboard, and takes what input methods compose. What it uses goes
/// no further, so an application's shortcuts don't act while someone
/// types; for a key of its own, a field's
/// [`on_key`](NodeBuilder::on_key) can
/// [`prevent_default`](EventCx::prevent_default).
///
/// Read its text with [`Ui::value`](crate::Ui::value), and change it with
/// [`Ui::set_value`](crate::Ui::set_value).
///
/// ```
/// use scenery_ui::text_input;
///
/// let name = text_input()
///     .placeholder("Name")
///     .on_submit(|cx, text| {
///         println!("Hello, {text}");
///         let field = cx.node();
///         cx.defer(move |ui| {
///             ui.set_value(field, "");
///         });
///     });
/// # let _ = name;
/// ```
///
/// Or keep it in a signal with `value(bind(signal))`.
#[cfg(feature = "text-input")]
pub fn text_input() -> TextInput {
    let props = NodeProps {
        flags: Flags::FOCUSABLE,
        tag: Some(Tag::Input),
        ..NodeProps::default()
    };
    TextInput {
        value: Bindable(Source::Fixed(String::new())),
        placeholder: Arc::default(),
        lines: Lines::One,
        props,
    }
}

/// A node that is `widget`.
pub fn custom(widget: impl Widget) -> Custom {
    Custom {
        widget: Box::new(widget),
        props: NodeProps::default(),
    }
}

/// A node that draws with `paint`: charts, curves, anything boxes and
/// text can't express. What it draws is kept until its size changes or
/// it is [marked](crate::Ui::mark_dirty) to be painted again. Size it
/// with its style; it measures nothing.
///
/// `paint` is as [`Widget::paint`], which a widget of its own adds
/// measuring, input and fields to reach later.
///
/// ```
/// use kurbo::{Affine, Circle};
/// use peniko::Color;
/// use scenery_render::{Paint, Sink};
/// use scenery_ui::canvas;
/// use scenery_ui::style::Tailwind;
///
/// let dot = canvas(|cx, list| {
///     let size = cx.size();
///     list.circle(
///         Affine::IDENTITY,
///         Circle::new(size.to_rect().center(), size.width / 2.0),
///         Paint {
///             fill: Some(Color::WHITE.into()),
///             stroke: None,
///         },
///     );
/// })
/// .size(4);
/// ```
pub fn canvas(
    paint: impl FnMut(&mut PaintCx<'_>, &mut DisplayList) + 'static,
) -> Custom {
    custom(Canvas(paint))
}

struct Canvas<F>(F);

impl<F> Widget for Canvas<F>
where
    F: FnMut(&mut PaintCx<'_>, &mut DisplayList) + 'static,
{
    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        (self.0)(cx, list);
    }
}

/// A box something outside the tree paints straight into the window, each
/// time the window is painted: a movie, a game's view. Unlike a
/// [`canvas`]'s, what it draws isn't kept and copied. Size it with its
/// style; it measures nothing. [`Ui::paint`](crate::Ui::paint) hands the
/// host its place.
pub fn surface() -> Surface {
    Surface::default()
}
