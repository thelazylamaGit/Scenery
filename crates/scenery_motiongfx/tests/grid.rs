//! A grid's view moves what is placed on it, inside a frame that stays.

use motiongfx::prelude::{ease, s};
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
