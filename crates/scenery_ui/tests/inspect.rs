//! What the inspector says of a UI, as values and as text.

use std::time::Duration;

use kurbo::{Rect, Size, Vec2};
use peniko::Color;
use scenery_ui::devtools::{
    NodeReport, Pass, PropertyReport, SetPropertyError, Source,
};
use scenery_ui::harness::Harness;
use scenery_ui::style::{Styled, px};
use scenery_ui::{
    NodeBuilder, NodeId, ParentBuilder, dialog, div, h1, text,
};

const BEFORE: u32 = line!();
mod css {
    scenery_ui::css!(
        "
        .theme { --ink: #ff0000; --gap: 4px; color: var(--ink); }
        .card { width: 100px; padding: 2px 4px; }
        .card, .other { border: 1px solid black; }
        .theme > .card { width: 120px; opacity: 0.5; }
        .card:hover { width: 90px; }
        .box { margin: 3px; }
        .gone { display: none; }
        .fades { opacity: 1; transition: opacity 100ms; }
        .faded { opacity: 0; }
        .list { height: 50px; overflow-y: scroll; }
        "
    );
}

fn property<'a>(
    report: &'a NodeReport,
    name: &str,
) -> &'a PropertyReport {
    let mut all = report.properties.iter();
    all.find(|p| p.name == name).expect("it is a property")
}

/// The values set and the selectors that set them, the winner first.
fn set(report: &PropertyReport) -> Vec<(&str, &'static str)> {
    let from = |source: &Source| match source {
        Source::Rule { selector, .. } => *selector,
        _ => "Rust",
    };
    let settings = report.settings.iter();
    settings.map(|s| (&*s.value, from(&s.source))).collect()
}

fn inspect(h: &Harness, id: NodeId) -> NodeReport {
    h.ui().inspect(id).expect("it is live")
}

#[test]
fn a_property_says_the_rule_that_won_and_those_it_overrode() {
    let mut h = Harness::new();
    let outer = h.mount(
        div()
            .class(css::theme)
            .child(div().class(css::card).opacity(0.25)),
    );
    let card = h.ui().children(outer).next().expect("it has one");
    h.frame();
    let report = inspect(&h, card);
    let width = property(&report, "width");
    assert_eq!(width.value, "120px");
    assert_eq!(
        set(width),
        [("120px", ".theme > .card"), ("100px", ".card")]
    );
    let Source::Rule { file, line, .. } = &width.settings[0].source
    else {
        panic!("a rule set it");
    };
    assert!(file.ends_with("inspect.rs"), "{file}");
    assert_eq!(*line, BEFORE + 7);
    let opacity = property(&report, "opacity");
    assert_eq!(opacity.value, "0.25");
    assert_eq!(
        set(opacity),
        [("0.25", "Rust"), ("0.5", ".theme > .card")]
    );
    // One selector of several, as the others say nothing of this node.
    assert_eq!(
        set(property(&report, "border-top-width")),
        [("1px", ".card")]
    );
    let height = property(&report, "height");
    assert_eq!((&*height.value, set(height)), ("auto", vec![]));

    // A state's rule is only there while it holds.
    h.move_to((10.0, 5.0));
    h.frame();
    let report = inspect(&h, card);
    let last = set(property(&report, "width")).pop();
    assert_eq!(last, Some(("100px", ".card")));
    assert_eq!(property(&report, "width").settings.len(), 3);
}

#[test]
fn what_is_inherited_says_from_where() {
    let mut h = Harness::new();
    let outer = h.mount(
        div()
            .class(css::theme)
            .child(div().child(text("Play")).child("Stop")),
    );
    let middle = h.ui().children(outer).next().expect("it has one");
    let inner = h.ui().children(middle).next().expect("it has one");
    h.frame();
    let report = inspect(&h, inner);
    let color = property(&report, "color");
    assert_eq!(color.value, "#ff0000");
    assert_eq!(color.inherited_from, Some(outer));
    assert_eq!(set(color), [("var(--ink)", ".theme")]);
    let gap = property(&report, "--gap");
    assert_eq!(
        (&*gap.value, gap.inherited_from),
        ("4px", Some(outer))
    );
    // What nothing sets is from nowhere, and a box's isn't inherited.
    let size = property(&report, "font-size");
    assert_eq!((&*size.value, size.inherited_from), ("14px", None));
    assert_eq!(property(&report, "width").inherited_from, None);
    let own = inspect(&h, outer);
    assert_eq!(property(&own, "color").inherited_from, None);
}

