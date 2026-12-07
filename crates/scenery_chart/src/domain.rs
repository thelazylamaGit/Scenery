//! Named bounds for continuous data coordinates.

use std::ops::Range;

/// The increasing bounds of a continuous data domain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Domain {
    /// The lower bound, in data units.
    pub start: f64,
    /// The upper bound, in data units.
    pub end: f64,
}

impl Domain {
    /// Create a domain from two data coordinates.
    ///
    /// # Panics
    /// If the bounds are not finite and strictly increasing.
    #[track_caller]
    pub fn new(start: f64, end: f64) -> Self {
        assert!(
            start.is_finite() && end.is_finite() && start < end,
            "domain bounds must be finite and increasing, got {start}..{end}"
        );
        Self { start, end }
    }

    /// The distance between the bounds.
    pub fn span(self) -> f64 {
        self.end - self.start
    }

    /// The bounds accepted by mathematical scales and series helpers.
    pub fn bounds(self) -> (f64, f64) {
        (self.start, self.end)
    }
}

impl From<Range<f64>> for Domain {
    /// Convert an increasing finite range; panics otherwise.
    #[track_caller]
    fn from(range: Range<f64>) -> Self {
        Self::new(range.start, range.end)
    }
}

impl From<(f64, f64)> for Domain {
    /// Convert increasing finite bounds; panics otherwise.
    #[track_caller]
    fn from((start, end): (f64, f64)) -> Self {
        Self::new(start, end)
    }
}
