//! Values written as CSS writes them, for people and tools to read what a
//! node is styled with. Only with `devtools`.

use std::fmt::{self, Write};
use std::sync::Arc;

use peniko::Color;

use super::animate::AnimatedValue;
use super::calc::{Calc, CalcOp, CalcUnit, Step, fold};
use super::gradient::{
    BoxGradient, ColorStop, Corner, Direction, Gradient, Gradients,
    Line, RadialExtent, RadialShape, Side, StopPosition,
};
use super::property::{Properties, Property};
use super::shadow::{BoxShadow, Shadow, Shadows};
use super::transition::{Easing, List, Time};
use super::value::{
    Angle, ColorValue, ContentSize, Extent, FontFamily, Keyword,
    Length, Value, VarValue, ZIndex,
};
use super::word::Word;
use super::{BoxTransition, Cursor, Dimension, Stop};

/// What can be written as CSS writes it.
pub(crate) trait Describe {
    fn describe(&self, out: &mut String);

    /// Writes it as what `property` is worked out to be, for types that
    /// several write in their own ways.
    fn describe_computed(
        &self,
        _property: Property,
        out: &mut String,
    ) {
        self.describe(out);
    }
}

/// `value` as CSS writes it.
pub(crate) fn described(value: &impl Describe) -> String {
    let mut out = String::new();
    value.describe(&mut out);
    out
}

/// Adds formatted text to a `String`, which can't fail.
fn put(out: &mut String, text: fmt::Arguments<'_>) {
    out.write_fmt(text).expect("a string takes any text");
}

/// Writes each of `items`, with commas between them, or `none`.
fn list<T: Describe>(items: &[T], out: &mut String) {
    if items.is_empty() {
        out.push_str("none");
    }
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        item.describe(out);
    }
}

fn px(value: f64, out: &mut String) {
    value.describe(out);
    out.push_str("px");
}

impl Describe for f64 {
    /// To four decimals: what is past them is of no use to a reader.
    fn describe(&self, out: &mut String) {
        // Adding zero has no `-0`.
        let rounded = (self * 1e4).round() / 1e4 + 0.0;
        put(out, format_args!("{rounded}"));
    }

    /// With the unit it was worked out in.
    fn describe_computed(
        &self,
        property: Property,
        out: &mut String,
    ) {
        self.describe(out);
        out.push_str(match property {
            Property::FlexGrow
            | Property::FlexShrink
            | Property::Opacity
            | Property::FontWeight
            | Property::LineHeight => "",
            Property::ScrollbarIdle => "s",
            _ => "px",
        });
    }
}

impl<T: Word> Describe for T {
    fn describe(&self, out: &mut String) {
        out.push_str(self.word());
    }
}

/// The alignments, which CSS calls `normal` when none is set.
impl<T: Word> Describe for Option<T> {
    fn describe(&self, out: &mut String) {
        out.push_str(self.map_or("normal", Word::word));
    }
}

impl Describe for Length {
    fn describe(&self, out: &mut String) {
        let (value, unit) = match *self {
            Self::Px(value) => (value, "px"),
            Self::Em(value) => (value, "em"),
            Self::Rem(value) => (value, "rem"),
        };
        value.describe(out);
        out.push_str(unit);
    }
}

impl Describe for Extent {
    fn describe(&self, out: &mut String) {
        match self {
            Self::Auto => out.push_str("auto"),
            Self::Length(length) => length.describe(out),
            Self::Percent(value) => {
                value.describe(out);
                out.push('%');
            }
            Self::Content(size) => size.describe(out),
        }
    }
}

impl Describe for ContentSize {
    fn describe(&self, out: &mut String) {
        out.push_str(match self {
            Self::Min => "min-content",
            Self::Max => "max-content",
            Self::Fit => "fit-content",
        });
    }
}

impl Describe for Dimension {
    fn describe(&self, out: &mut String) {
        match *self {
            Self::Auto => out.push_str("auto"),
            Self::Px(value) => px(value, out),
            Self::Percent(part) => {
                Extent::Percent(part * 100.0).describe(out);
            }
            Self::Calc(ref calc) => calc.describe(out),
            Self::Content(size) => size.describe(out),
        }
    }
}

