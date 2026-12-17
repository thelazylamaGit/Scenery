//! Compare reused render/cache state with fresh arbitrary-time construction.
//! This exercises spring runs in both directions and backward seeks together.
use super::*;
use scenery_motiongfx::canvas::{Painter, Size};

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
    let mut return_transforms = Vec::new();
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
        let mut actual = vello::Scene::new();
        painter.paint(
            &mut animation,
            view,
            &mut scenery_render_vello::Recorder::new(&mut actual),
        );
        if return_times.contains(&time) {
            return_transforms
                .push(actual.encoding().transforms.clone());
        }
        let mut fresh = build_animation();
        fresh.sample(time);
        let mut expected = vello::Scene::new();
        Painter::default().paint(
            &mut fresh,
            view,
            &mut scenery_render_vello::Recorder::new(&mut expected),
        );
        assert!(actual.encoding().n_paths > 0);
        assert_eq!(
            actual.encoding().path_data,
            expected.encoding().path_data
        );
        assert_eq!(
            actual.encoding().draw_data,
            expected.encoding().draw_data
        );
        assert_eq!(
            actual.encoding().transforms,
            expected.encoding().transforms
        );
        assert_eq!(
            actual.encoding().styles,
            expected.encoding().styles
        );
    }
    // The balls and markers move during the return trip.
    assert_eq!(return_transforms.len(), 3);
    assert!(
        return_transforms.windows(2).all(|pair| pair[0] != pair[1])
    );
}
