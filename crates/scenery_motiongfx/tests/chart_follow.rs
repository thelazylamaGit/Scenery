use std::sync::Arc;

use motiongfx::prelude::{ease, ms};
use scenery_chart::Curve;
use scenery_motiongfx::canvas::{ChartAxis, Plot, prelude::*};

fn x(
    domain: std::ops::Range<f64>,
) -> ChartAxis<scenery_chart::Linear> {
    ChartAxis::linear().domain(domain)
}

/// A y axis that starts at zero and pads a tenth above the data.
fn from_zero() -> ChartAxis<scenery_chart::Linear> {
    ChartAxis::linear().include(0.0).padding(0.1)
}

fn data() -> [Point; 5] {
    [
        (0.0, 2.0),
        (25.0, 12.0),
        (50.0, 50.0),
        (75.0, 8.0),
        (100.0, 5.0),
    ]
    .map(Point::from)
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "{actual} != {expected}"
    );
}

#[test]
fn easing_drives_the_complete_traversal_and_the_sampled_tip() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(data())
            .x(x(0.0..25.0))
            .y(ChartAxis::linear().domain(0.0..60.0))
            .reveal(0.0),
    );
    let head = chart.series[0].point_at(chart.reveal());
    let tip = scene.add_to(
        chart.root,
        Circle::new(3.0).position(computed(
            (&head, chart.plot()),
            |(point, plot)| plot.point(point.x, point.y),
        )),
    );
    let mut compiled = scene.compile([chart
        .follow()
        .to(100.0)
        .over(ms(1000))
        .ease(ease::cubic::ease_in_out)]);
    compiled.sample(ms(250));
    close(compiled[chart.reveal()], 6.25);
    assert_eq!(compiled[chart.view().x_domain()], 0.0..25.0);
    compiled.sample(ms(500));
    close(compiled[chart.reveal()], 50.0);
    assert_eq!(compiled[chart.view().x_domain()], 25.0..50.0);
    assert_eq!(compiled[chart.view().y_domain()], 0.0..60.0);
    let expected = compiled[tip.position()];
    compiled.sample(ms(1000));
    assert_eq!(compiled[chart.view().x_domain()], 75.0..100.0);
    compiled.sample(ms(500));
    assert_eq!(compiled[tip.position()], expected);
}

#[test]
fn partial_starts_resume_then_handoff_to_zoom_and_reproduce_shuffled_seeks()
 {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(data())
            .x(x(0.0..25.0))
            .y(from_zero())
            .reveal(10.0)
            .fit_y(),
    );
    let mut compiled = scene.compile([
        chart
            .follow()
            .fit_y()
            .to(50.0)
            .over(ms(1000))
            .ease(ease::linear),
        wait(ms(200)),
        chart
            .follow()
            .fit_y()
            .to(100.0)
            .over(ms(1000))
            .ease(ease::linear),
        wait(ms(200)),
        chart
            .zoom()
            .fit_y()
            .to(20.0..40.0)
            .over(ms(1000))
            .ease(ease::linear),
        wait(ms(200)),
        all([
            chart.view().x_domain().to(0.0..100.0),
            chart.view().y_domain().to(0.0..60.0),
        ])
        .over(ms(1000)),
    ]);
    let times = [0, 500, 1100, 1700, 2300, 2900, 3500, 4600];
    let snapshots = times.map(|time| {
        compiled.sample(ms(time));
        (
            compiled[chart.reveal()],
            compiled[chart.view().x_domain()].clone(),
            compiled[chart.view().y_domain()].clone(),
            compiled.model()[chart.series[0].line.id()]
                .geometry
                .clone(),
        )
    });
    for index in [7, 6, 5, 4, 3, 2, 1, 0, 4, 2, 7, 1, 6, 3] {
        compiled.sample(ms(times[index]));
        let expected = &snapshots[index];
        assert_eq!(compiled[chart.reveal()], expected.0);
        assert_eq!(compiled[chart.view().x_domain()], expected.1);
        assert_eq!(compiled[chart.view().y_domain()], expected.2);
        assert_eq!(
            compiled.model()[chart.series[0].line.id()].geometry,
            expected.3
        );
    }
}

