//! The painter, checked through the items it sends.

use std::sync::Arc;

use kurbo::{Cap, Point, Shape as _, Size};
use peniko::{Color, Gradient};
use scenery_render::{ClipShape, DisplayList, Fill, Item};

use super::*;
use crate::{
    Camera, Circle, Clip, ClipPath, Feather, Group, Line, Mask,
    NodeId, Path, Rectangle, Shadow, Tip, Transform, Triangle, World,
};

const VIEW: View = View {
    viewport: Size::new(200.0, 100.0),
    canvas: Size::new(200.0, 100.0),
    scale_factor: 1.0,
};

/// The canvas origin in the test view's pixels.
const ORIGIN: Point = Point::new(100.0, 50.0);

/// Each item's kind, in order: what a frame draws, without numbers.
fn kinds(world: &World) -> Vec<&'static str> {
    paint(world)
        .items()
        .map(|item| match item {
            Item::Rect { .. } => "rect",
            Item::Circle { .. } => "circle",
            Item::Segment { .. } => "segment",
            Item::Outline { .. } => "outline",
            Item::Path { .. } => "path",
            Item::PushClip { .. } => "push_clip",
            Item::PopClip => "pop_clip",
            Item::PushMask { .. } => "push_mask",
            Item::PopMask => "pop_mask",
            Item::Section => "section",
            Item::BoxShadow { .. } => "shadow",
            _ => "other",
        })
        .collect()
}

/// The pixel ends of the first segment painted.
fn shaft(world: &World) -> (Point, Point) {
    paint(world)
        .items()
        .find_map(|item| match item {
            Item::Segment {
                transform, shape, ..
            } => Some((transform * shape.p0, transform * shape.p1)),
            _ => None,
        })
        .expect("a segment")
}

#[test]
fn a_line_stops_at_its_tips_back_edges() {
    let mut world = World::new();
    let line = world.add(
        Line::new((0.0, 0.0), (60.0, 0.0))
            .end_tip(Tip::triangle(10.0, 1.0)),
    );
    world.update();
    assert_eq!(kinds(&world), ["segment", "outline"]);
    assert_eq!(shaft(&world), (ORIGIN, ORIGIN + (50.0, 0.0)));

    // A dot covers its radius; an open chevron covers nothing, so the
    // line runs to its point.
    world[line].end_tip = Some(Box::new(Tip::circle(4.0)));
    world[line].start_tip = Some(Box::new(Tip::chevron(8.0, 1.0)));
    world.update();
    assert_eq!(kinds(&world), ["segment", "outline", "circle"]);
    assert_eq!(shaft(&world), (ORIGIN, ORIGIN + (56.0, 0.0)));

    world[line].start_tip = None;
    world[line].end_tip = None;
    world.update();
    assert_eq!(kinds(&world), ["segment"]);
    assert_eq!(shaft(&world).1, ORIGIN + (60.0, 0.0));
}

/// The pixel bounds of each path and outline painted, in order.
fn bounds(world: &World) -> Vec<(&'static str, kurbo::Rect)> {
    paint(world)
        .items()
        .filter_map(|item| match item {
            Item::Path {
                transform,
                geometry,
                ..
            } => Some((
                "path",
                (transform * &**geometry).bounding_box(),
            )),
            Item::Outline {
                transform,
                elements,
                ..
            } => {
                let path =
                    kurbo::BezPath::from_vec(elements.to_vec());
                Some(("outline", (transform * path).bounding_box()))
            }
            _ => None,
        })
        .collect()
}

/// `a` and `b` within a millionth of a pixel on every edge.
fn near(a: kurbo::Rect, b: kurbo::Rect) -> bool {
    [a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1]
        .iter()
        .all(|d| d.abs() < 1e-6)
}

#[test]
fn a_paths_tips_follow_its_drawn_end() {
    let mut world = World::new();
    let path = world.add(
        Path::new(kurbo::BezPath::from_vec(vec![
            kurbo::PathEl::MoveTo((0.0, 0.0).into()),
            kurbo::PathEl::LineTo((60.0, 0.0).into()),
        ]))
        .end_tip(Tip::triangle(10.0, 1.0)),
    );
    world.update();
    let drawn = bounds(&world);
    assert_eq!(drawn.len(), 2);
    // The stroke stops at the arrowhead's back edge, which ends the line.
    assert!(near(
        drawn[0].1,
        kurbo::Rect::new(100.0, 50.0, 150.0, 50.0)
    ));
    assert!((drawn[1].1.x1 - 160.0).abs() < 1e-9);
    assert!((drawn[1].1.x0 - 150.0).abs() < 1e-9);

    // Drawn halfway on, the tip moves with the end.
    world[path].end = 0.5;
    world.update();
    let drawn = bounds(&world);
    assert!(near(
        drawn[0].1,
        kurbo::Rect::new(100.0, 50.0, 120.0, 50.0)
    ));
    assert!((drawn[1].1.x1 - 130.0).abs() < 1e-9);
}

