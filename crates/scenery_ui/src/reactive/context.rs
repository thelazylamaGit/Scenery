//! What a node provides to those in it, for a component's parts to find
//! what they are parts of.
//!
//! It is looked for up the tree, once, as a part is put in it. So it needs
//! no owners, reaches what `show` and `each` put in later, and goes with
//! the node that provides it.

use std::any::Any;
use std::collections::HashMap;
use std::fmt;

use crate::element::{Div, Element, ElementKind, IntoNode};
use crate::node::NodeId;
use crate::ui::Ui;

/// What a div is still to be given once it is known what it goes in.
pub(crate) struct Finish(Box<Finishes>);

type Finishes = dyn FnOnce(&Ui, NodeId, Div) -> Div;

impl Finish {
    /// `finish`, given the nearest `T` around the div.
    pub(crate) fn new<T: Clone + 'static>(
        finish: impl FnOnce(Option<T>, Div) -> Div + 'static,
    ) -> Self {
        Self(Box::new(move |ui, parent, div| {
            finish(ui.context(parent), div)
        }))
    }
}

impl fmt::Debug for Finish {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a closure")
    }
}

/// What a `Ui`'s nodes provide: apart from them, as few do.
#[derive(Default)]
pub(crate) struct Contexts(HashMap<NodeId, Vec<Box<dyn Any>>>);

impl Contexts {
    pub(super) fn remove(&mut self, id: NodeId) {
        if !self.0.is_empty() {
            self.0.remove(&id);
        }
    }
}

impl Ui {
    /// Has `id` provide `contexts` to what is put in it.
    pub(crate) fn provide(
        &mut self,
        id: NodeId,
        contexts: Vec<Box<dyn Any>>,
    ) {
        if !contexts.is_empty() {
            self.bindings.contexts.0.insert(id, contexts);
        }
    }

    /// The `T` that `id`, or the nearest it is in that does, provides.
    fn context<T: Clone + 'static>(&self, id: NodeId) -> Option<T> {
        let mut at = Some(id);
        while let Some(id) = at {
            let provided = self.bindings.contexts.0.get(&id);
            let mut provided = provided.into_iter().flatten().rev();
            if let Some(context) =
                provided.find_map(|any| any.downcast_ref::<T>())
            {
                return Some(context.clone());
            }
            at = self.parent(id);
        }
        None
    }

    /// `element`, given what waited until it was put in `parent`.
    pub(crate) fn finish(
        &self,
        mut element: Element,
        parent: NodeId,
    ) -> Element {
        while let ElementKind::Div = element.kind
            && let Some(extra) = &mut element.base.extra
            && !extra.finishes.is_empty()
        {
            let finishes = std::mem::take(&mut extra.finishes);
            let div = Div {
                base: element.base,
                children: element.children,
            };
            let finished =
                finishes.into_iter().fold(div, |div, finish| {
                    (finish.0)(self, parent, div)
                });
            element = finished.into_element();
        }
        element
    }
}