impl Describe for Calc {
    fn describe(&self, out: &mut String) {
        /// How tightly what a step wrote holds together: a sum least.
        #[derive(PartialEq, PartialOrd)]
        enum Binds {
            Sum,
            Product,
            Whole,
        }
        let within = |(text, binds): (String, Binds), least| {
            if binds < least {
                format!("({text})")
            } else {
                text
            }
        };
        let (text, binds) =
            fold(self.ops(), &mut |step| match step {
                Step::Value(value, unit) => {
                    let mut text = described(&value);
                    text.push_str(match unit {
                        CalcUnit::Number => "",
                        CalcUnit::Px => "px",
                        CalcUnit::Em => "em",
                        CalcUnit::Rem => "rem",
                        CalcUnit::Percent => "%",
                        CalcUnit::Deg => "deg",
                        CalcUnit::Ms => "ms",
                    });
                    (text, Binds::Whole)
                }
                Step::Var(var, None) => {
                    (format!("var(--{})", var.name()), Binds::Whole)
                }
                Step::Var(var, Some((or, _))) => {
                    let text = format!("var(--{}, {or})", var.name());
                    (text, Binds::Whole)
                }
                Step::Two(op, a, b) => match op {
                    CalcOp::Add => {
                        (format!("{} + {}", a.0, b.0), Binds::Sum)
                    }
                    CalcOp::Subtract => {
                        let b = within(b, Binds::Product);
                        (format!("{} - {b}", a.0), Binds::Sum)
                    }
                    CalcOp::Multiply | CalcOp::Divide => {
                        let sign = if op == CalcOp::Divide {
                            '/'
                        } else {
                            '*'
                        };
                        let a = within(a, Binds::Product);
                        let b = within(b, Binds::Whole);
                        (format!("{a} {sign} {b}"), Binds::Product)
                    }
                    op => {
                        let name = if op == CalcOp::Min {
                            "min"
                        } else {
                            "max"
                        };
                        let text =
                            format!("{name}({}, {})", a.0, b.0);
                        (text, Binds::Whole)
                    }
                },
                Step::Clamp([a, b, c]) => {
                    let text =
                        format!("clamp({}, {}, {})", a.0, b.0, c.0);
                    (text, Binds::Whole)
                }
            });
        // A function says itself that it is worked out.
        if binds == Binds::Whole && text.ends_with(')') {
            out.push_str(&text);
        } else {
            put(out, format_args!("calc({text})"));
        }
    }
}

impl Describe for ZIndex {
    fn describe(&self, out: &mut String) {
        match *self {
            Self::Auto => None,
            Self::Level(level) => Some(level),
        }
        .describe(out);
    }
}

impl Describe for Option<i32> {
    fn describe(&self, out: &mut String) {
        match self {
            None => out.push_str("auto"),
            Some(level) => put(out, format_args!("{level}")),
        }
    }
}

impl Describe for Color {
    fn describe(&self, out: &mut String) {
        let [r, g, b, a] = self.to_rgba8().to_u8_array();
        put(out, format_args!("#{r:02x}{g:02x}{b:02x}"));
        if a < u8::MAX {
            put(out, format_args!("{a:02x}"));
        }
    }
}

/// The scrollbar's colours, which are `auto` when none is set.
impl Describe for Option<Color> {
    fn describe(&self, out: &mut String) {
        match self {
            None => out.push_str("auto"),
            Some(color) => color.describe(out),
        }
    }

    fn describe_computed(
        &self,
        property: Property,
        out: &mut String,
    ) {
        match (property, self) {
            (Property::BackgroundColor, None) => {
                out.push_str("transparent");
            }
            (
                Property::BorderTopColor
                | Property::BorderRightColor
                | Property::BorderBottomColor
                | Property::BorderLeftColor
                | Property::OutlineColor,
                None,
            ) => out.push_str("currentcolor"),
            _ => self.describe(out),
        }
    }
}

/// Of `font-style` and `font-variant-numeric`, which only their property
/// tells apart.
impl Describe for bool {
    fn describe(&self, out: &mut String) {
        put(out, format_args!("{self}"));
    }

