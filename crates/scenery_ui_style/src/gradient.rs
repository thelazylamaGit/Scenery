//! `background-image`: gradients as they are set, and as a node has them,
//! placed in its box as CSS Images 3 has it.

use std::f64::consts::{SQRT_2, TAU};
use std::ops::Deref;
use std::sync::Arc;

use kurbo::{Affine, Point, Rect, Size, Vec2};
use peniko::{Color, Extend};

use super::Dimension;
use super::calc::{Amount, Calc, Kind};
use super::items::Items;
use super::value::{
    Angle, ColorValue, Context, Extent, IntoValue, Length, Specified,
    Value, Var, VarValue,
};

/// A side of a box, for a gradient to go [to](LinearGradient::to).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The top.
    Top,
    /// The right.
    Right,
    /// The bottom.
    Bottom,
    /// The left.
    Left,
}

/// A corner of a box, for a gradient to go [to](LinearGradient::to).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// Between the top and the left.
    TopLeft,
    /// Between the top and the right.
    TopRight,
    /// Between the bottom and the right.
    BottomRight,
    /// Between the bottom and the left.
    BottomLeft,
}

/// Which way a [`LinearGradient`] goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction<A = Value<Angle>> {
    /// At an angle: 0 is up, and more turns it clockwise.
    Angle(A),
    /// To a side.
    Side(Side),
    /// To a corner. As in CSS, this isn't from the corner across: halfway,
    /// one colour goes through the two corners beside it.
    Corner(Corner),
}

impl From<Side> for Direction {
    fn from(side: Side) -> Self {
        Self::Side(side)
    }
}

impl From<Corner> for Direction {
    fn from(corner: Corner) -> Self {
        Self::Corner(corner)
    }
}

/// How far a [`RadialGradient`] reaches from its centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadialExtent {
    /// To the nearest side of the box; an ellipse, to the nearest both
    /// across and down.
    ClosestSide,
    /// To the farthest side.
    FarthestSide,
    /// Through the nearest corner.
    ClosestCorner,
    /// Through the farthest corner.
    FarthestCorner,
}

/// The shape and size of a [`RadialGradient`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RadialShape<R = Value<Length>, E = Value<Extent>> {
    /// An ellipse that reaches this far.
    Ellipse(RadialExtent),
    /// A circle that reaches this far.
    Circle(RadialExtent),
    /// A circle of this radius.
    Radius(R),
    /// An ellipse of these radii, across and down. Percentages are of the
    /// box's width and height.
    Radii(E, E),
}

/// What [`RadialGradient::size`] takes: a [`RadialExtent`], the radius of
/// a circle, or an ellipse's two, across and down.
pub trait IntoRadialSize {
    /// `shape`, of this size.
    fn resize(self, shape: RadialShape) -> RadialShape;
}

impl IntoRadialSize for RadialExtent {
    fn resize(self, shape: RadialShape) -> RadialShape {
        match shape {
            RadialShape::Circle(_) | RadialShape::Radius(_) => {
                RadialShape::Circle(self)
            }
            RadialShape::Ellipse(_) | RadialShape::Radii(..) => {
                RadialShape::Ellipse(self)
            }
        }
    }
}

impl IntoRadialSize for Length {
    fn resize(self, _: RadialShape) -> RadialShape {
        RadialShape::Radius(self.into_value())
    }
}

impl IntoRadialSize for Calc {
    fn resize(self, _: RadialShape) -> RadialShape {
        RadialShape::Radius(self.into_value())
    }
}

impl IntoRadialSize for Var {
    fn resize(self, _: RadialShape) -> RadialShape {
        RadialShape::Radius(self.into_value())
    }
}

impl<X: IntoValue<Extent>, Y: IntoValue<Extent>> IntoRadialSize
    for (X, Y)
{
    fn resize(self, _: RadialShape) -> RadialShape {
        RadialShape::Radii(self.0.into_value(), self.1.into_value())
    }
}

/// Where a [`ColorStop`] is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StopPosition {
    /// Left to the stops beside it: the ends of the gradient's line, or
    /// spread evenly between those that say.
    Auto,
    /// This far along a linear or radial gradient's line.
    Length(Length),
    /// Hundredths of the line, or of a conic gradient's turn.
    Percent(f64),
    /// This far round a conic gradient.
    Angle(Angle),
}

impl From<Extent> for StopPosition {
    fn from(extent: Extent) -> Self {
        match extent {
            Extent::Auto | Extent::Content(_) => Self::Auto,
            Extent::Length(length) => Self::Length(length),
            Extent::Percent(value) => Self::Percent(value),
        }
    }
}

impl From<Length> for StopPosition {
    fn from(length: Length) -> Self {
        Self::Length(length)
    }
}

impl From<Angle> for StopPosition {
    fn from(angle: Angle) -> Self {
        Self::Angle(angle)
    }
}

/// A colour a gradient has somewhere along it, made with [`stop`]; or with
/// no colour, a hint of where it is halfway between those beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorStop<C = Value<ColorValue>, P = Value<StopPosition>> {
    /// The colour; `None` for a hint.
    pub color: Option<C>,
    /// Where.
    pub at: P,
}

/// `color` in a gradient, to be placed with [`at`](ColorStop::at).
#[must_use]
pub fn stop(color: impl IntoValue<ColorValue>) -> ColorStop {
    ColorStop {
        color: Some(color.into_value()),
        at: Value::Is(StopPosition::Auto),
    }
}

impl ColorStop {
    /// This `at` a place along the gradient: a length or a percentage of
    /// its line, or in a conic one, an angle or a percentage of a turn.
    #[must_use]
    pub fn at(self, at: impl IntoValue<StopPosition>) -> Self {
        Self {
            at: at.into_value(),
            ..self
        }
    }
}

/// One of a gradient's [`ColorStops`]: a colour, one placed with [`stop`],
/// or a length, percentage or angle alone, which is a hint of where the
/// gradient is halfway between the colours beside it.
pub trait IntoStop {
    /// This as a stop.
    fn into_stop(self) -> ColorStop;
}

impl IntoStop for ColorStop {
    fn into_stop(self) -> ColorStop {
        self
    }
}

