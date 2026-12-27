//! What CSS reads as, what is refused and how, and the Rust written.

use super::selector::Specificity;
use super::*;
use std::collections::HashMap;

use crate::BackgroundClip;
use crate::Part;
use crate::Translate;
use crate::anchor::Tried;
use crate::sheet::{
    ColorScheme, PseudoElement, Relation, State, Viewing,
};
use crate::{
    Align, AnchorName, AnchorNames, AnchorScope, AnchorSide,
    AnchorSize, Area, Corner, Cursor, CursorIcon, Easing, Gradient,
    Gradients, InterestDelay, IntoValue, Jump, Keyword, Overflow,
    Position, PositionAnchor, PositionArea, PositionTries,
    PositionTryOrder, PositionVisibility, Properties, Property,
    RadialExtent, ScrollbarWidth, Shadow, Style, StyleTarget, Styled,
    Tailwind, TextBoxEdge, TextBoxTrim, Time, Transition,
    TransitionBehavior, UserSelect, Value, Visibility, anchor,
    anchor_size, auto, clamp, conic_gradient, current_color, deg, em,
    fit_content, flip_block, flip_inline, flip_start,
    linear_gradient, max, max_content, min, min_content, ms, pct,
    position_try, px, radial_gradient, stop, var,
};

/// The declarations of `.a { css }`.
fn declarations(css: &str) -> Vec<Declaration> {
    let sheet = ParsedSheet::parse(&format!(".a {{ {css} }}"))
        .unwrap_or_else(|e| panic!("{css}: {e:?}"));
    sheet
        .blocks
        .into_iter()
        .next()
        .expect("a rule")
        .declarations
}

/// The style made by setting those on a node.
fn style(css: &str) -> Style {
    let mut style = Style::new();
    for declaration in declarations(css) {
        style.declare(declaration);
    }
    style
}

fn errors(css: &str) -> Vec<String> {
    let errors =
        ParsedSheet::parse(css).expect_err("it has mistakes");
    errors.iter().map(ToString::to_string).collect()
}

