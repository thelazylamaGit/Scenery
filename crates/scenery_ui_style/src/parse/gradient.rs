//! Reading CSS's gradients, alone and in `background`, and writing them
//! as Rust.

use cssparser::{Parser, Token};

use super::calc::{from_end, is_math};
use super::value::{Css, Parsed, is_var, keyword, part, put};
use super::{Failure, fail};
use crate::calc::{CalcUnit, Kind};
use crate::gradient::make_a_gradient;
use crate::property::Declaration;
use crate::{
    Angle, ColorStop, ColorStops, ColorValue, ConicGradient, Corner,
    Direction, Extent, Gradient, Gradients, Keyword, LinearGradient,
    RadialExtent, RadialGradient, RadialShape, Side, StopPosition,
    Value,
};

impl Css for Gradients {
    const HOLDS_VARS: bool = true;

    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if input
            .try_parse(|i| i.expect_ident_matching("none"))
            .is_ok()
        {
            return Ok(Self::new(&[]));
        }
        Ok(input.parse_comma_separated(Gradient::parse)?.into())
    }

    fn write(&self, out: &mut String) {
        write_static("Gradient", self, Css::write, out);
        out.push_str("Gradients::new(&ITEMS) }");
    }
}

/// Writes the start of a block that holds `items` in a static of their
/// own, `ITEMS`: they have destructors, so that a borrow of them written
/// in place wouldn't last.
pub(super) fn write_static<T>(
    ty: &str,
    items: &[T],
    write: impl Fn(&T, &mut String),
    out: &mut String,
) {
    let count = items.len();
    put!(out, "{{ static ITEMS: [{ty}; {count}] = [");
    for item in items {
        write(item, out);
        out.push(',');
    }
    out.push_str("]; ");
}

/// `background`: gradients, the first on top, and the colour under them.
pub(super) fn background<'i>(
    input: &mut Parser<'i, '_>,
    out: &mut Vec<Declaration>,
) -> Parsed<'i, ()> {
    let (mut color, mut gradients) = (None, Vec::new());
    if let Some(keyword) = keyword(input) {
        out.extend([
            Declaration::BackgroundColor(Value::Keyword(keyword)),
            Declaration::BackgroundImage(Value::Keyword(keyword)),
            Declaration::BackgroundClip(Value::Keyword(keyword)),
        ]);
        return Ok(());
    }
    input.parse_comma_separated(|input| {
        if color.is_some() {
            return Err(fail(
                input,
                "`background` takes its colour last, as \
                 `linear-gradient(..), red`",
            ));
        }
        let mut image = false;
        loop {
            if is_image(input) && !image {
                gradients.push(Gradient::parse(input)?);
                image = true;
            } else if !image
                && input
                    .try_parse(|i| i.expect_ident_matching("none"))
                    .is_ok()
            {
                image = true;
            } else if color.is_none() {
                color = Some(part::<ColorValue>(input)?);
            } else {
                return Err(fail(
                    input,
                    "`background` takes gradients and one colour",
                ));
            }
            if input.is_exhausted() {
                return Ok(());
            }
        }
    })?;
    // What it doesn't say goes back to what it is unless set.
    out.extend([
        Declaration::BackgroundColor(
            color.unwrap_or(Value::Keyword(Keyword::Initial)),
        ),
        Declaration::BackgroundImage(if gradients.is_empty() {
            Value::Keyword(Keyword::Initial)
        } else {
            Value::Is(gradients.into())
        }),
        Declaration::BackgroundClip(Value::Keyword(Keyword::Initial)),
    ]);
    Ok(())
}

/// Whether a gradient is next, or an image, which reading one refuses.
fn is_image(input: &mut Parser<'_, '_>) -> bool {
    starts(input, |token| match token {
        Token::Function(name) => {
            let name = name.to_ascii_lowercase();
            name.ends_with("-gradient") || name == "url"
        }
        Token::UnquotedUrl(_) => true,
        _ => false,
    })
}

