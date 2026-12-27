//! What shows while a person has interest in a node.

use std::fmt;
#[cfg(feature = "reactive")]
use std::rc::Rc;
use std::sync::Arc;

use super::{Child, IntoChild, text};
#[cfg(feature = "reactive")]
use crate::reactive::region::remade;

/// What a [`tooltip`](crate::NodeBuilder::tooltip) shows: a string, or with the
/// `reactive` feature a closure that makes nodes, called when it shows and
/// again when a signal it read changes.
pub struct Tooltip(TooltipContent);

enum TooltipContent {
    Text(Arc<str>),
    #[cfg(feature = "reactive")]
    Made(Rc<dyn Fn() -> Child>),
}

impl Tooltip {
    pub(super) fn from_text(text: Arc<str>) -> Self {
        Self(TooltipContent::Text(text))
    }

    /// What it says, if it is a string.
    pub(crate) fn text(&self) -> Option<&str> {
        match &self.0 {
            TooltipContent::Text(text) => Some(text),
            #[cfg(feature = "reactive")]
            TooltipContent::Made(_) => None,
        }
    }

    /// What goes in its node.
    pub(crate) fn make(&self) -> Child {
        match &self.0 {
            TooltipContent::Text(content) => {
                text(Arc::clone(content)).into_child()
            }
            #[cfg(feature = "reactive")]
            TooltipContent::Made(make) => remade(Rc::clone(make)),
        }
    }
}

impl fmt::Debug for Tooltip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.text() {
            Some(text) => text.fmt(f),
            None => f.write_str("a closure"),
        }
    }
}

#[cfg(feature = "reactive")]
impl<C: IntoChild, F: Fn() -> C + 'static> From<F> for Tooltip {
    fn from(make: F) -> Self {
        let make = move || make().into_child();
        Self(TooltipContent::Made(Rc::new(make)))
    }
}