#[test]
fn css_and_rust_say_the_same() {
    let red = peniko::Color::from_rgb8(255, 0, 0);
    for (css, rust) in [
        ("width: 4.2px", Style::new().width(px(4.2))),
        ("width: 30%", Style::new().width(pct(30.0))),
        ("width: fit-content; height: MAX-content", {
            Style::new().width(fit_content()).height(max_content())
        }),
        (
            "flex-basis: min-content",
            Style::new().flex_basis(min_content()),
        ),
        ("padding: 2px 0.5em", {
            Style::new().padding((px(2.0), em(0.5)))
        }),
        ("margin: 0 1px 2px", {
            Style::new().margin((px(0.0), px(1.0), px(2.0)))
        }),
        ("margin: 0 auto; inset: -4px 10%", {
            Style::new()
                .margin((px(0.0), auto()))
                .inset((px(-4.0), pct(10.0)))
        }),
        (
            "position: absolute; inset-inline: 2px auto; z-index: -1",
            {
                Style::new()
                    .position(Position::Absolute)
                    .left(px(2.0))
                    .right(auto())
                    .z_index(-1)
            },
        ),
        ("border-radius: 1px 2px 3px 4px", {
            Style::new().border_radius((
                px(1.0),
                px(2.0),
                px(3.0),
                px(4.0),
            ))
        }),
        ("gap: 4px", Style::new().gap(px(4.0))),
        ("flex: 1", Style::new().flex_1()),
        ("background: #f00", Style::new().background(red)),
        ("background-color: rgb(255 0 0)", {
            Style::new().background_color(red)
        }),
        ("background: currentColor", {
            Style::new().background(current_color())
        }),
        ("border: 1px solid red", {
            Style::new().border_width(px(1.0)).border_color(red)
        }),
        ("border: 1px solid var(--line)", {
            Style::new()
                .border_width(px(1.0))
                .border_color(var("line"))
        }),
        ("border-bottom: 1px solid red", {
            Style::new()
                .border_bottom_width(px(1.0))
                .border_bottom_color(red)
        }),
        ("border-left: none; border-top: 2px solid", {
            Style::new()
                .border_left_width(px(0.0))
                .border_left_color(current_color())
                .border_top_width(px(2.0))
                .border_top_color(current_color())
        }),
        ("border-color: red var(--line)", {
            Style::new().border_color((red, var("line")))
        }),
        ("border: 0; outline: none", {
            Style::new()
                .border_width(px(0.0))
                .border_color(current_color())
                .outline_width(px(0.0))
                .outline_color(current_color())
        }),
        ("outline: 2px solid var(--ring); outline-offset: -1px", {
            Style::new()
                .outline_width(px(2.0))
                .outline_color(var("ring"))
                .outline_offset(px(-1.0))
        }),
        ("opacity: 50%", Style::new().opacity(0.5)),
        ("background: red", Style::new().background(red)),
        ("background: none", {
            Style::new().background(Keyword::Initial)
        }),
        ("background: inherit", {
            Style::new().background(Keyword::Inherit)
        }),
        ("background: var(--a, red)", {
            let a = Value::Var(var("a"), Some(red.into()));
            Style::new().background(a)
        }),
        ("background-clip: padding-box", {
            Style::new().background_clip(BackgroundClip::PaddingBox)
        }),
        ("background-image: none", {
            Style::new().background_image(Gradients::new(&[]))
        }),
        ("background: linear-gradient(red, currentcolor)", {
            let stops = (red, current_color());
            Style::new().background(linear_gradient(stops))
        }),
        (
            "background: linear-gradient(0.5turn, red, 30%, var(--a) \
             1em 2em), radial-gradient(red, red) var(--b)",
            Style::new().background((
                [
                    Gradient::from(
                        linear_gradient((
                            red,
                            pct(30.0),
                            stop(var("a")).at(em(1.0)),
                            stop(var("a")).at(em(2.0)),
                        ))
                        .angle(deg(180.0)),
                    ),
                    radial_gradient([red, red]).into(),
                ],
                var("b"),
            )),
        ),
        (
            "background-image: repeating-linear-gradient(to left top, \
             red, red 0), linear-gradient(0, red, red)",
            Style::new().background_image([
                linear_gradient((red, stop(red).at(px(0.0))))
                    .to(Corner::TopLeft)
                    .repeating(),
                linear_gradient([red, red]).angle(deg(0.0)),
            ]),
        ),
        (
            "background-image: \
             radial-gradient(closest-side circle at top, red, red), \
             radial-gradient(5px at right 2px, red, red), \
             radial-gradient(10% 2em at bottom left, red, red), \
             repeating-radial-gradient(circle var(--r), red, red)",
            Style::new().background_image([
                radial_gradient([red, red])
                    .circle()
                    .size(RadialExtent::ClosestSide)
                    .at(pct(50.0), pct(0.0)),
                radial_gradient([red, red])
                    .size(px(5.0))
                    .at(pct(100.0), px(2.0)),
                radial_gradient([red, red])
                    .size((pct(10.0), em(2.0)))
                    .at(pct(0.0), pct(100.0)),
                radial_gradient([red, red])
                    .size(var("r"))
                    .repeating(),
            ]),
        ),
        (
            "background-image: \
             conic-gradient(from 100grad at 10px 20%, red, red 90deg), \
             conic-gradient(at center, red 25%, red var(--a)), \
             repeating-conic-gradient(from var(--a), red, red)",
            Style::new().background_image([
                conic_gradient((red, stop(red).at(deg(90.0))))
                    .from(deg(90.0))
                    .at(px(10.0), pct(20.0)),
                conic_gradient([
                    stop(red).at(pct(25.0)),
                    stop(red).at(var("a")),
                ]),
                conic_gradient([red, red]).from(var("a")).repeating(),
            ]),
        ),
        ("--a: 0.25turn", Style::new().set_var(var("a"), deg(90.0))),
        ("box-shadow: none", Style::new().box_shadow([])),
        (
            "box-shadow: 0 1px 2px var(--a), inset red 0 var(--b) 0 1px",
            {
                Style::new().box_shadow([
                    Shadow::new(px(0.0), px(1.0))
                        .blur(px(2.0))
                        .color(var("a")),
                    Shadow::new(px(0.0), var("b"))
                        .spread(px(1.0))
                        .color(red)
                        .inset(),
                ])
            },
        ),
        ("translate: none", Style::new().translate(Translate::NONE)),
        ("translate: -50%", Style::new().translate(pct(-50.0))),
        ("translate: var(--x) calc(100% - 2px)", {
            Style::new().translate((var("x"), pct(100.0) - px(2.0)))
        }),
        ("cursor: ew-resize", {
            Style::new().cursor(CursorIcon::EwResize)
        }),
        ("cursor: none; visibility: hidden", {
            Style::new()
                .cursor(Cursor::None)
                .visibility(Visibility::Hidden)
        }),
        (
            "overflow: hidden; text-overflow: ellipsis; \
             white-space: nowrap",
            Style::new().truncate(),
        ),
        ("text-box: trim-both cap alphabetic", {
            Style::new().text_box(
                TextBoxTrim::TrimBoth,
                TextBoxEdge::CapAlphabetic,
            )
        }),
        ("text-box: ex text trim-end", {
            Style::new()
                .text_box(TextBoxTrim::TrimEnd, TextBoxEdge::Ex)
        }),
        ("text-box: cap", {
            Style::new()
                .text_box(TextBoxTrim::TrimBoth, TextBoxEdge::Cap)
        }),
        ("text-box: trim-start", {
            Style::new()
                .text_box(TextBoxTrim::TrimStart, TextBoxEdge::Auto)
        }),
        ("text-box: normal", {
            Style::new()
                .text_box(TextBoxTrim::None, TextBoxEdge::Auto)
        }),
        ("text-box-trim: none; text-box-edge: text alphabetic", {
            Style::new().text_box(
                TextBoxTrim::None,
                TextBoxEdge::TextAlphabetic,
            )
        }),
        ("user-select: none", {
            Style::new().user_select(UserSelect::None)
        }),
        ("overflow: auto", Style::new().overflow(Overflow::Auto)),
        ("overflow: hidden scroll", {
            Style::new()
                .overflow_x(Overflow::Hidden)
                .overflow_y(Overflow::Scroll)
        }),
        ("overflow-y: auto", Style::new().overflow_y(Overflow::Auto)),
        ("scrollbar-color: red var(--track)", {
            Style::new().scrollbar_color(red, var("track"))
        }),
        ("scrollbar-color: auto; scrollbar-width: thin", {
            Style::new()
                .scrollbar_color(Keyword::Initial, Keyword::Initial)
                .scrollbar_width(ScrollbarWidth::Thin)
        }),
        ("font-weight: bold", Style::new().font_weight(700.0)),
        ("font-family: Fira Code", {
            Style::new().font_family("Fira Code")
        }),
        ("font-family: 'Fira Code' , Source Sans,monospace", {
            Style::new()
                .font_family("\"Fira Code\", Source Sans, monospace")
        }),
        ("--gap: 4px; --a: var(--b)", {
            Style::new()
                .set_var(var("gap"), px(4.0))
                .set_var(var("a"), var("b"))
        }),
        ("transition: opacity 0.15s", {
            Style::new().transition([Transition::new(
                Property::Opacity,
                ms(150.0),
            )])
        }),
        (
            "transition: background-color 150ms \
             cubic-bezier(0.4, 0, 0.2, 1) 50ms, var(--d) \
             padding-inline var(--e), 1s steps(4, start) -1s \
             allow-discrete",
            {
                let mut last =
                    Transition::new(Properties::ALL, ms(1000.0))
                        .easing(Easing::steps(4, Jump::Start))
                        .delay(ms(-1000.0));
                last.behavior = TransitionBehavior::AllowDiscrete;
                Style::new().transition([
                    Transition::new(
                        Property::BackgroundColor,
                        ms(150.0),
                    )
                    .easing(Easing::cubic_bezier(0.4, 0.0, 0.2, 1.0))
                    .delay(ms(50.0)),
                    Transition::new(
                        [
                            Property::PaddingLeft,
                            Property::PaddingRight,
                        ],
                        var("d"),
                    )
                    .easing(var("e")),
                    last,
                ])
            },
        ),
        ("transition: none", Style::new().transition([])),
        (
            "transition-property: color, Border-Radius; \
             transition-duration: var(--d), 2s; \
             transition-timing-function: ease-in-out; \
             transition-delay: -5ms",
            {
                Style::new()
                    .transition_property([
                        Properties::from(Property::Color),
                        [
                            Property::BorderTopLeftRadius,
                            Property::BorderTopRightRadius,
                            Property::BorderBottomRightRadius,
                            Property::BorderBottomLeftRadius,
                        ]
                        .into(),
                    ])
                    .transition_duration([
                        var("d").into_value(),
                        IntoValue::<Time>::into_value(ms(2000.0)),
                    ])
                    .transition_timing_function(Easing::EASE_IN_OUT)
                    .transition_delay(ms(-5.0))
            },
        ),
        ("transition-behavior: normal, allow-discrete", {
            Style::new().transition_behavior([
                TransitionBehavior::Normal,
                TransitionBehavior::AllowDiscrete,
            ])
        }),
        (
            "--fast: 100ms; --out: ease-out; --s: steps(2, jump-none)",
            {
                Style::new()
                    .set_var(var("fast"), ms(100.0))
                    .set_var(var("out"), Easing::EASE_OUT)
                    .set_var(var("s"), Easing::steps(2, Jump::None))
            },
        ),
        ("max-width: none; COLOR: Inherit", {
            Style::new()
                .max_width(auto())
                .color(crate::Keyword::Inherit)
        }),
    ] {
        assert_eq!(style(css), rust, "{css}");
    }
}

