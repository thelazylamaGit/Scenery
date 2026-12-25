//! Which of many is the selected one, without asking all of them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::rc::Rc;

use reactive_graph::owner::{LocalStorage, Owner, StoredValue};
use reactive_graph::signal::ArcTrigger;
use reactive_graph::traits::{Notify, Track, WithValue};

use super::{Effect, Memo, on_cleanup};

/// Tells each of many rows whether it is the selected one, running only
/// the closures of the two that change.
///
/// If every row compared itself with the signal, every one's closure would
/// run when another is selected. That is fine for a few tabs; for a long
/// list, use this.
///
/// Like an [`RwSignal`](crate::RwSignal), it is a small handle, belongs to
/// what it was made for, and stays on its thread.
///
/// ```
/// # mod css {
/// #     scenery_ui::css!(".selected { background: #272b34; }");
/// # }
/// use scenery_ui::{NodeBuilder, ParentBuilder, RwSignal, Selector, div, each};
///
/// let selected = RwSignal::new(0);
/// let selector = Selector::new(move || selected.get());
/// let list = div().child(each(
///     || 0..1_000,
///     |row| *row,
///     move |row| {
///         div()
///             .class_if(
///                 move || selector.is_selected(&row),
///                 css::selected,
///             )
///             .on_click(move |_| selected.set(row))
///     },
/// ));
/// # let _ = list;
/// ```
pub struct Selector<K: 'static>(
    StoredValue<Rc<Shared<K>>, LocalStorage>,
);

struct Shared<K: 'static> {
    selected: Memo<K>,
    /// The keys something asked about.
    asked: RefCell<HashMap<K, Asked>>,
}

/// What follows whether one key is the selected one.
#[derive(Default)]
struct Asked {
    changed: ArcTrigger,
    /// The owners of what asked, by ID, so that this goes with the last of
    /// them.
    owners: Vec<usize>,
}

impl<K: Clone + Eq + Hash + 'static> Selector<K> {
    /// Follows `selected`, a closure that says which is the selected one.
    #[track_caller]
    #[must_use]
    pub fn new(selected: impl Fn() -> K + 'static) -> Self {
        let selected = Memo::new(move |_| selected());
        let shared = Rc::new(Shared {
            selected,
            asked: RefCell::default(),
        });
        let told = Rc::clone(&shared);
        let mut before = selected.get_untracked();
        // Effects run before nodes' closures, so those see the answer in
        // the same frame.
        Effect::new(move || {
            let now = selected.get();
            if now != before {
                told.tell(&before);
                told.tell(&now);
                before = now;
            }
        });
        Self(StoredValue::new_local(shared))
    }

    /// Whether `key` is the selected one. The closure asking runs again
    /// only when that changes.
    ///
    /// # Panics
    ///
    /// If the selector was dropped with what it was made for.
    #[track_caller]
    #[must_use]
    pub fn is_selected(&self, key: &K) -> bool {
        let shared = self.0.with_value(Rc::clone);
        shared.follow(key);
        shared.selected.with_untracked(|selected| selected == key)
    }
}

impl<K: Clone + Eq + Hash + 'static> Shared<K> {
    /// Has what asked about `key` run again.
    fn tell(&self, key: &K) {
        if let Some(asked) = self.asked.borrow().get(key) {
            asked.changed.notify();
        }
    }

    /// Has the closure running follow whether `key` is selected.
    fn follow(self: &Rc<Self>, key: &K) {
        let mut all = self.asked.borrow_mut();
        // Looked up before it is cloned, as it is there every time but
        // the first.
        if !all.contains_key(key) {
            all.insert(key.clone(), Asked::default());
        }
        let Some(asked) = all.get_mut(key) else {
            return;
        };
        asked.changed.track();
        let Some(owner) = Owner::current() else {
            return;
        };
        let owner = owner.debug_id();
        if asked.owners.contains(&owner) {
            return;
        }
        asked.owners.push(owner);
        let (shared, key) = (Rc::clone(self), key.clone());
        on_cleanup(move || shared.forget(&key, owner));
    }

    fn forget(&self, key: &K, owner: usize) {
        let mut all = self.asked.borrow_mut();
        if let Some(asked) = all.get_mut(key) {
            asked.owners.retain(|&asking| asking != owner);
            if asked.owners.is_empty() {
                all.remove(key);
            }
        }
    }
}

impl<K> Copy for Selector<K> {}

impl<K> Clone for Selector<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K> fmt::Debug for Selector<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Selector").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParentBuilder, RwSignal, Ui, div, each};

    #[test]
    fn keys_are_forgotten_with_the_rows_that_asked() {
        let mut ui = Ui::new();
        let window = ui.add_window();
        let root = ui.content(window);
        let count = RwSignal::new(100);
        let selector = Selector::new(|| 3);
        let id = ui
            .mount_view(root, || {
                div().child(each(
                    move || 0..count.get(),
                    |row| *row,
                    move |row| {
                        div().child(move || {
                            selector.is_selected(&row).to_string()
                        })
                    },
                ))
            })
            .unwrap();
        let asked = || {
            selector
                .0
                .with_value(|shared| shared.asked.borrow().len())
        };
        assert_eq!(asked(), 100);
        count.set(10);
        ui.frame(std::time::Duration::ZERO);
        assert_eq!(asked(), 10);
        ui.remove(id).unwrap();
        assert_eq!(asked(), 0);
    }
}
