use motiongfx::prelude::{ease, ms};
use scenery_chart::Series;
use scenery_motiongfx::canvas::{
    ChartAxis, ChartView, FitY, Legend, LegendEntry, LineChart,
    LineSeries, Ticks, prelude::*,
};

/// A y axis that starts at zero and pads `padding` above the data.
fn from_zero(padding: f64) -> ChartAxis<scenery_chart::Linear> {
    ChartAxis::linear().include(0.0).padding(padding)
}

fn observations() -> [Point; 5] {
    [
        (0.0, 2.0),
        (25.0, 12.0),
        (50.0, 50.0),
        (75.0, 8.0),
        (100.0, 5.0),
    ]
    .map(Point::from)
}

#[test]
fn reveal_and_view_are_independent_and_share_one_clipped_data_layer()
{
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(
            LineSeries::new(observations())
                .fill(Color::WHITE)
                .baseline(0.0),
        )
        .size((800.0, 400.0))
        .x(ChartAxis::linear().domain(0.0..100.0))
        .y(ChartAxis::linear().domain(0.0..60.0)),
    );
    let line = chart.series[0].line;
    let area = chart.series[0].area.unwrap();
    let layer = scene.model().parent(line).unwrap();
    assert_eq!(scene.model().parent(area), Some(layer));
    assert_eq!(scene.model().parent(layer), Some(chart.root.into()));
    let mut compiled = scene.compile([
        chart.reveal().set(0.0),
        chart.reveal().to(50.0).over(ms(1000)).ease(ease::linear),
        chart
            .view()
            .x_domain()
            .to(25.0..75.0)
            .over(ms(1000))
            .ease(ease::linear),
    ]);
    compiled.sample(ms(500));
    assert_eq!(compiled[chart.reveal()], 25.0);
    assert_eq!(compiled[chart.view().x_domain()], (0.0..100.0));
    assert_eq!(compiled.model().clip(layer).unwrap().rect.x1, -200.0);
    compiled.sample(ms(2000));
    assert_eq!(compiled[chart.reveal()], 50.0);
    assert_eq!(compiled.model().clip(layer).unwrap().rect.x1, 0.0);
    assert_eq!(compiled.model()[area.id()].stroke_width, 0.0);
}

#[test]
fn tips_follow_the_reveal_and_leave_with_the_line_as_the_view_moves()
{
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(
            LineSeries::new(observations())
                .stroke(Color::WHITE, 2.0)
                .start_tip(Tip::circle(4.0))
                .end_tip(Tip::circle(4.0)),
        )
        .size((800.0, 400.0))
        .x(ChartAxis::linear().domain(0.0..100.0))
        .y(ChartAxis::linear().domain(0.0..60.0)),
    );
    let [start, end] = chart.series[0].tips.map(|tip| tip.unwrap());
    let line = chart.series[0].line;
    // The line and its tips share one group, so one clip.
    let group = scene.model().parent(end).unwrap();
    assert_eq!(scene.model().parent(start), Some(group));
    assert_eq!(scene.model().parent(line), Some(group));
    let mut compiled = scene.compile([
        chart.reveal().set(0.0),
        chart.reveal().to(50.0).over(ms(1000)).ease(ease::linear),
        chart
            .view()
            .x_domain()
            .to(0.0..25.0)
            .over(ms(1000))
            .ease(ease::linear),
    ]);
    let position = |compiled: &CompiledScene, id| {
        compiled.model().transform(id).unwrap().position
    };
    let clip = |compiled: &CompiledScene| {
        compiled.model().clip(group).unwrap().rect
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    // Halfway through the reveal, the end tip is on the line at x = 25
    // (y = 12), and the line stops there.
    compiled.sample(ms(500));
    let tip = position(&compiled, end);
    assert!(near(tip.x, -200.0) && near(tip.y, -120.0));
    let tip = position(&compiled, start);
    assert!(
        near(tip.x, -400.0)
            && near(tip.y, -200.0 + 2.0 / 60.0 * 400.0)
    );
    let drawn = kurbo::Shape::bounding_box(
        &*compiled.model()[line.id()].geometry,
    );
    assert!(near(drawn.x1, -200.0));
    // The start tip is centred on the left edge, so the clip leaves room
    // for all of it: its radius and half the line. The end tip is well
    // inside, so the right edge is the plot's.
    let rect = clip(&compiled);
    assert!(near(rect.x0, -405.0) && near(rect.x1, 400.0));
    assert!(near(rect.y0, -200.0) && near(rect.y1, 200.0));
    // Zoomed in on 0..25, the end (x = 50) is a plot width past the
    // right edge, so no room is left for it there.
    compiled.sample(ms(2000));
    assert!(near(position(&compiled, end).x, 1200.0));
    assert!(near(clip(&compiled).x1, 400.0));
}

