//! The values properties are given, before they are resolved for a node:
//! lengths relative to a font, variables and CSS's keywords.

use std::cell::Cell;
use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

use cursor_icon::CursorIcon;
use peniko::Color;

use super::calc::{Amount, Calc, Kind, finite};
use super::gradient::{
    ConicGradient, Gradient, Gradients, LinearGradient,
    RadialGradient, StopPosition,
};
use super::resolve::Vars;
use super::shadow::{Shadow, Shadows};
use super::transition::{Easing, Time};
use super::uses::{Noted, Uses};
use super::{
    Align, BackgroundClip, Cursor, Dimension, Display, FlexDirection,
    FlexWrap, Justify, Overflow, PointerEvents, Position,
    ScrollbarWidth, TextAlign, TextBoxEdge, TextBoxTrim,
    TextOverflow, UserSelect, Visibility, WhiteSpace,
};

/// The size `rem` counts in, in logical pixels: CSS's default, so
/// Tailwind's scale means the same here.
pub(crate) const ROOT_FONT_SIZE: f64 = 16.0;

/// A length, as CSS's `<length>`; made with [`px`], [`em`] or [`rem`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    /// Logical pixels.
    Px(f64),
    /// Multiples of the node's own font size; of its parent's, for the
    /// font size itself.
    Em(f64),
    /// Multiples of 16 logical pixels.
    Rem(f64),
}

#[cfg(feature = "parse")]
impl Length {
    /// This in logical pixels outside any node, as in `@media`, where
    /// `em` too is of the initial font size.
    pub(crate) fn in_initial_font(self) -> f64 {
        match self {
            Self::Px(value) => value,
            Self::Em(value) | Self::Rem(value) => {
                value * ROOT_FONT_SIZE
            }
        }
    }
}

/// A length that may also be `auto` or a percentage of the containing
/// block: what sizes, margins and insets take. Made with [`auto`], [`pct`] or a length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Extent {
    /// Left to layout.
    Auto,
    /// A length.
    Length(Length),
    /// Hundredths of the containing block's size.
    Percent(f64),
    /// As much as its content asks for. Only a size can be: as an inset,
    /// a margin or a limit this is [`Auto`](Self::Auto).
    Content(ContentSize),
}

/// A size its content decides, as CSS's sizing keywords; made with
/// [`min_content`], [`max_content`] or [`fit_content`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentSize {
    /// The least that nothing in it sticks out of, as with every line of
    /// text broken where it can be.
    Min,
    /// What it takes with no line of text broken.
    Max,
    /// That, but no more than there is room for.
    Fit,
}

/// `value` logical pixels.
#[must_use]
pub const fn px(value: f64) -> Length {
    Length::Px(value)
}

/// `value` times the node's font size.
#[must_use]
pub const fn em(value: f64) -> Length {
    Length::Em(value)
}

/// `value` times 16 logical pixels.
#[must_use]
pub const fn rem(value: f64) -> Length {
    Length::Rem(value)
}

/// `value` hundredths of the containing block: `pct(50.0)` is half.
#[must_use]
pub const fn pct(value: f64) -> Extent {
    Extent::Percent(value)
}

/// A size, margin or inset left to layout.
#[must_use]
pub const fn auto() -> Extent {
    Extent::Auto
}

/// The least size its content fits in: CSS's `min-content`.
#[must_use]
pub const fn min_content() -> Extent {
    Extent::Content(ContentSize::Min)
}

/// The size its content has with no line of text broken: CSS's
/// `max-content`.
#[must_use]
pub const fn max_content() -> Extent {
    Extent::Content(ContentSize::Max)
}

/// The size its content has, up to what there is room for: CSS's
/// `fit-content`.
#[must_use]
pub const fn fit_content() -> Extent {
    Extent::Content(ContentSize::Fit)
}

/// An angle, as CSS's `<angle>`; made with [`deg`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Angle {
    /// Degrees, of which a turn has 360.
    Deg(f64),
}

/// `value` degrees.
#[must_use]
pub const fn deg(value: f64) -> Angle {
    Angle::Deg(value)
}

/// A colour, or the node's text colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorValue {
    /// This colour.
    Color(Color),
    /// The node's own `color`, as CSS's `currentcolor`.
    Current,
}