#[test]
fn a_paths_tips_face_along_it() {
    let mut world = World::new();
    // Straight up (y up), so the head points up the screen.
    world.add(
        Path::new(kurbo::BezPath::from_vec(vec![
            kurbo::PathEl::MoveTo((0.0, 0.0).into()),
            kurbo::PathEl::LineTo((0.0, 40.0).into()),
        ]))
        .start_tip(Tip::triangle(10.0, 1.0))
        .end_tip(Tip::triangle(10.0, 1.0)),
    );
    world.update();
    let drawn = bounds(&world);
    assert_eq!(drawn.len(), 3);
    let (start, end) = (drawn[1].1, drawn[2].1);
    assert!(
        (start.y1 - 50.0).abs() < 1e-9
            && (start.y0 - 40.0).abs() < 1e-9
    );
    assert!(
        (end.y0 - 10.0).abs() < 1e-9 && (end.y1 - 20.0).abs() < 1e-9
    );
    assert!(near(
        drawn[0].1,
        kurbo::Rect::new(100.0, 20.0, 100.0, 40.0)
    ));
}

#[test]
fn a_filled_paths_fill_covers_what_its_tips_cut_from_the_stroke() {
    let mut world = World::new();
    world.add(
        Path::new(kurbo::BezPath::from_vec(vec![
            kurbo::PathEl::MoveTo((0.0, 0.0).into()),
            kurbo::PathEl::LineTo((60.0, 0.0).into()),
            kurbo::PathEl::LineTo((60.0, 20.0).into()),
        ]))
        .fill(Color::WHITE)
        .end_tip(Tip::circle(4.0)),
    );
    world.update();
    assert_eq!(kinds(&world), ["path", "path", "circle"]);
}

#[test]
fn tips_that_do_not_fit_shrink_together() {
    let mut world = World::new();
    world.add(
        Line::new((0.0, 0.0), (10.0, 0.0))
            .start_tip(Tip::triangle(10.0, 1.0))
            .end_tip(Tip::triangle(10.0, 1.0)),
    );
    world.update();
    // 20 units of tips on a 10-unit line: each drawn at half size, meeting
    // in the middle with no shaft between them.
    assert_eq!(kinds(&world), ["outline", "outline"]);
}

#[test]
fn a_reused_painter_rebuilds_a_reshaped_tip() {
    let mut world = World::new();
    let line = world.add(
        Line::new((0.0, 0.0), (60.0, 0.0))
            .end_tip(Tip::rounded_triangle(10.0, 1.0, 1.0)),
    );
    world.update();
    let mut painter = Painter::default();
    // The shaft's end, and the tip's back edge, in pixels.
    let mut ends = |world: &World| {
        let mut list = DisplayList::new();
        painter.paint(world, VIEW, &mut list);
        let mut shaft_end = None;
        let mut back = f64::INFINITY;
        for item in list.items() {
            match item {
                Item::Segment {
                    transform, shape, ..
                } => shaft_end = Some(transform * shape.p1),
                Item::Outline {
                    transform,
                    elements,
                    ..
                } => {
                    let path =
                        kurbo::BezPath::from_vec(elements.to_vec());
                    back = (transform * path).control_box().x0;
                }
                _ => {}
            }
        }
        (shaft_end.expect("a segment"), back)
    };
    assert_eq!(ends(&world), (ORIGIN + (50.0, 0.0), 150.0));
    if let Some(head) = &mut world[line].end_tip {
        head.size = 20.0;
    }
    world.update();
    assert_eq!(ends(&world), (ORIGIN + (40.0, 0.0), 140.0));
}

#[test]
fn tips_are_styled_by_their_line() {
    let blue = Color::from_rgb8(0, 0, 255);
    let mut world = World::new();
    let line = world.add(
        Line::new((0.0, 0.0), (60.0, 0.0))
            .stroke(blue, 3.0)
            .start_tip(Tip::circle(4.0))
            .end_tip(Tip::chevron(8.0, 1.0)),
    );
    *world.opacity_mut(line).unwrap() = 0.5;
    world.update();
    let mut list = DisplayList::new();
    Painter::default().paint(&world, VIEW, &mut list);
    let mut seen = 0;
    for item in list.items() {
        match item {
            // The line's colour and opacity.
            Item::Circle { paint, .. } => {
                assert_eq!(
                    paint.fill,
                    Some(blue.with_alpha(0.5).into())
                );
                seen += 1;
            }
            // The line's colour, width, caps and joins.
            Item::Outline { paint, .. } => {
                let stroke =
                    paint.stroke.expect("a chevron is a stroke");
                assert_eq!(stroke.color, blue.with_alpha(0.5));
                assert_eq!(stroke.style.width, 3.0);
                assert_eq!(stroke.style.start_cap, Cap::Round);
                assert_eq!(paint.fill, None);
                seen += 1;
            }
            _ => {}
        }
    }
    assert_eq!(seen, 2);
}