impl Css for Gradient {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        let name = match input.next()?.clone() {
            Token::Function(name) => name.to_ascii_lowercase(),
            Token::UnquotedUrl(_) => String::from("url"),
            token => return Err(at.new_unexpected_token_error(token)),
        };
        let (kind, repeating) = match name.strip_prefix("repeating-")
        {
            Some(kind) => (kind, true),
            None => (name.as_str(), false),
        };
        match kind {
            "linear-gradient" => input.parse_nested_block(|input| {
                linear(input, repeating).map(Self::Linear)
            }),
            "radial-gradient" => input.parse_nested_block(|input| {
                radial(input, repeating).map(Self::Radial)
            }),
            "conic-gradient" => input.parse_nested_block(|input| {
                conic(input, repeating).map(Self::Conic)
            }),
            _ => Err(at.new_custom_error(format!(
                "`{name}()` isn't supported here; it takes \
                 `linear-gradient()`, `radial-gradient()`, \
                 `conic-gradient()` and their `repeating-` forms"
            ))),
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Linear(LinearGradient {
                direction,
                stops,
                repeating,
            }) => {
                out.push_str("Gradient::Linear(LinearGradient { ");
                out.push_str("direction: Direction::");
                match direction {
                    Direction::Angle(angle) => {
                        out.push_str("Angle(");
                        angle.write(out);
                        out.push(')');
                    }
                    Direction::Side(side) => {
                        put!(out, "Side(Side::{side:?})");
                    }
                    Direction::Corner(corner) => {
                        put!(out, "Corner(Corner::{corner:?})");
                    }
                }
                write_stops(stops, *repeating, out);
            }
            Self::Radial(RadialGradient {
                shape,
                at,
                stops,
                repeating,
            }) => {
                out.push_str("Gradient::Radial(RadialGradient { ");
                out.push_str("shape: RadialShape::");
                match shape {
                    RadialShape::Ellipse(extent) => {
                        put!(out, "Ellipse(RadialExtent::{extent:?}");
                    }
                    RadialShape::Circle(extent) => {
                        put!(out, "Circle(RadialExtent::{extent:?}");
                    }
                    RadialShape::Radius(radius) => {
                        out.push_str("Radius(");
                        radius.write(out);
                    }
                    RadialShape::Radii(x, y) => {
                        out.push_str("Radii(");
                        x.write(out);
                        out.push_str(", ");
                        y.write(out);
                    }
                }
                out.push(')');
                write_center(at, out);
                write_stops(stops, *repeating, out);
            }
            Self::Conic(ConicGradient {
                from,
                at,
                stops,
                repeating,
            }) => {
                out.push_str("Gradient::Conic(ConicGradient { ");
                out.push_str("from: ");
                from.write(out);
                write_center(at, out);
                write_stops(stops, *repeating, out);
            }
        }
    }
}

fn write_center([x, y]: &[Value<Extent>; 2], out: &mut String) {
    out.push_str(", at: [");
    x.write(out);
    out.push_str(", ");
    y.write(out);
    out.push(']');
}

/// Writes a gradient's last fields.
fn write_stops(
    stops: &ColorStops,
    repeating: bool,
    out: &mut String,
) {
    out.push_str(", stops: ");
    write_static("ColorStop", stops, write_stop, out);
    put!(
        out,
        "ColorStops::new(&ITEMS) }}, repeating: {repeating} }})"
    );
}

fn write_stop(stop: &ColorStop, out: &mut String) {
    out.push_str("ColorStop { color: ");
    match &stop.color {
        Some(color) => {
            out.push_str("Some(");
            color.write(out);
            out.push(')');
        }
        None => out.push_str("None"),
    }
    out.push_str(", at: ");
    stop.at.write(out);
    out.push_str(" }");
}

/// What of `linear-gradient()` is in its parentheses.
fn linear<'i>(
    input: &mut Parser<'i, '_>,
    repeating: bool,
) -> Parsed<'i, LinearGradient> {
    let says = starts(input, |token| match token {
        Token::Ident(word) => word.eq_ignore_ascii_case("to"),
        Token::Dimension { .. } | Token::Number { .. } => true,
        // A line starts with a colour, so it is an angle.
        token => is_math(token),
    });
    let direction = if says {
        let direction = direction(input)?;
        input.expect_comma()?;
        direction
    } else {
        Direction::Side(Side::Bottom)
    };
    Ok(LinearGradient {
        direction,
        stops: stops(input, Along::Line)?,
        repeating,
    })
}