/// The node's own text colour, as CSS's `currentcolor`.
#[must_use]
pub const fn current_color() -> ColorValue {
    ColorValue::Current
}

/// Which siblings a node is painted over, as CSS's `z-index`: a whole
/// number, or `auto`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZIndex {
    /// With those that set none.
    Auto,
    /// Over those with a lower number.
    Level(i32),
}

impl From<i32> for ZIndex {
    fn from(level: i32) -> Self {
        Self::Level(level)
    }
}

/// Upright or italic, as CSS's `font-style`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStyle {
    /// Upright.
    Normal,
    /// Italic.
    Italic,
}

impl From<FontStyle> for bool {
    fn from(style: FontStyle) -> Self {
        style == FontStyle::Italic
    }
}

/// How digits are set, as CSS's `font-variant-numeric`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontVariantNumeric {
    /// As the font has them.
    Normal,
    /// All one width.
    TabularNums,
}

impl From<FontVariantNumeric> for bool {
    fn from(variant: FontVariantNumeric) -> Self {
        variant == FontVariantNumeric::TabularNums
    }
}

/// The font families to set text in, best first, as CSS lists them:
/// `"Inter, system-ui"`. Names CSS wouldn't take as words, or that are also
/// generic ones, are quoted: `"'Source Sans 3', sans-serif"`.
///
/// Each letter is drawn with the first family that has it, then the
/// system's own.
#[derive(Clone)]
pub struct FontFamily(Name);

#[derive(Clone)]
enum Name {
    /// Known while compiling, so a stylesheet needs no setting up.
    Static(&'static str),
    Shared(Arc<str>),
}

impl FontFamily {
    /// The families in `list`.
    #[must_use]
    pub const fn new(list: &'static str) -> Self {
        Self(Name::Static(list))
    }
}

impl Deref for FontFamily {
    type Target = str;

    fn deref(&self) -> &str {
        match &self.0 {
            Name::Static(name) => name,
            Name::Shared(name) => name,
        }
    }
}

impl PartialEq for FontFamily {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for FontFamily {}

impl fmt::Debug for FontFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

impl From<Arc<str>> for FontFamily {
    fn from(name: Arc<str>) -> Self {
        Self(Name::Shared(name))
    }
}

impl From<FontFamily> for Arc<str> {
    fn from(family: FontFamily) -> Self {
        match family.0 {
            Name::Static(name) => name.into(),
            Name::Shared(name) => name,
        }
    }
}

impl From<&str> for FontFamily {
    fn from(name: &str) -> Self {
        Self(Name::Shared(name.into()))
    }
}

/// The name of a custom property: CSS's `--name`. Made with [`var`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Var(&'static str);

impl Var {
    /// The name, without CSS's leading dashes.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

/// The custom property `name` (without CSS's leading dashes), as a value
/// for any property, or to set with
/// [`Styled::set_var`](super::Styled::set_var).
#[must_use]
pub const fn var(name: &'static str) -> Var {
    Var(name)
}

/// What a custom property holds.
#[derive(Clone, Debug, PartialEq)]
pub enum VarValue {
    /// A colour.
    Color(Color),
    /// A length.
    Length(Length),
    /// An angle.
    Angle(Angle),
    /// A plain number.
    Number(f64),
    /// A time.
    Time(Time),
    /// How a transition goes with time.
    Easing(Easing),
    /// Any of the above but a colour and an easing, worked out from
    /// others.
    Calc(Calc),
    /// Whatever another variable holds on the same node.
    Var(Var),
}

impl From<Color> for VarValue {
    fn from(color: Color) -> Self {
        Self::Color(color)
    }
}

impl From<Length> for VarValue {
    fn from(length: Length) -> Self {
        Self::Length(length)
    }
}

impl From<Angle> for VarValue {
    fn from(angle: Angle) -> Self {
        Self::Angle(angle)
    }
}

impl From<Time> for VarValue {
    fn from(time: Time) -> Self {
        Self::Time(time)
    }
}

impl From<Easing> for VarValue {
    fn from(easing: Easing) -> Self {
        Self::Easing(easing)
    }
}

impl From<Calc> for VarValue {
    fn from(calc: Calc) -> Self {
        Self::Calc(calc)
    }
}

impl From<Var> for VarValue {
    fn from(var: Var) -> Self {
        Self::Var(var)
    }
}

impl From<f64> for VarValue {
    fn from(number: f64) -> Self {
        Self::Number(number)
    }
}

/// CSS's keywords that work on every property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    /// The parent's value.
    Inherit,
    /// The property's initial value.
    Initial,
    /// The parent's value for properties that inherit, else the initial
    /// one.
    Unset,
}

/// What a property is set to: a value of its own type, a variable or a
/// [`Keyword`].
#[derive(Clone, Debug, PartialEq)]
pub enum Value<T: 'static> {
    /// A value.
    Is(T),
    /// Whatever the variable holds where the node is, or if it isn't
    /// set there, the value after it: CSS's `var(--name, value)`. With
    /// neither, or if it holds another type, the property is unset, as
    /// in CSS.
    Var(Var, Option<T>),
    /// As [`Var`](Self::Var), where what comes after it is another variable:
    /// CSS's `var(--name, var(--other))`.
    VarOr(Var, &'static Self),
    /// What this comes to: CSS's `calc()` and the like. For a property
    /// that takes none of its kind, unset.
    Calc(Calc),
    /// A keyword.
    Keyword(Keyword),
}

/// Anything a property of type `T` can be set to.
pub trait IntoValue<T: 'static> {
    /// This as a property's value.
    fn into_value(self) -> Value<T>;
}

impl<T: 'static> IntoValue<T> for Value<T> {
    fn into_value(self) -> Self {
        self
    }
}