#[test]
fn a_box_is_told_apart_from_its_margin_border_and_padding() {
    let mut h = Harness::new();
    let id = h.mount(
        div()
            .class(css::card)
            .class(css::r#box)
            .height(px(20.0))
            .on_click(|_| {})
            .on_key_capture(|_, _| {}),
    );
    h.frame();
    let report = inspect(&h, id);
    let boxes = report.box_model;
    assert_eq!(boxes.margin, Rect::new(0.0, 0.0, 106.0, 26.0));
    assert_eq!(boxes.border, Rect::new(3.0, 3.0, 103.0, 23.0));
    assert_eq!(boxes.padding, Rect::new(4.0, 4.0, 102.0, 22.0));
    assert_eq!(boxes.content, Rect::new(8.0, 6.0, 98.0, 20.0));
    assert_eq!(report.handlers, ["click", "key (capture)"]);
    assert_eq!(h.ui().box_model(id), Some(boxes));
    h.ui_mut().remove(id).expect("it is live");
    assert_eq!(h.ui().inspect(id), None);
}

#[test]
fn a_tree_lists_nodes_with_their_state() {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 100.0));
    let gone = div().class(css::gone).child(text("Hidden"));
    let id = h.mount(
        div().class(css::card).child(text("Play")).child(gone),
    );
    h.move_to((5.0, 5.0));
    h.frame();
    let tree = h.ui().inspect_tree(h.root()).expect("it is live");
    let depths: Vec<_> = tree.nodes.iter().map(|n| n.depth).collect();
    assert_eq!(depths, [0, 1, 2, 2, 3]);
    assert_eq!(tree.nodes[1].id, id);
    assert_eq!(tree.nodes[2].text.as_deref(), Some("Play"));
    let there: Vec<_> =
        tree.nodes.iter().map(|n| n.is_there).collect();
    assert_eq!(there, [true, true, true, false, false]);

    // As text, a line each. IDs are of no interest here.
    let written = tree.to_string();
    let lines: Vec<_> = written.lines().collect();
    assert_eq!(lines.len(), 5);
    assert!(lines[1].starts_with("  div #"), "{written}");
    let ends = ".card :hover 90×";
    assert!(lines[1].contains(ends), "{written}");
    assert!(lines[2].contains(" \"Play\" "), "{written}");
    assert!(lines[4].ends_with(" \"Hidden\" not there"), "{written}");
}

#[test]
fn a_node_is_written_in_full() {
    let mut h = Harness::new();
    let row = || div().height(px(40.0)).flex_shrink(0.0);
    let list = div().class(css::list).child(row()).child(row());
    let id = h.mount(list);
    h.frame();
    h.ui_mut().scroll_to(id, Vec2::new(0.0, 10.0));
    h.frame();
    let report = inspect(&h, id);
    assert_eq!(
        report.scroll,
        Some((Vec2::new(0.0, 10.0), Vec2::new(0.0, 30.0)))
    );
    let written = report.to_string();
    for line in [
        ", children: 2",
        "  scrolled 0,10 of 0,30",
        "  height: 50px",
        "    by scroll  .list ",
    ] {
        assert!(written.contains(line), "{line:?} in {written}");
    }
    // Unset, it is in the values and not in the text.
    assert!(!written.contains("width: auto"), "{written}");
}

#[test]
fn a_moving_value_is_shown_on_its_way() {
    let mut h = Harness::new();
    let id = h.mount(div().class(css::fades).height(px(5.0)));
    h.frame();
    h.ui_mut().set_class(id, css::faded, true);
    h.frame();
    h.wait(Duration::from_millis(50));
    let report = inspect(&h, id);
    let opacity = property(&report, "opacity");
    assert!(opacity.value.starts_with("0."), "{}", opacity.value);
    assert_eq!(set(opacity)[0], ("0", ".faded"));
    assert_eq!(report.motions.len(), 1);
    let written = report.to_string();
    let moving = "transition from 1 to 0";
    assert!(written.contains(moving), "{written}");
    let transition = property(&report, "transition-duration");
    assert_eq!(transition.value, "100ms");
}