#[test]
fn calculations_read_as_they_are_written_in_rust() {
    let all = pct(100.0);
    for (css, rust) in [
        ("width: calc(100% - 20px)", {
            Style::new().width(all - px(20.0))
        }),
        // Products first, then from the left.
        ("width: calc(100% - 2 * 1em + 3px)", {
            Style::new().width(all - 2.0 * em(1.0) + px(3.0))
        }),
        ("width: calc((100% - 1em) / 3)", {
            Style::new().width((all - em(1.0)) / 3.0)
        }),
        ("width: CALC(calc(100% - 1em) / 3)", {
            Style::new().width((all - em(1.0)) / 3.0)
        }),
        ("padding: calc(var(--gap) * 2) 1px", {
            Style::new().padding((var("gap") * 2.0, px(1.0)))
        }),
        ("max-width: min(100%, 600px)", {
            Style::new().max_width(min(all, px(600.0)))
        }),
        ("max-width: max(1px, 2%, 3em)", {
            Style::new()
                .max_width(max(max(px(1.0), pct(2.0)), em(3.0)))
        }),
        ("width: clamp(1em, 50% + 2px, 20em)", {
            Style::new().width(clamp(
                em(1.0),
                pct(50.0) + px(2.0),
                em(20.0),
            ))
        }),
        // What is one value wherever it is used is that.
        ("width: calc(10px + 5px * 2)", Style::new().width(px(20.0))),
        ("width: min(3px, 1rem)", Style::new().width(px(3.0))),
        ("opacity: calc(1 / 4)", Style::new().opacity(0.25)),
        ("z-index: calc(1 - 3)", Style::new().z_index(-2)),
        ("z-index: calc(5 / 2)", Style::new().z_index(3)),
        ("line-height: calc(3 / 2)", Style::new().line_height(1.5)),
        ("transition-duration: calc(1s / 4)", {
            Style::new().transition_duration(ms(250.0))
        }),
        ("flex: 1 1 calc(50% - 4px)", {
            Style::new()
                .flex_grow(1.0)
                .flex_shrink(1.0)
                .flex_basis(pct(50.0) - px(4.0))
        }),
        ("box-shadow: 0 calc(var(--y) / 2) 1px red", {
            Style::new().box_shadow(
                Shadow::new(px(0.0), var("y") / 2.0)
                    .blur(px(1.0))
                    .color(peniko::Color::from_rgb8(255, 0, 0)),
            )
        }),
        ("--a: calc(100% - 1px); --b: calc(2 * 2px)", {
            Style::new()
                .set_var(var("a"), all - px(1.0))
                .set_var(var("b"), px(4.0))
        }),
    ] {
        assert_eq!(style(css), rust, "{css}");
    }
}

#[test]
fn anchors_read_as_they_are_written_in_rust() {
    let at = |a, b| Style::new().position_area((a, b));
    for (css, rust) in [
        ("anchor-name: --a", Style::new().anchor_name("a")),
        ("anchor-name: --a, --b", {
            Style::new().anchor_name(["a", "b"])
        }),
        ("anchor-name: none; anchor-scope: all", {
            Style::new()
                .anchor_name(AnchorNames::NONE)
                .anchor_scope(AnchorScope::All)
        }),
        ("position-anchor: --a", Style::new().position_anchor("a")),
        ("position-anchor: match-parent", {
            Style::new().position_anchor(PositionAnchor::MatchParent)
        }),
        ("top: anchor(bottom)", {
            Style::new().top(anchor(AnchorSide::Bottom))
        }),
        ("top: calc(anchor(--a outside, 10%) + 4px)", {
            let outside = anchor(AnchorSide::Outside).of("a");
            Style::new().top(outside.or(pct(10.0)) + px(4.0))
        }),
        ("inset: anchor(center) anchor(25% --a)", {
            Style::new().inset((
                anchor(AnchorSide::CENTER),
                anchor(AnchorSide::Percent(25.0)).of("a"),
            ))
        }),
        ("min-width: anchor-size(width); height: anchor-size()", {
            Style::new()
                .min_width(anchor_size(AnchorSize::Width))
                .height(anchor_size(AnchorSize::Same))
        }),
        ("width: max(anchor-size(--a self-block, 1px), 9px)", {
            let height = anchor_size(AnchorSize::Height).of("a");
            Style::new().width(max(height.or(px(1.0)), px(9.0)))
        }),
        ("width: anchor-size(1px)", {
            let same = anchor_size(AnchorSize::Same);
            Style::new().width(same.or(px(1.0)))
        }),
        ("justify-self: anchor-center; align-self: end", {
            Style::new()
                .justify_self(Align::AnchorCenter)
                .align_self(Align::End)
        }),
        ("position-area: bottom", {
            Style::new().position_area(Area::Bottom)
        }),
        ("position-area: none", {
            Style::new().position_area(PositionArea::NONE)
        }),
        (
            "position-area: right span-top",
            at(Area::SpanTop, Area::Right),
        ),
        ("position-area: start end", at(Area::Top, Area::Right)),
        ("position-area: self-end", at(Area::Bottom, Area::Right)),
        (
            "position-area: inline-start center",
            at(Area::Center, Area::Left),
        ),
        ("position-area: span-all y-end", {
            Style::new().position_area(Area::Bottom)
        }),
        ("position-area: span-self-inline-end self-block-start", {
            at(Area::Top, Area::SpanRight)
        }),
        ("position-try-fallbacks: none", {
            Style::new().position_try_fallbacks(PositionTries::NONE)
        }),
        (
            "position-try: most-height flip-block, flip-x flip-y, left",
            {
                Style::new()
                    .position_try_order(PositionTryOrder::MostHeight)
                    .position_try_fallbacks([
                        flip_block(),
                        flip_inline().then(flip_block()),
                        Area::Left.into(),
                    ])
            },
        ),
        ("position-try: flip-start", {
            Style::new()
                .position_try_order(PositionTryOrder::Normal)
                .position_try_fallbacks(flip_start())
        }),
        ("position-visibility: always", {
            Style::new()
                .position_visibility(PositionVisibility::ALWAYS)
        }),
        ("position-visibility: no-overflow anchors-visible", {
            Style::new().position_visibility(
                PositionVisibility::NO_OVERFLOW
                    | PositionVisibility::ANCHOR_VISIBLE,
            )
        }),
        ("interest-delay: 0.5s", {
            Style::new().interest_delay(ms(500.0))
        }),
        ("interest-delay: normal 0s", {
            Style::new()
                .interest_delay_start(InterestDelay::Normal)
                .interest_delay_end(ms(0.0))
        }),
    ] {
        assert_eq!(style(css), rust, "{css}");
    }
}

#[test]
fn a_position_to_try_is_put_where_it_is_named() {
    let sheet = ParsedSheet::parse(
        ".a { position-try-fallbacks: flip-block --beside, --other }
         @position-try --beside { width: 1px }
         @position-try --other { top: anchor(bottom) }
         @position-try --beside { inset: 0; position-area: left }",
    );
    let mut style = Style::new();
    let sheet = sheet.expect("it is right");
    for declaration in sheet.blocks[0].declarations.clone() {
        style.declare(declaration);
    }
    let named = |name, set: fn(Style) -> Style| {
        let mut made = position_try(set);
        let Tried::Turned(Some(rule), _) = &mut made.0 else {
            panic!("it is a rule");
        };
        rule.name = Some(AnchorName::new(name));
        made
    };
    let expected = Style::new().position_try_fallbacks([
        // The last of a name is the one.
        named("beside", |s| {
            s.inset(px(0.0)).position_area(Area::Left)
        })
        .then(flip_block()),
        named("other", |s| s.top(anchor(AnchorSide::Bottom))),
    ]);
    assert_eq!(style, expected);
}

