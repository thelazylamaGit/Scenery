//! Values that tell what follows them when they change.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

use reactive_graph::owner::{FromLocal, LocalStorage};
use reactive_graph::signal;
use reactive_graph::traits::{
    Get, GetUntracked, Set, Update, With, WithUntracked,
};

/// A value that changes over time. Closures on nodes, [`Memo`]s and
/// [`Effect`]s that read it run again after it is set.
///
/// It is a handle of a few bytes to copy into closures. The value belongs
/// to what is being made when it is: the nodes of a [`mount_view`], or a
/// run of an [`Effect`]. One made in a handler belongs to the nodes the
/// handler's node was made with, or to the [`Ui`] if a `mount` made them.
/// It is dropped when those go, after which reading it panics and setting
/// it does nothing. A signal made outside all of them lives as long as the
/// program.
///
/// For a signal kept in data that may outlive where it was made, such as
/// an item a button's handler adds to a list, use an [`ArcRwSignal`].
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
/// [`Ui`]: crate::Ui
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

    /// As [`get`](Self::get), or `None` if it was dropped.
    pub(super) fn try_get(&self) -> Option<T>
    where
        T: Clone,
    {
        self.0.try_get()
    }

    /// Its value, without following it; `None` if it was dropped.
    pub(super) fn try_get_untracked(&self) -> Option<T>
    where
        T: Clone,
    {
        self.0.try_get_untracked()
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

/// An [`RwSignal`] that lives for as long as something holds it, rather
/// than for as long as what it was made for.
///
/// For signals kept in data: an item of a list, a document. Cloning it
/// makes another handle to the same value, and the last one dropped drops
/// the value. A closure needs a clone of its own, or an `RwSignal` made
/// from it, which copies as any other does.
///
/// Like an `RwSignal`, it stays on the thread it was made on.
///
/// ```
/// use scenery_ui::{
///     ArcRwSignal, IntoNode, NodeBuilder, ParentBuilder, RwSignal, div,
/// };
///
/// struct Todo {
///     title: String,
///     done: ArcRwSignal<bool>,
/// }
///
/// fn row(todo: &Todo) -> impl IntoNode {
///     let done = RwSignal::from(todo.done.clone());
///     div()
///         .child(todo.title.clone())
///         .child(move || if done.get() { "Done" } else { "To do" })
///         .on_click(move |_| done.update(|done| *done = !*done))
/// }
/// ```
pub struct ArcRwSignal<T: 'static> {
    signal: signal::ArcRwSignal<T>,
    /// Keeps it on its thread: setting it on another wouldn't wake the
    /// window that shows it.
    here: PhantomData<*const ()>,
}

impl<T: 'static> ArcRwSignal<T> {
    /// A signal holding `value`.
    #[track_caller]
    #[must_use]
    pub fn new(value: T) -> Self {
        Self {
            signal: signal::ArcRwSignal::new(value),
            here: PhantomData,
        }
    }

    /// Its value, which the closure reading it then follows.
    #[track_caller]
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.signal.get()
    }

    /// Calls `f` with its value, without cloning it. The closure reading
    /// it then follows it.
    #[track_caller]
    pub fn with<U>(&self, f: impl FnOnce(&T) -> U) -> U {
        self.signal.with(f)
    }

    /// Its value, without following it.
    #[track_caller]
    #[must_use]
    pub fn get_untracked(&self) -> T
    where
        T: Clone,
    {
        self.signal.get_untracked()
    }

    /// Calls `f` with its value, without cloning or following it.
    #[track_caller]
    pub fn with_untracked<U>(&self, f: impl FnOnce(&T) -> U) -> U {
        self.signal.with_untracked(f)
    }

    /// Makes it hold `value`, as [`RwSignal::set`] does.
    #[track_caller]
    pub fn set(&self, value: T) {
        self.signal.set(value);
    }

    /// Changes its value in place with `f`, as [`RwSignal::update`] does.
    #[track_caller]
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        self.signal.update(f);
    }
}

/// Another handle to the same value.
impl<T> Clone for ArcRwSignal<T> {
    fn clone(&self) -> Self {
        Self {
            signal: self.signal.clone(),
            here: PhantomData,
        }
    }
}

/// Whether both are the same signal, not whether they hold the same.
impl<T> PartialEq for ArcRwSignal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.signal == other.signal
    }
}

impl<T> Eq for ArcRwSignal<T> {}

impl<T> Hash for ArcRwSignal<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.signal.hash(state);
    }
}

impl<T: Default> Default for ArcRwSignal<T> {
    #[track_caller]
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> fmt::Debug for ArcRwSignal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArcRwSignal").finish_non_exhaustive()
    }
}

/// A handle that copies, to the same value. It holds the value until what
/// it was made for goes, as a signal made there would.
impl<T> From<ArcRwSignal<T>> for RwSignal<T> {
    #[track_caller]
    fn from(shared: ArcRwSignal<T>) -> Self {
        Self(signal::RwSignal::from_local(shared.signal))
    }
}
