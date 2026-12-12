//! A chart built from the parts `LineChart` is made of: a registered
//! `ChartView` as the camera, a plot computed from its domains, axes whose
//! ticks are planned from the timeline, and data paths and a custom mark
//! that follow the same plot.

use std::sync::Arc;

use motiongfx::prelude::{ease, ms};
use scenery_chart::{Curve, Linear};
use scenery_motiongfx::canvas::{
    ChartView, Plot, Side, TickLook, prelude::*,
};
use vello_winit_example::Window;

const BACKGROUND: Color = Color::from_rgb8(16, 18, 24);
const GRID: Color = Color::from_rgb8(44, 50, 62);
const AXIS: Color = Color::from_rgb8(120, 128, 144);
const LABEL: Color = Color::from_rgb8(150, 158, 174);
const LINE: Color = Color::from_rgb8(92, 176, 255);
const PEAK: Color = Color::from_rgb8(255, 176, 59);
/// How far past the plot's edge, in canvas units, the peak's label fades.
const FADE: f64 = 16.0;

/// The plot's size, centred on the chart group's origin.
const X_RANGE: (f64, f64) = (-500.0, 500.0);
const Y_RANGE: (f64, f64) = (-220.0, 220.0);

/// A deterministic wave of 481 samples over x 0 to 240.
fn data() -> Arc<[Point]> {
    (0..=480)
        .map(|i| {
            let x = f64::from(i) * 0.5;
            let y = 50.0
                + 28.0 * (x / 9.0).sin()
                + 10.0 * (x / 2.3).sin()
                + 0.12 * x;
            Point::new(x, y)
        })
        .collect()
}

/// The plot showing `view`'s domains over the fixed canvas ranges.
fn plot(view: &ChartView) -> Plot<Linear, Linear> {
    let (x, y) = (view.x_domain(), view.y_domain());
    Plot::new(
        Linear::new((x.start, x.end), X_RANGE),
        Linear::new((y.start, y.end), Y_RANGE),
    )
}

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);
    let points = data();
    let data_x = points[0].x..points[points.len() - 1].x;

    // The camera: animating its domains moves every part below.
    let initial = ChartView::new(0.0..60.0, 0.0..110.0);
    let start = plot(&initial);
    let view = initial.register(&mut scene);
    let source = computed(view.domains(), |view| plot(&view));

    let chart = scene.add(Group::new().position((40.0, -20.0)));
    let labels = TextStyle::new().font_size(18.0).fill(LABEL);
    let look = |tick: scenery_motiongfx::canvas::Tick<'_>| {
        TickLook::new().grid(GRID).opacity(tick.presence)
    };

    // Axes follow the scales; their ticks are planned while compiling,
    // and their grid lines clipped to the plot.
    scene.add_to(
        chart,
        start
            .x_axis(Side::Bottom)
            .ticks(8.0)
            .follow(source.map(|plot| *plot.x()))
            .grid_clip(start.bounds())
            .look(look)
            .label_style(&labels),
    );
    scene.add_to(
        chart,
        start
            .y_axis(Side::Left)
            .ticks(5.0)
            .follow(source.map(|plot| *plot.y()))
            .grid_clip(start.bounds())
            .look(look)
            .label_style(&labels),
    );
    scene.add_to(
        chart,
        start.x_axis(Side::Bottom).line().stroke(AXIS, 1.5),
    );

    // Data goes under the plot's clip: the paths reach a sample past the
    // view so curves keep their shape at the edges.
    let data = scene.add_to(chart, start.clip());
    let marks = Plot::follow(&source);
    scene.add_to(
        data,
        (
            marks
                .area(points.clone(), 0.0, Curve::MonotoneX)
                .fill(LINE.with_alpha(0.14))
                .stroke(Color::TRANSPARENT, 0.0),
            marks
                .line(points.clone(), Curve::MonotoneX)
                .stroke(LINE, 2.5),
        ),
    );

    // A custom mark: the highest sample, placed by the same plot. The
    // dot is data, so it moves with the view and leaves under the clip.
    let peak = points
        .iter()
        .copied()
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .expect("the data isn't empty");
    scene.add_to(
        data,
        Circle::new(6.0)
            .fill(PEAK)
            .position(computed(&source, move |plot| {
                plot.point(peak.x, peak.y)
            })),
    );
    // Its label isn't data, so the clip doesn't cut it: like a tick's,
    // it fades as the point it marks leaves the plot.
    let bounds = start.bounds();
    scene.add_to(
        chart,
        Text::new(format!("peak {:.1}", peak.y))
            .style(&labels)
            .fill(PEAK)
            .align(TextAlign::Center)
            .position(computed(&source, move |plot| {
                plot.point(peak.x, peak.y) + Vec2::new(0.0, 22.0)
            }))
            .opacity(computed(&source, move |plot| {
                let point = plot.point(peak.x, peak.y);
                let past = (bounds.x0 - point.x)
                    .max(point.x - bounds.x1)
                    .max(bounds.y0 - point.y)
                    .max(point.y - bounds.y1);
                1.0 - (past / FADE).clamp(0.0, 1.0)
            })),
    );

    scene.compile([
        // Pan: domains of one width move at a steady speed.
        view.x_domain()
            .to(60.0..120.0)
            .over(ms(1600))
            .ease(ease::cubic::ease_in_out),
        // Zoom out on both axes at once.
        all([
            view.x_domain()
                .to(0.0..240.0)
                .over(ms(1600))
                .ease(ease::cubic::ease_in_out),
            view.y_domain()
                .to(0.0..140.0)
                .over(ms(1600))
                .ease(ease::cubic::ease_in_out),
        ]),
        wait(ms(500)),
        // A smooth zoom pulls back mid-way to show where it's going,
        // kept over the data as a LineChart's zoom keeps itself.
        view.x_domain()
            .smooth()
            .within(data_x.clone())
            .to(peak.x - 30.0..data_x.end)
            .over(ms(2200))
            .ease(ease::sine::ease_in_out),
        wait(ms(500)),
        view.x_domain()
            .to(0.0..240.0)
            .over(ms(1600))
            .ease(ease::cubic::ease_in_out),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    Window::new("Scenery | Chart from its parts", (1200.0, 640.0))
        .run(build_animation())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}