#[test]
fn a_tip_leaving_the_plot_shrinks_out_with_its_line() {
    let mut scene = Scene::new();
    // x = 50 lands 2 units past the right edge.
    let chart = scene.add(
        LineChart::new(
            LineSeries::new(observations())
                .stroke(Color::WHITE, 2.0)
                .end_tip(Tip::circle(4.0)),
        )
        .size((800.0, 400.0))
        .x(ChartAxis::linear().domain(0.0..49.875))
        .y(ChartAxis::linear().domain(0.0..60.0))
        .reveal(50.0),
    );
    let end = chart.series[0].tips[1].unwrap();
    let group = scene.model().parent(end).unwrap();
    let mut compiled = scene.compile([]);
    compiled.sample(ms(0));
    let tip = compiled.model().transform(end).unwrap().position;
    let past = -400.0 + 50.0 / 49.875 * 800.0 - 400.0;
    assert!((tip.x - (400.0 + past)).abs() < 1e-6);
    // Five units of reach, less the two its centre is past the edge.
    let rect = compiled.model().clip(group).unwrap().rect;
    assert!((rect.x1 - (400.0 + 5.0 - past)).abs() < 1e-6);
}

#[test]
fn an_animated_tip_keeps_its_place_on_the_line_and_its_room_in_the_clip()
 {
    let mut scene = Scene::new();
    // x = 50 lands 2 units past the right edge, as above.
    let chart = scene.add(
        LineChart::new(
            LineSeries::new(observations())
                .stroke(Color::WHITE, 2.0)
                .end_tip(Tip::circle(4.0)),
        )
        .size((800.0, 400.0))
        .x(ChartAxis::linear().domain(0.0..49.875))
        .y(ChartAxis::linear().domain(0.0..60.0))
        .reveal(50.0),
    );
    let tip = chart.series[0].tips[1].unwrap();
    let group = scene.model().parent(tip).unwrap();
    // A ring under the tip, for a ripple.
    let ring = scene.add_to(
        tip,
        Circle::new(4.0)
            .stroke(Color::WHITE, 1.0)
            .position((3.0, 0.0)),
    );
    let mut compiled = scene.compile([
        all([tip.scale().to(2.0), tip.opacity().to(0.5)])
            .over(ms(1000))
            .ease(ease::linear),
        all([ring.scale().to(3.0), ring.opacity().to(0.0)])
            .over(ms(1000))
            .ease(ease::linear),
    ]);
    let past = -400.0 + 50.0 / 49.875 * 800.0 - 400.0;
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    for (time, scale) in [(1000, 2.0), (500, 1.5), (0, 1.0)] {
        compiled.sample(ms(time));
        // The chart still places the tip; the timeline sizes and fades it.
        let transform = *compiled.model().transform(tip).unwrap();
        assert!(near(transform.position.x, 400.0 + past));
        assert!(near(transform.scale, scale), "at {time} ms");
        // Its room past the edge grows with it: five units of reach at
        // scale 1, less the two its centre is past the edge.
        let rect = compiled.model().clip(group).unwrap().rect;
        assert!(
            near(rect.x1, 400.0 + 5.0 * scale - past),
            "at {time} ms: {rect:?}"
        );
    }
    compiled.sample(ms(1000));
    assert_eq!(compiled.model().opacity(tip), Some(&0.5));
    // The ring is the tip's child, so it moves, turns and scales with it,
    // and animates on its own.
    assert_eq!(compiled.model().parent(ring), Some(tip.id()));
    let on_canvas =
        |id| compiled.model().world_transform(id).unwrap();
    let expected = on_canvas(tip.id())
        * kurbo::Affine::translate((3.0, 0.0))
        * kurbo::Affine::scale(compiled[ring.scale()]);
    let actual = on_canvas(ring.id().into());
    for (a, b) in
        actual.as_coeffs().into_iter().zip(expected.as_coeffs())
    {
        assert!(near(a, b), "{actual:?} vs {expected:?}");
    }
    compiled.sample(ms(2000));
    assert_eq!(compiled[ring.scale()], 3.0);
    assert_eq!(compiled[ring.opacity()], 0.0);
}

