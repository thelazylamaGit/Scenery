//! Contracts for native bindings and reusable line primitives.

use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use vello::kurbo::ParamCurve;

#[test]
fn chained_bindings_sort_dependencies_cache_inputs_and_seek() {
    let mut scene = Scene::new();
    let source = scene.add(Circle::new(10.0));
    let dot = scene.add(Circle::new(2.0));
    let connector = scene.add(Line::new(Point::ZERO, Point::ZERO));
    // Register consumers before their producer. Whole-point and axis reads
    // both depend on the writer of dot.position, regardless of author order.
    scene
        .bind(connector.start(), dot.position(), |position| position);
    scene.bind(
        connector.end(),
        (source.radius(), dot.position_y()),
        |(r, y)| Point::new(r, y),
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    scene.bind(dot.position(), source.radius(), move |radius| {
        counter.fetch_add(1, Ordering::Relaxed);
        Point::new(radius * 2.0, radius * 3.0)
    });
    let mut animation = scene
        .try_compile([
            wait(s(1)),
            source.radius().to(20.0).over(s(2)).ease(ease::linear),
            wait(s(1)),
        ])
        .unwrap();
    assert_eq!(animation.duration(), s(4));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    // Includes both holds, repeated samples, forward jumps and backward seeks.
    for (time, radius, expected_calls) in [
        (0, 10.0, 1),
        (500, 10.0, 1),
        (2000, 15.0, 2),
        (2000, 15.0, 2),
        (4000, 20.0, 3),
        (3500, 20.0, 3),
        (1500, 12.5, 4),
        (0, 10.0, 5),
    ] {
        animation.sample(ms(time));
        let position = Point::new(radius * 2.0, radius * 3.0);
        assert_eq!(animation.get(dot).transform.position, position);
        assert_eq!(animation.get(connector).start, position);
        assert_eq!(
            animation.get(connector).end,
            Point::new(radius, position.y)
        );
        assert_eq!(calls.load(Ordering::Relaxed), expected_calls);
    }
}

#[test]
fn shared_derived_values_compute_once_and_support_offsets_and_multiple_inputs()
 {
    let mut scene = Scene::new();
    let source = scene.add(Circle::new(10.0));
    let dot = scene.add(Circle::new(2.0));
    let line = scene.add(Line::new(Point::ZERO, Point::ZERO));
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let shared = computed(
        (source.position(), source.radius()),
        move |(position, radius)| {
            counter.fetch_add(1, Ordering::Relaxed);
            position + (radius, 0.0)
        },
    );
    let offset = computed(&shared, |position| position + (0.0, 30.0));
    scene.bind(dot.position(), &shared, |position| position);
    scene.bind(line.start(), &shared, |position| position);
    scene.bind(line.end(), offset, |position| position);
    let mut animation = scene
        .try_compile([all([
            source.position_x().to(20.0).ease(ease::linear),
            source.radius().to(30.0).ease(ease::linear),
        ])])
        .unwrap();
    for (time, expected, count) in [
        (0, 10.0, 1),
        (500, 30.0, 2),
        (500, 30.0, 2),
        (1000, 50.0, 3),
        (0, 10.0, 4),
    ] {
        animation.sample(ms(time));
        assert_eq!(
            animation.get(dot).transform.position,
            Point::new(expected, 0.0)
        );
        assert_eq!(
            animation.get(line).start,
            Point::new(expected, 0.0)
        );
        assert_eq!(
            animation.get(line).end,
            Point::new(expected, 30.0)
        );
        assert_eq!(calls.load(Ordering::Relaxed), count);
    }
}

#[test]
fn binding_validation_rejects_feedback_and_cycles_through_derived_values()
 {
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(2.0));
    scene.bind(dot.position(), dot.position_x(), |x| {
        Point::new(x + 1.0, 0.0)
    });
    assert!(matches!(
        scene.try_compile([]),
        Err(CompileError::Binding(BindingError::Cycle))
    ));

    let mut scene = Scene::new();
    let a = scene.add(Circle::new(2.0));
    let b = scene.add(Circle::new(2.0));
    let derived =
        computed(b.position(), |position| position + (1.0, 0.0));
    scene.bind(a.position(), derived, |position| position);
    scene.bind(b.position(), a.position(), |position| position);
    assert!(matches!(
        scene.try_compile([]),
        Err(CompileError::Binding(BindingError::Cycle))
    ));
}

