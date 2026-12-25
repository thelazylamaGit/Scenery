//! Signals, and the closures on nodes, memos and effects that follow
//! them.
#![cfg(feature = "reactive")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use peniko::Color;
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Style, Styled, Tailwind, current_color, pct, px, var,
};
use scenery_ui::{
    ArcRwSignal, Effect, Flags, Memo, NodeBuilder, NodeId, NodeRef,
    ParentBuilder, RwSignal, Ui, div, on_cleanup, show, text,
    untrack,
};

const RED: Color = Color::from_rgb8(255, 0, 0);
const BLUE: Color = Color::from_rgb8(0, 0, 255);

mod css {
    scenery_ui::css!(".done { opacity: 0.5; }");
}

/// Counts calls, and hands out a handle to count with.
#[derive(Clone, Default)]
struct Calls(Rc<Cell<u32>>);

impl Calls {
    fn add(&self) {
        self.0.set(self.0.get() + 1);
    }

    /// How many since this was last asked.
    fn take(&self) -> u32 {
        self.0.take()
    }
}

fn background(h: &Harness, id: NodeId) -> Option<Color> {
    h.ui().style(id).expect("a live node").background_color
}

#[test]
fn text_follows_a_signal() {
    let mut h = Harness::new();
    let count = RwSignal::new(0);
    let label =
        h.mount(text(move || format!("{} left", count.get())));
    let parent =
        h.mount(div().child(move || count.get().to_string()));
    let child = h.ui().children(parent).next().unwrap();
    assert_eq!(h.ui().text(label), Some("0 left"), "before a frame");
    h.frame();
    assert!(!h.ui().next_frame().is_some());

    count.set(3);
    assert!(h.ui().next_frame().is_some());
    h.frame();
    assert_eq!(h.ui().text(label), Some("3 left"));
    assert_eq!(h.ui().text(child), Some("3"));
    assert!(!h.ui().next_frame().is_some());
}

#[test]
fn setting_a_signal_many_times_runs_what_follows_it_once() {
    let mut h = Harness::new();
    let count = RwSignal::new(0);
    let calls = Calls::default();
    let counted = calls.clone();
    h.mount(text(move || {
        counted.add();
        count.get().to_string()
    }));
    assert_eq!(calls.take(), 1);
    for n in 0..10 {
        count.set(n);
    }
    h.frame();
    assert_eq!(calls.take(), 1);
}

#[test]
fn each_property_follows_its_own_closure() {
    let mut h = Harness::new();
    let (wide, color) = (RwSignal::new(10.0), RwSignal::new(RED));
    let calls = Calls::default();
    let counted = calls.clone();
    let id = h.mount(
        div().height(px(10.0)).width(move || px(wide.get())).bg(
            move || {
                counted.add();
                color.get()
            },
        ),
    );
    h.frame();
    calls.take();

    wide.set(20.0);
    h.frame();
    assert_eq!(h.rect(id).width(), 20.0);
    assert_eq!(calls.take(), 0, "the colour wasn't asked for");

    color.set(BLUE);
    h.frame();
    assert_eq!(background(&h, id), Some(BLUE));
    assert_eq!(h.rect(id).width(), 20.0);

    // Set to what it was: nothing to draw again.
    color.set(BLUE);
    h.frame();
    assert!(h.ui().damage(h.window()).rects().is_empty());
}

#[test]
fn closures_return_whatever_the_property_takes() {
    let mut h = Harness::new();
    let on = RwSignal::new(false);
    let pad = RwSignal::new(1.0);
    let id = h.mount(
        div()
            .color(RED)
            .background(move || {
                if on.get() {
                    current_color()
                } else {
                    BLUE.into()
                }
            })
            .width(move || pct(if on.get() { 50.0 } else { 100.0 }))
            .padding(move || (px(pad.get()), px(8.0)))
            .gap(move || px(pad.get())),
    );
    h.frame();
    assert_eq!(background(&h, id), Some(BLUE));
    on.set(true);
    pad.set(3.0);
    h.frame();
    assert_eq!(background(&h, id), Some(RED));
    let style = h.ui().style(id).unwrap();
    assert_eq!((style.padding.top, style.padding.left), (3.0, 8.0));
    assert_eq!((style.row_gap, style.column_gap), (3.0, 3.0));
}