#[test]
fn zoom_bakes_after_direct_view_animation_and_reproduces_backward_seeks()
 {
    let mut scene = Scene::new();
    let chart = scene.add(LineChart::new(observations()));
    let mut compiled = scene.compile([
        all([
            chart.view().x_domain().to(20.0..80.0),
            chart.view().y_domain().to(0.0..75.0),
        ])
        .over(ms(1000))
        .ease(ease::linear),
        chart
            .zoom()
            .to(40.0..60.0)
            .over(ms(1000))
            .ease(ease::linear),
        chart
            .zoom()
            .to(chart.full_range())
            .over(ms(1000))
            .ease(ease::linear),
    ]);
    compiled.sample(ms(1000));
    assert_eq!(compiled[chart.view().x_domain()], (20.0..80.0));
    compiled.sample(ms(1500));
    let middle = compiled[chart.view().x_domain()].clone();
    assert!(
        (middle.end - middle.start) > 20.0
            && (middle.end - middle.start) < 60.0
    );
    assert_eq!(compiled[chart.view().y_domain()], (0.0..75.0));
    let geometry =
        compiled.model()[chart.series[0].line.id()].geometry.clone();
    let count = compiled.model().len();
    compiled.sample(ms(3000));
    assert_eq!(compiled[chart.view().x_domain()], chart.full_range());
    compiled.sample(ms(1500));
    assert_eq!(compiled[chart.view().x_domain()], middle);
    assert_eq!(
        compiled.model()[chart.series[0].line.id()].geometry,
        geometry
    );
    assert_eq!(
        compiled.model().len(),
        count,
        "seeking must not spawn ticks or marks"
    );
}

#[test]
fn an_arriving_fit_covers_data_that_stays_or_arrives_and_never_jumps()
{
    let points = observations();
    let mut scene = Scene::new();
    let chart =
        scene.add(LineChart::new(points).y(from_zero(0.13)).fit_y());
    let mut compiled = scene.compile([
        chart
            .zoom()
            .fit_y_to(FitY::Arriving)
            .to(0.0..25.0)
            .over(ms(1000))
            .ease(ease::linear),
        // A pan past the peak at 50; the data at 0..25 is leaving.
        chart
            .zoom()
            .fit_y_to(FitY::Arriving)
            .to(75.0..100.0)
            .over(ms(1000))
            .ease(ease::linear),
        chart.view().y_domain().to(0.0..100.0).over(ms(1000)),
        chart
            .zoom()
            .fit_y_to(FitY::Arriving)
            .to(25.0..50.0)
            .over(ms(1000))
            .ease(ease::linear),
    ]);
    for tick in 100..=200 {
        compiled.sample(ms(tick * 10));
        let x = compiled[chart.view().x_domain()].clone();
        let y = compiled[chart.view().y_domain()].clone();
        let staying = x.start.max(25.0);
        if let Some((_, maximum)) =
            Series::new(&points).extent((staying, x.end))
        {
            assert!(
                y.end + 1e-8 >= maximum,
                "data escaped the fitted view at {tick}"
            );
        }
    }
    compiled.sample(ms(3000));
    assert_eq!(compiled[chart.view().y_domain()], (0.0..100.0));
    compiled.sample(ms(3001));
    assert!(
        (compiled[chart.view().y_domain()].end - 100.0).abs() < 1.0
    );
}

#[test]
fn an_arriving_fit_brings_y_down_with_x() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(observations()).y(from_zero(0.1)).fit_y(),
    );
    let mut compiled = scene.compile([chart
        .zoom()
        .fit_y_to(FitY::Arriving)
        .to(0.0..25.0)
        .over(ms(1000))
        .ease(ease::linear)]);
    compiled.sample(ms(0));
    let top = compiled[chart.view().y_domain()].end;
    let mut previous = top;
    // The peak at 50 is on its way out, so it doesn't hold y up until
    // it has gone: y falls from the start, every frame.
    for time in (50..=1000).step_by(50) {
        compiled.sample(ms(time));
        let end = compiled[chart.view().y_domain()].end;
        assert!(end < previous, "y rose or stalled at {time} ms");
        previous = end;
    }
    compiled.sample(ms(500));
    assert!(compiled[chart.view().y_domain()].end < top * 0.7);
}

#[test]
fn a_fit_in_view_keeps_all_data_in_view_and_arriving_comes_down_sooner()
 {
    let points = observations();
    let tops = [FitY::InView, FitY::Arriving].map(|mode| {
        let mut scene = Scene::new();
        let chart = scene
            .add(LineChart::new(points).y(from_zero(0.1)).fit_y());
        let mut compiled = scene.compile([chart
            .zoom()
            .fit_y_to(mode)
            .to(0.0..25.0)
            .over(ms(1000))
            .ease(ease::linear)]);
        for time in 0..=100 {
            compiled.sample(ms(time * 10));
            let x = compiled[chart.view().x_domain()].clone();
            let y = compiled[chart.view().y_domain()].clone();
            let (_, maximum) = Series::new(&points)
                .extent((x.start, x.end))
                .unwrap();
            if mode == FitY::InView {
                assert!(
                    y.end + 1e-8 >= maximum,
                    "clipped at {time}0 ms"
                );
            }
        }
        compiled.sample(ms(500));
        compiled[chart.view().y_domain()].end
    });
    assert!(
        tops[1] < tops[0],
        "letting leaving data go brings y down sooner"
    );
}

