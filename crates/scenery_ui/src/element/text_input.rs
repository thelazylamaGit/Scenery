//! The field a person types into.

#[cfg(feature = "reactive")]
use std::rc::Rc;
use std::sync::Arc;

use scenery_ui_style::Tag;

use super::{Element, ElementKind, IntoNode, NodeProps};
use crate::bindable::{Bindable, IntoBindable, Source};
use crate::edit::Lines;
use crate::event::EventCx;
#[cfg(feature = "reactive")]
use crate::event::{FocusEvent, Handlers};
use crate::field::Field;
use crate::flags::Flags;
#[cfg(feature = "reactive")]
use crate::{
    bindable::Binding,
    reactive::{binding::Bound, untrack},
};

/// A field to type a line of text into, as HTML's `<input>`: focusable,
/// and otherwise a box with no look of its own. Its text scrolls inside
/// its padding.
///
/// It has the platform's keys for moving, selecting, deleting, undoing and
/// the clipboard, and takes what input methods compose. What it uses goes
/// no further, so an application's shortcuts don't act while someone
/// types; for a key of its own, a field's
/// [`on_key`](crate::NodeBuilder::on_key) can
/// [`prevent_default`](EventCx::prevent_default).
///
/// Read its text with [`Ui::value`](crate::Ui::value), and change it with
/// [`Ui::set_value`](crate::Ui::set_value).
///
/// ```
/// use scenery_ui::text_input;
///
/// let name = text_input()
///     .placeholder("Name")
///     .on_submit(|cx, text| {
///         println!("Hello, {text}");
///         let field = cx.node();
///         cx.defer(move |ui| {
///             ui.set_value(field, "");
///         });
///     });
/// # let _ = name;
/// ```
///
/// Or keep it in a signal with `value(bind(signal))`.
pub fn text_input() -> TextInput {
    let props = NodeProps {
        flags: Flags::FOCUSABLE,
        tag: Some(Tag::Input),
        ..NodeProps::default()
    };
    TextInput {
        value: Bindable(Source::Fixed(String::new())),
        placeholder: Arc::default(),
        lines: Lines::One,
        props,
    }
}

/// Text a person can type into; made with [`text_input`].
#[derive(Debug)]
#[must_use]
pub struct TextInput {
    value: Bindable<String>,
    placeholder: Arc<str>,
    lines: Lines,
    props: NodeProps,
}

holds_props!(TextInput);

impl TextInput {
    /// This field, holding `value`: a string to start with, a closure
    /// that returns one, called again when a signal it read changes, or a
    /// binding, which also hears what is typed: `value(bind(name))`. See
    /// [`IntoBindable`].
    pub fn value<M>(
        mut self,
        value: impl IntoBindable<String, M>,
    ) -> Self {
        self.value = value.into_bindable();
        self
    }

    /// This field, showing `placeholder` faintly while it is empty. It
    /// also names the field to assistive technology if it has no
    /// [`aria_label`](crate::NodeBuilder::aria_label).
    pub fn placeholder(
        mut self,
        placeholder: impl Into<Arc<str>>,
    ) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// This field with any number of lines, wrapped to its width: Enter
    /// starts a new one. It is as tall as its text unless its style says
    /// otherwise, and scrolls if that is less.
    pub fn multiline(mut self) -> Self {
        self.lines = Lines::Many;
        self.props.tag = Some(Tag::Textarea);
        self
    }

    /// Calls `f` with the text each time a person changes it, by typing,
    /// deleting, pasting or undoing. What a program sets isn't told. A
    /// binding of its [`value`](Self::value) has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &str) + 'static,
    ) -> Self {
        self.props.add_handler(|h| h.on_change(f));
        self
    }

    /// Calls `f` with the text when Enter is pressed. Not in a
    /// [`multiline`](Self::multiline) field, where that types a line
    /// break.
    pub fn on_submit(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &str) + 'static,
    ) -> Self {
        self.props.add_handler(|h| h.on_submit(f));
        self
    }
}

impl IntoNode for TextInput {
    fn into_element(self) -> Element {
        let Self {
            value: Bindable(value),
            placeholder,
            lines,
            props,
        } = self;
        let mut field = Box::new(Field::new(lines, &placeholder));
        let props = match value {
            Source::Fixed(value) => {
                field.editor.set_text(&value);
                props
            }
            #[cfg(feature = "reactive")]
            Source::Follows(value) => {
                props.bound(Bound::Value(value))
            }
            #[cfg(feature = "reactive")]
            Source::Bound(binding) => bind_value(props, binding),
        };
        Element {
            kind: ElementKind::Field(field),
            props,
            children: Vec::new(),
        }
    }
}

/// `props`, of a field whose text and `binding` stay the same.
#[cfg(feature = "reactive")]
fn bind_value(
    mut props: NodeProps,
    binding: Binding<String>,
) -> NodeProps {
    let Binding { get, set } = binding;
    let (kept, left) = (Rc::clone(&get), Rc::clone(&get));
    let handlers = Handlers::new()
        .on_change(move |cx, typed| {
            set(typed.to_owned());
            let kept = untrack(|| kept());
            if kept != typed {
                let field = cx.node();
                cx.defer(move |ui| ui.correct_value(field, &kept));
            }
        })
        // What was being composed is typed by leaving it.
        .on_focus(move |cx, event| {
            if *event == FocusEvent::Lost {
                let (field, kept) = (cx.node(), untrack(|| left()));
                cx.defer(move |ui| ui.correct_value(field, &kept));
            }
        });
    // First, so that other handlers find it set.
    let others = std::mem::replace(&mut props.handlers, handlers);
    props.handlers.append(others);
    props.bound(Bound::Typed(get))
}
