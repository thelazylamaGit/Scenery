//! The ruler: how far apart its ticks are at each zoom, and what the ones
//! with a label say.

use std::iter;

use super::viewport::Viewport;

/// The least room each label is given, in logical pixels.
const LABEL_ROOM: f64 = 72.0;

/// How far apart labels can be, in seconds, and how many parts the ticks
/// between split that into, for those to be round numbers too.
const STEPS: [(f64, u32); 16] = [
    (0.01, 5),
    (0.02, 4),
    (0.05, 5),
    (0.1, 5),
    (0.2, 4),
    (0.5, 5),
    (1.0, 4),
    (2.0, 4),
    (5.0, 5),
    (10.0, 5),
    (15.0, 3),
    (30.0, 6),
    (60.0, 6),
    (120.0, 4),
    (300.0, 5),
    (600.0, 5),
];

/// The step after those, which doubles from there on.
const LONG_STEP: (f64, u32) = (1200.0, 4);

/// A mark on the ruler.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tick {
    /// When it is, in seconds.
    pub(super) time: f64,
    /// Whether it has a label.
    pub(super) is_major: bool,
}

/// The step between labels, and the parts it is in, for `length` seconds
/// across `width` pixels: the finest with room for each label, so that the
/// ruler reads the same at every zoom and in every window.
pub(super) fn step(length: f64, width: f64) -> (f64, u32) {
    let most = (width / LABEL_ROOM).max(1.0);
    let (long, parts) = LONG_STEP;
    let longer =
        iter::successors(Some(long), |step| Some(step * 2.0));
    STEPS
        .into_iter()
        .chain(longer.map(|step| (step, parts)))
        .find(|(step, _)| length / step <= most)
        .expect("a step is at last as long as any movie")
}

/// The ticks in `view`, shown `width` pixels wide, from the first.
pub(super) fn ticks(
    view: Viewport,
    width: f64,
) -> impl Iterator<Item = Tick> {
    // So that rounding leaves out neither end's.
    const SLACK: f64 = 1e-9;
    let (major, parts) = step(view.length(), width);
    let minor = major / f64::from(parts);
    let first = (view.start() / minor - SLACK).ceil() as u64;
    let last = (view.end() / minor + SLACK).floor() as u64;
    (first..=last).map(move |index| Tick {
        time: index as f64 * minor,
        is_major: index.is_multiple_of(parts.into()),
    })
}

/// What is said at `time`: `250ms`, `3s`, `3.25s` or `1m05.5s`.
pub(super) fn label(time: f64) -> String {
    let millis = (time * 1000.0).round() as u64;
    let (minutes, rest) = (millis / 60_000, millis % 60_000);
    let seconds = rest as f64 / 1000.0;
    match (minutes, rest) {
        (0, 1..1000) => format!("{rest}ms"),
        (0, _) => format!("{seconds}s"),
        (_, ..10_000) => format!("{minutes}m0{seconds}s"),
        _ => format!("{minutes}m{seconds}s"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn labels_are_in_minutes_seconds_and_milliseconds() {
        let labels =
            [0.0, 0.25, 3.0, 2.51, 65.0, 65.5, 75.05].map(label);
        let labels = labels.join(", ");
        assert_eq!(
            labels,
            "0s, 250ms, 3s, 2.51s, 1m05s, 1m05.5s, 1m15.05s"
        );
    }

    #[test]
    fn labels_have_room_whatever_the_length_and_width() {
        for width in [300.0, 860.0, 2000.0] {
            for length in [0.05, 0.5, 3.0, 10.0, 75.0, 900.0, 1e6] {
                let (step, _) = step(length, width);
                assert!(
                    step / length * width >= LABEL_ROOM,
                    "{length} s across {width} px"
                );
            }
        }
        assert!(step(10.0, 300.0).0 > step(10.0, 2000.0).0);
        // Before it is laid out.
        assert_eq!(step(10.0, 0.0).0, 10.0);
    }

    #[test]
    fn ticks_go_from_one_edge_to_the_other() {
        let view = Viewport::whole(Duration::from_secs(4));
        let all: Vec<_> = ticks(view, 400.0).collect();
        let tick = |time, is_major| Tick { time, is_major };
        assert_eq!(all[0], tick(0.0, true));
        assert_eq!(all[1], tick(0.25, false));
        assert_eq!(all[16], tick(4.0, true));
        assert_eq!(all.len(), 17);
    }
}