#[test]
fn a_fitted_zoom_out_never_clips_data_coming_into_view() {
    let points = observations();
    for mode in [FitY::InView, FitY::Arriving] {
        let mut scene = Scene::new();
        let chart = scene.add(
            LineChart::new(points)
                .x(ChartAxis::linear().domain(0.0..25.0))
                .y(from_zero(0.1))
                .fit_y(),
        );
        let mut compiled = scene.compile([chart
            .zoom()
            .fit_y_to(mode)
            .to(0.0..100.0)
            .over(ms(1000))
            .ease(ease::linear)]);
        for time in 0..=100 {
            compiled.sample(ms(time * 10));
            let x = compiled[chart.view().x_domain()].clone();
            let y = compiled[chart.view().y_domain()].clone();
            let (_, maximum) = Series::new(&points)
                .extent((x.start, x.end))
                .unwrap();
            assert!(y.end + 1e-8 >= maximum, "clipped at {time}0 ms");
        }
    }
}

#[test]
fn a_target_fit_zooms_y_in_step_with_x() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(observations()).y(from_zero(0.1)).fit_y(),
    );
    let mut compiled = scene.compile([
        chart
            .zoom()
            .fit_y_to(FitY::Target)
            .to(0.0..25.0)
            .over(ms(1000))
            .ease(ease::linear),
        chart
            .zoom()
            .smooth()
            .fit_y_to(FitY::Target)
            .to(75.0..100.0)
            .over(ms(1000))
            .ease(ease::linear),
    ]);
    let width =
        |range: &std::ops::Range<f64>| range.end - range.start;
    let mut view = |time| {
        compiled.sample(ms(time));
        (
            compiled[chart.view().x_domain()].clone(),
            compiled[chart.view().y_domain()].clone(),
        )
    };
    let (x0, y0) = view(0);
    let (x1, y1) = view(1000);
    // Direct: y's height changes by a fixed power of x's width throughout.
    let power = (width(&y1) / width(&y0)).ln()
        / (width(&x1) / width(&x0)).ln();
    for time in (100..1000).step_by(100) {
        let (x, y) = view(time);
        let expected =
            width(&y0) * (width(&x) / width(&x0)).powf(power);
        assert!(
            (width(&y) - expected).abs() < 1e-6 * expected,
            "y fell out of step with x at {time} ms"
        );
    }
    // Smooth: a pan between views of the same width pulls y back with x.
    let (x, y) = view(1500);
    assert!(width(&x) > width(&x1) && width(&y) > width(&y1));
    assert_eq!(view(2000).0, 75.0..100.0);
}

#[test]
fn multi_series_fitting_and_legends_share_names_but_not_identity() {
    let first = [Point::new(0.0, 2.0), Point::new(10.0, 3.0)];
    let second = [Point::new(2.0, 8.0), Point::new(20.0, 6.0)];
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new([
            LineSeries::new(first)
                .name("Same name")
                .stroke(Color::WHITE, 3.0),
            LineSeries::new(second)
                .name("Same name")
                .stroke(Color::BLACK, 2.0),
        ])
        .y(from_zero(0.1))
        .fit_y()
        .legend(
            Legend::new().labels(&TextStyle::new().font_size(23.0)),
        ),
    );
    assert_ne!(chart.series[0].line, chart.series[1].line);
    assert_eq!(chart.full_range(), (0.0..20.0));
    let legend = chart.legend.as_ref().unwrap();
    assert_eq!(legend.entries.len(), 2);
    assert_eq!(
        scene.model()[legend.entries[0].label.id()].layout.size,
        23.0
    );
    assert_eq!(
        scene.model()[legend.entries[1].sample.id()].stroke_color,
        Color::BLACK
    );
    let mut compiled = scene.compile([chart
        .zoom()
        .fit_y()
        .to(5.0..15.0)
        .over(ms(1000))]);
    compiled.sample(ms(1000));
    assert!(compiled[chart.view().y_domain()].end >= 8.0);
}

