//! Components' parts and states of their own: what `::part()`, the
//! pseudo-elements for controls and `:state()` match.
//!
//! A part is a node like any other that knows its component's root and
//! its own name there. Rules for it are filed under the root's classes,
//! apart from the root's own, so only parts look at them.

use scenery_ui_style::{Part, State};

use super::cascade::Declared;
use super::{NodeId, Ui};
use crate::element::Extra;
use crate::flags::Flags;
use crate::focusgroup::Focusgroup;
use crate::style::{Class, Stylesheet};

/// What only components' roots and parts have.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Component {
    /// The root of what it is a part of, and which part it is.
    part_of: Option<(NodeId, Part)>,
    /// Its parts, some of which may have been removed.
    parts: Vec<NodeId>,
    /// What those CSS has no name for may be called.
    names: &'static [&'static str],
    /// What `:state()` finds it in.
    states: Vec<&'static str>,
    /// If the arrow keys go through what is in it, how, and what of that
    /// had focus last.
    pub(super) focusgroup: Option<(Focusgroup, Option<NodeId>)>,
}

impl Declared {
    pub(super) fn component_mut(&mut self) -> &mut Component {
        self.component.get_or_insert_default()
    }

    /// Whether it has what is number `index` of `sheet`'s classes: one, or
    /// a `:state()`, which are numbered along with them.
    pub(super) fn has(
        &self,
        sheet: &'static Stylesheet,
        index: u16,
    ) -> bool {
        let class = Class::new(sheet, index);
        self.classes.contains(&class)
            || self.component.as_ref().is_some_and(|component| {
                let mut states = component.states.iter();
                states.any(|state| is_state(class, state))
            })
    }
}

/// Whether `class` stands for `:state(name)`.
fn is_state(class: Class, name: &str) -> bool {
    let asked = class.name().strip_prefix(":state(");
    asked.and_then(|asked| asked.strip_suffix(')')) == Some(name)
}

impl Ui {
    /// Makes `id` the `part` of the component whose root is `root`, which
    /// it must be in. A stylesheet then reaches it by the root's classes:
    /// `.volume::slider-thumb`, or `.ink::part(area)`.
    ///
    /// It is part of one component, the last it was given. Returns whether
    /// both are live.
    pub fn set_part(
        &mut self,
        id: NodeId,
        root: NodeId,
        part: impl Into<Part>,
    ) -> bool {
        if !self.contains(id) || !self.contains(root) {
            return false;
        }
        let declared =
            self.declared[id.slot()].get_or_insert_default();
        let part = part.into();
        let part_of = &mut declared.component_mut().part_of;
        let before = part_of.replace((root, part));
        if before == Some((root, part)) {
            return true;
        }
        if let Some((before, _)) = before
            && let Some(declared) = &mut self.declared[before.slot()]
        {
            declared.component_mut().parts.retain(|part| *part != id);
        }
        let of_root =
            self.declared[root.slot()].get_or_insert_default();
        let mut parts =
            std::mem::take(&mut of_root.component_mut().parts);
        // Those gone are let go of only when there is no room, so that
        // adding many doesn't look through them all each time.
        if parts.len() == parts.capacity() {
            parts.retain(|part| self.contains(*part));
        }
        parts.push(id);
        if let Some(of_root) = &mut self.declared[root.slot()] {
            of_root.component_mut().parts = parts;
        }
        self.mark(id, Flags::STYLE);
        true
    }

    /// What `id` is a part of, and which part, if it is one.
    #[must_use]
    pub fn part(&self, id: NodeId) -> Option<(NodeId, Part)> {
        if !self.contains(id) {
            return None;
        }
        self.part_at(id.slot())
    }

    /// As [`part`](Self::part), of a live node.
    pub(super) fn part_at(
        &self,
        slot: usize,
    ) -> Option<(NodeId, Part)> {
        let declared = self.declared[slot].as_ref()?;
        let (root, part) = declared.component.as_ref()?.part_of?;
        // Else it was moved out, and what it was a part of is gone.
        self.contains(root).then_some((root, part))
    }

    /// Gives `id`, just made, what its builder has that few do.
    pub(super) fn add_extra(&mut self, id: NodeId, extra: Extra) {
        self.uses_focusgroups |= extra.focusgroup.is_some();
        if let Some(tooltip) = extra.tooltip {
            self.add_tooltip(id, tooltip);
        }
        if !extra.part_names.is_empty()
            || !extra.states.is_empty()
            || extra.focusgroup.is_some()
        {
            let declared =
                self.declared[id.slot()].get_or_insert_default();
            let component = declared.component_mut();
            component.names = extra.part_names;
            component.states = extra.states;
            component.focusgroup =
                extra.focusgroup.map(|kind| (kind, None));
        }
        #[cfg(feature = "reactive")]
        {
            self.provide(id, extra.contexts);
            self.name(id, extra.refs);
            if let Some((root, part)) = extra.part_of
                && let Some(root) = root.get_untracked()
            {
                self.set_part(id, root, part);
            }
        }
    }