    fn describe_computed(
        &self,
        property: Property,
        out: &mut String,
    ) {
        out.push_str(match (property, *self) {
            (Property::FontStyle, true) => "italic",
            (Property::FontVariantNumeric, true) => "tabular-nums",
            _ => "normal",
        });
    }
}

/// A node's transitions, of which each of the longhands is a part.
impl Describe for Option<Arc<[BoxTransition]>> {
    fn describe(&self, out: &mut String) {
        self.describe_computed(Property::TransitionProperty, out);
    }

    fn describe_computed(
        &self,
        property: Property,
        out: &mut String,
    ) {
        fn part<T: Describe>(
            all: &[BoxTransition],
            part: impl Fn(&BoxTransition) -> T,
            out: &mut String,
        ) {
            list(&all.iter().map(part).collect::<Vec<_>>(), out);
        }
        let all = self.as_deref().unwrap_or_default();
        let time = |seconds: f64| Time::Ms(seconds * 1000.0);
        match property {
            Property::TransitionDuration => {
                part(all, |t| time(t.duration), out);
            }
            Property::TransitionTimingFunction => {
                part(all, |t| t.easing, out);
            }
            Property::TransitionDelay => {
                part(all, |t| time(t.delay), out);
            }
            Property::TransitionBehavior => {
                part(all, |t| t.behavior, out);
            }
            _ => part(all, |t| t.properties, out),
        }
    }
}

impl Describe for ColorValue {
    fn describe(&self, out: &mut String) {
        match self {
            Self::Current => out.push_str("currentcolor"),
            Self::Color(color) => color.describe(out),
        }
    }
}

impl Describe for Shadow {
    fn describe(&self, out: &mut String) {
        if self.inset {
            out.push_str("inset ");
        }
        for length in [&self.x, &self.y, &self.blur, &self.spread] {
            length.describe(out);
            out.push(' ');
        }
        self.color.describe(out);
    }
}

impl Describe for BoxShadow {
    fn describe(&self, out: &mut String) {
        if self.inset {
            out.push_str("inset ");
        }
        for length in [self.x, self.y, self.blur, self.spread] {
            px(length, out);
            out.push(' ');
        }
        self.color.describe(out);
    }
}

impl Describe for Shadows {
    fn describe(&self, out: &mut String) {
        list(self, out);
    }
}

impl Describe for Option<Arc<[BoxShadow]>> {
    fn describe(&self, out: &mut String) {
        list(self.as_deref().unwrap_or_default(), out);
    }
}

impl Describe for Angle {
    fn describe(&self, out: &mut String) {
        let Self::Deg(value) = self;
        value.describe(out);
        out.push_str("deg");
    }
}

impl<A: Describe> Describe for Direction<A> {
    fn describe(&self, out: &mut String) {
        out.push_str(match self {
            Self::Angle(angle) => return angle.describe(out),
            Self::Side(Side::Top) => "to top",
            Self::Side(Side::Right) => "to right",
            Self::Side(Side::Bottom) => "to bottom",
            Self::Side(Side::Left) => "to left",
            Self::Corner(Corner::TopLeft) => "to top left",
            Self::Corner(Corner::TopRight) => "to top right",
            Self::Corner(Corner::BottomRight) => "to bottom right",
            Self::Corner(Corner::BottomLeft) => "to bottom left",
        });
    }
}

impl<R: Describe, E: Describe> Describe for RadialShape<R, E> {
    fn describe(&self, out: &mut String) {
        let (name, extent) = match self {
            Self::Ellipse(extent) => ("ellipse ", extent),
            Self::Circle(extent) => ("circle ", extent),
            Self::Radius(radius) => {
                out.push_str("circle ");
                return radius.describe(out);
            }
            Self::Radii(x, y) => return pair(x, y, out),
        };
        out.push_str(name);
        out.push_str(match extent {
            RadialExtent::ClosestSide => "closest-side",
            RadialExtent::FarthestSide => "farthest-side",
            RadialExtent::ClosestCorner => "closest-corner",
            RadialExtent::FarthestCorner => "farthest-corner",
        });
    }
}

