//! The methods builders have: those of every node, and of one that holds
//! others.

use accesskit::{Orientation, Role};
#[cfg(feature = "reactive")]
use scenery_ui_style::Part;
use scenery_ui_style::Tag;
use ui_events::keyboard::KeyboardEvent;
use ui_events::pointer::PointerEvent;

use super::{
    Child, Condition, Content, Div, IntoChildren, NodeProps, Number,
    Tooltip, Tristate,
};
use crate::access::{AccessEvent, RangePart};
use crate::event::{
    DragEvent, EventCx, FocusEvent, InterestEvent, ScrollEvent,
    TextEvent,
};
use crate::flags::Flags;
use crate::focusgroup::Focusgroup;
#[cfg(feature = "reactive")]
use crate::popup::PopoverTargetAction;
#[cfg(feature = "reactive")]
use crate::reactive::{NodeRef, binding::Relation};
use crate::style::{Class, Style, Styled};

/// The style, handlers and state every node has, whatever kind it is.
///
/// Every builder has these. A component made on a builder has them too,
/// with [`Styled`]'s and [`Tailwind`](crate::style::Tailwind)'s, once
/// [`AsNode`](crate::AsNode) says which node it is:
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
    /// focus, or not (as by default). A [`dialog`](crate::dialog())
    /// does without it.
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
    /// by what it is: see [`Access`](crate::Access).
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
    /// [`Toggled::Mixed`](crate::Toggled::Mixed) for a checkbox that
    /// stands for several of which only some are ticked.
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
    /// changes. A stylesheet finds one whose [`role`](Self::role) is an
    /// option as `:checked` while it is.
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
    /// [`Handlers::on_click`](crate::Handlers::on_click).
    fn on_click(
        mut self,
        f: impl FnMut(&mut EventCx<'_>) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_click(f));
        self
    }

    /// Calls `f` with pointer events at this node or below
    /// it: see
    /// [`Handlers::on_pointer`](crate::Handlers::on_pointer).
    fn on_pointer(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_pointer(f));
        self
    }

    /// Calls `f` with pointer events before the nodes below
    /// see them: see
    /// [`Handlers::on_pointer_capture`](crate::Handlers::on_pointer_capture).
    fn on_pointer_capture(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_pointer_capture(f));
        self
    }

    /// Calls `f` with keys while this node, or one below
    /// it, has focus: see
    /// [`Handlers::on_key`](crate::Handlers::on_key).
    fn on_key(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_key(f));
        self
    }

    /// Calls `f` with keys before the nodes below see them: see
    /// [`Handlers::on_key_capture`](crate::Handlers::on_key_capture).
    fn on_key_capture(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_key_capture(f));
        self
    }

    /// Calls `f` with text entered at this node or below it: see
    /// [`Handlers::on_text`](crate::Handlers::on_text).
    fn on_text(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &TextEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_text(f));
        self
    }

    /// Calls `f` with what is dragged over this node or
    /// below it: see
    /// [`Handlers::on_drag`](crate::Handlers::on_drag).
    fn on_drag(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &DragEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_drag(f));
        self
    }

    /// Calls `f` when this node gains or loses focus: see
    /// [`Handlers::on_focus`](crate::Handlers::on_focus).
    fn on_focus(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &FocusEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_focus(f));
        self
    }

    /// Calls `f` when another node shows interest in this one, or
    /// no longer does: see
    /// [`Handlers::on_interest`](crate::Handlers::on_interest).
    fn on_interest(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &InterestEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_interest(f));
        self
    }

    /// Calls `f` when this node's window was zoomed, with how far it
    /// is now: see [`Handlers::on_zoom`](crate::Handlers::on_zoom).
    fn on_zoom(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, f64) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_zoom(f));
        self
    }

    /// Calls `f` when assistive technology asks something of this
    /// node, such as to raise its number: see
    /// [`Handlers::on_access`](crate::Handlers::on_access).
    fn on_access(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &AccessEvent) + 'static,
    ) -> Self {
        self.target_mut().add_handler(|h| h.on_access(f));
        self
    }

    /// Calls `f` when what is in this node was scrolled: see
    /// [`Handlers::on_scroll`](crate::Handlers::on_scroll).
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
