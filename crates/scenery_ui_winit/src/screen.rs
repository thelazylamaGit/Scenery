//! [`Screen`]: a window's nodes and what they were last drawn into. Free
//! of winit and of any presenter.

use std::time::{Duration, Instant};

use kurbo::{Affine, Rect, Size};
use scenery_render::{DisplayList, Transformed};
use scenery_ui::{Ui, WindowId};

use crate::{App, Next};

/// A window's nodes, and its last frame.
pub(crate) struct Screen {
    pub(crate) ui: Ui,
    pub(crate) window: WindowId,
    /// What the last frame draws, in physical pixels.
    pub(crate) list: DisplayList,
    /// What it changed, in physical pixels.
    pub(crate) damage: Vec<Rect>,
    /// When the last frame was drawn, if it asked for another.
    moving: Option<Instant>,
}

impl Screen {
    /// What `app` builds in `ui`.
    pub(crate) fn new(mut ui: Ui, app: &mut impl App) -> Self {
        let window = ui.add_window();
        app.build(&mut ui, window);
        Self {
            ui,
            window,
            list: DisplayList::new(),
            damage: Vec::new(),
            moving: None,
        }
    }

    /// The window is now `width` × `height` physical pixels, `scale` of
    /// them to the logical one.
    pub(crate) fn resize(
        &mut self,
        (width, height): (u32, u32),
        scale: f64,
    ) {
        let size = Size::new(width.into(), height.into()) / scale;
        self.ui.set_viewport(self.window, size, scale);
    }

    /// Draws `app`'s frame for `now` into [`list`](Self::list) and
    /// [`damage`](Self::damage).
    pub(crate) fn draw(&mut self, app: &mut impl App, now: Instant) {
        let elapsed = self.moving.map_or(Duration::ZERO, |last| {
            now.saturating_duration_since(last)
        });
        let next = app.frame(&mut self.ui, elapsed);
        self.moving = (next == Next::Frame).then_some(now);

        self.ui.frame();
        self.list.clear();
        self.ui.paint(self.window, &mut self.list, |slot, sink| {
            app.paint(
                slot,
                &mut Transformed::new(sink, slot.transform()),
            );
        });
        let (_, scale) = self.ui.viewport(self.window);
        let scale = Affine::scale(scale);
        let changed = self.ui.damage(self.window).rects();
        self.damage.clear();
        self.damage.extend(
            changed.iter().map(|&r| scale.transform_rect_bbox(r)),
        );
    }

    /// Whether to draw another frame as soon as the display can show it.
    pub(crate) fn wants_frame(&self) -> bool {
        self.moving.is_some() || self.ui.needs_frame()
    }

    /// Forgets when the last frame was: no time passes until the next.
    pub(crate) fn stop_time(&mut self) {
        self.moving = None;
    }
}

#[cfg(test)]
mod tests {
    use peniko::Color;
    use scenery_render::{Item, Paint, RoundedBox, Sink};
    use scenery_ui::style::{Styled, px};
    use scenery_ui::{Flags, NodeId, SurfaceSlot, div, surface};

    use super::*;

    /// A surface under a bar, which moves for `frames` more frames.
    #[derive(Default)]
    struct Film {
        frames: u32,
        screen: Option<NodeId>,
        elapsed: Vec<Duration>,
    }

    impl App for Film {
        fn build(&mut self, ui: &mut Ui, window: WindowId) {
            let root = ui.content(window);
            ui.mount(root, div().height(px(10.0))).unwrap();
            let screen = ui.mount(root, surface().height(px(20.0)));
            self.screen = Some(screen.unwrap());
        }
        fn frame(&mut self, ui: &mut Ui, elapsed: Duration) -> Next {
            self.elapsed.push(elapsed);
            let Some(left) = self.frames.checked_sub(1) else {
                return Next::Change;
            };
            self.frames = left;
            ui.mark_dirty(self.screen.unwrap(), Flags::PAINT);
            Next::Frame
        }
        fn paint(&mut self, slot: SurfaceSlot, sink: &mut impl Sink) {
            sink.rect(
                Affine::IDENTITY,
                RoundedBox::sharp(slot.viewport().to_rect()),
                Paint {
                    fill: Some(Color::WHITE.into()),
                    stroke: None,
                },
            );
        }
    }

    #[test]
    fn time_passes_only_between_frames_that_follow_each_other() {
        let mut app = Film {
            frames: 2,
            ..Film::default()
        };
        let mut screen = Screen::new(Ui::new(), &mut app);
        let start = Instant::now();
        let ms = Duration::from_millis;
        for at in [100, 116, 133] {
            screen.draw(&mut app, start + ms(at));
        }
        // The last asked for none, so the wait for this one isn't time.
        assert!(!screen.wants_frame());
        app.frames = 2;
        screen.draw(&mut app, start + ms(5000));
        assert!(screen.wants_frame());
        screen.stop_time();
        screen.draw(&mut app, start + ms(9000));
        assert_eq!(
            app.elapsed,
            [ms(0), ms(16), ms(17), ms(0), ms(0)]
        );
    }

    #[test]
    fn surfaces_and_damage_are_in_physical_pixels() {
        let mut app = Film::default();
        let mut screen = Screen::new(Ui::new(), &mut app);
        screen.resize((200, 100), 2.0);
        screen.draw(&mut app, Instant::now());
        let painted =
            screen.list.items().find_map(|item| match item {
                Item::Rect { transform, .. } => Some(transform),
                _ => None,
            });
        assert_eq!(painted, Some(Affine::translate((0.0, 20.0))));

        app.frames = 1;
        screen.draw(&mut app, Instant::now());
        assert_eq!(
            screen.damage,
            [Rect::new(0.0, 20.0, 200.0, 60.0)]
        );
        screen.draw(&mut app, Instant::now());
        assert!(screen.damage.is_empty());
    }
}