macro_rules! colors {
    ($($ty:ty),+) => {$(
        impl IntoStop for $ty {
            fn into_stop(self) -> ColorStop {
                stop(self)
            }
        }
    )+};
}

colors!(Color, ColorValue, Var);

macro_rules! hints {
    ($($ty:ty),+) => {$(
        impl IntoStop for $ty {
            fn into_stop(self) -> ColorStop {
                ColorStop {
                    color: None,
                    at: self.into_value(),
                }
            }
        }
    )+};
}

hints!(Length, Extent, Angle, Calc);

/// The colours a gradient goes through. Made from an array or `Vec` of
/// one [kind of stop](IntoStop), or a tuple of several.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorStops(Items<ColorStop>);

impl ColorStops {
    /// These stops.
    #[must_use]
    pub const fn new(stops: &'static [ColorStop]) -> Self {
        Self(Items::Static(stops))
    }
}

impl Deref for ColorStops {
    type Target = [ColorStop];

    fn deref(&self) -> &[ColorStop] {
        &self.0
    }
}

impl<S: IntoStop, const N: usize> From<[S; N]> for ColorStops {
    fn from(stops: [S; N]) -> Self {
        let stops = stops.map(IntoStop::into_stop);
        Self(Items::Shared(stops.into()))
    }
}

impl<S: IntoStop> From<Vec<S>> for ColorStops {
    fn from(stops: Vec<S>) -> Self {
        let stops = stops.into_iter().map(IntoStop::into_stop);
        Self(Items::Shared(stops.collect()))
    }
}

macro_rules! tuples {
    ($($($name:ident)+;)+) => {$(
        impl<$($name: IntoStop),+> From<($($name,)+)> for ColorStops {
            #[expect(
                non_snake_case,
                reason = "each value is named after its type"
            )]
            fn from(($($name,)+): ($($name,)+)) -> Self {
                [$($name.into_stop()),+].into()
            }
        }
    )+};
}

tuples! {
    A B;
    A B C;
    A B C D;
    A B C D E;
    A B C D E F;
    A B C D E F G;
    A B C D E F G H;
}

/// Colours in stripes across a box, as CSS's `linear-gradient()`; made
/// with [`linear_gradient`].
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct LinearGradient {
    /// Which way it goes.
    pub direction: Direction,
    /// Its colours.
    pub stops: ColorStops,
    /// Whether it starts again past its last stop.
    pub repeating: bool,
}

/// Colours that spread from a point, as CSS's `radial-gradient()`; made
/// with [`radial_gradient`].
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct RadialGradient {
    /// Its shape and size.
    pub shape: RadialShape,
    /// Its centre, from the box's left and top.
    pub at: [Value<Extent>; 2],
    /// Its colours.
    pub stops: ColorStops,
    /// Whether it starts again past its last stop.
    pub repeating: bool,
}

/// Colours that go round a point, as CSS's `conic-gradient()`; made with
/// [`conic_gradient`].
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct ConicGradient {
    /// Where it starts: 0 is up, and more turns it clockwise.
    pub from: Value<Angle>,
    /// Its centre, from the box's left and top.
    pub at: [Value<Extent>; 2],
    /// Its colours.
    pub stops: ColorStops,
    /// Whether it starts again past its last stop.
    pub repeating: bool,
}

const MIDDLE: Value<Extent> = Value::Is(Extent::Percent(50.0));

/// A gradient from the top of a box to its bottom, as CSS's
/// `linear-gradient()`.
///
/// It takes two colours or more; with fewer, or with a hint that isn't
/// between two, there is no gradient, as in CSS.
///
/// ```
/// use scenery_ui_style::{
///     Side, Style, Styled, deg, linear_gradient, pct, stop, var,
/// };
/// use peniko::Color;
///
/// // background: linear-gradient(to top, black, transparent)
/// let shade = linear_gradient([Color::BLACK, Color::TRANSPARENT])
///     .to(Side::Top);
/// let shaded = Style::new().background(shade);
///
/// // linear-gradient(45deg, white, var(--mid) 30%, black)
/// let tilted = linear_gradient((
///     Color::WHITE,
///     stop(var("mid")).at(pct(30.0)),
///     Color::BLACK,
/// ))
/// .angle(deg(45.0));
/// ```
pub fn linear_gradient(
    stops: impl Into<ColorStops>,
) -> LinearGradient {
    LinearGradient {
        direction: Direction::Side(Side::Bottom),
        stops: stops.into(),
        repeating: false,
    }
}

/// A gradient that spreads in an ellipse from the middle of a box to its
/// corners, as CSS's `radial-gradient()`.
///
/// It takes stops as [`linear_gradient`] does.
///
/// ```
/// use scenery_ui_style::{RadialExtent, pct, radial_gradient};
/// use peniko::Color;
///
/// // radial-gradient(circle closest-side at 25% 50%, white, black)
/// let light = radial_gradient([Color::WHITE, Color::BLACK])
///     .circle()
///     .size(RadialExtent::ClosestSide)
///     .at(pct(25.0), pct(50.0));
/// ```
pub fn radial_gradient(
    stops: impl Into<ColorStops>,
) -> RadialGradient {
    RadialGradient {
        shape: RadialShape::Ellipse(RadialExtent::FarthestCorner),
        at: [MIDDLE; 2],
        stops: stops.into(),
        repeating: false,
    }
}

/// A gradient that goes clockwise round the middle of a box from its top,
/// as CSS's `conic-gradient()`.
///
/// It takes stops as [`linear_gradient`] does, placed at angles or
/// percentages of a turn.
///
/// ```
/// use scenery_ui_style::{conic_gradient, deg, stop};
/// use peniko::Color;
///
/// // repeating-conic-gradient(from 45deg, white 0 90deg, black 0 180deg)
/// let checks = conic_gradient([
///     stop(Color::WHITE).at(deg(0.0)),
///     stop(Color::WHITE).at(deg(90.0)),
///     stop(Color::BLACK).at(deg(90.0)),
///     stop(Color::BLACK).at(deg(180.0)),
/// ])
/// .from(deg(45.0))
/// .repeating();
/// ```
pub fn conic_gradient(stops: impl Into<ColorStops>) -> ConicGradient {
    ConicGradient {
        from: Value::Is(Angle::Deg(0.0)),
        at: [MIDDLE; 2],
        stops: stops.into(),
        repeating: false,
    }
}

