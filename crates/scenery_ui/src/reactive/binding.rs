//! Closures that parts of nodes follow.
//!
//! Where an [`Effect`](super::Effect) has an owner and a place in a map,
//! a binding is a closure and what it read. All it does is return a value,
//! so nothing is dropped between its runs: what it makes all the same goes
//! with its component.

use std::collections::BTreeSet;
use std::fmt;
use std::mem;
use std::rc::Rc;
use std::sync::Arc;

use accesskit::Toggled;
use reactive_graph::owner::Owner;
use scenery_ui_style::{Declaration, Follow};

use super::NodeRef;
use super::context::Contexts;
use super::region::{Region, RegionName};
use super::tracked::{Queue, Tracked};
use super::{effects_waiting, report_loop, run_effects};
use crate::access::{Access, RangePart, Related};
use crate::element::{Element, IntoNode};
use crate::flags::Flags;
use crate::node::NodeId;
use crate::style::Class;
use crate::ui::{TreeError, Ui};

/// How many times in one frame effects may set what others follow. Past
/// it the rest wait for the next frame, so two that set each other for
/// ever don't stop the window.
const ROUNDS: usize = 100;

/// How many of the last of those rounds tell which effects are to blame:
/// enough for any that take turns, few enough that what ran only at first
/// isn't named.
const LAST_ROUNDS: usize = 20;

/// A part of a node, and the closure it follows.
pub(crate) enum Bound {
    Style(Follow),
    Text(Box<dyn Fn() -> Arc<str>>),
    #[cfg(feature = "text-input")]
    Value(Box<dyn Fn() -> String>),
    /// A value that what is typed also sets.
    #[cfg(feature = "text-input")]
    Typed(Rc<dyn Fn() -> String>),
    Class(Class, Box<dyn Fn() -> bool>),
    /// Whether it is in a `:state()`.
    State(&'static str, Box<dyn Fn() -> bool>),
    Disabled(Box<dyn Fn() -> bool>),
    Label(Box<dyn Fn() -> Arc<str>>),
    Toggled(Box<dyn Fn() -> Toggled>),
    Selected(Box<dyn Fn() -> bool>),
    /// A number it tells assistive technology.
    Range(RangePart, Box<dyn Fn() -> f64>),
    /// What is said for that.
    ValueText(Box<dyn Fn() -> Arc<str>>),
    /// Whether the popover or dialog is open.
    Open(Rc<dyn Fn() -> bool>),
    /// What it names of other nodes.
    Related(Relation, NodeRef),
}

/// How a node relates to another, for assistive technology.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Relation {
    LabelledBy,
    Controls,
    /// It opens and closes the other.
    Opens,
    /// The other shows while the pointer or the keyboard is on it.
    Interest,
    /// It is the other's label.
    Labels,
}

impl Bound {
    /// Leaves `declaration`'s property to it. Returns whether there is
    /// more this sets.
    pub(crate) fn leave(
        &mut self,
        declaration: &Declaration,
    ) -> bool {
        match self {
            Self::Style(follow) => follow.leave(declaration),
            _ => true,
        }
    }

    /// Leaves what `other` sets to it. Returns whether there is more this
    /// sets.
    pub(crate) fn leave_to(&mut self, other: &Follow) -> bool {
        match self {
            Self::Style(follow) => follow.leave_to(other),
            _ => true,
        }
    }
}

