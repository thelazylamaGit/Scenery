//! What a window shows, made into display lists: the window laid out as
//! a `scenery_ui` tree, the movie painted into its node, and the
//! controls. Free of winit and of any presenter, so a window and a
//! headless capture draw exactly the same frames.

use kurbo::Size;
use scenery_render::{DisplayList, Transformed};
use scenery_ui::style::{Dimension, Display, FlexDirection};
use scenery_ui::{Flags, NodeId, Ui, WindowId, movie, view};

use crate::app::Content;
use crate::playback::PlaybackControls;

/// A window's frame: its layout, and the lists it was last drawn into.
pub(crate) struct Frame {
    /// The window's layout: the movie above the space the controls take.
    ui: Ui,
    window: WindowId,
    /// The node the movie is painted in.
    screen: NodeId,
    /// The UI and the movie in it, in physical pixels.
    pub(crate) list: DisplayList,
    /// The playback controls, painted over `list`.
    pub(crate) overlay: DisplayList,
}

impl Frame {
    /// A window laid out as a column: the movie, taking what's left,
    /// above the space the playback controls are drawn in.
    pub(crate) fn new() -> Self {
        let mut ui = Ui::new();
        let window = ui.add_window();
        let root = ui.content(window);
        ui.set_style(root, |s| {
            s.display = Display::Flex;
            s.flex_direction = FlexDirection::Column;
        });
        let screen = ui
            .mount(root, movie().style(|s| s.flex_grow = 1.0))
            .expect("the root holds children");
        ui.mount(
            root,
            view().style(|s| {
                s.height = Dimension::Px(PlaybackControls::HEIGHT);
                s.flex_shrink = 0.0;
            }),
        )
        .expect("the root holds children");
        Self {
            ui,
            window,
            screen,
            list: DisplayList::new(),
            overlay: DisplayList::new(),
        }
    }

    /// The window is now `size` logical pixels, at `scale` physical
    /// pixels to the logical one.
    pub(crate) fn resize(&mut self, size: Size, scale: f64) {
        self.ui.set_viewport(self.window, size, scale);
    }

    /// Draws `content` at the controls' time, and the controls over it,
    /// into [`list`](Self::list) and [`overlay`](Self::overlay).
    pub(crate) fn draw(
        &mut self,
        content: &mut impl Content,
        controls: &mut PlaybackControls,
    ) {
        let playback = controls.clock.state();
        let (size, scale) = self.ui.viewport(self.window);
        // A frame is drawn only when the picture may have changed.
        self.ui.mark_dirty(self.screen, Flags::PAINT);
        self.ui.frame();
        self.list.clear();
        self.ui.paint(self.window, &mut self.list, |slot, sink| {
            content.paint(
                &mut Transformed::new(sink, slot.transform()),
                slot.viewport(),
                slot.scale_factor,
                playback,
            );
        });
        self.overlay.clear();
        controls.draw(&mut self.overlay, scale, size);
    }
}
