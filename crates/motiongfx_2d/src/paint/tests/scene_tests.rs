struct Baseline(super::Rectangle);
impl
    motiongfx::prelude::SubjectSource<
        super::RectangleId,
        super::Rectangle,
    > for Baseline
{
    fn get_source(
        &self,
        _: super::RectangleId,
    ) -> Option<&super::Rectangle> {
        Some(&self.0)
    }
    fn apply_source<R>(
        &mut self,
        _: super::RectangleId,
        f: impl FnOnce(&mut super::Rectangle) -> R,
    ) -> Option<R> {
        Some(f(&mut self.0))
    }
}

use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn authored_square_matches_direct_motiongfx_at_arbitrary_times() {
    let blue = Color::from_rgb8(88, 196, 221);
    let orange = Color::from_rgb8(255, 134, 47);
    let initial = Rectangle::from_size(Vec2::new(160.0, 160.0))
        .fill(blue)
        .stroke(blue, 4.0);
    let mut scene = Scene::new();
    let square = scene.add(initial.clone());
    let mut authored = scene.compile([
        square.shift(-80.0, 0.0),
        square.fill().to(orange),
        square.scale_by(0.3),
        square.rotate(0.4),
    ]);

    // Independent baseline: the original low-level builder, not the
    // convenience methods under test. Both use the same initial graphics.
    let mut world = Baseline(initial.state().clone());
    let mut registry = Registry::new();
    let mut b = registry.create_builder::<Baseline>();
    let shift = b
        .act(square.id(), path!(Rectangle.transform.position), |p| {
            *p + (-80.0, 0.0)
        })
        .with_ease(smooth)
        .play(s(1));
    let fill = b
        .act(square.id(), path!(Rectangle.fill), move |_| orange)
        .with_ease(smooth)
        .play(s(1));
    let scale = b
        .act(square.id(), path!(Rectangle.transform.scale), |s| {
            s * 0.3
        })
        .with_ease(smooth)
        .play(s(1));
    let rotate = b
        .act(square.id(), path!(Rectangle.transform.rotation), |r| {
            r + 0.4
        })
        .with_ease(smooth)
        .play(s(1));
    let mut timeline =
        b.compile([shift, fill, scale, rotate].ord_chain().compile());
    timeline.bake_actions(&registry, &world);

    assert_eq!(authored.duration(), s(4));
    // Boundaries, eased midpoints, forward jumps and backwards scrubbing.
    for millis in [
        0, 250, 500, 1000, 1500, 2000, 2500, 3000, 3500, 4000, 1200,
        0,
    ] {
        let time = ms(millis);
        authored.sample(time);
        timeline.set_target_time(time);
        timeline.queue_actions();
        timeline.sample_queued_actions(&registry, &mut world);
        let actual = authored.get(square);
        let expected = &world.0;
        assert_eq!(
            actual.transform.position,
            expected.transform.position
        );
        assert_eq!(actual.fill, expected.fill);
        assert_eq!(actual.transform.scale, expected.transform.scale);
        assert_eq!(
            actual.transform.rotation,
            expected.transform.rotation
        );
        assert_eq!(actual.stroke, blue);
        assert_eq!(actual.stroke_width, 4.0);
    }
    authored.sample(s(4));
    let final_square = authored.get(square);
    assert_eq!(
        final_square.transform.position,
        Point::new(-80.0, 0.0)
    );
    assert!((final_square.transform.scale - 0.3).abs() < 1e-6);
    assert!((final_square.transform.rotation - 0.4).abs() < 1e-6);
}

#[test]
fn relative_targets_waits_overrides_and_multiple_objects() {
    let mut scene = Scene::new();
    let left = scene.add(Rectangle::default());
    let right = scene.add(Rectangle::default());
    scene.defaults(s(1), ease::linear);
    let mut animation = scene.compile([
        left.shift(10.0, 0.0).over(ms(200)),
        wait(ms(300)),
        left.shift(5.0, 0.0).over(ms(500)).ease(ease::quad::ease_in),
        all([
            left.scale().to(2.0).over(ms(400)),
            right.scale().to(3.0).over(ms(800)),
        ]),
    ]);
    assert_eq!(animation.duration(), ms(1800));
    animation.sample(ms(400));
    assert_eq!(animation.get(left).transform.position.x, 10.0);
    animation.sample(ms(750));
    assert!(
        (animation.get(left).transform.position.x - 11.25).abs()
            < 1e-6
    );
    animation.sample(ms(1400));
    assert_eq!(animation.get(left).transform.position.x, 15.0);
    assert_eq!(animation.get(right).transform.position, Point::ZERO);
    assert_eq!(animation.get(left).transform.scale, 2.0);
    assert_eq!(animation.get(right).transform.scale, 2.0);
    animation.sample(Duration::ZERO);
    assert_eq!(animation.get(left).transform.position, Point::ZERO);
    assert_eq!(animation.get(right).transform.scale, 1.0);
}