/// An angle, or `to` a side or a corner.
fn direction<'i>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, Direction> {
    if input.try_parse(|i| i.expect_ident_matching("to")).is_err() {
        return Ok(Direction::Angle(part(input)?));
    }
    let mut across = None;
    let mut down = None;
    while let Ok(word) = input.try_parse(Parser::expect_ident_cloned)
    {
        match word.to_ascii_lowercase().as_str() {
            "left" if across.is_none() => across = Some(Side::Left),
            "right" if across.is_none() => across = Some(Side::Right),
            "top" if down.is_none() => down = Some(Side::Top),
            "bottom" if down.is_none() => down = Some(Side::Bottom),
            _ => {
                across = None;
                down = None;
                break;
            }
        }
    }
    match (down, across) {
        (Some(side), None) | (None, Some(side)) => {
            Ok(Direction::Side(side))
        }
        (Some(Side::Top), Some(Side::Left)) => {
            Ok(Direction::Corner(Corner::TopLeft))
        }
        (Some(Side::Top), Some(_)) => {
            Ok(Direction::Corner(Corner::TopRight))
        }
        (Some(_), Some(Side::Left)) => {
            Ok(Direction::Corner(Corner::BottomLeft))
        }
        (Some(_), Some(_)) => {
            Ok(Direction::Corner(Corner::BottomRight))
        }
        (None, None) => Err(fail(
            input,
            "a gradient goes `to` a side or a corner, as \
             `to right` or `to top left`",
        )),
    }
}

/// What of `radial-gradient()` is in its parentheses.
fn radial<'i>(
    input: &mut Parser<'i, '_>,
    repeating: bool,
) -> Parsed<'i, RadialGradient> {
    let mut shape =
        RadialShape::Ellipse(RadialExtent::FarthestCorner);
    let mut at = [MIDDLE; 2];
    let says = starts(input, |token| match token {
        Token::Ident(word) => {
            let word = word.to_ascii_lowercase();
            extent(&word).is_some()
                || matches!(&*word, "circle" | "ellipse" | "at")
        }
        Token::Dimension { .. }
        | Token::Number { .. }
        | Token::Percentage { .. } => true,
        token => is_math(token),
    });
    if says {
        shape = radial_shape(input)?;
        at = center(input)?;
        input.expect_comma()?;
    }
    Ok(RadialGradient {
        shape,
        at,
        stops: stops(input, Along::Line)?,
        repeating,
    })
}

const MIDDLE: Value<Extent> = Value::Is(Extent::Percent(50.0));

/// `circle` or `ellipse` and a size, either of which may be left out.
fn radial_shape<'i>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, RadialShape> {
    let mut circle = None;
    let mut reach = None;
    let mut radii = Vec::new();
    while !input.is_exhausted() && !starts(input, ends_shape) {
        let start = input.state();
        if let Ok(word) = input.try_parse(Parser::expect_ident_cloned)
        {
            let word = word.to_ascii_lowercase();
            match (&*word, extent(&word)) {
                ("circle", _) if circle.is_none() => {
                    circle = Some(true);
                }
                ("ellipse", _) if circle.is_none() => {
                    circle = Some(false);
                }
                (_, Some(extent)) if reach.is_none() => {
                    reach = Some(extent);
                }
                _ => {
                    input.reset(&start);
                    return Err(bad_shape(input));
                }
            }
        } else {
            let radius = part::<Extent>(input)?;
            if radius.is_negative() {
                return Err(fail(
                    input,
                    "a radius can't be negative",
                ));
            }
            radii.push(radius);
        }
    }
    let mut radii = radii.into_iter();
    match (reach, radii.next(), radii.next(), radii.next()) {
        (reach, None, ..) => {
            let reach = reach.unwrap_or(RadialExtent::FarthestCorner);
            Ok(if circle == Some(true) {
                RadialShape::Circle(reach)
            } else {
                RadialShape::Ellipse(reach)
            })
        }
        (None, Some(radius), None, _) if circle != Some(false) => {
            let radius = match radius {
                Value::Is(Extent::Length(radius)) => {
                    Value::Is(radius)
                }
                Value::Calc(calc)
                    if calc.kind().is_ok_and(|kind| {
                        kind.is_none_or(|kind| kind == Kind::LENGTH)
                    }) =>
                {
                    Value::Calc(calc)
                }
                Value::Var(var, None) => Value::Var(var, None),
                Value::Var(var, Some(Extent::Length(or))) => {
                    Value::Var(var, Some(or))
                }
                _ => return Err(bad_shape(input)),
            };
            Ok(RadialShape::Radius(radius))
        }
        (None, Some(x), Some(y), None) if circle != Some(true) => {
            Ok(RadialShape::Radii(x, y))
        }
        _ => Err(bad_shape(input)),
    }
}

