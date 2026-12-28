//! Tells when files change, for programs that reload them as they run.
//!
//! A [`Watcher`] is told which files to watch, and its [`Changes`] are an
//! iterator that sleeps until one of them has changed.
//!
//! ```no_run
//! use scenery_watch::Watcher;
//!
//! let (mut watcher, changes) = Watcher::new()?;
//! watcher.watch("scene.rhai");
//! for change in changes {
//!     println!("{} changed", change?.display());
//! }
//! # Ok::<(), scenery_watch::WatchError>(())
//! ```
#![warn(missing_docs)]

use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};

/// How long files must be left alone before they are told of: saving one
/// can be several writes.
const SETTLE: Duration = Duration::from_millis(50);

/// Watches files. Its [`Changes`] end when it is dropped.
#[derive(Debug)]
pub struct Watcher {
    system: RecommendedWatcher,
    tell: Sender<Message>,
}

/// What [`Changes`] are told.
#[derive(Debug)]
enum Message {
    Watch(File),
    /// Something happened to these.
    Touched(Vec<PathBuf>),
    Failed(WatchError),
}

#[derive(Debug)]
struct File {
    /// As the program named it.
    given: PathBuf,
    /// With no links in its folder, as the system names it.
    path: PathBuf,
    /// It changed, and may still be changing.
    touched: bool,
}

impl Watcher {
    /// A watcher of no files yet, and where it tells of their changes.
    ///
    /// # Errors
    ///
    /// If the system can't watch files.
    pub fn new() -> Result<(Self, Changes), WatchError> {
        let (tell, messages) = mpsc::channel();
        let news = tell.clone();
        let system = notify::recommended_watcher(
            move |event: notify::Result<notify::Event>| {
                let message = match event {
                    Ok(event) if event.kind.is_access() => return,
                    Ok(event) => Message::Touched(event.paths),
                    Err(error) => Message::Failed(error.into()),
                };
                // Fails only once no one asks for changes.
                let _ = news.send(message);
            },
        )?;
        let changes = Changes {
            messages,
            files: Vec::new(),
            due: None,
            settled: Vec::new(),
        };
        Ok((Self { system, tell }, changes))
    }

    /// Watches `file` too, which may not exist yet, though its folder must.
    /// If it can't be watched, [`Changes`] say so.
    pub fn watch(&mut self, file: impl AsRef<Path>) {
        let file = file.as_ref();
        if let Err(error) = self.watch_folder_of(file) {
            self.tell(Message::Failed(WatchError {
                file: Some(file.to_owned()),
                error,
            }));
        }
    }

    fn watch_folder_of(&mut self, file: &Path) -> notify::Result<()> {
        let (Some(folder), Some(name)) =
            (file.parent(), file.file_name())
        else {
            return Err(notify::Error::path_not_found());
        };
        // A name alone is in the current folder.
        let folder = if folder.as_os_str().is_empty() {
            Path::new(".")
        } else {
            folder
        };
        let folder =
            folder.canonicalize().map_err(notify::Error::io)?;
        self.tell(Message::Watch(File {
            given: file.to_owned(),
            path: folder.join(name),
            touched: false,
        }));
        // The folder rather than the file: many editors save by putting
        // a new file in the old one's place, which ends a file's watch.
        self.system.watch(&folder, RecursiveMode::NonRecursive)
    }

    fn tell(&self, message: Message) {
        // Fails only once no one asks for changes.
        let _ = self.tell.send(message);
    }
}

/// The files that change, each named as [`Watcher::watch`] was given it.
///
/// It waits for the next, and ends when the [`Watcher`] is dropped. Changes
/// that come while the last is dealt with wait, and a file that changed
/// several times is told of once.
#[derive(Debug)]
pub struct Changes {
    messages: Receiver<Message>,
    files: Vec<File>,
    /// When those that were touched have been left alone long enough.
    due: Option<Instant>,
    /// To tell of.
    settled: Vec<PathBuf>,
}

