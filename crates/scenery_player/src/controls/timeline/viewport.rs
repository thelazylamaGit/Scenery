//! The stretch of the movie in view, and how zooming, scrolling and playback
//! move it.

use std::time::Duration;

/// The shortest stretch there can be in view, in seconds.
const SHORTEST: f64 = 0.05;

/// The stretch of a movie in view, in seconds. It is always inside the
/// movie: whatever makes another keeps it there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Viewport {
    start: f64,
    length: f64,
    /// The whole movie's.
    duration: f64,
}

impl Viewport {
    /// All of a movie of `duration`.
    pub(super) fn whole(duration: Duration) -> Self {
        let duration = duration.as_secs_f64();
        Self {
            start: 0.0,
            length: duration,
            duration,
        }
    }

    /// The first time in view.
    pub(super) fn start(self) -> f64 {
        self.start
    }

    /// The last time in view.
    pub(super) fn end(self) -> f64 {
        self.start + self.length
    }

    /// How much time is in view.
    pub(super) fn length(self) -> f64 {
        self.length
    }

    /// How long the whole movie is.
    pub(super) fn duration(self) -> f64 {
        self.duration
    }

    /// How many times as wide everything is as with all of it in view.
    pub(super) fn zoom(self) -> f64 {
        self.duration / self.length
    }

    /// Whether only a part is in view.
    pub(super) fn is_zoomed(self) -> bool {
        self.length < self.duration
    }

    /// The time at `fraction` of the way across.
    pub(super) fn time_at(self, fraction: f64) -> f64 {
        self.start + fraction * self.length
    }

    /// How far across `time` is, as a fraction.
    pub(super) fn fraction_of(self, time: f64) -> f64 {
        (time - self.start) / self.length
    }

    /// As long a stretch from `start`, or as near it as there is.
    pub(super) fn starting_at(self, start: f64) -> Self {
        Self {
            start: start.clamp(0.0, self.duration - self.length),
            ..self
        }
    }

    /// The stretch `by` seconds later, or earlier if below zero.
    pub(super) fn panned(self, by: f64) -> Self {
        self.starting_at(self.start + by)
    }

    /// Zoomed in `factor` times, or out if below one, with the time at
    /// `anchor`, a fraction of the way across, staying where it is.
    pub(super) fn zoomed(self, factor: f64, anchor: f64) -> Self {
        let pinned = self.time_at(anchor);
        let shortest = SHORTEST.min(self.duration);
        let length =
            (self.length / factor).clamp(shortest, self.duration);
        Self { length, ..self }.starting_at(pinned - anchor * length)
    }

    /// Zoomed in `factor` times around `time`: where it is if in view, else
    /// with it in the middle.
    pub(super) fn zoomed_around(
        self,
        factor: f64,
        time: f64,
    ) -> Self {
        let anchor = self.fraction_of(time);
        if (0.0..=1.0).contains(&anchor) {
            return self.zoomed(factor, anchor);
        }
        let zoomed = self.zoomed(factor, 0.5);
        zoomed.starting_at(time - zoomed.length / 2.0)
    }

    /// All of the movie.
    pub(super) fn fitted(self) -> Self {
        Self {
            start: 0.0,
            length: self.duration,
            ..self
        }
    }

    /// The same stretch of a movie of `duration`, or as much of it as there
    /// is. All of the movie stays all of it.
    pub(super) fn lasting(self, duration: Duration) -> Self {
        let whole = Self::whole(duration);
        if !self.is_zoomed() {
            return whole;
        }
        let length = self.length.min(whole.duration);
        Self { length, ..whole }.starting_at(self.start)
    }

    /// With `time` in view: a page further if it is past this one.
    pub(super) fn following(self, time: f64) -> Self {
        // The clock counts in nanoseconds, so a seek to an edge may land a
        // little past it, which is still on this page.
        const SLACK: f64 = 1e-6;
        if time > self.end() + SLACK {
            self.starting_at(time)
        } else if time < self.start - SLACK {
            self.starting_at(time - self.length)
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ten_seconds() -> Viewport {
        Viewport::whole(Duration::from_secs(10))
    }

    #[track_caller]
    fn assert_near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} isn't {b}");
    }

    #[test]
    fn zooming_keeps_the_time_under_the_pointer() {
        let view = ten_seconds().zoomed(4.0, 0.3);
        assert_near(view.length(), 2.5);
        assert_near(view.zoom(), 4.0);
        assert_near(view.time_at(0.3), 3.0);
        let back = view.zoomed(0.25, 0.3);
        assert_near(back.start(), 0.0);
        assert_near(back.length(), 10.0);
    }

    #[test]
    fn zooming_stops_at_a_short_stretch_and_at_all_of_it() {
        let near = ten_seconds().zoomed(1e9, 0.5);
        assert_near(near.length(), SHORTEST);
        assert_eq!(ten_seconds().zoomed(0.1, 0.5), ten_seconds());
        // A movie shorter than that.
        let short = Viewport::whole(Duration::from_millis(1));
        assert_eq!(short.zoomed(2.0, 0.5), short);
    }

    #[test]
    fn zooming_around_a_time_out_of_view_brings_it_to_the_middle() {
        let view = ten_seconds().zoomed(10.0, 0.0);
        let zoomed = view.zoomed_around(2.0, 6.0);
        assert_near(zoomed.time_at(0.5), 6.0);
    }

    #[test]
    fn it_stays_inside_the_movie() {
        let view = ten_seconds().zoomed(5.0, 0.5);
        assert_near(view.panned(-100.0).start(), 0.0);
        assert_near(view.panned(100.0).end(), 10.0);
        assert_eq!(view.fitted(), ten_seconds());
    }

    #[test]
    fn a_seek_to_either_edge_stays_on_the_page() {
        // As the clock keeps it.
        let kept =
            |time: f64| Duration::from_secs_f64(time).as_secs_f64();
        let movie = Viewport::whole(Duration::from_secs_f64(13.7));
        for zoom in [3.0, 7.0, 11.0, 37.0] {
            for anchor in [0.13, 0.37, 0.61, 0.97] {
                let view = movie.zoomed(zoom, anchor);
                assert_eq!(view.following(kept(view.end())), view);
                assert_eq!(view.following(kept(view.start())), view);
            }
        }
    }

    #[test]
    fn playback_turns_pages_either_way() {
        let view = ten_seconds().zoomed(5.0, 0.0);
        assert_eq!(view.following(1.0), view);
        let next = view.following(2.5);
        assert_near(next.start(), 2.5);
        assert_near(next.following(2.4).end(), 2.4);
    }
}
