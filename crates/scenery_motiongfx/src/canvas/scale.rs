//! Mathematical scales configured for a plot's domains and dimensions.

use scenery_chart::{Linear, Log, Pow, Scale};
use std::ops::Range;

/// A scale that can be reconfigured for a plot's current data and canvas bounds.
///
/// Implement this alongside [`Scale`] to use a custom continuous scale with
/// [`super::LineChart`]. No scene or timeline access is needed.
pub trait PlotScale:
    Scale<Format: Clone + std::fmt::Debug + Send + Sync>
    + Clone
    + PartialEq
    + Send
    + Sync
    + 'static
{
    /// This scale with a new data domain and positional range.
    ///
    /// # Panics
    /// Built-in scales require finite, strictly increasing domain bounds.
    fn configure(
        &self,
        domain: Range<f64>,
        range: (f64, f64),
    ) -> Self;

    /// The format to use for the selected ticks, unless explicitly overridden.
    fn axis_format(&self, _ticks: &[f64]) -> Self::Format {
        self.default_format()
    }
}

macro_rules! configurable {
    ($($scale:ty),* $(,)?) => { $(
        impl PlotScale for $scale {
            #[track_caller]
            fn configure(&self, domain: Range<f64>, range: (f64, f64)) -> Self {
                super::chart_view::validate_range(&domain);
                (*self).with_domain((domain.start, domain.end)).with_range(range)
            }
        }
    )* };
}
configurable!(Linear, Log, Pow);

/// A linear positional scale; the plot supplies its domain and range.
pub fn linear() -> Linear {
    Linear::new((0.0, 1.0), (0.0, 1.0))
}

/// A base-ten logarithmic positional scale; customise with `with_base`.
pub fn log() -> Log {
    Log::new((1.0, 10.0), (0.0, 1.0))
}

/// A power positional scale with the supplied exponent.
pub fn pow(exponent: f64) -> Pow {
    Pow::new((0.0, 1.0), (0.0, 1.0), exponent)
}

#[cfg(feature = "time")]
impl PlotScale for scenery_chart::Time {
    #[track_caller]
    fn configure(
        &self,
        domain: Range<f64>,
        range: (f64, f64),
    ) -> Self {
        super::chart_view::validate_range(&domain);
        self.with_domain((domain.start, domain.end))
            .with_range(range)
    }
    fn axis_format(&self, ticks: &[f64]) -> Self::Format {
        let interval = ticks.windows(2).next().map_or_else(
            || {
                let (a, b) = self.domain();
                b - a
            },
            |pair| pair[1] - pair[0],
        );
        let pattern = if interval >= 300.0 * 86_400_000.0 {
            "%Y"
        } else if interval >= 27.0 * 86_400_000.0 {
            "%b %Y"
        } else if interval >= 86_400_000.0 {
            "%d %b"
        } else {
            return self.default_format();
        };
        scenery_chart::TimeFormat::new(pattern)
            .expect("static calendar format")
    }
}

/// A UTC time scale with calendar ticks; the plot supplies its bounds.
#[cfg(feature = "time")]
pub fn time() -> scenery_chart::Time {
    scenery_chart::Time::new((0.0, 1.0), (0.0, 1.0))
}