#[test]
fn positions_can_be_from_any_side() {
    let red = peniko::Color::from_rgb8(255, 0, 0);
    let at = |place: &str| {
        style(&format!(
            "background: radial-gradient(at {place}, red, red)"
        ))
    };
    let all = pct(100.0);
    let rust = |gradient: Gradient| Style::new().background(gradient);
    let made = |x: Value<crate::Extent>, y: Value<crate::Extent>| {
        rust(radial_gradient([red, red]).at(x, y).into())
    };
    for (place, x, y) in [
        (
            "right 10px top 5px",
            { (all - px(10.0)).into_value() },
            px(5.0).into_value(),
        ),
        (
            "bottom 5px right 10px",
            { (all - px(10.0)).into_value() },
            (all - px(5.0)).into_value(),
        ),
        (
            "right 10% bottom 20%",
            { pct(90.0).into_value() },
            pct(80.0).into_value(),
        ),
        (
            "left 1px bottom calc(1px + 2%)",
            { px(1.0).into_value() },
            (all - (px(1.0) + pct(2.0))).into_value(),
        ),
        ("right 5px", pct(100.0).into_value(), px(5.0).into_value()),
        ("top", pct(50.0).into_value(), pct(0.0).into_value()),
        (
            "bottom left",
            { pct(0.0).into_value() },
            pct(100.0).into_value(),
        ),
        (
            "center top",
            { pct(50.0).into_value() },
            pct(0.0).into_value(),
        ),
        (
            "calc(100% - 1px) 2px",
            { (all - px(1.0)).into_value() },
            px(2.0).into_value(),
        ),
    ] {
        assert_eq!(at(place), made(x, y), "{place}");
    }
    for place in ["left 1px right 2px", "left 1px top", "1px left"] {
        let css = format!(
            ".a {{ background: radial-gradient(at {place}, red, red) }}"
        );
        assert!(errors(&css)[0].contains("across"), "{place}");
    }
}

#[test]
fn linear_easings_have_their_stops_placed() {
    let css = "transition-timing-function: \
               linear(0, 0.5 10% 30%, 90% 0.8, 1)";
    let [Declaration::TransitionTimingFunction(Value::Is(list))] =
        &declarations(css)[..]
    else {
        panic!("one easing");
    };
    let [Value::Is(easing @ Easing::Linear(stops))] = &**list else {
        panic!("one easing");
    };
    let stops: Vec<_> =
        stops.iter().map(|s| (s.time, s.progress)).collect();
    assert_eq!(
        stops,
        [(0.0, 0.0), (0.1, 0.5), (0.3, 0.5), (0.9, 0.8), (1.0, 1.0)]
    );
    let mut rust = String::new();
    easing.write(&mut rust);
    assert!(
        rust.starts_with(
            "Easing::Linear(&[Stop { time: 0.0, progress: 0.0 }, "
        ),
        "{rust}"
    );
}

#[test]
fn a_variable_can_have_a_fallback() {
    let [Declaration::Width(value)] =
        &declarations("width: var(--w, 50%)")[..]
    else {
        panic!("one width");
    };
    let half = pct(50.0);
    assert_eq!(*value, crate::Value::Var(var("w"), Some(half)));
}

#[test]
fn a_variable_can_fall_back_on_another() {
    use crate::Value;
    static LAST: Value<crate::value::ColorValue> =
        Value::Var(var("c"), None);
    let [Declaration::Color(value)] =
        &declarations("color: var(--a, var(--b, red))")[..]
    else {
        panic!("one colour");
    };
    let Value::VarOr(a, Value::Var(b, Some(_))) = value else {
        panic!("{value:?}");
    };
    assert_eq!((a.name(), b.name()), ("a", "b"));
    let three = "color: var(--a, var(--b, var(--c)))";
    let [Declaration::Color(Value::VarOr(_, Value::VarOr(_, last)))] =
        &declarations(three)[..]
    else {
        panic!("three variables");
    };
    assert_eq!(**last, LAST);
    assert_eq!(
        errors(".a { color: var(--a, var(--b, 4px)) }").len(),
        1
    );
}

#[test]
fn every_mistake_is_reported_where_it_is() {
    assert_eq!(
        errors(
            ".a {\n  colr: red;\n  width: 4;\n  padding: -1px;\n\
             \x20 display: grid;\n  width: 1px 2px;\n}\n\
             bouton { color: red }"
        ),
        [
            "2:3: the property `colr` isn't supported",
            "3:10: `4` needs a unit: `4px`",
            "4:12: it can't be negative",
            "5:12: `grid` isn't supported here; it takes `block`, \
             `flex`, `none`",
            "6:14: didn't expect `2px`",
            "8:1: `bouton` isn't an element here; `button`, \
             `dialog`, `div`, `h1`, `h2`, `h3`, `h4`, `h5`, `h6`, \
             `hr`, `input`, `label`, `li`, `option`, `p`, `select`, \
             `selectedcontent`, `textarea`, `ul` are, and a class \
             starts with a dot",
        ]
    );
}