#[test]
fn custom_component_and_manual_legend_use_only_public_api() {
    let mut scene = Scene::new();
    let component = component(Group::new(), |scene, root| {
        let chart = scene.add(
            LineChart::new(observations()).position((20.0, 10.0)),
        );
        let legend =
            scene.add(Legend::new().entries([LegendEntry::line(
                "Custom wording",
                Color::BLACK,
                4.0,
            )]));
        (root, chart, legend)
    });
    let (root, chart, legend) = scene.add(component);
    assert_eq!(scene.model().parent(chart.root), Some(root.into()));
    assert_eq!(scene.model().parent(legend.root), Some(root.into()));
    let mut compiled = scene.compile([legend.entries[0]
        .sample
        .opacity()
        .to(0.25)
        .over(ms(1000))]);
    compiled.sample(ms(1000));
    assert_eq!(compiled[legend.entries[0].sample.opacity()], 0.25);
}

#[test]
fn source_driven_domains_reject_competing_timeline_writers() {
    let domain = signal(0.0..100.0);
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(observations())
            .x(ChartAxis::linear().domain(&domain)),
    );
    assert!(
        scene.try_compile([chart.zoom().to(20.0..40.0)]).is_err()
    );
}

#[test]
fn zoom_and_direct_domain_animation_report_overlap() {
    let mut scene = Scene::new();
    let chart = scene.add(LineChart::new(observations()));
    assert!(
        scene
            .try_compile([all([
                chart.zoom().to(20.0..40.0),
                chart.view().x_domain().to(30.0..60.0),
            ])])
            .is_err()
    );
}

#[test]
fn log_and_power_scales_work_without_a_chart_specific_registry() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new([
            Point::new(1.0, 1.0),
            Point::new(100.0, 100.0),
        ])
        .x(ChartAxis::log())
        .y(ChartAxis::pow(2.0)),
    );
    let mut compiled =
        scene.compile([chart.view().y_domain().to(1.0..400.0)]);
    compiled.sample(ms(1000));
    assert!(
        !compiled.model()[chart.series[0].line.id()]
            .geometry
            .elements()
            .is_empty()
    );
}

#[cfg(feature = "time")]
#[test]
fn calendar_ranges_are_plain_domains_used_by_the_same_view_controls()
{
    use scenery_motiongfx::canvas::{date, dates};
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new([
            Point::new(date("2006-01-01"), 2.0),
            Point::new(date("2010-01-01"), 20.0),
        ])
        .x(ChartAxis::time()),
    );
    let mut compiled = scene.compile([
        chart.reveal().set(date("2007-01-01")),
        chart
            .zoom()
            .to(dates("2007-01-01", "2009-01-01"))
            .over(ms(1000)),
    ]);
    compiled.sample(ms(1000));
    assert_eq!(
        compiled[chart.view().x_domain()],
        dates("2007-01-01", "2009-01-01")
    );
    assert_eq!(compiled[chart.reveal()], date("2007-01-01"));
}

#[cfg(feature = "time")]
#[test]
fn time_axes_keep_calendar_steps_and_end_on_them() {
    use scenery_chart::Interval;
    use scenery_motiongfx::canvas::{date, dates};
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new([
            Point::new(date("2006-03-01"), 2.0),
            Point::new(date("2010-07-01"), 20.0),
        ])
        .x(ChartAxis::time()
            .ticks(Ticks::every(Interval::years(2)))
            .end_on_ticks()),
    );
    let mut compiled = scene.compile([chart
        .zoom()
        .to(dates("2007-01-01", "2009-01-01"))
        .over(ms(1000))]);
    assert_eq!(
        compiled[chart.view().x_domain()],
        dates("2006-01-01", "2012-01-01")
    );
    compiled.sample(ms(1000));
    assert_eq!(
        compiled[chart.view().x_domain()],
        dates("2007-01-01", "2009-01-01")
    );
}

#[test]
fn unfitted_zoom_can_run_alongside_an_independent_y_animation() {
    let mut scene = Scene::new();
    let chart = scene.add(LineChart::new(observations()));
    let mut compiled = scene.compile([all([
        chart.zoom().to(20.0..40.0),
        chart.view().y_domain().to(0.0..100.0),
    ])
    .over(ms(1000))]);
    compiled.sample(ms(1000));
    assert_eq!(compiled[chart.view().x_domain()], (20.0..40.0));
    assert_eq!(compiled[chart.view().y_domain()], (0.0..100.0));
}