/// Values for the four sides of a box, as CSS's shorthands take them:
/// one for all sides, `(vertical, horizontal)`, `(top, horizontal,
/// bottom)` or `(top, right, bottom, left)`.
pub trait IntoSides<T: 'static> {
    /// The top, right, bottom and left values.
    fn into_sides(self) -> [Value<T>; 4];
}

/// Implements [`IntoSides`] for each type: for any `T` at once, the
/// tuples' would overlap with the single value's.
macro_rules! sides {
    ($($ty:ty),+) => {$(
        impl<V: IntoValue<$ty>> IntoSides<$ty> for V {
            fn into_sides(self) -> [Value<$ty>; 4] {
                let all = self.into_value();
                [all.clone(), all.clone(), all.clone(), all]
            }
        }

        impl<V, H> IntoSides<$ty> for (V, H)
        where
            V: IntoValue<$ty>,
            H: IntoValue<$ty>,
        {
            fn into_sides(self) -> [Value<$ty>; 4] {
                let (v, h) = (self.0.into_value(), self.1.into_value());
                [v.clone(), h.clone(), v, h]
            }
        }

        impl<A, H, B> IntoSides<$ty> for (A, H, B)
        where
            A: IntoValue<$ty>,
            H: IntoValue<$ty>,
            B: IntoValue<$ty>,
        {
            fn into_sides(self) -> [Value<$ty>; 4] {
                let h = self.1.into_value();
                [self.0.into_value(), h.clone(), self.2.into_value(), h]
            }
        }

        impl<A, B, C, D> IntoSides<$ty> for (A, B, C, D)
        where
            A: IntoValue<$ty>,
            B: IntoValue<$ty>,
            C: IntoValue<$ty>,
            D: IntoValue<$ty>,
        {
            fn into_sides(self) -> [Value<$ty>; 4] {
                [
                    self.0.into_value(),
                    self.1.into_value(),
                    self.2.into_value(),
                    self.3.into_value(),
                ]
            }
        }
    )+};
}

sides!(Length, Extent, ColorValue);

/// What relative values are relative to.
#[derive(Debug)]
pub(crate) struct Context<'a> {
    pub(crate) font_size: f64,
    pub(crate) color: Color,
    pub(crate) vars: &'a Vars,
    /// Which of these were used, and what else of the parent's.
    pub(crate) uses: Noted,
    /// Whether any of it was calculated, and so may be out of the range
    /// its property takes.
    pub(crate) calculated: Cell<bool>,
}