#[test]
fn a_line_transform_moves_its_points_but_not_its_width() {
    let mut world = World::new();
    let line = world.add(Line::new((0.0, 0.0), (10.0, 0.0)));
    *world.transform_mut(line).unwrap() = Transform {
        position: Point::new(5.0, 0.0),
        scale: 2.0,
        rotation: 0.0,
    };
    world.update();
    let (start, end) = shaft(&world);
    assert_eq!(
        (start, end),
        (ORIGIN + (5.0, 0.0), ORIGIN + (25.0, 0.0))
    );
    let list = paint(&world);
    let Some(Item::Segment { stroke, .. }) = list.items().next()
    else {
        panic!("a segment");
    };
    assert_eq!(stroke.style.width, 1.0);
}

#[test]
fn a_dashed_line_can_reach_any_length() {
    // How many dash lengths the line is drawn with, if it is drawn.
    let dashes = |end: f64| {
        let mut line = Line::new((0.0, 0.0), (end, 0.0))
            .stroke(Color::BLACK, 2.0);
        line.line_dash = Arc::from([1.0, 1.0]);
        let mut world = World::new();
        world.add(line);
        world.update();
        let mut list = DisplayList::new();
        Painter::default().paint(&world, VIEW, &mut list);
        list.items().find_map(|item| match item {
            Item::Segment { stroke, .. } => {
                Some(stroke.style.dash_pattern.len())
            }
            _ => None,
        })
    };
    assert_eq!(dashes(1_000.0), Some(2));
    assert_eq!(dashes(1e9), Some(0));
    assert_eq!(dashes(f64::INFINITY), None);
    assert_eq!(dashes(f64::NAN), None);
}

#[test]
fn fixed_strokes_stay_as_wide_as_unscaled_under_their_object_and_camera()
 {
    let red = Color::from_rgb8(255, 0, 0);
    // Two pixels per canvas unit, a camera showing twice as much, and a
    // group four times as large: its strokes draw twice as wide unfixed.
    let view = View {
        scale_factor: 2.0,
        ..VIEW
    };
    let mut world = World::new();
    world.add(Camera.scale(2.0));
    let group = world.add(Group.scale(4.0));
    world.add_to(group, Circle::new(5.0).stroke(red, 2.0));
    let mut line =
        Line::new((0.0, 0.0), (10.0, 0.0)).stroke(red, 2.0);
    line.line_dash = Arc::from([3.0, 1.0]);
    line.dash_offset = 1.0;
    world.add_to(group, line);
    world.add(Circle::new(5.0).stroke(red, 2.0));
    // Pixels across each stroke, its dashes and its dash offset.
    let widths = |world: &mut World| {
        world.update();
        let mut list = DisplayList::new();
        Painter::default().paint(world, view, &mut list);
        list.items()
            .filter_map(|item| match item {
                Item::Circle {
                    transform, paint, ..
                } => Some((transform, paint.stroke?.style.clone())),
                Item::Segment {
                    transform, stroke, ..
                } => Some((transform, stroke.style.clone())),
                _ => None,
            })
            .map(|(transform, style)| {
                let scale = transform.determinant().sqrt();
                (
                    style.width * scale,
                    style
                        .dash_pattern
                        .iter()
                        .map(|l| l * scale)
                        .collect(),
                    style.dash_offset * scale,
                )
            })
            .collect::<Vec<(f64, Vec<f64>, f64)>>()
    };
    let unfixed = (2.0, vec![], 0.0);
    assert_eq!(
        widths(&mut world),
        [
            (8.0, vec![], 0.0),
            (8.0, vec![12.0, 4.0], 4.0),
            unfixed.clone()
        ]
    );
    world.set_fixed_strokes(group, true);
    assert_eq!(
        widths(&mut world),
        [(4.0, vec![], 0.0), (4.0, vec![6.0, 2.0], 2.0), unfixed]
    );
    // A child added later inherits it too.
    world.add_to(group, Circle::new(5.0).stroke(red, 2.0));
    assert_eq!(widths(&mut world)[2].0, 4.0);
    world.set_fixed_strokes(group, false);
    assert_eq!(widths(&mut world)[0].0, 8.0);
    assert_eq!(widths(&mut world)[2].0, 8.0);
}