#[test]
fn a_state_styles_by_a_variable_that_follows_a_signal() {
    let mut h = Harness::new();
    let color = RwSignal::new(RED);
    let accent = var("accent");
    let id = h.mount(
        div()
            .size(5)
            .set_var(accent, move || color.get())
            .hover(|s| s.background(accent)),
    );
    h.frame();
    h.move_to((5.0, 5.0));
    h.frame();
    assert_eq!(background(&h, id), Some(RED));
    color.set(BLUE);
    h.frame();
    assert_eq!(background(&h, id), Some(BLUE));
}

#[test]
fn what_is_set_last_wins() {
    let mut h = Harness::new();
    let (a, b) = (RwSignal::new(1.0), RwSignal::new(2.0));
    let follows = || div().width(move || px(a.get()));
    let closure = h.mount(follows().width(move || px(b.get())));
    let value = h.mount(follows().width(px(5.0)));
    let style = h.mount(follows().style(Style::new().width(px(6.0))));
    let part = h.mount(
        div()
            .padding(move || px(a.get()))
            .padding_left(px(7.0))
            .padding_top(move || px(b.get())),
    );
    for (set_a, set_b) in [(10.0, 20.0), (11.0, 21.0)] {
        // `a` last, so its closures would run last.
        b.set(set_b);
        a.set(set_a);
        h.frame();
        assert_eq!(h.rect(closure).width(), set_b);
        assert_eq!(h.rect(value).width(), 5.0);
        assert_eq!(h.rect(style).width(), 6.0);
        let padding = h.ui().style(part).unwrap().padding;
        assert_eq!(
            [padding.top, padding.right, padding.left],
            [set_b, set_a, 7.0]
        );
    }
}

#[test]
fn classes_and_disabling_follow_signals() {
    let mut h = Harness::new();
    let done = RwSignal::new(false);
    let id = h.mount(
        div()
            .class_if(move || done.get(), css::done)
            .set_disabled(move || done.get()),
    );
    let fixed = h.mount(
        div().class_if(true, css::done).class_if(false, css::done),
    );
    h.frame();
    assert!(!h.ui().has_class(id, css::done));
    assert!(!h.ui().has_class(fixed, css::done));
    done.set(true);
    h.frame();
    assert!(h.ui().has_class(id, css::done));
    assert_eq!(h.ui().style(id).unwrap().opacity, 0.5);
    assert!(h.ui().flags(id).unwrap().contains(Flags::DISABLED));
    done.set(false);
    h.frame();
    assert!(!h.ui().has_class(id, css::done));
    assert!(!h.ui().flags(id).unwrap().contains(Flags::DISABLED));
}

#[test]
fn a_handler_sets_a_signal_and_the_next_frame_shows_it() {
    let mut h = Harness::new();
    let count = RwSignal::new(0);
    let id = h.mount(
        div()
            .size(5)
            .child(move || count.get().to_string())
            .on_click(move |_| count.update(|n| *n += 1)),
    );
    h.frame();
    h.click(id);
    assert!(h.ui().next_frame().is_some());
    h.frame();
    let label = h.ui().children(id).next().unwrap();
    assert_eq!(h.ui().text(label), Some("1"));
}

#[test]
fn a_memo_passes_on_only_what_differs() {
    let mut h = Harness::new();
    let count = RwSignal::new(0);
    let even = Memo::new(move |_| count.get() % 2 == 0);
    let calls = Calls::default();
    let counted = calls.clone();
    let id = h.mount(text(move || {
        counted.add();
        if even.get() { "even" } else { "odd" }
    }));
    calls.take();
    count.set(2);
    h.frame();
    assert_eq!(calls.take(), 0);
    count.set(3);
    h.frame();
    assert_eq!(calls.take(), 1);
    assert_eq!(h.ui().text(id), Some("odd"));
}