impl LinearGradient {
    /// This to a [`Side`] or a [`Corner`].
    pub fn to(self, to: impl Into<Direction>) -> Self {
        Self {
            direction: to.into(),
            ..self
        }
    }

    /// This at `angle`: 0 is up, and more turns it clockwise.
    pub fn angle(self, angle: impl IntoValue<Angle>) -> Self {
        Self {
            direction: Direction::Angle(angle.into_value()),
            ..self
        }
    }

    /// This, starting again past its last stop and before its first:
    /// CSS's `repeating-linear-gradient()`.
    pub fn repeating(self) -> Self {
        Self {
            repeating: true,
            ..self
        }
    }
}

impl RadialGradient {
    /// This in a circle rather than an ellipse.
    pub fn circle(self) -> Self {
        let shape = match self.shape {
            RadialShape::Ellipse(extent) => {
                RadialShape::Circle(extent)
            }
            RadialShape::Radii(..) => {
                RadialShape::Circle(RadialExtent::FarthestCorner)
            }
            circle => circle,
        };
        Self { shape, ..self }
    }

    /// This of another size: how far it reaches, the radius of a circle,
    /// or an ellipse's two, across and down.
    pub fn size(self, size: impl IntoRadialSize) -> Self {
        Self {
            shape: size.resize(self.shape),
            ..self
        }
    }

    /// This with its centre `x` from the box's left and `y` from its top.
    /// Percentages are of the box, and `auto()` is its middle.
    pub fn at(
        self,
        x: impl IntoValue<Extent>,
        y: impl IntoValue<Extent>,
    ) -> Self {
        Self {
            at: [x.into_value(), y.into_value()],
            ..self
        }
    }

    /// This, starting again past its last stop: CSS's
    /// `repeating-radial-gradient()`.
    pub fn repeating(self) -> Self {
        Self {
            repeating: true,
            ..self
        }
    }
}

impl ConicGradient {
    /// This starting at `angle`: 0 is up, and more turns it clockwise.
    pub fn from(self, angle: impl IntoValue<Angle>) -> Self {
        Self {
            from: angle.into_value(),
            ..self
        }
    }

    /// This with its centre `x` from the box's left and `y` from its top.
    /// Percentages are of the box, and `auto()` is its middle.
    pub fn at(
        self,
        x: impl IntoValue<Extent>,
        y: impl IntoValue<Extent>,
    ) -> Self {
        Self {
            at: [x.into_value(), y.into_value()],
            ..self
        }
    }

    /// This, starting again past its last stop: CSS's
    /// `repeating-conic-gradient()`.
    pub fn repeating(self) -> Self {
        Self {
            repeating: true,
            ..self
        }
    }
}

/// Any of CSS's gradients, for a list of different ones.
#[derive(Clone, Debug, PartialEq)]
pub enum Gradient {
    /// In stripes.
    Linear(LinearGradient),
    /// From a point.
    Radial(RadialGradient),
    /// Round a point.
    Conic(ConicGradient),
}

impl From<LinearGradient> for Gradient {
    fn from(gradient: LinearGradient) -> Self {
        Self::Linear(gradient)
    }
}

impl From<RadialGradient> for Gradient {
    fn from(gradient: RadialGradient) -> Self {
        Self::Radial(gradient)
    }
}

impl From<ConicGradient> for Gradient {
    fn from(gradient: ConicGradient) -> Self {
        Self::Conic(gradient)
    }
}

/// The gradients over a box's colour, the first on top: what
/// [`background_image`](super::Styled::background_image) takes. Made from
/// one, or an array or `Vec` of them; empty for CSS's `none`.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradients(Items<Gradient>);

impl Gradients {
    /// These gradients.
    #[must_use]
    pub const fn new(gradients: &'static [Gradient]) -> Self {
        Self(Items::Static(gradients))
    }
}

impl Deref for Gradients {
    type Target = [Gradient];

    fn deref(&self) -> &[Gradient] {
        &self.0
    }
}

impl<G: Into<Gradient>> From<G> for Gradients {
    fn from(gradient: G) -> Self {
        [gradient].into()
    }
}

impl<G: Into<Gradient>> From<Vec<G>> for Gradients {
    fn from(gradients: Vec<G>) -> Self {
        let gradients = gradients.into_iter().map(Into::into);
        Self(Items::Shared(gradients.collect()))
    }
}

impl<G: Into<Gradient>, const N: usize> From<[G; N]> for Gradients {
    fn from(gradients: [G; N]) -> Self {
        Self(Items::Shared(gradients.map(Into::into).into()))
    }
}

impl<G: Into<Gradient>> IntoValue<Gradients> for Vec<G> {
    fn into_value(self) -> Value<Gradients> {
        Value::Is(self.into())
    }
}

impl<G: Into<Gradient>, const N: usize> IntoValue<Gradients>
    for [G; N]
{
    fn into_value(self) -> Value<Gradients> {
        Value::Is(self.into())
    }
}

/// Whether `stops` make a gradient: two colours or more, with any hints
/// each between two.
pub(crate) fn make_a_gradient<C, P>(
    stops: &[ColorStop<C, P>],
) -> bool {
    let is_color = |stop: &ColorStop<C, P>| stop.color.is_some();
    stops.len() >= 2
        && stops.first().is_some_and(is_color)
        && stops.last().is_some_and(is_color)
        && stops.windows(2).all(|two| two.iter().any(is_color))
}

impl Specified for Gradients {
    type Computed = Option<Arc<[BoxGradient]>>;

    /// As in CSS, one that can't be worked out leaves none.
    fn compute(&self, cx: &Context<'_>) -> Self::Computed {
        if self.is_empty() {
            return None;
        }
        self.iter().map(|gradient| gradient.compute(cx)).collect()
    }

    fn from_var(_: &VarValue) -> Option<Self> {
        None
    }
}