#[test]
fn what_isnt_supported_says_so() {
    for (css, part) in [
        (".a::missing {}", "unknown pseudo-element"),
        (".a::scrollbar {}", "unknown pseudo-element"),
        (".a::backdrop .child {}", "must end"),
        (".a::backdrop:hover {}", "can follow `::backdrop`"),
        (".a::backdrop::backdrop {}", "can follow `::backdrop`"),
        (".a { overlay: auto }", "only named in `transition`"),
        (".a { min-width: fit-content }", "didn't expect"),
        (".a { thickness: 10px }", "isn't supported"),
        (".a:has(.b .c) {}", "classes and states of one node"),
        (".a:has(> .b) {}", "classes and states of one node"),
        (".a:has(.b:has(.c)) {}", "can't be in another"),
        (".a:has(.b):not(:has(.b)) {}", "no node can match"),
        (".a::part(b):has(.c) {}", "only states can follow"),
        (":has(.a) {}", "must name a class"),
        (":root:hover:has(.b) .a {}", "can only be around"),
        (".a:is(.b .c) {}", "classes and states of one node"),
        (".a:not(.b::backdrop) {}", "classes and states of one node"),
        (".a* {}", "`*` isn't supported here in a selector"),
        (":hover {}", "must name a class, an element"),
        (".a::part(b):is(li) {}", "only states can follow"),
        (".a:is() {}", "a selector is missing here"),
        (".a:not(.b,) {}", "a selector is missing here"),
        (":not(.a) {}", "must name a class"),
        (":is(.a, :hover) {}", "whichever of it matches"),
        (".a:not(.a) {}", "no node can match"),
        (".a::backdrop:not(:hover) {}", "what isn't a node"),
        (".a::part(b c) {}", "a node is one part"),
        (".a::part() {}", "missing before the end"),
        (".a::picker(dialog) {}", "only a select has a picker"),
        (".a::picker {}", "unknown pseudo-element"),
        (".a::slider-thumb(0) {}", "counts from 1"),
        (".a::slider-track(1) {}", "`::slider-track()` isn't"),
        (".a::slider-thumb:first-child {}", "only states can follow"),
        (".a::part(b):not(.c) {}", "only states can follow"),
        (".a::part(b) .c {}", "must end the selector"),
        (".a::part(b)::part(c) {}", "can't follow a pseudo-element"),
        (".a:is(::part(b)) {}", "classes and states of one node"),
        (":root::part(b) {}", "must name a class"),
        (":state(open) {}", "must name a class"),
        (".a:state() {}", "missing before the end"),
        (
            ".a:is(.b,.c,.d):is(.e,.f,.g):is(.h,.i,.j):is(.k,.l,.m) {}",
            "more than 64",
        ),
        ("@layer;", "didn't expect"),
        ("@layer a, b { .a {} }", "has one name"),
        ("@layer a . b { .a {} }", "didn't expect"),
        ("@layer 1 { .a {} }", "a layer's name is expected"),
        ("@layer revert-layer { .a {} }", "can't be called"),
        (".a:nth-child(2) {}", "`:nth-child()` isn't supported"),
        (".a:invalid {}", "`:invalid` isn't supported"),
        (".a + .b {}", "`+` isn't supported"),
        (":hover {}", "must name a class"),
        (":root .a {}", "can only be around"),
        (".a { color: red !important }", "`!important`"),
        (".a { .b { color: red } }", "rules inside rules"),
        ("@import 'x';", "`@import` isn't supported"),
        ("@media (height: 1px) {}", "`height` isn't supported"),
        (".a { translate: 1px 2px 3px }", "two lengths at most"),
        (".a { translate: auto }", "a length or percentage"),
        (".a { box-shadow: 1px red }", "two to four lengths"),
        (".a { box-shadow: 0 0 -1px red }", "can't be negative"),
        (".a { box-shadow: 0 0 red blue }", "one colour"),
        (".a { box-shadow: 0 0 inherit }", "isn't a colour"),
        (".a { background: red, blue }", "its colour last"),
        (".a { background: red blue }", "one colour"),
        (".a { background: url(a.png) }", "`url()` isn't supported"),
        (".a { background-image: red }", "didn't expect"),
        (".a { background: linear-gradient(red) }", "two colours"),
        (
            ".a { background: linear-gradient(red, 1px, 2px, red) }",
            "each hint goes between",
        ),
        (
            ".a { background: linear-gradient(to up, red, red) }",
            "a side or a corner",
        ),
        (".a { background: linear-gradient(9, red, red) }", "`9deg`"),
        (
            ".a { background: linear-gradient(in oklab, red, red) }",
            "mixed in sRGB",
        ),
        (
            ".a { background: linear-gradient(red, red 9deg) }",
            "`deg` isn't supported",
        ),
        (
            ".a { background: conic-gradient(red, red 9px) }",
            "isn't a unit of angles",
        ),
        (
            ".a { background: radial-gradient(circle 1px 2px, red, red) }",
            "one length for a circle",
        ),
        (
            ".a { background: radial-gradient(-1px, red, red) }",
            "can't be negative",
        ),
        (
            ".a { background: radial-gradient(at 1px left, red, red) }",
            "across, then down",
        ),
        (".a { outline: 1px red }", "`outline` needs its style"),
        (".a { cursor: hand }", "isn't a cursor"),
        (
            ".a { text-box-edge: ideographic }",
            "`ideographic` isn't supported here",
        ),
        (".a { text-box: trim-both wide }", "didn't expect `wide`"),
        (".a { z-index: 1.5 }", "didn't expect"),
        (".a { position: sticky }", "`sticky` isn't supported"),
        (".a { color: #ggg }", "isn't a colour"),
        (".a { color: }", "missing before the end"),
        (".a { width: calc(1px+2px) }", "a space on each side"),
        (".a { width: calc(1px +2px) }", "a space on each side"),
        (".a { width: calc(1px + 2) }", "only values of one kind"),
        (".a { width: calc(1px * 2px) }", "must be a number"),
        (".a { width: calc(1px / 2px) }", "only a number can divide"),
        (".a { width: calc(1 / 2) }", "a number, which isn't taken"),
        (".a { padding: calc(1% + 1px) }", "percentage, which isn't"),
        (".a { width: calc(1vw + 1px) }", "`vw` isn't supported"),
        (".a { width: clamp(1px, 2px) }", "takes three values"),
        (
            ".a { background: linear-gradient(red calc(9deg * 2), red) }",
            "a stop is at a length",
        ),
        (".a { padding: anchor(top) }", "only `top`, `right`"),
        (".a { width: anchor(top) }", "only `top`, `right`"),
        (".a { gap: anchor-size(width) }", "only sizes, margins"),
        (
            ".a { background: radial-gradient(at anchor(top), red, red) }",
            "only `top`, `right`",
        ),
        (".a { top: anchor(middle) }", "`middle` isn't a side"),
        (".a { top: anchor(9px) }", "didn't expect"),
        (".a { top: anchor(calc(9px)) }", "there are percentages"),
        (".a { top: anchor(top, 1deg) }", "a length or a percentage"),
        (".a { anchor-name: a }", "a name starts with `--`"),
        (".a { position-area: top bottom }", "an area together"),
        (".a { position-area: top end }", "an area together"),
        (".a { position-area: up }", "`up` isn't part of an area"),
        (".a { align-items: anchor-center }", "only `align-self`"),
        (".a { position-try: --gone }", "no `@position-try --gone`"),
        ("@position-try gone {}", "a name starts with `--`"),
        ("@position-try --a { color: red }", "what places a box"),
        (
            "@media (min-width: 1px) { @position-try --a {} }",
            "inside another at-rule",
        ),
        (".a { interest-delay: -1s }", "can't be negative"),
        (
            ".a { position-visibility: no-overflow no-overflow }",
            "said twice",
        ),
        (".a { transition: colr 1s }", "no property `colr`"),
        (".a { transition: all 0 }", "even `0ms`"),
        (".a { transition: all 1s 1s 1s }", "takes two times"),
        (".a { transition: all -1s }", "duration can't be negative"),
        (".a { transition-duration: 0 }", "`0` needs a unit: `0ms`"),
        (".a { transition-duration: 1px }", "`px` isn't a unit"),
        (".a { transition-duration: -1s }", "can't be negative"),
        (
            ".a { transition-timing-function: cubic-bezier(2,0,0,0) }",
            "times, from 0 to 1",
        ),
        (
            ".a { transition-timing-function: steps(1, jump-none) }",
            "takes 2 or more",
        ),
        (
            ".a { transition-timing-function: bounce }",
            "didn't expect",
        ),
    ] {
        let errors = errors(css);
        assert_eq!(errors.len(), 1, "{css}: {errors:?}");
        assert!(errors[0].contains(part), "{css}: {errors:?}");
    }
}

