//! What is drawn over the node pointed at: its boxes, in the colours
//! browsers give them, and what it is.

use std::time::Duration;

use kurbo::{Insets, Rect, Size};
use scenery_ui::devtools::BoxModel;
use scenery_ui::style::{Class, Extent, Styled, auto, px};
use scenery_ui::{
    Div, IntoNode, NodeBuilder, NodeId, ParentBuilder, RwSignal, Ui,
    WindowId, div, each, show, text,
};

use crate::shared::{Shared, dotted, name, round};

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
        Some(Self {
            boxes,
            words: [
                name(node.kind, node.name).to_owned(),
                dotted(&node.classes),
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

/// The most of several nodes that are pointed out: more would cover the
/// window, and each is a node to draw.
const MOST: usize = 200;

/// Where those of `nodes` are that can be seen in `window`.
pub(crate) fn areas(
    ui: &Ui,
    window: WindowId,
    nodes: &[NodeId],
) -> Vec<Rect> {
    let all = ui.viewport(window).0.to_rect();
    nodes
        .iter()
        .filter(|&&id| {
            ui.inspect_node(id).is_some_and(|node| node.is_there)
        })
        .filter_map(|&id| Some(ui.box_model(id)?.border))
        .filter(|area| !area.intersect(all).is_zero_area())
        .take(MOST)
        .collect()
}

/// An area just drawn again.
#[derive(Clone)]
pub(crate) struct Flash {
    /// Which it is of all there were: when its frame was, and which
    /// there.
    number: (u128, usize),
    area: Rect,
    start: Duration,
}

impl Flash {
    /// How long one shows: as its transition in `highlight.css`.
    const TIME: Duration = Duration::from_millis(400);

    pub(crate) fn new(
        number: (u128, usize),
        area: Rect,
        start: Duration,
    ) -> Self {
        Self {
            number,
            area,
            start,
        }
    }

    pub(crate) fn is_over(&self, now: Duration) -> bool {
        now >= self.start + Self::TIME
    }

    /// Whether it is of `area`.
    pub(crate) fn is_of(&self, area: Rect) -> bool {
        self.area == area
    }

    fn view(self) -> Div {
        placed(self.area).class(css::flash)
    }
}

/// A box over `area` of the window.
fn placed(area: Rect) -> Div {
    div()
        .left(px(area.x0))
        .top(px(area.y0))
        .width(px(area.width()))
        .height(px(area.height()))
}

/// All that is drawn over the inspected window: areas drawn again, and
/// the node pointed at, if there is one.
pub(crate) fn view(shared: Shared) -> impl IntoNode {
    let Shared {
        highlight: shown,
        flashes,
        outlined,
        ..
    } = shared;
    let flashes = each(
        move || flashes.get(),
        |flash| flash.number,
        Flash::view,
    );
    let outlined = each(
        move || outlined.get().into_iter().enumerate(),
        // Another place is another node, as they are only looked at.
        |(at, area)| {
            (
                *at,
                [area.x0, area.y0, area.x1, area.y1]
                    .map(f64::to_bits),
            )
        },
        |(_, area)| placed(area).class(css::outlined),
    );
    div()
        .class(css::all)
        .child(flashes)
        .child(outlined)
        .child(show(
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
