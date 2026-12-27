//! `opacity`, `box-shadow`, `outline` and borders through the public
//! API.

use kurbo::{Affine, PathEl, Point, Rect, Size};
use peniko::Color;
use scenery_render::{
    ClipShape, DisplayList, Fill, Item, Paint, RoundedBox, Sink,
};
use scenery_render_vello_cpu::Renderer;
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Align, Gradient, Overflow, Shadow, Side, Styled, Tailwind,
    conic_gradient, linear_gradient, pct, px, radial_gradient, stop,
    var,
};
use scenery_ui::{
    Div, NodeBuilder, PaintCx, ParentBuilder, Widget, custom, div,
    surface, text,
};

const RED: Color = Color::from_rgb8(255, 0, 0);
const BLUE: Color = Color::from_rgb8(0, 0, 255);

mod css {
    scenery_ui::css!(
        "
        .under { border-bottom: 1px solid red; }
        .shaded {
            background: linear-gradient(to top, red, var(--end) 75%),
                repeating-radial-gradient(5px at left, blue, red 10px),
                conic-gradient(blue, 30%, red);
        }
        .sides { border: 2px solid red; border-bottom: 4px solid blue; }
        "
    );
}

fn sized(width: f64, height: f64) -> Div {
    div().width(px(width)).height(px(height))
}

fn harness() -> Harness {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 100.0));
    h
}

/// What is painted, first to last: boxes' fills by their areas, and the
/// rest by what it is.
fn painted(list: &DisplayList) -> Vec<String> {
    let area = |rect: Rect| {
        let Rect { x0, y0, x1, y1 } = rect;
        format!("{x0} {y0} {x1} {y1}")
    };
    list.items()
        .map(|item| match item {
            Item::Rect {
                transform,
                shape,
                paint,
            } => {
                let rect =
                    transform.transform_rect_bbox(shape.rect());
                match paint.stroke {
                    Some(stroke) => format!(
                        "line {} at {}",
                        stroke.style.width,
                        area(rect)
                    ),
                    None => format!("fill {}", area(rect)),
                }
            }
            Item::BoxShadow { shadow, .. } if shadow.inset => {
                format!("inner shadow {}", shadow.blur)
            }
            Item::BoxShadow { shadow, .. } => {
                format!("shadow {}", shadow.blur)
            }
            Item::PushMask { mask, .. } => {
                format!("fade {} {}", mask.opacity, area(mask.rect))
            }
            Item::PopMask => "end".into(),
            Item::Section => "section".into(),
            Item::Outline { .. } => "ring".into(),
            item => format!("{item:?}"),
        })
        .collect()
}

#[test]
fn a_node_and_all_in_it_fade_as_one() {
    let mut h = harness();
    let panel = h.mount(
        sized(50.0, 50.0).background(RED).opacity(0.5).child(
            sized(10.0, 10.0)
                .relative()
                .left(px(45.0))
                .background(BLUE),
        ),
    );
    h.frame();
    assert_eq!(
        painted(&h.paint()),
        [
            "fade 0.5 0 0 55 50",
            "fill 0 0 50 50",
            "fill 45 0 55 10",
            "end"
        ],
        "the mask covers what is outside the box"
    );

    h.ui_mut().set_style(panel, |s| s.opacity(1.0));
    h.frame();
    assert_eq!(painted(&h.paint()).len(), 2, "no mask");
    assert_eq!(
        h.ui().damage(h.window()).bounds(),
        Some(Rect::new(0.0, 0.0, 55.0, 50.0))
    );

    h.ui_mut().set_style(panel, |s| s.opacity(0.0));
    h.frame();
    assert!(painted(&h.paint()).is_empty());
    let hit = h.ui().hit_test(h.window(), (20.0, 20.0).into());
    assert_eq!(hit, Some(panel), "as in CSS, it is still there");
}

#[test]
fn fading_covers_no_more_than_the_window() {
    let mut h = harness();
    h.mount(sized(5000.0, 5000.0).background(RED).opacity(0.5));
    h.frame();
    assert_eq!(painted(&h.paint())[0], "fade 0.5 0 0 200 100");
}