fn bad_shape<'i>(input: &Parser<'i, '_>) -> Failure<'i> {
    fail(
        input,
        "a radial gradient takes `circle` or `ellipse` and a size: one \
         length for a circle, two lengths or percentages for an ellipse, \
         or `closest-side`, `farthest-side`, `closest-corner` or \
         `farthest-corner`",
    )
}

/// Whether what is next isn't of a radial gradient's shape and size.
fn ends_shape(token: &Token<'_>) -> bool {
    match token {
        Token::Comma => true,
        Token::Ident(word) => word.eq_ignore_ascii_case("at"),
        _ => false,
    }
}

fn extent(word: &str) -> Option<RadialExtent> {
    Some(match word {
        "closest-side" => RadialExtent::ClosestSide,
        "farthest-side" => RadialExtent::FarthestSide,
        "closest-corner" => RadialExtent::ClosestCorner,
        "farthest-corner" => RadialExtent::FarthestCorner,
        _ => return None,
    })
}

/// What of `conic-gradient()` is in its parentheses.
fn conic<'i>(
    input: &mut Parser<'i, '_>,
    repeating: bool,
) -> Parsed<'i, ConicGradient> {
    let from = if input
        .try_parse(|i| i.expect_ident_matching("from"))
        .is_ok()
    {
        Some(part(input)?)
    } else {
        None
    };
    let has_center = starts(input, ends_shape);
    let at = center(input)?;
    if from.is_some() || has_center {
        input.expect_comma()?;
    }
    Ok(ConicGradient {
        from: from.unwrap_or(Value::Is(Angle::Deg(0.0))),
        at,
        stops: stops(input, Along::Turn)?,
        repeating,
    })
}

/// `at` a position, or the middle if there is no `at`.
///
/// CSS's `<position>`: one or two of `left`, `10%` and the like, or each
/// side with how far it is from that, as `right 10px top 5px`.
fn center<'i>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, [Value<Extent>; 2]> {
    if input.try_parse(|i| i.expect_ident_matching("at")).is_err() {
        return Ok([MIDDLE; 2]);
    }
    let mut parts = vec![place(input)?];
    while !input.is_exhausted()
        && !starts(input, |token| *token == Token::Comma)
    {
        parts.push(place(input)?);
    }
    let count = parts.len();
    let mut parts = parts.into_iter();
    let mut next = || parts.next().unwrap_or(Place::Center);
    let place = match (count, [next(), next(), next(), next()]) {
        (1, [Place::Side(side), ..]) if !side.is_across() => {
            Some([MIDDLE, side.start()])
        }
        (1, [x, ..]) => x.along(true).map(|x| [x, MIDDLE]),
        // Across, then down; words alone may be the other way.
        (2, [first, second, ..]) => {
            let is_word =
                |place: &Place| !matches!(place, Place::Offset(_));
            let words = is_word(&first) && is_word(&second);
            let turned = words
                && (first.along(true).is_none()
                    || second.along(false).is_none());
            let (x, y) = if turned {
                (second, first)
            } else {
                (first, second)
            };
            x.along(true).zip(y.along(false)).map(<[_; 2]>::from)
        }
        (
            4,
            [
                Place::Side(a),
                Place::Offset(from_a),
                Place::Side(b),
                Place::Offset(from_b),
            ],
        ) if a.is_across() != b.is_across() => {
            let places = a.offset(from_a).zip(b.offset(from_b));
            places.map(|(from_a, from_b)| {
                if a.is_across() {
                    [from_a, from_b]
                } else {
                    [from_b, from_a]
                }
            })
        }
        _ => None,
    };
    place.ok_or_else(|| {
        fail(
            input,
            "a position is across, then down, as `left 20px`; words \
             alone may be the other way, and each side may have how far \
             it is from that, as `right 10px top 5px`",
        )
    })
}

