//! What a 2D frame draws: the [`Sink`] a painter sends items to, the
//! [`DisplayList`] that records them, and the [`Movie`] a player shows.
//!
//! Backends are separate crates, each implementing the sink in its own
//! form: `scenery_render_vello` records into a `vello::Scene`,
//! `scenery_render_vello_cpu` draws into a pixel buffer with no GPU, and
//! `scenery_render_wgpu` draws a recorded list with instanced pipelines.
//! Shapes and transforms are kurbo's `f64` types, passed on exactly as
//! given, except boxes: a [`RoundedBox`] has a radius per corner, fitted
//! as CSS fits them. See `docs/render.md` for the design.
//!
//! # Examples
//!
//! ```
//! use kurbo::{Affine, Rect, Stroke};
//! use peniko::Color;
//! use scenery_render::{
//!     DisplayList, Paint, RoundedBox, Sink, StrokePaint,
//! };
//!
//! let outline = Stroke::new(2.0);
//! let mut list = DisplayList::new();
//! list.rect(
//!     Affine::IDENTITY,
//!     RoundedBox::new(Rect::new(0.0, 0.0, 40.0, 20.0), 4.0),
//!     Paint {
//!         fill: Some(Color::BLACK.into()),
//!         stroke: Some(StrokePaint {
//!             style: &outline,
//!             color: Color::WHITE,
//!         }),
//!     },
//! );
//! assert_eq!(list.len(), 1);
//! ```
#![warn(missing_docs)]

mod damage;
mod display_list;
mod gradients;
mod mask;
mod movie;
mod rounded_box;
mod shadow;
mod sink;
#[cfg(any(test, feature = "test-util"))]
pub mod test_util;
mod transformed;

pub use damage::Damage;
pub use display_list::{DisplayList, Item};
pub use gradients::{PlacedGradient, layer_area};
pub use mask::{Feather, Mask, SoftEdge, SoftPiece};
pub use movie::{Changes, Movie, View};
pub use rounded_box::{RoundedBox, RoundedBoxPath};
pub use shadow::{CastShadow, Shadow, ShadowArea, ShadowPiece};
pub use sink::{
    ClipShape, Fill, Glyph, GlyphMethod, GlyphRun, GlyphStyle,
    GlyphTransform, Paint, Sink, StrokePaint,
};
pub use transformed::Transformed;