impl Iterator for Changes {
    type Item = Result<PathBuf, WatchError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(file) = self.settled.pop() {
                return Some(Ok(file));
            }
            let message = match self.due {
                None => self
                    .messages
                    .recv()
                    .map_err(RecvTimeoutError::from),
                Some(due) => self.messages.recv_timeout(
                    due.saturating_duration_since(Instant::now()),
                ),
            };
            match message {
                Ok(Message::Watch(file)) => {
                    if self
                        .files
                        .iter()
                        .all(|f| f.given != file.given)
                    {
                        self.files.push(file);
                    }
                }
                Ok(Message::Touched(paths)) => {
                    for file in &mut self.files {
                        if paths.contains(&file.path) {
                            file.touched = true;
                            self.due = Some(Instant::now() + SETTLE);
                        }
                    }
                }
                Ok(Message::Failed(error)) => {
                    return Some(Err(error));
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.due = None;
                    let touched =
                        self.files.iter_mut().filter_map(|file| {
                            std::mem::take(&mut file.touched)
                                .then(|| file.given.clone())
                        });
                    self.settled.extend(touched);
                }
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

/// Why a file, or any, can't be watched.
#[derive(Debug)]
pub struct WatchError {
    file: Option<PathBuf>,
    error: notify::Error,
}

impl From<notify::Error> for WatchError {
    fn from(error: notify::Error) -> Self {
        Self { file: None, error }
    }
}

impl fmt::Display for WatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.file {
            Some(file) => {
                write!(f, "couldn't watch {}", file.display())
            }
            None => f.write_str("couldn't watch files"),
        }
    }
}

impl Error for WatchError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.error)
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process, thread};

    use super::*;

    /// A folder that goes when the test ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name =
                format!("scenery_watch_{name}_{}", process::id());
            let folder = env::temp_dir().join(name);
            fs::create_dir_all(&folder).expect("it can be made");
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The changes, read on a thread for a test to wait no longer than it
    /// must.
    fn told(
        changes: Changes,
    ) -> Receiver<Result<PathBuf, WatchError>> {
        let (tell, told) = mpsc::channel();
        thread::spawn(move || {
            for change in changes {
                let _ = tell.send(change);
            }
        });
        told
    }

    const WAIT: Duration = Duration::from_secs(10);

    #[test]
    fn a_file_is_told_of_once_however_it_is_saved() {
        let folder = Folder::new("saved");
        let file = folder.0.join("a.txt");
        let (mut watcher, changes) = Watcher::new().unwrap();
        // It isn't there yet.
        watcher.watch(&file);
        watcher.watch(&file);
        let told = told(changes);

        for text in ["1", "2", "3"] {
            fs::write(&file, text).unwrap();
        }
        fs::write(folder.0.join("other.txt"), "").unwrap();
        let change = told.recv_timeout(WAIT).unwrap().unwrap();
        assert_eq!(change, file);
        assert!(told.recv_timeout(SETTLE * 4).is_err());

        // As many editors save, by another file taking its place.
        let other = folder.0.join("a.tmp");
        fs::write(&other, "4").unwrap();
        fs::rename(&other, &file).unwrap();
        let change = told.recv_timeout(WAIT).unwrap().unwrap();
        assert_eq!(change, file);

        drop(watcher);
        let end = told.recv_timeout(WAIT);
        assert_eq!(end.err(), Some(RecvTimeoutError::Disconnected));
    }

    #[test]
    fn a_file_in_no_folder_is_told_as_a_failure() {
        let folder = Folder::new("missing");
        let (mut watcher, mut changes) = Watcher::new().unwrap();
        watcher.watch(folder.0.join("no/such.txt"));
        let error = changes.next().unwrap().unwrap_err();
        assert!(error.to_string().contains("such.txt"), "{error}");
        assert!(error.source().is_some());
    }

    #[test]
    fn a_name_alone_is_in_the_current_folder() {
        let (mut watcher, mut changes) = Watcher::new().unwrap();
        watcher.watch("Cargo.toml");
        drop(watcher);
        assert!(changes.next().is_none());
    }
}
