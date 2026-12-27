//! A button that shows what is chosen, and opens a list to choose from.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use scenery_ui::style::Part;
use scenery_ui::ui_events::keyboard::{
    Key, KeyState, KeyboardEvent, NamedKey,
};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{
    ArcRwSignal, AsNode, Binding, Child, Div, Element, EventCx,
    Flags, FocusEvent, Focusgroup, IntoBinding, IntoChild,
    IntoChildren, IntoNode, NodeBuilder, NodeId, NodeProps, NodeRef,
    ParentBuilder, Popover, Role, Tag, Ui, div, each, on_cleanup,
};

mod css {
    scenery_ui::include_css!("select.css");
}

type Listener<T> = Box<dyn FnMut(&mut EventCx<'_>, &T)>;

/// HTML's `<select>`: a button that shows the chosen one of its
/// [`SelectOption`]s, and opens a list of them to choose another.
///
/// It is made as [customizable selects](https://developer.chrome.com/blog/a-customizable-select)
/// are, and styled by the same names:
///
/// | Selector | For |
/// | --- | --- |
/// | `.fit:open` | The select while its list is open |
/// | `.fit selectedcontent` | What its button shows |
/// | `.fit::picker-icon` | What says that it opens |
/// | `.fit::picker(select)` | The list, a popover |
/// | `.fit option:checked` | The chosen option |
/// | `.fit option::checkmark` | What shows by that |
///
/// What is put in it goes in the list: options, and anything else that
/// isn't a control. Give it an [`aria_label`](NodeBuilder::aria_label), or
/// put it in a [`label`](scenery_ui::label()).
///
/// ```
/// use scenery_ui::{NodeBuilder, ParentBuilder, RwSignal, bind};
/// use scenery_ui_primitives::{Select, SelectOption};
///
/// #[derive(Clone, Copy, PartialEq)]
/// enum Fit {
///     Contain,
///     Cover,
/// }
///
/// let fit = RwSignal::new(Fit::Contain);
/// let select = Select::new(bind(fit))
///     .aria_label("Fit")
///     .child(SelectOption::new(Fit::Contain, "Contain"))
///     .child(SelectOption::new(Fit::Cover, "Cover"));
/// # let _ = select;
/// ```
///
/// A click, Enter, Space, Up and Down open the list, with focus on what is
/// chosen. There the arrow keys, Home, End and typing go through the
/// options, and a click, Enter or Space chooses one. Escape, Tab and a
/// press elsewhere close it.
///
/// For nothing to be chosen at first, choose an `Option`, and give `None` a
/// `SelectOption` that says so, or none for the button to be empty.
///
/// It is made in a component, as its signals belong to one.
#[must_use]
pub struct Select<T> {
    /// What its user set of its node, and put in its list.
    node: Div,
    chosen: Binding<T>,
    on_change: Vec<Listener<T>>,
    button: Option<Vec<Child>>,
    icon: Vec<Child>,
}

/// An option that is in the tree, for [`SelectedContent`].
struct Listed<T> {
    node: NodeRef,
    value: T,
    content: OptionContent,
}

/// What a select gives what is in it.
struct Context<T: 'static> {
    chosen: Binding<T>,
    on_change: Rc<RefCell<Vec<Listener<T>>>>,
    picker: NodeRef,
    /// Counted, as an option may go after its select's own signals.
    options: ArcRwSignal<Vec<Listed<T>>>,
}

impl<T> Clone for Context<T> {
    fn clone(&self) -> Self {
        Self {
            chosen: self.chosen.clone(),
            on_change: Rc::clone(&self.on_change),
            picker: self.picker,
            options: self.options.clone(),
        }
    }
}

impl<T: Clone + PartialEq + 'static> Select<T> {
    /// A select that shows the option whose value is `chosen`: a value to
    /// start with, a closure that returns one, or a binding, by `bind` or
    /// `bind_with`. See [`IntoBinding`].
    pub fn new<M>(chosen: impl IntoBinding<M, Value = T>) -> Self {
        Self {
            node: div(),
            chosen: chosen.into_binding(),
            on_change: Vec::new(),
            button: None,
            icon: Vec::new(),
        }
    }

    /// This select, whose button shows `content` rather than only a
    /// [`SelectedContent`]: what is in HTML's `<button>` in a `<select>`.
    ///
    /// ```
    /// use scenery_ui::IntoNode;
    /// use scenery_ui_primitives::{
    ///     Select, SelectOption, SelectedContent,
    /// };
    ///
    /// let zoom = Select::new(1)
    ///     .button([
    ///         "Zoom: ".into_element(),
    ///         SelectedContent::<i32>::new().into_element(),
    ///     ]);
    /// # let _ = zoom;
    /// ```
    pub fn button<M>(
        mut self,
        content: impl IntoChildren<M>,
    ) -> Self {
        content.add_to(self.button.get_or_insert_default());
        self
    }

    /// This select, with `icon` in its `::picker-icon`, after what its
    /// button shows.
    pub fn picker_icon<M>(
        mut self,
        icon: impl IntoChildren<M>,
    ) -> Self {
        icon.add_to(&mut self.icon);
        self
    }

    /// Calls `f` when a person chooses another, with its value. What a
    /// program sets isn't told. A binding has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, &T) + 'static,
    ) -> Self {
        self.on_change.push(Box::new(f));
        self
    }
}

