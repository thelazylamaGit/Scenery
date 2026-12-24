//! What CSS reads as, what is refused and how, and the Rust written.

use super::*;
use crate::sheet::Viewing;
use crate::{
    Cursor, CursorIcon, Easing, IntoValue, Jump, Keyword, Overflow,
    Position, Properties, Property, ScrollbarWidth, Shadow, Style,
    Styled, Tailwind, Time, Transition, TransitionBehavior,
    UserSelect, Value, Visibility, auto, current_color, em, ms, pct,
    px, var,
};

/// The declarations of `.a { css }`.
fn declarations(css: &str) -> Vec<Declaration> {
    let sheet = ParsedSheet::parse(&format!(".a {{ {css} }}"))
        .unwrap_or_else(|e| panic!("{css}: {e:?}"));
    sheet.rules.into_iter().next().expect("a rule").declarations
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
            Style::new().background(red)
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
                    Transition::new(Property::Background, ms(150.0))
                        .easing(Easing::cubic_bezier(
                            0.4, 0.0, 0.2, 1.0,
                        ))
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
fn every_mistake_is_reported_where_it_is() {
    assert_eq!(
        errors(
            ".a {\n  colr: red;\n  width: 4;\n  padding: -1px;\n\
             \x20 display: grid;\n  width: 1px 2px;\n}\n\
             button { color: red }"
        ),
        [
            "2:3: the property `colr` isn't supported",
            "3:10: `4` needs a unit: `4px`",
            "4:12: it can't be negative",
            "5:12: `grid` isn't supported here; it takes `block`, \
             `flex`, `none`",
            "6:14: didn't expect `2px`",
            "8:1: `button` isn't supported in a selector, which is \
             made of classes, states, spaces and `>`",
        ]
    );
}

#[test]
fn what_isnt_supported_says_so() {
    for (css, part) in [
        (".a::missing {}", "unknown pseudo-element"),
        (".a::scrollbar .child {}", "must end"),
        (".a::scrollbar-thumb::scrollbar {}", "only a scrollbar's"),
        (".a::scrollbar::scrollbar {}", "only a scrollbar's"),
        (".a::scrollbar-track { thickness: 1px }", "isn't supported"),
        (".a::scrollbar:focus {}", "unknown scrollbar state"),
        (".a { thickness: 10px }", "isn't supported"),
        (".a:has(.b) {}", "didn't expect"),
        (".a:nth-child(2) {}", "didn't expect"),
        (".a:checked {}", "`:checked` isn't supported"),
        (".a + .b {}", "`+` isn't supported"),
        (":hover {}", "must name a class"),
        (":root .a {}", "can't be around"),
        (".a { color: red !important }", "`!important`"),
        (".a { .b { color: red } }", "rules inside rules"),
        ("@import 'x';", "`@import` isn't supported"),
        ("@media (height: 1px) {}", "`height` isn't supported"),
        (".a { box-shadow: 1px red }", "two to four lengths"),
        (".a { box-shadow: 0 0 -1px red }", "can't be negative"),
        (".a { box-shadow: 0 0 red blue }", "one colour"),
        (".a { box-shadow: 0 0 inherit }", "isn't a colour"),
        (".a { outline: 1px red }", "`outline` needs its style"),
        (".a { cursor: hand }", "isn't a cursor"),
        (".a { z-index: 1.5 }", "didn't expect"),
        (".a { position: sticky }", "`sticky` isn't supported"),
        (".a { color: #ggg }", "isn't a colour"),
        (".a { color: }", "missing before the end"),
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
        "@starting-style { .a::scrollbar-thumb { opacity: 0 } }",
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

#[test]
fn a_part_can_follow_the_state_of_its_bar() {
    use crate::{PartState as S, PseudoElement};
    let rule = |css: &str| {
        let sheet =
            super::ParsedSheet::parse(css).expect("it parses");
        let rule = &sheet.rules[0];
        (rule.selector.subject.pseudo, rule.specificity())
    };
    let button = PseudoElement::ScrollbarButton;
    assert_eq!(
        rule(
            ".a::scrollbar:hover:vertical::scrollbar-button:active {}"
        ),
        (
            Some((button, S(S::BAR_HOVER | S::VERTICAL | S::ACTIVE))),
            4
        )
    );
    assert_eq!(
        rule(".a::scrollbar::scrollbar-button:hover {}"),
        (Some((button, S(S::HOVER))), 2)
    );
}