#[test]
fn selectors_are_read_from_the_inside_out() {
    let sheet = ParsedSheet::parse(
        ".row:hover > .cell .delete.small:first-child, .x {}",
    )
    .expect("it is right");
    let names: Vec<_> =
        sheet.classes.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["row", "cell", "delete", "small", "x"]);
    let [rule, other] = &sheet.rules[..] else {
        panic!("a rule for each selector");
    };
    assert_eq!(rule.selector.subject.classes, [2, 3]);
    assert_eq!(rule.selector.subject.state, State::FIRST_CHILD);
    let [(inside, cell), (child, row)] = &rule.selector.around[..]
    else {
        panic!("two around it");
    };
    assert_eq!(
        (*inside, *child),
        (Relation::Inside, Relation::Child)
    );
    assert_eq!(
        (&cell.classes[..], &row.classes[..]),
        (&[1][..], &[0][..])
    );
    assert_eq!(row.state, State::HOVER);
    assert!(other.selector.around.is_empty());
}

#[test]
fn an_element_is_numbered_as_a_class_is() {
    let sheet = ParsedSheet::parse(
        "h1.big, H1 {} .row li:not(.big, p):hover {}",
    )
    .expect("it is right");
    let names: Vec<_> =
        sheet.classes.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["<h1>", "big", "row", "<li>", "<p>"]);
    let (filed, root) = sheet.filed();
    let rules: Vec<_> = filed.iter().map(|f| &f.rules[..]).collect();
    // By its class, if it has one.
    assert_eq!(rules, [&[1][..], &[0], &[], &[2], &[]]);
    assert!(root.rules.is_empty());
    assert_eq!(filed[2].inside, [3]);
    let specificity = sheet.rules.iter().map(|rule| {
        let all = rule.selector.specificity;
        (all.classes, all.elements)
    });
    let specificity: Vec<_> = specificity.collect();
    assert_eq!(specificity, [(1, 1), (0, 1), (3, 1)]);
    let written = sheet.write(None, ("", 0)).expect("it is written");
    assert!(written.contains(
        "(Named::Tag(Tag::H1), 0),(Named::Tag(Tag::Li), 3),\
             (Named::Tag(Tag::P), 4)"
    ));
    assert_eq!(written.matches("pub const").count(), 2);
}

#[test]
fn what_is_open_has_states_and_a_backdrop() {
    let sheet = ParsedSheet::parse(
        ".a:popover-open, .a:open:modal::backdrop { opacity: 1; }
         @starting-style { .a:open::backdrop { opacity: 0; } }
         .a { transition: overlay 1s allow-discrete; }",
    )
    .expect("it is right");
    let subjects: Vec<_> = sheet
        .rules
        .iter()
        .map(|r| (r.selector.subject.state, r.selector.pseudo))
        .collect();
    let backdrop = Some(PseudoElement::Backdrop);
    assert_eq!(
        subjects,
        [
            (State::POPOVER_OPEN, None),
            (State::OPEN | State::MODAL, backdrop),
            (State::OPEN, backdrop),
            (State::NONE, None),
        ]
    );
    assert!(sheet.rules[2].starting);
}

#[test]
fn media_holds_for_the_rules_in_it() {
    let sheet = ParsedSheet::parse(
        "@media (min-width: 10rem) and (max-width: 400px) { .a {} }
         .b {}",
    )
    .expect("it is right");
    let [a, b] = &sheet.rules[..] else {
        panic!("two rules");
    };
    assert_eq!(
        (a.media.min_width, a.media.max_width),
        (160.0, 400.0)
    );
    assert_eq!(b.media, Media::ALL);
}

#[test]
fn starting_styles_are_filed_apart() {
    let sheet = ParsedSheet::parse(
        "@starting-style {
             .a:hover { opacity: 0; }
             @media (min-width: 9px) { .b .a { opacity: 0; } }
         }
         @media (max-width: 5px) { @starting-style { .a {} } }
         .a, .b { opacity: 1; @starting-style { opacity: 0.5 } }",
    )
    .expect("it is right");
    let starting: Vec<_> =
        sheet.rules.iter().map(|rule| rule.starting).collect();
    assert_eq!(
        starting,
        [true, true, true, false, true, false, true]
    );
    assert_eq!(sheet.rules[1].media.min_width, 9.0);
    assert_eq!(sheet.rules[2].media.max_width, 5.0);
    let (filed, _) = sheet.filed();
    let [a, b] = &filed[..] else {
        panic!("two classes");
    };
    assert_eq!((&a.rules[..], &b.rules[..]), (&[3][..], &[5][..]));
    assert_eq!(a.starting, [0, 1, 2, 4]);
    assert_eq!(b.starting, [6]);
    // None of them asks for a restyle.
    assert_eq!((a.states, a.nested, a.media), Default::default());
    assert!(b.inside.is_empty());

    for wrong in [
        "@starting-style .a { .a {} }",
        "@starting-style { .a { @starting-style {} } }",
        ".a { @starting-style { colour: red } }",
        ".a { @media (min-width: 1px) { color: red } }",
    ] {
        assert_eq!(errors(wrong).len(), 1, "{wrong}");
    }
}

#[test]
fn media_asks_whether_the_user_wants_less_motion() {
    let holds = |query: &str| {
        let sheet = ParsedSheet::parse(&format!(
            "@media {query} {{ .a {{}} }}"
        ));
        let media = sheet.expect("it is right").rules[0].media;
        [false, true].map(|reduced_motion| {
            media.matches(Viewing {
                width: 500.0,
                reduced_motion,
                color_scheme: ColorScheme::Light,
            })
        })
    };
    let reduce = "(prefers-reduced-motion: reduce)";
    let any = "(prefers-reduced-motion: no-preference)";
    assert_eq!(holds(reduce), [false, true]);
    assert_eq!(holds("(prefers-reduced-motion)"), [false, true]);
    assert_eq!(holds(any), [true, false]);
    let narrow = format!("{reduce} and (max-width: 400px)");
    assert_eq!(holds(&narrow), [false, false]);
    assert_eq!(holds(&format!("{reduce} and {any}")), [false; 2]);
    let wrong = "@media (prefers-reduced-motion: less) { .a {} }";
    assert!(ParsedSheet::parse(wrong).is_err());
}

#[test]
fn media_asks_which_colours_the_user_prefers() {
    let holds = |query: &str| {
        let sheet = ParsedSheet::parse(&format!(
            "@media {query} {{ .a {{}} }}"
        ));
        let media = sheet.expect("it is right").rules[0].media;
        [ColorScheme::Light, ColorScheme::Dark].map(|color_scheme| {
            media.matches(Viewing {
                width: 500.0,
                reduced_motion: false,
                color_scheme,
            })
        })
    };
    let light = "(prefers-color-scheme: light)";
    let dark = "(prefers-color-scheme: dark)";
    assert_eq!(holds(light), [true, false]);
    assert_eq!(holds(dark), [false, true]);
    let wide = format!("{dark} and (min-width: 400px)");
    assert_eq!(holds(&wide), [false, true]);
    assert_eq!(holds(&format!("{light} and {dark}")), [false; 2]);
    for wrong in
        ["(prefers-color-scheme: sepia)", "(prefers-color-scheme)"]
    {
        let css = format!("@media {wrong} {{ .a {{}} }}");
        assert!(ParsedSheet::parse(&css).is_err(), "{wrong}");
    }
}