#[test]
fn custom_target_runs_during_baking_not_playback() {
    let mut scene = Scene::new();
    let square = scene.add(Rectangle::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let mut animation =
        scene.compile([square.scale().to_with(move |scale| {
            counter.fetch_add(1, Ordering::Relaxed);
            scale * 2.0
        })]);
    let baked_calls = calls.load(Ordering::Relaxed);
    assert!(baked_calls > 0);
    for time in [ms(0), ms(500), ms(1000), ms(250), ms(0)] {
        animation.sample(time);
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
    let mut animation = scene.compile([
        all([
            shape.position_x().to(30.0),
            shape.shift_y(10.0),
            title.position().to_xy(100.0, 50.0),
        ]),
        shape.shift(5.0, -10.0),
    ]);
    animation.sample(ms(500));
    assert_eq!(
        animation.get(shape).transform.position,
        Point::new(20.0, 25.0)
    );
    assert_eq!(
        animation.get(title).transform.position,
        Point::new(48.5, 27.0)
    );
    animation.sample(ms(1500));
    assert_eq!(
        animation.get(shape).transform.position,
        Point::new(32.5, 25.0)
    );
    assert_eq!(
        animation.get(title).transform.position,
        Point::new(100.0, 50.0)
    );
    animation.sample(ms(0));
    assert_eq!(
        animation.get(shape).transform.position,
        Point::new(10.0, 20.0)
    );
    assert_eq!(
        animation.get(title).transform.position,
        Point::new(-3.0, 4.0)
    );
}

#[test]
fn text_style_animation_and_content_changes_are_seekable() {
    let mut scene = Scene::new();
    let title = scene.add(Text::new("First").font_size(14.0));
    let orange = colors::ORANGE;
    scene.defaults(s(1), ease::linear);
    let mut animation = scene.compile([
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
    assert_eq!(animation.duration(), s(2));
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
        animation.sample(ms(time));
        assert_eq!(animation.get(title).content.as_ref(), content);
    }
    animation.sample(ms(500));
    let text = animation.get(title);
    assert_eq!(text.transform.position.x, 50.0);
    assert_eq!(text.font_size, 21.0);
    assert_eq!(text.opacity, 0.75);
    assert_eq!(text.transform.scale, 1.5);
    assert!((text.transform.rotation - 0.2).abs() < 1e-6);
    animation.sample(s(1));
    for (a, b) in animation
        .get(title)
        .fill
        .components
        .iter()
        .zip(orange.components)
    {
        assert!((a - b).abs() < 1e-6);
    }
}

#[test]
fn mixed_text_and_rectangle_objects_render_in_insertion_order() {
    let mut renderer = Renderer::default();
    let mut scene = Scene::new();
    scene.add(Rectangle::new(10.0, 10.0).fill(colors::RED));
    scene.add(Text::new("A").font_size(7.0));
    scene.add(Rectangle::new(20.0, 20.0).fill(colors::BLUE));
    let animation = scene.compile([wait(s(1))]);
    let mut actual = vello::Scene::new();
    let size = Size::new(100.0, 100.0);
    renderer.render(&animation, &mut actual, size, size, 1.0);

    let mut expected = vello::Scene::new();
    let screen = Affine::translate((50.0, 50.0));
    expected.fill(
        Fill::NonZero,
        screen,
        colors::RED,
        None,
        &Rect::new(-5.0, -5.0, 5.0, 5.0).to_rounded_rect(0.0),
    );
    let prepared = renderer.painter.fonts_mut().layout(
        "A".into(),
        &scenery_text::LayoutStyle {
            size: 7.0,
            ..Default::default()
        },
    );
    for run in &prepared.runs {
        expected
            .draw_glyphs(&run.font)
            .font_size(run.font_size)
            .normalized_coords(&run.normalized_coords)
            .transform(screen)
            .brush(Color::WHITE)
            .draw(
                Fill::NonZero,
                run.glyphs.iter().map(|g| vello::Glyph {
                    id: g.id,
                    x: g.x,
                    y: g.y,
                }),
            );
    }
    expected.fill(
        Fill::NonZero,
        screen,
        colors::BLUE,
        None,
        &Rect::new(-10.0, -10.0, 10.0, 10.0).to_rounded_rect(0.0),
    );
    assert_eq!(
        actual.encoding().draw_data,
        expected.encoding().draw_data
    );
    assert_eq!(
        actual.encoding().path_data,
        expected.encoding().path_data
    );
    assert_eq!(actual.encoding().resources.glyph_runs.len(), 1);
}

#[test]
fn anchored_text_inherits_parent_motion_and_keeps_independent_local_animation()
 {
    let mut renderer = Renderer::default();
    let mut scene = Scene::new();
    let bar =
        scene.add(Rectangle::new(10.0, 20.0).position((10.0, 20.0)));
    let label = scene.add(
        Text::new("A")
            .relative_to(bar)
            .position((0.0, -10.0))
            .font_size(7.0),
    );
    scene.defaults(s(1), ease::linear);
    let mut animation = scene.compile([
        // No animation is registered on the child during this first second.
        all([
            bar.position_x().to(30.0),
            bar.rotation().to(std::f64::consts::FRAC_PI_2),
            bar.scale().to(2.0),
        ]),
        label.position_x().to(5.0),
    ]);
    let mut rendered = vello::Scene::new();
    for (time, expected) in [
        (0, Point::new(10.0, -10.0)),
        (1000, Point::new(50.0, -20.0)),
        (1500, Point::new(50.0, -25.0)),
        (2000, Point::new(50.0, -30.0)),
        (0, Point::new(10.0, -10.0)),
    ] {
        animation.sample(ms(time));
        let text = animation.get(label);
        let anchor = animation.model().text_parent_transform(text)
            * Point::new(
                text.transform.position.x,
                -text.transform.position.y,
            );
        assert!(anchor.distance(expected) < 1e-6);
        assert_eq!(text.transform.position.y, -10.0);
        rendered.reset();
        renderer.render(
            &animation,
            &mut rendered,
            Size::new(100.0, 100.0),
            Size::new(100.0, 100.0),
            1.0,
        );
        assert_eq!(rendered.encoding().resources.glyph_runs.len(), 1);
        assert_eq!(
            renderer.painter.text_layouts[label.id().index()]
                .fonts
                .builds(),
            1
        );
    }
}
