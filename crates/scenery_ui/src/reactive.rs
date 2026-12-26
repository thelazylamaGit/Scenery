//! Signals, and what follows them.
//!
//! The graph of what depends on what is `reactive_graph`'s, the engine
//! under Leptos. What runs when it changes is ours: [`show`] and [`each`]
//! ([`region`]), [`Effect`]s, and closures on nodes ([`binding`]) wait in
//! queues that a frame empties, so no executor is needed and a signal set
//! ten times updates a node once.

pub(crate) mod binding;
pub(crate) mod context;
mod effect;
mod heights;
mod memo;
mod node_ref;
pub(crate) mod region;
mod selector;
mod signal;
mod tracked;
mod virtualized;

use reactive_graph::graph;
use reactive_graph::owner::Owner;
use send_wrapper::SendWrapper;

use crate::ui::Ui;

pub use effect::Effect;
pub(crate) use effect::{effects_waiting, report_loop, run_effects};
pub use memo::Memo;
pub use node_ref::NodeRef;
pub use region::{Each, Show, each, show};
pub use selector::Selector;
pub use signal::{ArcRwSignal, RwSignal};

/// Calls `f` without following the signals it reads.
pub fn untrack<T>(f: impl FnOnce() -> T) -> T {
    graph::untrack(f)
}

/// Calls `cleanup` when what is being made now goes: the nodes of a
/// [`mount_view`](crate::Ui::mount_view) when they are removed, or what an
/// [`Effect`] made when it runs again. In a handler, when the nodes its
/// node was made with are removed, or with the `Ui` if a
/// [`mount`](crate::Ui::mount) made them. Outside all of them, it is never
/// called.
///
/// For what nothing else drops, such as a connection or a timer.
pub fn on_cleanup(cleanup: impl FnOnce() + 'static) {
    // Run on this thread, as owners are only let go by a `Ui` or a
    // queue of this thread's.
    let cleanup = SendWrapper::new(cleanup);
    Owner::on_cleanup(move || cleanup.take()());
}

/// `change`, with what it makes belonging to what is being made now, as if
/// it ran now.
pub(crate) fn owned_here(
    change: impl FnOnce(&mut Ui) + 'static,
) -> impl FnOnce(&mut Ui) + 'static {
    let owner = Owner::current();
    move |ui| match owner {
        Some(owner) => owner.with(|| change(ui)),
        None => change(ui),
    }
}
