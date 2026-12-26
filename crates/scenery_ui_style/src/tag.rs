//! [`Tag`]: which of HTML's elements a node is.

use std::fmt;

/// Which of HTML's elements a node is.
///
/// It is what a stylesheet's `h1 { .. }` finds, what the node is to
/// assistive technology unless it says otherwise, and what developer tools
/// call it. It changes nothing else: apart from those, an `h1` and a `div`
/// are the same box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Tag {
    /// What is clicked to do something.
    Button,
    /// What opens over a window to ask or tell something.
    Dialog,
    /// A box with no meaning of its own.
    Div,
    /// A heading of the first level: what a window is about.
    H1,
    /// A heading of the second level.
    H2,
    /// A heading of the third level.
    H3,
    /// A heading of the fourth level.
    H4,
    /// A heading of the fifth level.
    H5,
    /// A heading of the sixth level.
    H6,
    /// A line between two things.
    Hr,
    /// A field for one line of text.
    Input,
    /// What a control is called.
    Label,
    /// An item of a list.
    Li,
    /// A paragraph.
    P,
    /// A field for many lines of text.
    Textarea,
    /// A list.
    Ul,
}

impl Tag {
    /// All of them, by name.
    #[cfg(feature = "parse")]
    pub(crate) const ALL: [Self; 16] = [
        Self::Button,
        Self::Dialog,
        Self::Div,
        Self::H1,
        Self::H2,
        Self::H3,
        Self::H4,
        Self::H5,
        Self::H6,
        Self::Hr,
        Self::Input,
        Self::Label,
        Self::Li,
        Self::P,
        Self::Textarea,
        Self::Ul,
    ];

    /// Its name in HTML and CSS.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Dialog => "dialog",
            Self::Div => "div",
            Self::H1 => "h1",
            Self::H2 => "h2",
            Self::H3 => "h3",
            Self::H4 => "h4",
            Self::H5 => "h5",
            Self::H6 => "h6",
            Self::Hr => "hr",
            Self::Input => "input",
            Self::Label => "label",
            Self::Li => "li",
            Self::P => "p",
            Self::Textarea => "textarea",
            Self::Ul => "ul",
        }
    }

    /// The one called `name`.
    #[cfg(feature = "parse")]
    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|tag| name.eq_ignore_ascii_case(tag.name()))
    }

    /// How a sheet numbers it among its classes: under a name none can
    /// have.
    #[cfg(feature = "parse")]
    pub(crate) fn numbered(self) -> String {
        format!("<{self}>")
    }

    /// The one [numbered](Self::numbered) as `name`.
    #[cfg(feature = "parse")]
    pub(crate) fn from_numbered(name: &str) -> Option<Self> {
        Self::named(name.strip_prefix('<')?.strip_suffix('>')?)
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