impl Gradient {
    /// This as a node has it, unless a variable in it isn't set to what
    /// it must be.
    fn compute(&self, cx: &Context<'_>) -> Option<BoxGradient> {
        let extent = |value: &_| cx.part::<Extent>(value);
        let at = |[x, y]: &[Value<Extent>; 2]| {
            let or_middle = |at| match at {
                Dimension::Auto => Dimension::Percent(0.5),
                at => at,
            };
            Some([extent(x)?, extent(y)?].map(or_middle))
        };
        let radius =
            |value| extent(value).filter(|at| *at != Dimension::Auto);
        let (line, stops, repeating) = match self {
            Self::Linear(LinearGradient {
                direction,
                stops,
                repeating,
            }) => {
                let direction = match direction {
                    Direction::Angle(angle) => {
                        Direction::Angle(cx.part(angle)?)
                    }
                    Direction::Side(side) => Direction::Side(*side),
                    Direction::Corner(corner) => {
                        Direction::Corner(*corner)
                    }
                };
                (Line::Linear(direction), stops, *repeating)
            }
            Self::Radial(RadialGradient {
                shape,
                at: center,
                stops,
                repeating,
            }) => {
                let shape = match shape {
                    RadialShape::Ellipse(extent) => {
                        RadialShape::Ellipse(*extent)
                    }
                    RadialShape::Circle(extent) => {
                        RadialShape::Circle(*extent)
                    }
                    RadialShape::Radius(radius) => {
                        let radius = cx.part(radius)?;
                        RadialShape::Radius(Dimension::Px(radius))
                    }
                    RadialShape::Radii(x, y) => {
                        RadialShape::Radii(radius(x)?, radius(y)?)
                    }
                };
                let at = at(center)?;
                (Line::Radial { shape, at }, stops, *repeating)
            }
            Self::Conic(ConicGradient {
                from,
                at: center,
                stops,
                repeating,
            }) => {
                let from = cx.part(from)?;
                let at = at(center)?;
                (Line::Conic { from, at }, stops, *repeating)
            }
        };
        if !make_a_gradient(stops) {
            return None;
        }
        let is_conic = matches!(line, Line::Conic { .. });
        let stops = stops.iter().map(|stop| {
            let color = match &stop.color {
                Some(color) => Some(cx.part(color)?),
                None => None,
            };
            let at = match cx.part(&stop.at)? {
                Along::Line(Dimension::Auto) if color.is_none() => {
                    return None;
                }
                // CSS's `0` is an angle too, and nothing else that is
                // a length.
                Along::Line(Dimension::Px(0.0)) if is_conic => {
                    Dimension::Percent(0.0)
                }
                Along::Line(
                    Dimension::Px(_) | Dimension::Calc(_),
                ) if is_conic => return None,
                Along::Line(at) => at,
                Along::Turn(part) if is_conic => {
                    Dimension::Percent(part)
                }
                Along::Turn(_) => return None,
            };
            Some(ColorStop { color, at })
        });
        Some(BoxGradient {
            line,
            stops: stops.collect::<Option<_>>()?,
            repeating,
        })
    }
}

/// Where a stop is, worked out.
#[derive(Debug)]
pub(crate) enum Along {
    /// Along a line, or a percentage of a turn.
    Line(Dimension),
    /// This part of a turn.
    Turn(f64),
}

impl Specified for StopPosition {
    type Computed = Along;

    fn compute(&self, cx: &Context<'_>) -> Along {
        match self {
            Self::Auto => Along::Line(Dimension::Auto),
            Self::Length(length) => {
                Along::Line(Dimension::Px(length.compute(cx)))
            }
            Self::Percent(value) => {
                Along::Line(Dimension::Percent(value / 100.0))
            }
            Self::Angle(Angle::Deg(value)) => {
                Along::Turn(value / 360.0)
            }
        }
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        match value {
            VarValue::Angle(angle) => Some(Self::Angle(*angle)),
            value => Length::from_var(value).map(Self::Length),
        }
    }

    fn from_amount(kind: Kind, amount: Amount) -> Option<Along> {
        if kind.is_extent() {
            amount.into_dimension().map(Along::Line)
        } else if kind.unit == Kind::ANGLE.unit {
            Some(Along::Turn(amount.into_degrees() / 360.0))
        } else {
            None
        }
    }
}

/// A gradient over a node's colour: a [`Gradient`] worked out, but for
/// what depends on the size of the box.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxGradient {
    pub(crate) line: Line,
    pub(crate) stops: Arc<[ColorStop<Color, Dimension>]>,
    pub(crate) repeating: bool,
}

/// What the stops of a gradient are along.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Line {
    Linear(Direction<Angle>),
    Radial {
        shape: RadialShape<Dimension, Dimension>,
        at: [Dimension; 2],
    },
    Conic {
        from: Angle,
        at: [Dimension; 2],
    },
}

/// The shortest a repeating gradient may be before it shows as its average
/// colour, as CSS has it for one too fine to draw: in logical pixels.
const SHORTEST: f64 = 1.0 / 16.0;
/// The same of a conic one, in turns.
const SHORTEST_TURN: f64 = 1.0 / 7200.0;