impl<T> fmt::Debug for Select<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Select")
            .field("node", &self.node)
            .field("button", &self.button)
            .finish_non_exhaustive()
    }
}

impl<T> AsNode for Select<T> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl<T> ParentBuilder for Select<T> {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.node.children_mut()
    }
}

impl<T: Clone + PartialEq + 'static> IntoNode for Select<T> {
    fn into_element(mut self) -> Element {
        let (root, picker) = (NodeRef::new(), NodeRef::new());
        let list = div()
            .class(css::picker)
            .node_ref(picker)
            .part_of(root, Part::Picker)
            .popover(Popover::Auto)
            .focusgroup(Focusgroup::Listbox)
            // What was pressed besides an option would take focus.
            .on_pointer(|cx, event| {
                if matches!(event, PointerEvent::Down(_)) {
                    cx.prevent_default();
                }
            })
            .on_key(move |cx, key| {
                // Back to the button, which closing gives focus to. The
                // other way, focus leaving the options closes it.
                if key.state == KeyState::Down
                    && key.key == Key::Named(NamedKey::Tab)
                    && cx.modifiers().shift()
                {
                    let picker = cx.node();
                    cx.prevent_default();
                    cx.defer(move |ui| {
                        ui.hide_popover(picker);
                    });
                }
            })
            .child(std::mem::take(self.children_mut()));
        let icon =
            div().part_of(root, Part::PickerIcon).child(self.icon);
        div()
            .tag(Tag::Select)
            .class(css::select)
            .node_ref(root)
            .focusable(true)
            .popover_target(picker)
            .provide_context(Context {
                chosen: self.chosen,
                on_change: Rc::new(RefCell::new(self.on_change)),
                picker,
                options: ArcRwSignal::new(Vec::new()),
            })
            .on_key(move |cx, key| open_by_arrow(cx, key, picker))
            .child(self.button.unwrap_or_else(|| {
                vec![SelectedContent::<T>::new().into_child()]
            }))
            .child(icon)
            .child(list)
            .merge(self.node)
            .into_element()
    }
}

/// Opens `picker` if `key` is Up or Down on its closed select.
fn open_by_arrow(
    cx: &mut EventCx<'_>,
    key: &KeyboardEvent,
    picker: NodeRef,
) {
    let is_arrow = matches!(
        key.key,
        Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp)
    );
    if key.state != KeyState::Down
        || !is_arrow
        || cx.target() != cx.node()
        || cx.flags().contains(Flags::OPEN)
    {
        return;
    }
    // It would scroll.
    cx.prevent_default();
    let select = cx.node();
    if let Some(picker) = picker.get_untracked() {
        cx.defer(move |ui| {
            ui.show_popover_from(picker, select);
        });
    }
}

/// HTML's `<selectedcontent>`: what the chosen [`SelectOption`] shows, made
/// again in the button of its [`Select`].
///
/// A select has one unless its [`button`](Select::button) says otherwise.
/// A stylesheet finds it as the element `selectedcontent`.
///
/// # Panics
///
/// When it is put in a tree, if it is in no select whose values are a `T`.
#[must_use]
pub struct SelectedContent<T> {
    node: Div,
    of: std::marker::PhantomData<fn() -> T>,
}

impl<T: Clone + PartialEq + 'static> SelectedContent<T> {
    /// What the chosen option shows.
    pub fn new() -> Self {
        Self {
            node: div(),
            of: std::marker::PhantomData,
        }
    }
}

impl<T: Clone + PartialEq + 'static> Default for SelectedContent<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> fmt::Debug for SelectedContent<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SelectedContent")
            .field("node", &self.node)
            .finish_non_exhaustive()
    }
}

impl<T> AsNode for SelectedContent<T> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl<T: Clone + PartialEq + 'static> IntoNode for SelectedContent<T> {
    fn into_element(self) -> Element {
        let finish = |select: Option<Context<T>>, node| {
            let Context {
                chosen, options, ..
            } = select.unwrap_or_else(|| {
                no_select::<T>("selected content")
            });
            let shown = move || {
                let chosen = chosen.get();
                options.with(|options| {
                    options
                        .iter()
                        .find(|option| option.value == chosen)
                        .map(|o| (o.node, o.content.clone()))
                })
            };
            div()
                .tag(Tag::Selectedcontent)
                .child(each(
                    shown,
                    |(node, _)| *node,
                    |(_, content)| content.make(),
                ))
                .merge(node)
        };
        self.node.with_context(finish).into_element()
    }
}

/// What a [`SelectOption`] shows: a string, or a closure that makes nodes.
///
/// It is made twice, once in the list and once in the button while the
/// option is chosen. What changes in it follows signals, by closures in it.
#[derive(Clone)]
pub struct OptionContent(Rc<dyn Fn() -> Child>);