#[test]
fn shared_range_source_links_views_and_a_scalar_drives_reveal() {
    let domain = signal(0.0..100.0);
    let cursor = signal(0.0);
    let visible = cursor.map(|x| x..(x + 50.0));
    let mut scene = Scene::new();
    let first = scene.add(
        LineChart::new(observations())
            .x(ChartAxis::linear().domain(&domain)),
    );
    let second = scene.add(
        LineChart::new(observations())
            .x(ChartAxis::linear().domain(&domain)),
    );
    let tracking = scene.add(
        LineChart::new(observations())
            .x(ChartAxis::linear().domain(&visible))
            .reveal(&cursor),
    );
    let mut compiled = scene.compile([all([
        domain.to(20.0..60.0),
        cursor.to(50.0),
    ])
    .over(ms(1000))]);
    compiled.sample(ms(1000));
    assert_eq!(
        compiled[first.view().x_domain()],
        compiled[second.view().x_domain()]
    );
    assert_eq!(compiled[tracking.view().x_domain()], (50.0..100.0));
    assert_eq!(compiled[tracking.reveal()], 50.0);
}

#[test]
fn generated_legend_tracks_series_styling_and_explicit_entries_replace_it()
 {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(LineSeries::new(observations()).name("Price"))
            .legend(Legend::new()),
    );
    let row = chart.legend.as_ref().unwrap().entries[0];
    let manual = scene.add(
        LineChart::new(
            LineSeries::new(observations()).name("Unused"),
        )
        .legend(Legend::new().entries([LegendEntry::line(
            "Editorial name",
            Color::BLACK,
            5.0,
        )])),
    );
    assert_eq!(manual.legend.as_ref().unwrap().entries.len(), 1);
    assert_eq!(
        scene.model()
            [manual.legend.as_ref().unwrap().entries[0].label.id()]
        .content
        .as_ref(),
        "Editorial name"
    );
    let mut compiled = scene.compile([chart.series[0]
        .line
        .stroke_width()
        .to(7.0)
        .over(ms(1000))]);
    compiled.sample(ms(1000));
    assert_eq!(compiled[row.sample.stroke_width()], 7.0);
}

#[test]
fn fitted_and_unfitted_zooms_return_with_the_existing_back_action() {
    for fitted in [false, true] {
        let mut scene = Scene::new();
        let description = LineChart::new(observations());
        let description = if fitted {
            description.y(from_zero(0.13)).fit_y()
        } else {
            description
        };
        let chart = scene.add(description);
        let zoom = if fitted {
            chart.zoom().fit_y()
        } else {
            chart.zoom()
        };
        let mut compiled = scene.compile([zoom
            .to(30.0..50.0)
            .over(ms(1000))
            .back()
            .over(ms(1000))]);
        compiled.sample(ms(1500));
        let returning = compiled[chart.view().x_domain()].clone();
        assert!(
            (returning.end - returning.start) > 20.0
                && (returning.end - returning.start) < 100.0
        );
        compiled.sample(ms(2000));
        assert_eq!(
            compiled[chart.view().x_domain()],
            chart.full_range()
        );
    }
}

#[cfg(feature = "time")]
#[test]
fn fine_time_axes_keep_distinct_intraday_labels() {
    use scenery_chart::Scale;
    use scenery_motiongfx::canvas::{date, scale::PlotScale};
    let start = date("2007-01-01");
    let scale = scenery_motiongfx::canvas::scale::time()
        .configure(start..(start + 3_600_000.0), (0.0, 800.0));
    let mut ticks = Vec::new();
    scale.ticks(5.0, &mut ticks);
    let mut labels = Vec::new();
    scale.tick_labels(
        5.0,
        &scale.axis_format(&ticks),
        &ticks,
        &mut labels,
    );
    assert!(labels.windows(2).any(|pair| pair[0] != pair[1]));
}

#[test]
fn spring_cannot_invert_a_valid_view_domain() {
    let mut scene = Scene::new();
    let chart = scene.add(LineChart::new(observations()));
    let mut compiled = scene.compile([chart
        .view()
        .x_domain()
        .to(0.0..1.0)
        .spring(Spring::timed(ms(1000)).bounce(0.65))]);
    for frame in 0..=100 {
        compiled.sample(ms(frame * 10));
        let range = compiled[chart.view().x_domain()].clone();
        assert!(range.start.is_finite() && range.start < range.end);
    }
}

#[test]
#[should_panic(expected = "area baseline is outside the y scale")]
fn logarithmic_area_rejects_its_zero_baseline_before_generating_geometry()
 {
    let mut scene = Scene::new();
    scene.add(
        LineChart::new(
            LineSeries::new(observations()).fill(Color::WHITE),
        )
        .y(ChartAxis::log().domain(1.0..100.0)),
    );
}

