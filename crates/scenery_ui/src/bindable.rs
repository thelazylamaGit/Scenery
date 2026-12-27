//! What a property that its node changes too can be set to: a value, a
//! closure, or a [`Binding`].

use std::fmt;
#[cfg(feature = "reactive")]
use std::rc::Rc;

#[cfg(feature = "reactive")]
use crate::reactive::RwSignal;

/// A property that a person can change as well as the program, as the text
/// of a field: what one was set to, by anything that is
/// [`IntoBindable`].
#[derive(Debug)]
pub struct Bindable<T>(pub(crate) Source<T>);

#[cfg(feature = "reactive")]
impl<T: Clone + Send + Sync + 'static> Bindable<T> {
    /// How a component reads it and sets it: for one that keeps a property
    /// of its own, rather than handing it to a node. What was a value is
    /// kept in a signal.
    ///
    /// ```
    /// use scenery_ui::{
    ///     IntoBindable, IntoNode, NodeBuilder, ParentBuilder, div,
    /// };
    ///
    /// fn lamp<M>(lit: impl IntoBindable<bool, M>) -> impl IntoNode {
    ///     let lit = lit.into_bindable().into_binding();
    ///     let shown = lit.clone();
    ///     div()
    ///         .child(move || if shown.get() { "On" } else { "Off" })
    ///         .on_click(move |_| lit.set(!lit.get()))
    /// }
    /// # let _ = lamp(true);
    /// ```
    #[must_use]
    pub fn into_binding(self) -> Binding<T> {
        match self.0 {
            Source::Fixed(value) => bind(RwSignal::new(value)),
            Source::Follows(value) => bind_with(value, |_| {}),
            Source::Bound(binding) => binding,
        }
    }
}

pub(crate) enum Source<T> {
    Fixed(T),
    #[cfg(feature = "reactive")]
    Follows(Box<dyn Fn() -> T>),
    #[cfg(feature = "reactive")]
    Bound(Binding<T>),
}

impl<T: fmt::Debug> fmt::Debug for Source<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(value) => value.fmt(f),
            #[cfg(feature = "reactive")]
            Self::Follows(_) => f.write_str("a closure"),
            #[cfg(feature = "reactive")]
            Self::Bound(binding) => binding.fmt(f),
        }
    }
}

/// Anything a [`Bindable`] property can be set to. What it is decides who
/// may change the property:
///
/// - **a value** is what it starts as;
/// - **a closure** that returns one is called again when a signal it read
///   changes: the property goes one way, from the program to the node;
/// - **a [`Binding`]**, from [`bind`] or [`bind_with`], goes both ways.
///
/// The last two need the `reactive` feature. A component can take the same
/// for a property of its own and hand it on:
///
/// ```
/// use scenery_ui::{IntoBindable, IntoNode, text_input};
///
/// fn search<M>(value: impl IntoBindable<String, M>) -> impl IntoNode {
///     text_input().placeholder("Search").value(value)
/// }
/// ```
///
/// `M` tells the kinds apart, so callers never name it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't be what a `{T}` property is set to",
    note = "it takes a value, a closure that returns one, or a binding: \
            `bind(signal)` or `bind_with(get, set)`"
)]
pub trait IntoBindable<T, M> {
    /// What the property is set to.
    fn into_bindable(self) -> Bindable<T>;
}

/// [`IntoBindable`]'s and `IntoBinding`'s marker for values.
#[derive(Debug)]
pub struct Fixed(());

impl<T, V: Into<T>> IntoBindable<T, Fixed> for V {
    fn into_bindable(self) -> Bindable<T> {
        Bindable(Source::Fixed(self.into()))
    }
}

/// [`IntoBindable`]'s and [`IntoBinding`]'s marker for closures.
#[cfg(feature = "reactive")]
#[derive(Debug)]
pub struct Follows(());

#[cfg(feature = "reactive")]
impl<T, V, F> IntoBindable<T, Follows> for F
where
    V: Into<T>,
    F: Fn() -> V + 'static,
{
    fn into_bindable(self) -> Bindable<T> {
        Bindable(Source::Follows(Box::new(move || self().into())))
    }
}

/// [`IntoBindable`]'s and [`IntoBinding`]'s marker for bindings.
#[cfg(feature = "reactive")]
#[derive(Debug)]
pub struct Bound(());

#[cfg(feature = "reactive")]
impl<T> IntoBindable<T, Bound> for Binding<T> {
    fn into_bindable(self) -> Bindable<T> {
        Bindable(Source::Bound(self))
    }
}