impl Context<'_> {
    /// The node's font size, which is then one of the things it uses.
    pub(crate) fn font_size(&self) -> f64 {
        self.uses.add(Uses::FONT_SIZE);
        self.font_size
    }

    /// The node's text colour, which is then one of the things it uses.
    pub(crate) fn color(&self) -> Color {
        self.uses.add(Uses::COLOR);
        self.color
    }

    /// What `var` holds, which is then one of the things the node uses.
    pub(crate) fn held(&self, var: Var) -> Option<&VarValue> {
        self.uses.add(Uses::var(var));
        self.vars.get(var)
    }

    /// What `value`, part of a property's value, comes to here: `None` if
    /// it is a variable or a calculation that isn't a `T`, or a keyword,
    /// which only whole values can be.
    pub(crate) fn part<T: Specified>(
        &self,
        value: &Value<T>,
    ) -> Option<T::Computed> {
        match value {
            Value::Is(value) => Some(value.compute(self)),
            Value::Var(var, or) => match self.held(*var) {
                Some(VarValue::Calc(calc)) => self.calc::<T>(calc),
                Some(held) => Some(T::from_var(held)?.compute(self)),
                None => Some(or.as_ref()?.compute(self)),
            },
            Value::VarOr(var, or) => match self.held(*var) {
                Some(VarValue::Calc(calc)) => self.calc::<T>(calc),
                Some(held) => Some(T::from_var(held)?.compute(self)),
                None => self.part(or),
            },
            Value::Calc(calc) => self.calc::<T>(calc),
            Value::Keyword(_) => None,
        }
    }

    fn calc<T: Specified>(&self, calc: &Calc) -> Option<T::Computed> {
        let (kind, amount) = calc.amount(self)?;
        T::from_amount(kind, amount)
    }
}

/// A property's type: how its values resolve for a node.
pub(crate) trait Specified: Sized + 'static {
    type Computed;

    fn compute(&self, cx: &Context<'_>) -> Self::Computed;

    /// What a variable holding `value` means here; `None` if it is of
    /// another type.
    fn from_var(value: &VarValue) -> Option<Self>;

    /// What a calculation that came to `amount`, of `kind`, means here;
    /// `None` if this takes none of that kind.
    fn from_amount(
        _kind: Kind,
        _amount: Amount,
    ) -> Option<Self::Computed> {
        None
    }
}

impl Specified for Length {
    type Computed = f64;

    fn compute(&self, cx: &Context<'_>) -> f64 {
        match *self {
            Self::Px(value) => value,
            Self::Em(value) => value * cx.font_size(),
            Self::Rem(value) => value * ROOT_FONT_SIZE,
        }
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        match *value {
            VarValue::Length(length) => Some(length),
            // CSS's `0` is a length too.
            VarValue::Number(0.0) => Some(Self::Px(0.0)),
            _ => None,
        }
    }

    fn from_amount(kind: Kind, amount: Amount) -> Option<f64> {
        match amount {
            Amount::Linear(linear) if kind == Kind::LENGTH => {
                Some(finite(linear.px))
            }
            _ => None,
        }
    }
}

impl Specified for Angle {
    type Computed = Self;

    fn compute(&self, _: &Context<'_>) -> Self {
        *self
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        match *value {
            VarValue::Angle(angle) => Some(angle),
            _ => None,
        }
    }

    fn from_amount(kind: Kind, amount: Amount) -> Option<Self> {
        (kind == Kind::ANGLE)
            .then(|| Self::Deg(amount.into_degrees()))
    }
}

impl Specified for Extent {
    type Computed = Dimension;

    fn compute(&self, cx: &Context<'_>) -> Dimension {
        match self {
            Self::Auto => Dimension::Auto,
            Self::Length(length) => Dimension::Px(length.compute(cx)),
            Self::Percent(value) => Dimension::Percent(value / 100.0),
            Self::Content(size) => Dimension::Content(*size),
        }
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        Length::from_var(value).map(Self::Length)
    }

    fn from_amount(kind: Kind, amount: Amount) -> Option<Dimension> {
        kind.is_extent().then(|| amount.into_dimension())?
    }
}

impl Specified for ColorValue {
    type Computed = Color;

    fn compute(&self, cx: &Context<'_>) -> Color {
        match *self {
            Self::Color(color) => color,
            Self::Current => cx.color(),
        }
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        match *value {
            VarValue::Color(color) => Some(Self::Color(color)),
            _ => None,
        }
    }
}

