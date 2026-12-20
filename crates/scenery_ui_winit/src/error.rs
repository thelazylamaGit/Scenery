//! [`Error`]: why a window stopped.

use std::error::Error as StdError;
use std::fmt;

/// Why a window stopped before it was closed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The windowing event loop couldn't start, or failed.
    EventLoop(winit::error::EventLoopError),
    /// The window couldn't be created.
    Window(winit::error::OsError),
    /// The window couldn't be drawn to.
    Present(scenery_present::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop(_) => {
                f.write_str("the window's event loop failed")
            }
            Self::Window(_) => {
                f.write_str("could not create the window")
            }
            Self::Present(_) => {
                f.write_str("could not draw to the window")
            }
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::EventLoop(error) => Some(error),
            Self::Window(error) => Some(error),
            Self::Present(error) => Some(error),
        }
    }
}

impl From<winit::error::EventLoopError> for Error {
    fn from(error: winit::error::EventLoopError) -> Self {
        Self::EventLoop(error)
    }
}
impl From<winit::error::OsError> for Error {
    fn from(error: winit::error::OsError) -> Self {
        Self::Window(error)
    }
}
impl From<scenery_present::Error> for Error {
    fn from(error: scenery_present::Error) -> Self {
        Self::Present(error)
    }
}