#[test]
fn only_what_was_read_last_is_followed() {
    let mut h = Harness::new();
    let (first, a, b) =
        (RwSignal::new(true), RwSignal::new(1), RwSignal::new(2));
    let calls = Calls::default();
    let counted = calls.clone();
    let id = h.mount(text(move || {
        counted.add();
        let shown = if first.get() { a.get() } else { b.get() };
        shown.to_string()
    }));
    first.set(false);
    h.frame();
    assert_eq!(h.ui().text(id), Some("2"));
    calls.take();
    a.set(10);
    h.frame();
    assert_eq!(calls.take(), 0);
    b.set(20);
    h.frame();
    assert_eq!(h.ui().text(id), Some("20"));
}

#[test]
fn effects_run_in_the_frame_before_what_they_set_is_shown() {
    let mut h = Harness::new();
    let (from, to) = (RwSignal::new(1), RwSignal::new(0));
    let calls = Calls::default();
    let counted = calls.clone();
    let id = h.mount(text(move || {
        counted.add();
        to.get().to_string()
    }));
    let effect =
        Effect::new(move || to.set(from.get() * untrack(|| 10)));
    assert_eq!(h.ui().text(id), Some("0"), "not before a frame");
    h.frame();
    assert_eq!(h.ui().text(id), Some("10"));

    calls.take();
    from.set(2);
    to.set(5);
    h.frame();
    assert_eq!(h.ui().text(id), Some("20"));
    assert_eq!(calls.take(), 1, "set once, to what it ends as");

    effect.stop();
    from.set(3);
    h.frame();
    assert_eq!(h.ui().text(id), Some("20"));
}

#[test]
fn an_effect_drops_what_it_made_before_it_runs_again() {
    let mut ui = Ui::new();
    let from = RwSignal::new(1);
    let log = Rc::new(RefCell::new(Vec::new()));
    let effect = Effect::new({
        let log = Rc::clone(&log);
        move || {
            let n = from.get();
            log.borrow_mut().push(format!("run {n}"));
            let log = Rc::clone(&log);
            on_cleanup(move || {
                log.borrow_mut().push(format!("clean {n}"));
            });
        }
    });
    ui.frame(Duration::ZERO);
    from.set(2);
    ui.frame(Duration::ZERO);
    effect.stop();
    assert_eq!(
        log.borrow().as_slice(),
        ["run 1", "clean 1", "run 2", "clean 2"]
    );
}

#[test]
fn an_effect_can_stop_itself() {
    let mut ui = Ui::new();
    let from = RwSignal::new(0);
    let calls = Calls::default();
    let effect = Rc::new(Cell::new(None::<Effect>));
    effect.set(Some(Effect::new({
        let (effect, calls) = (Rc::clone(&effect), calls.clone());
        move || {
            calls.add();
            if from.get() == 1 {
                effect.get().expect("made before a frame").stop();
            }
        }
    })));
    for n in 0..4 {
        from.set(n);
        ui.frame(Duration::ZERO);
    }
    assert_eq!(calls.take(), 2);
}

#[test]
fn effects_that_set_each_other_for_ever_dont_stop_the_frame() {
    let mut ui = Ui::new();
    let count = RwSignal::new(0_u32);
    let effect = Effect::new(move || count.update(|n| *n += 1));
    let again = Effect::new(move || {
        count.get();
        count.update(|n| *n += 1);
    });
    ui.frame(Duration::ZERO);
    assert!(ui.next_frame().is_some(), "the rest is for the next");
    effect.stop();
    again.stop();
    ui.frame(Duration::ZERO);
    assert!(!ui.next_frame().is_some());
}

