//! Three cities' monthly temperatures drawn together, then a zoom into
//! winter that refits the shared y axis to all three series.

use std::sync::Arc;

use motiongfx::prelude::{ease, ms};
use scenery_chart::{Curve, NumberFormat, TimeFormat};
use scenery_motiongfx::canvas::{
    ChartAxis, FitY, LineChart, LineSeries, date, dates, prelude::*,
};
use scenery_motiongfx::{all, computed, marker, wait};
use vello_winit_example::Window;

const WIDTH: f64 = 1400.0;
const HEIGHT: f64 = 560.0;
const BACKGROUND: Color = Color::from_rgb8(16, 18, 24);
const GRID: Color = Color::from_rgb8(40, 44, 56);
const MUTED: Color = Color::from_rgb8(132, 140, 158);
const BRIGHT: Color = Color::from_rgb8(232, 236, 244);

/// Average daily high in °C for each month of a typical year.
const MONTHS: [&str; 12] = [
    "2025-01-01",
    "2025-02-01",
    "2025-03-01",
    "2025-04-01",
    "2025-05-01",
    "2025-06-01",
    "2025-07-01",
    "2025-08-01",
    "2025-09-01",
    "2025-10-01",
    "2025-11-01",
    "2025-12-01",
];
const CITIES: [(&str, Color, [f64; 12]); 3] = [
    (
        "Madrid",
        Color::from_rgb8(255, 159, 67),
        [
            10.0, 12.0, 16.0, 18.0, 22.0, 28.0, 32.0, 31.0, 26.0,
            19.0, 13.0, 10.0,
        ],
    ),
    (
        "London",
        Color::from_rgb8(84, 160, 255),
        [
            8.0, 9.0, 11.0, 14.0, 18.0, 21.0, 23.0, 23.0, 20.0, 15.0,
            11.0, 8.0,
        ],
    ),
    (
        "Oslo",
        Color::from_rgb8(120, 224, 143),
        [
            -1.0, 0.0, 4.0, 10.0, 16.0, 20.0, 22.0, 21.0, 16.0, 9.0,
            4.0, 0.0,
        ],
    ),
];

fn series(name: &str, color: Color, highs: [f64; 12]) -> LineSeries {
    LineSeries::new(
        MONTHS
            .iter()
            .zip(highs)
            .map(|(month, high)| Point::new(date(month), high))
            .collect::<Vec<_>>(),
    )
    .name(name)
    .stroke(color, 3.0)
    .curve(Curve::MonotoneX)
}

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);
    let labels = TextStyle::new().font_size(20.0).fill(MUTED);
    let cities =
        CITIES.map(|(name, color, highs)| series(name, color, highs));
    let chart = scene.add(
        LineChart::new(cities)
            .size((WIDTH, HEIGHT))
            .position((-60.0, -60.0))
            .opacity(0.0)
            .grid(GRID)
            // Tick labels fade out over this many units past the plot.
            .edge_feather(48.0)
            .labels(&labels)
            .x(ChartAxis::time().spacing(120.0).label_gap(18.0))
            .y(ChartAxis::linear()
                .include(-5.0)
                .padding(0.1)
                .spacing(80.0)
                .label_gap(18.0)
                .format(NumberFormat::fixed().trim()))
            .legend(
                Legend::new()
                    .labels(
                        &TextStyle::new()
                            .font_size(22.0)
                            .fill(BRIGHT),
                    )
                    .position((
                        WIDTH / 2.0 + 40.0,
                        HEIGHT / 2.0 - 20.0,
                    )),
            ),
    );
    let full = chart.full_range();
    let winter = dates("2025-01-01", "2025-04-01");

    // One tip per series, sitting on its line at the shared reveal cutoff.
    let tips: Vec<_> = chart
        .series
        .iter()
        .zip(CITIES)
        .map(|(series, (_, color, _))| {
            let head = series.point_at(chart.reveal());
            scene.add_to(
                chart.root,
                Circle::new(6.0)
                    .fill(color)
                    .stroke(BACKGROUND, 2.0)
                    .position(computed(
                        (&head, chart.plot()),
                        |(point, plot)| plot.point(point.x, point.y),
                    )),
            )
        })
        .collect();

    let range_label =
        TimeFormat::new("%b").expect("authored format is valid");
    scene.add((
        Text::new("Monthly highs")
            .font_size(56.0)
            .fill(BRIGHT)
            .font_weight(FontWeight::BOLD)
            .position((-760.0, 400.0)),
        Text::new("Average daily high, °C")
            .style(&labels)
            .position((-760.0, 325.0)),
        Text::new(computed(chart.view().x_domain(), move |range| {
            Arc::<str>::from(format!(
                "{} — {}",
                range_label.format(range.start),
                range_label.format(range.end)
            ))
        }))
        .style(&labels)
        .fill(BRIGHT)
        .tabular_numbers(true)
        .align(TextAlign::Right)
        .position((640.0, 325.0)),
    ));

    scene.compile([
        chart.reveal().set(full.start),
        chart
            .root
            .opacity()
            .to(1.0)
            .over(ms(800))
            .ease(ease::cubic::ease_out),
        marker("draw"),
        chart
            .reveal()
            .to(full.end)
            .over(ms(3000))
            .ease(ease::cubic::ease_in_out),
        wait(ms(600)),
        marker("winter"),
        all([
            chart
                .zoom()
                // Bring y down with x rather than after summer leaves.
                .fit_y_to(FitY::Arriving)
                .to(winter)
                .over(ms(1500))
                .ease(ease::sine::ease_in_out),
            all(tips
                .iter()
                .map(|tip| tip.opacity().to(0.0).over(ms(300)))),
        ]),
        wait(ms(1500)),
        marker("year"),
        chart
            .zoom()
            .fit_y()
            .to(full)
            .over(ms(1500))
            .ease(ease::sine::ease_in_out),
        all(tips
            .iter()
            .map(|tip| tip.opacity().to(1.0).over(ms(300)))),
        wait(ms(1500)),
    ])
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}

fn main() -> Result<(), vello_winit_example::RunError> {
    Window::new("MotionGfx | City temperatures", (1920.0, 1080.0))
        .run(build_animation())
}
