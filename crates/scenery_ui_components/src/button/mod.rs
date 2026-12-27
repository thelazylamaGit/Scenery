//! A button with a look.

use scenery_ui::style::Class;
use scenery_ui::{
    AsNode, Child, Div, Element, IntoChildren, IntoNode, NodeBuilder,
    NodeProps, ParentBuilder, div,
};
use scenery_ui_primitives as primitives;

mod css {
    scenery_ui::include_css!("button.css");
}

/// What a [`Button`] is for, which is how it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ButtonVariant {
    /// What matters most.
    #[default]
    Primary,
    /// What matters less.
    Secondary,
    /// The same, with an edge.
    Outline,
    /// One of many, as in a toolbar: only its content shows until it is
    /// pointed at.
    Ghost,
    /// What can't be undone.
    Destructive,
}

impl ButtonVariant {
    /// What sets its variables, unless it is what the rest go from.
    fn class(self) -> Option<Class> {
        match self {
            Self::Primary => None,
            Self::Secondary => Some(css::secondary),
            Self::Outline => Some(css::outline),
            Self::Ghost => Some(css::ghost),
            Self::Destructive => Some(css::destructive),
        }
    }
}

/// How large a [`Button`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ButtonSize {
    /// 32 pixels high.
    #[default]
    Default,
    /// 26 pixels high.
    Small,
    /// 40 pixels high.
    Large,
    /// A square as high as the default, for an icon alone.
    Icon,
    /// A square as high as a small one.
    IconSmall,
    /// A square as high as a large one.
    IconLarge,
}

impl ButtonSize {
    fn class(self) -> Option<Class> {
        match self {
            Self::Default => None,
            Self::Small => Some(css::small),
            Self::Large => Some(css::large),
            Self::Icon => Some(css::icon),
            Self::IconSmall => Some(css::icon_small),
            Self::IconLarge => Some(css::icon_large),
        }
    }
}

/// The classes of a button that looks as `variant` and is `size`.
pub(crate) fn looks(
    variant: ButtonVariant,
    size: ButtonSize,
) -> impl Iterator<Item = Class> {
    [Some(css::button), variant.class(), size.class()]
        .into_iter()
        .flatten()
}

/// HTML's `button`, with the theme's look.
///
/// It behaves as [`scenery_ui_primitives::Button`], which it is made of.
///
/// ```
/// use scenery_ui::NodeBuilder;
/// use scenery_ui_components::{Button, ButtonSize, ButtonVariant};
///
/// let save = Button::new("Save").on_click(|_| println!("Saved"));
/// let delete = Button::new("Delete")
///     .variant(ButtonVariant::Destructive)
///     .size(ButtonSize::Small);
/// // An icon says nothing to assistive technology.
/// let add = Button::new("+")
///     .size(ButtonSize::Icon)
///     .aria_label("Add");
/// # let _ = (save, delete, add);
/// ```
///
/// A variant only sets the variables the button goes by, so states follow.
/// A class does the same for an application's own, with
/// `Button::new("Record").class(css::record)`:
///
/// ```css
/// .record { --button: #b4232a; --button-foreground: white; }
/// ```
///
/// | Variable | For |
/// | --- | --- |
/// | `--button` | Its colour |
/// | `--button-hover` | Its colour while it is pointed at |
/// | `--button-hover-opacity` | How much it fades then |
/// | `--button-foreground` | What is in it |
/// | `--button-border` | Its edge |
#[derive(Debug)]
#[must_use]
pub struct Button {
    node: Div,
    variant: ButtonVariant,
    size: ButtonSize,
}

impl Button {
    /// A button that shows `content`: text, an icon, or several of them.
    pub fn new<M>(content: impl IntoChildren<M>) -> Self {
        Self {
            node: div().child(content),
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
        }
    }

    /// This button, looking as what `variant` is for.
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// This button, as large as `size`.
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
}

impl AsNode for Button {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl ParentBuilder for Button {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.node.children_mut()
    }
}

impl IntoNode for Button {
    fn into_element(self) -> Element {
        // Before the user's classes, which so go over them.
        primitives::Button::new()
            .class(looks(self.variant, self.size))
            .merge(self.node)
            .into_element()
    }
}
