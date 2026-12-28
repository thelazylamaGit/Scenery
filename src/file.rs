//! [`Window::run_file`]: a scene from a file, made again as that changes.

use std::error::Error;
use std::fmt::{self, Display};
use std::fs;
use std::path::PathBuf;
use std::thread;

use scenery_motiongfx::canvas::CompiledScene;
use scenery_watch::{WatchError, Watcher};

use crate::{NextScene, RunError, Window};

impl Window {
    /// Open the window on the scene `load` makes of `file`, and show it anew
    /// each time the file is saved, until the window is closed. For
    /// development.
    ///
    /// `load` is given the file's name and its text, as the `run` of a
    /// scripting language's crate is: `scenery_script_rhai::run` can be
    /// passed as it is.
    ///
    /// ```no_run
    /// use scenery::{Window, prelude::*};
    ///
    /// /// A circle as big as the file says.
    /// fn load(file: &str, text: &str) -> Result<CompiledScene, String> {
    ///     let radius: f64 = text
    ///         .trim()
    ///         .parse()
    ///         .map_err(|error| format!("{file}: {error}"))?;
    ///     let mut scene = Scene::new();
    ///     scene.add(Circle::new(radius).fill(WHITE));
    ///     Ok(scene.compile([]))
    /// }
    ///
    /// Window::new("Circle", (800.0, 450.0)).run_file("radius.txt", load)?;
    /// # Ok::<(), scenery::RunFileError>(())
    /// ```
    ///
    /// It runs on another thread once the window is open, which plays on
    /// meanwhile. The time stays as it is, and whether it is playing. What
    /// is wrong is printed to stderr, and the scene before it stays; if the
    /// first has a mistake, the window opens once that is put right. A file
    /// that is saved unchanged isn't loaded again.
    ///
    /// For scenes from elsewhere, or from several files, see
    /// [`run_live`](Self::run_live).
    ///
    /// # Errors
    ///
    /// If the file's folder can't be watched, or as [`run`](Self::run).
    pub fn run_file<E: Display>(
        self,
        file: impl Into<PathBuf>,
        load: impl FnMut(&str, &str) -> Result<CompiledScene, E>
        + Send
        + 'static,
    ) -> Result<(), RunFileError> {
        let mut file = Source::new(file.into(), load);
        // Before the file is read, for no change to be missed.
        let (mut watcher, mut changes) = Watcher::new()?;
        watcher.watch(&file.path);
        let first = loop {
            if let Some(scene) = file.load_or_print() {
                break scene;
            }
            // Without news of changes, it would never be put right.
            if let Some(Err(error)) = changes.next() {
                return Err(error.into());
            }
        };
        let next = NextScene::new();
        let window = next.clone();
        // It ends with the watcher, once the window is closed.
        thread::spawn(move || {
            for change in changes {
                if let Err(error) = change {
                    eprintln!("{error}");
                } else if let Some(scene) = file.load_or_print() {
                    window.set(scene);
                }
            }
        });
        Ok(self.run_live(first, &next)?)
    }
}

/// A scene's file, and what makes a scene of it.
struct Source<F> {
    path: PathBuf,
    /// The path, as errors name it.
    name: String,
    load: F,
    /// What was last loaded.
    text: Option<String>,
}

impl<F> Source<F> {
    fn new(path: PathBuf, load: F) -> Self {
        let name = path.display().to_string();
        Self {
            path,
            name,
            load,
            text: None,
        }
    }

    /// Makes a scene of what the file says now, or `None` if it says what
    /// it did.
    fn load<S, E: Display>(&mut self) -> Result<Option<S>, String>
    where
        F: FnMut(&str, &str) -> Result<S, E>,
    {
        let text =
            fs::read_to_string(&self.path).map_err(|error| {
                format!("couldn't read {}: {error}", self.name)
            })?;
        if self.text.as_ref() == Some(&text) {
            return Ok(None);
        }
        let text = self.text.insert(text);
        (self.load)(&self.name, text)
            .map(Some)
            .map_err(|error| error.to_string())
    }

    /// [Loads](Self::load) it, with what is wrong printed.
    fn load_or_print<S, E: Display>(&mut self) -> Option<S>
    where
        F: FnMut(&str, &str) -> Result<S, E>,
    {
        self.load().unwrap_or_else(|error| {
            eprintln!("{error}");
            None
        })
    }
}

/// What a failed [`Window::run_file`] returns.
#[derive(Debug)]
#[non_exhaustive]
pub enum RunFileError {
    /// The file can't be watched.
    Watch(WatchError),
    /// The window stopped.
    Window(RunError),
}

impl Display for RunFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // They say all this would.
            Self::Watch(error) => error.fmt(f),
            Self::Window(error) => error.fmt(f),
        }
    }
}

impl Error for RunFileError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Watch(error) => error.source(),
            Self::Window(error) => error.source(),
        }
    }
}

impl From<WatchError> for RunFileError {
    fn from(error: WatchError) -> Self {
        Self::Watch(error)
    }
}

impl From<RunError> for RunFileError {
    fn from(error: RunError) -> Self {
        Self::Window(error)
    }
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use super::*;

    #[test]
    fn a_file_is_loaded_when_what_it_says_is_new() {
        let name = format!("scenery_source_{}.txt", process::id());
        let path = env::temp_dir().join(name);
        let mut source =
            Source::new(path.clone(), |name: &str, text: &str| {
                text.parse::<u32>()
                    .map_err(|error| format!("{name}:1: {error}"))
            });
        let missing = source.load().unwrap_err();
        assert!(missing.contains(&source.name), "{missing}");

        let mut save = |text| {
            fs::write(&path, text).expect("the folder is there");
            source.load()
        };
        assert_eq!(save("1"), Ok(Some(1)));
        assert_eq!(save("1"), Ok(None));
        let mistake = save("one").unwrap_err();
        assert!(mistake.contains(".txt:1: "), "{mistake}");
        // As before the mistake.
        assert_eq!(save("1"), Ok(Some(1)));
        fs::remove_file(&path).expect("it is there");
    }
}