fn pair(a: &impl Describe, b: &impl Describe, out: &mut String) {
    a.describe(out);
    out.push(' ');
    b.describe(out);
}

impl Describe for StopPosition {
    fn describe(&self, out: &mut String) {
        match self {
            Self::Auto => {}
            Self::Length(length) => length.describe(out),
            Self::Percent(value) => {
                Extent::Percent(*value).describe(out);
            }
            Self::Angle(angle) => angle.describe(out),
        }
    }
}

impl<C: Describe, P: Describe> Describe for ColorStop<C, P> {
    fn describe(&self, out: &mut String) {
        if let Some(color) = &self.color {
            color.describe(out);
        }
        // One left to those beside it says nothing.
        let at = described(&self.at);
        if at.is_empty() || at == "auto" {
            return;
        }
        if self.color.is_some() {
            out.push(' ');
        }
        out.push_str(&at);
    }
}

/// Writes a gradient of `kind`, whose stops are after what `line` writes.
fn gradient<C: Describe, P: Describe>(
    kind: &str,
    line: impl FnOnce(&mut String),
    stops: &[ColorStop<C, P>],
    repeating: bool,
    out: &mut String,
) {
    if repeating {
        out.push_str("repeating-");
    }
    put(out, format_args!("{kind}-gradient("));
    line(out);
    out.push_str(", ");
    list(stops, out);
    out.push(')');
}

fn radial(
    shape: &impl Describe,
    at: &[impl Describe; 2],
    out: &mut String,
) {
    shape.describe(out);
    out.push_str(" at ");
    pair(&at[0], &at[1], out);
}

fn conic(
    from: &impl Describe,
    at: &[impl Describe; 2],
    out: &mut String,
) {
    out.push_str("from ");
    from.describe(out);
    out.push_str(" at ");
    pair(&at[0], &at[1], out);
}

impl Describe for Gradient {
    fn describe(&self, out: &mut String) {
        match self {
            Self::Linear(g) => gradient(
                "linear",
                |out| g.direction.describe(out),
                &g.stops,
                g.repeating,
                out,
            ),
            Self::Radial(g) => gradient(
                "radial",
                |out| radial(&g.shape, &g.at, out),
                &g.stops,
                g.repeating,
                out,
            ),
            Self::Conic(g) => gradient(
                "conic",
                |out| conic(&g.from, &g.at, out),
                &g.stops,
                g.repeating,
                out,
            ),
        }
    }
}

impl Describe for BoxGradient {
    fn describe(&self, out: &mut String) {
        let (kind, line) = match &self.line {
            Line::Linear(direction) => {
                ("linear", described(direction))
            }
            Line::Radial { shape, at } => {
                let mut line = String::new();
                radial(shape, at, &mut line);
                ("radial", line)
            }
            Line::Conic { from, at } => {
                let mut line = String::new();
                conic(from, at, &mut line);
                ("conic", line)
            }
        };
        gradient(
            kind,
            |out| out.push_str(&line),
            &self.stops,
            self.repeating,
            out,
        );
    }
}

impl Describe for Gradients {
    fn describe(&self, out: &mut String) {
        list(self, out);
    }
}

impl Describe for Option<Arc<[BoxGradient]>> {
    fn describe(&self, out: &mut String) {
        list(self.as_deref().unwrap_or_default(), out);
    }
}

impl Describe for Cursor {
    fn describe(&self, out: &mut String) {
        out.push_str(match self {
            Self::Auto => "auto",
            Self::None => "none",
            Self::Icon(icon) => icon.name(),
        });
    }
}

impl Describe for FontFamily {
    fn describe(&self, out: &mut String) {
        out.push_str(self);
    }
}

impl Describe for Time {
    fn describe(&self, out: &mut String) {
        let Self::Ms(value) = self;
        value.describe(out);
        out.push_str("ms");
    }
}

