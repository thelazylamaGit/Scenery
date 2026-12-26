//! Reading `transition` and its longhands.

use cssparser::{Parser, Token};
use motiongfx_interp::css::stops;

use super::fail;
use super::gradient::write_static;
use super::value::{Css, Parsed, is_var, keyword, part, put, widen};
use crate::calc::CalcUnit;
use crate::property::{Declaration, property};
use crate::{
    CubicBezier, Easing, Jump, Keyword, List, Properties, Property,
    Steps, Stop, Time, Transition, TransitionBehavior, Value, ms,
};

impl Time {
    /// `value` in what CSS calls `unit`, if that is one of times.
    pub(super) fn in_unit(value: f64, unit: &str) -> Option<Self> {
        match unit.to_ascii_lowercase().as_str() {
            "ms" => Some(ms(value)),
            "s" => Some(ms(value * 1000.0)),
            _ => None,
        }
    }
}

impl Css for Time {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        match input.next()?.clone() {
            Token::Dimension { value, unit, .. } => {
                let value = widen(value);
                Self::in_unit(value, &unit).ok_or_else(|| {
                    at.new_custom_error(format!(
                        "`{unit}` isn't a unit of time; `ms` and `s` \
                         are"
                    ))
                })
            }
            // As in CSS, even nothing.
            Token::Number { value, .. } => Err(at.new_custom_error(
                format!("`{value}` needs a unit: `{value}ms`"),
            )),
            token => Err(at.new_unexpected_token_error(token)),
        }
    }

    fn write(&self, out: &mut String) {
        put!(out, "Time::{self:?}");
    }

    fn of_unit(value: f64, unit: CalcUnit) -> Option<Self> {
        (unit == CalcUnit::Ms).then_some(Self::Ms(value))
    }

    fn is_negative(&self) -> bool {
        let Self::Ms(value) = *self;
        value < 0.0
    }
}

impl Css for Easing {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        let token = input.next()?.clone();
        match &token {
            Token::Ident(name) => named(name),
            Token::Function(name) => {
                let read = match name.to_ascii_lowercase().as_str() {
                    "cubic-bezier" => cubic_bezier,
                    "steps" => steps,
                    "linear" => linear,
                    _ => {
                        return Err(
                            at.new_unexpected_token_error(token)
                        );
                    }
                };
                return input.parse_nested_block(read);
            }
            _ => None,
        }
        .ok_or_else(|| at.new_unexpected_token_error(token))
    }

    fn write(&self, out: &mut String) {
        match *self {
            Self::CubicBezier(curve) => {
                let [x1, y1, x2, y2] = curve.points();
                put!(
                    out,
                    "Easing::cubic_bezier({x1:?}, {y1:?}, {x2:?}, \
                     {y2:?})"
                );
            }
            Self::Steps(steps) => {
                let (count, jump) = (steps.count(), steps.jump());
                put!(out, "Easing::steps({count}, Jump::{jump:?})");
            }
            Self::Linear(stops) => {
                put!(out, "Easing::Linear(&{stops:?})");
            }
        }
    }
}

fn named(name: &str) -> Option<Easing> {
    Some(match name.to_ascii_lowercase().as_str() {
        "linear" => Easing::LINEAR,
        "ease" => Easing::EASE,
        "ease-in" => Easing::EASE_IN,
        "ease-out" => Easing::EASE_OUT,
        "ease-in-out" => Easing::EASE_IN_OUT,
        "step-start" => Easing::Steps(Steps::START),
        "step-end" => Easing::Steps(Steps::END),
        _ => return None,
    })
}

fn cubic_bezier<'i>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, Easing> {
    let mut points = [0.0; 4];
    for (at, point) in points.iter_mut().enumerate() {
        if at > 0 {
            input.expect_comma()?;
        }
        *point = f64::parse(input)?;
    }
    let [x1, y1, x2, y2] = points;
    if [x1, x2].iter().any(|x| !(0.0..=1.0).contains(x)) {
        return Err(fail(
            input,
            "the first and third numbers of `cubic-bezier()` are \
             times, from 0 to 1",
        ));
    }
    Ok(CubicBezier::new(x1, y1, x2, y2).into())
}

fn steps<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Easing> {
    let count = input.expect_integer()?;
    let jump = if input.try_parse(Parser::expect_comma).is_ok() {
        Jump::parse(input)?
    } else {
        Jump::End
    };
    let least = if jump == Jump::None { 2 } else { 1 };
    match u32::try_from(count) {
        Ok(count) if count >= least => {
            Ok(Steps::new(count, jump).into())
        }
        _ => Err(fail(
            input,
            format!("`steps()` takes {least} or more here"),
        )),
    }
}

