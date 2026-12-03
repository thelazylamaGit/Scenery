//! Instruction counts for painting the same frame with `motiongfx_2d`
//! (sampled from a compiled scene) and with `scenery_2d` (a world). The
//! scenes are the ones `motiongfx_2d/tests/scenery_2d_parity.rs` proves
//! paint bit-identical items; only who stores and paints them differs.
//! Setup is not counted. Generated from that test's builders.
use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use motiongfx_2d::{
    Animation, Circle, Color, CompiledScene, Painter, Rectangle, Scene, Size,
};
use scenery_render::{DisplayList, View};

const VIEW: View = View {
    viewport: Size::new(1280.0, 720.0),
    canvas: Size::new(1920.0, 1080.0),
    scale_factor: 1.5,
};

fn spot(index: usize) -> (f64, f64) {
    let x = (index * 37 % 1900) as f64 - 950.0;
    let y = (index * 53 % 1060) as f64 - 530.0;
    (x, y)
}

fn hue(index: usize) -> Color {
    let t = (index % 64) as f32 / 64.0;
    Color::new([0.3 + 0.7 * t, 0.9 - 0.6 * t, 0.5, 0.8])
}

/// What each object looks like, for both worlds to build.
fn rectangle(index: usize) -> (f64, f64, Color, Option<f64>, f64) {
    let stroke = index.is_multiple_of(4).then_some(1.5);
    let radius = if index.is_multiple_of(3) { 2.0 } else { 0.0 };
    (8.0, 4.0 + (index % 20) as f64, hue(index), stroke, radius)
}

fn transform(index: usize) -> ((f64, f64), f64, f64) {
    let scale = 1.0 + (index % 5) as f64 * 0.25;
    let rotation = (index % 7) as f64 * 0.3;
    (spot(index), scale, rotation)
}

fn old_frame(count: usize) -> CompiledScene {
    let mut scene = Scene::new();
    for index in 0..count {
        let (position, scale, rotation) = transform(index);
        if index % 2 == 0 {
            let (w, h, fill, stroke, radius) = rectangle(index);
            let mut bar = Rectangle::new(w, h)
                .fill(fill)
                .radius(radius)
                .position(position)
                .scale(scale)
                .rotation(rotation)
                .opacity(0.9);
            if let Some(width) = stroke {
                bar = bar.stroke(Color::WHITE, width);
            }
            let parent = scene.add(bar);
            // A circle hanging off every tenth rectangle.
            if index % 10 == 0 {
                scene.add(
                    Circle::new(2.0)
                        .fill(hue(index + 1))
                        .stroke(Color::BLACK, 0.5)
                        .position((3.0, 1.0))
                        .scale(1.2)
                        .relative_to(parent),
                );
            }
        } else {
            scene.add(
                Circle::new(3.0)
                    .fill(hue(index))
                    .position(position)
                    .scale(scale)
                    .rotation(rotation),
            );
        }
    }
    let mut animation = scene.compile(Vec::<Animation>::new());
    animation.sample(std::time::Duration::ZERO);
    animation
}

fn new_frame(count: usize) -> scenery_2d::World {
    use scenery_2d::{Transform, World};
    let mut world = World::new();
    for index in 0..count {
        let (position, scale, rotation) = transform(index);
        let placed = Transform {
            position: position.into(),
            scale,
            rotation,
        };
        if index % 2 == 0 {
            let (w, h, fill, stroke, radius) = rectangle(index);
            let mut bar = scenery_2d::Rectangle::new(w, h)
                .fill(fill)
                .radius(radius);
            if let Some(width) = stroke {
                bar = bar.stroke(Color::WHITE, width);
            }
            let parent = world.add(bar);
            *world.transform_mut(parent).unwrap() = placed;
            *world.opacity_mut(parent).unwrap() = 0.9;
            if index % 10 == 0 {
                let dot = world.add_to(
                    parent,
                    scenery_2d::Circle::new(2.0)
                        .fill(hue(index + 1))
                        .stroke(Color::BLACK, 0.5),
                );
                *world.transform_mut(dot).unwrap() = Transform {
                    position: (3.0, 1.0).into(),
                    scale: 1.2,
                    rotation: 0.0,
                };
                // `relative_to` doesn't pass opacity on; a child in a
                // world does, so undo the parent's here.
                *world.opacity_mut(dot).unwrap() = 1.0 / 0.9;
            }
        } else {
            let dot = world
                .add(scenery_2d::Circle::new(3.0).fill(hue(index)));
            *world.transform_mut(dot).unwrap() = placed;
        }
    }
    world.update();
    world
}