#[test]
fn shadows_are_around_and_inside_the_box_the_first_on_top() {
    let mut h = harness();
    let shadow = |blur: f64| {
        Shadow::new(px(0.0), px(10.0)).blur(px(blur)).color(BLUE)
    };
    let card = h.mount(
        sized(20.0, 20.0)
            .margin(px(30.0))
            .background(RED)
            .box_shadow([
                shadow(1.0),
                shadow(2.0).inset(),
                shadow(3.0),
                shadow(4.0).inset(),
            ]),
    );
    h.frame();
    assert_eq!(
        painted(&h.paint()),
        [
            "shadow 3",
            "shadow 1",
            "fill 30 30 50 50",
            "inner shadow 4",
            "inner shadow 2"
        ]
    );

    // Its old place is drawn again with the shadow that was there.
    h.frame();
    h.ui_mut().set_style(card, |s| s.box_shadow([]));
    h.frame();
    let damage = h.ui().damage(h.window()).bounds().unwrap();
    assert!(damage.y1 >= 60.0, "{damage:?}");
}

/// As the end of a slider's track does when its thumb jumps along it.
#[test]
fn a_shadow_that_moves_and_shrinks_damages_no_more_than_it_covered() {
    let mut h = harness();
    let bar = h.mount(
        sized(100.0, 10.0)
            .margin_top(px(20.0))
            .margin_left(px(20.0))
            .background(RED)
            .box_shadow([Shadow::new(px(0.0), px(0.0))
                .spread(px(2.0))
                .color(BLUE)]),
    );
    h.frame();

    h.ui_mut()
        .set_style(bar, |s| s.margin_left(px(80.0)).width(px(40.0)));
    h.frame();
    let covered = Rect::new(18.0, 18.0, 122.0, 32.0);
    assert_eq!(h.ui().damage(h.window()).bounds(), Some(covered));
}

#[test]
fn an_outline_is_over_the_siblings_and_takes_no_space() {
    let mut h = harness();
    let row = h.mount(
        div()
            .flex()
            .child(
                sized(10.0, 10.0)
                    .background(RED)
                    .outline_width(px(2.0))
                    .outline_offset(px(1.0)),
            )
            .child(sized(10.0, 10.0).background(BLUE)),
    );
    h.frame();
    assert_eq!(
        painted(&h.paint()),
        [
            "fill 0 0 10 10",
            "fill 10 0 20 10",
            "line 2 at -2 -2 12 12"
        ]
    );

    let first = h.ui().children(row).next().unwrap();
    h.ui_mut().set_style(first, |s| s.outline_color(BLUE));
    h.frame();
    assert_eq!(
        h.ui().damage(h.window()).bounds(),
        Some(Rect::new(0.0, 0.0, 13.0, 13.0)),
        "all of the line in the window"
    );
}

#[test]
fn sides_of_a_border_have_their_own_widths() {
    let mut h = harness();
    let mount = |h: &mut Harness, radius: f64| {
        h.mount(
            sized(20.0, 20.0)
                .border_color(RED)
                .border_bottom_width(px(1.0))
                .border_left_width(px(3.0))
                .border_radius(px(radius)),
        )
    };
    let sharp = mount(&mut h, 0.0);
    h.frame();
    assert_eq!(
        painted(&h.paint()),
        ["fill 0 19 20 20", "fill 0 0 3 19"]
    );
    h.ui_mut().remove(sharp).unwrap();
    mount(&mut h, 5.0);
    h.frame();
    assert_eq!(painted(&h.paint()), ["ring"]);
}

/// The colour each filled path has, and the corners of its parts, or
/// whether it is cut to those.
fn filled_paths(list: &DisplayList) -> Vec<String> {
    let tenths = |v: f64| (v * 10.0).round() / 10.0;
    let at = |p: &Point| format!("{},{}", tenths(p.x), tenths(p.y));
    let points = |path: &[PathEl]| {
        let points = path.iter().filter_map(|part| match part {
            PathEl::MoveTo(p) => Some(format!("from {}", at(p))),
            PathEl::LineTo(p) => Some(at(p)),
            _ => None,
        });
        points.collect::<Vec<_>>().join(" ")
    };
    list.items()
        .filter_map(|item| match item {
            Item::Outline {
                elements, paint, ..
            } => {
                let color = if paint.fill == Some(RED.into()) {
                    "red"
                } else {
                    "blue"
                };
                let curved = elements
                    .iter()
                    .any(|part| matches!(part, PathEl::CurveTo(..)));
                Some(if curved {
                    format!("{color} ring")
                } else {
                    format!("{color} {}", points(elements))
                })
            }
            Item::PushClip {
                shape: ClipShape::Path(path),
                ..
            } => Some(format!("in {}", points(path.elements()))),
            _ => None,
        })
        .collect()
}