#[test]
fn binding_validation_rejects_overlapping_writers_and_timeline_actions()
 {
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(2.0));
    scene.bind(dot.position(), dot.radius(), |r| Point::new(r, 0.0));
    scene.bind(dot.position_x(), dot.radius(), |r| r);
    assert!(matches!(
        scene.try_compile([]),
        Err(CompileError::Binding(BindingError::ConflictingWriters(
            _
        )))
    ));

    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(2.0));
    scene.bind(dot.position(), dot.radius(), |r| Point::new(r, 0.0));
    // Animating one axis of a bound point also conflicts.
    let result = scene.try_compile([dot.position_y().to(10.0)]);
    assert!(matches!(
        result,
        Err(CompileError::Binding(
            BindingError::AnimatedDestination(_)
        ))
    ));

    // Sibling axes are independent writers. Different subjects are too.
    let mut scene = Scene::new();
    let a = scene.add(Circle::new(2.0));
    let b = scene.add(Circle::new(2.0));
    scene.bind(a.position_x(), a.radius(), |r| r);
    scene.bind(a.position_y(), a.radius(), |r| r * 2.0);
    assert!(scene.try_compile([b.position_x().to(30.0),]).is_ok());
}

#[test]
fn binding_validation_rejects_missing_properties_in_standalone_computations()
 {
    let mut first = Scene::new();
    let a = first.add(Circle::new(2.0));
    let shared = computed(a.radius(), |r| r * 2.0);
    let mut second = Scene::new();
    let b = second.add(Rectangle::new(2.0, 2.0));
    second.bind(b.position_x(), &shared, |r| r);
    assert!(matches!(
        second.try_compile([]),
        Err(CompileError::Binding(BindingError::MissingProperty(_)))
    ));

    let mut second = Scene::new();
    let rectangle = second.add(Rectangle::new(20.0, 20.0));
    second.bind(rectangle.position_x(), a.radius(), |r| r);
    assert!(matches!(
        second.try_compile([]),
        Err(CompileError::Binding(BindingError::MissingProperty(_)))
    ));
}

#[test]
fn sine_geometry_and_bound_endpoints_agree_when_scrubbing() {
    let mut renderer = Renderer::default();
    let mut scene = Scene::new();
    let turns = 2.125;
    let curve = scene.add(
        Path::new((0..=1088).map(|i| {
            let t = turns * i as f64 / 1088.0;
            Point::new(
                -240.0 + t * 320.0,
                80.0 * (t * std::f64::consts::TAU).sin(),
            )
        }))
        .end(0.0),
    );
    let dot = scene.add(Circle::new(6.4));
    let line = scene.add(Line::new(Point::ZERO, Point::ZERO));
    scene.bind(dot.position(), curve.end(), move |progress| {
        let angle = progress * turns * std::f64::consts::TAU;
        Point::new(-320.0 + 80.0 * angle.cos(), 80.0 * angle.sin())
    });
    scene.bind(line.start(), dot.position(), |p| p);
    scene.bind(
        line.end(),
        (curve.end(), dot.position_y()),
        move |(p, y)| Point::new(-240.0 + p * turns * 320.0, y),
    );
    let mut animation = scene
        .try_compile([
            curve.end().to(1.0).over(ms(8500)).ease(ease::linear),
            wait(s(1)),
        ])
        .unwrap();
    let mut rendered = vello::Scene::new();
    for time in [2000, 9500, 4250, 8500, 0, 1000] {
        animation.sample(ms(time));
        rendered.reset();
        renderer.render(
            &animation,
            &mut rendered,
            Size::new(1120.0, 600.0),
            Size::new(1120.0, 600.0),
            1.0,
        );
        assert_eq!(
            animation.get(line).start,
            animation.get(dot).transform.position
        );
        let visible = &renderer.painter.path_geometry
            [curve.id().index()]
        .visible;
        if time == 0 {
            assert!(visible.is_empty());
        } else {
            let tip = visible.segments().last().unwrap().eval(1.0);
            assert!(tip.distance(animation.get(line).end) < 0.003);
        }
    }
    animation.sample(s(2));
    assert!(
        animation
            .get(dot)
            .transform
            .position
            .distance(Point::new(-400.0, 0.0))
            < 1e-4
    );
}

#[test]
fn line_rendering_matches_direct_vello_with_camera_and_animated_endpoints()
 {
    let mut renderer = Renderer::default();
    let mut scene = Scene::new();
    let line = scene.add(
        Line::new((-30.0, -10.0), (20.0, 40.0))
            .stroke(colors::BLUE, 3.0),
    );
    scene.add(Camera::new().scale(0.5).position((20.0, 30.0)));
    let mut animation = scene.compile([all([
        line.start_x().to(10.0).ease(ease::linear),
        line.end().to_xy(60.0, 80.0).ease(ease::linear),
    ])]);
    animation.sample(ms(500));
    let mut actual = vello::Scene::new();
    renderer.render(
        &animation,
        &mut actual,
        Size::new(200.0, 200.0),
        Size::new(200.0, 200.0),
        1.0,
    );
    let mut expected = vello::Scene::new();
    expected.stroke(
        &Stroke::new(3.0),
        Affine::translate((100.0, 100.0))
            * Affine::scale(2.0)
            * Affine::translate((-20.0, 30.0)),
        colors::BLUE,
        None,
        &vello::kurbo::Line::new((-10.0, 10.0), (40.0, -60.0)),
    );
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
}
