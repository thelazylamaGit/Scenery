//! [`InputMethod`] and [`Clipboard`]: the window's side of typing, beyond
//! its keys.

use kurbo::Rect;
use scenery_ui::{NodeId, TextEvent};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::Ime;
use winit::window::Window;

use crate::screen::Screen;

/// What input methods are told: that there is text to compose in, and
/// where, for them to place their candidates beside.
#[derive(Default)]
pub(crate) struct InputMethod {
    /// The node with the caret, and where that is, in physical pixels.
    at: Option<(NodeId, Rect)>,
}

impl InputMethod {
    /// Follows the caret last drawn in what `window` shows, `screen`.
    pub(crate) fn follow(
        &mut self,
        window: &Window,
        screen: &Screen,
    ) {
        let (ui, id, offset) = screen.typing();
        let at = ui.focused(id).zip(ui.caret(id));
        // Not the display's scale, which the window may be zoomed from.
        let (_, scale) = ui.viewport(id);
        let at = at.map(|(node, caret)| {
            (node, caret.scale_from_origin(scale) + offset)
        });
        if at == self.at {
            return;
        }
        let node = |at: Option<(NodeId, Rect)>| at.map(|(id, _)| id);
        if node(at) != node(self.at) {
            // Between two fields too, so that what was being composed in
            // one doesn't go on in the other.
            if self.at.is_some() {
                window.set_ime_allowed(false);
            }
            if at.is_some() {
                window.set_ime_allowed(true);
            }
        }
        if let Some((_, caret)) = at {
            window.set_ime_cursor_area(
                PhysicalPosition::new(caret.x0, caret.y0),
                PhysicalSize::new(caret.width(), caret.height()),
            );
        }
        self.at = at;
    }
}

/// What an input method's event does to the text, if anything.
pub(crate) fn text_event(ime: &Ime) -> Option<TextEvent> {
    match ime {
        Ime::Enabled => None,
        Ime::Preedit(text, selection) if !text.is_empty() => {
            Some(TextEvent::CompositionUpdate {
                text: text.clone(),
                selection: selection.map(|(from, to)| from..to),
            })
        }
        // An empty one says that it was cleared.
        Ime::Preedit(..) | Ime::Disabled => {
            Some(TextEvent::CompositionEnd)
        }
        Ime::Commit(text) => Some(TextEvent::Insert(text.clone())),
    }
}

/// The system's clipboard, opened when it is first used.
///
/// Kept open after: on X11 and Wayland what was copied is there only as
/// long as whoever copied it says so.
#[cfg(feature = "clipboard")]
#[derive(Default)]
pub(crate) struct Clipboard(Option<arboard::Clipboard>);

#[cfg(feature = "clipboard")]
impl Clipboard {
    /// Does what `screen`'s nodes asked of it, if anything. Says on stderr if it
    /// can't.
    pub(crate) fn serve(&mut self, screen: &mut Screen) {
        use scenery_ui::{ClipboardRequest, Input};

        let Some(request) = screen.take_clipboard_request() else {
            return;
        };
        let done = self.open().and_then(|clipboard| match request {
            ClipboardRequest::Write(text) => clipboard.set_text(text),
            ClipboardRequest::Read(_) => {
                let text = TextEvent::Paste(clipboard.get_text()?);
                screen.input(&Input::Text(text));
                Ok(())
            }
        });
        match done {
            // Something else was copied, such as a picture.
            Ok(()) | Err(arboard::Error::ContentNotAvailable) => {}
            Err(error) => eprintln!("the clipboard failed: {error}"),
        }
    }

    fn open(
        &mut self,
    ) -> Result<&mut arboard::Clipboard, arboard::Error> {
        if self.0.is_none() {
            self.0 = Some(arboard::Clipboard::new()?);
        }
        Ok(self.0.as_mut().expect("opened above"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_input_methods_events_compose_then_insert() {
        let preedit = |text: &str, selection| {
            text_event(&Ime::Preedit(text.into(), selection))
        };
        assert_eq!(text_event(&Ime::Enabled), None);
        assert_eq!(
            preedit("ni", Some((0, 2))),
            Some(TextEvent::CompositionUpdate {
                text: "ni".into(),
                selection: Some(0..2),
            })
        );
        assert_eq!(
            preedit("", None),
            Some(TextEvent::CompositionEnd)
        );
        assert_eq!(
            text_event(&Ime::Commit("你".into())),
            Some(TextEvent::Insert("你".into()))
        );
    }
}
