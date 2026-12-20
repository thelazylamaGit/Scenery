//! Signals, and what follows them.
//!
//! The graph of what depends on what is `reactive_graph`'s, the engine
//! under Leptos. What runs when it changes is ours: closures on nodes
//! ([`binding`]) and [`Effect`]s wait in queues that a frame empties, so
//! no executor is needed and a signal set ten times updates a node once.

pub(crate) mod binding;
mod effect;
mod memo;
mod signal;
mod tracked;

use reactive_graph::graph;
use reactive_graph::owner::Owner;
use send_wrapper::SendWrapper;

pub use effect::Effect;
pub(crate) use effect::{effects_waiting, run_effects};
pub use memo::Memo;
pub use signal::RwSignal;

/// Calls `f` without following the signals it reads.
pub fn untrack<T>(f: impl FnOnce() -> T) -> T {
    graph::untrack(f)
}

/// Calls `cleanup` when what is being made now goes: the nodes of a
/// [`mount_view`](crate::Ui::mount_view) when they are removed, or what an
/// [`Effect`] made when it runs again. Outside both, it is never called.
///
/// For what nothing else drops, such as a connection or a timer.
pub fn on_cleanup(cleanup: impl FnOnce() + 'static) {
    // Run on this thread, as owners are only let go by a `Ui` or a
    // queue of this thread's.
    let cleanup = SendWrapper::new(cleanup);
    Owner::on_cleanup(move || cleanup.take()());
}
