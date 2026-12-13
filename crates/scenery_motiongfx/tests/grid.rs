//! A grid's view moves what is placed on it, inside a frame that stays.

use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::canvas::{ChartView, Grid, prelude::*};

#[test]
fn objects_on_a_grid_follow_its_view_and_keep_their_stroke_widths() {
    let mut scene = Scene::new();
    let grid = scene.add(Grid::new(128, 128).frame((640.0, 640.0)));
    let cell = scene.add_to(
        grid,
        Rectangle::new(0.9, 0.9)
            .stroke(Color::WHITE, 2.0)
            .position(grid.center(3, 4)),
    );
    let mut compiled = scene.compile([grid
        .view()
        .domains()
        .to(ChartView::new(0.0..64.0, 0.0..64.0))
        .over(s(1))
        .ease(ease::linear)]);
    let at = |compiled: &CompiledScene| {
        let mut world = compiled.model().clone();
        world.update();
        let transform = world.world_transform(cell);
        // World transforms are y down; canvas points y up.
        let at = transform
            .expect("the cell is in the scene")
            .translation();
        Vec2::new(at.x, -at.y)
    };
    // All 128 cells across 640 units: 5 a cell, the grid's centre in the
    // frame's. Cell (3, 4)'s centre is 3.5 columns right, 4.5 rows down.
    compiled.sample(s(0));
    assert_eq!(at(&compiled), Vec2::new(-302.5, 297.5));
    // The top-left quarter fills the frame: 10 a cell.
    compiled.sample(s(1));
    assert_eq!(at(&compiled), Vec2::new(-285.0, 275.0));
    assert_eq!(compiled.model().fixed_strokes(grid), Some(true));
    // The frame doesn't move.
    assert_eq!(compiled[grid.frame().position()], Point::ZERO);
}

#[test]
fn a_grid_zoom_moves_both_axes_and_stays_over_the_grid() {
    let mut scene = Scene::new();
    let grid =
        scene.add(Grid::new(128, 64).view(0.0..16.0, 0.0..16.0));
    let mut compiled = scene.compile([
        grid.zoom().smooth().to((0.0..128.0, 0.0..64.0)).over(s(1)),
        grid.zoom()
            .to_with(|(x, y)| (x.start + 8.0..x.end, y.clone()))
            .over(s(1)),
    ]);
    let view = grid.view();
    for step in 0..=10 {
        compiled.sample(ms(step * 100));
        let (x, y) =
            (&compiled[view.x_domain()], &compiled[view.y_domain()]);
        assert!(x.start >= -1e-9 && x.end <= 128.0 + 1e-9, "{x:?}");
        assert!(y.start >= -1e-9 && y.end <= 64.0 + 1e-9, "{y:?}");
    }
    assert_eq!(compiled[view.x_domain()], 0.0..128.0);
    assert_eq!(compiled[view.y_domain()], 0.0..64.0);
    compiled.sample(s(2));
    assert_eq!(compiled[view.x_domain()], 8.0..128.0);
}
