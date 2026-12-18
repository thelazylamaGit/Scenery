//! Authoring contracts of 2D objects: setters, styles, bindings, signals
//! and computed values, observed in the sampled state.
#![allow(clippy::needless_return)] // Exercise explicit-return authoring syntax.

use kurbo::Shape as _;
use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::Animate;
use scenery_motiongfx::canvas::*;
use scenery_motiongfx::{
    BindingError, CompileError, Signal, all, computed, signal, wait,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

#[test]
fn partial_styles_layer_without_resetting_unspecified_properties_or_retaining_the_preset()
 {
    let base =
        TextStyle::new().font_size(40.0).align(TextAlign::Center);
    let mut emphasis = TextStyle::new().fill(colors::RED);
    let descriptor = Text::new("Label")
        .position((10.0, 20.0))
        .opacity(0.5)
        .font_size(12.0)
        .style(&base)
        .style(&emphasis)
        .font_size(30.0)
        .style(&TextStyle::new()); // An empty style has no defaults to apply.
    emphasis = emphasis.fill(colors::BLUE);
    let mut scene = Scene::new();
    let a = scene.add(descriptor);
    let b =
        scene.add(Text::new("Other").style(&base).style(&emphasis));
    let compiled = scene.compile([wait(s(1))]);
    assert_eq!(compiled[a.position()], Point::new(10.0, 20.0));
    assert_eq!(compiled[a.opacity()], 0.5);
    assert_eq!(compiled[a.content()].as_ref(), "Label");
    assert_eq!(compiled[a.font_size()], 30.0);
    assert!(compiled[a.align()] == TextAlign::Center);
    assert_eq!(compiled[a.fill()], colors::RED);
    assert_eq!(compiled[b.fill()], colors::BLUE);
    assert_eq!(compiled[b.font_size()], 40.0);
}

#[test]
fn style_signals_and_computations_share_existing_caches_and_rewind() {
    let size = signal(24.0);
    let alignment = Signal::discrete(TextAlign::Left);
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let opacity = size.map(move |size| {
        counter.fetch_add(1, Ordering::Relaxed);
        size / 48.0
    });
    let mut scene = Scene::new();
    // Drop the style before finalisation: objects must retain the inputs, not
    // references to this local preset, and share the computed's identity.
    let (a, b) = {
        let labels = TextStyle::new()
            .font_size(&size)
            .opacity(&opacity)
            .align(&alignment);
        (
            scene.add(Text::new("A").style(&labels)),
            scene.add(Text::new("B").style(&labels)),
        )
    };
    let mut compiled = scene.compile([
        size.to(48.0).ease(ease::linear),
        alignment.set(TextAlign::Center),
        wait(s(1)),
    ]);
    for (time, size, align, calls_expected) in [
        (0, 24.0, TextAlign::Left, 1),
        (500, 36.0, TextAlign::Left, 2),
        (500, 36.0, TextAlign::Left, 2),
        (1500, 48.0, TextAlign::Center, 3),
        (0, 24.0, TextAlign::Left, 4),
    ] {
        compiled.sample(ms(time));
        for text in [a, b] {
            assert_eq!(compiled[text.opacity()], (size / 48.0));
            assert_eq!(compiled[text.font_size()], size);
            assert!(compiled[text.align()] == align);
        }
        assert_eq!(calls.load(Ordering::Relaxed), calls_expected);
    }
}

#[test]
fn later_style_or_direct_setter_removes_obsolete_reactive_wiring() {
    let size = signal(24.0);
    let dynamic = TextStyle::new().font_size(&size);
    let fixed = TextStyle::new().font_size(30.0);
    let mut scene = Scene::new();
    let a = scene.add(Text::new("A").style(&dynamic).style(&fixed));
    let b = scene.add(Text::new("B").style(&dynamic).font_size(30.0));
    // Residual bindings would reject these animations as conflicting writers.
    let mut compiled = scene
        .try_compile([all([
            a.font_size().to(40.0).ease(ease::linear),
            b.font_size().to(40.0).ease(ease::linear),
        ])])
        .unwrap();
    for (time, size) in [(500, 35.0), (1000, 40.0), (0, 30.0)] {
        compiled.sample(ms(time));
        assert_eq!(compiled[a.font_size()], size);
        assert_eq!(compiled[b.font_size()], size);
    }
}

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
    let mut compiled = scene
        .try_compile([
            wait(s(1)),
            source.radius().to(20.0).over(s(2)).ease(ease::linear),
            wait(s(1)),
        ])
        .unwrap();
    assert_eq!(compiled.duration(), s(4));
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
        compiled.sample(ms(time));
        let position = Point::new(radius * 2.0, radius * 3.0);
        assert_eq!(compiled[dot.position()], position);
        assert_eq!(compiled[connector.start()], position);
        assert_eq!(
            compiled[connector.end()],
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
    let mut compiled = scene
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
        compiled.sample(ms(time));
        assert_eq!(
            compiled[dot.position()],
            Point::new(expected, 0.0)
        );
        assert_eq!(compiled[line.start()], Point::new(expected, 0.0));
        assert_eq!(compiled[line.end()], Point::new(expected, 30.0));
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
fn background_sources_sample_without_geometry_and_last_configuration_wins()
 {
    let mut scene = Scene::new();
    let color = signal(colors::BLUE);
    scene.set_background(&color);
    let mut compiled = scene.compile([color.to(colors::ORANGE)]);
    compiled.sample(s(1));
    for (actual, expected) in compiled
        .background()
        .components
        .into_iter()
        .zip(colors::ORANGE.components)
    {
        assert!((actual - expected).abs() < 1e-6);
    }
    compiled.sample(ms(0));
    assert_eq!(*compiled.background(), colors::BLUE);
    let size = Size::new(100.0, 100.0);
    let view = scenery_render::View {
        viewport: size,
        canvas: size,
        scale_factor: 1.0,
    };
    let mut list = scenery_render::DisplayList::new();
    Painter::default().paint(&mut compiled, view, &mut list);
    assert_eq!(list.len(), 0);

    let mut scene = Scene::new();
    let obsolete = signal(colors::RED);
    scene.set_background(obsolete);
    // A later fixed setting must remove obsolete source wiring, otherwise
    // directly animating this property would be rejected as a writer conflict.
    let background = scene.set_background(colors::WHITE);
    let mut compiled =
        scene.try_compile([background.to(colors::BLACK)]).unwrap();
    compiled.sample(s(1));
    assert_eq!(*compiled.background(), colors::BLACK);
    compiled.sample(ms(0));
    assert_eq!(*compiled.background(), colors::WHITE);
}

#[test]
fn a_gradient_fills_a_shape_until_the_timeline_clears_it() {
    let rising = Gradient::new_linear((0.0, 0.0), (0.0, 10.0))
        .with_stops([colors::BLUE, colors::ORANGE]);
    let mut scene = Scene::new();
    let bar = scene
        .add(Rectangle::new(10.0, 10.0).gradient(rising.clone()));
    // Built without one, given one by the timeline.
    let plain = scene.add(Circle::new(5.0));
    let mut compiled = scene.compile([
        wait(ms(500)),
        all([
            bar.gradient().set(None),
            plain.gradient().set(Some(Arc::new(rising.clone()))),
        ]),
    ]);
    for (time, filled) in [(0, true), (600, false), (100, true)] {
        compiled.sample(ms(time));
        assert_eq!(
            compiled[bar.gradient()].as_deref(),
            filled.then_some(&rising),
            "at {time} ms"
        );
        assert_eq!(
            compiled[plain.gradient()].as_deref(),
            (!filled).then_some(&rising),
            "at {time} ms"
        );
    }
}

#[test]
fn a_group_clip_is_fixed_followed_or_animated() {
    let mut scene = Scene::new();
    let reveal = signal(0.0);
    // The radius may come before the rectangle it rounds.
    let fixed = scene.add(
        Group::new()
            .clip_radius(1.0)
            .clip(Rect::new(0.0, 0.0, 5.0, 5.0)),
    );
    let wipe = scene.add(
        Group::new()
            .clip(reveal.map(|w| Rect::new(0.0, 0.0, w, 10.0))),
    );
    let shaped = scene.add(Group::new().clip_path(reveal.map(|w| {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((w, 0.0));
        path.line_to((0.0, w));
        path.close_path();
        Arc::new(path)
    })));
    let mut compiled = scene.compile([all([
        reveal.to(100.0).over(s(1)).ease(ease::linear),
        fixed
            .clip()
            .to(Rect::new(0.0, 0.0, 50.0, 5.0))
            .over(s(1))
            .ease(ease::linear),
        fixed.clip_radius().to(3.0).over(s(1)).ease(ease::linear),
    ])]);
    for (time, width) in [(500, 50.0), (1000, 100.0), (0, 0.0)] {
        compiled.sample(ms(time));
        assert_eq!(
            compiled[wipe.clip()].width(),
            width,
            "at {time} ms"
        );
        assert_eq!(
            compiled[fixed.clip()].width(),
            5.0 + width * 0.45,
            "at {time} ms"
        );
        assert_eq!(
            compiled[fixed.clip_radius()],
            RoundedRectRadii::from(1.0 + width * 0.02),
            "at {time} ms"
        );
        assert_eq!(
            compiled[fixed.clip_bottom_left_radius()],
            1.0 + width * 0.02,
            "at {time} ms"
        );
        assert_eq!(
            compiled[shaped.clip_path()].bounding_box().width(),
            width,
            "at {time} ms"
        );
    }
}

#[test]
fn shared_computed_sources_drive_builders_and_skip_unchanged_inputs()
{
    let mut scene = Scene::new();
    let progress = signal(0.0);
    let radius = signal(10.0);
    let fill = signal(colors::BLUE);
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    // Tuple output converts to a Point in position/start/end builders.
    let position = computed((&progress, &radius), move |(p, r)| {
        counter.fetch_add(1, Ordering::Relaxed);
        (p * r, r)
    });
    let opacity = computed(&progress, |p| 1.0 - p);
    let descriptor = Circle::new(&radius)
        .position(&position)
        .fill(&fill)
        .opacity(&opacity);
    let a = scene.add(descriptor.clone());
    let b = scene.add(descriptor);
    let line = scene.add(
        Line::new((0.0, 0.0), &position)
            .stroke(&fill, 2.0)
            .opacity(&opacity),
    );
    let area = scene.add(
        Path::new([(0.0, 0.0), (10.0, 10.0), (20.0, 0.0)])
            .fill(&fill),
    );
    let mut compiled = scene.compile([
        all([
            progress.to(1.0).ease(ease::linear),
            radius.to(20.0).ease(ease::linear),
            fill.to(colors::ORANGE).ease(ease::linear),
        ]),
        wait(s(1)),
    ]);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    for (time, p, r, expected_calls) in [
        (0, 0.0, 10.0, 1),
        (500, 0.5, 15.0, 2),
        (500, 0.5, 15.0, 2),
        (2000, 1.0, 20.0, 3),
        (1500, 1.0, 20.0, 3),
        (0, 0.0, 10.0, 4),
    ] {
        compiled.sample(ms(time));
        let expected = Point::new(p * r, r);
        assert_eq!(compiled[a.position()], expected);
        assert_eq!(compiled[b.position()], expected);
        assert_eq!(compiled[a.radius()], r);
        assert_eq!(compiled[a.opacity()], 1.0 - p);
        assert_eq!(compiled[line.end()], expected);
        assert_eq!(compiled[line.stroke_color()], compiled[a.fill()]);
        assert_eq!(compiled[area.fill()], compiled[a.fill()]);
        assert_eq!(calls.load(Ordering::Relaxed), expected_calls);
    }
}

#[test]
fn point_signals_discrete_arrays_text_and_camera_use_the_same_source_model()
 {
    let mut scene = Scene::new();
    let center = signal(Point::ZERO);
    let points = Signal::discrete([
        Point::new(10.0, 20.0),
        Point::new(30.0, 40.0),
    ]);
    let visible = Signal::discrete(false);
    let opacity =
        computed(&visible, |visible| if visible { 1.0 } else { 0.0 });
    let selected = computed(&points, |points| points[1]);
    let content = computed((&center, &points), |(center, points)| {
        Arc::<str>::from(format!("{} {}", center.x, points[0].x))
    });
    let text = scene
        .add(Text::new(content).position(&center).opacity(&opacity));
    let line = scene.add(Line::new(&center, selected));
    let size = computed(&center, |p| Size::new(10.0 + p.x, 20.0));
    let rect = scene.add(Rectangle::new(10.0, 20.0).size(size));
    let camera = scene.add(Camera::new().position(&center));
    let mut compiled = scene.compile([
        center.to((100.0, 50.0)).ease(ease::linear),
        visible.set(true),
        points.set([Point::new(50.0, 60.0), Point::new(70.0, 80.0)]),
        wait(s(1)),
    ]);
    for (time, x, point_x, alpha) in [
        (0, 0.0, 30.0, 0.0),
        (500, 50.0, 30.0, 0.0),
        (2000, 100.0, 70.0, 1.0),
        (0, 0.0, 30.0, 0.0),
    ] {
        compiled.sample(ms(time));
        assert_eq!(compiled[text.position_x()], x);
        assert_eq!(compiled[text.opacity()], alpha);
        assert_eq!(compiled[line.end()].x, point_x);
        assert_eq!(compiled[rect.width()], 10.0 + x);
        assert_eq!(compiled[camera.position_x()], x);
        assert_eq!(
            compiled[text.content()].as_ref(),
            format!("{x} {}", point_x - 20.0)
        );
    }
}

#[test]
fn repeated_setters_replace_wiring_and_source_aware_fields_reject_timeline_writers()
 {
    let mut scene = Scene::new();
    let radius = signal(10.0);
    // Last setter wins; obsolete wiring must not survive a fixed override.
    let dot = scene.add(Circle::new(&radius).radius(5.0));
    let mut compiled = scene
        .try_compile([dot.radius().to(20.0).ease(ease::linear)])
        .unwrap();
    compiled.sample(ms(500));
    assert_eq!(compiled[dot.radius()], 12.5);

    let mut scene = Scene::new();
    let radius = signal(10.0);
    let dot = scene.add(Circle::new(&radius));
    assert!(matches!(
        scene.try_compile([dot.radius().to(20.0),]),
        Err(CompileError::Binding(
            BindingError::AnimatedDestination(_)
        ))
    ));

    let source = signal(0.0);
    let standalone = computed(source, |v| (v, v));
    let mut second = Scene::new();
    let dot = second.add(Circle::new(1.0).position(standalone));
    let compiled = second.try_compile([]).unwrap();
    assert_eq!(compiled[dot.position()], Point::ZERO);
}

#[test]
fn standalone_helpers_macro_and_shared_descriptions_have_independent_playback()
 {
    // A component needs no scene access, and retains its inputs after return.
    fn marker(progress: &Signal<f64>) -> Object<Circle> {
        let radius = signal(10.0);
        let position = computed!((progress, radius) => (progress * radius, radius));
        return Circle::new(2.0).position(position);
    }

    let progress = signal(0.0);
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let shared = progress.map(move |p| {
        counter.fetch_add(1, Ordering::Relaxed);
        return Point::new(p * 100.0, 20.0);
    });
    let descriptor = marker(&progress);
    let mut first = Scene::new();
    let a = first.add(descriptor.clone());
    let b = first.add(Circle::new(3.0).position(&shared));
    first.add(Circle::new(4.0).position(&shared));
    // Native property .map works inline too.
    let c = first.add(Circle::new(b.radius().map(|r| {
        return r * 2.0;
    })));
    let mut first =
        first.compile([progress.to(1.0).ease(ease::linear)]);
    assert_eq!(calls.load(Ordering::Relaxed), 1);

    let mut second = Scene::new();
    let other = second.add(descriptor);
    second.add(Circle::new(3.0).position(&shared));
    let mut second =
        second.compile([progress.to(2.0).ease(ease::linear)]);
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    first.sample(ms(500));
    assert_eq!(first[a.position()], Point::new(5.0, 10.0));
    assert_eq!(first[b.position()], Point::new(50.0, 20.0));
    assert_eq!(first[c.radius()], 6.0);
    assert_eq!(second[other.position()], Point::new(0.0, 10.0));
    second.sample(s(1));
    assert_eq!(second[other.position()], Point::new(20.0, 10.0));
    first.sample(ms(0));
    assert_eq!(first[a.position()], Point::new(0.0, 10.0));
    assert_eq!(second[other.position()], Point::new(20.0, 10.0));
}

#[test]
fn roots_used_only_by_actions_register_and_unused_computations_do_not_run()
 {
    let input = signal(2.0);
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let _unused: Computed<f64> = input.map(move |x| {
        counter.fetch_add(1, Ordering::Relaxed);
        return x;
    });
    let mut compiled = Scene::new().compile([
        input.to(4.0).ease(ease::linear),
        input.offset(2.0).ease(ease::linear),
    ]);
    for (time, expected) in [(500, 3.0), (1500, 5.0), (0, 2.0)] {
        compiled.sample(ms(time));

        assert_eq!(
            compiled.world().signal_value(&input),
            Some(&expected)
        );
    }
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[test]
fn relative_targets_waits_overrides_and_multiple_objects() {
    let mut scene = Scene::new();
    let left = scene.add(Rectangle::new(100.0, 100.0));
    let right = scene.add(Rectangle::new(100.0, 100.0));
    scene.defaults(s(1), ease::linear);
    let mut compiled = scene.compile([
        left.shift(10.0, 0.0).over(ms(200)),
        wait(ms(300)),
        left.shift(5.0, 0.0).over(ms(500)).ease(ease::quad::ease_in),
        all([
            left.scale().to(2.0).over(ms(400)),
            right.scale().to(3.0).over(ms(800)),
        ]),
    ]);
    assert_eq!(compiled.duration(), ms(1800));
    compiled.sample(ms(400));
    assert_eq!(compiled[left.position_x()], 10.0);
    compiled.sample(ms(750));
    assert!((compiled[left.position_x()] - 11.25).abs() < 1e-6);
    compiled.sample(ms(1400));
    assert_eq!(compiled[left.position_x()], 15.0);
    assert_eq!(compiled[right.position()], Point::ZERO);
    assert_eq!(compiled[left.scale()], 2.0);
    assert_eq!(compiled[right.scale()], 2.0);
    compiled.sample(Duration::ZERO);
    assert_eq!(compiled[left.position()], Point::ZERO);
    assert_eq!(compiled[right.scale()], 1.0);
}

#[test]
fn custom_target_runs_during_baking_not_playback() {
    let mut scene = Scene::new();
    let square = scene.add(Rectangle::new(100.0, 100.0));
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let mut compiled =
        scene.compile([square.scale().to_with(move |scale| {
            counter.fetch_add(1, Ordering::Relaxed);
            scale * 2.0
        })]);
    let baked_calls = calls.load(Ordering::Relaxed);
    assert!(baked_calls > 0);
    for time in [ms(0), ms(500), ms(1000), ms(250), ms(0)] {
        compiled.sample(time);
    }
    assert_eq!(calls.load(Ordering::Relaxed), baked_calls);
}

#[test]
fn nested_axes_and_whole_position_operations_share_the_same_state() {
    let mut scene = Scene::new();
    let shape =
        scene.add(Rectangle::new(10.0, 10.0).position((10.0, 20.0)));
    let title = scene.add(Text::new("Title").position((-3.0, 4.0)));
    scene.defaults(s(1), ease::linear);
    let mut compiled = scene.compile([
        all([
            shape.position_x().to(30.0),
            shape.shift_y(10.0),
            title.position().to_xy(100.0, 50.0),
        ]),
        shape.shift(5.0, -10.0),
    ]);
    compiled.sample(ms(500));
    assert_eq!(compiled[shape.position()], Point::new(20.0, 25.0));
    assert_eq!(compiled[title.position()], Point::new(48.5, 27.0));
    compiled.sample(ms(1500));
    assert_eq!(compiled[shape.position()], Point::new(32.5, 25.0));
    assert_eq!(compiled[title.position()], Point::new(100.0, 50.0));
    compiled.sample(ms(0));
    assert_eq!(compiled[shape.position()], Point::new(10.0, 20.0));
    assert_eq!(compiled[title.position()], Point::new(-3.0, 4.0));
}

#[test]
fn text_style_animation_and_content_changes_are_seekable() {
    let mut scene = Scene::new();
    let title = scene.add(Text::new("First").font_size(14.0));
    let orange = colors::ORANGE;
    scene.defaults(s(1), ease::linear);
    let mut compiled = scene.compile([
        all([
            title.position_x().to(100.0),
            title.font_size().to(28.0),
            title.opacity().to(0.5),
            title.scale().to(2.0),
            title.rotation().to(0.4),
            title.fill().to(orange),
            title.content().to("Second"),
        ]),
        wait(ms(500)),
        title.set_content("Third"),
        wait(ms(500)),
    ]);
    assert_eq!(compiled.duration(), s(2));
    for (time, content) in [
        (0, "First"),
        (500, "First"),
        (1000, "Second"),
        (1499, "Second"),
        (1500, "Third"),
        (2000, "Third"),
        (500, "First"),
        (0, "First"),
    ] {
        compiled.sample(ms(time));
        assert_eq!(compiled[title.content()].as_ref(), content);
    }
    compiled.sample(ms(500));
    assert_eq!(compiled[title.position_x()], 50.0);
    assert_eq!(compiled[title.scale()], 1.5);
    assert!((compiled[title.rotation()] - 0.2).abs() < 1e-6);
    assert_eq!(compiled[title.opacity()], 0.75);
    assert_eq!(compiled[title.font_size()], 21.0);
    compiled.sample(s(1));
    for (a, b) in compiled[title.fill()]
        .components
        .iter()
        .zip(orange.components)
    {
        assert!((a - b).abs() < 1e-6);
    }
}

#[test]
fn rectangle_corners_are_set_together_or_animated_one_at_a_time() {
    let mut scene = Scene::new();
    let corner = signal(4.0);
    let tab = scene
        .add(Rectangle::new(80.0, 40.0).radius((8.0, 8.0, 0.0, 0.0)));
    let card = scene.add(Rectangle::new(80.0, 40.0));
    let follower =
        scene.add(Rectangle::new(80.0, 40.0).radius(&corner));
    let mut compiled = scene.compile([all([
        tab.bottom_left_radius()
            .to(6.0)
            .over(s(1))
            .ease(ease::linear),
        card.radius()
            .to((0.0, 10.0, 20.0, 30.0))
            .over(s(1))
            .ease(ease::linear),
        corner.to(12.0).over(s(1)).ease(ease::linear),
    ])]);
    compiled.sample(ms(500));
    assert_eq!(
        compiled[tab.radius()],
        RoundedRectRadii::new(8.0, 8.0, 0.0, 3.0)
    );
    assert_eq!(compiled[card.top_right_radius()], 5.0);
    assert_eq!(
        compiled[follower.radius()],
        RoundedRectRadii::from(8.0)
    );
    compiled.sample(ms(0));
    assert_eq!(compiled[card.radius()], RoundedRectRadii::from(0.0));
    assert_eq!(
        compiled[follower.radius()],
        RoundedRectRadii::from(4.0)
    );
}
