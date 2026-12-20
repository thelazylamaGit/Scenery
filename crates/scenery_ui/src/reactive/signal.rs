//! Values that tell what follows them when they change.

use std::fmt;
use std::hash::{Hash, Hasher};

use reactive_graph::owner::LocalStorage;
use reactive_graph::signal;
use reactive_graph::traits::{
    Get, GetUntracked, Set, Update, With, WithUntracked,
};

/// A value that changes over time. Closures on nodes, [`Memo`]s and
/// [`Effect`]s that read it run again after it is set.
///
/// It is a handle of a few bytes to copy into closures. The value belongs
/// to what is being made when it is: the nodes of a [`mount_view`], or a
/// run of an [`Effect`]. It is dropped when those go, after which reading
/// it panics and setting it does nothing. A signal made outside both, such
/// as in a handler, lives as long as the program.
///
/// It stays on the thread it was made on. Using it on another panics.
///
/// ```
/// use scenery_ui::RwSignal;
///
/// let count = RwSignal::new(1);
/// count.update(|n| *n += 1);
/// assert_eq!(count.get(), 2);
/// ```
///
/// [`Memo`]: crate::Memo
/// [`Effect`]: crate::Effect
/// [`mount_view`]: crate::Ui::mount_view
pub struct RwSignal<T: 'static>(signal::RwSignal<T, LocalStorage>);

impl<T: 'static> RwSignal<T> {
    /// A signal holding `value`.
    #[track_caller]
    #[must_use]
    pub fn new(value: T) -> Self {
        Self(signal::RwSignal::new_local(value))
    }

    /// Its value, which the closure reading it then follows.
    ///
    /// # Panics
    ///
    /// If it was dropped with what it was made for, or is being set.
    #[track_caller]
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.0.get()
    }

    /// Calls `f` with its value, without cloning it. The closure reading
    /// it then follows it.
    ///
    /// # Panics
    ///
    /// If it was dropped with what it was made for.
    #[track_caller]
    pub fn with<U>(&self, f: impl FnOnce(&T) -> U) -> U {
        self.0.with(f)
    }

    /// Its value, without following it.
    ///
    /// # Panics
    ///
    /// If it was dropped with what it was made for.
    #[track_caller]
    #[must_use]
    pub fn get_untracked(&self) -> T
    where
        T: Clone,
    {
        self.0.get_untracked()
    }

    /// Calls `f` with its value, without cloning or following it.
    ///
    /// # Panics
    ///
    /// If it was dropped with what it was made for.
    #[track_caller]
    pub fn with_untracked<U>(&self, f: impl FnOnce(&T) -> U) -> U {
        self.0.with_untracked(f)
    }

    /// Makes it hold `value`. What follows it runs in the next frame, even
    /// if the value is the same; a [`Memo`](crate::Memo) passes on only
    /// what differs.
    #[track_caller]
    pub fn set(&self, value: T) {
        self.0.set(value);
    }

    /// Changes its value in place with `f`, which must not use this signal
    /// itself. What follows it runs in the next frame.
    #[track_caller]
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        self.0.update(f);
    }
}

impl<T> Copy for RwSignal<T> {}

impl<T> Clone for RwSignal<T> {
    fn clone(&self) -> Self {
        *self
    }
}

/// Whether both are the same signal, not whether they hold the same.
impl<T> PartialEq for RwSignal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Eq for RwSignal<T> {}

impl<T> Hash for RwSignal<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

impl<T: Default> Default for RwSignal<T> {
    #[track_caller]
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> fmt::Debug for RwSignal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RwSignal").finish_non_exhaustive()
    }
}