impl BoxGradient {
    /// This in `area`, the box it is placed in: a gradient to paint, and
    /// from its space to the area's.
    #[must_use]
    pub fn place(&self, area: Rect) -> (peniko::Gradient, Affine) {
        let size = area.size();
        let center = |[x, y]: &[Dimension; 2]| {
            let x = resolve(x, size.width);
            let y = resolve(y, size.height);
            (area.origin() + Vec2::new(x, y)).to_vec2()
        };
        match &self.line {
            Line::Linear(direction) => {
                let along = direction.vector(size);
                let length = (size.width * along.x).abs()
                    + (size.height * along.y).abs();
                let start = area.center() - along * (length / 2.0);
                let stops = self.stops_along(length);
                let (gradient, [first, last]) =
                    self.gradient(stops, SHORTEST);
                let ends = peniko::LinearGradientPosition::new(
                    start + along * first,
                    start + along * last,
                );
                (
                    peniko::Gradient {
                        kind: ends.into(),
                        ..gradient
                    },
                    Affine::IDENTITY,
                )
            }
            Line::Radial { shape, at } => {
                let center = center(at);
                let radii = shape
                    .radii(center - area.origin().to_vec2(), size);
                let mut stops = self.stops_along(radii.x);
                // As CSS has it, as if an ellipse without a height were
                // infinitely wide, so all of it is past the last stop.
                if radii.y <= 0.0
                    && radii.x > 0.0
                    && let Some(&(_, last)) = stops.last()
                {
                    stops = vec![(0.0, last)];
                }
                // And without a width, infinitely high.
                let ratio = if radii.x > 0.0 {
                    radii.y / radii.x
                } else if radii.y > 0.0 {
                    1e6
                } else {
                    1.0
                };
                let ratio = if ratio > 0.0 { ratio } else { 1.0 };
                start_at_center(&mut stops, self.repeating);
                let (gradient, [first, last]) =
                    self.gradient(stops, SHORTEST);
                let circles =
                    peniko::RadialGradientPosition::new_two_point(
                        Point::ORIGIN,
                        first as f32,
                        Point::ORIGIN,
                        last as f32,
                    );
                (
                    peniko::Gradient {
                        kind: circles.into(),
                        ..gradient
                    },
                    Affine::translate(center)
                        * Affine::scale_non_uniform(1.0, ratio),
                )
            }
            Line::Conic {
                from: Angle::Deg(from),
                at,
            } => {
                let stops = self.stops_along(1.0);
                let (gradient, ends) =
                    self.gradient(stops, SHORTEST_TURN);
                let [start, end] =
                    ends.map(|turns| (turns * TAU) as f32);
                let turn = peniko::SweepGradientPosition::new(
                    Point::ORIGIN,
                    start,
                    end,
                );
                // A sweep starts at the right.
                let from = (from - 90.0).to_radians();
                (
                    peniko::Gradient {
                        kind: turn.into(),
                        ..gradient
                    },
                    Affine::translate(center(at))
                        * Affine::rotate(from),
                )
            }
        }
    }

    /// Some of what tells it from others, to hash.
    #[doc(hidden)]
    pub fn words(&self) -> impl Iterator<Item = u64> {
        self.stops.iter().flat_map(|stop| {
            let color = stop.color.unwrap_or(Color::TRANSPARENT);
            let [r, g, b, a] =
                color.components.map(|c| u64::from(c.to_bits()));
            [r | g << 32, b | a << 32]
        })
    }

    /// The colours along a line `length` long, each where it is on it in
    /// order: CSS Images 3's "color stop fixup".
    fn stops_along(&self, length: f64) -> Vec<(f64, Color)> {
        let mut places: Vec<_> = self
            .stops
            .iter()
            .map(|stop| stop.at.at(length))
            .collect();
        if let Some(first) = places.first_mut() {
            first.get_or_insert(0.0);
        }
        if let Some(last) = places.last_mut() {
            last.get_or_insert(length);
        }
        let mut least = f64::NEG_INFINITY;
        for place in places.iter_mut().flatten() {
            *place = place.max(least);
            least = *place;
        }
        // Those left go evenly between those beside them.
        let mut before = (0, 0.0);
        for at in 0..places.len() {
            let Some(place) = places[at] else { continue };
            let (from, start) = before;
            let step = (place - start) / (at - from).max(1) as f64;
            for (nth, between) in
                places[from..at].iter_mut().enumerate().skip(1)
            {
                *between = Some(start + step * nth as f64);
            }
            before = (at, place);
        }

        let mut out: Vec<(f64, Color)> =
            Vec::with_capacity(places.len());
        let mut hint = None;
        let places = places.into_iter().flatten();
        for (stop, place) in self.stops.iter().zip(places) {
            let Some(color) = stop.color else {
                hint = Some(place);
                continue;
            };
            if let (Some(hint), Some(&before)) =
                (hint.take(), out.last())
            {
                bend(before, hint, (place, color), &mut out);
            }
            out.push((place, color));
        }
        out
    }

    /// A gradient of `stops`, but for its kind, and where on its line its
    /// ends are. `shortest` is the least it may repeat in.
    fn gradient(
        &self,
        mut stops: Vec<(f64, Color)>,
        shortest: f64,
    ) -> (peniko::Gradient, [f64; 2]) {
        let flat = |color| {
            let gradient = peniko::Gradient::default()
                .with_stops([color, color]);
            (gradient, [0.0, 1.0])
        };
        let (Some(&(first, _)), Some(&(last, end))) =
            (stops.first(), stops.last())
        else {
            return flat(Color::TRANSPARENT);
        };
        let span = last - first;
        if self.repeating {
            if span <= 0.0 {
                return flat(end);
            }
            if span < shortest {
                return flat(average(&stops));
            }
        } else {
            widen(&mut stops, (span / 16.0).max(shortest * 16.0));
        }
        let [(first, _), .., (last, _)] = stops[..] else {
            return flat(end);
        };
        let extend = if self.repeating {
            Extend::Repeat
        } else {
            Extend::Pad
        };
        let mut gradient =
            peniko::Gradient::default().with_extend(extend);
        for (at, color) in stops {
            let offset = ((at - first) / (last - first)) as f32;
            gradient.stops.push((offset, color).into());
        }
        (gradient, [first, last])
    }
}

/// Keeps an edge between two colours in one place at either end of `stops`
/// inside them, `by` from it: past its ends, a gradient has the one colour
/// that is there, and which of two that is depends on what draws it.
fn widen(stops: &mut Vec<(f64, Color)>, by: f64) {
    if let [(first, start), (second, _), ..] = stops[..]
        && first == second
    {
        // Not past the centre of a radial one, which starts after it.
        let by = if first > 0.0 { by.min(first) } else { by };
        stops.insert(0, (first - by, start));
    }
    if let [.., (second, _), (last, end)] = stops[..]
        && second == last
    {
        stops.push((last + by, end));
    }
}

/// `at` in logical pixels, where the whole is `whole` long.
fn resolve(at: &Dimension, whole: f64) -> f64 {
    at.at(whole).unwrap_or(0.0)
}

