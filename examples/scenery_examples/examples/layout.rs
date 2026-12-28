//! Layout: flex rows that place their children, animated by their inputs
//! and by transitions between whole layouts.
//!
//! - **An accordion.** Five tiles share a panel's width; each grows in
//!   turn (`flex-grow`) as the others give it room, its label staying
//!   centred because each tile lays out its own label too.
//! - **A bar row.** Bars stand on the panel's floor (`align-items: end`)
//!   as their heights change, close up as they narrow, and spread out as
//!   the gap between them grows. Then the row's alignment and
//!   justification change, which can't blend: each bar moves from its
//!   old box to its new one (FLIP), each a moment after the one before.
//!   Nothing here sets a bar's position.

use motiongfx::prelude::{ease, ms};
use scenery::Window;
use scenery_motiongfx::canvas::colors::hsl;
use scenery_motiongfx::canvas::prelude::*;

const BACKGROUND: Color = Color::from_rgb8(22, 24, 31);
const SURFACE: Color = Color::from_rgb8(34, 37, 48);
const INK: Color = Color::from_rgb8(232, 234, 240);
const MUTED: Color = Color::from_rgb8(140, 146, 162);

/// The panels' width, in canvas units.
const PANEL_WIDTH: f64 = 960.0;
/// The tiles' labels, one tile each.
const TILES: [&str; 5] = ["Plan", "Build", "Test", "Ship", "Learn"];
/// How many bars stand in the bar row.
const BARS: usize = 14;

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);
    scene.add(
        Text::new("Layout")
            .font_size(56.0)
            .font_weight(FontWeight::BOLD)
            .fill(INK)
            .align(TextAlign::Center)
            .position((0.0, 290.0)),
    );
    let caption = |text: &'static str, y: f64| {
        Text::new(text)
            .font_size(20.0)
            .fill(MUTED)
            .position((-PANEL_WIDTH / 2.0, y))
    };
    scene.add(caption("flex-grow", 200.0));
    scene.add(caption("gap · width · alignment transitions", -40.0));

    // The accordion: a panel laying out a row of tiles, each a column
    // centring its label. Every tile grows equally to start with.
    let panel = scene.add(
        Rectangle::new(PANEL_WIDTH, 170.0)
            .radius(24.0)
            .fill(SURFACE)
            .position((0.0, 85.0))
            .flex_row()
            .gap(14.0)
            .padding(14.0),
    );
    let tile = Layout::new()
        .flex_col()
        .justify_content(Justify::Center)
        .align_items(Align::Center)
        .grow(1.0);
    let tiles = TILES.iter().enumerate().map(|(index, &label)| {
        let hue = 200.0 + 30.0 * index as f32;
        scene.add_to(
            panel,
            Rectangle::new(100.0, 142.0)
                .radius(16.0)
                .fill(hsl(hue, 0.55, 0.5))
                .layout(tile)
                .child(
                    Text::new(label)
                        .font_size(26.0)
                        .font_weight(FontWeight::BOLD)
                        .fill(INK),
                ),
        )
    });
    let tiles: Vec<_> = tiles.collect();

    // One tile opens at a time: its share grows to four while the rest
    // go back to one. The gaps and padding stay as set throughout.
    let open = |open: usize| {
        all(tiles.iter().enumerate().map(|(index, tile)| {
            let grow = if index == open { 4.0 } else { 1.0 };
            tile.layout().grow().to(grow)
        }))
        .over(ms(700))
        .ease(ease::cubic::ease_in_out)
    };
    let accordion = chain(
        (0..tiles.len())
            .map(|index| chain([open(index), wait(ms(350))]))
            .chain([all(tiles
                .iter()
                .map(|tile| tile.layout().grow().to(1.0)))
            .over(ms(700))
            .ease(ease::cubic::ease_in_out)]),
    );

    // The bar row: bars stand on the floor whatever their heights, and
    // stay centred as a group.
    let row = scene.add(
        Rectangle::new(PANEL_WIDTH, 210.0)
            .radius(24.0)
            .fill(SURFACE)
            .position((0.0, -175.0))
            .flex_row()
            .align_items(Align::End)
            .justify_content(Justify::Center)
            .gap(10.0)
            .padding(20.0),
    );
    let height = |index: usize, wave: f64| {
        let x = index as f64 / (BARS - 1) as f64;
        40.0 + 120.0 * (0.5 + 0.5 * (x * 6.0 + wave).sin())
    };
    let bars: Vec<_> = (0..BARS)
        .map(|index| {
            let hue = 160.0 + 12.0 * index as f32;
            scene.add_to(
                row,
                Rectangle::new(36.0, height(index, 0.0))
                    .radius(6.0)
                    .fill(hsl(hue, 0.6, 0.55)),
            )
        })
        .collect();
    let heights = |wave: f64| {
        all(bars
            .iter()
            .enumerate()
            .map(|(index, bar)| bar.height().to(height(index, wave))))
        .over(ms(900))
        .ease(ease::cubic::ease_in_out)
    };
    let widths = |width: f64| {
        all(bars.iter().map(|bar| bar.width().to(width)))
            .over(ms(600))
            .ease(ease::cubic::ease_in_out)
    };
    let gap = |gap: f64| {
        row.layout()
            .gap()
            .to(gap)
            .over(ms(600))
            .ease(ease::cubic::ease_in_out)
    };
    // Alignment and justification can't blend, so changing them moves
    // each bar from its old box to its new one, one after another: from
    // the end the bars move towards, so none passes over one still
    // waiting.
    let arrange =
        |align: Align, justify: Justify, from_right: bool| {
            row.layout()
                .to_with(move |layout: &Layout| {
                    layout.align_items(align).justify_content(justify)
                })
                .over(ms(800))
                .ease(ease::cubic::ease_in_out)
                .children(move |moves| {
                    if from_right {
                        flow(ms(30), moves.rev())
                    } else {
                        flow(ms(30), moves)
                    }
                })
        };
    let bar_row = chain([
        heights(2.0),
        widths(18.0),
        gap(34.0),
        heights(4.0),
        all([gap(10.0), widths(36.0)]),
        heights(0.0),
        widths(18.0),
        arrange(Align::Center, Justify::SpaceBetween, false),
        wait(ms(300)),
        arrange(Align::Start, Justify::Start, false),
        wait(ms(300)),
        // Bars widen as they go; each waits where it was until its turn.
        all([
            arrange(Align::End, Justify::Center, true),
            widths(36.0),
        ]),
    ]);

    scene.compile([all([accordion, bar_row]), wait(ms(500))])
}

fn main() -> Result<(), scenery::RunError> {
    fonts::register(FIRA_SANS_BOLD);
    Window::new("Scenery | Layout", (1100.0, 680.0))
        .run(build_animation())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    fonts::register(FIRA_SANS_BOLD);
    headless::check(build_animation());
}
