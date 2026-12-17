//! Compare reused render/cache state with fresh arbitrary-time construction.
//! This exercises spring runs in both directions and backward seeks together.
use super::headless::fingerprint;
use super::*;
use scenery_motiongfx::canvas::{Painter, Size};
use scenery_render::DisplayList;

#[test]
fn spring_balls_and_markers_are_independent_of_seek_history() {
    let mut animation = build_animation();
    let duration = animation.duration();
    let size = Size::new(CANVAS.0, CANVAS.1);
    let mut painter = Painter::default();
    let view = scenery_render::View {
        viewport: size,
        canvas: size,
        scale_factor: 1.0,
    };
    // Times inside the second run, the return trip, seen out of order.
    let run = run_duration();
    let second = ms(500) + run + HOLD;
    let return_times =
        [ms(400), ms(100), ms(250)].map(|offset| second + offset);
    let mut return_frames = Vec::new();
    for time in [
        ms(0),
        ms(750),
        return_times[0],
        return_times[1],
        return_times[2],
        duration,
        duration.mul_f64(0.4),
        ms(750),
        ms(0),
        duration.mul_f64(0.8),
    ] {
        animation.sample(time);
        let mut actual = DisplayList::new();
        painter.paint(&mut animation, view, &mut actual);
        if return_times.contains(&time) {
            return_frames.push(fingerprint::of(&actual));
        }
        let mut fresh = build_animation();
        fresh.sample(time);
        let mut expected = DisplayList::new();
        Painter::default().paint(&mut fresh, view, &mut expected);
        assert!(!actual.is_empty());
        assert_eq!(
            fingerprint::of(&actual),
            fingerprint::of(&expected)
        );
    }
    // The balls and markers move during the return trip.
    assert_eq!(return_frames.len(), 3);
    assert!(return_frames.windows(2).all(|pair| pair[0] != pair[1]));
}
