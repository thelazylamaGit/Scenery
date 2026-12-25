//! Describing nodes before they are made: the builders and [`IntoNode`].

use std::borrow::Cow;
use std::fmt;
#[cfg(feature = "reactive")]
use std::rc::Rc;
use std::sync::Arc;

use accesskit::Role;
use scenery_render::DisplayList;
use scenery_ui_style::Declaration;
#[cfg(feature = "reactive")]
use scenery_ui_style::{Follow, Node};
use ui_events::keyboard::KeyboardEvent;
use ui_events::pointer::PointerEvent;

use crate::access::Access;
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
#[cfg(feature = "reactive")]
use crate::popup::PopoverTargetAction;
use crate::popup::{ClosedBy, Kind, Popover, Popup};
#[cfg(feature = "reactive")]
use crate::reactive::{
    NodeRef,
    binding::{Bound, Relation},
    region::Contents,
};
use crate::style::{Class, Style, Styled};
use crate::widget::{PaintCx, Widget};
#[cfg(feature = "reactive")]
use crate::{bindable::Binding, reactive::untrack};

/// A node not yet in a [`Ui`](crate::Ui), with its children: what the
/// builders make, and what [`Ui::mount`](crate::Ui::mount) puts in.
pub struct Element {
    pub(crate) kind: ElementKind,
    pub(crate) base: Base,
    pub(crate) children: Vec<Child>,
}

/// What a description of any kind of node holds.
#[derive(Debug, Default)]
pub(crate) struct Base {
    pub(crate) style: Style,
    pub(crate) classes: Vec<Class>,
    pub(crate) handlers: Handlers,
    /// State it starts with: focusable, a focus scope, disabled.
    pub(crate) flags: Flags,
    pub(crate) access: Access,
    /// How it opens over the others, if it does.
    pub(crate) popup: Option<Popup>,
    /// What of it follows signals.
    #[cfg(feature = "reactive")]
    pub(crate) bindings: Vec<Bound>,
    /// What names it.
    #[cfg(feature = "reactive")]
    pub(crate) refs: Vec<NodeRef>,
}

impl Base {
    fn declare(&mut self, declaration: Declaration) {
        #[cfg(feature = "reactive")]
        self.bindings.retain_mut(|bound| bound.leave(&declaration));
        self.style.replace(declaration);
    }

