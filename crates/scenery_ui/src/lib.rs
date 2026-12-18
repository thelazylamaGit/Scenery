//! A retained UI framework for Scenery, drawn through `scenery_render` with
//! any backend.
//!
//! A [`Ui`] keeps every node in one arena, linked into trees: a content
//! root and an overlay per window. Nodes are described with builders
//! ([`view`], [`text`], [`custom`]) and mounted; after that they are named
//! by [`NodeId`]s, which stay valid until the node is removed, and are
//! moved between parents, roots and windows keeping their state.
//!
//! ```
//! use scenery_ui::{Ui, text, view};
//!
//! let mut ui = Ui::new();
//! let window = ui.add_window();
//! let controls = ui
//!     .mount(ui.content(window), view().child(text("Play")).child("Stop"))
//!     .unwrap();
//! assert_eq!(ui.children(controls).count(), 2);
//! ui.frame();
//! ```
//!
//! [`Ui::frame`] lays the trees out (through cephal), places nodes in
//! their windows and records what changed nodes draw, each node keeping
//! its recording until it changes; [`Ui::paint`] then draws a window into
//! any `scenery_render` sink, and [`Ui::damage`] says what changed.
//!
//! Being built in the order [the design](https://github.com/thelazylamaGit/Scenery/blob/main/docs/scenery-ui.md)
//! sets out; input, styles and reactivity come next.
#![warn(missing_docs)]

pub mod arena;
mod element;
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
    Custom, Element, IntoNode, Movie, Text, View, custom, movie,
    text, view,
};
pub use flags::Flags;
pub use node::{NodeId, NodeKind};
pub use paint::{Damage, MovieSlot};
pub use ui::{TreeError, Ui, WindowId};
pub use widget::{Available, MeasureCx, PaintCx, Space, Widget};
