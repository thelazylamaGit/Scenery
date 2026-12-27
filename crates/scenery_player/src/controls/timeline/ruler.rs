//! The ruler: how far apart its ticks are at each zoom, and what the ones
//! with a label say.

use std::iter;

use super::viewport::Viewport;
use crate::timecode::FPS;

/// The least room each label is given, in logical pixels.
const LABEL_ROOM: f64 = 72.0;

/// One frame, in seconds.
const F: f64 = 1.0 / FPS as f64;

/// How far apart labels can be, in seconds, and how many parts the ticks
/// between split that into: frames, seconds, then minutes, in parts that are
/// round numbers too.
const STEPS: [(f64, u32); 16] = [
    (F, 1),
    (2.0 * F, 2),
    (5.0 * F, 5),
    (10.0 * F, 2),
    (15.0 * F, 3),
    (30.0 * F, 2),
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
fn step(length: f64, width: f64) -> (f64, u32) {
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

/// What is said at `time`: `3s`, `1m05s`, or with frames, `3s 15f` or
/// `15f`.
pub(super) fn label(time: f64) -> String {
    let fps = u64::from(FPS);
    let frames = (time * f64::from(FPS)).round() as u64;
    let (seconds, frame) = (frames / fps, frames % fps);
    let (minutes, rest) = (seconds / 60, seconds % 60);
    match (minutes, seconds, frame) {
        (0, 0, 1..) => format!("{frame}f"),
        (0, _, 0) => format!("{seconds}s"),
        (0, _, _) => format!("{seconds}s {frame}f"),
        (_, _, 0) => format!("{minutes}m{rest:02}s"),
        _ => format!("{minutes}m{rest:02}s {frame}f"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn labels_are_in_minutes_seconds_and_frames() {
        let labels =
            [0.0, 0.25, 3.0, 2.5, 65.0, 65.5].map(label).join(", ");
        assert_eq!(labels, "0s, 15f, 3s, 2s 30f, 1m05s, 1m05s 30f");
    }

    #[test]
    fn labels_have_room_whatever_the_length_and_width() {
        for width in [300.0, 860.0, 2000.0] {
            for length in [4.0 * F, 0.5, 3.0, 10.0, 75.0, 900.0, 1e6]
            {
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
