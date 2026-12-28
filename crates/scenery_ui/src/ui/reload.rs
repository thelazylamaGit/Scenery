//! Hot reload: stylesheets' files read again as they change, while the
//! program runs.
//!
//! A thread, asleep until `scenery_watch` tells of a change, reads the
//! files that changed. The next frame puts what they say in place and
//! styles the nodes with their classes again, so a sheet never changes in
//! the middle of one. The thread ends with the [`Ui`].

use std::error::Error;
use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use scenery_ui_style::{ParseError, Reread};
use scenery_watch::{Changes, WatchError, Watcher};

use super::Ui;

use crate::style::Stylesheet;

/// What the thread that reads files shares with the [`Ui`].
#[derive(Default)]
struct Shared {
    /// Those that are watched.
    sheets: Vec<&'static Stylesheet>,
    /// Those read again, for the next frame.
    reread: Vec<(&'static Stylesheet, Reread)>,
}

/// A [`Ui`]'s end of hot reload.
pub(super) struct Reloader {
    watcher: Watcher,
    shared: Arc<Mutex<Shared>>,
}

impl Reloader {
    /// Watches `sheet`'s file, if it has one.
    pub(super) fn watch(&mut self, sheet: &'static Stylesheet) {
        let mut shared = lock(&self.shared);
        if shared.sheets.contains(&sheet) {
            return;
        }
        shared.sheets.push(sheet);
        if let Some(file) = sheet.file() {
            self.watcher.watch(file);
        }
    }

    /// Whether the next frame has sheets to put in place.
    pub(super) fn is_waiting(&self) -> bool {
        !lock(&self.shared).reread.is_empty()
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().expect("lock poisoned")
}

impl Ui {
    /// Watches the CSS files of the stylesheets its nodes use, and has
    /// what they say after a change show in the next
    /// [`frame`](Self::frame), without rebuilding or restarting. For
    /// development.
    ///
    /// Another thread calls `changed` after each change: with `Ok` when it
    /// was read, for a program to ask its window for a frame, or with what
    /// is wrong in it, when the styles stay as they were.
    ///
    /// ```no_run
    /// # use scenery_ui::Ui;
    /// # fn request_frame() {}
    /// let mut ui = Ui::new();
    /// ui.hot_reload(|read| match read {
    ///     Ok(()) => request_frame(),
    ///     Err(error) => eprintln!("{error}"),
    /// })?;
    /// # Ok::<_, scenery_ui::ReloadError>(())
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
    ///
    /// # Errors
    ///
    /// If the system can't watch files. One file that can't be watched is
    /// told to `changed`.
    pub fn hot_reload(
        &mut self,
        changed: impl FnMut(Result<(), ReloadError>) + Send + 'static,
    ) -> Result<(), ReloadError> {
        let (watcher, changes) = Watcher::new()
            .map_err(|e| ReloadError(Wrong::Watch(e)))?;
        let shared = Arc::<Mutex<Shared>>::default();
        let mut reloader = Reloader {
            watcher,
            shared: Arc::clone(&shared),
        };
        let classes = self.declared.iter().flatten();
        let used =
            classes.flat_map(|d| &d.classes).map(|c| c.sheet());
        for sheet in self.sheets.iter().copied().chain(used) {
            reloader.watch(sheet);
        }
        self.reloader = Some(reloader);
        thread::spawn(move || listen(changes, &shared, changed));
        Ok(())
    }

    /// Puts sheets read since the last frame in place, and marks the
    /// nodes they style.
    pub(super) fn reload(&mut self) {
        let Some(reloader) = &self.reloader else {
            return;
        };
        let reread =
            std::mem::take(&mut lock(&reloader.shared).reread);
        for (sheet, now) in reread {
            self.replace_sheet(sheet, now);
        }
    }
}

/// Reads the files that change, until the [`Ui`] is gone.
fn listen(
    changes: Changes,
    shared: &Mutex<Shared>,
    mut changed: impl FnMut(Result<(), ReloadError>),
) {
    for change in changes {
        let file = match change {
            Ok(file) => file,
            Err(error) => {
                changed(Err(ReloadError(Wrong::Watch(error))));
                continue;
            }
        };
        // It isn't there while an editor puts a new one in its place: that
        // will be told too.
        let Ok(css) = fs::read_to_string(&file) else {
            continue;
        };
        let mut sheets = lock(shared).sheets.clone();
        sheets.retain(|sheet| {
            sheet.file().is_some_and(|name| Path::new(name) == file)
        });
        for sheet in sheets {
            changed(read(sheet, &css, shared));
        }
    }
}

/// Reads `sheet` again from `css`, for the next frame.
fn read(
    sheet: &'static Stylesheet,
    css: &str,
    shared: &Mutex<Shared>,
) -> Result<(), ReloadError> {
    let now = sheet.read(css).map_err(|errors| {
        ReloadError(Wrong::Css {
            // As the program was built with it: it reads better.
            path: sheet.file().unwrap_or_default(),
            errors,
        })
    })?;
    lock(shared).reread.push((sheet, now));
    Ok(())
}

/// Why a stylesheet's file isn't shown: mistakes in it, or that it can't
/// be watched.
#[derive(Debug)]
pub struct ReloadError(Wrong);

#[derive(Debug)]
enum Wrong {
    Css {
        path: &'static str,
        errors: Vec<ParseError>,
    },
    Watch(WatchError),
}

/// For mistakes, a line for each, starting with where it is.
impl fmt::Display for ReloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Wrong::Css { path, errors } => {
                for (index, error) in errors.iter().enumerate() {
                    if index > 0 {
                        writeln!(f)?;
                    }
                    write!(f, "{path}:{error}")?;
                }
                Ok(())
            }
            Wrong::Watch(error) => error.fmt(f),
        }
    }
}

