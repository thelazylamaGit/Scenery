//! Scenes that change while a window shows them.

use scenery_motiongfx::canvas::{CompiledScene, PaintedScene};
use scenery_player::NextMovie;

/// Replaces the scene of an open window, from any thread.
///
/// Give it to [`Window::run_live`](crate::Window::run_live), and
/// [`set`](Self::set) the next scene, on a clone, whenever there is one. The
/// window shows it at its next frame, at the same time and still playing or
/// paused.
#[derive(Clone, Debug, Default)]
pub struct NextScene(pub(crate) NextMovie<PaintedScene>);

impl NextScene {
    /// No scene yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Has the window play `scene` from its next frame, with its sound if
    /// the window plays any. One that was set before and not shown yet never
    /// is.
    pub fn set(&self, scene: CompiledScene) {
        #[cfg(feature = "audio")]
        {
            let score = scenery_motiongfx::audio::score(&scene);
            self.0.set_with_audio(PaintedScene::new(scene), score);
        }
        #[cfg(not(feature = "audio"))]
        self.0.set(PaintedScene::new(scene));
    }
}
