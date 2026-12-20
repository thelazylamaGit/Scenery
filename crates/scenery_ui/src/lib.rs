//! A retained UI framework for Scenery, drawn through `scenery_render` with
//! any backend.
//!
//! A [`Ui`] keeps every node in one arena, linked into trees: a content
//! root and an overlay per window. Nodes are described with builders
//! ([`div`], [`text`], [`custom`]) and mounted; after that they are named
//! by [`NodeId`]s, which stay valid until the node is removed, and are
//! moved between parents, roots and windows keeping their state.
//!
//! ```
//! use scenery_ui::{Ui, div, text};
//!
//! let mut ui = Ui::new();
//! let window = ui.add_window();
//! let controls = ui
//!     .mount(ui.content(window), div().child(text("Play")).child("Stop"))
//!     .unwrap();
//! assert_eq!(ui.children(controls).count(), 2);
//! ui.frame();
//! ```
//!
//! Nodes are styled with CSS's properties ([`style`]), on the builders or
//! as values shared between nodes, with states such as hover, variables
//! and inheritance.
//!
//! [`Ui::frame`] resolves styles, lays the trees out (through cephal), places nodes in
//! their windows and records what changed nodes draw, each node keeping
//! its recording until it changes; [`Ui::paint`] then draws a window into
//! any `scenery_render` sink, and [`Ui::damage`] says what changed.
//!
//! [`Ui::input`] takes a window's pointer, keyboard and text events and
//! sends them to the nodes' handlers, which the builders add
//! ([`Div::on_click`] and the like) and a [`Widget`] has as methods.
//! The tree stays as it is while an event travels: handlers
//! [defer](EventCx::defer) changes to it until after.
//!
//! Being built in the order [the design](https://github.com/thelazylamaGit/Scenery/blob/main/docs/scenery-ui.md)
//! sets out; stylesheets and reactivity come next.
#![warn(missing_docs)]

pub mod arena;
mod element;
mod event;
mod flags;
pub mod harness;
mod layout;
mod node;
mod paint;
pub mod style;
mod style_store;
mod text;
mod ui;
mod widget;

pub use element::{
    Custom, Div, Element, IntoNode, Surface, Text, canvas, custom,
    div, surface, text,
};
pub use event::{
    DragData, DragEvent, DragKind, EventCx, FocusEvent, Handlers,
    Input, Outcome, Phase, TextEvent,
};
pub use flags::Flags;
pub use node::{NodeId, NodeKind};
pub use paint::{Damage, SurfaceSlot};
pub use ui::{TreeError, Ui, WindowId};
/// The crate whose pointer and keyboard events [`Input`] carries.
pub use ui_events;
pub use widget::{Available, MeasureCx, PaintCx, Space, Widget};