#[test]
fn frames_are_reported_only_while_asked_for() {
    let mut h = Harness::new();
    let id = h.mount(div().height(px(10.0)));
    h.frame();
    assert_eq!(h.ui().frame_report(), None);
    h.ui_mut().report_frames(true);
    h.ui_mut().set_style(id, |s| s.height(px(20.0)));
    h.frame();
    let did = h.ui().frame_report().expect("it was asked for");
    assert_eq!(did.restyled, [id]);
    let passes: Vec<_> = did.passes.iter().map(|p| p.0).collect();
    assert_eq!(passes.first(), Some(&Pass::Update));
    assert_eq!(passes.last(), Some(&Pass::Other));
    assert!(passes.contains(&Pass::Layout));
    let written = did.to_string();
    assert!(written.contains("\n  restyled 1: #"), "{written}");
    h.ui_mut().report_frames(false);
    h.frame();
    assert_eq!(h.ui().frame_report(), None);
}

/// Every kind of value, written as CSS that reads back as the same.
#[test]
fn values_are_written_as_css() {
    mod css {
        scenery_ui::css!(
            ".all {
                --ease: ease-out;
                display: flex;
                justify-content: space-between;
                align-items: center;
                width: 50%;
                max-width: 20em;
                margin: auto;
                z-index: 3;
                flex-grow: 2;
                background: linear-gradient(red, 20%, var(--x, blue) 5px),
                    repeating-radial-gradient(2px at top, red, blue 9%),
                    rgb(1 2 3 / 50%);
                border-color: currentcolor;
                box-shadow: inset 1px 2px 3px red, 0 0 1px var(--x);
                cursor: pointer;
                font-family: 'Fira Sans', serif;
                font-style: italic;
                line-height: 1.5;
                font-weight: inherit;
                transition: opacity 1s cubic-bezier(0, 0.5, 1, 1),
                    color 200ms var(--ease) 50ms;
            }"
        );
    }
    let mut h = Harness::new();
    let id = h.mount(div().class(css::all));
    h.frame();
    let report = inspect(&h, id);
    for (name, declared, computed) in [
        ("display", "flex", "flex"),
        ("justify-content", "space-between", "space-between"),
        ("align-items", "center", "center"),
        ("width", "50%", "50%"),
        ("max-width", "20em", "280px"),
        ("margin-top", "auto", "auto"),
        ("z-index", "3", "3"),
        ("flex-grow", "2", "2"),
        ("background-color", "#01020380", "#01020380"),
        (
            "background-image",
            "linear-gradient(to bottom, #ff0000, 20%, \
             var(--x, #0000ff) 5px), \
             repeating-radial-gradient(circle 2px at 50% 0%, #ff0000, \
             #0000ff 9%)",
            "linear-gradient(to bottom, #ff0000, 20%, #0000ff 5px), \
             repeating-radial-gradient(circle 2px at 50% 0%, #ff0000, \
             #0000ff 9%)",
        ),
        ("border-left-color", "currentcolor", "#000000"),
        (
            "box-shadow",
            "inset 1px 2px 3px 0px #ff0000, 0px 0px 1px 0px var(--x)",
            "none",
        ),
        ("cursor", "pointer", "pointer"),
        ("font-style", "italic", "italic"),
        ("line-height", "1.5", "1.5"),
        ("font-weight", "inherit", "400"),
        ("transition-property", "opacity, color", "opacity, color"),
        (
            "transition-timing-function",
            "cubic-bezier(0, 0.5, 1, 1), var(--ease)",
            "cubic-bezier(0, 0.5, 1, 1), ease-out",
        ),
        ("transition-delay", "0ms, 50ms", "0ms, 50ms"),
        ("--ease", "ease-out", "ease-out"),
    ] {
        let of_it = property(&report, name);
        assert_eq!(of_it.value, computed, "{name}");
        assert_eq!(set(of_it), [(declared, ".all")], "{name}");
    }
}