#[test]
fn fitted_zoom_without_coverage_returns_a_compile_error() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(observations()).y(from_zero(0.13)).fit_y(),
    );
    let result = scene.try_compile([
        chart.zoom().fit_y().to(200.0..300.0),
        chart.zoom().fit_y().to(400.0..500.0),
    ]);
    let Err(scenery_motiongfx::CompileError::Animation(errors)) =
        result
    else {
        panic!("unavailable fits must be reported by try_compile");
    };
    assert_eq!(
        errors.len(),
        2,
        "compilation must collect both fitting failures"
    );
    for (error, range) in
        errors.iter().zip([200.0..300.0, 400.0..500.0])
    {
        assert_eq!(error.location.file(), file!());
        let scenery_motiongfx::AnimationErrorKind::Target(target) =
            &error.kind
        else {
            panic!("expected a target-preparation error");
        };
        let fit = target
            .downcast_ref::<scenery_motiongfx::canvas::ChartFitError>(
            )
            .unwrap();
        assert_eq!(fit.range(), range);
    }
}

#[test]
fn settled_fitted_zoom_survives_backward_domain_seeks() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(observations()).y(from_zero(0.13)).fit_y(),
    );
    let mut compiled = scene.compile([
        all([
            chart.view().x_domain().to(0.0..75.0),
            chart.view().y_domain().to(0.0..60.0),
        ])
        .over(ms(1000)),
        chart.zoom().fit_y().to(25.0..50.0).over(ms(1000)),
        wait(ms(1000)),
        all([
            chart.view().x_domain().to(chart.full_range()),
            chart.view().y_domain().to(0.0..60.0),
        ])
        .over(ms(1000)),
        wait(ms(1000)),
    ]);
    compiled.sample(ms(2500));
    let expected = compiled[chart.view().domains()].clone();
    let geometry =
        compiled.model()[chart.series[0].line.id()].geometry.clone();
    compiled.sample(ms(5000));
    compiled.sample(ms(2500));
    assert_eq!(
        compiled[chart.view().x_domain()],
        expected.x_domain()
    );
    assert_eq!(
        compiled[chart.view().y_domain()],
        expected.y_domain()
    );
    assert_eq!(
        compiled.model()[chart.series[0].line.id()].geometry,
        geometry
    );
}

