//! `:has()`: what is styled by what is in it.
//!
//! Matching goes down the tree, and looks through what is in a node once in
//! each style pass, however many rules and nodes ask. A change goes up it,
//! to the nodes that have a rule asking about what they are in. No node is
//! looked at if no sheet in use asks about such a change.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr;

use scenery_ui_style::{Compound, State, Stylesheet};

use super::Ui;
use crate::flags::Flags;
use crate::node::NodeId;
use crate::style::Class;

/// The sheets with a `:has()`, and what they found.
#[derive(Default)]
pub(super) struct Has {
    /// Those in use.
    sheets: Vec<&'static Stylesheet>,
    /// Whether what a compound asks for, by its address, is in a node: kept
    /// while a style pass runs, as nothing it asks about changes in one.
    found: RefCell<Option<HashMap<(NodeId, usize), bool>>>,
}

impl Has {
    /// Notes that `sheet` is in use.
    pub(super) fn use_sheet(&mut self, sheet: &'static Stylesheet) {
        if sheet.has().is_some() && !self.sheets.contains(&sheet) {
            self.sheets.push(sheet);
        }
    }

    /// Keeps what is found from now on, until [`end`](Self::end).
    pub(super) fn begin(&mut self) {
        if !self.sheets.is_empty() {
            *self.found.get_mut() = Some(HashMap::new());
        }
    }

    /// Lets go of what was found, as the pass is over.
    pub(super) fn end(&mut self) {
        *self.found.get_mut() = None;
    }
}

impl Ui {
    /// Whether some node in `id` is what `asked`, of `sheet`, asks for.
    pub(super) fn holds(
        &self,
        id: NodeId,
        sheet: &'static Stylesheet,
        asked: &'static Compound,
    ) -> bool {
        let key = (id, ptr::from_ref(asked).addr());
        let kept =
            |found: &HashMap<_, bool>| found.get(&key).copied();
        if let Some(found) =
            self.has.found.borrow().as_ref().and_then(kept)
        {
            return found;
        }
        let asks_disabled =
            (asked.state | asked.not_state).contains(State::DISABLED);
        let found = self.descendants(id).skip(1).any(|id| {
            // What it inherits isn't worked out yet.
            let disabled = asks_disabled && self.is_disabled(id);
            let state = self.state(id, disabled);
            self.is(id, state, sheet, asked)
        });
        if let Some(all) = &mut *self.has.found.borrow_mut() {
            all.insert(key, found);
        }
        found
    }

    /// Whether `id` or a node it is in is disabled.
    fn is_disabled(&self, id: NodeId) -> bool {
        self.lineage(id).any(|id| {
            self.flags(id)
                .is_some_and(|f| f.contains(Flags::DISABLED))
        })
    }

    /// Marks what is styled by there being a node in `inner` or what that is
    /// in, as one came, went or changed: any of `state`, or anything if
    /// `None`.
    pub(super) fn inside_changed(
        &self,
        inner: Option<NodeId>,
        state: Option<State>,
    ) {
        let asks = |has: Option<State>| {
            has.is_some_and(|has| {
                state.is_none_or(|state| has.intersects(state))
            })
        };
        if !self.has.sheets.iter().any(|sheet| asks(sheet.has())) {
            return;
        }
        for id in inner.into_iter().flat_map(|id| self.lineage(id)) {
            for class in self.filed_under(id) {
                if asks(class.info().has) {
                    self.mark(id, Flags::STYLE);
                    self.mark_parts(id);
                    self.restyle_inside(id, class);
                }
            }
            if self.parent(id).is_none() {
                self.root_inside_changed(id, asks);
            }
        }
    }

    /// As [`inside_changed`](Self::inside_changed), for the rules of `root`
    /// that name no class.
    fn root_inside_changed(
        &self,
        root: NodeId,
        asks: impl Fn(Option<State>) -> bool,
    ) {
        for &sheet in &self.has.sheets {
            let info = sheet.root();
            if asks(info.has) {
                self.mark(root, Flags::STYLE);
                self.restyle_classed(root, |class: Class| {
                    class.sheet() == sheet
                        && info.inside.contains(&class.index())
                });
            }
        }
    }
}
