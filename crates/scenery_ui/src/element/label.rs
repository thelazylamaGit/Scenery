//! What a control is called.

use scenery_ui_style::Tag;

use super::{
    Child, Element, ElementKind, IntoNode, NodeProps, ParentBuilder,
};
use crate::flags::Flags;
#[cfg(feature = "reactive")]
use crate::reactive::{NodeRef, binding::Relation};

/// What a control is called, as HTML's `label`: one put in it, or
/// [another](Label::label_for).
///
/// A click on it gives the control focus and clicks it, and assistive
/// technology calls the control by its words. Nothing else is needed for a
/// row that is all to be clicked:
///
/// ```
/// use scenery_ui::{ParentBuilder, label, text_input};
///
/// let name = label().child("Name").child(text_input());
/// # let _ = name;
/// ```
///
/// It is for the first thing in it that can have focus. A click on
/// anything else in it that can is for that alone. Put a control of
/// several parts, such as a slider with two thumbs, beside it instead.
pub fn label() -> Label {
    let mut props = NodeProps {
        tag: Some(Tag::Label),
        ..NodeProps::default()
    };
    props.set_flag(Flags::LABEL, true);
    Label {
        props,
        children: Vec::new(),
    }
}

/// What a control is called; made with [`label`].
#[derive(Debug)]
#[must_use]
pub struct Label {
    props: NodeProps,
    children: Vec<Child>,
}

holds_props!(Label);

impl Label {
    /// This label, for `control` rather than one in it: HTML's `for`.
    ///
    /// ```
    /// use scenery_ui::{
    ///     IntoNode, NodeBuilder, NodeRef, ParentBuilder, div, label,
    ///     text_input,
    /// };
    ///
    /// fn name_row() -> impl IntoNode {
    ///     let name = NodeRef::new();
    ///     div()
    ///         .child(label().label_for(name).child("Name"))
    ///         .child(text_input().node_ref(name))
    /// }
    /// ```
    #[cfg(feature = "reactive")]
    pub fn label_for(mut self, control: NodeRef) -> Self {
        self.props.relate(Relation::Labels, control);
        self
    }
}

impl ParentBuilder for Label {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        &mut self.children
    }
}

impl IntoNode for Label {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Div,
            props: self.props,
            children: self.children,
        }
    }
}