impl Direction<Angle> {
    /// One unit this way in a box of `size`.
    fn vector(self, size: Size) -> Vec2 {
        // Across the line between the corners beside it.
        let to = |x: f64, y: f64| {
            let across = Vec2::new(x * size.height, y * size.width);
            let length = across.hypot();
            if length > 0.0 {
                across / length
            } else {
                Vec2::new(0.0, y)
            }
        };
        match self {
            Self::Angle(Angle::Deg(value)) => {
                let (sin, cos) = value.to_radians().sin_cos();
                Vec2::new(sin, -cos)
            }
            Self::Side(Side::Top) => Vec2::new(0.0, -1.0),
            Self::Side(Side::Right) => Vec2::new(1.0, 0.0),
            Self::Side(Side::Bottom) => Vec2::new(0.0, 1.0),
            Self::Side(Side::Left) => Vec2::new(-1.0, 0.0),
            Self::Corner(Corner::TopLeft) => to(-1.0, -1.0),
            Self::Corner(Corner::TopRight) => to(1.0, -1.0),
            Self::Corner(Corner::BottomRight) => to(1.0, 1.0),
            Self::Corner(Corner::BottomLeft) => to(-1.0, 1.0),
        }
    }
}

impl RadialShape<Dimension, Dimension> {
    /// Its radii across and down, around `center` in a box of `size`.
    fn radii(&self, center: Vec2, size: Size) -> Vec2 {
        use RadialExtent as E;

        // How far the sides are, across and down.
        let (left, right) =
            (center.x.abs(), (size.width - center.x).abs());
        let (top, bottom) =
            (center.y.abs(), (size.height - center.y).abs());
        let near = Vec2::new(left.min(right), top.min(bottom));
        let far = Vec2::new(left.max(right), top.max(bottom));
        let circle = |radius| Vec2::new(radius, radius);
        match self {
            Self::Circle(E::ClosestSide) => {
                circle(near.x.min(near.y))
            }
            Self::Circle(E::FarthestSide) => circle(far.x.max(far.y)),
            Self::Circle(E::ClosestCorner) => circle(near.hypot()),
            Self::Circle(E::FarthestCorner) => circle(far.hypot()),
            Self::Ellipse(E::ClosestSide) => near,
            Self::Ellipse(E::FarthestSide) => far,
            // As wide for its height as one to the sides, which is then
            // this much smaller.
            Self::Ellipse(E::ClosestCorner) => near * SQRT_2,
            Self::Ellipse(E::FarthestCorner) => far * SQRT_2,
            Self::Radius(radius) => {
                circle(resolve(radius, 0.0).max(0.0))
            }
            Self::Radii(x, y) => Vec2::new(
                resolve(x, size.width).max(0.0),
                resolve(y, size.height).max(0.0),
            ),
        }
    }
}

/// Has `stops` start no nearer than a radial gradient's centre, which
/// nothing is before.
fn start_at_center(stops: &mut Vec<(f64, Color)>, repeating: bool) {
    let (Some(&(first, _)), Some(&(last, end))) =
        (stops.first(), stops.last())
    else {
        return;
    };
    if repeating {
        let span = last - first;
        if first < 0.0 && span > 0.0 {
            let by = (-first / span).ceil() * span;
            for (at, _) in stops.iter_mut() {
                *at += by;
            }
        }
        return;
    }
    match stops.iter().position(|&(at, _)| at > 0.0) {
        None => *stops = vec![(0.0, end)],
        // It starts past the centre.
        Some(0) => {}
        Some(inside) => {
            let (from, a) = stops[inside - 1];
            let (to, b) = stops[inside];
            let part = -from / (to - from);
            stops[inside - 1] = (0.0, mix(a, b, part));
            stops.drain(..inside - 1);
        }
    }
}

/// The colour `part` of the way from `a` to `b`, as gradients mix them.
fn mix(a: Color, b: Color, part: f64) -> Color {
    a.premultiply()
        .lerp_rect(b.premultiply(), part as f32)
        .un_premultiply()
}

/// Adds the stops that go from `before` to `after` along a curve that is
/// halfway at `hint`, as CSS's color hints say. A few straight steps are
/// close enough, more of them where it bends more.
fn bend(
    (from, a): (f64, Color),
    hint: f64,
    (to, b): (f64, Color),
    out: &mut Vec<(f64, Color)>,
) {
    if hint <= from {
        out.push((from, b));
        return;
    }
    if hint >= to {
        out.push((to, a));
        return;
    }
    let middle = (hint - from) / (to - from);
    let power = 0.5_f64.ln() / middle.ln();
    if (power - 1.0).abs() < 1e-6 {
        return;
    }
    let (left, right) = (hint - from, to - hint);
    let fine = |start: f64, length: f64, first: u32| {
        (first..first + 7)
            .map(move |nth| start + length * f64::from(nth) / 13.0)
    };
    let coarse = |start: f64, length: f64| {
        [1.0, 2.0].map(|nth| start + length * nth / 3.0)
    };
    let mut add = |at: f64| {
        let part = ((at - from) / (to - from)).powf(power);
        out.push((at, mix(a, b, part)));
    };
    if left > right {
        fine(from, left, 7).for_each(&mut add);
        coarse(hint, right).into_iter().for_each(&mut add);
    } else {
        coarse(from, left).into_iter().for_each(&mut add);
        fine(hint, right, 0).for_each(&mut add);
    }
}