#[test]
fn a_path_paints_its_fill_and_stroke_and_skips_when_neither_shows() {
    let geometry = || {
        let mut geometry = kurbo::BezPath::new();
        geometry.move_to((0.0, 0.0));
        geometry.line_to((10.0, 0.0));
        geometry.line_to((10.0, 10.0));
        geometry
    };
    let green = Color::from_rgb8(0, 200, 0);
    let mut world = World::new();
    let filled = world.add(Path::new(geometry()).fill(green));
    world[filled].stroke_color = Color::TRANSPARENT;
    world.add(
        Path::new(geometry()).fill(green).stroke(Color::WHITE, 2.0),
    );
    world.add(Path::new(geometry()).stroke(Color::TRANSPARENT, 2.0));
    world.update();
    let list = paint(&world);
    let paints: Vec<_> = list
        .items()
        .filter_map(|item| match item {
            Item::Path { paint, .. } => {
                Some((paint.fill, paint.stroke.map(|s| s.color)))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        paints,
        [
            (Some(green.into()), None),
            (Some(green.into()), Some(Color::WHITE))
        ]
    );
}

#[test]
fn gradients_are_placed_in_each_shapes_own_space_and_faded() {
    // Running up the shape's own y axis, 10 units long.
    let rising = Arc::new(
        Gradient::new_linear((0.0, 0.0), (0.0, 10.0))
            .with_stops([Color::BLACK, Color::WHITE]),
    );
    let mut world = World::new();
    let objects: [NodeId; 4] = [
        world.add(Rectangle::new(4.0, 4.0)).into(),
        world.add(Circle::new(4.0)).into(),
        world.add(Triangle::new(4.0, 1.0)).into(),
        world
            .add(Path::new(kurbo::BezPath::from_vec(vec![
                kurbo::PathEl::MoveTo(Point::ZERO),
                kurbo::PathEl::LineTo(Point::new(4.0, 4.0)),
            ])))
            .into(),
    ];
    for node in objects {
        *world.gradient_mut(node).unwrap() = Some(rising.clone());
        world.transform_mut(node).unwrap().scale = 2.0;
        *world.opacity_mut(node).unwrap() = 0.5;
    }
    world.update();
    let list = paint(&world);
    let fills: Vec<_> = list
        .items()
        .filter_map(|item| match item {
            Item::Rect {
                transform, paint, ..
            }
            | Item::Circle {
                transform, paint, ..
            }
            | Item::Outline {
                transform, paint, ..
            }
            | Item::Path {
                transform, paint, ..
            } => Some((transform, paint.fill)),
            _ => None,
        })
        .collect();
    assert_eq!(fills.len(), 4);
    let faded = (*rising).clone().multiply_alpha(0.5);
    for (transform, fill) in fills {
        let Some(Fill::Gradient {
            gradient,
            transform: to_shape,
        }) = fill
        else {
            panic!("a gradient fill, got {fill:?}");
        };
        assert_eq!(*gradient, faded);
        // The gradient's end, 10 units up the object scaled by 2, is 20
        // pixels above the object's centre on screen.
        let end = transform * to_shape * Point::new(0.0, 10.0);
        assert!(
            (end - Point::new(ORIGIN.x, ORIGIN.y - 20.0)).hypot()
                < 1e-9,
            "the gradient's end is at {end:?}"
        );
    }
}

#[test]
fn a_clip_opens_around_its_subtree_and_nests() {
    let mut world = World::new();
    let outer = world.add(Group);
    world.set_clip(
        outer,
        Some(Clip::new(kurbo::Rect::new(0.0, 0.0, 50.0, 50.0))),
    );
    world.add_to(outer, Circle::new(1.0));
    let inner = world.add_to(outer, Rectangle::new(4.0, 4.0));
    world.set_clip(
        inner,
        Some(Clip::new(kurbo::Rect::new(0.0, 0.0, 2.0, 2.0))),
    );
    world.add_to(inner, Circle::new(1.0));
    world.add_to(outer, Circle::new(1.0));
    world.add(Circle::new(1.0));
    world.update();
    assert_eq!(
        kinds(&world),
        [
            "push_clip",
            "circle",
            // A clipped object is drawn within its own clip.
            "push_clip",
            "rect",
            "circle",
            "pop_clip",
            "circle",
            "pop_clip",
            "circle",
        ]
    );

    // An inactive clipped subtree opens nothing; one with nothing drawn
    // in it neither.
    world.set_active(inner, false);
    world.set_clip(outer, None);
    let empty = world.add(Group);
    world.set_clip(
        empty,
        Some(Clip::new(kurbo::Rect::new(0.0, 0.0, 1.0, 1.0))),
    );
    world.update();
    assert_eq!(kinds(&world), ["circle", "circle", "circle"]);
}

#[test]
fn a_mask_brackets_its_subtree_inside_its_nodes_clip() {
    let mut world = World::new();
    let outer = world.add(Group);
    world.set_mask(
        outer,
        Some(
            Mask::rect(kurbo::Rect::new(0.0, 0.0, 50.0, 50.0))
                .feather(8.0),
        ),
    );
    world.set_clip(
        outer,
        Some(Clip::new(kurbo::Rect::new(0.0, 0.0, 40.0, 40.0))),
    );
    world.add_to(outer, Circle::new(1.0));
    let inner = world.add_to(outer, Group);
    world.set_mask(
        inner,
        Some(
            Mask::rect(kurbo::Rect::new(0.0, 0.0, 5.0, 5.0))
                .inverted(),
        ),
    );
    world.add_to(inner, Circle::new(1.0));
    let after = world.add(Circle::new(1.0));
    world.update();
    assert_eq!(
        kinds(&world),
        [
            "push_clip",
            "push_mask",
            "circle",
            "push_mask",
            "circle",
            "pop_mask",
            "pop_mask",
            "pop_clip",
            "circle",
        ]
    );
    // One left open at the end of the frame is closed as a mask.
    world.set_clip(outer, None);
    world.set_mask(inner, None);
    world.remove(after);
    world.update();
    assert_eq!(
        kinds(&world),
        ["push_mask", "circle", "circle", "pop_mask"]
    );
}

#[test]
fn a_mask_is_placed_in_its_nodes_own_space() {
    let mut world = World::new();
    let group = world.add(Group.position((10.0, 20.0)).scale(2.0));
    // 5 units right and 3 up of the group, scaled by 2, soft along x.
    let mask = Mask::rect(kurbo::Rect::new(0.0, 0.0, 5.0, 3.0))
        .feather(Feather::xy(2.0, 0.0));
    world.set_mask(group, Some(mask));
    world.add_to(group, Circle::new(1.0));
    world.update();
    let list = paint(&world);
    let Some(Item::PushMask {
        transform,
        mask: painted,
    }) = list.items().next()
    else {
        panic!("a mask first");
    };
    assert_eq!(painted.feather, mask.feather);
    let on_screen = transform.transform_rect_bbox(painted.rect);
    assert_eq!(
        on_screen,
        kurbo::Rect::new(
            ORIGIN.x + 10.0,
            ORIGIN.y - 20.0 - 6.0,
            ORIGIN.x + 20.0,
            ORIGIN.y - 20.0
        )
    );
}

#[test]
fn a_clip_is_placed_in_its_nodes_own_space() {
    let mut world = World::new();
    let group = world.add(Group.position((10.0, 20.0)).scale(2.0));
    // 5 units right and 3 up of the group, scaled by 2.
    world.set_clip(
        group,
        Some(Clip::new(kurbo::Rect::new(0.0, 0.0, 5.0, 3.0))),
    );
    world.add_to(group, Circle::new(1.0));
    world.update();
    let list = paint(&world);
    let Some(Item::PushClip {
        transform,
        shape: ClipShape::RoundedBox(shape),
    }) = list.items().next()
    else {
        panic!("a rectangle clip first");
    };
    let on_screen = transform.transform_rect_bbox(shape.rect());
    // The canvas origin is the view's centre, and y points up there.
    assert_eq!(
        on_screen,
        kurbo::Rect::new(
            ORIGIN.x + 10.0,
            ORIGIN.y - 20.0 - 6.0,
            ORIGIN.x + 20.0,
            ORIGIN.y - 20.0
        )
    );
}

#[test]
fn a_clip_rounds_its_corners_and_a_clip_path_intersects_it() {
    let mut world = World::new();
    let group = world.add(Group.position((10.0, 20.0)));
    world.set_clip(
        group,
        Some(
            Clip::new(kurbo::Rect::new(0.0, 0.0, 5.0, 3.0))
                .with_radius(1.0),
        ),
    );
    // A y-up triangle above the group's origin.
    let mut triangle = kurbo::BezPath::new();
    triangle.move_to((0.0, 0.0));
    triangle.line_to((4.0, 0.0));
    triangle.line_to((0.0, 4.0));
    triangle.close_path();
    world.set_clip_path(group, Some(ClipPath::new(triangle)));
    world.add_to(group, Circle::new(1.0));
    world.update();
    let list = paint(&world);
    assert_eq!(
        kinds(&world),
        ["push_clip", "push_clip", "circle", "pop_clip", "pop_clip"]
    );
    let mut items = list.items();
    let Some(Item::PushClip {
        shape: ClipShape::RoundedBox(rect),
        ..
    }) = items.next()
    else {
        panic!("the rounded clip first");
    };
    assert_eq!(rect.radii().as_single_radius(), Some(1.0));
    let Some(Item::PushClip {
        transform,
        shape: ClipShape::Path(path),
    }) = items.next()
    else {
        panic!("then the clip path");
    };
    // y points up in the group and down on screen.
    assert_eq!(
        transform.transform_rect_bbox(path.bounding_box()),
        kurbo::Rect::new(
            ORIGIN.x + 10.0,
            ORIGIN.y - 20.0 - 4.0,
            ORIGIN.x + 14.0,
            ORIGIN.y - 20.0
        )
    );
    assert_eq!(
        world
            .set_clip_path(group, None)
            .map(|c| c.path.elements().len()),
        Some(4)
    );
}

#[test]
fn a_removed_nodes_clip_goes_with_it() {
    let mut world = World::new();
    let group = world.add(Group);
    world.set_clip(
        group,
        Some(Clip::new(kurbo::Rect::new(0.0, 0.0, 1.0, 1.0))),
    );
    world.update();
    world.clear_changes();
    world.clip_mut(group).expect("a clip").rect.x1 = 2.0;
    assert!(world.is_changed());
    assert!(world.remove(group));
    assert_eq!(world.clip(group), None);
    // The slot is reused without the old clip.
    let next = world.add(Group);
    world.add_to(next, Circle::new(1.0));
    world.update();
    assert_eq!(world.clip(next), None);
    assert_eq!(kinds(&world), ["circle"]);
}

#[test]
fn trimmed_paths_are_kept_until_their_shape_changes() {
    let mut world = World::new();
    let mut geometry = kurbo::BezPath::new();
    geometry.move_to((0.0, 0.0));
    geometry.line_to((10.0, 0.0));
    geometry.line_to((10.0, 10.0));
    let first = world.add(Path::new(geometry.clone()));
    let second = world.add(Path::new(geometry));
    world[second].end = 0.5;
    world.update();
    let mut painter = Painter::default();
    let visible = |painter: &mut Painter, world: &World| {
        let mut list = DisplayList::new();
        painter.paint(world, VIEW, &mut list);
        list.items()
            .filter_map(|item| match item {
                Item::Path { geometry, .. } => Some(geometry.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let before = visible(&mut painter, &world);
    assert_eq!(before.len(), 2);
    let again = visible(&mut painter, &world);
    assert!(Arc::ptr_eq(&before[1], &again[1]), "reused");

    // Removing the first moves the second into its row: the cache
    // notices the different path rather than drawing the old one.
    world.remove(first);
    world.update();
    let after = visible(&mut painter, &world);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].elements().len(), 2, "half the path");
}

#[test]
fn a_child_camera_moves_and_turns_with_its_parent() {
    let mut world = World::new();
    let ship = world.add(Group.position((30.0, 10.0)).rotation(1.0));
    let dot =
        world.add_to(ship, Circle::new(2.0).position((5.0, 0.0)));
    world.add_to(ship, Camera.position((5.0, 0.0)));
    world.update();
    let list = paint(&world);
    let Some(Item::Circle { transform, .. }) = list.items().next()
    else {
        panic!("a circle");
    };
    // The camera rides with the ship, so the dot stays at the centre of
    // the view, unturned.
    assert!((transform * Point::ZERO - ORIGIN).hypot() < 1e-9);
    assert!((transform.as_coeffs()[1]).abs() < 1e-9);
    world.clear_changes();
    *world.background_mut() = Color::BLACK;
    assert!(world.is_changed());
    let _ = dot;
}

#[test]
fn switching_cameras_is_instant() {
    let mut world = World::new();
    world.add(Circle::new(2.0));
    let first = world.add(Camera);
    let second = world.add(Camera.position((10.0, 0.0)).scale(2.0));
    world.update();
    let at = |world: &World| {
        let list = paint(world);
        let Some(Item::Circle { transform, .. }) =
            list.items().next()
        else {
            panic!("a circle");
        };
        transform * Point::ZERO
    };
    assert_eq!(world.camera(), Some(first));
    assert_eq!(at(&world), ORIGIN);
    world.clear_changes();
    world.set_camera(second);
    assert!(world.is_changed());
    assert_eq!(at(&world), ORIGIN - kurbo::Vec2::new(5.0, 0.0));
    // Without a camera the world is shown unmoved.
    world.remove(second);
    world.remove(first);
    world.update();
    assert_eq!(world.camera(), None);
    assert_eq!(at(&world), ORIGIN);
}

fn paint(world: &World) -> DisplayList {
    let mut list = DisplayList::new();
    Painter::default().paint(world, VIEW, &mut list);
    list
}

#[test]
fn draws_in_tree_order_with_inherited_transform_and_opacity() {
    let mut world = World::new();
    let group = world.add(Group);
    let late = world.add(Circle::new(3.0));
    let child = world.add_to(group, Rectangle::new(10.0, 20.0));
    world.transform_mut(group).unwrap().position.x = 50.0;
    *world.opacity_mut(group).unwrap() = 0.5;
    world.update();
    let list = paint(&world);
    let items: Vec<Item<'_>> = list.items().collect();
    assert_eq!(items.len(), 2);
    let Item::Rect {
        transform,
        shape,
        paint,
    } = items[0]
    else {
        panic!("the child is drawn first, right after its group");
    };
    // The canvas origin is the view's centre; the group moved it 50 right.
    assert_eq!(transform * Point::ZERO, Point::new(150.0, 50.0));
    assert_eq!(shape.width(), 10.0);
    assert_eq!(paint.fill, Some(Color::WHITE.with_alpha(0.5).into()));
    assert!(matches!(items[1], Item::Circle { .. }));
    let _ = (late, child);
}

/// The radii of the circles painted, in order.
fn radii(world: &World) -> Vec<f64> {
    paint(world)
        .items()
        .filter_map(|item| match item {
            Item::Circle { shape, .. } => Some(shape.radius),
            _ => None,
        })
        .collect()
}

#[test]
fn an_inactive_object_leaves_with_its_subtree_and_returns_in_place() {
    let mut world = World::new();
    world.add(Circle::new(1.0));
    let group = world.add(Group);
    let inner = world.add_to(group, Circle::new(2.0));
    world.add_to(inner, Circle::new(3.0));
    world.add(Circle::new(4.0));
    world.set_active(group, false);
    world.update();
    assert_eq!(radii(&world), [1.0, 4.0]);
    assert_eq!(world.active(group), Some(&false));
    assert_eq!(world.active(inner), Some(&true));

    // Moved while inactive, it isn't recomputed until it returns, then
    // comes back where it now is.
    world.transform_mut(group).unwrap().position.x = 10.0;
    world.update();
    let x = world.world_transform(inner).unwrap() * Point::ZERO;
    assert_eq!(x.x, 0.0);
    world.set_active(group, true);
    assert!(world.is_changed() && !world.is_current());
    world.update();
    assert_eq!(radii(&world), [1.0, 2.0, 3.0, 4.0]);
    let x = world.world_transform(inner).unwrap() * Point::ZERO;
    assert_eq!(x.x, 10.0);

    // Removal moves rows; whether each is active moves with them.
    world.remove(group);
    assert_eq!(world.active(inner), None);
    let late = world.add(Circle::new(5.0));
    world.set_active(late, false);
    world.update();
    assert_eq!(radii(&world), [1.0, 4.0]);
}

#[test]
fn an_inactive_subtree_waits_for_its_ancestors_and_every_update_path()
{
    let mut world = World::new();
    let root = world.add(Group);
    let mid = world.add_to(root, Group);
    let leaf =
        world.add_to(mid, Circle::new(1.0).position((1.0, 0.0)));
    // Enough other objects that one write takes the per-row path and
    // writing all of them the full pass.
    let others: Vec<_> =
        (0..20).map(|_| world.add(Circle::new(1.0))).collect();
    world.update();
    world.set_active(mid, false);
    world.update();
    let leaf_x = |world: &World| {
        (world.world_transform(leaf).unwrap() * Point::ZERO).x
    };

    // Per row: the root moves; the inactive subtree stays put.
    world.transform_mut(root).unwrap().position.x = 10.0;
    world.update();
    assert_eq!(leaf_x(&world), 1.0);
    // Full pass: the same.
    world.transform_mut(root).unwrap().position.x = 20.0;
    for &id in &others {
        world.transform_mut(id).unwrap().position.y = 1.0;
    }
    world.update();
    assert_eq!(leaf_x(&world), 1.0);
    // A write under an inactive ancestor lands, but isn't drawn.
    world.transform_mut(leaf).unwrap().position.x = 2.0;
    world.update();
    assert_eq!(world.drawn().count(), others.len());

    // Activating catches the whole subtree up.
    world.set_active(mid, true);
    world.update();
    assert_eq!(leaf_x(&world), 22.0);
    // Starting inactive is the same as deactivating at once.
    let late = world.add_to(root, Circle::new(1.0).active(false));
    world.update();
    assert_eq!(world.active(late), Some(&false));
    world.set_active(late, true);
    world.update();
    assert_eq!(
        (world.world_transform(late).unwrap() * Point::ZERO).x,
        20.0
    );
}

#[test]
fn a_large_subtree_updates_only_its_active_rows() {
    let mut world = World::new();
    world.add(Circle::new(1.0));
    let row = world.add(Group);
    // More children than are walked one by one, every third inactive,
    // with grandchildren under some of each.
    let children: Vec<_> = (0..300)
        .map(|index| {
            let child = world.add_to(row, Circle::new(1.0));
            if index % 7 == 0 {
                world.add_to(
                    child,
                    Circle::new(1.0).position((1.0, 0.0)),
                );
            }
            child
        })
        .collect();
    world.add(Circle::new(1.0));
    world.update();
    for &child in children.iter().step_by(3) {
        world.set_active(child, false);
    }
    world.update();
    world.transform_mut(row).unwrap().position.x = 10.0;
    world.update();
    let x = |world: &World, id: crate::Id<Circle>| {
        (world.world_transform(id).unwrap() * Point::ZERO).x
    };
    for (index, &child) in children.iter().enumerate() {
        let expected = if index % 3 == 0 { 0.0 } else { 10.0 };
        assert_eq!(x(&world, child), expected, "child {index}");
    }
    for &child in children.iter().step_by(3) {
        world.set_active(child, true);
    }
    world.update();
    for &child in &children {
        assert_eq!(x(&world, child), 10.0);
    }
}

#[test]
fn a_rectangle_scales_its_size_but_not_its_stroke() {
    let mut world = World::new();
    let bar = world
        .add(Rectangle::new(10.0, 10.0).stroke(Color::BLACK, 2.0));
    world.transform_mut(bar).unwrap().scale = 3.0;
    world.update();
    let list = paint(&world);
    let Some(Item::Rect { shape, paint, .. }) = list.items().next()
    else {
        panic!("one rectangle");
    };
    assert_eq!(shape.width(), 30.0);
    assert_eq!(paint.stroke.unwrap().style.width, 2.0);
}

#[test]
fn invisible_objects_draw_nothing() {
    let mut world = World::new();
    let dot = world.add(Circle::new(3.0));
    world.add(Circle::new(0.0));
    *world.opacity_mut(dot).unwrap() = 0.0;
    world.update();
    assert_eq!(paint(&world).len(), 0);
}

#[test]
#[should_panic(expected = "call World::update")]
fn painting_a_changed_world_without_updating_panics() {
    let mut world = World::new();
    world.add(Circle::new(3.0));
    paint(&world);
}

#[test]
fn a_gradient_fills_until_cleared_and_goes_with_its_node() {
    let rising = Arc::new(
        Gradient::new_linear((0.0, 0.0), (0.0, 10.0))
            .with_stops([Color::BLACK, Color::WHITE]),
    );
    let mut world = World::new();
    let [kept, removed] =
        [(); 2].map(|()| NodeId::from(world.add(Circle::new(4.0))));
    for node in [kept, removed] {
        *world.gradient_mut(node).unwrap() = Some(rising.clone());
    }
    world.remove(removed);
    assert_eq!(world.gradient(removed), None);
    let fill = |world: &mut World| {
        world.update();
        let list = paint(world);
        let fills: Vec<bool> = list
            .items()
            .filter_map(|item| match item {
                Item::Circle { paint, .. } => Some(matches!(
                    paint.fill,
                    Some(Fill::Gradient { .. })
                )),
                _ => None,
            })
            .collect();
        fills
    };
    assert_eq!(fill(&mut world), [true]);
    *world.gradient_mut(kept).unwrap() = None;
    assert_eq!(world.gradient(kept), Some(&None));
    assert_eq!(fill(&mut world), [false], "the fill colour again");
}

/// Each shadow painted: whether it's inset, how far its offset moves it
/// on screen, its blur and spread there, and its opacity.
fn shadows_painted(
    world: &World,
) -> Vec<(bool, kurbo::Vec2, f64, f64, f32)> {
    paint(world)
        .items()
        .filter_map(|item| match item {
            Item::BoxShadow {
                transform,
                shape,
                shadow,
            } => {
                let at = shape.center();
                Some((
                    shadow.inset,
                    transform * (at + shadow.offset) - transform * at,
                    shadow.blur,
                    shadow.spread,
                    shadow.color.components[3],
                ))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn box_shadows_go_around_the_fill_and_fall_y_up_with_their_object() {
    let mut world = World::new();
    let card = world.add(Rectangle::new(40.0, 20.0).radius(4.0));
    world[card].stroke_color = Color::WHITE;
    world[card].stroke_width = 2.0;
    let dot = world.add(Circle::new(10.0));
    world.update();
    // Without shadows, one item each.
    assert_eq!(kinds(&world), ["rect", "circle"]);

    let black = Color::BLACK.with_alpha(0.5);
    world.set_shadows(
        card,
        [
            Shadow::new(black)
                .offset((0.0, -5.0))
                .blur(4.0)
                .spread(1.0),
            Shadow::new(Color::WHITE).offset((1.0, 2.0)).inset(),
            Shadow::new(black).blur(2.0),
        ],
    );
    world.set_shadows(
        dot,
        [Shadow::new(black).offset((3.0, -4.0)).blur(6.0)],
    );
    world.transform_mut(card).unwrap().scale = 2.0;
    *world.opacity_mut(card).unwrap() = 0.5;
    world.update();
    // The outer shadows go under the card, the first on top; the inset
    // one splits its fill from its outline.
    assert_eq!(
        kinds(&world),
        [
            "shadow", "shadow", "rect", "shadow", "rect", "shadow",
            "circle"
        ]
    );
    // An offset down the canvas moves the shadow down the screen, scaled
    // and faded with its object.
    assert_eq!(
        shadows_painted(&world),
        [
            (false, kurbo::Vec2::ZERO, 4.0, 0.0, 0.25),
            (false, kurbo::Vec2::new(0.0, 10.0), 8.0, 2.0, 0.25),
            (true, kurbo::Vec2::new(2.0, -4.0), 0.0, 0.0, 0.5),
            (false, kurbo::Vec2::new(3.0, 4.0), 6.0, 0.0, 0.5),
        ]
    );

    // A transparent shadow isn't drawn, and without a visible inset one
    // the card is drawn whole again.
    world.shadows_mut(card).unwrap()[1].color = Color::TRANSPARENT;
    world.update();
    assert_eq!(
        kinds(&world),
        ["shadow", "shadow", "rect", "shadow", "circle"]
    );
    // An empty list removes them.
    world.set_shadows(card, []);
    assert_eq!(world.shadows(card), Some(&[][..]));
    world.update();
    assert_eq!(kinds(&world), ["rect", "shadow", "circle"]);
    world.remove(dot);
    assert_eq!(world.shadows(dot), None);
}

#[test]
fn corners_keep_their_names_through_the_y_flip() {
    let radii = kurbo::RoundedRectRadii::new(1.0, 2.0, 3.0, 0.5);
    let mut world = World::new();
    let group = world.add(Group);
    world.set_clip(
        group,
        Some(
            Clip::new(kurbo::Rect::new(0.0, 0.0, 10.0, 8.0))
                .with_radius(radii),
        ),
    );
    world.add_to(group, Rectangle::new(10.0, 8.0).radius(radii));
    world.update();
    let list = paint(&world);
    let mut items = list.items();
    let Some(Item::PushClip {
        shape: ClipShape::RoundedBox(clip),
        ..
    }) = items.next()
    else {
        panic!("the clip first");
    };
    // Names are as seen, and canvas y up only moves the box.
    assert_eq!(clip.radii(), radii);
    let Some(Item::Rect {
        transform, shape, ..
    }) = items.next()
    else {
        panic!("then the rectangle");
    };
    assert_eq!(shape.radii(), radii);
    assert!(transform.as_coeffs()[3] > 0.0, "drawn without a flip");
}