impl Describe for Easing {
    fn describe(&self, out: &mut String) {
        let named = [
            ("linear", Self::LINEAR),
            ("ease", Self::EASE),
            ("ease-in", Self::EASE_IN),
            ("ease-out", Self::EASE_OUT),
            ("ease-in-out", Self::EASE_IN_OUT),
        ];
        if let Some((name, _)) =
            named.iter().find(|(_, easing)| easing == self)
        {
            out.push_str(name);
            return;
        }
        match self {
            Self::CubicBezier(curve) => {
                out.push_str("cubic-bezier(");
                list(&curve.points(), out);
            }
            Self::Steps(steps) => {
                let jump = steps.jump().word();
                put(
                    out,
                    format_args!("steps({}, {jump}", steps.count()),
                );
            }
            Self::Linear(stops) => {
                out.push_str("linear(");
                list(stops, out);
            }
        }
        out.push(')');
    }
}

impl Describe for Stop {
    fn describe(&self, out: &mut String) {
        self.progress.describe(out);
        out.push(' ');
        Extent::Percent(self.time * 100.0).describe(out);
    }
}

impl<T: Describe> Describe for List<T> {
    fn describe(&self, out: &mut String) {
        list(self, out);
    }
}

impl Describe for Property {
    fn describe(&self, out: &mut String) {
        out.push_str(&self.name());
    }
}

impl Describe for Properties {
    fn describe(&self, out: &mut String) {
        if *self == Self::ALL {
            out.push_str("all");
        } else {
            list(&self.iter().collect::<Vec<_>>(), out);
        }
    }
}

impl Describe for Keyword {
    fn describe(&self, out: &mut String) {
        out.push_str(match self {
            Self::Inherit => "inherit",
            Self::Initial => "initial",
            Self::Unset => "unset",
        });
    }
}

impl<T: Describe> Describe for Value<T> {
    fn describe(&self, out: &mut String) {
        match self {
            Self::Is(value) => value.describe(out),
            Self::Var(var, or) => {
                put(out, format_args!("var(--{}", var.name()));
                if let Some(or) = or {
                    out.push_str(", ");
                    or.describe(out);
                }
                out.push(')');
            }
            Self::Calc(calc) => calc.describe(out),
            Self::Keyword(keyword) => keyword.describe(out),
        }
    }
}

impl Describe for VarValue {
    fn describe(&self, out: &mut String) {
        match self {
            Self::Color(color) => color.describe(out),
            Self::Length(length) => length.describe(out),
            Self::Angle(angle) => angle.describe(out),
            Self::Number(number) => number.describe(out),
            Self::Time(time) => time.describe(out),
            Self::Easing(easing) => easing.describe(out),
            Self::Calc(calc) => calc.describe(out),
            Self::Var(var) => {
                put(out, format_args!("var(--{})", var.name()));
            }
        }
    }
}

/// As CSS writes it, a [`Number`](AnimatedValue::Number) without a unit,
/// as it is of a length or not.
impl fmt::Display for AnimatedValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&match self {
            Self::Number(number) => described(number),
            Self::Dimension(dimension) => described(dimension),
            Self::Color(color) => described(color),
            Self::Shadows(shadows) => described(shadows),
            Self::Visibility(visibility) => described(visibility),
            Self::Display(display) => described(display),
            Self::Overlay(true) => "auto".into(),
            Self::Overlay(false) => "none".into(),
        })
    }
}

impl VarValue {
    /// This as CSS writes it.
    #[doc(hidden)]
    #[must_use]
    pub fn to_css(&self) -> String {
        described(self)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{clamp, em, min, pct, px, var};
    use super::*;

    #[test]
    fn calculations_have_only_the_parentheses_they_need() {
        let all = pct(100.0);
        for (calc, expected) in [
            (all - px(20.0), "calc(100% - 20px)"),
            ((all - em(1.0)) / 3.0, "calc((100% - 1em) / 3)"),
            (
                all - (px(1.0) + var("a") * 2.0),
                "calc(100% - (1px + var(--a) * 2))",
            ),
            (min(all, px(6.0)), "min(100%, 6px)"),
            (
                clamp(px(1.0), all - px(2.0), em(3.0)),
                "clamp(1px, 100% - 2px, 3em)",
            ),
            (var("a") * 2.0, "calc(var(--a) * 2)"),
        ] {
            assert_eq!(described(&calc), expected);
        }
    }
}