#[test]
fn explicit_reverse_follows_the_left_edge_and_back_retraces_the_original_path()
 {
    let mut scene = Scene::new();
    let chart = scene
        .add(LineChart::new(data()).x(x(75.0..100.0)).reveal(100.0));
    let mut compiled = scene.compile([chart
        .follow()
        .to(0.0)
        .over(ms(1000))
        .ease(ease::linear)
        .back()
        .over(ms(1000))
        .ease(ease::linear)]);
    for (time, expected) in [
        (250, 75.0..100.0),
        (500, 50.0..75.0),
        (1000, 0.0..25.0),
        (1500, 50.0..75.0),
        (2000, 75.0..100.0),
    ] {
        compiled.sample(ms(time));
        assert_eq!(compiled[chart.view().x_domain()], expected);
    }
    close(compiled[chart.reveal()], 100.0);
}

#[test]
fn anchors_are_visual_positions_on_nonlinear_scales_too() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(
            [(1.0, 2.0), (10.0, 8.0), (100.0, 4.0)].map(Point::from),
        )
        .x(ChartAxis::log().domain(1.0..100.0))
        .reveal(10.0),
    );
    let tip = scene.add(Circle::new(1.0).position(
        chart.plot().map(move |plot| plot.point(55.0, 0.0)),
    ));
    let mut compiled = scene.compile([chart
        .follow()
        .anchor(0.5)
        .to(100.0)
        .over(ms(1000))
        .ease(ease::linear)]);
    compiled.sample(ms(500));
    close(compiled[chart.reveal()], 55.0);
    close(compiled[chart.view().x_domain()].start, 5.5);
    close(compiled[chart.view().x_domain()].end, 550.0);
    close(compiled[tip.position()].x, 0.0);
}

#[test]
fn fitting_uses_all_series_and_does_not_anticipate_unrevealed_peaks()
{
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new([
            LineSeries::new(data()),
            LineSeries::from(
                [(0.0, 3.0), (100.0, 40.0)].map(Point::from),
            ),
        ])
        .x(x(0.0..25.0))
        .y(from_zero().domain(0.0..3.3))
        .reveal(0.0),
    );
    let mut compiled = scene.compile([chart
        .follow()
        .fit_y()
        .to(100.0)
        .over(ms(1000))
        .ease(ease::linear)]);
    for (time, ceiling) in [
        (0, 3.3),
        (250, 13.475),
        (500, 55.0),
        (750, 55.0),
        (1000, 55.0),
    ] {
        compiled.sample(ms(time));
        close(compiled[chart.view().y_domain()].end, ceiling);
    }
    compiled.sample(ms(250));
    close(compiled[chart.view().y_domain()].end, 13.475);
}

#[test]
fn interruption_captures_the_actual_reveal_and_view() {
    let mut scene = Scene::new();
    let chart =
        scene.add(LineChart::new(data()).x(x(0.0..25.0)).reveal(0.0));
    let mut compiled = scene.compile([all([
        chart.follow().to(100.0).over(ms(1000)).ease(ease::linear),
        chart
            .follow()
            .to(0.0)
            .over(ms(500))
            .ease(ease::linear)
            .delay(ms(500))
            .interrupt(),
    ])]);
    for (time, cursor, domain) in [
        (500, 50.0, 25.0..50.0),
        (750, 25.0, 25.0..50.0),
        (1000, 0.0, 0.0..25.0),
        (750, 25.0, 25.0..50.0),
    ] {
        compiled.sample(ms(time));
        close(compiled[chart.reveal()], cursor);
        assert_eq!(compiled[chart.view().x_domain()], domain);
    }
}

#[test]
fn mismatched_anchor_is_a_compile_error_instead_of_a_jump() {
    let mut scene = Scene::new();
    let chart =
        scene.add(LineChart::new(data()).x(x(0.0..25.0)).reveal(0.0));
    let action = chart.follow().anchor(0.5).to(100.0);
    let error = scene.try_compile([action]).unwrap_err();
    assert!(
        error.to_string().contains("align the starting x domain")
    );
}

#[test]
fn fitting_starts_continuously_from_a_different_y_domain() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(data())
            .x(x(0.0..25.0))
            .y(from_zero().domain(1.0..100.0))
            .reveal(0.0),
    );
    let mut compiled = scene.compile([chart
        .follow()
        .fit_y()
        .to(100.0)
        .over(ms(1000))
        .ease(ease::linear)]);
    compiled.sample(std::time::Duration::from_nanos(1));
    close(compiled[chart.view().y_domain()].start, 1.0);
    assert!(
        (compiled[chart.view().y_domain()].end - 100.0).abs() < 1e-3
    );
    compiled.sample(ms(1000));
    close(compiled[chart.view().y_domain()].start, 0.0);
    close(compiled[chart.view().y_domain()].end, 55.0);
}