#[test]
fn a_property_is_changed_where_it_is_set() {
    // Of its own, as a sheet is the same for every test.
    mod css {
        scenery_ui::css!(
            ".row { width: 40px; height: 10px; }
             .row.wide { width: 80px; }"
        );
    }
    let mut h = Harness::new();
    let row = || div().class(css::row);
    let narrow = h.mount(row());
    let wide = h.mount(row().class(css::wide).height(px(20.0)));
    h.frame();
    let set = |h: &mut Harness, id, name: &str, value: &str| {
        let report = h.ui().inspect(id).unwrap();
        let property = report.properties.iter();
        let mut property = property.filter(|p| p.name == name);
        let settings = &property.next().unwrap().settings;
        let source = settings[0].source.clone();
        let done = h.ui_mut().set_property(id, &source, name, value);
        h.frame();
        done
    };

    // In its rule, for every node that has it.
    set(&mut h, wide, "width", "100px").unwrap();
    assert_eq!(h.rect(wide).width(), 100.0);
    assert_eq!(h.rect(narrow).width(), 40.0);
    set(&mut h, narrow, "height", "12px").unwrap();
    assert_eq!(h.rect(narrow).height(), 12.0);
    let report = h.ui().inspect(wide).unwrap().to_string();
    assert!(report.contains("over 12px  .row"), "{report}");

    // On the node alone.
    set(&mut h, wide, "height", "30px").unwrap();
    assert_eq!(h.rect(wide).height(), 30.0);
    assert_eq!(h.rect(narrow).height(), 12.0);

    // What it can't read, it says, and nothing changes.
    let wrong =
        [("width", "red"), ("width", "1px } .row { width: 1px")];
    for (name, value) in wrong {
        let error = set(&mut h, narrow, name, value).unwrap_err();
        assert!(matches!(error, SetPropertyError::Css(_)));
    }
    assert_eq!(h.rect(narrow).width(), 40.0);
    let gone = Source::Rule {
        selector: ".other",
        file: "",
        line: 1,
    };
    assert_eq!(
        h.ui_mut().set_property(narrow, &gone, "width", "1px"),
        Err(SetPropertyError::NotThere)
    );
}

#[cfg(feature = "reactive")]
#[test]
fn what_browsers_style_says_so() {
    let mut h = Harness::new();
    let asks = h.mount(dialog());
    let title = h.mount(h1());
    h.ui_mut().show_popover(asks);
    h.frame();
    let report = h.ui().inspect(asks).expect("it is live");
    let position = &property(&report, "position").settings[0];
    let Source::Rule { selector, file, .. } = &position.source else {
        panic!("a rule sets it");
    };
    assert_eq!(*selector, "dialog");
    assert!(
        file.ends_with("user_agent.css") || file.ends_with("ui.rs")
    );
    let line = |id| h.ui().inspect(id).unwrap().node.to_string();
    assert!(line(asks).starts_with("dialog "));
    assert!(line(title).starts_with("h1 "));
}

#[test]
fn a_part_is_named_and_its_rules_are_found() {
    use scenery_ui::NodeRef;
    use scenery_ui::style::Part;
    mod css {
        scenery_ui::css!(
            ".volume::slider-thumb:not(:hover) { width: 40px }"
        );
    }
    let mut h = Harness::new();
    let [root, thumb] = [(); 2].map(|()| NodeRef::new());
    h.mount(div().class(css::volume).node_ref(root).child(
        div().part_of(root, Part::SliderThumb(1)).node_ref(thumb),
    ));
    h.frame();
    let report = h.ui().inspect(thumb.get().unwrap()).unwrap();
    assert_eq!(report.node.part, Some(Part::SliderThumb(1)));
    let text = report.to_string();
    assert!(text.contains("::slider-thumb(1)"), "{text}");
    let selector = ".volume::slider-thumb:not(:hover)";
    assert!(text.contains(selector), "{text}");
}

#[test]
fn a_rule_is_one_however_many_ways_it_matches() {
    mod css {
        scenery_ui::css!(
            ".a:is(.b, .c), .d { width: 40px; height: 9px }"
        );
    }
    let mut h = Harness::new();
    let a = h.mount(div().class([css::a, css::b, css::c]));
    let d = h.mount(div().class(css::d));
    h.frame();
    let report = h.ui().inspect(a).unwrap();
    let width = report.properties.iter().find(|p| p.name == "width");
    let [setting] = &width.unwrap().settings[..] else {
        panic!("one rule sets it: {report}");
    };
    // Changing it is for all its selectors.
    let source = setting.source.clone();
    h.ui_mut()
        .set_property(a, &source, "width", "50px")
        .unwrap();
    h.frame();
    assert_eq!([a, d].map(|id| h.rect(id).width()), [50.0; 2]);
}

#[test]
fn a_node_says_what_it_draws_and_how_often_that_was_recorded() {
    let mut h = Harness::new();
    let id = h.mount(text("Hello").background(Color::WHITE));
    h.frame();
    let ui = h.ui();
    let report = ui.inspect(id).unwrap();
    assert_eq!(report.recording.len(), 2);
    assert!(report.recording[0].starts_with("rect "));
    assert_eq!(report.recording[1], "5 glyphs");
    assert_eq!(report.recorded, 0);

    h.ui_mut().report_frames(true);
    for word in ["Hi", "Ho"] {
        h.ui_mut().set_text(id, word);
        h.frame();
        h.frame();
    }
    assert_eq!(h.ui().inspect(id).unwrap().recorded, 2);
}
