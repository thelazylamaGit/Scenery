//! The fonts of the whole application: those it registers, the built-in
//! one and, if asked for, the computer's.
//!
//! Register fonts at the start of `main`. Scenes and windows made after
//! that can use them, by the names of their families:
//!
//! ```
//! use scenery_text::{FIRA_SANS_BOLD, fonts};
//!
//! // Or `include_bytes!` of a font of your own.
//! fonts::register(FIRA_SANS_BOLD);
//! ```
//!
//! Text that names no font is set in the first family registered, then
//! the [built-in](BUILT_IN) one, then the computer's.

use std::fmt;
use std::sync::{Arc, LazyLock, Mutex};

use peniko::Blob;

use crate::{FontFamily, FontSystem};

/// The family of the font every application has without registering it, if
/// the `fira-sans` feature is on: Fira Sans, in its regular style only.
// This and `BUILT_IN_FILE` are all there is to change for another.
pub const BUILT_IN: Option<&str> = if cfg!(feature = "fira-sans") {
    Some("Fira Sans")
} else {
    None
};

/// The file of [`BUILT_IN`].
#[cfg(feature = "fira-sans")]
static BUILT_IN_FILE: &[u8] = crate::FIRA_SANS_REGULAR;

static APP: LazyLock<Mutex<App>> = LazyLock::new(|| {
    let mut fonts = FontSystem::new();
    #[cfg(feature = "fira-sans")]
    fonts
        .add(Blob::new(Arc::new(BUILT_IN_FILE)))
        .expect("the built-in font is readable");
    fonts.fallback =
        BUILT_IN.map(FontFamily::from).unwrap_or_default();
    Mutex::new(App {
        fonts,
        registered: false,
    })
});

struct App {
    fonts: FontSystem,
    /// Whether the application registered any of its own.
    registered: bool,
}

fn with_app<T>(run: impl FnOnce(&mut App) -> T) -> T {
    run(&mut APP.lock().expect("nothing panics holding the fonts"))
}

/// Makes the font file `bytes` available to the whole application, once
/// however often it is registered. Name its family to use it. A family's
/// bold and italic styles are usually files of their own.
///
/// The first family registered is also what scenes' text is set in unless
/// it, or its scene, names another.
///
/// Call it before making the scenes and windows that use it: those made
/// before don't have it.
///
/// # Panics
///
/// If `bytes` holds no readable fonts.
#[track_caller]
pub fn register(bytes: impl AsRef<[u8]> + Send + Sync + 'static) {
    let file = Blob::new(Arc::new(bytes));
    let readable = with_app(|app| {
        let Some(family) = app.fonts.add(file) else {
            return false;
        };
        if !app.registered {
            app.registered = true;
            let first =
                app.fonts.family_name(family).unwrap_or_default();
            app.fonts.fallback = match BUILT_IN {
                Some(built_in) => [first.as_str(), built_in].into(),
                None => [first].into(),
            };
        }
        true
    });
    assert!(readable, "the registered file holds no readable fonts");
}

/// Makes the fonts installed on the computer available too, by name and
/// as `system-ui`, `monospace` and the other generic families. They also
/// draw the letters and emoji the application's own fonts lack.
///
/// Computers have different fonts, so text set in them can look different,
/// or be of another size, elsewhere.
///
/// Like [`register`], call it before making scenes and windows.
#[cfg(feature = "system-fonts")]
pub fn use_system_fonts() {
    with_app(|app| app.fonts.load_system_fonts());
}

/// The application's fonts as they are now, to lay text out with. The
/// files themselves are shared, not copied.
#[must_use]
pub fn snapshot() -> FontSystem {
    with_app(|app| app.fonts.clone())
}

/// The error of having text but no fonts to draw it with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoFontsError;

impl fmt::Display for NoFontsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "there is text but no fonts to draw it with: call \
             `fonts::register(..)`, or enable the `system-fonts` \
             feature and call `fonts::use_system_fonts()`, before \
             making scenes and windows",
        )
    }
}

impl std::error::Error for NoFontsError {}
