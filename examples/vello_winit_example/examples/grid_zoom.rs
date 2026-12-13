//! A 128 by 128 grid seen through a view: it zooms into its top-left
//! corner, its layered lines strengthening as cells grow, while marked
//! cells and a route through cell centres stay on the cells, their
//! outlines keeping their width. The grid sits in a rounded, outlined
//! frame: a group with a rounded clip, and a rectangle drawn around it.

use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::canvas::{Grid, GridLines, prelude::*};
use vello_winit_example::Window;

const BACKGROUND: Color = Color::from_rgb8(14, 16, 22);
const LINES: Color = Color::from_rgb8(58, 64, 80);
const EDGE: Color = Color::from_rgb8(120, 130, 156);
const CELL: Color = Color::from_rgb8(92, 176, 255);
const ROUTE: Color = Color::from_rgb8(255, 176, 59);

/// The cells the route visits, in order, as (column, row).
const ROUTE_CELLS: [(i32, i32); 9] = [
    (1, 1),
    (4, 1),
    (4, 3),
    (7, 3),
    (7, 6),
    (10, 6),
    (10, 9),
    (13, 9),
    (13, 12),
];

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);
    let frame = Rect::from_center_size(Point::ZERO, (600.0, 600.0));
    let card = scene.add(Group::new().clip(frame).clip_radius(16.0));
    let grid = scene.add_to(
        card,
        Grid::new(128, 128)
            .frame(frame.size())
            .lines(GridLines::layered(32.0))
            .stroke(LINES, 1.0)
            .border(EDGE, 2.0),
    );
    scene.add(
        Rectangle::from_size(frame.size())
            .radius(16.0)
            .fill(Color::TRANSPARENT)
            .stroke(EDGE, 2.0),
    );

    // Marked cells: ordinary rectangles in cell units, popping in.
    let cells: Vec<_> = ROUTE_CELLS
        .iter()
        .map(|&(column, row)| {
            scene.add_to(
                grid,
                Rectangle::new(0.84, 0.84)
                    .radius(0.12)
                    .fill(CELL.with_alpha(0.35))
                    .stroke(CELL, 2.0)
                    .position(grid.center(column, row))
                    .scale(0.0),
            )
        })
        .collect();
    // A route through their centres, drawn on.
    let route = scene.add_to(
        grid,
        Path::new(
            ROUTE_CELLS.map(|(column, row)| grid.center(column, row)),
        )
        .stroke(ROUTE, 3.0)
        .end(0.0),
    );

    let to = |columns: std::ops::Range<f64>,
              rows: std::ops::Range<f64>| {
        grid.zoom().to((columns, rows))
    };
    scene.compile([
        wait(ms(400)),
        // Into the top-left quarter, then the corner the route is in:
        // fainter lines strengthen into the main ones as cells grow.
        to(0.0..64.0, 0.0..64.0)
            .over(ms(1400))
            .ease(ease::cubic::ease_in_out),
        to(0.0..16.0, 0.0..16.0)
            .over(ms(1600))
            .ease(ease::cubic::ease_in_out),
        flow(
            ms(60),
            cells.iter().map(|cell| {
                cell.scale()
                    .to(1.0)
                    .over(ms(300))
                    .ease(ease::back::ease_out)
            }),
        ),
        route
            .end()
            .to(1.0)
            .over(ms(1200))
            .ease(ease::sine::ease_in_out),
        // Closer still: cells split into halves, then quarters.
        to(3.0..7.0, 1.0..5.0)
            .over(ms(1400))
            .ease(ease::cubic::ease_in_out),
        wait(ms(400)),
        // A smooth zoom back out to the whole grid, kept over it.
        grid.zoom()
            .smooth()
            .to((0.0..128.0, 0.0..128.0))
            .over(ms(2000))
            .ease(ease::sine::ease_in_out),
        wait(ms(600)),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    Window::new("Scenery | Grid", (1200.0, 680.0))
        .run(build_animation())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}
