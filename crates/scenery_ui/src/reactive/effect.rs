//! Closures that act when what they read changes.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::panic::Location;
use std::rc::Rc;
use std::sync::Arc;

use hashbrown::HashMap;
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
/// # let now = std::time::Duration::ZERO;
/// ui.frame(now); // the volume is 0.5
/// volume.set(0.7);
/// ui.frame(now); // the volume is 0.7
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Effect(u64);

struct Entry {
    tracked: Tracked<u64>,
    run: RefCell<Box<dyn FnMut()>>,
    /// Holds what its last run made.
    owner: Owner,
    /// Where it was made, to name it by in a report.
    made_at: &'static Location<'static>,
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
    /// Those said to set each other for ever, to say it once.
    reported: BTreeSet<&'static Location<'static>>,
}

thread_local! {
    static EFFECTS: RefCell<Effects> = RefCell::default();
}

impl Effect {
    /// Has `f` run in the next frame, and whenever what it read changed.
    ///
    /// Effects that keep setting what each other read never settle. A
    /// frame gives up on them after many rounds, and says so once on
    /// standard error.
    #[track_caller]
    pub fn new(f: impl FnMut() + 'static) -> Self {
        // Not below the current owner, which stops it on going: as one,
        // it would also stay in that owner's list after it had stopped.
        let owner = Owner::default();
        let made_at = Location::caller();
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
                made_at,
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

/// Runs those waiting whose signals changed, and tells `ran` where each
/// was made. Returns whether any were waiting.
pub(crate) fn run_effects(
    mut ran: impl FnMut(&'static Location<'static>),
) -> bool {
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
            ran(entry.made_at);
        });
    }
    !waiting.is_empty()
}

/// Says that a frame gave up on the effects made at `looping`, unless it
/// has been said of all of them.
pub(crate) fn report_loop(
    looping: &BTreeSet<&'static Location<'static>>,
) {
    let new = EFFECTS.with_borrow_mut(|effects| {
        let before = effects.reported.len();
        effects.reported.extend(looping);
        effects.reported.len() > before
    });
    if new {
        eprintln!("{}", loop_message(looping));
    }
}

fn loop_message(
    looping: &BTreeSet<&'static Location<'static>>,
) -> String {
    let mut message = String::from(
        "effects keep setting signals that they or each other read, so \
         they run in every frame and it never settles. They were made at:",
    );
    for at in looping {
        message.push_str("\n  ");
        message.push_str(&at.to_string());
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RwSignal, Ui};

    #[test]
    fn a_loop_is_reported_with_all_in_it_and_no_others() {
        let mut ui = Ui::new();
        let (a, b) = (RwSignal::new(0_u32), RwSignal::new(0_u32));
        let first = Location::caller().line() + 1;
        let there = Effect::new(move || b.set(a.get() + 1));
        let back = Effect::new(move || a.set(b.get() + 1));
        Effect::new(move || {
            untrack(|| a.get());
        });
        ui.frame(std::time::Duration::ZERO);
        let reported =
            EFFECTS.with_borrow(|effects| effects.reported.clone());
        let lines: Vec<_> =
            reported.iter().map(|at| at.line()).collect();
        assert_eq!(lines, [first, first + 1]);
        assert!(loop_message(&reported).contains("effect.rs"));
        there.stop();
        back.stop();
    }
}
