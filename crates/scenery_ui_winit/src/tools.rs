//! [`Tools`]: the developer tools of a window, between what reaches it
//! and its nodes.

use std::time::Duration;

use kurbo::{Affine, Rect};
use scenery_render::DisplayList;
use scenery_ui::ui_events::pointer::{PointerEvent, PointerInfo};
use scenery_ui::{Input, Ui, WindowId};
use scenery_ui_devtools::DevTools;

/// A window's developer tools.
pub(crate) struct Tools {
    tools: DevTools,
    /// The pointers that are pressed, and whether it was the tools they
    /// pressed: until it lets go, a pointer's events go where its press
    /// did.
    pressed: Vec<(PointerInfo, bool)>,
}

impl Tools {
    /// Tools for a window of `ui`, set in the fonts it has.
    pub(crate) fn new(ui: &mut Ui) -> Self {
        Self {
            tools: DevTools::new(ui.fonts_mut().clone()),
            pressed: Vec::new(),
        }
    }

    pub(crate) fn is_picking(&self) -> bool {
        self.tools.is_picking()
    }

    /// Whether `input`, for `window` of `ui`, was for the tools. The
    /// nodes there are then not to be sent it.
    pub(crate) fn take(
        &mut self,
        ui: &Ui,
        window: WindowId,
        input: &Input,
    ) -> bool {
        match input {
            Input::Key(event) => self.tools.shortcut(event),
            Input::Pointer(event) => {
                let ours = self.take_pointer(event);
                if ours && self.tools.is_picking() {
                    self.tools.point(ui, window, event);
                    if let PointerEvent::Down(_) = event
                        && let Some(id) = self.tools.selected()
                        && let Some(report) = ui.inspect(id)
                    {
                        eprintln!("{report}");
                    }
                }
                // What it was over isn't hovered any more.
                ours && !matches!(event, PointerEvent::Leave(_))
            }
            Input::WindowFocus(false) => {
                // Their releases may go to another window.
                self.pressed.clear();
                false
            }
            // What is there can be scrolled to while picking.
            _ => false,
        }
    }

    fn take_pointer(&mut self, event: &PointerEvent) -> bool {
        let (info, held) = match event {
            PointerEvent::Down(e) => (&e.pointer, true),
            PointerEvent::Up(e) => {
                (&e.pointer, !e.state.buttons.is_empty())
            }
            PointerEvent::Cancel(info) => (info, false),
            PointerEvent::Move(e) => (&e.pointer, true),
            PointerEvent::Enter(info) | PointerEvent::Leave(info) => {
                (info, true)
            }
            PointerEvent::Scroll(_) | PointerEvent::Gesture(_) => {
                return false;
            }
        };
        let at = self.pressed.iter().position(|(p, _)| p == info);
        let ours = at
            .map_or(self.tools.is_picking(), |at| self.pressed[at].1);
        match (at, event) {
            (Some(at), _) if !held => {
                self.pressed.swap_remove(at);
            }
            (None, PointerEvent::Down(_)) => {
                self.pressed.push((*info, ours));
            }
            _ => {}
        }
        ours
    }

    /// Readies the tools' frame for `now`, after `ui`'s.
    pub(crate) fn frame(
        &mut self,
        ui: &Ui,
        window: WindowId,
        now: Duration,
    ) {
        self.tools.frame(ui, window, now);
    }

    /// What the last frame changed, in physical pixels.
    pub(crate) fn damage(&self) -> impl Iterator<Item = Rect> + '_ {
        let (ui, over) = (self.tools.ui(), self.tools.over());
        let scale = Affine::scale(ui.viewport(over).1);
        let changed = ui.damage(over).rects().iter();
        changed.map(move |&r| scale.transform_rect_bbox(r))
    }

    /// Paints the tools, over the window's nodes.
    pub(crate) fn paint(
        &self,
        areas: Option<&[Rect]>,
        list: &mut DisplayList,
    ) {
        let (ui, over) = (self.tools.ui(), self.tools.over());
        match areas {
            Some(areas) => {
                ui.paint_areas(over, areas, list, |_, _| {});
            }
            None => ui.paint(over, list, |_, _| {}),
        }
    }

    /// When the tools' next frame is due, on the clock frames are for.
    pub(crate) fn next_frame(&self) -> Option<Duration> {
        self.tools.ui().next_frame()
    }
}

#[cfg(test)]
mod tests {
    use kurbo::Size;
    use scenery_ui::style::Tailwind;
    use scenery_ui::ui_events::keyboard::{
        Key, KeyState, KeyboardEvent, Modifiers,
    };
    use scenery_ui::ui_events::pointer::{
        PointerButton, PointerButtonEvent, PointerButtons, PointerId,
        PointerState, PointerType,
    };
    use scenery_ui::{Flags, div};

    use super::*;

    fn button(down: bool) -> Input {
        let mut buttons = PointerButtons::default();
        if down {
            buttons.insert(PointerButton::Primary);
        }
        let mut state = PointerState {
            buttons,
            ..PointerState::default()
        };
        (state.position.x, state.position.y) = (5.0, 5.0);
        let event = PointerButtonEvent {
            button: Some(PointerButton::Primary),
            pointer: PointerInfo {
                pointer_id: Some(PointerId::PRIMARY),
                persistent_device_id: None,
                pointer_type: PointerType::Mouse,
            },
            state,
        };
        Input::Pointer(match down {
            true => PointerEvent::Down(event),
            false => PointerEvent::Up(event),
        })
    }

    #[test]
    fn a_press_and_its_release_go_to_the_same_side() {
        let mut ui = Ui::new();
        let window = ui.add_window();
        ui.set_viewport(window, Size::new(20.0, 20.0), 1.0);
        let root = ui.content(window);
        let node = ui.mount(root, div().h_full()).unwrap();
        let mut tools = Tools::new(&mut ui);
        ui.frame(Duration::ZERO);
        let pick = Input::Key(KeyboardEvent {
            state: KeyState::Down,
            key: Key::Character("C".into()),
            modifiers: Modifiers::CONTROL | Modifiers::SHIFT,
            ..KeyboardEvent::default()
        });
        let mut takes = |input| tools.take(&ui, window, &input);

        // The application's press is released, though picking began.
        assert!(!takes(button(true)));
        assert!(takes(pick));
        assert!(!takes(button(false)));
        // The one that picks isn't seen, nor its release after it.
        assert!(takes(button(true)));
        assert!(takes(button(false)));
        assert!(!takes(button(true)));
        assert_eq!(tools.tools.selected(), Some(node));
        let flags = ui.flags(node).unwrap();
        assert!(!flags.intersects(Flags::HOVER | Flags::ACTIVE));
    }
}