#[test]
fn scenery_2d_paints_the_same_items_bit_for_bit() {
    let old = old_frame(200);
    let new = new_frame(200);
    assert!(old.len() > 1000, "the frame has content");
    if old != new {
        let at = old
            .bytes()
            .zip(new.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or(old.len().min(new.len()));
        let from = at.saturating_sub(200);
        panic!(
            "frames differ at byte {at}:\n old: …{}\n new: …{}",
            &old[from..(at + 200).min(old.len())],
            &new[from..(at + 200).min(new.len())],
        );
    }
}

/// Lines with every option, triangles, chevrons and paths, seen through a
/// moved camera: what each world gets for object `index`.
mod shapes {
    use std::sync::Arc;

    pub fn dash(index: usize) -> Option<Arc<[f64]>> {
        index.is_multiple_of(3).then(|| Arc::from([6.0, 3.0]))
    }

    /// Reveal, start and end offsets.
    pub fn trim(index: usize) -> (f64, f64, f64) {
        let reveal = if index % 4 == 1 { 0.6 } else { 1.0 };
        let offset = if index % 5 == 2 { 4.0 } else { 0.0 };
        (reveal, offset, offset / 2.0)
    }

    pub fn points(index: usize) -> ((f64, f64), (f64, f64)) {
        let (x, y) = super::spot(index);
        let length = 20.0 + (index % 9) as f64 * 10.0;
        let turn = index as f64 * 0.7;
        ((x, y), (x + length * turn.cos(), y + length * turn.sin()))
    }

    pub fn wedge(index: usize) -> (f64, f64) {
        (
            10.0 + (index % 4) as f64 * 4.0,
            0.4 + (index % 5) as f64 * 0.3,
        )
    }
}

fn old_shapes(count: usize) -> CompiledScene {
    use motiongfx_2d::{Camera, Chevron, Line, Path, Triangle};
    let mut scene = Scene::new();
    scene.add(
        Camera::new()
            .position((20.0, -30.0))
            .scale(1.25)
            .rotation(0.1),
    );
    for index in 0..count {
        let (position, scale, rotation) = transform(index);
        let (size, angle) = shapes::wedge(index);
        match index % 4 {
            0 => {
                let (start, end) = shapes::points(index);
                let (reveal, start_offset, end_offset) =
                    shapes::trim(index);
                let mut line = Line::new(start, end)
                    .stroke(hue(index), 2.0)
                    .reveal(reveal)
                    .start_offset(start_offset)
                    .end_offset(end_offset);
                if let Some(dash) = shapes::dash(index) {
                    line = line.line_dash(dash).dash_offset(1.5);
                }
                match index % 3 {
                    0 => {
                        scene.add(line);
                    }
                    1 => {
                        scene.add(
                            line.start_tip(
                                Circle::new(3.0).fill(hue(index)),
                            )
                            .end_tip(
                                Triangle::new()
                                    .size(size)
                                    .angle(angle)
                                    .radius(1.5)
                                    .fill(hue(index)),
                            ),
                        );
                    }
                    _ => {
                        scene.add(
                            line.end_tip(
                                // A line's chevron is drawn as the line.
                                Chevron::new()
                                    .size(size)
                                    .angle(angle)
                                    .stroke(hue(index), 2.0),
                            ),
                        );
                    }
                }
            }
            1 => {
                scene.add(
                    Triangle::new()
                        .size(size)
                        .angle(angle)
                        .radius((index % 3) as f64)
                        .fill(hue(index))
                        .stroke(Color::BLACK, 1.0)
                        .position(position)
                        .scale(scale)
                        .rotation(rotation),
                );
            }
            2 => {
                scene.add(
                    Chevron::new()
                        .size(size)
                        .angle(angle)
                        .stroke(hue(index), 2.0)
                        .position(position)
                        .rotation(rotation),
                );
            }
            _ => {
                let (start, end) = shapes::points(index);
                scene.add(
                    Path::new([start, (start.0, end.1), end])
                        .stroke(hue(index), 1.5)
                        .start(0.1)
                        .end(if index % 2 == 0 { 1.0 } else { 0.7 })
                        .position(position)
                        .scale(scale)
                        .rotation(rotation),
                );
            }
        }
    }
    let mut animation = scene.compile(Vec::<Animation>::new());
    animation.sample(std::time::Duration::ZERO);
    animation
}

fn new_shapes(count: usize) -> scenery_2d::World {
    use scenery_2d::{
        Chevron, Line, LineTip, Path, Transform, Triangle, World,
    };
    let mut world = World::new();
    *world.camera_mut() = scenery_2d::Camera {
        position: (20.0, -30.0).into(),
        scale: 1.25,
        rotation: 0.1,
        target: None,
    };
    for index in 0..count {
        let (position, scale, rotation) = transform(index);
        let placed = Transform {
            position: position.into(),
            scale,
            rotation,
        };
        let (size, angle) = shapes::wedge(index);
        match index % 4 {
            0 => {
                let (start, end) = shapes::points(index);
                let (reveal, start_offset, end_offset) =
                    shapes::trim(index);
                let mut line =
                    Line::new(start, end).stroke(hue(index), 2.0);
                line.reveal = reveal;
                line.start_offset = start_offset;
                line.end_offset = end_offset;
                if let Some(dash) = shapes::dash(index) {
                    line.line_dash = dash;
                    line.dash_offset = 1.5;
                }
                let line = match index % 3 {
                    0 => line,
                    1 => line
                        .start_tip(LineTip::circle(3.0))
                        .end_tip(LineTip::rounded_triangle(size, angle, 1.5)),
                    _ => line.end_tip(LineTip::chevron(size, angle)),
                };
                world.add(line);
            }
            1 => {
                let shape = world.add(
                    Triangle::new(size, angle)
                        .radius((index % 3) as f64)
                        .fill(hue(index))
                        .stroke(Color::BLACK, 1.0),
                );
                *world.transform_mut(shape).unwrap() = placed;
            }
            2 => {
                let shape = world.add(
                    Chevron::new(size, angle).stroke(hue(index), 2.0),
                );
                *world.transform_mut(shape).unwrap() = Transform {
                    scale: 1.0,
                    ..placed
                };
            }
            _ => {
                let (start, end) = shapes::points(index);
                let mut geometry = kurbo::BezPath::new();
                geometry.move_to(start);
                geometry.line_to((start.0, end.1));
                geometry.line_to(end);
                let mut path =
                    Path::new(geometry).stroke(hue(index), 1.5);
                path.start = 0.1;
                path.end = if index % 2 == 0 { 1.0 } else { 0.7 };
                let path = world.add(path);
                *world.transform_mut(path).unwrap() = placed;
            }
        }
    }
    world.update();
    world
}

/// Texts with every alignment, weights, sizes and faded selections:
/// what each world gets for text `index`.
mod texts {
    pub const WORDS: [&str; 4] =
        ["Make words move.", "café π", "office hours", "Sorted 12"];

    pub fn content(index: usize) -> &'static str {
        WORDS[index % WORDS.len()]
    }

    /// The selected word of the text, if any.
    pub fn selected(index: usize) -> Option<&'static str> {
        match index % 3 {
            0 => content(index).split(' ').nth(1),
            1 => content(index).split(' ').next(),
            _ => None,
        }
    }

    pub fn size(index: usize) -> f64 {
        18.0 + (index % 5) as f64 * 6.0
    }
}

