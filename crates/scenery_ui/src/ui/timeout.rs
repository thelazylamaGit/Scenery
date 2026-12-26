//! What happens after a while: the web's `setTimeout`.

use std::time::Duration;

use super::Ui;

/// Something that will happen after a while, from
/// [`Ui::set_timeout`]: what [`Ui::clear_timeout`] takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeoutId(u64);

struct Timeout {
    id: TimeoutId,
    delay: Duration,
    /// When it is over, once a frame has started the time: the last one
    /// may have been long ago.
    due: Option<Duration>,
    run: Box<dyn FnOnce(&mut Ui)>,
}

/// What waits for its time.
#[derive(Default)]
pub(super) struct Timeouts {
    /// How many there ever were.
    count: u64,
    waiting: Vec<Timeout>,
}

impl Timeouts {
    /// Whether the next frame has the time of any to start.
    pub(super) fn is_waiting(&self) -> bool {
        self.waiting.iter().any(|timeout| timeout.due.is_none())
    }

    /// When the next is over.
    pub(super) fn next(&self) -> Option<Duration> {
        self.waiting.iter().filter_map(|t| t.due).min()
    }

    /// Takes out the first that is over at `now`.
    fn take_due(&mut self, now: Duration) -> Option<Timeout> {
        let due = self.waiting.iter().enumerate();
        let (at, _) = due
            .filter_map(|(at, timeout)| Some((at, timeout.due?)))
            .filter(|&(_, due)| due <= now)
            .min_by_key(|&(_, due)| due)?;
        Some(self.waiting.remove(at))
    }
}

impl Ui {
    /// Calls `f` once `delay` has gone by, in a [`frame`](Self::frame):
    /// the web's `setTimeout`. The time starts with the next frame.
    ///
    /// From a handler, it goes in [`EventCx::defer`](crate::EventCx::defer).
    /// A node that is gone by then does no harm: what `f` does with it is
    /// refused.
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use scenery_ui::{NodeBuilder, ParentBuilder, Popover, div};
    ///
    /// let saved = div()
    ///     .popover(Popover::Manual)
    ///     .child("Saved")
    ///     .on_toggle(|cx, open| {
    ///         let saved = cx.node();
    ///         if open {
    ///             cx.defer(move |ui| {
    ///                 ui.set_timeout(Duration::from_secs(4), move |ui| {
    ///                     ui.hide_popover(saved);
    ///                 });
    ///             });
    ///         }
    ///     });
    /// # let _ = saved;
    /// ```
    pub fn set_timeout(
        &mut self,
        delay: Duration,
        f: impl FnOnce(&mut Self) + 'static,
    ) -> TimeoutId {
        #[cfg(feature = "reactive")]
        let f = crate::reactive::owned_here(f);
        let id = TimeoutId(self.timeouts.count);
        self.timeouts.count += 1;
        self.timeouts.waiting.push(Timeout {
            id,
            delay,
            due: None,
            run: Box::new(f),
        });
        id
    }

    /// Has what `timeout` was to do not happen, if it hasn't yet: the
    /// web's `clearTimeout`.
    pub fn clear_timeout(&mut self, timeout: TimeoutId) {
        self.timeouts.waiting.retain(|t| t.id != timeout);
    }

    /// Starts the time of the new ones, and does what is due. What that
    /// sets starts in the next frame, so it can't keep this one going.
    pub(super) fn run_timeouts(&mut self) {
        let now = self.clock.now();
        for timeout in &mut self.timeouts.waiting {
            timeout
                .due
                .get_or_insert(now.saturating_add(timeout.delay));
        }
        while let Some(timeout) = self.timeouts.take_due(now) {
            (timeout.run)(self);
        }
    }
}