/// The average colour of `stops` over their length.
fn average(stops: &[(f64, Color)]) -> Color {
    let (Some(first), Some(last)) = (stops.first(), stops.last())
    else {
        return Color::TRANSPARENT;
    };
    let span = last.0 - first.0;
    let mut sum = [0.0_f32; 4];
    for two in stops.windows(2) {
        let share = ((two[1].0 - two[0].0) / span) as f32;
        let [a, b] =
            [two[0], two[1]].map(|(_, c)| c.premultiply().components);
        for (sum, (a, b)) in sum.iter_mut().zip(a.into_iter().zip(b))
        {
            *sum += (a + b) / 2.0 * share;
        }
    }
    peniko::color::PremulColor::new(sum).un_premultiply()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{deg, pct, px};

    const RED: Color = Color::from_rgb8(255, 0, 0);
    const BLUE: Color = Color::from_rgb8(0, 0, 255);
    const BOX: Rect = Rect::new(10.0, 20.0, 210.0, 120.0);

    fn computed(
        gradient: impl Into<Gradient>,
    ) -> Option<BoxGradient> {
        let vars = crate::resolve::Vars::default();
        gradient.into().compute(&Context {
            font_size: 10.0,
            color: Color::BLACK,
            vars: &vars,
            uses: crate::uses::Noted::new(),
            calculated: false.into(),
        })
    }

    /// The colour of `gradient` at `(x, y)` from its box's top-left, as
    /// its definition has it.
    fn color(
        gradient: impl Into<Gradient>,
        x: f64,
        y: f64,
    ) -> [u8; 4] {
        let (gradient, transform) =
            computed(gradient).expect("a gradient").place(BOX);
        let at = BOX.origin() + Vec2::new(x, y);
        let at = transform.inverse() * at;
        let t = match gradient.kind {
            peniko::GradientKind::Linear(line) => {
                let along = line.end - line.start;
                (at - line.start).dot(along) / along.hypot2()
            }
            peniko::GradientKind::Radial(circles) => {
                let first = f64::from(circles.start_radius);
                let last = f64::from(circles.end_radius);
                (at.to_vec2().hypot() - first) / (last - first)
            }
            peniko::GradientKind::Sweep(turn) => {
                let first = f64::from(turn.start_angle);
                let last = f64::from(turn.end_angle);
                let angle = at.to_vec2().atan2().rem_euclid(TAU);
                (angle - first) / (last - first)
            }
        };
        let t = match gradient.extend {
            Extend::Repeat => t.rem_euclid(1.0),
            _ => t.clamp(0.0, 1.0),
        };
        let stop = |at: usize| {
            let stop = &gradient.stops[at];
            let color =
                stop.color.to_alpha_color::<peniko::color::Srgb>();
            (f64::from(stop.offset), color)
        };
        if gradient.extend == Extend::Pad {
            let last = gradient.stops.len() - 1;
            for (end, beside) in [(0, 1), (last, last - 1)] {
                assert!(
                    stop(end).0 != stop(beside).0
                        || stop(end).1 == stop(beside).1,
                    "an edge at an end is drawn as either colour"
                );
            }
        }
        let after = (0..gradient.stops.len())
            .find(|&at| stop(at).0 > t)
            .unwrap_or(gradient.stops.len() - 1);
        let (a, b) = (stop(after.max(1) - 1), stop(after));
        let part = if b.0 > a.0 {
            (t - a.0) / (b.0 - a.0)
        } else {
            1.0
        };
        mix(a.1, b.1, part.min(1.0)).to_rgba8().to_u8_array()
    }

    /// How blue each of `at` is, of 255, red being the rest.
    fn blue(
        gradient: impl Into<Gradient> + Clone,
        at: &[(f64, f64)],
    ) -> Vec<u8> {
        at.iter()
            .map(|&(x, y)| color(gradient.clone(), x, y)[2])
            .collect()
    }

    #[test]
    fn a_linear_gradient_goes_from_side_to_side() {
        let two = || linear_gradient([RED, BLUE]);
        for gradient in [two(), two().angle(deg(180.0))] {
            let down = [(50.0, 0.0), (9.0, 50.0), (0.0, 100.0)];
            assert_eq!(blue(gradient, &down), [0, 128, 255]);
        }
        for gradient in
            [two().to(Side::Left), two().angle(deg(-90.0))]
        {
            let left = [(200.0, 5.0), (100.0, 50.0), (0.0, 9.0)];
            assert_eq!(blue(gradient, &left), [0, 128, 255]);
        }
    }

    #[test]
    fn a_gradient_to_a_corner_is_halfway_at_those_beside_it() {
        let to = linear_gradient([RED, BLUE]).to(Corner::TopRight);
        let corners =
            [(0.0, 100.0), (0.0, 0.0), (200.0, 100.0), (200.0, 0.0)];
        assert_eq!(blue(to, &corners), [0, 128, 128, 255]);
        // An angle isn't: its line is as long as reaches the corners.
        let angle = linear_gradient([RED, BLUE]).angle(deg(45.0));
        let along = blue(angle, &corners);
        assert_eq!(along, [0, 85, 170, 255]);
    }

    #[test]
    fn stops_are_put_in_order_and_spread_evenly() {
        // red 0, 25%, 50%; blue no earlier than the one before it.
        let gradient = linear_gradient((
            RED,
            RED,
            stop(RED).at(px(50.0)),
            stop(BLUE).at(pct(20.0)),
            BLUE,
        ));
        let gradient = computed(gradient).unwrap();
        let places: Vec<_> = gradient
            .stops_along(100.0)
            .iter()
            .map(|(at, _)| *at)
            .collect();
        assert_eq!(places, [0.0, 25.0, 50.0, 50.0, 100.0]);
    }

    #[test]
    fn stops_reach_past_the_ends() {
        let gradient = linear_gradient([
            stop(RED).at(px(-50.0)),
            stop(BLUE).at(pct(150.0)),
        ]);
        let down = [(0.0, 0.0), (0.0, 50.0), (0.0, 100.0)];
        assert_eq!(blue(gradient, &down), [64, 128, 191]);
        // From before a radial one's centre too, which has no before.
        let gradient = radial_gradient([
            stop(RED).at(px(-50.0)),
            stop(BLUE).at(px(50.0)),
        ])
        .circle();
        let right = [(100.0, 50.0), (125.0, 50.0), (150.0, 50.0)];
        assert_eq!(blue(gradient, &right), [128, 191, 255]);
    }

    #[test]
    fn stops_in_one_place_are_an_edge() {
        let edge = |repeating| {
            let mut gradient = linear_gradient([
                stop(RED).at(px(40.0)),
                stop(BLUE).at(px(40.0)),
            ]);
            gradient.repeating = repeating;
            gradient
        };
        let down = [(0.0, 39.0), (0.0, 41.0)];
        assert_eq!(blue(edge(false), &down), [0, 255]);
        // Repeating, it is all its last colour.
        assert_eq!(blue(edge(true), &down), [255, 255]);
    }

    #[test]
    fn a_repeating_gradient_starts_again_both_ways() {
        let gradient = linear_gradient([
            stop(RED).at(px(40.0)),
            stop(BLUE).at(px(60.0)),
        ])
        .repeating();
        let down = [(0.0, 5.0), (0.0, 45.0), (0.0, 65.0)];
        assert_eq!(blue(gradient, &down), [64, 64, 64]);
        let gradient = radial_gradient([
            stop(RED).at(px(-10.0)),
            stop(BLUE).at(px(10.0)),
        ])
        .circle()
        .repeating();
        let right = [(100.0, 50.0), (105.0, 50.0), (115.0, 50.0)];
        assert_eq!(blue(gradient, &right), [128, 191, 64]);
        // Finer than can be drawn, it is its average.
        let gradient = linear_gradient([
            stop(RED).at(px(0.0)),
            stop(BLUE).at(px(0.01)),
        ])
        .repeating();
        assert_eq!(blue(gradient, &[(0.0, 7.0)]), [128]);
    }

    #[test]
    fn a_hint_is_halfway() {
        for (hint, at) in [(20.0, 20.0), (70.0, 70.0), (50.0, 50.0)] {
            let gradient = linear_gradient((RED, pct(hint), BLUE));
            let half = blue(gradient.clone(), &[(0.0, at)])[0];
            assert!(half.abs_diff(128) <= 1, "{hint}: {half}");
            let ends = [(0.0, 0.0), (0.0, 100.0)];
            assert_eq!(blue(gradient, &ends), [0, 255]);
        }
        // At a stop, it is an edge there.
        let gradient = linear_gradient((RED, pct(0.0), BLUE));
        assert_eq!(blue(gradient, &[(0.0, 1.0)]), [255]);
        let gradient = linear_gradient((RED, pct(100.0), BLUE));
        assert_eq!(blue(gradient, &[(0.0, 99.0)]), [0]);
    }

    #[test]
    fn a_radial_gradient_reaches_what_its_size_says() {
        use RadialExtent as E;
        let at = |gradient: RadialGradient| {
            gradient.at(px(50.0), px(20.0))
        };
        let two = || at(radial_gradient([RED, BLUE]));
        // Where each is only just all blue, right of and below it.
        for (gradient, right, below) in [
            (two(), 150.0 * SQRT_2, 80.0 * SQRT_2),
            (two().size(E::FarthestSide), 150.0, 80.0),
            (two().size(E::ClosestSide), 50.0, 20.0),
            (
                two().size(E::ClosestCorner),
                50.0 * SQRT_2,
                20.0 * SQRT_2,
            ),
            (two().circle(), 170.0, 170.0),
            (two().circle().size(E::FarthestSide), 150.0, 150.0),
            (two().size(E::ClosestSide).circle(), 20.0, 20.0),
            (two().size(px(30.0)), 30.0, 30.0),
            (two().size((pct(10.0), px(5.0))), 20.0, 5.0),
        ] {
            let edge = [
                (50.0, 20.0),
                (50.0 + right / 2.0, 20.0),
                (50.0 + right - 0.1, 20.0),
                (50.0, 20.0 + below / 2.0),
            ];
            let [center, half, end, down] =
                blue(gradient.clone(), &edge)[..]
            else {
                panic!("four colours");
            };
            assert_eq!([center, half, down], [0, 128, 128]);
            assert!(
                (250..=255).contains(&end),
                "{gradient:?}: {end}"
            );
        }
    }

    #[test]
    fn a_radial_gradient_of_no_size_is_its_last_colour() {
        let two = || radial_gradient([RED, BLUE]);
        let beside = [(101.0, 50.0), (100.0, 51.0)];
        for gradient in [
            two().size(px(0.0)),
            two().size((px(20.0), px(0.0))),
            two().size((px(0.0), px(0.0))),
        ] {
            assert_eq!(blue(gradient, &beside), [255, 255]);
        }
        // Without a width, its lengths are still across.
        let across = radial_gradient([
            stop(RED).at(px(0.0)),
            stop(BLUE).at(px(10.0)),
        ])
        .size((px(0.0), px(9.0)));
        let at = [(105.0, 50.0), (95.0, 0.0), (120.0, 90.0)];
        assert_eq!(blue(across, &at), [128, 128, 255]);
    }

    #[test]
    fn a_conic_gradient_goes_clockwise_from_the_top() {
        let around = [(100.1, 0.0), (200.0, 50.0), (100.0, 100.0)];
        let colors = blue(conic_gradient([RED, BLUE]), &around);
        assert_eq!(colors, [0, 64, 128]);
        let turned = conic_gradient([RED, BLUE]).from(deg(90.0));
        assert_eq!(blue(turned, &around), [191, 0, 64]);
        let checks = conic_gradient([
            stop(RED).at(deg(0.0)),
            stop(RED).at(pct(25.0)),
            stop(BLUE).at(deg(90.0)),
            stop(BLUE).at(deg(180.0)),
        ])
        .repeating();
        let quarters = [
            (150.0, 10.0),
            (150.0, 90.0),
            (50.0, 90.0),
            (50.0, 10.0),
        ];
        assert_eq!(blue(checks, &quarters), [0, 255, 0, 255]);
    }

    #[test]
    fn what_isnt_a_gradient_in_css_is_none() {
        for gradient in [
            Gradient::from(linear_gradient([RED])),
            linear_gradient((pct(20.0), RED, BLUE)).into(),
            linear_gradient((RED, pct(20.0), pct(30.0), BLUE)).into(),
            linear_gradient([RED, BLUE])
                .angle(crate::var("a"))
                .into(),
            linear_gradient((RED, stop(BLUE).at(deg(20.0)))).into(),
            conic_gradient((RED, stop(BLUE).at(px(20.0)))).into(),
        ] {
            assert_eq!(
                computed(gradient.clone()),
                None,
                "{gradient:?}"
            );
        }
    }
}