fn old_texts(count: usize) -> CompiledScene {
    use motiongfx_2d::{FontWeight, Text, TextAlign};
    let mut scene = Scene::new();
    let mut animations = Vec::new();
    for index in 0..count {
        let (position, scale, rotation) = transform(index);
        let align = [TextAlign::Left, TextAlign::Center, TextAlign::Right]
            [index % 3];
        let text = scene.add(
            Text::new(texts::content(index))
                .font_size(texts::size(index))
                .font_weight(if index % 2 == 0 {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .align(align)
                .fill(hue(index))
                .position(position)
                .scale(scale)
                .rotation(rotation)
                .opacity(0.8),
        );
        if let Some(word) = texts::selected(index) {
            animations.push(text.select(word).opacity().set(0.5));
        }
    }
    let mut animation = scene.compile(animations);
    animation.sample(std::time::Duration::ZERO);
    animation
}

fn new_texts(count: usize) -> scenery_2d::World {
    use scenery_2d::scenery_text::{FontWeight, TextAlign, TextRange};
    use scenery_2d::{Text, Transform, World};
    let mut world = World::new();
    for index in 0..count {
        let (position, scale, rotation) = transform(index);
        let align = [TextAlign::Left, TextAlign::Center, TextAlign::Right]
            [index % 3];
        let text = world.add(
            Text::new(texts::content(index))
                .font_size(texts::size(index))
                .weight(if index % 2 == 0 {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .align(align)
                .fill(hue(index)),
        );
        *world.transform_mut(text).unwrap() = Transform {
            position: position.into(),
            scale,
            rotation,
        };
        *world.opacity_mut(text).unwrap() = 0.8;
        if let Some(word) = texts::selected(index) {
            let range =
                TextRange::find(texts::content(index), word, 0).unwrap();
            let part = world[text].select(range);
            world[text].selection_mut(part).opacity = 0.5;
        }
    }
    world.update();
    world
}

type Old = (CompiledScene, Painter, DisplayList);
type New = (scenery_2d::World, scenery_2d::Painter, DisplayList);

/// What the painter has seen before the measured frame. The display list
/// has always held a frame, as a host's does after its first, so its
/// growth isn't counted: how far `realloc` can grow in place depends on
/// the heap the setup left, not on the painter.
#[derive(Clone, Copy, PartialEq)]
enum Caches {
    /// The frame before was the same: the per-frame cost.
    Warm,
    /// A new painter: everything is built.
    Cold,
}

fn old(animation: CompiledScene, caches: Caches) -> Old {
    let mut painter = Painter::default();
    let mut list = DisplayList::new();
    painter.paint(&animation, VIEW, &mut list);
    if caches == Caches::Cold {
        painter = Painter::default();
    }
    (animation, painter, list)
}

fn new(world: scenery_2d::World, caches: Caches) -> New {
    let mut painter = scenery_2d::Painter::default();
    let mut list = DisplayList::new();
    painter.paint(&world, VIEW, &mut list);
    if caches == Caches::Cold {
        painter = scenery_2d::Painter::default();
    }
    (world, painter, list)
}

// Rectangles (some rounded, some outlined) and circles, a tenth with a
// child circle, all scaled and rotated.
fn old_bars() -> Old { old(old_frame(10_000), Caches::Warm) }
fn new_bars() -> New { new(new_frame(10_000), Caches::Warm) }
// Lines with dashes, trims and tips, triangles, chevrons and paths,
// through a moved camera.
fn old_shapes_warm() -> Old { old(old_shapes(2_000), Caches::Warm) }
fn new_shapes_warm() -> New { new(new_shapes(2_000), Caches::Warm) }
// The same with a new painter: its first frame.
fn old_shapes_cold() -> Old { old(old_shapes(2_000), Caches::Cold) }
fn new_shapes_cold() -> New { new(new_shapes(2_000), Caches::Cold) }
// Texts, a third with a faded word. Warm only: a new `motiongfx_2d`
// painter lays its texts out again, while a world keeps their layouts.
fn old_texts_warm() -> Old { old(old_texts(500), Caches::Warm) }
fn new_texts_warm() -> New { new(new_texts(500), Caches::Warm) }

#[library_benchmark]
#[bench::bars_10k(setup = old_bars)]
#[bench::shapes_2k(setup = old_shapes_warm)]
#[bench::shapes_2k_cold(setup = old_shapes_cold)]
#[bench::texts_500(setup = old_texts_warm)]
fn with_motiongfx_2d((animation, mut painter, mut list): Old) -> Old {
    list.clear();
    painter.paint(black_box(&animation), VIEW, &mut list);
    // Returned rather than dropped here, so freeing the scene isn't counted.
    (animation, painter, list)
}

#[library_benchmark]
#[bench::bars_10k(setup = new_bars)]
#[bench::shapes_2k(setup = new_shapes_warm)]
#[bench::shapes_2k_cold(setup = new_shapes_cold)]
#[bench::texts_500(setup = new_texts_warm)]
fn with_scenery_2d((world, mut painter, mut list): New) -> New {
    list.clear();
    painter.paint(black_box(&world), VIEW, &mut list);
    (world, painter, list)
}

library_benchmark_group!(name = paint; benchmarks = with_motiongfx_2d, with_scenery_2d);
main!(library_benchmark_groups = paint);