impl Bound {
    /// Whether a node that says `access` and sets `explicit_flags`, and is in
    /// `states`, fixes what this sets.
    pub(crate) fn is_fixed_by(
        &self,
        access: &Access,
        explicit_flags: Flags,
        states: &[&'static str],
    ) -> bool {
        match self {
            Self::State(name, _) => states.contains(name),
            Self::Disabled(_) => {
                explicit_flags.contains(Flags::DISABLED)
            }
            Self::Label(_) => access.label.is_some(),
            Self::Toggled(_) => access.toggled.is_some(),
            Self::Selected(_) => access.selected.is_some(),
            Self::Range(what, _) => {
                access.range().is_some_and(|range| {
                    match what {
                        RangePart::Now => range.now,
                        RangePart::Min => range.min,
                        RangePart::Max => range.max,
                    }
                    .is_some()
                })
            }
            Self::ValueText(_) => {
                access.range().is_some_and(|r| r.text.is_some())
            }
            _ => false,
        }
    }

    /// Leaves what `over` sets to it, whatever that is. Returns whether
    /// there is more this sets.
    pub(crate) fn leave_to_bound(&mut self, over: &Self) -> bool {
        match (&mut *self, over) {
            (Self::Style(mine), Self::Style(over)) => {
                mine.leave_to(over)
            }
            (Self::Class(mine, _), Self::Class(over, _)) => {
                mine != over
            }
            (Self::State(mine, _), Self::State(over, _)) => {
                mine != over
            }
            (Self::Range(mine, _), Self::Range(over, _)) => {
                mine != over
            }
            (Self::Related(mine, _), Self::Related(over, _)) => {
                mine != over
            }
            // What is left is one thing each.
            _ => mem::discriminant(self) != mem::discriminant(over),
        }
    }
}

impl fmt::Debug for Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Style(_) => "Style",
            Self::Text(_) => "Text",
            #[cfg(feature = "text-input")]
            Self::Value(_) => "Value",
            #[cfg(feature = "text-input")]
            Self::Typed(_) => "Typed",
            Self::Class(..) => "Class",
            Self::State(..) => "State",
            Self::Disabled(_) => "Disabled",
            Self::Label(_) => "Label",
            Self::Toggled(_) => "Toggled",
            Self::Selected(_) => "Selected",
            Self::Range(..) => "Range",
            Self::ValueText(_) => "ValueText",
            Self::Open(_) => "Open",
            Self::Related(..) => "Related",
        })
    }
}

/// Names a binding: its node, and its place among the node's.
type Name = (NodeId, u32);

struct Binding {
    tracked: Tracked<Name>,
    bound: Bound,
}

/// What of one node follows signals, or goes with it.
#[derive(Default)]
pub(super) struct Reactive {
    bindings: Vec<Binding>,
    /// What names it.
    refs: Vec<NodeRef>,
    /// Holds the signals and effects made for it, if it was made by a
    /// [`mount_view`](Ui::mount_view), or for a region.
    pub(super) owner: Option<Owner>,
    /// What keeps the nodes before it, if it is a marker.
    pub(super) region: Option<Region>,
}

/// A `Ui`'s bindings.
#[derive(Default)]
pub(crate) struct Bindings {
    /// Each node's, by slot; `None` if it has none.
    nodes: Vec<Option<Box<Reactive>>>,
    queue: Arc<Queue<Name>>,
    pub(super) regions: Arc<Queue<RegionName>>,
    /// How many regions were made, to order them by.
    pub(super) regions_made: u64,
    /// The markers of regions to [`fill`](super::region::Contents::fill)
    /// after layout.
    pub(crate) lists: Vec<NodeId>,
    /// Those being run, kept for its allocation.
    running: Vec<Name>,
    /// Holds what handlers make on nodes that no
    /// [`mount_view`](Ui::mount_view) made.
    owner: Owner,
    /// What nodes provide to those in them.
    pub(super) contexts: Contexts,
}

impl Bindings {
    pub(super) fn of(&mut self, id: NodeId) -> &mut Reactive {
        let slot = id.slot();
        if self.nodes.len() <= slot {
            self.nodes.resize_with(slot + 1, || None);
        }
        self.nodes[slot].get_or_insert_default()
    }

    /// The region whose marker is `id`, unless it is being updated.
    pub(crate) fn region(&self, id: NodeId) -> Option<&Region> {
        self.nodes.get(id.slot())?.as_ref()?.region.as_ref()
    }

    /// Has the region whose marker is `at` bring row `row` into view.
    /// Returns whether there is one.
    pub(crate) fn go_to(&mut self, at: NodeId, row: usize) -> bool {
        let Some(region) = &mut self.of(at).region else {
            return false;
        };
        region.go_to(row);
        true
    }

    /// Drops the bindings of `id`, which was removed, and has what names
    /// it name nothing. Returns the owner of what was made for it, to let
    /// go once nothing can read it.
    pub(crate) fn remove(&mut self, id: NodeId) -> Option<Owner> {
        self.contexts.remove(id);
        let reactive = self.nodes.get_mut(id.slot())?.take()?;
        for node_ref in reactive.refs {
            node_ref.clear(id);
        }
        reactive.owner
    }
}

