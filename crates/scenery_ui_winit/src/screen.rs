//! [`Screen`]: a window's nodes, and what each frame changes of them. Free
//! of winit and of any presenter.

use std::time::{Duration, Instant};

#[cfg(feature = "text-input")]
use kurbo::Vec2;
use kurbo::{Affine, Rect, Size};
use scenery_render::{DisplayList, Transformed};
#[cfg(feature = "clipboard")]
use scenery_ui::ClipboardRequest;
use scenery_ui::style::CursorIcon;
use scenery_ui::{Input, SurfaceSlot, Ui, WindowId};

use crate::{App, Next};

/// A window's nodes, and its last frame.
pub(crate) struct Screen {
    pub(crate) ui: Ui,
    pub(crate) window: WindowId,
    /// What the last frame changed, in physical pixels.
    pub(crate) damage: Vec<Rect>,
    /// When the last frame was, if it asked for another.
    moving: Option<Instant>,
    /// What the UI's clock counts from.
    origin: Instant,
    #[cfg(feature = "devtools")]
    tools: crate::tools::Tools,
}

impl Screen {
    /// What `app` builds in `ui`.
    pub(crate) fn new(mut ui: Ui, app: &mut impl App) -> Self {
        let window = ui.add_window();
        #[cfg(feature = "devtools")]
        let tools = crate::tools::Tools::new(&mut ui);
        app.build(&mut ui, window);
        Self {
            ui,
            window,
            damage: Vec::new(),
            moving: None,
            origin: Instant::now(),
            #[cfg(feature = "devtools")]
            tools,
        }
    }

    /// The window is now `width` × `height` physical pixels, `scale` of
    /// them to the logical one.
    pub(crate) fn resize(
        &mut self,
        (width, height): (u32, u32),
        scale: f64,
    ) {
        let size = Size::new(width.into(), height.into());
        #[cfg(feature = "devtools")]
        {
            self.tools.resize(size, scale);
            self.tools.lay_out(&mut self.ui, self.window);
        }
        #[cfg(not(feature = "devtools"))]
        self.ui.set_viewport(self.window, size / scale, scale);
    }

    /// Sends `input` to the window: the one way anything from outside
    /// reaches it.
    pub(crate) fn input(&mut self, input: &Input) {
        #[cfg(feature = "devtools")]
        self.tools.input(&mut self.ui, self.window, input);
        #[cfg(not(feature = "devtools"))]
        self.ui.input(self.window, input);
    }

    /// The pointer to show, or none.
    pub(crate) fn cursor(&mut self) -> Option<CursorIcon> {
        #[cfg(feature = "devtools")]
        if let Some(cursor) = self.tools.cursor() {
            return cursor;
        }
        self.ui.cursor(self.window)
    }

    /// The nodes what is typed goes to, their window, and how far that is
    /// from this one's top left, in physical pixels.
    #[cfg(feature = "text-input")]
    pub(crate) fn typing(&self) -> (&Ui, WindowId, Vec2) {
        #[cfg(feature = "devtools")]
        if let Some(typing) = self.tools.typing() {
            return typing;
        }
        (&self.ui, self.window, Vec2::ZERO)
    }

    /// What nodes asked of the clipboard, if anything.
    #[cfg(feature = "clipboard")]
    pub(crate) fn take_clipboard_request(
        &mut self,
    ) -> Option<ClipboardRequest> {
        let request = self.ui.take_clipboard_request();
        #[cfg(feature = "devtools")]
        let request = request
            .or_else(|| self.tools.ui_mut().take_clipboard_request());
        request
    }

    /// The developer tools' own nodes.
    #[cfg(feature = "devtools")]
    pub(crate) fn tools_ui(&mut self) -> &mut Ui {
        self.tools.ui_mut()
    }

