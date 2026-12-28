//! How the controls write a time, and how far they step through it. A movie
//! can be shown at any time and has no frame rate, so both are in real time.

use std::time::Duration;

/// How far the step buttons and the arrow keys go.
pub(crate) const STEP: Duration = Duration::from_millis(10);

/// `time` to the nearest millisecond, as [`readout`] shows it.
pub(crate) fn to_millis(time: Duration) -> u64 {
    (time.as_secs_f64() * 1000.0).round() as u64
}

/// `M:SS.mmm` for a time of `millis` milliseconds.
pub(crate) fn readout(millis: u64) -> String {
    let (seconds, millis) = (millis / 1000, millis % 1000);
    format!("{}:{:02}.{millis:03}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_readout_has_minutes_seconds_and_milliseconds() {
        assert_eq!(readout(0), "0:00.000");
        assert_eq!(readout(3_250), "0:03.250");
        assert_eq!(readout(59_999), "0:59.999");
        assert_eq!(readout(61_005), "1:01.005");
        assert_eq!(readout(6_000_000), "100:00.000");
    }

    #[test]
    fn a_time_is_shown_to_the_nearest_millisecond() {
        assert_eq!(
            to_millis(Duration::from_nanos(2_999_999_999)),
            3000
        );
        assert_eq!(to_millis(Duration::from_micros(1_400)), 1);
    }
}
