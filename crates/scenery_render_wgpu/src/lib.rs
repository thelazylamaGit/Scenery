//! Draws a `scenery_render::DisplayList` with an instanced wgpu pipeline for
//! simple shapes, and Vello for the rest.
//!
//! Each frame is planned on the CPU into runs, in paint order: rectangles,
//! circles and segments the shape pipeline can draw exactly become 60-byte
//! instances, one instanced draw per run; everything else is drawn by a
//! Vello renderer the caller lends, straight into the target when nothing
//! lies under it and otherwise into a scratch texture composited at its
//! place. See `docs/render.md`.
//!
//! # Examples
//!
//! ```no_run
//! # fn draw(
//! #     device: &vello::wgpu::Device,
//! #     queue: &vello::wgpu::Queue,
//! #     vello: &mut vello::Renderer,
//! #     view: &vello::wgpu::TextureView,
//! #     list: &scenery_render::DisplayList,
//! # ) -> Result<(), scenery_render_wgpu::Error> {
//! use peniko::Color;
//! use scenery_render_wgpu::{Frame, Renderer, Target};
//!
//! let mut renderer = Renderer::new(device, None);
//! renderer.render(
//!     device,
//!     queue,
//!     vello,
//!     Frame {
//!         list,
//!         background: Color::BLACK,
//!         overlay: None,
//!     },
//!     Target {
//!         view,
//!         width: 1280,
//!         height: 720,
//!     },
//! )?;
//! # Ok(())
//! # }
//! ```
#![warn(missing_docs)]

mod bounds;
mod clips;
mod gradients;
mod instance;
mod kind;
mod layers;
mod pipeline;
mod plan;
mod renderer;
mod shadows;

pub use pipeline::TARGET_FORMAT;
pub use renderer::{Error, Frame, Renderer, Stats, Target};

use scenery_render::Item;

/// Whether the shape pipeline draws `item`, rather than Vello: rectangles
/// with one corner radius, circles, segments and box shadows, unless
/// dashed, stroked in a way it can't draw exactly, or filled with a
/// gradient it can't draw (a radial one between two centres).
#[must_use]
pub fn draws_instanced(item: &Item<'_>) -> bool {
    instance::Instance::of(
        item,
        &mut gradients::Gradients::default(),
        &mut shadows::Shadows::default(),
    )
    .is_some()
}
