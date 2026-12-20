//! Closures that act when what they read changes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use reactive_graph::owner::Owner;

use super::tracked::{Queue, Tracked};
use super::{on_cleanup, untrack};

/// A closure that runs in the next frame, and again in the frame after a
/// signal it read changes.
///
/// For what is outside the tree: saving a file, playing a sound. A node
/// follows signals through closures on it, and a value worked out from
/// others is a [`Memo`](crate::Memo).
///
/// It belongs to what is being made when it is, as an
/// [`RwSignal`](crate::RwSignal) does, and what it makes belongs to it
/// until its next run.
///
/// ```
/// use scenery_ui::{Effect, RwSignal, Ui};
///
/// let volume = RwSignal::new(0.5);
/// Effect::new(move || println!("the volume is {}", volume.get()));
/// # let mut ui = Ui::new();
/// ui.frame(); // the volume is 0.5
/// volume.set(0.7);
/// ui.frame(); // the volume is 0.7
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Effect(u64);

struct Entry {
    tracked: Tracked<u64>,
    run: RefCell<Box<dyn FnMut()>>,
    /// Holds what its last run made.
    owner: Owner,
}

/// This thread's effects. They are made where no `Ui` is at hand, so the
/// next frame of any of the thread's runs them.
#[derive(Default)]
struct Effects {
    /// Shared, so that one can stop, or make others, as it runs.
    entries: HashMap<u64, Rc<Entry>>,
    /// The next one's name; none is used twice.
    next: u64,
    queue: Arc<Queue<u64>>,
}

thread_local! {
    static EFFECTS: RefCell<Effects> = RefCell::default();
}

impl Effect {
    /// Has `f` run in the next frame, and whenever what it read changed.
    pub fn new(f: impl FnMut() + 'static) -> Self {
        let owner = Owner::new();
        let effect = EFFECTS.with_borrow_mut(|effects| {
            let name = effects.next;
            effects.next += 1;
            let tracked = Tracked::new(name, &effects.queue);
            tracked.wake();
            let run: Box<dyn FnMut()> = Box::new(f);
            let entry = Entry {
                tracked,
                run: RefCell::new(run),
                owner,
            };
            effects.entries.insert(name, Rc::new(entry));
            Self(name)
        });
        on_cleanup(move || effect.stop());
        effect
    }

    /// Stops it from running again, and drops what it made. Does nothing
    /// if it has stopped, or went with what it was made for.
    pub fn stop(self) {
        // Not while they are borrowed, as dropping what it made may stop
        // others. They may be gone as the thread ends.
        let entry = EFFECTS.try_with(|effects| {
            effects.borrow_mut().entries.remove(&self.0)
        });
        if let Ok(Some(entry)) = entry {
            entry.owner.cleanup();
        }
    }
}

/// Whether a frame has effects to run.
pub(crate) fn effects_waiting() -> bool {
    EFFECTS.with_borrow(|effects| !effects.queue.is_empty())
}

/// Runs those waiting whose signals changed. Returns whether any were
/// waiting.
pub(crate) fn run_effects() -> bool {
    let mut waiting = Vec::new();
    EFFECTS.with_borrow(|effects| effects.queue.take(&mut waiting));
    for name in &waiting {
        let entry = EFFECTS.with_borrow(|effects| {
            effects.entries.get(name).map(Rc::clone)
        });
        let Some(entry) = entry else {
            continue;
        };
        entry.tracked.run(|| {
            untrack(|| entry.owner.cleanup());
            entry.owner.with(|| entry.run.borrow_mut()());
        });
    }
    !waiting.is_empty()
}
