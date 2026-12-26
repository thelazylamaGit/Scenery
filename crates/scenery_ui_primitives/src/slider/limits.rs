//! How far thumbs can go: the slider's ends, and what they do to each other.

use scenery_ui::Number;

use super::Model;
use super::settings::ThumbCollision;
use super::value::{SliderValue, Span, Step};

impl<V: SliderValue> Model<V> {
    /// From its least to its most.
    pub(super) fn span(&self) -> Span {
        let stops = match &self.settings.step {
            Step::Stops(stops) => &stops[..],
            _ => &[],
        };
        let end =
            |set: &Option<Number>, stop: Option<&f64>, other| {
                match set {
                    Some(set) => set.get(),
                    None => stop.copied().unwrap_or(other),
                }
            };
        let min = end(&self.settings.min, stops.first(), 0.0);
        let max = end(&self.settings.max, stops.last(), 100.0);
        // As HTML has it if they are the wrong way round.
        Span {
            min,
            max: max.max(min),
        }
    }

    /// What thumb `at` can be set to: as far as there is room for those it
    /// pushes, or else up to its neighbours.
    pub(super) fn reach(&self, value: &V, at: usize) -> Span {
        let room = self.room(value, at);
        if self.settings.thumb_collision == ThumbCollision::Stop {
            return room;
        }
        let (whole, gap) = (self.span(), self.settings.step_between);
        let nearest = |to, within| {
            self.settings.step.nearest(to, whole, within)
        };
        // Where it is with all the others at that end, as close as they go.
        let least =
            (0..at).try_fold(nearest(whole.min, whole), |to, _| {
                let min = to? + gap;
                Some(nearest(min, Span { min, ..whole }))
            });
        let most = (at + 1..V::COUNT).try_fold(
            nearest(whole.max, whole),
            |to, _| {
                let max = to? - gap;
                Some(nearest(max, Span { max, ..whole }))
            },
        );
        // A neighbour may be past what a step allows, with room up to it.
        Span {
            min: least
                .flatten()
                .map_or(room.min, |to| to.min(room.min)),
            max: most
                .flatten()
                .map_or(room.max, |to| to.max(room.max)),
        }
    }

    /// `is`, with the thumbs around `first` to `last` moved out of their
    /// way, if they are to be and can.
    pub(super) fn push(
        &self,
        mut is: V,
        first: usize,
        last: usize,
    ) -> Option<V> {
        if self.settings.thumb_collision == ThumbCollision::Stop {
            return Some(is);
        }
        let (whole, gap) = (self.span(), self.settings.step_between);
        let step = &self.settings.step;
        for at in last + 1..V::COUNT {
            let min = is.number(at - 1) + gap;
            let free = Span {
                min,
                max: f64::INFINITY,
            };
            if free.holds(is.number(at)) {
                break;
            }
            let to =
                step.nearest(min, whole, Span { min, ..whole })?;
            is = is.with(at, to);
        }
        for at in (0..first).rev() {
            let max = is.number(at + 1) - gap;
            let free = Span {
                min: f64::NEG_INFINITY,
                max,
            };
            if free.holds(is.number(at)) {
                break;
            }
            let to =
                step.nearest(max, whole, Span { max, ..whole })?;
            is = is.with(at, to);
        }
        Some(is)
    }

    /// What is between thumb `at`'s neighbours, or the gap from them.
    fn room(&self, value: &V, at: usize) -> Span {
        let Span { min, max } = self.span();
        let before = at.checked_sub(1).map(|b| value.number(b));
        let after = (at + 1 < V::COUNT).then(|| value.number(at + 1));
        Span {
            min: before.map_or(min, |b| {
                min.max(b + self.settings.step_between)
            }),
            max: after.map_or(max, |a| {
                max.min(a - self.settings.step_between)
            }),
        }
    }

    /// What fraction of the way thumb `at` is.
    pub(super) fn fraction(&self, at: usize) -> f64 {
        self.span().fraction(self.settings.value.get().number(at))
    }
}