impl OptionContent {
    fn make(&self) -> Child {
        (self.0)()
    }
}

impl fmt::Debug for OptionContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("what an option shows")
    }
}

impl From<Arc<str>> for OptionContent {
    fn from(text: Arc<str>) -> Self {
        Self(Rc::new(move || {
            scenery_ui::text(Arc::clone(&text)).into_child()
        }))
    }
}

impl From<&str> for OptionContent {
    fn from(text: &str) -> Self {
        Arc::<str>::from(text).into()
    }
}

impl From<String> for OptionContent {
    fn from(text: String) -> Self {
        Arc::<str>::from(text).into()
    }
}

impl<C: IntoChild, F: Fn() -> C + 'static> From<F> for OptionContent {
    fn from(make: F) -> Self {
        Self(Rc::new(move || make().into_child()))
    }
}

/// One of the things to choose from in a [`Select`]: HTML's `<option>`.
///
/// A stylesheet finds it as the element `option`, `:checked` while it is
/// chosen, and what shows by it only then as `::checkmark`, which comes
/// first in it. It is called by the words in it, which typing finds it by.
///
/// It can be in anything that is in the select's list, such as a group with
/// a heading.
///
/// # Panics
///
/// When it is put in a tree, if it is in no select whose values are of its
/// type.
#[derive(Debug)]
#[must_use]
pub struct SelectOption<T> {
    node: Div,
    value: T,
    content: OptionContent,
    checkmark: Vec<Child>,
}

impl<T: Clone + PartialEq + 'static> SelectOption<T> {
    /// An option that chooses `value`, showing `content`: a string, or a
    /// closure that makes nodes, as the button shows them too.
    ///
    /// ```
    /// use scenery_ui::{ParentBuilder, div};
    /// use scenery_ui_primitives::{Icon, SelectOption};
    ///
    /// const LOOP: Icon = Icon::new("M4 4h16v16H4z");
    ///
    /// let once = SelectOption::new(1, "Once");
    /// let looped = SelectOption::new(2, || {
    ///     div().child(LOOP).child("Loop")
    /// });
    /// # let _ = (once, looped);
    /// ```
    pub fn new(value: T, content: impl Into<OptionContent>) -> Self {
        Self {
            node: div(),
            value,
            content: content.into(),
            checkmark: Vec::new(),
        }
    }

    /// This option, with `mark` in its `::checkmark`.
    pub fn checkmark<M>(
        mut self,
        mark: impl IntoChildren<M>,
    ) -> Self {
        mark.add_to(&mut self.checkmark);
        self
    }
}

impl<T> AsNode for SelectOption<T> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl<T: Clone + PartialEq + 'static> IntoNode for SelectOption<T> {
    fn into_element(self) -> Element {
        let root = NodeRef::new();
        let mark = div()
            .class(css::checkmark)
            .part_of(root, Part::Checkmark)
            .child(self.checkmark);
        let (value, content) = (self.value, self.content);
        let finish = move |select: Option<Context<T>>, node| {
            let Context {
                chosen,
                on_change,
                picker,
                options,
            } = select.unwrap_or_else(|| no_select::<T>("an option"));
            let shown = content.make();
            options.update(|options| {
                options.push(Listed {
                    node: root,
                    value: value.clone(),
                    content,
                });
            });
            on_cleanup(move || {
                options.update(|options| {
                    options.retain(|option| option.node != root);
                });
            });
            let (now, own) = (chosen.clone(), value.clone());
            div()
                .tag(Tag::Option)
                .class(css::option)
                .node_ref(root)
                .role(Role::ListBoxOption)
                .focusable(true)
                .aria_selected(move || now.get() == own)
                .on_focus(move |cx, event| {
                    if *event == FocusEvent::Lost
                        && let Some(picker) = picker.get_untracked()
                    {
                        let window = cx.window();
                        cx.defer(move |ui| {
                            let focus = ui.focused(window);
                            if !focus.is_some_and(|at| {
                                is_in_select(ui, at, picker)
                            }) {
                                ui.hide_popover(picker);
                            }
                        });
                    }
                })
                .on_click(move |cx| {
                    if let Some(picker) = picker.get_untracked() {
                        cx.defer(move |ui| {
                            ui.hide_popover(picker);
                        });
                    }
                    if chosen.get() == value {
                        return;
                    }
                    chosen.set(value.clone());
                    for f in &mut *on_change.borrow_mut() {
                        f(cx, &value);
                    }
                })
                .child(mark)
                .child(shown)
                .merge(node)
        };
        self.node.with_context(finish).into_element()
    }
}

/// Whether `id` is the select that `picker` is of, or in it.
fn is_in_select(ui: &Ui, id: NodeId, picker: NodeId) -> bool {
    let select = ui.parent(picker);
    std::iter::successors(Some(id), |&id| ui.parent(id))
        .any(|id| Some(id) == select)
}

/// Which type it was says what is wrong where the select is of another, as
/// numbers easily are.
fn no_select<T>(part: &str) -> ! {
    panic!(
        "{part} for a value that is a `{}` is in no select of those",
        std::any::type_name::<T>()
    );
}
