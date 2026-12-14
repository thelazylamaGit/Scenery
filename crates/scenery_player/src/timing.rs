//! How long the player takes to show its first frame, printed when asked.

use std::time::{Duration, Instant};

/// The environment variable that turns the startup report on.
pub const STARTUP_TIMING_VARIABLE: &str = "SCENERY_STARTUP_TIMING";

/// The phases of startup measured so far, from the app's creation to its
/// first presented frame.
#[derive(Debug)]
pub(crate) struct StartupTiming {
    /// When the app was created, before the event loop ran.
    start: Instant,
    /// When the previous phase ended.
    last: Instant,
    /// Each finished phase and how long it took.
    phases: Vec<(&'static str, Duration)>,
    /// What drew the frames: the backend, adapter and pipeline cache.
    device: String,
}

impl StartupTiming {
    /// A report starting now, or `None` unless
    /// [`STARTUP_TIMING_VARIABLE`] is set.
    pub(crate) fn from_env() -> Option<Self> {
        std::env::var_os(STARTUP_TIMING_VARIABLE)?;
        let now = Instant::now();
        Some(Self {
            start: now,
            last: now,
            phases: Vec::new(),
            device: String::new(),
        })
    }

    /// Ends the phase called `name` now.
    pub(crate) fn mark(&mut self, name: &'static str) {
        let now = Instant::now();
        self.phases.push((name, now - self.last));
        self.last = now;
    }

    /// Notes what the frames are drawn with.
    pub(crate) fn device(&mut self, device: String) {
        self.device = device;
    }

    /// Prints the report to stderr, ending with the first frame.
    pub(crate) fn finish(mut self) {
        self.mark("first frame");
        let total = self.last - self.start;
        let phases = self
            .phases
            .iter()
            .map(|(name, time)| format!("{name} {}", millis(*time)))
            .collect::<Vec<_>>()
            .join(", ");
        eprintln!(
            "startup {}: {phases} [{}]",
            millis(total),
            self.device
        );
    }
}

/// `time` in milliseconds, to a tenth.
fn millis(time: Duration) -> String {
    format!("{:.1} ms", time.as_secs_f64() * 1000.0)
}
