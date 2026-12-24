//! The tree: a row for each node of the window, but for those in nodes
//! that are closed.

use std::collections::HashSet;

use kurbo::{Affine, PathEl};
use peniko::Color;
use scenery_render::{Paint, Sink};
use scenery_ui::devtools::TreeNode;
use scenery_ui::style::{Styled, px};
use scenery_ui::ui_events::keyboard::{Key, KeyState, NamedKey};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{
    Div, NodeId, Role, RwSignal, Selector, Ui, WindowId, canvas, div,
    each, text,
};

use crate::panel::{Section, css};
use crate::shared::{Shared, dotted, name};

/// How far down nodes are open to begin with. Enough to see how a window
/// is laid out, and not every row of a list in it.
const OPEN: usize = 3;

/// The most of a text that is read from a row.
const WORDS: usize = 60;

const ARROW: Color = Color::from_rgb8(0x9a, 0xa1, 0xad);

/// A node as the tree shows it. A row is made again if this changes, so
/// it holds no more than is seen.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Row {
    id: NodeId,
    depth: usize,
    /// Whether what is in it is listed, if anything is in it.
    open: Option<bool>,
    name: &'static str,
    classes: String,
    words: Option<String>,
    is_there: bool,
}

impl Row {
    fn new(
        node: &TreeNode,
        depth: usize,
        open: Option<bool>,
    ) -> Self {
        let words = node.text.as_deref().map(|text| {
            let mut words: String =
                text.chars().take(WORDS).collect();
            if words.len() < text.len() {
                words.push('…');
            }
            words
        });
        Self {
            id: node.id,
            depth,
            open,
            name: name(node.kind, node.name),
            classes: dotted(&node.classes),
            words,
            is_there: node.is_there,
        }
    }
}

/// The nodes of the window, as a tree.
#[derive(Clone, Copy)]
pub(crate) struct TreeSection {
    shared: Shared,
    rows: RwSignal<Vec<Row>>,
    /// Those opened or closed by hand, or to show one in them, and which
    /// it was. The others are open if they aren't far down.
    turned: RwSignal<(HashSet<NodeId>, HashSet<NodeId>)>,
    /// The selected node its rows were last opened and scrolled to.
    followed: RwSignal<Option<NodeId>>,
}

impl TreeSection {
    pub(crate) fn new(shared: Shared) -> Self {
        Self {
            shared,
            rows: RwSignal::new(Vec::new()),
            turned: RwSignal::default(),
            followed: RwSignal::new(None),
        }
    }

    /// Opens or closes `id`.
    fn turn(self, id: NodeId, open: bool) {
        self.turned.update(|(opened, closed)| {
            let (into, from) = match open {
                true => (opened, closed),
                false => (closed, opened),
            };
            into.insert(id);
            from.remove(&id);
        });
    }

    fn is_open(self, id: NodeId, depth: usize) -> bool {
        self.turned.with_untracked(|(opened, closed)| {
            opened.contains(&id)
                || (depth < OPEN && !closed.contains(&id))
        })
    }