    /// Readies `app`'s frame for `now`, whose changes are
    /// [`damage`](Self::damage).
    pub(crate) fn frame(&mut self, app: &mut impl App, now: Instant) {
        #[cfg(feature = "devtools")]
        self.tools.lay_out(&mut self.ui, self.window);
        let elapsed = self.moving.map_or(Duration::ZERO, |last| {
            now.saturating_duration_since(last)
        });
        let next = app.frame(&mut self.ui, elapsed);
        self.moving = (next == Next::Frame).then_some(now);

        let now = now.saturating_duration_since(self.origin);
        self.ui.frame(now);
        #[cfg(feature = "devtools")]
        self.tools.frame(&mut self.ui, self.window, now);
        let (_, scale) = self.ui.viewport(self.window);
        let scale = Affine::scale(scale);
        let changed = self.ui.damage(self.window).rects();
        self.damage.clear();
        self.damage.extend(
            changed.iter().map(|&r| scale.transform_rect_bbox(r)),
        );
        #[cfg(feature = "devtools")]
        self.tools.add_damage(&mut self.damage);
    }

    /// Paints the frame into `list`: what is in `areas` of it, or all.
    pub(crate) fn paint(
        &self,
        app: &mut impl App,
        areas: Option<&[Rect]>,
        list: &mut DisplayList,
    ) {
        let surface = |slot: SurfaceSlot, sink: &mut DisplayList| {
            app.paint(
                slot,
                &mut Transformed::new(sink, slot.transform()),
            );
        };
        match areas {
            Some(areas) => {
                self.ui.paint_areas(
                    self.window,
                    areas,
                    list,
                    surface,
                );
            }
            None => self.ui.paint(self.window, list, surface),
        }
        #[cfg(feature = "devtools")]
        self.tools.paint(areas, list);
    }

    /// Tells the developer tools how long drawing the frame took.
    #[cfg(feature = "devtools")]
    pub(crate) fn drew(&mut self, took: Duration) {
        self.tools.drew(took);
    }

    /// When the next frame is due, if anything waits for one: no later
    /// than the last frame for as soon as the display can show it.
    pub(crate) fn next_frame(&self) -> Option<Instant> {
        let ui = self.ui.next_frame();
        #[cfg(feature = "devtools")]
        let ui = ui.into_iter().chain(self.tools.next_frame()).min();
        let ui = ui.map(|at| self.origin + at);
        match (self.moving, ui) {
            (Some(app), Some(ui)) => Some(app.min(ui)),
            (app, ui) => app.or(ui),
        }
    }

    /// Whether the app asked for another frame at once, for time to pass.
    pub(crate) fn is_moving(&self) -> bool {
        self.moving.is_some()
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
    use scenery_ui::{Flags, NodeId, div, surface};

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
            screen.frame(&mut app, start + ms(at));
        }
        // The last asked for none, so the wait for this one isn't time.
        assert_eq!(screen.next_frame(), None);
        app.frames = 2;
        screen.frame(&mut app, start + ms(5000));
        assert_eq!(screen.next_frame(), Some(start + ms(5000)));
        screen.stop_time();
        screen.frame(&mut app, start + ms(9000));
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
        screen.frame(&mut app, Instant::now());
        let mut painted = |areas: Option<&[Rect]>| {
            let mut list = DisplayList::new();
            screen.paint(&mut app, areas, &mut list);
            list.items().find_map(|item| match item {
                Item::Rect { transform, .. } => Some(transform),
                _ => None,
            })
        };
        let at = Some(Affine::translate((0.0, 20.0)));
        assert_eq!(painted(None), at);
        let bar = Rect::new(0.0, 0.0, 200.0, 10.0);
        assert_eq!(painted(Some(&[bar])), None);
        let below = Rect::new(0.0, 50.0, 10.0, 60.0);
        assert_eq!(painted(Some(&[bar, below])), at);

        app.frames = 1;
        screen.frame(&mut app, Instant::now());
        assert_eq!(
            screen.damage,
            [Rect::new(0.0, 20.0, 200.0, 60.0)]
        );
        screen.frame(&mut app, Instant::now());
        assert!(screen.damage.is_empty());
    }
}
