//! What is drawn over the node pointed at: its boxes, in the colours
//! browsers give them, and what it is.

use kurbo::{Insets, Rect, Size};
use scenery_ui::devtools::BoxModel;
use scenery_ui::style::{Class, Extent, Styled, auto, px};
use scenery_ui::{
    Div, IntoNode, NodeId, NodeKind, RwSignal, Ui, WindowId, div,
    show, text,
};

mod css {
    scenery_ui::include_css!("highlight.css");
}

/// How much room the label is given below or above a node: more than it
/// takes, with its margins.
const LABEL: f64 = 34.0;

/// A node pointed at, as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    boxes: BoxModel,
    /// What it is, its classes, and its size.
    words: [String; 3],
    /// The size of the window it is in.
    window: Size,
}

impl Shown {
    /// `id` of `ui`, if it is there to point at.
    pub(crate) fn of(
        ui: &Ui,
        window: WindowId,
        id: NodeId,
    ) -> Option<Self> {
        let node =
            ui.inspect_node(id).filter(|node| node.is_there)?;
        let boxes = ui.box_model(id)?;
        let size = boxes.border.size();
        let round = |v: f64| (v * 100.0).round() / 100.0;
        Some(Self {
            boxes,
            words: [
                name(node.kind, node.name).to_owned(),
                node.classes
                    .iter()
                    .map(|c| format!(".{c}"))
                    .collect(),
                format!(
                    "{} × {}",
                    round(size.width),
                    round(size.height)
                ),
            ],
            window: ui.viewport(window).0,
        })
    }
}

/// What a node of `kind` is called, whose widget is `widget`.
pub(crate) fn name(
    kind: NodeKind,
    widget: Option<&'static str>,
) -> &'static str {
    match kind {
        NodeKind::Div => "div",
        NodeKind::Text => "text",
        NodeKind::Custom => widget.unwrap_or("custom"),
        NodeKind::Surface => "surface",
        NodeKind::Field => "field",
    }
}

/// All that is drawn over the inspected window: `shown`, if there is one.
pub(crate) fn view(shown: RwSignal<Option<Shown>>) -> impl IntoNode {
    div().class(css::all).child(show(
        move || shown.with(Option::is_some),
        move || {
            div()
                .class(css::all)
                .child(boxes(shown))
                .child(label(shown))
        },
    ))
}

/// Reads `shown`, or `T`'s default while it is on its way out.
fn read<T: Default>(
    shown: RwSignal<Option<Shown>>,
    f: impl FnOnce(&Shown) -> T,
) -> T {
    shown.with(|shown| shown.as_ref().map(f).unwrap_or_default())
}

/// The four boxes, each a border around the next.
fn boxes(shown: RwSignal<Option<Shown>>) -> Div {
    // A negative margin takes up no room to draw.
    let outer = |b: &BoxModel| b.margin.union(b.border);
    let at = move |f: fn(Rect) -> f64| {
        move || px(read(shown, |s| f(outer(&s.boxes))))
    };
    ring(css::margin, shown, move |b| outer(b) - b.border)
        .left(at(|r| r.x0))
        .top(at(|r| r.y0))
        .width(at(|r| r.width()))
        .height(at(|r| r.height()))
        .child(
            ring(css::border, shown, |b| b.border - b.padding)
                .class(css::inside)
                .child(
                    ring(css::padding, shown, |b| {
                        b.padding - b.content
                    })
                    .class(css::inside)
                    .child(div().class(css::content)),
                ),
        )
}

/// A box with borders as wide as `sides` says.
fn ring(
    look: Class,
    shown: RwSignal<Option<Shown>>,
    sides: impl Fn(&BoxModel) -> Insets + Copy + 'static,
) -> Div {
    let side = move |f: fn(Insets) -> f64| {
        move || px(read(shown, |s| f(sides(&s.boxes))))
    };
    div()
        .class(look)
        .border_left_width(side(|i| i.x0))
        .border_top_width(side(|i| i.y0))
        .border_right_width(side(|i| i.x1))
        .border_bottom_width(side(|i| i.y1))
}

/// What the node is, below it if there is room, or else above, or else in
/// it.
fn label(shown: RwSignal<Option<Shown>>) -> impl IntoNode {
    let word =
        move |at: usize| move || read(shown, |s| s.words[at].clone());
    // The side nearer to it is fixed, so that however wide it is, it
    // stays in the window.
    let place = move |f: fn(Rect, Size) -> Option<f64>| {
        move || -> Extent {
            read(shown, |s| {
                let all = s.boxes.margin.union(s.boxes.border);
                f(all, s.window).map(|at| at.max(0.0))
            })
            .map_or(auto(), |at| px(at).into())
        }
    };
    div()
        .class(css::label)
        .left(place(|r, w| on_left(r, w).then_some(r.x0)))
        .right(place(|r, w| {
            (!on_left(r, w)).then_some(w.width - r.x1)
        }))
        .top(place(|r, w| below(r, w).then_some(r.y1)))
        .bottom(place(|r, w| match below(r, w) {
            true => None,
            false if r.y0 >= LABEL => Some(w.height - r.y0),
            false => Some(0.0),
        }))
        .child(text(word(0)).class(css::name))
        .child(text(word(1)).class(css::classes))
        .child(text(word(2)).class(css::size))
}

/// Whether a label for `r` starts at its left edge, not its right.
fn on_left(r: Rect, window: Size) -> bool {
    r.center().x <= window.width / 2.0
}

fn below(r: Rect, window: Size) -> bool {
    r.y1 + LABEL <= window.height
}
