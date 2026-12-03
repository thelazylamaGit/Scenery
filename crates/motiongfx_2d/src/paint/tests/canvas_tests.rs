//! Regression tests for reusable primitives, not scene-specific choreography.

use super::*;
use vello::kurbo::{Circle as CircleShape, ParamCurve};

#[test]
fn revealed_path_is_seekable_and_movement_does_not_rebuild_geometry()
{
    let mut renderer = Renderer::default();
    let mut scene = Scene::new();
    let path = scene.add(
        Path::new::<Canvas, _>([
            (0.0, 0.0),
            (10.0, 0.0),
            (30.0, 0.0),
        ])
        .end(0.0),
    );
    scene.defaults(s(1), ease::linear);
    let mut animation = scene.compile([
        all([path.end().to(1.0), path.position_x().to(20.0)]),
        path.shift_x(20.0),
    ]);
    let mut rendered = vello::Scene::new();
    let size = Size::new(100.0, 100.0);
    for (time, expected_end, rebuilds) in [
        (0, None, 1),
        (500, Some(Point::new(10.0, 0.0)), 2),
        (1000, Some(Point::new(30.0, 0.0)), 3),
        (1500, Some(Point::new(30.0, 0.0)), 3),
        (750, Some(Point::new(20.0, 0.0)), 4),
        (0, None, 5),
    ] {
        animation.sample(ms(time));
        rendered.reset();
        renderer.render(&animation, &mut rendered, size, size, 1.0);
        let geometry =
            &renderer.painter.path_geometry[path.id().index()];
        let actual_end = geometry
            .visible
            .segments()
            .last()
            .map(|seg| seg.eval(1.0));
        assert_eq!(actual_end, expected_end);
        assert_eq!(geometry.rebuilds, rebuilds);
        assert_eq!(
            rendered.encoding().n_paths,
            u32::from(expected_end.is_some())
        );
    }
}

#[test]
fn path_cache_handles_bezier_geometry_and_style_changes() {
    let mut curve = BezPath::new();
    curve.move_to((0.0, 0.0));
    curve.quad_to((10.0, 20.0), (20.0, 0.0));
    let mut path: Path = Path::from_bez_path::<Canvas>(curve)
        .end(0.5)
        .state()
        .clone();
    let mut cache = PathGeometry::new(&path);
    assert_eq!(
        cache.visible.segments().last().unwrap().eval(1.0),
        Point::new(10.0, 10.0)
    );
    let mut rendered = vello::Scene::new();
    path.transform.position = Point::new(20.0, 30.0);
    path.opacity = 0.5;
    path.stroke = colors::RED;
    path.stroke_width = 3.0;
    path.line_cap = Cap::Butt;
    path.line_join = Join::Miter;
    path.transform.scale = 2.0;
    path.transform.rotation = 0.4;
    cache.render(&path, &mut rendered, Affine::IDENTITY);
    assert_eq!(cache.rebuilds, 1);
    path.geometry = Path::new::<Canvas, _>([(0.0, 0.0), (40.0, 0.0)])
        .state()
        .geometry
        .clone();
    rendered.reset();
    cache.render(&path, &mut rendered, Affine::IDENTITY);
    assert_eq!(
        cache.visible.segments().last().unwrap().eval(1.0),
        Point::new(20.0, 0.0)
    );
    assert_eq!(cache.rebuilds, 2);
    path.start = 0.75; // An empty/reversed visible range draws nothing.
    rendered.reset();
    cache.render(&path, &mut rendered, Affine::IDENTITY);
    assert_eq!(rendered.encoding().n_paths, 0);
}

