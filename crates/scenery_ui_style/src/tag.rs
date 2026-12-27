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
    /// One of the things to choose from in a select.
    Option,
    /// A paragraph.
    P,
    /// What shows one of several things, and opens a list to choose
    /// another.
    Select,
    /// What of the chosen option a select's button shows.
    Selectedcontent,
    /// A field for many lines of text.
    Textarea,
    /// What a control's `tooltip` shows in, which HTML has no element for:
    /// `::tooltip`.
    Tooltip,
    /// A list.
    Ul,
}

impl Tag {
    /// Those a stylesheet can name as elements.
    #[cfg(feature = "parse")]
    pub(crate) const ALL: [Self; 19] = [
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
        Self::Option,
        Self::P,
        Self::Select,
        Self::Selectedcontent,
        Self::Textarea,
        Self::Ul,
    ];

    /// Its name in CSS, which is its name in HTML if that has it.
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
            Self::Option => "option",
            Self::P => "p",
            Self::Select => "select",
            Self::Selectedcontent => "selectedcontent",
            Self::Textarea => "textarea",
            Self::Tooltip => "::tooltip",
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
}

/// What a selector can find a node by besides its classes. A sheet numbers
/// these along with them.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    /// The element it is.
    Tag(Tag),
    /// `[interestfor]`: that interest in it shows something.
    InterestFor,
}

#[cfg(feature = "parse")]
impl Named {
    /// How a sheet numbers it among its classes: under a name none can
    /// have.
    pub(crate) fn numbered(self) -> String {
        match self {
            Self::Tag(tag) => format!("<{tag}>"),
            Self::InterestFor => "[interestfor]".into(),
        }
    }

    /// The one [numbered](Self::numbered) as `name`.
    pub(crate) fn from_numbered(name: &str) -> Option<Self> {
        if name == "[interestfor]" {
            return Some(Self::InterestFor);
        }
        let name = name.strip_prefix('<')?.strip_suffix('>')?;
        if name == Tag::Tooltip.name() {
            return Some(Self::Tag(Tag::Tooltip));
        }
        Tag::named(name).map(Self::Tag)
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