impl Error for ReloadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.0 {
            Wrong::Css { .. } => None,
            Wrong::Watch(error) => error.source(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::Duration;
    use std::{env, process};

    use kurbo::Size;
    use peniko::Color;
    use scenery_ui_style::{ClassInfo, Contents, Origin, State};

    use super::*;
    use crate::style::{Class, Styled, px};
    use crate::{NodeBuilder, NodeId, ParentBuilder, div};

    const RED: Color = Color::from_rgb8(255, 0, 0);
    const BLUE: Color = Color::from_rgb8(0, 0, 255);

    /// The sheet a program would have compiled from `css` in the file at
    /// `path`.
    fn compiled(path: &Path, css: &str) -> &'static Stylesheet {
        const NOTHING: Contents = Contents {
            classes: &[],
            named: &[],
            rules: &[],
            root: &ClassInfo {
                name: "",
                named: None,
                rules: &[],
                states: State::NONE,
                parts: &[],
                root_states: State::NONE,
                part_states: State::NONE,
                nested: false,
                media: false,
                inside: &[],
                inside_states: State::NONE,
                has: None,
                starting: &[],
            },
            has: None,
        };
        const NOWHERE: Origin = Origin {
            file: "",
            rules: &[],
        };
        let read = Stylesheet::new(NOTHING, None, NOWHERE)
            .read(css)
            .expect("it is right");
        let path = path.to_str().expect("it is UTF-8").to_owned();
        let sheet = Stylesheet::new(
            read.contents,
            Some(path.leak()),
            NOWHERE,
        );
        Box::leak(Box::new(sheet))
    }

    /// A file that goes when the test ends.
    struct Temporary(PathBuf);

    impl Temporary {
        fn write(&self, css: &str) {
            fs::write(&self.0, css).expect("the folder is there");
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn a_changed_file_restyles_what_it_styles() {
        let name = format!("scenery_ui_reload_{}.css", process::id());
        let file = Temporary(env::temp_dir().join(name));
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
        })
        .expect("files can be watched");
        ui.frame(Duration::ZERO);
        assert!(!ui.next_frame().is_some());
        let background = |ui: &Ui, id: NodeId| {
            ui.style(id).unwrap().background_color
        };

        // The classes in another order, a new one, a state and a width.
        file.write(
            ":root { --ink: blue; }
            .new .b, .a > .b { background: var(--ink); }
            .a { background: red; }
            @media (max-width: 100px) { .a { background: blue; } }",
        );
        let wait = Duration::from_secs(10);
        assert_eq!(told.recv_timeout(wait), Ok(Ok(())));
        assert!(ui.next_frame().is_some());
        assert_eq!(
            background(&ui, inner),
            None,
            "not before a frame"
        );
        ui.frame(Duration::ZERO);
        assert_eq!(background(&ui, inner), Some(BLUE));
        assert_eq!(background(&ui, outer), Some(RED));
        #[cfg(feature = "devtools")]
        {
            let report = ui.inspect(inner).expect("it is live");
            let is_from = "by var(--ink)  .a > .b :2";
            assert!(report.to_string().contains(is_from), "{report}");
        }
        let rect = ui.rect(outer).expect("a live node");
        assert_eq!(
            rect.size(),
            Size::new(300.0, 7.0),
            "no width now"
        );
        ui.set_viewport(window, Size::new(90.0, 200.0), 1.0);
        ui.frame(Duration::ZERO);
        assert_eq!(background(&ui, outer), Some(BLUE));
        assert!(!ui.next_frame().is_some());

        // Saved as many editors do, by another file taking its place.
        let other = file.0.with_extension("tmp");
        fs::write(&other, ".b { background: red; }")
            .expect("the folder is there");
        fs::rename(&other, &file.0).expect("it can take its place");
        assert_eq!(told.recv_timeout(wait), Ok(Ok(())));
        ui.frame(Duration::ZERO);
        assert_eq!(background(&ui, inner), Some(RED));

        // A mistake changes nothing, and is told with its place.
        file.write(".a { width: 1px; }\n.b { widht: 1px; }");
        let told = told.recv_timeout(wait).expect("it is told");
        let error = told.expect_err("`widht` isn't a property");
        assert!(error.contains(".css:2:"), "{error}");
        assert!(error.contains("`widht`"), "{error}");
        assert!(!ui.next_frame().is_some());
        assert_eq!(background(&ui, inner), Some(RED));
    }
}