/// The leftmost x the view reaches while `zoom` takes a chart showing
/// 0..20 out to all of its data.
fn leftmost_while_zooming_out(
    zoom: impl Fn(
        scenery_motiongfx::canvas::Zoom,
    ) -> scenery_motiongfx::canvas::Zoom,
) -> f64 {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(observations())
            .x(ChartAxis::linear().domain(0.0..20.0)),
    );
    let mut compiled = scene.compile([zoom(chart.zoom())
        .to(chart.full_range())
        .over(ms(1000))
        .ease(ease::linear)]);
    (0..=100)
        .map(|step| {
            compiled.sample(ms(step * 10));
            compiled[chart.view().x_domain()].start
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn a_smooth_chart_zoom_stays_over_its_data_unless_unbounded() {
    assert!(leftmost_while_zooming_out(|zoom| zoom) >= -1e-9);
    assert!(
        leftmost_while_zooming_out(|zoom| zoom.smooth()) >= -1e-9
    );
    assert!(
        leftmost_while_zooming_out(|zoom| zoom.smooth().unbounded())
            < -1.0
    );
}

#[test]
fn a_zoom_is_direct_unless_smooth() {
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new(observations())
            .x(ChartAxis::linear().domain(0.0..20.0)),
    );
    let mut compiled = scene.compile([chart
        .zoom()
        .to(80.0..100.0)
        .over(ms(1000))
        .ease(ease::linear)]);
    compiled.sample(ms(500));
    let x = compiled[chart.view().x_domain()].clone();
    assert!(
        (x.start - 40.0).abs() < 1e-9 && (x.end - 60.0).abs() < 1e-9
    );
}

#[test]
fn a_zoom_into_the_start_of_the_data_keeps_its_left_edge_still() {
    let mut scene = Scene::new();
    let chart = scene.add(LineChart::new(observations()));
    let mut compiled = scene.compile([chart
        .zoom()
        .to(0.0..20.0)
        .over(ms(1000))
        .ease(ease::linear)]);
    for time in (0..=1000).step_by(50) {
        compiled.sample(ms(time));
        let start = compiled[chart.view().x_domain()].start;
        assert!(start.abs() < 1e-9, "at {time} ms: {start}");
    }
}

#[test]
fn a_zoom_returns_along_its_own_path() {
    let mut scene = Scene::new();
    let chart = scene.add(LineChart::new(observations()));
    let mut compiled = scene.compile([chart
        .zoom()
        .to(40.0..60.0)
        .over(ms(1000))
        .ease(ease::linear)
        .back()
        .over(ms(1000))
        .ease(ease::linear)]);
    compiled.sample(ms(500));
    let out = compiled[chart.view().x_domain()].clone();
    compiled.sample(ms(1500));
    let back = compiled[chart.view().x_domain()].clone();
    assert!(
        (out.start - back.start).abs() < 1e-6,
        "{out:?} {back:?}"
    );
    assert!((out.end - back.end).abs() < 1e-6, "{out:?} {back:?}");
    compiled.sample(ms(2000));
    assert_eq!(compiled[chart.view().x_domain()], chart.full_range());
}

#[test]
fn a_smooth_domain_zoom_kept_within_the_data_stays_over_it() {
    // From all of 0..100 to its last fifth: the pull-back is centred
    // between the two, so freely it shows past 100.
    let widest_right = |within: bool| {
        let mut scene = Scene::new();
        let view =
            ChartView::new(0.0..100.0, 0.0..1.0).register(&mut scene);
        let zoom = view.x_domain().smooth().curvature(2.0);
        let zoom = if within {
            zoom.within(0.0..100.0)
        } else {
            zoom
        };
        let mut compiled = scene.compile([zoom
            .to(80.0..100.0)
            .over(ms(1000))
            .ease(ease::linear)]);
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for time in 0..=100 {
            compiled.sample(ms(time * 10));
            let x = compiled[view.x_domain()].clone();
            low = low.min(x.start);
            high = high.max(x.end);
        }
        assert_eq!(compiled[view.x_domain()], (80.0..100.0));
        (low, high)
    };
    let (_, free) = widest_right(false);
    assert!(
        free > 100.5,
        "the free path shows past the data: {free}"
    );
    let (low, high) = widest_right(true);
    assert!(
        low >= -1e-9 && high <= 100.0 + 1e-9,
        "kept within 0..100, it showed {low}..{high}"
    );
}

#[test]
fn a_domain_animates_as_a_direct_zoom_or_a_smooth_one() {
    let mut scene = Scene::new();
    let view =
        ChartView::new(0.0..100.0, 0.0..1.0).register(&mut scene);
    let mut compiled = scene.compile([
        view.x_domain()
            .to(0.0..20.0)
            .over(ms(1000))
            .ease(ease::linear),
        view.x_domain()
            .smooth()
            .to(80.0..100.0)
            .over(ms(1000))
            .ease(ease::linear),
    ]);
    // Direct: the shared left edge stays, and the width changes at a
    // steady rate, so it's the geometric mean halfway.
    compiled.sample(ms(500));
    let x = compiled[view.x_domain()].clone();
    assert_eq!(x.start, 0.0);
    assert!((x.end - 2000f64.sqrt()).abs() < 1e-9, "{x:?}");
    // Smooth: the pan pulls back to show more than either end.
    compiled.sample(ms(1500));
    let x = compiled[view.x_domain()].clone();
    assert!(x.end - x.start > 20.0, "{x:?}");
    compiled.sample(ms(2000));
    assert_eq!(compiled[view.x_domain()], (80.0..100.0));
}

#[test]
fn automatic_ranges_cover_the_data_with_includes_padding_and_ticks() {
    let range = |y: ChartAxis<scenery_chart::Linear>| {
        let mut scene = Scene::new();
        let chart = scene.add(LineChart::new(observations()).y(y));
        scene.compile([])[chart.view().y_domain()].clone()
    };
    assert_eq!(range(ChartAxis::linear()), (2.0..50.0));
    // Padding goes beyond the data, not beyond an included value.
    assert_eq!(range(from_zero(0.1)), (0.0..55.0));
    let padded = range(ChartAxis::linear().padding(0.5));
    assert_eq!(padded, (2.0 - 24.0)..(50.0 + 24.0));
    // 55 ends on the next tick, 60.
    assert_eq!(range(from_zero(0.1).end_on_ticks()), (0.0..60.0));
    // Kept ticks are the ones it ends on; past the last, it stays.
    let kept = |ticks| from_zero(0.1).ticks(ticks).end_on_ticks();
    assert_eq!(range(kept(Ticks::every(25.0))), (0.0..75.0));
    assert_eq!(
        range(kept(Ticks::at([0.0, 40.0, 70.0]))),
        (0.0..70.0)
    );
    assert_eq!(range(kept(Ticks::at([0.0, 40.0]))), (0.0..55.0));
}

#[test]
fn a_chart_fits_y_to_its_first_view_only_if_asked() {
    let y = |fit: bool| {
        let mut scene = Scene::new();
        let chart = LineChart::new(observations())
            .x(ChartAxis::linear().domain(0.0..25.0))
            .y(from_zero(0.0));
        let chart =
            scene.add(if fit { chart.fit_y() } else { chart });
        scene.compile([])[chart.view().y_domain()].clone()
    };
    assert_eq!(y(false), (0.0..50.0));
    assert_eq!(y(true), (0.0..12.0));
}
