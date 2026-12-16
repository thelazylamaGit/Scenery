//! A 2D world for motion graphics: objects in a hierarchy, stored so that
//! sampling a timeline writes straight into them, painting walks them in
//! order, and unchanged objects can be skipped.
//!
//! Every object is a node with a [`Transform`] and an opacity relative to
//! its parent, plus its kind's own data in a dense table of that kind
//! ([`Rectangle`]s, [`Circle`]s, …). [`Id`]s are typed and checked, so
//! `world[rect].size` reaches only rectangles and a removed object's ID
//! never reaches another. [`Painter`] sends a world to a
//! `scenery_render::Sink`. There is no timeline here: animation drives the
//! world from outside (see `scenery_motiongfx`), as can any loop that
//! steps it.
//!
//! The design and its measurements are in `docs/scenery-2d.md`.
//!
//! ```
//! use scenery_2d::{Circle, Rectangle, World};
//!
//! let mut world = World::new();
//! let ball = world.add(Circle::new(8.0));
//! let floor = world.add(Rectangle::new(400.0, 10.0));
//! for _ in 0..60 {
//!     world.transform_mut(ball).unwrap().position.y -= 2.0;
//!     world.update();
//! }
//! assert_eq!(world.transform(ball).unwrap().position.y, -120.0);
//! # let _ = floor;
//! ```
#![warn(missing_docs)]

mod clip;
mod geometry;
mod insert;
mod kinds;
#[cfg(feature = "layout")]
mod layout;
#[cfg(feature = "math")]
pub mod math;
mod paint;
mod storage;
mod transform;
mod world;

pub use clip::{Clip, ClipPath};
pub use insert::{Insert, Placed};
pub use kinds::{
    Camera, Chevron, Circle, Group, Kind, Line, Path, Rectangle,
    Selection, Text, Tip, TipShape, Triangle, Trim, anchor,
};
#[cfg(feature = "layout")]
pub use layout::{Align, Direction, Justify, Layout, LayoutShift};
pub use paint::Painter;
/// The box shadow type [`World::set_shadows`] takes, from
/// `scenery_render`.
pub use scenery_render::Shadow;
/// The mask type [`World::set_mask`] takes, from `scenery_render`.
pub use scenery_render::{Feather, Mask};
/// Text shaping and layout, whose types [`Text`] uses.
pub use scenery_text;
pub use storage::Id;
pub use transform::Transform;
#[cfg(feature = "layout")]
pub use world::ChildOrder;
pub use world::{Node, NodeId, World};