/// `linear()`'s stops: each a progress, and up to two times it is at.
///
/// They are leaked, as an [`Easing`] holds `'static` ones: this runs in a
/// macro, whose process ends with the crate it is compiling, or as a sheet
/// is read again, whose rules are kept for good too.
fn linear<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Easing> {
    let mut points = Vec::new();
    input.parse_comma_separated(|input| {
        let percentage = |i: &mut Parser<'i, '_>| {
            i.try_parse(Parser::expect_percentage).map(widen).ok()
        };
        // The times go before or after.
        let mut times = (percentage(input), percentage(input));
        let progress = f64::parse(input)?;
        if times.0.is_none() {
            times = (percentage(input), percentage(input));
        }
        points.push((progress, times.0));
        if times.1.is_some() {
            points.push((progress, times.1));
        }
        Ok(())
    })?;
    let stops: &'static [Stop] = stops(points).leak();
    Ok(Easing::Linear(stops))
}

/// The properties CSS calls `name`: one, all a shorthand sets, or `all`.
fn named_properties(name: &str) -> Option<Properties> {
    use Property as P;

    let name = name.to_ascii_lowercase();
    let sides = |all: [P; 4]| all.into();
    let border_width = || {
        [
            P::BorderTopWidth,
            P::BorderRightWidth,
            P::BorderBottomWidth,
            P::BorderLeftWidth,
        ]
    };
    let border_color = || {
        [
            P::BorderTopColor,
            P::BorderRightColor,
            P::BorderBottomColor,
            P::BorderLeftColor,
        ]
    };
    Some(match name.as_str() {
        "all" => Properties::ALL,
        "background" => [
            P::BackgroundColor,
            P::BackgroundImage,
            P::BackgroundClip,
        ]
        .into(),
        "border" => {
            Properties::from(border_width()) | border_color().into()
        }
        "border-bottom" => {
            [P::BorderBottomWidth, P::BorderBottomColor].into()
        }
        "border-color" => sides(border_color()),
        "border-left" => {
            [P::BorderLeftWidth, P::BorderLeftColor].into()
        }
        "border-right" => {
            [P::BorderRightWidth, P::BorderRightColor].into()
        }
        "border-top" => [P::BorderTopWidth, P::BorderTopColor].into(),
        "border-width" => sides(border_width()),
        "border-radius" => sides([
            P::BorderTopLeftRadius,
            P::BorderTopRightRadius,
            P::BorderBottomRightRadius,
            P::BorderBottomLeftRadius,
        ]),
        "flex" => [P::FlexGrow, P::FlexShrink, P::FlexBasis].into(),
        "gap" => [P::RowGap, P::ColumnGap].into(),
        "inset" => sides([P::Top, P::Right, P::Bottom, P::Left]),
        "inset-block" => [P::Top, P::Bottom].into(),
        "inset-inline" => [P::Left, P::Right].into(),
        "interest-delay" => {
            [P::InterestDelayStart, P::InterestDelayEnd].into()
        }
        "margin" => sides([
            P::MarginTop,
            P::MarginRight,
            P::MarginBottom,
            P::MarginLeft,
        ]),
        "margin-block" => [P::MarginTop, P::MarginBottom].into(),
        "margin-inline" => [P::MarginLeft, P::MarginRight].into(),
        "outline" => [P::OutlineWidth, P::OutlineColor].into(),
        "overflow" => [P::OverflowX, P::OverflowY].into(),
        "padding" => sides([
            P::PaddingTop,
            P::PaddingRight,
            P::PaddingBottom,
            P::PaddingLeft,
        ]),
        "padding-block" => [P::PaddingTop, P::PaddingBottom].into(),
        "padding-inline" => [P::PaddingLeft, P::PaddingRight].into(),
        "position-try" => {
            [P::PositionTryOrder, P::PositionTryFallbacks].into()
        }
        "overlay" => P::Overlay.into(),
        "thickness" => P::Width.into(),
        "scrollbar-color" => {
            [P::ScrollbarThumbColor, P::ScrollbarTrackColor].into()
        }
        name => property(name)?.into(),
    })
}

impl Css for Properties {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        let name = input.expect_ident_cloned()?;
        named_properties(&name).ok_or_else(|| {
            at.new_custom_error(format!(
                "there is no property `{name}` to transition"
            ))
        })
    }

    fn write(&self, out: &mut String) {
        put!(out, "Properties::from_bits({})", self.bits());
    }
}