    fn merge(&mut self, style: Style) {
        #[cfg(feature = "reactive")]
        for declaration in style.declarations() {
            self.bindings
                .retain_mut(|bound| bound.leave(declaration));
        }
        self.style.merge(style);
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

    fn set_toggled(&mut self, toggled: Condition) {
        #[cfg(feature = "reactive")]
        {
            self.bindings.retain(|b| !matches!(b, Bound::Toggled(_)));
            if let Some(toggled) = toggled.follows {
                self.bindings.push(Bound::Toggled(toggled));
                return;
            }
        }
        self.access.toggled = Some(toggled.holds);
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
        let hears = Handlers::new().on_toggle(move |cx, open| {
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
        let others = std::mem::replace(&mut self.handlers, hears);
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

/// Gives a builder what every kind of node has: its style, its
/// handlers and its state.
macro_rules! common {
    ($builder:ty) => {
        impl Styled for $builder {
            fn style_mut(&mut self) -> &mut Style {
                &mut self.base.style
            }

            fn declare(&mut self, declaration: Declaration) {
                self.base.declare(declaration);
            }
        }

        #[cfg(feature = "reactive")]
        impl Node for $builder {
            fn follow(&mut self, follow: Follow) {
                self.base.bindings.retain_mut(|b| b.leave_to(&follow));
                self.base.bindings.push(Bound::Style(follow));
            }
        }

        impl $builder {
            /// This node with all `style` sets, over what it had. For
            /// single properties, use [`Styled`]'s methods on the
            /// builder itself.
            pub fn style(mut self, style: Style) -> Self {
                self.base.merge(style);
                self
            }

            /// This node with a stylesheet's class, after those it has;
            /// or with several, or one or none: see
            /// [`include_css!`](crate::include_css).
            ///
            /// ```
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
            pub fn class(
                mut self,
                classes: impl IntoIterator<Item = Class>,
            ) -> Self {
                for class in classes {
                    self.base.add_class(class);
                }
                self
            }

            /// This node with a stylesheet's class while `condition`
            /// holds: a `bool`, or a closure, called again when a signal
            /// it read changes. The look then stays in the stylesheet,
            /// where its transitions will be too.
            pub fn class_if(
                mut self,
                condition: impl Into<Condition>,
                class: Class,
            ) -> Self {
                self.base.add_class_if(condition.into(), class);
                self
            }

            /// This node, able to have keyboard focus or not (as by
            /// default): reached with Tab, in the tree's order, and by
            /// pressing it.
            pub fn focusable(self, focusable: bool) -> Self {
                self.flag(Flags::FOCUSABLE, focusable)
            }

            /// This node, given focus when the popover or dialog it is
            /// in, or is, opens, or not (as by default): HTML's
            /// `autofocus`. Without one, a dialog gives focus to the
            /// first node in it that can have it, and a popover leaves
            /// it where it is.
            pub fn autofocus(self, autofocus: bool) -> Self {
                self.flag(Flags::AUTOFOCUS, autofocus)
            }

            /// This node, keeping Tab among the nodes in it once one has
            /// focus, or not (as by default). A [`dialog`] does without
            /// it.
            pub fn focus_scope(self, scope: bool) -> Self {
                self.flag(Flags::FOCUS_SCOPE, scope)
            }

            /// This node, with everything in it, ignoring input or not
            /// (as by default): see
            /// [`Ui::set_disabled`](crate::Ui::set_disabled). Takes a
            /// `bool`, or a closure, called again when a signal it read
            /// changes.
            pub fn set_disabled(
                mut self,
                disabled: impl Into<Condition>,
            ) -> Self {
                self.base.set_disabled(disabled.into());
                self
            }

            /// This node, told to assistive technology to be a `role`:
            /// a [`Role::CheckBox`], say. One that doesn't say has one
            /// by what it is: see [`Access`].
            pub fn role(mut self, role: Role) -> Self {
                self.base.access.role = Some(role);
                self
            }

            /// This node, called `label` by assistive technology rather
            /// than by the text in it: for a button that is only an
            /// icon, say. Takes a string, or a closure that returns
            /// one, called again when a signal it read changes.
            pub fn aria_label(mut self, label: impl Into<Content>) -> Self {
                self.base.set_label(label.into());
                self
            }

            /// This node, told to assistive technology to be ticked or
            /// on, or not: for a checkbox, a switch or a button that
            /// stays pressed. It looks the same; give it a class for
            /// that. Takes a `bool`, or a closure, called again when a
            /// signal it read changes.
            pub fn aria_checked(
                mut self,
                toggled: impl Into<Condition>,
            ) -> Self {
                self.base.set_toggled(toggled.into());
                self
            }

            /// This node, told to assistive technology to be the chosen
            /// one of several, or not: for a tab or an option. Takes
            /// what [`aria_checked`](Self::aria_checked) does.
            pub fn aria_selected(
                mut self,
                selected: impl Into<Condition>,
            ) -> Self {
                self.base.set_selected(selected.into());
                self
            }

            /// This node, opening the popover or dialog `popover` when it
            /// is clicked, or closing it if it is open: HTML's
            /// `popovertarget`. No handler is needed, and one can
            /// [prevent](EventCx::prevent_default) it. Assistive
            /// technology is told that it does, and whether it is open.
            ///
            /// ```
            /// use scenery_ui::{IntoNode, NodeRef, Popover, div};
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
            pub fn popover_target(mut self, popover: NodeRef) -> Self {
                self.base.relate(Relation::Opens, popover);
                self
            }

            /// This node, having a click do `action` to its
            /// [`popover_target`](Self::popover_target) rather than open
            /// and close it: HTML's `popovertargetaction`.
            #[cfg(feature = "reactive")]
            pub fn popover_target_action(
                mut self,
                action: PopoverTargetAction,
            ) -> Self {
                let access = std::mem::take(&mut self.base.access);
                self.base.access =
                    access.relate(|related| related.action = action);
                self
            }

            /// This node, opening the popover `target` while the pointer
            /// rests on it or the keyboard has it, or a touch is held on
            /// it: the web's `interestfor`. For tooltips, and menus that
            /// open as they are pointed at.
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
            /// use scenery_ui::{IntoNode, NodeRef, Popover, div};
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
            pub fn interest_for(mut self, target: NodeRef) -> Self {
                self.base.relate(Relation::Interest, target);
                self
            }

            /// This node, called what `title` says by assistive
            /// technology, as a dialog is by its heading: ARIA's
            /// `aria-labelledby`.
            #[cfg(feature = "reactive")]
            pub fn aria_labelled_by(mut self, title: NodeRef) -> Self {
                self.base.relate(Relation::LabelledBy, title);
                self
            }

            /// This node, told to assistive technology to change what is
            /// in `node`, as a tab does its panel: ARIA's
            /// `aria-controls`.
            #[cfg(feature = "reactive")]
            pub fn aria_controls(mut self, node: NodeRef) -> Self {
                self.base.relate(Relation::Controls, node);
                self
            }

            /// This node, named by `node_ref` for as long as it is there,
            /// besides any others that name it.
            #[cfg(feature = "reactive")]
            pub fn node_ref(mut self, node_ref: NodeRef) -> Self {
                self.base.refs.push(node_ref);
                self
            }

            fn flag(mut self, flag: Flags, on: bool) -> Self {
                self.base.set_flag(flag, on);
                self
            }

            fn handlers(
                mut self,
                add: impl FnOnce(Handlers) -> Handlers,
            ) -> Self {
                self.base.handlers =
                    add(std::mem::take(&mut self.base.handlers));
                self
            }

            /// Calls `f` when this node is clicked: see
            /// [`Handlers::on_click`].
            pub fn on_click(
                self,
                f: impl FnMut(&mut EventCx<'_>) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_click(f))
            }

            /// Calls `f` with pointer events at this node or below
            /// it: see
            /// [`Handlers::on_pointer`].
            pub fn on_pointer(
                self,
                f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_pointer(f))
            }

            /// Calls `f` with pointer events before the nodes below
            /// see them: see
            /// [`Handlers::on_pointer_capture`].
            pub fn on_pointer_capture(
                self,
                f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_pointer_capture(f))
            }

            /// Calls `f` with keys while this node, or one below
            /// it, has focus: see
            /// [`Handlers::on_key`].
            pub fn on_key(
                self,
                f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_key(f))
            }

            /// Calls `f` with keys before the nodes below see them: see
            /// [`Handlers::on_key_capture`].
            pub fn on_key_capture(
                self,
                f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_key_capture(f))
            }

            /// Calls `f` with text entered at this node or below it: see
            /// [`Handlers::on_text`].
            pub fn on_text(
                self,
                f: impl FnMut(&mut EventCx<'_>, &TextEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_text(f))
            }

            /// Calls `f` with what is dragged over this node or
            /// below it: see
            /// [`Handlers::on_drag`].
            pub fn on_drag(
                self,
                f: impl FnMut(&mut EventCx<'_>, &DragEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_drag(f))
            }

            /// Calls `f` when this node gains or loses focus: see
            /// [`Handlers::on_focus`].
            pub fn on_focus(
                self,
                f: impl FnMut(&mut EventCx<'_>, &FocusEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_focus(f))
            }

            /// Calls `f` when another node shows interest in this one, or
            /// no longer does: see [`Handlers::on_interest`].
            pub fn on_interest(
                self,
                f: impl FnMut(&mut EventCx<'_>, &InterestEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_interest(f))
            }

            /// Calls `f` when what is in this node was scrolled: see
            /// [`Handlers::on_scroll`].
            pub fn on_scroll(
                self,
                f: impl FnMut(&mut EventCx<'_>, &ScrollEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_scroll(f))
            }
        }
    };
}

/// A box that holds other nodes, as HTML's `div`; made with [`div`].
#[derive(Debug, Default)]
#[must_use]
pub struct Div {
    base: Base,
    children: Vec<Child>,
}

common!(Div);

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
    /// [`popover_target`](Self::popover_target) has a button open it, or
    /// [`open`](Self::open) a signal, or
    /// [`Ui::show_popover`](crate::Ui::show_popover) anything.
    pub fn popover(mut self, popover: Popover) -> Self {
        self.base.set_popup(Kind::Popover(popover));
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
        self.base.set_open(open.into_bindable().0);
        self
    }

    /// Calls `f` when this popover has opened or closed, by whatever
    /// did it, with whether it is open now.
    pub fn on_toggle(
        self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.handlers(|h| h.on_toggle(f))
    }

    /// This div with `child` after its other children.
    pub fn child(mut self, child: impl IntoChild) -> Self {
        self.children.push(child.into_child());
        self
    }

    /// This div with `children` after its other children.
    pub fn children<I>(mut self, children: I) -> Self
    where
        I: IntoIterator,
        I::Item: IntoChild,
    {
        self.children
            .extend(children.into_iter().map(IntoChild::into_child));
        self
    }
}

impl IntoNode for Div {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Div,
            base: self.base,
            children: self.children,
        }
    }
}

/// A box that opens over everything in its window and keeps the rest out
/// of reach until it closes; made with [`dialog`].
#[derive(Debug)]
#[must_use]
pub struct Dialog {
    base: Base,
    children: Vec<Child>,
}

common!(Dialog);

impl Dialog {
    /// This dialog with `child` after its other children.
    pub fn child(mut self, child: impl IntoChild) -> Self {
        self.children.push(child.into_child());
        self
    }

    /// This dialog with `children` after its other children.
    pub fn children<I>(mut self, children: I) -> Self
    where
        I: IntoIterator,
        I::Item: IntoChild,
    {
        self.children
            .extend(children.into_iter().map(IntoChild::into_child));
        self
    }

    /// This dialog, open or not: a `bool` to start with, a closure that
    /// returns one, called again when a signal it read changes, or a
    /// binding, which is also set when a person closes it:
    /// `open(bind(asking))`. See [`IntoBindable`].
    pub fn open<M>(
        mut self,
        open: impl IntoBindable<bool, M>,
    ) -> Self {
        self.base.set_open(open.into_bindable().0);
        self
    }

    /// Calls `f` when this dialog has opened or closed, by whatever did
    /// it, with whether it is open now.
    pub fn on_toggle(
        self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.handlers(|h| h.on_toggle(f))
    }

    /// Calls `f` when a person asks for this dialog to close, with Escape
    /// or a press outside it. It stays open if `f`
    /// [prevents](EventCx::prevent_default) that.
    pub fn on_cancel(
        self,
        f: impl FnMut(&mut EventCx<'_>) + 'static,
    ) -> Self {
        self.handlers(|h| h.on_cancel(f))
    }

    /// This dialog, closed by a person with `closed_by`:
    /// [`ClosedBy::CloseRequest`] if it doesn't say.
    pub fn closed_by(mut self, closed_by: ClosedBy) -> Self {
        self.base.set_popup(Kind::Dialog(closed_by));
        self
    }
}

impl IntoNode for Dialog {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Div,
            base: self.base,
            children: self.children,
        }
    }
}

/// A run of text; made with [`text`], or from a string.
#[derive(Debug)]
#[must_use]
pub struct Text {
    content: Content,
    base: Base,
}

common!(Text);

impl IntoNode for Text {
    fn into_element(self) -> Element {
        let Self { content, base } = self;
        #[cfg(feature = "reactive")]
        let base = match content.follows {
            Some(follows) => base.bound(Bound::Text(follows)),
            None => base,
        };
        Element {
            kind: ElementKind::Text(content.fixed),
            base,
            children: Vec::new(),
        }
    }
}

/// A node that is a [`Widget`]; made with [`custom`].
#[must_use]
pub struct Custom {
    widget: Box<dyn Widget>,
    base: Base,
}

common!(Custom);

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
            base: self.base,
            children: Vec::new(),
        }
    }
}

