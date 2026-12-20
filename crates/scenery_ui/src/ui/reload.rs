//! Hot reload: stylesheets' files read again as they change, while the
//! program runs.
//!
//! A thread looks at the files and reads those that changed; the next
//! frame puts what they say in place and styles the nodes with their
//! classes again, so a sheet never changes in the middle of one. The
//! thread ends with the [`Ui`].

use std::error::Error;
use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use scenery_ui_style::{Contents, ParseError};

use super::Ui;
use crate::flags::Flags;
use crate::style::Stylesheet;

/// How often files are looked at. An edit is read once two looks agree,
/// so that a file isn't read while it is half written.
const INTERVAL: Duration = Duration::from_millis(100);

/// Sheets read again, for the next frame.
type Reread = Arc<Mutex<Vec<(&'static Stylesheet, Contents)>>>;

/// A [`Ui`]'s end of hot reload.
pub(super) struct Reloader {
    /// Those the thread looks at.
    sheets: Vec<&'static Stylesheet>,
    watch: Sender<&'static Stylesheet>,
    reread: Reread,
}

impl Reloader {
    /// Has the thread look at `sheet`'s file, if it has one.
    pub(super) fn watch(&mut self, sheet: &'static Stylesheet) {
        if sheet.file().is_some() && !self.sheets.contains(&sheet) {
            self.sheets.push(sheet);
            // Fails only if the program's own function panicked there.
            let _ = self.watch.send(sheet);
        }
    }

    /// Whether the next frame has sheets to put in place.
    pub(super) fn is_waiting(&self) -> bool {
        !self.reread.lock().expect("lock poisoned").is_empty()
    }
}

impl Ui {
    /// Watches the CSS files of the stylesheets its nodes use, and has
    /// what they say after a change show in the next
    /// [`frame`](Self::frame), without rebuilding or restarting. For
    /// development.
    ///
    /// A thread calls `changed` after each change: with `Ok` when it was
    /// read, for a program to ask its window for a frame, or with what is
    /// wrong in it, when the styles stay as they were.
    ///
    /// ```no_run
    /// # use scenery_ui::Ui;
    /// # fn request_frame() {}
    /// let mut ui = Ui::new();
    /// ui.hot_reload(|read| match read {
    ///     Ok(()) => request_frame(),
    ///     Err(error) => eprintln!("{error}"),
    /// });
    /// ```
    ///
    /// Rules can change, and come and go. A class that is new has no
    /// constant for nodes to be given it by until the program is built
    /// again. CSS written in Rust, with [`css!`](crate::css), isn't
    /// watched.
    ///
    /// A sheet is the same for every `Ui`, so those that share one and
    /// reload it must be on one thread. Each version read stays in memory
    /// until the program ends.
    pub fn hot_reload(
        &mut self,
        changed: impl FnMut(Result<(), ReloadError>) + Send + 'static,
    ) {
        let (watch, sheets) = mpsc::channel();
        let reread = Reread::default();
        let mut reloader = Reloader {
            sheets: Vec::new(),
            watch,
            reread: Arc::clone(&reread),
        };
        let classes = self.declared.iter().flatten();
        let used =
            classes.flat_map(|d| &d.classes).map(|c| c.sheet());
        for sheet in self.sheets.iter().copied().chain(used) {
            reloader.watch(sheet);
        }
        self.reloader = Some(reloader);
        thread::spawn(move || look(&sheets, &reread, changed));
    }

    /// Puts sheets read since the last frame in place, and marks the
    /// nodes they style.
    pub(super) fn reload(&mut self) {
        let Some(reloader) = &self.reloader else {
            return;
        };
        let mut reread =
            reloader.reread.lock().expect("lock poisoned");
        let reread = std::mem::take(&mut *reread);
        for (sheet, contents) in reread {
            sheet.replace(contents);
            self.uses_media |=
                contents.classes.iter().any(|c| c.media);
            for root in self.roots() {
                if self.sheets.contains(&sheet) {
                    self.mark(root, Flags::STYLE);
                }
                self.restyle_classed(root, |c| c.sheet() == sheet);
            }
        }
    }
}

/// Looks at the files of the `sheets` sent, until their sender is gone.
fn look(
    sheets: &Receiver<&'static Stylesheet>,
    reread: &Reread,
    mut changed: impl FnMut(Result<(), ReloadError>),
) {
    let mut files = Vec::new();
    loop {
        match sheets.recv_timeout(INTERVAL) {
            Ok(sheet) => files.extend(Watched::new(sheet)),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                for file in &mut files {
                    let Some(css) = file.change() else {
                        continue;
                    };
                    changed(match file.sheet.read(&css) {
                        Ok(contents) => {
                            let read = (file.sheet, contents);
                            let mut reread =
                                reread.lock().expect("lock poisoned");
                            reread.push(read);
                            Ok(())
                        }
                        Err(errors) => Err(ReloadError {
                            path: file.path,
                            errors,
                        }),
                    });
                }
            }
        }
    }
}

/// When a file was last written, and its length.
type Stamp = (SystemTime, u64);

/// A stylesheet's file.
struct Watched {
    sheet: &'static Stylesheet,
    path: &'static Path,
    /// The file as it was read; first, as it was when watching began.
    read: Option<Stamp>,
    /// The file at the last look.
    seen: Option<Stamp>,
}