#[test]
fn names_that_meet_in_rust_are_refused() {
    let write = |css: &str| {
        ParsedSheet::parse(css)
            .expect("it is right")
            .write(None, ("a.css", 0))
    };
    let rust = write(".play-button {}").expect("one name");
    assert!(rust.contains("pub const r#play_button"), "{rust}");
    assert!(write(".a-b {} .a_b {}").is_err());
    assert!(write(".self {} .self_ {}").is_err());
    assert!(write(".STYLESHEET {}").is_err());
    assert!(write(".row {} .Row {} .stylesheet {}").is_ok());
}

/// Classes and states a node may have, by bit, with how each is written.
const ASKED: [&str; 6] =
    [".a", ".b", ".c", ":hover", ":active", ":disabled"];

/// Writes a random compound of `depth`, and tells whether each of the
/// nodes that can be is one: the bits of [`ASKED`], from 0 to 63.
fn random_compound(
    next: &mut impl FnMut(usize) -> usize,
    depth: usize,
) -> (String, [bool; 64]) {
    let mut css = String::new();
    let mut is = [true; 64];
    for _ in 0..=next(2) {
        let (part, part_is) = if depth == 0 || next(2) == 0 {
            let bit = next(ASKED.len());
            let has =
                std::array::from_fn(|node| node >> bit & 1 == 1);
            (ASKED[bit].to_string(), has)
        } else {
            let mut listed = Vec::new();
            let mut any = [false; 64];
            for _ in 0..=next(2) {
                let (css, is) = random_compound(next, depth - 1);
                listed.push(css);
                any = std::array::from_fn(|n| any[n] | is[n]);
            }
            let listed = listed.join(" , ");
            if next(2) == 0 {
                (format!(":is({listed})"), any)
            } else {
                (format!(":not( {listed} )"), any.map(|is| !is))
            }
        };
        css.push_str(&part);
        is = std::array::from_fn(|node| is[node] && part_is[node]);
    }
    (css, is)
}

#[test]
fn is_and_not_match_what_they_say() {
    let mut seed = 1_u32;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    };
    let mut read = 0;
    for _ in 0..2_000 {
        let (css, is) = random_compound(&mut next, 2);
        let css = format!(".n{css} {{}}");
        let Ok(sheet) = ParsedSheet::parse(&css) else {
            continue;
        };
        read += 1;
        let number = |name: &str| {
            sheet.classes.iter().position(|c| c.name == name)
        };
        let classes = ["a", "b", "c"].map(number);
        let states = [State::HOVER, State::ACTIVE, State::DISABLED];
        for (node, is) in is.into_iter().enumerate() {
            let has = |class: &u16| {
                let class = usize::from(*class);
                class == 0
                    || (0..3).any(|bit| {
                        node >> bit & 1 == 1
                            && classes[bit] == Some(class)
                    })
            };
            let mut state = State::NONE;
            for (bit, of) in states.into_iter().enumerate() {
                if node >> (bit + 3) & 1 == 1 {
                    state |= of;
                }
            }
            let matches = sheet.rules.iter().any(|rule| {
                let subject = &rule.selector.subject;
                subject.classes.iter().all(has)
                    && !subject.not_classes.iter().any(has)
                    && state.contains(subject.state)
                    && !state.intersects(subject.not_state)
            });
            assert_eq!(matches, is, "{css} of {node:b}");
        }
    }
    assert!(read > 1_000, "most of them can match: {read}");
}

#[test]
fn a_selector_is_as_specific_as_the_most_in_its_lists() {
    let of = |css: &str| {
        let sheet = ParsedSheet::parse(&format!("{css} {{}}"))
            .expect("right");
        let all = sheet.rules.iter().map(|r| r.selector.specificity);
        let all: Vec<_> = all.collect();
        assert!(all.windows(2).all(|w| w[0] == w[1]), "{css}");
        (all[0].classes, all[0].elements)
    };
    assert_eq!(of(".a"), (1, 0));
    assert_eq!(of(".a.a"), (2, 0));
    assert_eq!(of(":is(.a, .b.c:hover)"), (3, 0));
    assert_eq!(of(".a:not(.b, .c.d)"), (3, 0));
    assert_eq!(of(".a:is(:not(.b.c), :hover) > .d"), (4, 0));
    assert_eq!(of(".a:not(:hover)::backdrop"), (2, 1));
    let packed = |classes, elements| {
        Specificity { classes, elements }.packed()
    };
    assert!(packed(2, 0) > packed(1, 3));
    assert!(packed(1, 1) > packed(1, 0));
    assert_eq!(packed(1_000, 0), packed(63, 0));
}

/// What `is` says of a node inside, and what restyles it.
#[test]
fn what_a_selector_must_not_be_restyles_too() {
    let sheet = ParsedSheet::parse(
        ".a:not(.b, :hover) .c:not(:disabled) {} .d:is(.e, .f) {}",
    )
    .expect("it is right");
    let (filed, _) = sheet.filed();
    let names = sheet.classes.iter().map(|c| c.name.as_str());
    let filed: HashMap<_, _> = names.zip(&filed).collect();
    assert_eq!(filed["c"].states, State::DISABLED);
    assert_eq!(filed["a"].inside, filed["b"].inside);
    assert_eq!(filed["a"].inside, [2]);
    assert_eq!(filed["a"].inside_states, State::HOVER);
    // One block, however many rules it is of.
    assert_eq!((sheet.rules.len(), sheet.blocks.len()), (3, 2));
    assert_eq!(
        (&filed["e"].rules, &filed["f"].rules),
        (&vec![1], &vec![2])
    );
}

#[test]
fn layers_go_in_the_order_they_are_first_named() {
    let sheet = ParsedSheet::parse(
        "@layer reset, theme.dark;
         .none {}
         @layer theme { .theme {} @layer light { .light {} } }
         @layer last { .last {} }
         @layer { .nameless {} }
         @layer { .nameless-2 {} }
         @layer theme.dark { .dark {} }
         @media (min-width: 1px) { @layer reset { .reset {} } }",
    )
    .expect("it is right");
    let places = sheet.layers.places();
    let mut order: Vec<_> = sheet
        .rules
        .iter()
        .map(|rule| {
            let place = rule.layer.map_or(u16::MAX, |l| places[l]);
            (place, rule.written.0.as_str())
        })
        .collect();
    order.sort_unstable();
    assert_eq!(
        order.iter().map(|(_, name)| *name).collect::<Vec<_>>(),
        [
            ".reset",
            ".dark",
            ".light",
            ".theme",
            ".last",
            ".nameless",
            ".nameless-2",
            ".none",
        ]
    );
    let light = sheet.classes.iter().find(|c| c.name == "light");
    assert_eq!(
        light.expect("it is there").css,
        "@layer theme {\n@layer light {\n.light {}\n}\n}\n"
    );
}