impl Specified for f64 {
    type Computed = Self;

    fn compute(&self, _: &Context<'_>) -> Self {
        *self
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        match *value {
            VarValue::Number(number) => Some(number),
            _ => None,
        }
    }

    fn from_amount(kind: Kind, amount: Amount) -> Option<Self> {
        match amount {
            Amount::Linear(linear) if kind == Kind::NUMBER => {
                Some(finite(linear.number))
            }
            _ => None,
        }
    }
}

impl Specified for ZIndex {
    type Computed = Option<i32>;

    fn compute(&self, _: &Context<'_>) -> Option<i32> {
        match *self {
            Self::Auto => None,
            Self::Level(level) => Some(level),
        }
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        match *value {
            // Whole numbers only, as CSS's; every `i32` is an `f64`.
            VarValue::Number(number)
                if f64::from(number as i32) == number =>
            {
                Some(Self::Level(number as i32))
            }
            _ => None,
        }
    }

    /// To the nearest whole number, as in CSS.
    fn from_amount(
        kind: Kind,
        amount: Amount,
    ) -> Option<Option<i32>> {
        let number = f64::from_amount(kind, amount)?;
        Some(Some((number + 0.5).floor() as i32))
    }
}

impl Specified for FontFamily {
    type Computed = Self;

    fn compute(&self, _: &Context<'_>) -> Self {
        Self::clone(self)
    }

    fn from_var(_: &VarValue) -> Option<Self> {
        None
    }
}

impl From<Length> for Extent {
    fn from(length: Length) -> Self {
        Self::Length(length)
    }
}

impl From<Color> for ColorValue {
    fn from(color: Color) -> Self {
        Self::Color(color)
    }
}

/// Lets a property of type `$to` be set to each of the types after it,
/// to a variable, or to a keyword. Each is named, rather than one
/// blanket impl, which would overlap with [`Var`]'s.
macro_rules! accepts {
    ($($to:ty: $($from:ty),+;)+) => {$(
        $(impl IntoValue<$to> for $from {
            fn into_value(self) -> Value<$to> {
                Value::Is(self.into())
            }
        })+

        impl IntoValue<$to> for Var {
            fn into_value(self) -> Value<$to> {
                Value::Var(self, None)
            }
        }

        impl IntoValue<$to> for Keyword {
            fn into_value(self) -> Value<$to> {
                Value::Keyword(self)
            }
        }
    )+};
}

accepts! {
    Length: Length;
    Extent: Extent, Length;
    Angle: Angle;
    StopPosition: StopPosition, Extent, Length, Angle;
    ColorValue: ColorValue, Color;
    f64: f64;
    ZIndex: ZIndex, i32;
    Shadows: Shadows, Shadow, Vec<Shadow>;
    Gradients: Gradients, Gradient, LinearGradient, RadialGradient,
        ConicGradient;
    FontFamily: FontFamily, Arc<str>, &str;
}

/// Lets a property of each type be calculated.
macro_rules! calculated {
    ($($ty:ty),+ $(,)?) => {$(
        impl IntoValue<$ty> for Calc {
            fn into_value(self) -> Value<$ty> {
                Value::Calc(self)
            }
        }
    )+};
}
pub(crate) use calculated;

calculated!(Length, Extent, Angle, StopPosition, f64, ZIndex);

/// Properties that take one of a few keywords of their own.
macro_rules! keywords {
    ($($ty:ty $(: $from:ty)?),+ $(,)?) => {$(
        impl Specified for $ty {
            type Computed = Self;

            fn compute(&self, _: &Context<'_>) -> Self {
                *self
            }

            fn from_var(_: &VarValue) -> Option<Self> {
                None
            }
        }

        accepts! { $ty: $ty $(, $from)?; }
    )+};
}

keywords!(
    Display,
    Position,
    FlexDirection,
    FlexWrap,
    Align,
    Justify,
    Overflow,
    BackgroundClip,
    TextOverflow,
    TextBoxTrim,
    TextBoxEdge,
    ScrollbarWidth,
    Visibility,
    PointerEvents,
    Cursor: CursorIcon,
    UserSelect,
    WhiteSpace,
    TextAlign,
    FontStyle,
    FontVariantNumeric,
);