#[test]
fn a_border_on_one_side_leaves_the_others() {
    let mut h = harness();
    h.mount(sized(20.0, 20.0).class(css::under));
    h.frame();
    assert_eq!(painted(&h.paint()), ["fill 0 19 20 20"]);
}

#[test]
fn sides_of_a_border_have_their_own_colours() {
    let mut h = harness();
    let sharp = h.mount(sized(20.0, 20.0).class(css::sides));
    h.frame();
    // Those of one colour as one, and each meeting the next at a slant.
    assert_eq!(
        filled_paths(&h.paint()),
        [
            "red from 0,0 20,0 18,2 2,2 from 20,0 20,20 18,16 18,2 \
             from 0,20 0,0 2,2 2,16",
            "blue from 20,20 0,20 2,16 18,16",
        ]
    );
    h.ui_mut().remove(sharp).unwrap();
    let round =
        sized(20.0, 20.0).class(css::sides).border_radius(px(8.0));
    h.mount(round.border_right_color(Color::TRANSPARENT));
    h.frame();
    // Cut where the sides meet, further in than their widths, as the
    // corners are.
    let paths = filled_paths(&h.paint());
    assert_eq!(paths.len(), 4, "{paths:?}");
    assert_eq!((&*paths[1], &*paths[3]), ("red ring", "blue ring"));
    assert_eq!(paths[2], "in from 20,20 0,20 6.7,6.7 13.3,6.7");
}

#[test]
fn a_clip_cuts_off_the_outlines_in_it() {
    let mut h = harness();
    h.mount(sized(20.0, 20.0).overflow(Overflow::Hidden).child(
        sized(20.0, 20.0).background(RED).outline_width(px(4.0)),
    ));
    h.frame();
    let painted = painted(&h.paint());
    assert_eq!(painted.len(), 4, "{painted:?}");
    assert_eq!(painted[2], "line 4 at -2 -2 22 22");
    assert_eq!(painted[3], "PopClip");
}

/// Rounding a box to whole pixels may leave it narrower than the text it
/// was made to fit, which is no reason to wrap it.
#[test]
fn labels_stay_on_one_line_wherever_their_pixels_fall() {
    let mut app = Harness::new();
    app.resize(Size::new(400.0, 2_000.0));
    let row =
        div().flex().flex_col().align_items(Align::Start).child(
            (0..40).map(|n| {
                div()
                    .padding_left(px(f64::from(n) * 0.13))
                    .child(text(format!("a few words {n}")))
            }),
        );
    app.mount(row);
    app.frame();
    let list = app.paint();
    let lines = list
        .items()
        .filter(|item| matches!(item, Item::Glyphs { .. }))
        .count();
    assert_eq!(lines, 40, "one run of glyphs for each label");
}

/// How many gradients fill each box, or its colour.
fn fills(list: &DisplayList) -> Vec<String> {
    list.items()
        .filter_map(|item| match item {
            Item::Rect { paint, .. } => paint.fill,
            _ => None,
        })
        .map(|fill| match fill {
            Fill::Solid(color) => {
                format!("{:?}", color.to_rgba8().to_u8_array())
            }
            Fill::Gradient { .. } => "gradient".into(),
            Fill::Gradients(several) => {
                format!("{} gradients", several.len())
            }
        })
        .collect()
}