impl Watched {
    fn new(sheet: &'static Stylesheet) -> Option<Self> {
        let path = Path::new(sheet.file()?);
        let now = stamp(path);
        Some(Self {
            sheet,
            path,
            read: now,
            seen: now,
        })
    }

    /// What the file says, if it changed since it was read and has
    /// settled. While it isn't there, as when an editor puts a new file
    /// in its place, it hasn't.
    fn change(&mut self) -> Option<String> {
        let now = stamp(self.path);
        let settled = now == self.seen;
        self.seen = now;
        if now.is_none() || !settled || now == self.read {
            return None;
        }
        let css = fs::read_to_string(self.path).ok()?;
        self.read = now;
        Some(css)
    }
}

fn stamp(path: &Path) -> Option<Stamp> {
    let file = fs::metadata(path).ok()?;
    Some((file.modified().ok()?, file.len()))
}

/// What is wrong in a stylesheet that changed while the program ran.
#[derive(Clone, Debug)]
pub struct ReloadError {
    path: &'static Path,
    errors: Vec<ParseError>,
}

impl ReloadError {
    /// The stylesheet's file.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.path
    }
}

/// A line for each mistake, starting with where it is.
impl fmt::Display for ReloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.display();
        for (index, error) in self.errors.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "{path}:{error}")?;
        }
        Ok(())
    }
}

impl Error for ReloadError {}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use kurbo::Size;
    use peniko::Color;
    use scenery_ui_style::{ClassInfo, State};

    use super::*;
    use crate::style::{Class, Styled, px};
    use crate::{NodeId, div};

    const RED: Color = Color::from_rgb8(255, 0, 0);
    const BLUE: Color = Color::from_rgb8(0, 0, 255);

    /// The sheet a program would have compiled from `css` in the file at
    /// `path`.
    fn compiled(path: &Path, css: &str) -> &'static Stylesheet {
        const NOTHING: Contents = Contents {
            classes: &[],
            rules: &[],
            root: &ClassInfo {
                name: "",
                rules: &[],
                states: State::NONE,
                nested: false,
                media: false,
                inside: &[],
                inside_states: State::NONE,
            },
        };
        let contents = Stylesheet::new(NOTHING, None)
            .read(css)
            .expect("it is right");
        let path = path.to_str().expect("it is UTF-8").to_owned();
        let sheet = Stylesheet::new(contents, Some(path.leak()));
        Box::leak(Box::new(sheet))
    }

    /// A file that goes when the test ends.
    struct File(std::path::PathBuf);

    impl File {
        fn write(&self, css: &str) {
            fs::write(&self.0, css).expect("the folder is there");
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn a_changed_file_restyles_what_it_styles() {
        let name = format!("scenery_ui_reload_{}.css", process::id());
        let file = File(env::temp_dir().join(name));
        let css = ":root { --ink: red; } .a { width: 1px; } .b {}";
        file.write(css);
        let sheet = compiled(&file.0, css);
        let (a, b) = (Class::new(sheet, 0), Class::new(sheet, 1));
        assert_eq!((a.name(), b.name()), ("a", "b"));

        let mut ui = Ui::new();
        ui.add_stylesheet(sheet);
        let window = ui.add_window();
        ui.set_viewport(window, Size::new(300.0, 200.0), 1.0);
        let root = ui.content(window);
        let styled =
            div().class(a).height(px(7.0)).child(div().class(b));
        let outer = ui.mount(root, styled).expect("the root is live");
        let inner = ui.children(outer).next().expect("its child");
        let (tell, told) = mpsc::channel();
        ui.hot_reload(move |read| {
            let _ = tell.send(read.map_err(|e| e.to_string()));
        });
        ui.frame();
        assert!(!ui.needs_frame());
        let background =
            |ui: &Ui, id: NodeId| ui.style(id).unwrap().background;

        // The classes in another order, a new one, a state and a width.
        file.write(
            ":root { --ink: blue; }
            .new .b, .a > .b { background: var(--ink); }
            .a { background: red; }
            @media (max-width: 100px) { .a { background: blue; } }",
        );
        let wait = Duration::from_secs(10);
        assert_eq!(told.recv_timeout(wait), Ok(Ok(())));
        assert!(ui.needs_frame());
        assert_eq!(
            background(&ui, inner),
            None,
            "not before a frame"
        );
        ui.frame();
        assert_eq!(background(&ui, inner), Some(BLUE));
        assert_eq!(background(&ui, outer), Some(RED));
        let rect = ui.rect(outer).expect("a live node");
        assert_eq!(
            rect.size(),
            Size::new(300.0, 7.0),
            "no width now"
        );
        ui.set_viewport(window, Size::new(90.0, 200.0), 1.0);
        ui.frame();
        assert_eq!(background(&ui, outer), Some(BLUE));
        assert!(!ui.needs_frame());

        // A mistake changes nothing, and is told with its place.
        file.write(".a { width: 1px; }\n.b { widht: 1px; }");
        let told = told.recv_timeout(wait).expect("it is told");
        let error = told.expect_err("`widht` isn't a property");
        assert!(error.contains(".css:2:"), "{error}");
        assert!(error.contains("`widht`"), "{error}");
        assert!(!ui.needs_frame());
        assert_eq!(background(&ui, inner), Some(BLUE));
    }
}
