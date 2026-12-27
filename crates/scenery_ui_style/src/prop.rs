//! What a style's methods take: values, and on nodes closures that return
//! them.

use super::gradient::{
    ConicGradient, Gradient, Gradients, LinearGradient,
    RadialGradient,
};
use super::property::{Declaration, StyleTarget, Styled};
use super::value::{
    ColorValue, IntoSides, IntoValue, Keyword, Value, Var, VarValue,
};

/// Anything a property can be set to: a value of one of its types, or on a
/// node, a closure that returns one and is called again when a signal it
/// read changes.
///
/// ```compile_fail,E0277
/// use scenery_ui_style::{Style, Styled, px};
///
/// // To follow a signal, set it on the node instead.
/// let style = Style::new().width(|| px(4.0));
/// ```
///
/// `S` is what the property is set on: closures need a node, as a
/// [`Style`](super::Style) is data many nodes can share. `K` says which
/// properties and what they hold, and `M` tells the two kinds apart, so
/// callers never name either.
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't be set here",
    note = "properties take their own types, variables (`var`) and \
            `Keyword`s",
    note = "closures that return one work only on nodes such as `div()`, \
            not on a `Style`, and need the `reactive` feature"
)]
pub trait IntoProp<S, K, M> {
    /// Sets `kind`'s properties on `on` to this.
    #[doc(hidden)]
    fn set(self, on: &mut S, kind: K);
}

/// [`IntoProp`]'s marker for values.
#[derive(Debug)]
pub struct Fixed(());

/// [`IntoProp`]'s marker for closures.
#[derive(Debug)]
pub struct Follows(());

/// Properties that each take the same value of type `T`.
#[doc(hidden)]
#[derive(Debug)]
pub struct One<T: 'static>(
    pub(super) &'static [fn(Value<T>) -> Declaration],
);

/// The same property of each side, or corner.
#[doc(hidden)]
#[derive(Debug)]
pub struct Sides<T: 'static>(
    pub(super) [fn(Value<T>) -> Declaration; 4],
);

/// `background-color`, `background-image` and `background-clip`, which
/// `background` sets.
#[doc(hidden)]
#[derive(Debug)]
pub struct BackgroundParts;

impl BackgroundParts {
    fn set(
        color: Value<ColorValue>,
        image: Value<Gradients>,
        mut set: impl FnMut(Declaration),
    ) {
        // As unless set, or as the keyword that the others are.
        let clip = match (&color, &image) {
            (Value::Keyword(color), Value::Keyword(image))
                if color == image =>
            {
                *color
            }
            _ => Keyword::Initial,
        };
        set(Declaration::BackgroundColor(color));
        set(Declaration::BackgroundImage(image));
        set(Declaration::BackgroundClip(Value::Keyword(clip)));
    }
}

/// A custom property.
#[doc(hidden)]
#[derive(Debug)]
pub struct CustomProperty(pub(super) Var);

/// A value for properties of the kind `K`.
#[doc(hidden)]
pub trait Declares<K> {
    /// Calls `set` with each property set to this.
    fn declare(self, kind: &K, set: impl FnMut(Declaration));
}

impl<T: Clone, V: IntoValue<T>> Declares<One<T>> for V {
    fn declare(
        self,
        kind: &One<T>,
        mut set: impl FnMut(Declaration),
    ) {
        let Some((last, rest)) = kind.0.split_last() else {
            return;
        };
        let value = self.into_value();
        for declare in rest {
            set(declare(value.clone()));
        }
        set(last(value));
    }
}

impl<T: 'static, V: IntoSides<T>> Declares<Sides<T>> for V {
    fn declare(
        self,
        kind: &Sides<T>,
        mut set: impl FnMut(Declaration),
    ) {
        for (declare, value) in kind.0.iter().zip(self.into_sides()) {
            set(declare(value));
        }
    }
}

impl<V: IntoValue<ColorValue>> Declares<BackgroundParts> for V {
    fn declare(
        self,
        _: &BackgroundParts,
        set: impl FnMut(Declaration),
    ) {
        let color = self.into_value();
        // A keyword is for all that a shorthand sets.
        let image = Value::Keyword(match color {
            Value::Keyword(keyword) => keyword,
            _ => Keyword::Initial,
        });
        BackgroundParts::set(color, image, set);
    }
}

/// Lets `background` be set to gradients alone.
macro_rules! backgrounds {
    ($($ty:ty),+ $(,)?) => {$(
        impl Declares<BackgroundParts> for $ty {
            fn declare(
                self,
                _: &BackgroundParts,
                set: impl FnMut(Declaration),
            ) {
                let color = Value::Keyword(Keyword::Initial);
                BackgroundParts::set(color, self.into_value(), set);
            }
        }
    )+};
}

backgrounds!(
    LinearGradient,
    RadialGradient,
    ConicGradient,
    Gradient,
    Gradients,
);

impl<G: Into<Gradient>> Declares<BackgroundParts> for Vec<G> {
    fn declare(
        self,
        kind: &BackgroundParts,
        set: impl FnMut(Declaration),
    ) {
        Gradients::from(self).declare(kind, set);
    }
}

impl<G: Into<Gradient>, const N: usize> Declares<BackgroundParts>
    for [G; N]
{
    fn declare(
        self,
        kind: &BackgroundParts,
        set: impl FnMut(Declaration),
    ) {
        Gradients::from(self).declare(kind, set);
    }
}

impl<G, C> Declares<BackgroundParts> for (G, C)
where
    G: IntoValue<Gradients>,
    C: IntoValue<ColorValue>,
{
    fn declare(
        self,
        _: &BackgroundParts,
        set: impl FnMut(Declaration),
    ) {
        let (image, color) = self;
        BackgroundParts::set(
            color.into_value(),
            image.into_value(),
            set,
        );
    }
}

impl<V: Into<VarValue>> Declares<CustomProperty> for V {
    fn declare(
        self,
        kind: &CustomProperty,
        mut set: impl FnMut(Declaration),
    ) {
        set(Declaration::Var(kind.0, self.into()));
    }
}

impl<S: Styled, K, V: Declares<K>> IntoProp<S, K, Fixed> for V {
    fn set(self, on: &mut S, kind: K) {
        let target = on.target_mut();
        self.declare(&kind, |declaration| {
            target.declare(declaration)
        });
    }
}
