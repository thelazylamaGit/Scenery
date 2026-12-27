//! Frames, and the text that counts them. A movie is shown at any time, not
//! at frames: they are how the controls count, label and step through it.

use std::time::Duration;

/// The frame rate the controls count in.
pub(crate) const FPS: u32 = 60;

/// One frame at [`FPS`].
pub(crate) const FRAME: Duration =
    Duration::from_nanos(1_000_000_000 / FPS as u64);

/// The frame `time` falls in. Rounded, so a seek to a frame's start shows
/// that frame despite float error.
pub(crate) fn frame_of(time: Duration) -> u64 {
    (time.as_secs_f64() * f64::from(FPS)).round() as u64
}

/// `MM:SS:FF`, with frames at [`FPS`].
pub(crate) fn timecode(time: Duration) -> String {
    let (seconds, frame) = {
        let (frames, fps) = (frame_of(time), u64::from(FPS));
        (frames / fps, frames % fps)
    };
    format!("{:02}:{:02}:{frame:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timecode_counts_minutes_seconds_and_frames() {
        assert_eq!(timecode(Duration::ZERO), "00:00:00");
        assert_eq!(
            timecode(Duration::from_millis(61_500)),
            "01:01:30"
        );
        // The last frame of a second, not the next second.
        assert_eq!(timecode(FRAME * 59), "00:00:59");
    }

    #[test]
    fn stepping_frames_lands_on_whole_frames() {
        assert_eq!(frame_of(FRAME * 7), 7);
        assert_eq!(frame_of(FRAME * 7 + Duration::from_nanos(3)), 7);
    }
}
