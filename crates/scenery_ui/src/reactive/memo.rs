//! Values worked out from others, and kept.

use std::fmt;

use reactive_graph::computed::{self, ArcMemo};
use reactive_graph::traits::{With, WithUntracked};
use send_wrapper::SendWrapper;

/// A value worked out from signals, and kept until one of them changes.
///
/// What follows it runs only when the result differs, so it also keeps a
/// signal that changes often from running what depends on little of it.
/// For what is cheap and changes as often as its signals, a closure does.
///
/// Like an [`RwSignal`](crate::RwSignal), it is a small handle, belongs to
/// what it was made for, and stays on its thread.
///
/// ```
/// use scenery_ui::{Memo, RwSignal};
///
/// let count = RwSignal::new(1);
/// let even = Memo::new(move |_| count.get() % 2 == 0);
/// assert!(!even.get());
/// count.set(4);
/// assert!(even.get());
///
/// // The most there has been: worked out from its own last value.
/// let most = Memo::new(move |before: Option<&i32>| {
///     count.get().max(before.copied().unwrap_or(0))
/// });
/// assert_eq!(most.get(), 4);
/// count.set(1);
/// assert_eq!(most.get(), 4);
/// ```
pub struct Memo<T: 'static>(computed::Memo<SendWrapper<T>>);

impl<T: PartialEq + 'static> Memo<T> {
    /// What `f` returns, worked out when it is first read, and again when
    /// it is read after a signal `f` read has changed. `f` is given what
    /// it returned last, or `None` the first time.
    #[track_caller]
    #[must_use]
    pub fn new(f: impl Fn(Option<&T>) -> T + 'static) -> Self {
        // The graph asks for what any thread could run. Wrapped, they can
        // be sent but panic if used on another thread.
        let f = SendWrapper::new(f);
        let memo = ArcMemo::new_with_compare(
            move |before: Option<&SendWrapper<T>>| {
                SendWrapper::new(f(before.map(|v| &**v)))
            },
            |before, after| {
                before.map(|v| &**v) != after.map(|v| &**v)
            },
        );
        Self(memo.into())
    }
}

impl<T: 'static> Memo<T> {
    /// Its value, which the closure reading it then follows.
    ///
    /// # Panics
    ///
    /// If it was dropped with what it was made for.
    #[track_caller]
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(T::clone)
    }

    /// Calls `f` with its value, without cloning it. The closure reading
    /// it then follows it.
    ///
    /// # Panics
    ///
    /// If it was dropped with what it was made for.
    #[track_caller]
    pub fn with<U>(&self, f: impl FnOnce(&T) -> U) -> U {
        self.0.with(|value| f(value))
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
        self.with_untracked(T::clone)
    }

    /// Calls `f` with its value, without cloning or following it.
    ///
    /// # Panics
    ///
    /// If it was dropped with what it was made for.
    #[track_caller]
    pub fn with_untracked<U>(&self, f: impl FnOnce(&T) -> U) -> U {
        self.0.with_untracked(|value| f(value))
    }
}

impl<T> Copy for Memo<T> {}

impl<T> Clone for Memo<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> fmt::Debug for Memo<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Memo").finish_non_exhaustive()
    }
}