/// One part of a position.
enum Place {
    /// `left`, `right`, `top` or `bottom`.
    Side(Side),
    /// `center`.
    Center,
    /// A length or percentage.
    Offset(Value<Extent>),
}

impl Place {
    /// This as how far it is across a box, or down it; `None` if it is a
    /// side of the other.
    fn along(&self, across: bool) -> Option<Value<Extent>> {
        match self {
            Self::Side(side) => {
                (side.is_across() == across).then(|| side.start())
            }
            Self::Center => Some(MIDDLE),
            Self::Offset(value) => Some(value.clone()),
        }
    }
}

impl Side {
    fn is_across(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// How far it is from the left or the top.
    fn start(self) -> Value<Extent> {
        Value::Is(Extent::Percent(match self {
            Self::Left | Self::Top => 0.0,
            Self::Right | Self::Bottom => 100.0,
        }))
    }

    /// How far what is `by` from it is from the left or the top.
    fn offset(self, by: Value<Extent>) -> Option<Value<Extent>> {
        match self {
            Self::Left | Self::Top => Some(by),
            Self::Right | Self::Bottom => from_end(by),
        }
    }
}

fn place<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Place> {
    if let Ok(word) = input.try_parse(Parser::expect_ident_cloned) {
        return match word.to_ascii_lowercase().as_str() {
            "left" => Ok(Place::Side(Side::Left)),
            "right" => Ok(Place::Side(Side::Right)),
            "top" => Ok(Place::Side(Side::Top)),
            "bottom" => Ok(Place::Side(Side::Bottom)),
            "center" => Ok(Place::Center),
            _ => Err(fail(
                input,
                format!(
                    "`{word}` isn't a position; it takes `left`, \
                     `right`, `top`, `bottom`, `center`, lengths and \
                     percentages"
                ),
            )),
        };
    }
    part(input).map(Place::Offset)
}

/// What stops are along.
#[derive(Clone, Copy)]
enum Along {
    Line,
    Turn,
}

impl Along {
    /// Whether a place in `unit` is along it, or a percentage if there is
    /// none.
    fn takes(self, unit: Option<CalcUnit>) -> bool {
        match self {
            Self::Line => unit != Some(CalcUnit::Deg),
            Self::Turn => unit != Some(CalcUnit::Px),
        }
    }

    /// Whether `token` starts a place along it.
    fn is_place(self, token: &Token<'_>) -> bool {
        matches!(
            token,
            Token::Percentage { .. }
                | Token::Dimension { .. }
                | Token::Number { .. }
        ) || is_math(token)
    }

    /// Reads a place along it.
    fn place<'i>(
        self,
        input: &mut Parser<'i, '_>,
    ) -> Parsed<'i, Value<StopPosition>> {
        if is_var(input) || starts(input, is_math) {
            let place = part(input)?;
            let fits = match &place {
                Value::Calc(calc) => match calc.kind() {
                    Ok(Some(kind)) => self.takes(kind.unit),
                    _ => true,
                },
                Value::Is(StopPosition::Length(_)) => {
                    self.takes(Some(CalcUnit::Px))
                }
                Value::Is(StopPosition::Angle(_)) => {
                    self.takes(Some(CalcUnit::Deg))
                }
                _ => true,
            };
            return if fits {
                Ok(place)
            } else {
                Err(fail(
                    input,
                    "a stop is at a length along a line, and at an \
                     angle in a conic gradient",
                ))
            };
        }
        Ok(Value::Is(match self {
            Self::Line => Extent::parse(input)?.into(),
            Self::Turn => turn(input)?,
        }))
    }
}

/// An angle, or a percentage of a turn.
fn turn<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, StopPosition> {
    if starts(input, |t| matches!(t, Token::Percentage { .. })) {
        return Extent::parse(input).map(Into::into);
    }
    Angle::parse(input).map(StopPosition::Angle)
}