    /// Puts `id` in a state of its own, which `:state(name)` finds it in,
    /// or takes it out. Returns whether `id` is live.
    ///
    /// For what CSS has no pseudo-class for, such as a number being
    /// dragged.
    pub fn set_state(
        &mut self,
        id: NodeId,
        name: &'static str,
        on: bool,
    ) -> bool {
        if !self.contains(id) {
            return false;
        }
        if self.has_state(id, name) == on {
            return true;
        }
        let declared =
            self.declared[id.slot()].get_or_insert_default();
        let states = &mut declared.component_mut().states;
        if on {
            states.push(name);
        } else {
            states.retain(|state| *state != name);
        }
        self.mark(id, Flags::STYLE);
        self.mark_parts(id);
        for class in self.filed_under(id) {
            let sheet = class.sheet();
            let asked = (0..sheet.class_count())
                .map(|index| Class::new(sheet, index))
                .find(|class| is_state(*class, name));
            if let Some(asked) = asked {
                self.restyle_inside(id, asked);
            }
        }
        self.inside_changed(self.parent(id), None);
        true
    }

    /// Whether `id` is live and in the state `:state(name)` finds.
    #[must_use]
    pub fn has_state(&self, id: NodeId, name: &str) -> bool {
        self.contains(id)
            && self.declared[id.slot()]
                .as_ref()
                .and_then(|declared| declared.component.as_ref())
                .is_some_and(|component| {
                    component.states.contains(&name)
                })
    }

    /// The parts of `id` that are still there.
    fn parts(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let declared = self.declared[id.slot()].as_ref();
        let component = declared.and_then(|d| d.component.as_ref());
        let parts = component.into_iter().flat_map(|c| &c.parts);
        parts.copied().filter(|part| self.contains(*part))
    }

    /// Marks the parts of `id`, whose classes or `:state()` changed.
    pub(super) fn mark_parts(&self, id: NodeId) {
        for part in self.parts(id) {
            self.mark(part, Flags::STYLE);
        }
    }

    /// Marks the parts of `id` that a rule of `class`, one of its, styles
    /// by any of `state` being so of `id`: a slider may have a hundred
    /// ticks, and a rule only for its track.
    pub(super) fn root_state_changed(
        &self,
        id: NodeId,
        class: Class,
        state: State,
    ) {
        let rules = class.sheet().rules();
        let asks = |part: Part| {
            class.info().parts.iter().any(|&index| {
                let rule = &rules[usize::from(index)];
                let subject = &rule.subject;
                (subject.state | subject.not_state).intersects(state)
                    && rule.part.is_some_and(|r| part.is(r.part))
            })
        };
        for id in self.parts(id) {
            if self.part_at(id.slot()).is_some_and(|(_, p)| asks(p)) {
                self.mark(id, Flags::STYLE);
            }
        }
    }

    /// Whether a rule for `id` as a part depends on any of `state` being
    /// so of it.
    pub(super) fn part_depends_on(
        &self,
        id: NodeId,
        state: State,
    ) -> bool {
        self.part_at(id.slot()).is_some_and(|(root, _)| {
            self.filed_under(root)
                .any(|c| c.info().part_states.intersects(state))
        })
    }

    /// Says on standard error if a rule of `class`, given to `id`, is for
    /// a `::part()` that `id` has none of. That can't be known while
    /// compiling, as a stylesheet doesn't say what its classes are for.
    #[cfg(debug_assertions)]
    pub(super) fn check_parts(&self, id: NodeId, class: Class) {
        use std::collections::HashSet;
        use std::sync::Mutex;

        /// What was said, to say it once.
        static SAID: Mutex<Option<HashSet<(String, &str)>>> =
            Mutex::new(None);

        let Some((name, has)) = self.missing_part(id, class) else {
            return;
        };
        let sheet = std::ptr::from_ref(class.sheet());
        let said = (format!("{sheet:p}{class:?}"), name);
        let mut all = SAID.lock().expect("lock poisoned");
        if all.get_or_insert_default().insert(said) {
            let has = if has.is_empty() {
                "has no parts of its own".into()
            } else {
                format!("has only: {}", has.join(", "))
            };
            eprintln!(
                "scenery_ui: a rule is for `{class:?}::part({name})`, \
                 but what has that class {has}"
            );
        }
    }

    /// The first part `class` has a rule for that `id` hasn't, with those
    /// it has.
    #[cfg(debug_assertions)]
    fn missing_part(
        &self,
        id: NodeId,
        class: Class,
    ) -> Option<(&'static str, &'static [&'static str])> {
        let rules = class.info().parts;
        if rules.is_empty() {
            return None;
        }
        let declared = self.declared[id.slot()].as_ref();
        let has = declared
            .and_then(|declared| declared.component.as_ref())
            .map_or(&[][..], |component| component.names);
        rules.iter().find_map(|&rule| {
            let rule = &class.sheet().rules()[usize::from(rule)];
            match rule.part?.part {
                Part::Named(name) if !has.contains(&name) => {
                    Some((name, has))
                }
                _ => None,
            }
        })
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use crate::{NodeBuilder, div, harness::Harness};

    mod css {
        crate::css!(
            ".ink::part(area) { opacity: 1; }
             .ink::part(aera):hover { opacity: 0; }
             .ink::slider-thumb { opacity: 0; }
             .plain { opacity: 1; }"
        );
    }

    #[test]
    fn a_part_a_component_hasnt_is_found() {
        let mut h = Harness::new();
        let named = h.mount(div().parts(&["area"]));
        let right = h.mount(div().parts(&["area", "aera"]));
        let plain = h.mount(div());
        let missing = |id, class| {
            let missing = h.ui().missing_part(id, class);
            missing.map(|(name, _)| name)
        };
        assert_eq!(missing(named, css::ink), Some("aera"));
        assert_eq!(missing(right, css::ink), None);
        assert_eq!(missing(plain, css::ink), Some("area"));
        assert_eq!(missing(plain, css::plain), None);
    }
}
