//! What every kind of node has, whichever builder describes it.

#[cfg(feature = "reactive")]
use std::any::Any;
#[cfg(feature = "reactive")]
use std::rc::Rc;

use scenery_ui_style::{Declaration, StyleTarget, Tag};
#[cfg(feature = "reactive")]
use scenery_ui_style::{Follow, FollowTarget, Part};

use super::{Condition, Content, Number, Tooltip, Tristate};
use crate::access::{Access, RangePart};
use crate::bindable::Source;
use crate::event::Handlers;
use crate::flags::Flags;
use crate::focusgroup::Focusgroup;
use crate::popup::{Kind, Popover, Popup};
#[cfg(feature = "reactive")]
use crate::reactive::{
    NodeRef,
    binding::{Bound, Relation},
    context::Finish,
};
use crate::style::{Class, Style};
#[cfg(feature = "reactive")]
use crate::{bindable::Binding, reactive::untrack};

/// The properties every kind of node has: its style, classes, handlers and
/// what assistive technology is told.
///
/// The methods of [`Styled`](crate::style::Styled) and
/// [`NodeBuilder`](crate::NodeBuilder) change these. A control made on a
/// node gives them out with [`AsNode`](crate::AsNode).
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
    pub(super) fn add_handler(
        &mut self,
        add: impl FnOnce(Handlers) -> Handlers,
    ) {
        self.handlers = add(std::mem::take(&mut self.handlers));
    }

    pub(super) fn merge_style(&mut self, style: Style) {
        #[cfg(feature = "reactive")]
        for declaration in style.declarations() {
            self.bindings
                .retain_mut(|bound| bound.leave(declaration));
        }
        self.style.merge(style);
    }

    /// Has all that `over` sets go over this.
    pub(super) fn merge(&mut self, over: Self) {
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
    pub(super) fn bound(mut self, bound: Bound) -> Self {
        self.bindings.push(bound);
        self
    }

    pub(super) fn add_class(&mut self, class: Class) {
        #[cfg(feature = "reactive")]
        self.leave_class(class);
        if !self.classes.contains(&class) {
            self.classes.push(class);
        }
    }

    pub(super) fn add_class_if(
        &mut self,
        condition: Condition,
        class: Class,
    ) {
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
    pub(super) fn leave_class(&mut self, class: Class) {
        self.bindings.retain(
            |b| !matches!(b, Bound::Class(c, _) if *c == class),
        );
    }

    pub(super) fn set_state(
        &mut self,
        name: &'static str,
        on: Condition,
    ) {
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

    pub(super) fn set_disabled(&mut self, disabled: Condition) {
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

    pub(super) fn set_label(&mut self, label: Content) {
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

    pub(super) fn set_toggled(&mut self, toggled: Tristate) {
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

    pub(super) fn set_selected(&mut self, selected: Condition) {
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
    pub(super) fn set_range(
        &mut self,
        what: RangePart,
        number: Number,
    ) {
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

    pub(super) fn set_value_text(&mut self, text: Content) {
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
    pub(super) fn set_popup(&mut self, kind: Kind) {
        let open = self.popup.is_some_and(|popup| popup.open);
        self.popup = Some(Popup { kind, open });
    }

    /// Has it open and close by `open`; as a popover, if it isn't said
    /// to be anything.
    pub(super) fn set_open(&mut self, open: Source<bool>) {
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
    pub(super) fn bind_open(&mut self, binding: Binding<bool>) {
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
    pub(super) fn relate(
        &mut self,
        relation: Relation,
        node: NodeRef,
    ) {
        self.bindings.retain(
            |b| !matches!(b, Bound::Related(r, _) if *r == relation),
        );
        self.bindings.push(Bound::Related(relation, node));
    }

    pub(super) fn set_flag(&mut self, flag: Flags, on: bool) {
        self.explicit_flags |= flag;
        self.flags = if on {
            self.flags | flag
        } else {
            self.flags.difference(flag)
        };
    }
}
