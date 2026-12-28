//! Author 2D animations with [canvas] and preview them with the player.
//!
//! The player draws with the backend its feature names: `wgpu` (default),
//! `vello`, `vello_gpu`, or `vello_cpu` for no GPU at all. Disable default
//! features for headless scenes.
//!
//! Text is in Fira Sans Regular, the `fira-sans` feature, unless another
//! font is registered with [`fonts`].
//! Enable `math` for LaTeX, `layout` for flex
//! layout and `audio` for sound events.

pub use motiongfx;
pub use scenery_chart as chart;
pub use scenery_motiongfx as authoring;
#[cfg(feature = "audio")]
pub use scenery_motiongfx::audio;
pub use scenery_motiongfx::canvas;
pub use scenery_motiongfx::canvas::fonts;
pub use scenery_motiongfx::properties;
pub use scenery_render as render;

#[cfg(feature = "player")]
mod window;
#[cfg(feature = "player")]
pub use scenery_player::{self as player, PlaybackMode};
#[cfg(feature = "player")]
pub use window::{RunError, Window};

/// Common scene types, animation traits, colours and timing helpers.
pub mod prelude {
    #[cfg(feature = "player")]
    pub use crate::{PlaybackMode, RunError, Window};
    pub use motiongfx::prelude::{ease, ms, s};
    pub use scenery_motiongfx::canvas::{colors::*, prelude::*};
}
