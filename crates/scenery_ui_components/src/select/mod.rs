//! A select with a look.

use scenery_ui::{
    AsNode, Child, Element, EventCx, IntoBinding, IntoChildren,
    IntoNode, NodeBuilder, NodeProps, ParentBuilder,
};
use scenery_ui_primitives::{
    self as primitives, Icon, OptionContent,
};

mod css {
    scenery_ui::include_css!("select.css");
}

const CHEVRON: Icon = Icon::new("M6 9l6 6 6-6").stroke(2.0);
const TICK: Icon = Icon::new("M5 12.5l4.5 4.5L19 7.5").stroke(2.5);

/// HTML's `<select>`, with the theme's look: a button that shows the chosen
/// one of its [`SelectOption`]s, and opens a list to choose another.
///
/// It behaves as [`scenery_ui_primitives::Select`], which it is made of:
///
/// ```
/// use scenery_ui::{NodeBuilder, ParentBuilder, RwSignal, bind};
/// use scenery_ui_components::{Select, SelectOption};
///
/// let rate = RwSignal::new(60);
/// let select = Select::new(bind(rate))
///     .aria_label("Frame rate")
///     .child([24, 30, 60].map(|rate| {
///         SelectOption::new(rate, format!("{rate} fps"))
///     }));
/// # let _ = select;
/// ```
///
/// Another look is rules for the names of customizable selects:
///
/// ```css
/// .rate { width: 160px; }
/// .rate::picker(select) { max-height: 400px; }
/// .rate option:checked { font-weight: 600; }
/// .rate option::checkmark { display: none; }
/// ```
#[derive(Debug)]
#[must_use]
pub struct Select<T> {
    select: primitives::Select<T>,
}

impl<T: Clone + PartialEq + 'static> Select<T> {
    /// A select that shows the option whose value is `chosen`: a value to
    /// start with, a closure that returns one, or a binding:
    /// `Select::new(bind(rate))`. See
    /// [the primitive's](primitives::Select::new).
    pub fn new<M>(chosen: impl IntoBinding<M, Value = T>) -> Self {
        Self {
            select: primitives::Select::new(chosen)
                .class(css::select)
                .picker_icon(CHEVRON),
        }
    }

    /// This select, whose button shows `content` rather than only a
    /// [`SelectedContent`](crate::SelectedContent). See
    /// [the primitive's](primitives::Select::button).
    pub fn button<M>(
        mut self,
        content: impl IntoChildren<M>,
    ) -> Self {
        self.select = self.select.button(content);
        self
    }

    /// Calls `f` when a person chooses another, with its value. What a
    /// program sets isn't told. A binding has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &T) + 'static,
    ) -> Self {
        self.select = self.select.on_change(f);
        self
    }
}

impl<T> AsNode for Select<T> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.select.props_mut()
    }
}

impl<T> ParentBuilder for Select<T> {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.select.children_mut()
    }
}

impl<T: Clone + PartialEq + 'static> IntoNode for Select<T> {
    fn into_element(self) -> Element {
        self.select.into_element()
    }
}

/// One of the things to choose from in a [`Select`], with the theme's look:
/// HTML's `<option>`.
///
/// It behaves as [`scenery_ui_primitives::SelectOption`], which it is made
/// of.
#[derive(Debug)]
#[must_use]
pub struct SelectOption<T> {
    option: primitives::SelectOption<T>,
}

impl<T: Clone + PartialEq + 'static> SelectOption<T> {
    /// An option that chooses `value`, showing `content`: a string, or a
    /// closure that makes nodes, as the button shows them too. See
    /// [the primitive's](primitives::SelectOption::new).
    pub fn new(value: T, content: impl Into<OptionContent>) -> Self {
        Self {
            option: primitives::SelectOption::new(value, content)
                .class(css::option)
                .checkmark(TICK),
        }
    }
}

impl<T> AsNode for SelectOption<T> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.option.props_mut()
    }
}

impl<T: Clone + PartialEq + 'static> IntoNode for SelectOption<T> {
    fn into_element(self) -> Element {
        self.option.into_element()
    }
}