impl Ui {
    /// Puts the nodes `view` makes in `parent`, as its last child, as
    /// [`mount`](Self::mount) does. The signals, memos and effects made in
    /// `view` belong to them, and go when they are removed.
    ///
    /// So a component is a function that makes its state and returns its
    /// nodes. It runs once; after that only its closures do.
    ///
    /// ```
    /// use scenery_ui::{
    ///     IntoNode, NodeBuilder, ParentBuilder, RwSignal, Ui, div,
    /// };
    ///
    /// fn counter() -> impl IntoNode {
    ///     let count = RwSignal::new(0);
    ///     div()
    ///         .child(move || format!("Clicked {} times", count.get()))
    ///         .on_click(move |_| count.update(|n| *n += 1))
    /// }
    ///
    /// let mut ui = Ui::new();
    /// let window = ui.add_window();
    /// let id = ui.mount_view(ui.content(window), counter)?;
    /// let label = ui.children(id).next().unwrap();
    /// assert_eq!(ui.text(label), Some("Clicked 0 times"));
    /// # Ok::<(), scenery_ui::TreeError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// As [`mount`](Self::mount). `view` isn't called then.
    pub fn mount_view<N: IntoNode>(
        &mut self,
        parent: NodeId,
        view: impl FnOnce() -> N,
    ) -> Result<NodeId, TreeError> {
        self.check_parent(parent)?;
        // Not below the current owner: it goes with its nodes, and not
        // with the component whose handler mounted it.
        let owner = Owner::default();
        // Built in it too, as a closure may make signals the first time.
        let id = owner.with(|| {
            let element: Element = view().into_element();
            self.mount(parent, element)
        })?;
        self.bindings.of(id).owner = Some(owner);
        Ok(id)
    }

    /// Holds what `id`'s handlers make: the owner of the nearest
    /// [`mount_view`](Self::mount_view) it is in, or else the `Ui`'s.
    pub(crate) fn owner_of(&self, id: NodeId) -> Owner {
        let mut at = Some(id);
        while let Some(id) = at {
            let reactive = self.bindings.nodes.get(id.slot());
            if let Some(Some(reactive)) = reactive
                && let Some(owner) = &reactive.owner
            {
                return owner.clone();
            }
            at = self.parent(id);
        }
        self.bindings.owner.clone()
    }

    /// Has `refs` name `id`, until it is removed.
    pub(crate) fn name(&mut self, id: NodeId, refs: Vec<NodeRef>) {
        if refs.is_empty() {
            return;
        }
        for node_ref in &refs {
            node_ref.fill(id);
        }
        self.bindings.of(id).refs = refs;
    }

    /// Has `id` follow `bound`, and sets it to what that is now.
    pub(crate) fn bind(&mut self, id: NodeId, bound: Vec<Bound>) {
        if bound.is_empty() {
            return;
        }
        let queue = Arc::clone(&self.bindings.queue);
        let reactive = self.bindings.of(id);
        for (at, bound) in (0_u32..).zip(bound) {
            let tracked = Tracked::new((id, at), &queue);
            reactive.bindings.push(Binding { tracked, bound });
        }
        let Some(reactive) = self.bindings.nodes[id.slot()].take()
        else {
            return;
        };
        for binding in &reactive.bindings {
            self.run_binding(id, binding);
        }
        self.bindings.nodes[id.slot()] = Some(reactive);
    }