/// Colours, each with up to two places, and hints between them.
fn stops<'i>(
    input: &mut Parser<'i, '_>,
    along: Along,
) -> Parsed<'i, ColorStops> {
    if starts(
        input,
        |token| matches!(token, Token::Ident(w) if w.eq_ignore_ascii_case("in")),
    ) {
        return Err(fail(
            input,
            "gradients are mixed in sRGB; `in` another colour space \
             isn't supported",
        ));
    }
    let mut stops = Vec::new();
    input.parse_comma_separated(|input| {
        if starts(input, |token| along.is_place(token)) {
            let at = along.place(input)?;
            stops.push(ColorStop { color: None, at });
            return Ok(());
        }
        let color = part::<ColorValue>(input)?;
        let mut push = |at| {
            let color = Some(color.clone());
            stops.push(ColorStop { color, at });
        };
        if input.is_exhausted() {
            push(Value::Is(StopPosition::Auto));
            return Ok(());
        }
        push(along.place(input)?);
        if !input.is_exhausted() {
            push(along.place(input)?);
        }
        Ok(())
    })?;
    if !make_a_gradient(&stops) {
        return Err(fail(
            input,
            "a gradient takes two colours or more, and each hint goes \
             between two",
        ));
    }
    Ok(stops.into())
}

/// Whether what is next is as `is` says.
fn starts(
    input: &mut Parser<'_, '_>,
    is: impl Fn(&Token<'_>) -> bool,
) -> bool {
    let start = input.state();
    let found = input.next().is_ok_and(is);
    input.reset(&start);
    found
}

impl Css for StopPosition {
    /// Of either kind: where one goes says which it must be.
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        match input.try_parse(turn) {
            // Zero is no angle in particular.
            Ok(Self::Angle(Angle::Deg(0.0))) => {
                Ok(Self::Percent(0.0))
            }
            Ok(turn) => Ok(turn),
            Err(_) => Extent::parse(input).map(Into::into),
        }
    }

    fn write(&self, out: &mut String) {
        out.push_str("StopPosition::");
        match self {
            Self::Auto => out.push_str("Auto"),
            Self::Length(length) => {
                out.push_str("Length(");
                length.write(out);
                out.push(')');
            }
            Self::Percent(value) => put!(out, "Percent({value:?})"),
            Self::Angle(angle) => {
                out.push_str("Angle(");
                angle.write(out);
                out.push(')');
            }
        }
    }

    fn of_unit(value: f64, unit: CalcUnit) -> Option<Self> {
        Angle::of_unit(value, unit)
            .map(Self::Angle)
            .or_else(|| Extent::of_unit(value, unit).map(Into::into))
    }
}

impl Angle {
    /// `value` in what CSS calls `unit`, if that is one of angles.
    pub(super) fn in_unit(value: f64, unit: &str) -> Option<Self> {
        Some(Self::Deg(match unit.to_ascii_lowercase().as_str() {
            "deg" => value,
            "grad" => value * 0.9,
            "rad" => value.to_degrees(),
            "turn" => value * 360.0,
            _ => return None,
        }))
    }
}

impl Css for Angle {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        match input.next()?.clone() {
            Token::Number { value: 0.0, .. } => Ok(Self::Deg(0.0)),
            Token::Number { value, .. } => Err(at.new_custom_error(
                format!("`{value}` needs a unit: `{value}deg`"),
            )),
            Token::Dimension { value, unit, .. } => {
                let value = super::value::widen(value);
                Self::in_unit(value, &unit).ok_or_else(|| {
                    at.new_custom_error(format!(
                        "`{unit}` isn't a unit of angles; use `deg`, \
                         `grad`, `rad` or `turn`"
                    ))
                })
            }
            token => Err(at.new_unexpected_token_error(token)),
        }
    }

    fn write(&self, out: &mut String) {
        put!(out, "Angle::{self:?}");
    }

    fn of_unit(value: f64, unit: CalcUnit) -> Option<Self> {
        (unit == CalcUnit::Deg).then_some(Self::Deg(value))
    }
}
