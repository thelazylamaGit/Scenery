//! Text, and the strings and closures it is made from.

use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;

use super::{Element, ElementKind, IntoNode, NodeProps, Tooltip};
#[cfg(feature = "reactive")]
use crate::reactive::binding::Bound;

/// A run of text showing `content`: a string, or a closure that returns
/// one, called again when a signal it read changes.
pub fn text(content: impl Into<Content>) -> Text {
    Text {
        content: content.into(),
        props: NodeProps::default(),
    }
}

/// A run of text; made with [`text`], or from a string.
#[derive(Debug)]
#[must_use]
pub struct Text {
    content: Content,
    props: NodeProps,
}

holds_props!(Text);

impl IntoNode for Text {
    fn into_element(self) -> Element {
        let Self { content, props } = self;
        #[cfg(feature = "reactive")]
        let props = match content.follows {
            Some(follows) => props.bound(Bound::Text(follows)),
            None => props,
        };
        Element {
            kind: ElementKind::Text(content.fixed),
            props,
            children: Vec::new(),
        }
    }
}

/// What text shows: a string, or with the `reactive` feature a closure
/// that returns one, called again when a signal it read changes.
pub struct Content {
    /// What it shows first; nothing if it follows a closure.
    pub(super) fixed: Arc<str>,
    #[cfg(feature = "reactive")]
    pub(super) follows: Option<Box<dyn Fn() -> Arc<str>>>,
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(feature = "reactive")]
        if self.follows.is_some() {
            return f.write_str("a closure");
        }
        self.fixed.fmt(f)
    }
}

macro_rules! strings {
    ($($from:ty),+) => {$(
        impl From<$from> for Content {
            fn from(content: $from) -> Self {
                Self {
                    fixed: content.into(),
                    #[cfg(feature = "reactive")]
                    follows: None,
                }
            }
        }

        impl From<$from> for Tooltip {
            fn from(text: $from) -> Self {
                Self::from_text(text.into())
            }
        }

        impl IntoNode for $from {
            fn into_element(self) -> Element {
                text(self).into_element()
            }
        }
    )+};
}

strings!(&str, String, Box<str>, Arc<str>, Cow<'_, str>);

#[cfg(feature = "reactive")]
impl<V: Into<Arc<str>>, F: Fn() -> V + 'static> From<F> for Content {
    fn from(content: F) -> Self {
        Self {
            fixed: Arc::default(),
            follows: Some(Box::new(move || content().into())),
        }
    }
}

/// Text that follows what it reads: `div().child(move || ..)`.
#[cfg(feature = "reactive")]
impl<V: Into<Arc<str>>, F: Fn() -> V + 'static> IntoNode for F {
    fn into_element(self) -> Element {
        text(self).into_element()
    }
}
