//! Draws a `scenery_render::DisplayList` with an instanced wgpu pipeline for
//! simple shapes, and `vello_gpu` for the rest.
//!
//! Each frame is planned on the CPU into runs, in paint order: rectangles,
//! circles and segments the shape pipeline can draw exactly become 64-byte
//! instances, one instanced draw per run; everything else is drawn by
//! `vello_gpu`, straight into the target over what's under it, and
//! prepared again only when it changes. See `docs/render.md`.
//!
//! # Examples
//!
//! ```no_run
//! # fn draw(
//! #     device: &wgpu::Device,
//! #     queue: &wgpu::Queue,
//! #     view: &wgpu::TextureView,
//! #     list: &scenery_render::DisplayList,
//! # ) -> Result<(), scenery_render_wgpu::Error> {
//! use peniko::Color;
//! use scenery_render_wgpu::{Frame, Renderer, Target};
//!
//! let mut renderer = Renderer::new(device, None);
//! renderer.render(
//!     device,
//!     queue,
//!     Frame {
//!         list,
//!         background: Color::BLACK,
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
mod paths;
mod pipeline;
mod plan;
mod renderer;
mod shadows;
#[cfg(feature = "text-atlas")]
mod text;

/// The frame plan without a GPU, for the callgrind harness
/// (`scripts/callgrind/wgpu_plan`), which counts the CPU's share of a
/// frame. Not part of the API.
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct BenchPlan(plan::Plan);

#[cfg(feature = "bench-internals")]
impl BenchPlan {
    /// Plans `list` as `Renderer::render` does, keeping allocations
    /// and the glyph atlas between calls, and returns how many instances
    /// it made. The atlas's uploads are dropped, as no texture takes them.
    pub fn rebuild(
        &mut self,
        list: &scenery_render::DisplayList,
        width: u32,
        height: u32,
    ) -> usize {
        self.0.rebuild(list, width, height);
        #[cfg(feature = "text-atlas")]
        self.0.text_mut().atlas_mut().clear_uploads();
        self.0.instances().len()
    }
}

pub use pipeline::TARGET_FORMAT;
pub use renderer::{Error, Frame, Renderer, Stats, Target};

use scenery_render::Item;

/// Whether the shape pipeline draws `item`, rather than `vello_gpu`: rectangles
/// with any corner radii, circles, segments and box shadows, unless
/// dashed, stroked in a way it can't draw exactly, or filled with a
/// gradient it can't draw (a radial one between two centres).
///
/// Glyph runs are `false` here: whether the atlas draws one also depends
/// on its font and the atlas's room, which [`Stats::atlas_glyphs`] shows.
#[must_use]
pub fn draws_instanced(item: &Item<'_>) -> bool {
    instance::Instance::of(
        item,
        &mut gradients::Gradients::default(),
        &mut shadows::Shadows::default(),
    )
    .is_some()
}