    /// Calls `binding`'s closure if what it read changed, and sets the
    /// part of `id` that follows it.
    fn run_binding(&mut self, id: NodeId, binding: &Binding) {
        match &binding.bound {
            Bound::Style(follow) => {
                binding.tracked.run(|| {
                    follow.run(|declaration| {
                        self.declare(id, declaration);
                    });
                });
            }
            Bound::Text(content) => {
                if let Some(content) = binding.tracked.run(content) {
                    self.set_text(id, content);
                }
            }
            #[cfg(feature = "text-input")]
            Bound::Value(value) => {
                if let Some(value) = binding.tracked.run(value) {
                    self.set_value(id, &value);
                }
            }
            #[cfg(feature = "text-input")]
            Bound::Typed(value) => {
                if let Some(value) = binding.tracked.run(&**value) {
                    self.correct_value(id, &value);
                }
            }
            Bound::Class(class, holds) => {
                if let Some(holds) = binding.tracked.run(holds) {
                    self.set_class(id, *class, holds);
                }
            }
            Bound::State(name, holds) => {
                if let Some(holds) = binding.tracked.run(holds) {
                    self.set_state(id, name, holds);
                }
            }
            Bound::Disabled(disabled) => {
                if let Some(disabled) = binding.tracked.run(disabled)
                {
                    self.set_disabled(id, disabled);
                }
            }
            Bound::Label(label) => {
                if let Some(label) = binding.tracked.run(label) {
                    self.set_access(id, |a| a.label(label));
                }
            }
            Bound::Toggled(toggled) => {
                if let Some(toggled) = binding.tracked.run(toggled) {
                    self.set_access(id, |a| a.toggled(toggled));
                }
            }
            Bound::Selected(selected) => {
                if let Some(selected) = binding.tracked.run(selected)
                {
                    self.set_access(id, |a| a.selected(selected));
                }
            }
            Bound::Range(what, number) => {
                if let Some(number) = binding.tracked.run(number) {
                    self.set_access(id, |a| what.say(a, number));
                }
            }
            Bound::ValueText(text) => {
                if let Some(text) = binding.tracked.run(text) {
                    self.set_access(id, |a| a.value_text(text));
                }
            }
            Bound::Open(open) => {
                if let Some(open) = binding.tracked.run(&**open) {
                    self.want_open(id, open, true);
                }
            }
            Bound::Related(relation, node) => {
                // One whose component went names nothing.
                let named = || node.try_get().flatten();
                if let Some(to) = binding.tracked.run(named) {
                    let change =
                        |related: &mut Related| match relation {
                            Relation::LabelledBy => {
                                related.labelled_by = to
                            }
                            Relation::Controls => {
                                related.controls = to
                            }
                            Relation::Opens => related.popover = to,
                            Relation::Interest => {
                                related.interest = to;
                            }
                            Relation::Labels => related.labels = to,
                        };
                    self.set_access(id, |a| a.relate(change));
                }
            }
        }
    }

    /// Whether anything waits to run because a signal changed.
    pub(crate) fn signals_changed(&self) -> bool {
        !self.bindings.queue.is_empty()
            || !self.bindings.regions.is_empty()
            || effects_waiting()
    }

    /// Runs what follows the signals that changed: regions and effects
    /// until they settle, then bindings, so a node is set once to what it
    /// ends as.
    ///
    /// Regions go first, and after each effect, so that nothing in one
    /// runs when it is about to be taken out, perhaps as what it reads is
    /// no longer there.
    pub(crate) fn follow_signals(&mut self) {
        let mut looping = BTreeSet::new();
        for round in 0..ROUNDS {
            if !self.signals_changed() {
                return;
            }
            self.run_regions();
            let ran = run_effects(|at| {
                if round >= ROUNDS - LAST_ROUNDS {
                    looping.insert(at);
                }
                self.run_regions();
            });
            if ran {
                continue;
            }
            self.run_bindings();
        }
        if effects_waiting() {
            report_loop(&looping);
        }
    }

    fn run_bindings(&mut self) {
        let mut running = mem::take(&mut self.bindings.running);
        self.bindings.queue.take(&mut running);
        for (id, at) in running.drain(..) {
            if !self.contains(id) {
                continue;
            }
            // Taken out while it runs, so the node can be changed.
            let Some(reactive) =
                self.bindings.nodes[id.slot()].take()
            else {
                continue;
            };
            if let Some(binding) = reactive.bindings.get(at as usize)
            {
                let owner = match &reactive.owner {
                    Some(owner) => owner.clone(),
                    None => self.owner_of(id),
                };
                owner.with(|| self.run_binding(id, binding));
            }
            self.bindings.nodes[id.slot()] = Some(reactive);
        }
        self.bindings.running = running;
    }
}