/// A box the host paints into; made with [`surface`].
#[derive(Debug, Default)]
#[must_use]
pub struct Surface {
    base: Base,
}

common!(Surface);

impl IntoNode for Surface {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Surface,
            base: self.base,
            children: Vec::new(),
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
    base: Base,
}

#[cfg(feature = "text-input")]
common!(TextInput);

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
    /// [`aria_label`](Self::aria_label).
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
        self
    }

    /// Calls `f` with the text each time a person changes it, by typing,
    /// deleting, pasting or undoing. What a program sets isn't told. A
    /// binding of its [`value`](Self::value) has been set by then.
    pub fn on_change(
        self,
        f: impl FnMut(&mut EventCx<'_>, &str) + 'static,
    ) -> Self {
        self.handlers(|h| h.on_change(f))
    }

    /// Calls `f` with the text when Enter is pressed. Not in a
    /// [`multiline`](Self::multiline) field, where that types a line
    /// break.
    pub fn on_submit(
        self,
        f: impl FnMut(&mut EventCx<'_>, &str) + 'static,
    ) -> Self {
        self.handlers(|h| h.on_submit(f))
    }
}

#[cfg(feature = "text-input")]
impl IntoNode for TextInput {
    fn into_element(self) -> Element {
        let Self {
            value: Bindable(value),
            placeholder,
            lines,
            base,
        } = self;
        let mut field = Box::new(Field::new(lines, &placeholder));
        let base = match value {
            Source::Fixed(value) => {
                field.editor.set_text(&value);
                base
            }
            #[cfg(feature = "reactive")]
            Source::Follows(value) => base.bound(Bound::Value(value)),
            #[cfg(feature = "reactive")]
            Source::Bound(binding) => bind_value(base, binding),
        };
        Element {
            kind: ElementKind::Field(field),
            base,
            children: Vec::new(),
        }
    }
}

/// `base`, of a field whose text and `binding` stay the same.
#[cfg(all(feature = "text-input", feature = "reactive"))]
fn bind_value(mut base: Base, binding: Binding<String>) -> Base {
    let Binding { get, set } = binding;
    let (kept, left) = (Rc::clone(&get), Rc::clone(&get));
    let hears = Handlers::new()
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
    let others = std::mem::replace(&mut base.handlers, hears);
    base.handlers.append(others);
    base.bound(Bound::Typed(get))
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
/// use scenery_ui::{IntoNode, NodeRef, RwSignal, bind, dialog, div};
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
    let mut base = Base::default();
    base.set_popup(Kind::Dialog(ClosedBy::default()));
    Dialog {
        base,
        children: Vec::new(),
    }
}

/// A run of text showing `content`: a string, or a closure that returns
/// one, called again when a signal it read changes.
pub fn text(content: impl Into<Content>) -> Text {
    Text {
        content: content.into(),
        base: Base::default(),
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
/// [`on_key`](TextInput::on_key) can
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
    let base = Base {
        flags: Flags::FOCUSABLE,
        ..Base::default()
    };
    TextInput {
        value: Bindable(Source::Fixed(String::new())),
        placeholder: Arc::default(),
        lines: Lines::One,
        base,
    }
}

/// A node that is `widget`.
pub fn custom(widget: impl Widget) -> Custom {
    Custom {
        widget: Box::new(widget),
        base: Base::default(),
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