#[test]
fn circle_ring_rendering_matches_parent_scale_and_derived_pulse_math()
{
    let mut renderer = Renderer::default();
    let mut scene = Scene::new();
    let color = colors::MAUVE;
    let dot = scene.add(
        Circle::new(18.0)
            .position((40.0, 60.0))
            .fill(color)
            .scale(0.0),
    );
    let ring = scene.add(
        Circle::new(18.0)
            .relative_to(dot)
            .fill(colors::TRANSPARENT)
            .stroke(color, 3.0),
    );
    scene.defaults(s(1), ease::linear);
    let mut animation = scene.compile([
        dot.scale().to(1.0).over(ms(400)).ease(ease::back::ease_out),
        all([ring.scale().to(2.4), ring.opacity().to(0.0)]),
    ]);
    let size = Size::new(200.0, 200.0);
    let shape = CircleShape::new(Point::ZERO, 18.0);
    for time in [0, 100, 200, 400, 900, 1400, 900, 0] {
        animation.sample(ms(time));
        let mut actual = vello::Scene::new();
        renderer.render(&animation, &mut actual, size, size, 1.0);

        // Independent direct rendering of the original component equations.
        let scale =
            ease::back::ease_out((time as f32 / 400.0).min(1.0))
                as f64;
        let pulse = (time as f64 - 400.0).clamp(0.0, 1000.0) / 1000.0;
        let mut expected = vello::Scene::new();
        if scale > 0.0 {
            let xf = Affine::translate((100.0, 100.0))
                * Affine::translate((40.0, -60.0))
                * Affine::scale(scale);
            expected.fill(Fill::NonZero, xf, color, None, &shape);
            if pulse < 1.0 {
                expected.stroke(
                    &Stroke::new(3.0),
                    xf * Affine::scale(1.0 + pulse * 1.4),
                    color.with_alpha((1.0 - pulse) as f32),
                    None,
                    &shape,
                );
            }
        }
        assert_eq!(
            actual.encoding().draw_data,
            expected.encoding().draw_data,
            "at {time}ms"
        );
        assert_eq!(
            actual.encoding().path_data,
            expected.encoding().path_data,
            "at {time}ms"
        );
        assert_eq!(
            actual.encoding().transforms,
            expected.encoding().transforms,
            "at {time}ms"
        );
    }
}

#[test]
fn rectangle_opacity_fades_fill_and_outline_and_hides_at_zero() {
    let mut renderer = Renderer::default();
    let mut scene = Scene::new();
    let fill = colors::BLUE.with_alpha(0.8);
    let rectangle = scene.add(
        Rectangle::new(40.0, 20.0)
            .fill(fill)
            .stroke(colors::ORANGE, 2.0),
    );
    scene.defaults(s(1), ease::linear);
    let mut animation = scene.compile([rectangle.opacity().to(0.0)]);
    let size = Size::new(200.0, 200.0);
    let shape =
        Rect::new(-20.0, -10.0, 20.0, 10.0).to_rounded_rect(0.0);
    for time in [0, 500, 1000, 500, 0] {
        animation.sample(ms(time));
        let mut actual = vello::Scene::new();
        renderer.render(&animation, &mut actual, size, size, 1.0);

        let opacity = 1.0 - time as f32 / 1000.0;
        let mut expected = vello::Scene::new();
        if opacity > 0.0 {
            let xf = Affine::translate((100.0, 100.0));
            expected.fill(
                Fill::NonZero,
                xf,
                fill.with_alpha(0.8 * opacity),
                None,
                &shape,
            );
            expected.stroke(
                &Stroke::new(2.0),
                xf,
                colors::ORANGE.with_alpha(opacity),
                None,
                &shape,
            );
        }
        assert_eq!(
            actual.encoding().draw_data,
            expected.encoding().draw_data,
            "at {time}ms"
        );
        assert_eq!(
            actual.encoding().n_paths,
            expected.encoding().n_paths,
            "at {time}ms"
        );
    }
}

#[test]
fn anchored_rectangle_turns_about_its_anchor() {
    let mut renderer = Renderer::default();
    let mut scene = Scene::new();
    let quarter = std::f64::consts::FRAC_PI_2;
    scene.add(
        Rectangle::new(40.0, 20.0)
            .anchor(crate::anchor::BOTTOM)
            .position((10.0, 5.0))
            .rotation(quarter),
    );
    let mut animation = scene.compile([wait(ms(0))]);
    animation.sample(ms(0));
    let size = Size::new(200.0, 200.0);
    let mut actual = vello::Scene::new();
    renderer.render(&animation, &mut actual, size, size, 1.0);

    // The transform is the anchor point's (the canvas centre plus the
    // position, y flipped) and the rotation, so the rectangle above its
    // bottom edge turns about that edge, not about its centre.
    let mut expected = vello::Scene::new();
    expected.fill(
        Fill::NonZero,
        Affine::translate((110.0, 95.0)) * Affine::rotate(-quarter),
        Color::WHITE,
        None,
        &Rect::new(-20.0, -20.0, 20.0, 0.0).to_rounded_rect(0.0),
    );
    assert_eq!(
        actual.encoding().path_data,
        expected.encoding().path_data
    );
    assert_eq!(
        actual.encoding().transforms,
        expected.encoding().transforms
    );
}