/// Anything that says what a control sets, when that may be of several
/// types: the choice of a group of radio buttons, or a slider's numbers.
/// What it is decides who may change it, as for [`IntoBindable`]:
///
/// - **a value** is what it starts as;
/// - **a closure** that returns one goes one way. The control shows what it
///   returns and nothing else, so what a person does shows once the
///   control's `on_change` has made it so;
/// - **a [`Binding`]**, from [`bind`] or [`bind_with`], goes both ways.
///
/// Where the type is known, as a checkbox's `bool` is, take
/// [`IntoBindable`], which also converts to it.
///
/// ```
/// use scenery_ui::{IntoBinding, RwSignal, bind};
///
/// fn get<T, M>(value: impl IntoBinding<M, Value = T>) -> T {
///     value.into_binding().get()
/// }
///
/// let speed = RwSignal::new(2);
/// assert_eq!(get(1), 1);
/// assert_eq!(get(move || speed.get() * 2), 4);
/// assert_eq!(get(bind(speed)), 2);
/// ```
///
/// `M` tells the kinds apart, so callers never name it.
#[cfg(feature = "reactive")]
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't be what a control is set to",
    note = "it takes a value that is `Clone` and `PartialEq`, a closure \
            that returns one, or a binding: `bind(signal)`"
)]
pub trait IntoBinding<M> {
    /// What the control sets.
    type Value;

    /// How the control reads and sets it.
    fn into_binding(self) -> Binding<Self::Value>;
}

// A closure is never `PartialEq`, so it is only ever the second.
#[cfg(feature = "reactive")]
impl<T> IntoBinding<Fixed> for T
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    type Value = T;

    fn into_binding(self) -> Binding<T> {
        bind(RwSignal::new(self))
    }
}

#[cfg(feature = "reactive")]
impl<T, F> IntoBinding<Follows> for F
where
    F: Fn() -> T + 'static,
{
    type Value = T;

    fn into_binding(self) -> Binding<T> {
        bind_with(self, |_| {})
    }
}

#[cfg(feature = "reactive")]
impl<T> IntoBinding<Bound> for Binding<T> {
    type Value = T;

    fn into_binding(self) -> Self {
        self
    }
}

/// How a property and the program's state stay the same, whichever of them
/// changes: made with [`bind`] or [`bind_with`].
#[cfg(feature = "reactive")]
pub struct Binding<T> {
    pub(crate) get: Rc<dyn Fn() -> T>,
    pub(crate) set: Rc<dyn Fn(T)>,
}

#[cfg(feature = "reactive")]
impl<T> Binding<T> {
    /// What the program's state is now. A closure reading it follows it.
    ///
    /// With [`set`](Self::set), for a component that shows and changes it
    /// by something other than another node's property:
    ///
    /// ```
    /// use scenery_ui::{Binding, IntoNode, NodeBuilder, ParentBuilder, div};
    ///
    /// fn stepper(count: Binding<u32>) -> impl IntoNode {
    ///     let shown = count.clone();
    ///     div()
    ///         .child(move || shown.get().to_string())
    ///         .on_click(move |_| count.set(count.get() + 1))
    /// }
    /// ```
    #[must_use]
    pub fn get(&self) -> T {
        (self.get)()
    }

    /// Has the program's state be `value`, unless it won't have it so.
    pub fn set(&self, value: T) {
        (self.set)(value);
    }
}

#[cfg(feature = "reactive")]
impl<T> Clone for Binding<T> {
    fn clone(&self) -> Self {
        Self {
            get: Rc::clone(&self.get),
            set: Rc::clone(&self.set),
        }
    }
}

#[cfg(feature = "reactive")]
impl<T> fmt::Debug for Binding<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a binding")
    }
}

/// Keeps a property and `signal` the same: each is set when the other
/// changes.
///
/// ```
/// use scenery_ui::{ParentBuilder, IntoNode, RwSignal, bind, div, text_input};
///
/// fn greeting() -> impl IntoNode {
///     let name = RwSignal::new(String::new());
///     div()
///         .child(text_input().placeholder("Name").value(bind(name)))
///         .child(move || format!("Hello, {}", name.get()))
/// }
/// ```
#[cfg(feature = "reactive")]
#[must_use]
pub fn bind<T: Clone + 'static>(signal: RwSignal<T>) -> Binding<T> {
    bind_with(move || signal.get(), move |value| signal.set(value))
}

/// Keeps a property and what `get` returns the same, by calling `set` with
/// what the property changes to.
///
/// `get` is called again when a signal it read changes. `set` may keep
/// something else than it was given, or nothing: the property then shows
/// what `get` returns.
///
/// ```
/// use scenery_ui::{RwSignal, bind_with, text_input};
///
/// let code = RwSignal::new(String::new());
/// let field = text_input().value(bind_with(
///     move || code.get(),
///     move |typed: String| code.set(typed.to_uppercase()),
/// ));
/// # let _ = field;
/// ```
#[cfg(feature = "reactive")]
#[must_use]
pub fn bind_with<T>(
    get: impl Fn() -> T + 'static,
    set: impl Fn(T) + 'static,
) -> Binding<T> {
    Binding {
        get: Rc::new(get),
        set: Rc::new(set),
    }
}