    fn list(self, app: &Ui, window: WindowId) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut left = vec![(app.content(window), 0)];
        let overlay = app.overlay(window);
        if app.children(overlay).next().is_some() {
            left.insert(0, (overlay, 0));
        }
        while let Some((id, depth)) = left.pop() {
            let Some(node) = app.inspect_node(id) else {
                continue;
            };
            let inside = left.len();
            let open = self.is_open(id, depth);
            let mut children = app.children(id).peekable();
            let has_any = children.peek().is_some();
            if open {
                left.extend(children.map(|id| (id, depth + 1)));
                left[inside..].reverse();
            }
            rows.push(Row::new(
                &node,
                depth,
                has_any.then_some(open),
            ));
        }
        rows
    }

    /// Moves the selection or turns the selected row, as in any tree.
    fn key(self, key: NamedKey) -> bool {
        let selected = self.shared.selected.get_untracked();
        self.rows.with_untracked(|rows| {
            let at = rows.iter().position(|r| Some(r.id) == selected);
            let Some(at) = at else {
                return false;
            };
            let row = &rows[at];
            let to = match (key, row.open) {
                (NamedKey::ArrowDown, _) => Some(at + 1),
                (NamedKey::ArrowUp, _) => at.checked_sub(1),
                (NamedKey::ArrowRight, Some(false)) => {
                    self.turn(row.id, true);
                    None
                }
                (NamedKey::ArrowLeft, Some(true)) => {
                    self.turn(row.id, false);
                    None
                }
                (NamedKey::ArrowRight, Some(true)) => Some(at + 1),
                // To the one it is in.
                (NamedKey::ArrowLeft, _) => rows[..at]
                    .iter()
                    .rposition(|r| r.depth < row.depth),
                _ => return false,
            };
            if let Some(row) = to.and_then(|to| rows.get(to)) {
                self.shared.select(Some(row.id));
            }
            true
        })
    }

    fn row(
        self,
        row: Row,
        selected: Selector<Option<NodeId>>,
    ) -> Div {
        let Row { id, open, .. } = row;
        let hovered = self.shared.hovered;
        let arrow = canvas(move |cx, sink| {
            let center = cx.size().to_rect().center();
            let Some(open) = open else {
                return;
            };
            // Pointing at it, or down at what is in it.
            let side = [(-2.0, -3.5), (2.0, 0.0), (-2.0, 3.5)];
            let corner = |(x, y): (f64, f64)| {
                let turned = if open { (y, x) } else { (x, y) };
                center + turned
            };
            let [a, b, c] = side.map(corner);
            sink.outline(
                Affine::IDENTITY,
                &[
                    PathEl::MoveTo(a),
                    PathEl::LineTo(b),
                    PathEl::LineTo(c),
                    PathEl::ClosePath,
                ],
                Paint {
                    fill: Some(ARROW.into()),
                    stroke: None,
                },
            );
        });
        let mut nodes = div()
            .class(css::row)
            .class((!row.is_there).then_some(css::away))
            .class_if(
                move || selected.is_selected(&Some(id)),
                css::selected,
            )
            .role(Role::TreeItem)
            .padding_left(px(4.0 + 12.0 * row.depth as f64))
            .on_click(move |_| self.shared.select(Some(id)))
            .on_pointer(move |_, event| match event {
                PointerEvent::Enter(_) => hovered.set(Some(id)),
                PointerEvent::Leave(_)
                    if hovered.get_untracked() == Some(id) =>
                {
                    hovered.set(None);
                }
                _ => {}
            })
            .child(arrow.class(css::arrow).on_click(move |cx| {
                if let Some(open) = open {
                    self.turn(id, !open);
                    // Opening one isn't choosing it.
                    cx.stop_propagation();
                }
            }))
            .child(text(row.name).class(css::name));
        if !row.classes.is_empty() {
            nodes =
                nodes.child(text(row.classes).class(css::classes));
        }
        if let Some(words) = row.words {
            nodes = nodes
                .child(text(format!("“{words}”")).class(css::words));
        }
        nodes
    }
}

impl Section for TreeSection {
    fn view(&self) -> Div {
        let this = *self;
        // It opens at what is selected.
        this.followed.set(None);
        let selected = this.shared.selected;
        let selected = Selector::new(move || selected.get());
        div()
            .class(css::tree)
            .role(Role::Tree)
            .label("Nodes")
            .focusable(true)
            .on_key(move |cx, event| {
                if let Key::Named(key) = event.key
                    && event.state == KeyState::Down
                    && this.key(key)
                {
                    cx.prevent_default();
                    cx.stop_propagation();
                }
            })
            .child(
                each(
                    move || this.rows.get(),
                    Row::clone,
                    move |row| this.row(row, selected),
                )
                .virtualized(),
            )
    }

    fn read(&self, app: &mut Ui, window: WindowId, tools: &mut Ui) {
        let selected = self.shared.selected.get_untracked();
        let moved = selected != self.followed.get_untracked();
        if moved {
            self.followed.set(selected);
            let mut at = selected.and_then(|id| app.parent(id));
            while let Some(id) = at {
                self.turn(id, true);
                at = app.parent(id);
            }
        }
        // Those that are gone aren't turned any more.
        let gone = |ids: &HashSet<NodeId>| {
            ids.iter().any(|&id| !app.contains(id))
        };
        if self.turned.with_untracked(|(a, b)| gone(a) || gone(b)) {
            self.turned.update(|(opened, closed)| {
                opened.retain(|&id| app.contains(id));
                closed.retain(|&id| app.contains(id));
            });
        }
        let rows = self.list(app, window);
        let at = rows.iter().position(|row| Some(row.id) == selected);
        self.shared.set(self.rows, rows);
        if moved && let Some(at) = at {
            let list = tools
                .windows()
                .map(|window| tools.content(window))
                .flat_map(|root| tools.descendants(root))
                .find(|&id| tools.classes(id).contains(&css::tree));
            if let Some(list) = list {
                tools.scroll_to_row(list, at);
            }
        }
    }
}