#[cfg(feature = "devtools")]
#[test]
fn a_position_to_try_goes_by_its_layer() {
    let sheet = ParsedSheet::parse(
        "@position-try --a { width: 1px }
         @layer x { @position-try --a { width: 2px } }
         @layer x { @position-try --b { width: 3px } }
         @layer y, x;
         @layer y { @position-try --b { width: 4px } }
         .a { position-try-fallbacks: --a, --b }",
    )
    .expect("it is right");
    let mut wanted = ["1px", "4px"].into_iter();
    let set = &sheet.blocks[0].declarations[0];
    let Declaration::PositionTryFallbacks(Value::Is(tries)) = set
    else {
        panic!("it is those: {set:?}");
    };
    for tried in tries.iter() {
        let Tried::Turned(Some(rule), _) = &tried.0 else {
            panic!("it is a rule");
        };
        let css = rule.sets.iter().map(Declaration::value_css);
        let css: Vec<_> = css.collect();
        assert_eq!(css, [wanted.next().expect("two")]);
    }
}

#[test]
fn what_is_asked_to_be_in_a_node_is_filed_with_it() {
    let sheet = ParsedSheet::parse(
        ".bar:has(:interest-source, .on:hover) .item {}
         .bar:not(:has(.on)) {}
         :root:has(:active) .item {} .item {}",
    )
    .expect("it is right");
    let [either, or, not, root, plain] = &sheet.rules[..] else {
        panic!("{:?}", sheet.rules.len());
    };
    let holds = |rule: &super::ParsedRule| {
        let part = &rule.selector.around[0].1;
        assert!(part.not_has.is_empty());
        let [asked] = &part.has[..] else {
            panic!("{part:?}");
        };
        (asked.classes.clone(), asked.state)
    };
    assert_eq!(holds(either), (vec![], State::INTEREST_SOURCE));
    assert_eq!(holds(or), (vec![1], State::HOVER));
    assert_eq!(holds(root), (vec![], State::ACTIVE));
    assert_eq!(not.selector.subject.not_has[0].classes, [1]);
    // As the most specific in it, and the rest of the selector.
    assert_eq!(either.selector.specificity.classes, 4);
    assert_eq!(plain.selector.specificity.classes, 1);

    let names = sheet.classes.iter().map(|c| c.name.as_str());
    let (filed, of_root) = sheet.filed();
    let filed: HashMap<_, _> = names.zip(&filed).collect();
    assert_eq!(
        filed["bar"].has,
        Some(State::INTEREST_SOURCE | State::HOVER)
    );
    assert_eq!((filed["on"].has, filed["item"].has), (None, None));
    assert_eq!(of_root.has, Some(State::ACTIVE));
    let item = sheet.classes.iter().position(|c| c.name == "item");
    assert_eq!(filed["bar"].inside, of_root.inside);
    assert_eq!(of_root.inside, [item.expect("there") as u16]);
}

#[test]
fn a_tooltip_alone_is_found_as_an_element_is() {
    let sheet = ParsedSheet::parse(
        "::tooltip {} .bar ::tooltip:popover-open {}
         .cut::tooltip:state(switching) {}
         [interestfor] {} .bar:not([INTERESTFOR]) {}
         [interestfor]::tooltip {}",
    )
    .expect("it is right");
    let names: Vec<_> =
        sheet.classes.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "<::tooltip>",
            "bar",
            "cut",
            ":state(switching)",
            "[interestfor]"
        ]
    );
    let (filed, root) = sheet.filed();
    assert!(root.rules.is_empty() && root.parts.is_empty());
    assert_eq!(filed[0].rules, [0, 1]);
    assert_eq!(filed[0].states, State::POPOVER_OPEN);
    assert_eq!(filed[1].inside, [0]);
    assert_eq!(filed[1].rules, [4]);
    assert_eq!(filed[2].parts, [2]);
    assert_eq!(
        (&*filed[4].rules, &*filed[4].parts),
        (&[3][..], &[5][..])
    );
    let specificity = sheet.rules.iter().map(|rule| {
        let all = rule.selector.specificity;
        (all.classes, all.elements)
    });
    let specificity: Vec<_> = specificity.collect();
    assert_eq!(
        specificity,
        [(0, 1), (2, 1), (2, 1), (1, 0), (2, 0), (1, 1)]
    );
    let written = sheet.write(None, ("", 0)).expect("it is written");
    assert!(written.contains(
        "(Named::Tag(Tag::Tooltip), 0),(Named::InterestFor, 4)"
    ));
    // Nothing but classes are constants.
    assert_eq!(written.matches("pub const").count(), 2);

    for wrong in [
        "tooltip {}",
        "::tooltip.big {}",
        "::tooltip .key {}",
        "::tooltip:first-child {}",
        ":hover::tooltip {}",
        "[title] {}",
        "[interestfor=tip] {}",
    ] {
        assert!(ParsedSheet::parse(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn a_selects_names_are_read() {
    let sheet = ParsedSheet::parse(
        ".a::picker(select):popover-open {}
         .a:open::picker-icon {}
         .a option:checked::checkmark {}
         .a selectedcontent {}",
    )
    .expect("they are the web's");
    let parts = sheet.rules.iter().map(|rule| {
        let part = rule.selector.part.as_ref();
        part.map(|(part, _)| *part)
    });
    assert_eq!(
        parts.collect::<Vec<_>>(),
        [
            Some(Part::Picker),
            Some(Part::PickerIcon),
            Some(Part::Checkmark),
            None
        ]
    );
}

#[test]
fn parts_are_filed_under_what_they_are_of() {
    let sheet = ParsedSheet::parse(
        ".a:hover .b:not(:active)::slider-thumb(2):focus-visible {}
         .b::PART(Label):state(on):is(:hover, :disabled) {}
         .b::slider-segment(*)::backdrop {}
         .b { width: 1px }",
    )
    .expect("it is right");
    let parts: Vec<_> = sheet
        .rules
        .iter()
        .map(|rule| {
            let part = rule.selector.part.as_ref();
            part.map(|(part, _)| *part)
        })
        .collect();
    let label = Some(Part::Named("Label"));
    let segments = Some(Part::SliderSegment(0));
    let thumb = Some(Part::SliderThumb(2));
    assert_eq!(parts, [thumb, label, label, segments, None]);
    assert_eq!(
        sheet.rules[0].selector.specificity,
        Specificity {
            classes: 5,
            elements: 1
        }
    );
    let names = sheet.classes.iter().map(|c| c.name.as_str());
    let (filed, _) = sheet.filed();
    let filed: HashMap<_, _> = names.zip(&filed).collect();
    let b = filed["b"];
    assert_eq!((&b.rules, &b.parts), (&vec![4], &vec![0, 1, 2, 3]));
    assert_eq!(
        (b.states, b.root_states),
        (State::NONE, State::ACTIVE)
    );
    assert_eq!(
        b.part_states,
        State::FOCUS_VISIBLE | State::HOVER | State::DISABLED
    );
    assert_eq!(filed["a"].inside_states, State::HOVER);
    assert_eq!(filed["a"].inside, [1]);
    // A state is no constant.
    let rust = sheet.write(None, ("a.css", 0)).expect("right");
    assert_eq!(rust.matches("pub const").count(), 2);
}