/// What a [`List`] can be of.
pub(crate) trait Listed: Css + 'static {
    /// The type's own name.
    const NAME: &str;
}

macro_rules! listed {
    ($($ty:ident),+) => {$(
        impl Listed for $ty {
            const NAME: &str = stringify!($ty);
        }
    )+};
}

listed!(Time, Easing, Properties, TransitionBehavior);

impl<T: Listed> Css for List<T> {
    const HOLDS_VARS: bool = true;

    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        Ok(input.parse_comma_separated(part)?.into())
    }

    fn write(&self, out: &mut String) {
        let ty = format!("Value<{}>", T::NAME);
        write_static(&ty, self, Css::write, out);
        out.push_str("List::new(&ITEMS) }");
    }

    fn is_negative(&self) -> bool {
        self.iter().any(Css::is_negative)
    }
}

/// `transition-property: none`, which only the whole of it can be.
pub(super) fn no_properties(
    input: &mut Parser<'_, '_>,
) -> Option<Declaration> {
    input
        .try_parse(|i| i.expect_ident_matching("none"))
        .is_ok()
        .then(|| {
            let none = Value::Is(List::new(&[]));
            Declaration::TransitionProperty(none)
        })
}

/// Reads `transition`: `none`, or each transition's properties, duration,
/// easing and delay, in any order but for the delay being the second time.
pub(super) fn shorthand<'i>(
    input: &mut Parser<'i, '_>,
    out: &mut Vec<Declaration>,
) -> Parsed<'i, ()> {
    if let Some(keyword) = keyword(input) {
        out.extend(every(keyword));
        return Ok(());
    }
    let none = input.try_parse(|i| i.expect_ident_matching("none"));
    let all = match none {
        Ok(()) => Vec::new(),
        Err(_) => input.parse_comma_separated(one)?,
    };
    out.extend(Transition::declare(&all));
    Ok(())
}

/// Every longhand set to `keyword`.
fn every(keyword: Keyword) -> [Declaration; 5] {
    [
        Declaration::TransitionProperty(Value::Keyword(keyword)),
        Declaration::TransitionDuration(Value::Keyword(keyword)),
        Declaration::TransitionTimingFunction(Value::Keyword(
            keyword,
        )),
        Declaration::TransitionDelay(Value::Keyword(keyword)),
        Declaration::TransitionBehavior(Value::Keyword(keyword)),
    ]
}

/// Reads one transition of the shorthand.
fn one<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Transition> {
    let mut properties = None;
    let mut duration = None;
    let mut easing = None;
    let mut delay = None;
    let mut behavior = None;
    while !input.is_exhausted() {
        // What a variable holds isn't known here, so they are taken in
        // the order CSS writes these in: duration, easing, delay.
        let is_time = !is_var(input)
            || duration.is_none()
            || (easing.is_some() && delay.is_none());
        if is_time && let Ok(time) = input.try_parse(part::<Time>) {
            let time = Some(time);
            if duration.is_none() {
                if time.as_ref().is_some_and(Css::is_negative) {
                    return Err(fail(
                        input,
                        "a duration can't be negative",
                    ));
                }
                duration = time;
            } else if delay.is_none() {
                delay = time;
            } else {
                return Err(fail(
                    input,
                    "a transition takes two times: how long it \
                     takes, and its delay",
                ));
            }
        } else if easing.is_none()
            && let Ok(value) = input.try_parse(part::<Easing>)
        {
            easing = Some(value);
        } else if behavior.is_none()
            && let Ok(value) =
                input.try_parse(TransitionBehavior::parse)
        {
            behavior = Some(value);
        } else if input.try_parse(Parser::expect_number).is_ok() {
            return Err(fail(
                input,
                "a time needs a unit, even `0ms`",
            ));
        } else if properties.is_none() {
            properties = Some(Properties::parse(input)?);
        } else {
            return Err(fail(
                input,
                "`transition` takes a property, a duration, an \
                 easing and a delay, with commas between transitions",
            ));
        }
    }
    let zero = || Value::Is(ms(0.0));
    Ok(Transition {
        properties: properties.unwrap_or(Properties::ALL),
        duration: duration.unwrap_or_else(zero),
        easing: easing.unwrap_or(Value::Is(Easing::EASE)),
        delay: delay.unwrap_or_else(zero),
        behavior: behavior.unwrap_or_default(),
    })
}
