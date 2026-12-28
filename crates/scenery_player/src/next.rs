//! [`NextMovie`]: another movie for a window that is open, from any thread.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::Waker;

#[cfg(feature = "audio")]
use scenery_audio::Score;

/// Replaces the movie of an open window, from any thread.
///
/// Give it to [`Window::run_live`](crate::Window::run_live), and
/// [`set`](Self::set) the next movie, on a clone, whenever there is one: a
/// file was read again, say, or an editor changed the scene. The window
/// shows it at its next frame, at the same time and still playing or
/// paused.
///
/// ```no_run
/// # use std::time::Duration;
/// # use scenery_render::{Changes, Movie, Sink, View};
/// # struct Scene;
/// # impl Movie for Scene {
/// #     fn duration(&self) -> Duration { Duration::from_secs(1) }
/// #     fn background(&self) -> peniko::Color { peniko::Color::BLACK }
/// #     fn update(&mut self, _: Duration) -> Changes { Changes::Nothing }
/// #     fn paint(&mut self, _: View, _: &mut impl Sink) {}
/// # }
/// # fn read_scene() -> Scene { Scene }
/// use scenery_player::{NextMovie, Window};
///
/// let next = NextMovie::new();
/// let on_enter = next.clone();
/// std::thread::spawn(move || {
///     for _line in std::io::stdin().lines() {
///         on_enter.set(read_scene());
///     }
/// });
/// Window::new("Scene", (800.0, 450.0)).run_live(read_scene(), &next)?;
/// # Ok::<(), scenery_player::Error>(())
/// ```
pub struct NextMovie<M>(Arc<Mutex<Waiting<M>>>);

struct Waiting<M> {
    movie: Option<Replacement<M>>,
    /// Has the window draw a frame, once it is open.
    waker: Option<Waker>,
}

/// A movie to play, with its sound.
pub(crate) struct Replacement<M> {
    pub(crate) movie: M,
    #[cfg(feature = "audio")]
    pub(crate) score: Option<Score>,
}

impl<M> NextMovie<M> {
    /// No movie yet.
    #[must_use]
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Waiting {
            movie: None,
            waker: None,
        })))
    }

    /// Has the window play `movie`, without sound, from its next frame. One
    /// that was set before and not shown yet never is.
    pub fn set(&self, movie: M) {
        self.replace(Replacement {
            movie,
            #[cfg(feature = "audio")]
            score: None,
        });
    }

    /// [Sets](Self::set) `movie` with its sound, `score`. The window plays
    /// that if it was opened with [`audio`](crate::Window::audio), which may
    /// have been an empty score.
    #[cfg(feature = "audio")]
    pub fn set_with_audio(&self, movie: M, score: Score) {
        self.replace(Replacement {
            movie,
            score: Some(score),
        });
    }

    fn replace(&self, next: Replacement<M>) {
        let mut waiting = self.lock();
        let skipped = waiting.movie.replace(next);
        let waker = waiting.waker.clone();
        // The window mustn't wait for either of these.
        drop(waiting);
        drop(skipped);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub(crate) fn take(&self) -> Option<Replacement<M>> {
        self.lock().movie.take()
    }

    pub(crate) fn set_waker(&self, waker: Waker) {
        self.lock().waker = Some(waker);
    }

    fn lock(&self) -> MutexGuard<'_, Waiting<M>> {
        self.0.lock().expect("lock poisoned")
    }
}

/// Another handle on the same window.
impl<M> Clone for NextMovie<M> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<M> Default for NextMovie<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M> fmt::Debug for NextMovie<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NextMovie").finish_non_exhaustive()
    }
}