#[test]
fn follow_reports_competing_reveal_bindings_and_invalid_scale_coordinates()
 {
    let mut scene = Scene::new();
    let cursor = signal(0.0);
    let chart = scene
        .add(LineChart::new(data()).x(x(0.0..25.0)).reveal(&cursor));
    assert!(scene.try_compile([chart.follow().to(100.0)]).is_err());

    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new([(1.0, 2.0), (10.0, 8.0)].map(Point::from))
            .x(ChartAxis::log().domain(1.0..10.0))
            .reveal(1.0),
    );
    let error =
        scene.try_compile([chart.follow().to(0.0)]).unwrap_err();
    assert!(error.to_string().contains("valid on the x scale"));
}

#[test]
fn views_stay_continuous_across_zooms_direct_changes_and_returns() {
    let mut scene = Scene::new();
    let chart =
        scene.add(LineChart::new(data()).y(from_zero()).fit_y());
    let mut compiled = scene.compile([chain([
        chart.zoom().fit_y().to(20.0..40.0).over(ms(500)),
        chart.view().x_domain().to(30.0..50.0).over(ms(500)),
        chart
            .zoom()
            .fit_y()
            .to(0.0..100.0)
            .over(ms(500))
            .back()
            .over(ms(500)),
    ])]);
    let mut previous: Option<(
        std::ops::Range<f64>,
        std::ops::Range<f64>,
    )> = None;
    for time in 0..=2000 {
        compiled.sample(ms(time));
        let x = compiled[chart.view().x_domain()].clone();
        let y = compiled[chart.view().y_domain()].clone();
        if let Some((px, py)) = &previous {
            let jump = [x.start - px.start, x.end - px.end]
                .into_iter()
                .chain([y.start - py.start, y.end - py.end])
                .fold(0.0_f64, |most, step| most.max(step.abs()));
            assert!(
                jump < 2.0,
                "at {time} ms: {px:?} {py:?} -> {x:?} {y:?}"
            );
        }
        previous = Some((x, y));
    }
}

#[test]
fn the_reveal_can_move_while_a_fitted_zoom_runs() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(data()).y(from_zero()).fit_y().reveal(0.0),
    );
    let mut compiled = scene.compile([all([
        chart.reveal().to(100.0),
        chart.zoom().fit_y().to(20.0..40.0),
    ])
    .over(ms(1000))
    .ease(ease::linear)]);
    compiled.sample(ms(500));
    close(compiled[chart.reveal()], 50.0);
    compiled.sample(ms(1000));
    assert_eq!(compiled[chart.view().x_domain()], 20.0..40.0);
}

#[test]
fn a_sprung_follow_settles_without_overshooting_its_data() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(data())
            .x(x(0.0..25.0))
            .y(from_zero())
            .reveal(0.0),
    );
    let spring: scenery_motiongfx::Spring =
        scenery_motiongfx::Spring::timed(ms(800)).bounce(0.5).into();
    let mut compiled = scene.compile([chart
        .follow()
        .fit_y()
        .to(100.0)
        .spring(spring)]);
    for time in (0..=800).step_by(10) {
        compiled.sample(ms(time));
        assert!(compiled[chart.reveal()] <= 100.0);
    }
    assert_eq!(compiled[chart.view().x_domain()], 75.0..100.0);
}

/// A line's geometry is an input like any other: setting it again replaces
/// the plot it followed.
#[test]
fn a_followed_lines_geometry_can_be_replaced() {
    let drawn = |width: f64| {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((width, 0.0));
        Arc::new(path)
    };
    let plot = || {
        let scale =
            || scenery_chart::Linear::new((0.0, 1.0), (0.0, 100.0));
        Plot::follow::<scenery_2d::World>(
            signal(1.0).map(move |_| Plot::new(scale(), scale())),
        )
        .line([Point::ZERO, Point::new(1.0, 1.0)], Curve::Linear)
    };
    let width = signal(7.0);
    let mut scene = Scene::new();
    let fixed = scene.add(plot().geometry(drawn(5.0)));
    let bound = scene.add(plot().geometry(width.map(drawn)));
    let mut compiled = scene.compile([]);
    compiled.sample(ms(0));
    for (line, width) in [(fixed, 5.0), (bound, 7.0)] {
        assert_eq!(compiled[line.geometry()], drawn(width));
    }
}