#[test]
fn gradients_are_over_the_colour_as_one_fill() {
    let mut h = harness();
    let fade = || linear_gradient([RED, Color::TRANSPARENT]);
    h.mount(sized(10.0, 10.0).background(BLUE));
    h.mount(sized(10.0, 10.0).background(fade()));
    h.mount(sized(10.0, 10.0).background((fade(), BLUE)));
    h.mount(sized(10.0, 10.0).background([fade(), fade()]));
    // One without its variable is none at all.
    let broken = linear_gradient((RED, var("nowhere")));
    h.mount(sized(10.0, 10.0).background((broken, BLUE)));
    h.frame();
    let list = h.paint();
    let blue = "[0, 0, 255, 255]";
    assert_eq!(
        fills(&list),
        [blue, "gradient", "gradient", "2 gradients", blue]
    );
    // The colour is in the stops, which nothing shows through.
    let opaque =
        list.items()
            .filter_map(|item| match item {
                Item::Rect { paint, .. } => match paint.fill {
                    Some(Fill::Gradient { gradient, .. }) => {
                        Some(gradient.stops.iter().all(|stop| {
                            stop.color.components[3] == 1.0
                        }))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect::<Vec<_>>();
    assert_eq!(opaque, [false, true]);
}

#[test]
fn a_gradient_is_placed_inside_the_border_and_drawn_under_it() {
    let mut h = harness();
    h.mount(
        sized(40.0, 40.0)
            .border_width((px(4.0), px(0.0), px(6.0)))
            .border_color(RED)
            .background(linear_gradient([RED, BLUE])),
    );
    h.frame();
    let list = h.paint();
    let line = list.items().find_map(|item| match item {
        Item::Rect {
            transform,
            shape,
            paint,
        } => match paint.fill {
            Some(Fill::Gradient { gradient, .. }) => {
                let peniko::GradientKind::Linear(line) =
                    gradient.kind
                else {
                    panic!("a linear one");
                };
                let area =
                    transform.transform_rect_bbox(shape.rect());
                Some((area.y0, area.y1, line.start.y, line.end.y))
            }
            _ => None,
        },
        _ => None,
    });
    assert_eq!(line, Some((0.0, 40.0, 4.0, 34.0)));
}

#[test]
fn a_stylesheets_gradients_are_those_set_in_rust() {
    let mut h = harness();
    let sheet = h.mount(div().class(css::shaded));
    let rust: [Gradient; 3] = [
        linear_gradient((RED, stop(var("end")).at(pct(75.0))))
            .to(Side::Top)
            .into(),
        radial_gradient((BLUE, stop(RED).at(px(10.0))))
            .size(px(5.0))
            .at(pct(0.0), pct(50.0))
            .repeating()
            .into(),
        conic_gradient((BLUE, pct(30.0), RED)).into(),
    ];
    let node = h.mount(div().background(rust));
    let root = h.root();
    h.ui_mut().set_style(root, |s| s.set_var(var("end"), BLUE));
    h.frame();
    let image = |id| {
        let style = h.ui().style(id).expect("a live node");
        style.background_image.clone().expect("it has some")
    };
    assert_eq!(image(sheet).len(), 3);
    assert_eq!(image(sheet), image(node));
}

#[test]
fn a_colour_alone_takes_gradients_away_and_one_property_doesnt() {
    let mut h = harness();
    let fade = || linear_gradient([RED, BLUE]);
    let whole = sized(9.0, 9.0).background(fade());
    let whole = h.mount(whole.hover(|s| s.background(RED)));
    let part = sized(9.0, 9.0).background(fade());
    let part = h.mount(part.hover(|s| s.background_color(RED)));
    let has = |h: &mut Harness, id, y: f64| {
        h.move_to((5.0, y));
        h.frame();
        let style = h.ui().style(id).expect("a live node");
        (style.background_color, style.background_image.is_some())
    };
    assert_eq!(has(&mut h, whole, 5.0), (Some(RED), false));
    assert_eq!(has(&mut h, whole, 14.0), (None, true));
    assert_eq!(has(&mut h, part, 14.0), (Some(RED), true));
}

/// A line across a track, unless it is nowhere.
struct Playhead(Option<f64>);

impl Playhead {
    fn line(&self, size: Size) -> Option<Rect> {
        self.0
            .map(|x| Rect::new(x - 1.0, 0.0, x + 1.0, size.height))
    }

    /// Goes to `x`, and returns what that changes.
    fn go(&mut self, x: Option<f64>, size: Size) -> Vec<Rect> {
        let was = self.line(size);
        self.0 = x;
        was.into_iter().chain(self.line(size)).collect()
    }
}

impl Widget for Playhead {
    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        if let Some(line) = self.line(cx.size()) {
            let paint = Paint {
                fill: Some(RED.into()),
                stroke: None,
            };
            let line = RoundedBox::sharp(line);
            list.rect(Affine::IDENTITY, line, paint);
        }
    }
}

/// The pixels of `h`'s window, with only what draws in `areas` painted.
fn pixels(h: &Harness, areas: &[Rect]) -> Vec<[u8; 4]> {
    let (size, _) = h.ui().viewport(h.window());
    let (width, height) = (size.width as u16, size.height as u16);
    let mut renderer = Renderer::new(width, height);
    h.ui()
        .paint_areas(h.window(), areas, &mut renderer, |_, _| {});
    let mut rgba =
        vec![[0; 4]; usize::from(width) * usize::from(height)];
    renderer.render(Color::WHITE, rgba.as_flattened_mut());
    rgba
}

#[test]
fn drawing_only_what_a_widget_changed_is_the_same_as_drawing_it_all()
{
    let mut h = harness();
    // Over one thing and under another, faded, and between pixels.
    h.mount(sized(90.0, 40.0).background(BLUE));
    let track = h.mount(
        custom(Playhead(None))
            .width(px(150.0))
            .height(px(60.0))
            .absolute()
            .top(px(10.0))
            .left(px(20.0))
            .opacity(0.5),
    );
    h.mount(
        sized(30.0, 90.0)
            .background(BLUE)
            .absolute()
            .top(px(0.0))
            .left(px(70.0)),
    );
    h.frame();
    let window = h.ui().viewport(h.window()).0.to_rect();
    let width = window.width() as usize;
    let mut shown = pixels(&h, &[window]);
    for at in [
        Some(5.3),
        Some(40.0),
        Some(52.7),
        Some(149.6),
        // It leaves nothing behind.
        None,
        Some(80.25),
        Some(80.75),
    ] {
        h.ui_mut()
            .update_widget(track, |playhead: &mut Playhead, size| {
                playhead.go(at, size)
            });
        h.frame();
        let damage = h.ui().damage(h.window()).rects();
        // To whole pixels, as a presenter does.
        let areas: Vec<Rect> =
            damage.iter().map(|area| area.expand()).collect();
        let covered: f64 = areas.iter().map(Rect::area).sum();
        assert!(covered <= 6.0 * 60.0, "{at:?}: only its two lines");
        let part = pixels(&h, &areas);
        for area in &areas {
            for y in area.y0 as usize..area.y1 as usize {
                let row = y * width;
                let row =
                    row + area.x0 as usize..row + area.x1 as usize;
                shown[row.clone()].copy_from_slice(&part[row]);
            }
        }
        assert!(shown == pixels(&h, &[window]), "at {at:?}");
    }
}

#[test]
fn a_change_from_outside_is_only_where_it_is_said_to_be() {
    let mut h = harness();
    let movie = h.mount(surface().width(px(100.0)).height(px(50.0)));
    h.frame();
    let damage =
        |h: &Harness| h.ui().damage(h.window()).rects().to_vec();
    let part = Rect::new(5.0, 5.0, 15.0, 15.0);
    assert!(h.ui_mut().request_paint_rect(movie, part));
    assert!(h.ui().next_frame().is_some());
    h.frame();
    assert_eq!(damage(&h), [part]);

    // Not past its box, whatever is asked.
    let past = Rect::new(90.0, 40.0, 500.0, 500.0);
    h.ui_mut().request_paint_rect(movie, past);
    h.frame();
    assert_eq!(damage(&h), [Rect::new(90.0, 40.0, 100.0, 50.0)]);

    let track = h.mount(custom(Playhead(None)));
    h.frame();
    let nothing =
        |playhead: &mut Playhead, size| playhead.go(None, size);
    // Nothing changed, so there is nothing to draw.
    assert!(h.ui_mut().update_widget(track, nothing));
    assert!(h.ui().next_frame().is_none());
    // A surface holds no widget.
    assert!(!h.ui_mut().update_widget(movie, nothing));
    h.ui_mut().remove(movie).unwrap();
    assert!(!h.ui_mut().request_paint_rect(movie, part));
}