#[test]
fn what_a_view_makes_goes_with_its_nodes() {
    let mut h = Harness::new();
    let outside = RwSignal::new(0);
    let calls = Calls::default();
    let cleaned = Calls::default();
    let held = Rc::new(());
    let root = h.root();
    let view = {
        let (calls, cleaned) = (calls.clone(), cleaned.clone());
        let held = Rc::clone(&held);
        move || {
            let inside = RwSignal::new(held);
            let counted = calls.clone();
            Effect::new(move || {
                outside.get();
                counted.add();
            });
            on_cleanup(move || cleaned.add());
            div().child(move || {
                calls.add();
                let count = inside.with(Rc::strong_count);
                format!("{} {count}", outside.get())
            })
        }
    };
    let id = h.ui_mut().mount_view(root, view).unwrap();
    h.frame();
    assert_eq!(calls.take(), 2, "the text and the effect");
    assert_eq!(Rc::strong_count(&held), 2);

    // Waiting to run when they go: they never do.
    outside.set(1);
    h.ui_mut().remove(id).unwrap();
    assert_eq!(cleaned.take(), 1);
    assert_eq!(Rc::strong_count(&held), 1);
    h.frame();
    outside.set(2);
    h.frame();
    assert_eq!(calls.take(), 0);
}

#[test]
fn a_view_that_cant_be_mounted_isnt_made() {
    let mut h = Harness::new();
    let leaf = h.mount("text");
    let made = h.ui_mut().mount_view(leaf, || -> &str {
        panic!("it has nowhere to go")
    });
    assert!(made.is_err());
}

#[test]
fn a_memo_is_given_its_last_value() {
    let count = RwSignal::new(3);
    let most = Memo::new(move |before: Option<&i32>| {
        before.map_or(count.get(), |&before| before.max(count.get()))
    });
    assert_eq!(most.get(), 3);
    count.set(5);
    assert_eq!(most.get(), 5);
    count.set(1);
    assert_eq!(most.get(), 5);
}

/// Makes a signal holding `held` in a click, as a handler would.
fn hold_on_click(held: &Rc<()>) -> scenery_ui::Div {
    let held = Rc::clone(held);
    div().size(10).on_click(move |_| {
        let _ = RwSignal::new(Rc::clone(&held));
    })
}

#[test]
fn what_a_handler_makes_goes_with_its_component() {
    let mut h = Harness::new();
    let held = Rc::new(());
    let root = h.root();
    // On a node inside the one `mount_view` returns.
    let id = h
        .ui_mut()
        .mount_view(root, || div().child(hold_on_click(&held)))
        .unwrap();
    let button = h.ui().children(id).next().unwrap();
    h.frame();
    h.click(button);
    h.click(button);
    assert_eq!(Rc::strong_count(&held), 4, "and the handler's own");
    h.ui_mut().remove(id).unwrap();
    h.frame();
    assert_eq!(Rc::strong_count(&held), 1);
}

#[test]
fn what_a_handler_outside_a_component_makes_goes_with_the_ui() {
    let held = Rc::new(());
    let mut h = Harness::new();
    let id = h.mount(hold_on_click(&held));
    h.frame();
    h.click(id);
    h.ui_mut().remove(id).unwrap();
    h.frame();
    assert_eq!(Rc::strong_count(&held), 2);
    drop(h);
    assert_eq!(Rc::strong_count(&held), 1);
}

#[test]
fn a_handler_can_replace_its_component_with_another() {
    let mut h = Harness::new();
    let root = h.root();
    let count = RwSignal::new(0);
    let next = move || {
        let shown = RwSignal::new("next");
        div()
            .child(move || format!("{} {}", shown.get(), count.get()))
    };
    let first = move || {
        div().size(10).on_click(move |cx| {
            let first = cx.node();
            let late = RwSignal::new("made in the click");
            cx.defer(move |ui| {
                assert_eq!(late.get(), "made in the click");
                ui.remove(first).unwrap();
                ui.mount_view(root, next).unwrap();
            });
        })
    };
    let id = h.ui_mut().mount_view(root, first).unwrap();
    h.frame();
    h.click(id);
    h.frame();
    let now = h.ui().children(root).next().unwrap();
    let label = h.ui().children(now).next().unwrap();
    assert_eq!(h.ui().text(label), Some("next 0"));
    // The first one's going left its signal be.
    count.set(1);
    h.frame();
    assert_eq!(h.ui().text(label), Some("next 1"));
}

