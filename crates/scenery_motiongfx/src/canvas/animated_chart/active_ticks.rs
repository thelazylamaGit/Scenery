//! A retained candidate set updated only when a tick's lifetime boundary is crossed.
use super::Track;

#[derive(Clone, Copy, Debug)]
struct Event {
    time: f64,
    track: usize,
    enter: bool,
}

#[derive(Debug)]
pub(super) struct ActiveTicks {
    events: Vec<Event>,
    next: usize,
    indices: Vec<usize>,
    positions: Vec<usize>,
}
impl ActiveTicks {
    pub(super) fn new(
        tracks: &[Track],
        duration: f64,
        fade: f64,
    ) -> Self {
        if tracks.iter().all(|track| {
            track.spans.iter().any(|span| {
                span.start == f64::NEG_INFINITY
                    && span.end == f64::INFINITY
            })
        }) {
            return Self {
                events: Vec::new(),
                next: 0,
                indices: (0..tracks.len()).collect(),
                positions: Vec::new(),
            };
        }
        let fade = fade.min(duration / 4.0);
        let visits = tracks
            .iter()
            .map(|track| track.spans.len())
            .sum::<usize>();
        let mut events = Vec::with_capacity(visits * 2);
        for (track, item) in tracks.iter().enumerate() {
            let mut visit: Option<(f64, f64)> = None;
            let mut push = |(start, end)| {
                events.push(Event {
                    time: start,
                    track,
                    enter: true,
                });
                events.push(Event {
                    time: end,
                    track,
                    enter: false,
                });
            };
            for span in &item.spans {
                let start = if span.start.is_infinite() {
                    span.start
                } else {
                    (span.start - fade).max(0.0)
                };
                let end = if span.end.is_infinite() {
                    span.end
                } else {
                    (span.end + fade).min(duration)
                };
                if start >= end {
                    continue;
                }
                if let Some((_, previous_end)) = &mut visit
                    && start <= *previous_end
                {
                    *previous_end = previous_end.max(end);
                } else {
                    if let Some(previous) =
                        visit.replace((start, end))
                    {
                        push(previous);
                    }
                }
            }
            if let Some(visit) = visit {
                push(visit);
            }
        }
        events.sort_by(|a, b| {
            a.time.total_cmp(&b.time).then(a.enter.cmp(&b.enter))
        });
        let mut count = 0usize;
        let mut peak = 0;
        for event in &events {
            if event.enter {
                count += 1;
                peak = peak.max(count);
            } else {
                count -= 1;
            }
        }
        Self {
            events,
            next: 0,
            indices: Vec::with_capacity(peak),
            positions: vec![usize::MAX; tracks.len()],
        }
    }

    pub(super) fn update(
        &mut self,
        time: f64,
        mut hide: impl FnMut(usize),
    ) {
        while self.next < self.events.len()
            && self.events[self.next].time <= time
        {
            let event = self.events[self.next];
            self.apply(event.track, event.enter, &mut hide);
            self.next += 1;
        }
        while self.next > 0 && self.events[self.next - 1].time > time
        {
            self.next -= 1;
            let event = self.events[self.next];
            self.apply(event.track, !event.enter, &mut hide);
        }
    }

    fn apply(
        &mut self,
        track: usize,
        enter: bool,
        hide: &mut impl FnMut(usize),
    ) {
        if enter {
            self.positions[track] = self.indices.len();
            self.indices.push(track);
        } else {
            let position = self.positions[track];
            self.indices.swap_remove(position);
            if let Some(&moved) = self.indices.get(position) {
                self.positions[moved] = position;
            }
            self.positions[track] = usize::MAX;
            hide(track);
        }
    }

    pub(super) fn indices(&self) -> &[usize] {
        &self.indices
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Span, timed_presence};
    use super::*;

    #[test]
    fn candidate_visits_merge_overlapping_fades_and_support_arbitrary_seeks()
     {
        let visits = [
            vec![(f64::NEG_INFINITY, 1.0)],
            vec![(2.0, 3.0), (2.8, 5.0)],
            vec![(f64::NEG_INFINITY, f64::INFINITY)],
            vec![(1.0, 2.0)],
        ];
        let tracks: Vec<_> = visits
            .into_iter()
            .enumerate()
            .map(|(value, spans)| Track {
                value: value as f64,
                label: "".into(),
                level: 1.0,
                spans: spans
                    .into_iter()
                    .map(|(start, end)| Span { start, end })
                    .collect(),
                grid: None,
                mark: None,
                text: None,
            })
            .collect();
        let mut active = ActiveTicks::new(&tracks, 6.0, 0.2);
        let capacity = active.indices.capacity();
        for time in [0.0, 1.3, 2.5, 5.3, 0.5, 2.0, 6.0, 0.0] {
            active.update(time, |_| {});
            let mut actual = active.indices().to_vec();
            actual.sort_unstable();
            let expected: Vec<_> = tracks
                .iter()
                .enumerate()
                .filter_map(|(index, track)| {
                    (timed_presence(&track.spans, time, 6.0, 0.2)
                        > 0.0)
                        .then_some(index)
                })
                .collect();
            assert_eq!(actual, expected, "at {time}");
            assert_eq!(
                active.indices.capacity(),
                capacity,
                "seeking must not grow candidate storage"
            );
        }
    }
}