#[test]
fn a_shared_signal_outlives_where_it_was_made() {
    let mut h = Harness::new();
    let root = h.root();
    let held = Rc::new(());
    let kept = Rc::new(RefCell::new(Vec::new()));
    let add = {
        let (held, kept) = (Rc::clone(&held), Rc::clone(&kept));
        move || {
            div().size(10).on_click(move |_| {
                let shared = ArcRwSignal::new(Rc::clone(&held));
                kept.borrow_mut().push(shared);
            })
        }
    };
    let button = h.ui_mut().mount_view(root, add).unwrap();
    h.frame();
    h.click(button);
    h.ui_mut().remove(button).unwrap();
    h.frame();
    assert_eq!(Rc::strong_count(&held), 2, "only the list's");

    let shared = kept.borrow()[0].clone();
    let view = move || {
        let local = RwSignal::from(shared);
        text(move || local.with(Rc::strong_count).to_string())
    };
    let label = h.ui_mut().mount_view(root, view).unwrap();
    assert_eq!(h.ui().text(label), Some("2"));
    let another = Rc::clone(&held);
    kept.borrow()[0].set(another);
    h.frame();
    assert_eq!(h.ui().text(label), Some("2"));

    kept.borrow_mut().clear();
    assert_eq!(Rc::strong_count(&held), 2, "the view holds it");
    h.ui_mut().remove(label).unwrap();
    assert_eq!(Rc::strong_count(&held), 1);
}

#[test]
fn a_node_ref_names_its_node_while_it_is_there() {
    let mut h = Harness::new();
    let root = h.root();
    let (there, panel) = (RwSignal::new(true), NodeRef::new());
    assert_eq!(panel.get(), None);
    let app = h
        .ui_mut()
        .mount_view(root, || {
            div()
                .child(show(
                    move || there.get(),
                    move || div().node_ref(panel),
                ))
                .child(move || match panel.get() {
                    Some(_) => "open",
                    None => "closed",
                })
        })
        .unwrap();
    h.frame();
    let says = |h: &Harness| {
        let last = h.ui().children(app).last().unwrap();
        h.ui().text(last).map(str::to_owned)
    };
    let first = panel.get().expect("it was made");
    assert_eq!(h.ui().parent(first), Some(app));
    assert_eq!(says(&h).as_deref(), Some("open"));

    there.set(false);
    h.frame();
    assert_eq!(panel.get(), None);
    assert_eq!(says(&h).as_deref(), Some("closed"));

    there.set(true);
    h.frame();
    assert!(panel.get().is_some_and(|id| id != first));
    assert_eq!(says(&h).as_deref(), Some("open"));
}

#[test]
fn a_node_ref_can_be_one_of_several_and_move_on() {
    let mut h = Harness::new();
    let (inner, outer) = (NodeRef::new(), NodeRef::new());
    let a = h.mount(div().node_ref(inner).node_ref(outer));
    assert_eq!((inner.get(), outer.get()), (Some(a), Some(a)));
    let b = h.mount(div().node_ref(outer));
    h.ui_mut().remove(a).unwrap();
    assert_eq!((inner.get(), outer.get()), (None, Some(b)));
}

#[test]
fn a_node_ref_goes_with_its_component() {
    let mut h = Harness::new();
    let root = h.root();
    let made = Rc::new(Cell::new(None));
    let keep = Rc::clone(&made);
    let id = h
        .ui_mut()
        .mount_view(root, move || {
            let node = NodeRef::new();
            keep.set(Some(node));
            div().node_ref(node)
        })
        .unwrap();
    h.ui_mut().remove(id).unwrap();
    h.frame();
    let gone = made.take().unwrap();
    assert_eq!(format!("{gone:?}"), "NodeRef(None)");
}
