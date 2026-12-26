//! Reading each type of value from CSS, and writing it as Rust.

use std::sync::Arc;

use cssparser::{Parser, Token};
use peniko::Color;
use peniko::color::{Srgb, parse_color};

use super::calc::{is_calculated, math, math_var, starts_math};
use super::gradient::write_static;
use super::{Failure, fail};
use crate::calc::CalcUnit;
use crate::word::Word;
use crate::{
    Angle, ColorValue, Cursor, Easing, Extent, FontFamily, Keyword,
    Length, Shadow, Shadows, TextBoxEdge, Time, Translate, Value,
    Var, VarValue, ZIndex,
};

pub(super) type Parsed<'i, T> = Result<T, Failure<'i>>;

/// A property's type, as CSS writes it.
pub(crate) trait Css: Sized + 'static {
    /// Whether it is made of values of its own that can be variables, so
    /// that one is never the whole of it.
    const HOLDS_VARS: bool = false;

    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self>;

    /// Writes the Rust that makes this, with every type by its own name.
    fn write(&self, out: &mut String);

    /// `value` in `unit`; `None` if it takes no such unit, and so nothing
    /// calculated in it.
    fn of_unit(_value: f64, _unit: CalcUnit) -> Option<Self> {
        None
    }

    /// Whether it is below zero, which few properties take.
    fn is_negative(&self) -> bool {
        false
    }
}

/// CSS's numbers are read as `f32`; the shortest decimal that reads back
/// the same is what was written, where widening would give 4.2 as
/// 4.199999809.
pub(super) fn widen(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

/// A percentage, which is read as a part of one, in hundredths: moved two
/// places in decimal, as multiplying would give 30% as 30.000002%.
pub(super) fn hundredths(part: f32) -> f64 {
    let moved = format!("{part}e2").parse();
    moved.unwrap_or(f64::from(part) * 100.0)
}

/// Adds formatted text to a `String`.
macro_rules! put {
    ($out:expr, $($arg:tt)*) => {
        $out.push_str(&format!($($arg)*))
    };
}
pub(crate) use put;

impl Css for f64 {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        Ok(widen(input.expect_number()?))
    }

    fn write(&self, out: &mut String) {
        if self.is_infinite() {
            out.push_str("f64::INFINITY");
        } else {
            put!(out, "{self:?}");
        }
    }

    fn of_unit(value: f64, unit: CalcUnit) -> Option<Self> {
        (unit == CalcUnit::Number).then_some(value)
    }

    fn is_negative(&self) -> bool {
        *self < 0.0
    }
}

impl Css for Length {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        match input.next()?.clone() {
            Token::Number { value: 0.0, .. } => Ok(Self::Px(0.0)),
            Token::Number { value, .. } => Err(at.new_custom_error(
                format!("`{value}` needs a unit: `{value}px`"),
            )),
            Token::Dimension { value, unit, .. } => {
                let value = widen(value);
                Self::in_unit(value, &unit).ok_or_else(|| {
                    at.new_custom_error(format!(
                        "the unit `{unit}` isn't supported; use `px`, \
                         `em` or `rem`"
                    ))
                })
            }
            token => Err(at.new_unexpected_token_error(token)),
        }
    }

    fn write(&self, out: &mut String) {
        put!(out, "Length::{self:?}");
    }

    fn of_unit(value: f64, unit: CalcUnit) -> Option<Self> {
        Some(match unit {
            CalcUnit::Px => Self::Px(value),
            CalcUnit::Em => Self::Em(value),
            CalcUnit::Rem => Self::Rem(value),
            _ => return None,
        })
    }

    fn is_negative(&self) -> bool {
        match *self {
            Self::Px(v) | Self::Em(v) | Self::Rem(v) => v < 0.0,
        }
    }
}

impl Length {
    /// `value` in what CSS calls `unit`, if that is one of lengths.
    pub(super) fn in_unit(value: f64, unit: &str) -> Option<Self> {
        Some(match unit.to_ascii_lowercase().as_str() {
            "px" => Self::Px(value),
            "em" => Self::Em(value),
            "rem" => Self::Rem(value),
            _ => return None,
        })
    }
}

impl Css for Extent {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if input
            .try_parse(|i| i.expect_ident_matching("auto"))
            .is_ok()
        {
            return Ok(Self::Auto);
        }
        if let Ok(value) = input.try_parse(Parser::expect_percentage)
        {
            return Ok(Self::Percent(hundredths(value)));
        }
        Length::parse(input).map(Self::Length)
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Auto => out.push_str("Extent::Auto"),
            Self::Percent(value) => {
                put!(out, "Extent::Percent({value:?})");
            }
            Self::Length(length) => {
                out.push_str("Extent::Length(");
                length.write(out);
                out.push(')');
            }
            Self::Content(size) => {
                put!(out, "Extent::Content(ContentSize::{size:?})");
            }
        }
    }

    fn of_unit(value: f64, unit: CalcUnit) -> Option<Self> {
        if unit == CalcUnit::Percent {
            return Some(Self::Percent(value));
        }
        Length::of_unit(value, unit).map(Self::Length)
    }

    fn is_negative(&self) -> bool {
        match self {
            Self::Auto | Self::Content(_) => false,
            Self::Percent(value) => *value < 0.0,
            Self::Length(length) => length.is_negative(),
        }
    }
}

impl Css for ZIndex {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let auto =
            input.try_parse(|i| i.expect_ident_matching("auto"));
        if auto.is_ok() {
            return Ok(Self::Auto);
        }
        Ok(Self::Level(input.expect_integer()?))
    }

    fn write(&self, out: &mut String) {
        put!(out, "ZIndex::{self:?}");
    }

    fn of_unit(value: f64, unit: CalcUnit) -> Option<Self> {
        (unit == CalcUnit::Number)
            .then(|| Self::Level((value + 0.5).floor() as i32))
    }
}

impl Css for Color {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        input.skip_whitespace();
        let at = input.current_source_location();
        let start = input.position();
        match input.next()?.clone() {
            Token::Function(_) => {
                // Read to the end of it; what it says is checked below.
                input.parse_nested_block(|i| {
                    while i.next().is_ok() {}
                    Ok::<_, Failure<'i>>(())
                })?;
            }
            Token::Hash(_) | Token::IDHash(_) | Token::Ident(_) => {}
            token => return Err(at.new_unexpected_token_error(token)),
        }
        let text = input.slice_from(start);
        let color = parse_color(text).map_err(|_| {
            at.new_custom_error::<_, String>(format!(
                "`{text}` isn't a colour"
            ))
        })?;
        Ok(color.to_alpha_color::<Srgb>())
    }

    fn write(&self, out: &mut String) {
        put!(out, "Color::new({:?})", self.components);
    }
}

impl Css for ColorValue {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let current = input
            .try_parse(|i| i.expect_ident_matching("currentcolor"));
        if current.is_ok() {
            return Ok(Self::Current);
        }
        Color::parse(input).map(Self::Color)
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Current => out.push_str("ColorValue::Current"),
            Self::Color(color) => {
                out.push_str("ColorValue::Color(");
                color.write(out);
                out.push(')');
            }
        }
    }
}

impl Css for Shadows {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let none =
            input.try_parse(|i| i.expect_ident_matching("none"));
        if none.is_ok() {
            return Ok(Self::new(&[]));
        }
        Ok(input.parse_comma_separated(Shadow::parse)?.into())
    }

    fn write(&self, out: &mut String) {
        write_static("Shadow", self, Css::write, out);
        out.push_str("Shadows::new(&ITEMS) }");
    }
}

impl Css for Translate {
    const HOLDS_VARS: bool = true;

    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let none =
            input.try_parse(|i| i.expect_ident_matching("none"));
        if none.is_ok() {
            return Ok(Self::NONE);
        }
        let way = |input: &mut Parser<'i, '_>| {
            let at = input.current_source_location();
            let way: Value<Extent> = part(input)?;
            match way {
                Value::Is(Extent::Auto) => Err(at.new_custom_error(
                    "it is `none`, or a length or percentage",
                )),
                way => Ok(way),
            }
        };
        let right = way(input)?;
        if input.is_exhausted() {
            let down = Value::Is(Extent::Length(Length::Px(0.0)));
            return Ok(Self::new(right, down));
        }
        let down = way(input)?;
        if !input.is_exhausted() {
            return Err(fail(
                input,
                "a box moves right and down, but not towards you: it \
                 takes two lengths at most",
            ));
        }
        Ok(Self::new(right, down))
    }

    fn write(&self, out: &mut String) {
        let Some([right, down]) = &self.0 else {
            return out.push_str("Translate::NONE");
        };
        out.push_str("Translate::new(");
        right.write(out);
        out.push(',');
        down.write(out);
        out.push(')');
    }
}

impl Css for Shadow {
    /// Two to four lengths, and a colour and `inset` before or after
    /// them.
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let mut lengths = Vec::with_capacity(4);
        let mut color = None;
        let mut inset = false;
        while !input.is_exhausted() {
            let word =
                input.try_parse(|i| i.expect_ident_matching("inset"));
            if word.is_ok() && !inset {
                inset = true;
                continue;
            }
            // A variable could be either: as the last part, after the
            // lengths that must be there, it is the colour.
            let is_color = lengths.len() >= 2
                && color.is_none()
                && is_last_var(input);
            if !is_color
                && let Ok(length) = input.try_parse(part::<Length>)
            {
                lengths.push(length);
            } else if color.is_none() {
                color = Some(part(input)?);
            } else {
                return Err(fail(input, "a shadow has one colour"));
            }
        }
        let count = lengths.len();
        let mut lengths = lengths.into_iter();
        let (Some(x), Some(y), true) =
            (lengths.next(), lengths.next(), count <= 4)
        else {
            return Err(fail(
                input,
                "a shadow takes two to four lengths: right, down, blur \
                 and spread",
            ));
        };
        let zero = Value::Is(Length::Px(0.0));
        let blur = lengths.next().unwrap_or(zero.clone());
        if blur.is_negative() {
            return Err(fail(input, "a blur can't be negative"));
        }
        Ok(Self {
            x,
            y,
            blur,
            spread: lengths.next().unwrap_or(zero),
            color: color.unwrap_or(Value::Is(ColorValue::Current)),
            inset,
        })
    }

    fn write(&self, out: &mut String) {
        let Self {
            x,
            y,
            blur,
            spread,
            color,
            inset,
        } = self;
        out.push_str("Shadow {");
        for (name, length) in
            [("x", x), ("y", y), ("blur", blur), ("spread", spread)]
        {
            put!(out, "{name}: ");
            length.write(out);
            out.push_str(", ");
        }
        out.push_str("color: ");
        color.write(out);
        put!(out, ", inset: {inset} }}");
    }
}

impl Css for Cursor {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        let word = input.expect_ident_cloned()?.to_ascii_lowercase();
        match word.as_str() {
            "auto" => Ok(Self::Auto),
            "none" => Ok(Self::None),
            name => name.parse().map(Self::Icon).map_err(|_| {
                at.new_custom_error(format!(
                    "`{name}` isn't a cursor CSS names"
                ))
            }),
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Auto | Self::None => put!(out, "Cursor::{self:?}"),
            Self::Icon(icon) => {
                put!(out, "Cursor::Icon(CursorIcon::{icon:?})");
            }
        }
    }
}

impl Css for TextBoxEdge {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        let over = input.expect_ident_cloned()?.to_ascii_lowercase();
        if over == "auto" {
            return Ok(Self::Auto);
        }
        let mut under =
            |word| input.try_parse(|i| i.expect_ident_matching(word));
        // Left out, it is `text`.
        let alphabetic = under("alphabetic").is_ok();
        if !alphabetic {
            let _ = under("text");
        }
        match (over.as_str(), alphabetic) {
            ("text", false) => Ok(Self::Auto),
            ("text", true) => Ok(Self::TextAlphabetic),
            ("cap", false) => Ok(Self::Cap),
            ("cap", true) => Ok(Self::CapAlphabetic),
            ("ex", false) => Ok(Self::Ex),
            ("ex", true) => Ok(Self::ExAlphabetic),
            _ => Err(at.new_custom_error(format!(
                "`{over}` isn't supported here; it takes `auto`, or \
                 `text`, `cap` or `ex` and then `text` or `alphabetic`"
            ))),
        }
    }

    fn write(&self, out: &mut String) {
        put!(out, "TextBoxEdge::{self:?}");
    }
}

impl Css for FontFamily {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let mut list = String::new();
        loop {
            if let Ok(name) =
                input.try_parse(Parser::expect_string_cloned)
            {
                // Still quoted, as `"monospace"` is a font's name and
                // `monospace` isn't.
                let quote =
                    if name.contains('"') { '\'' } else { '"' };
                list.push(quote);
                list.push_str(&name);
                list.push(quote);
            } else {
                list.push_str(input.expect_ident()?);
                // Names needn't be quoted, whatever words they have.
                while let Ok(word) =
                    input.try_parse(Parser::expect_ident_cloned)
                {
                    list.push(' ');
                    list.push_str(&word);
                }
            }
            if input.try_parse(Parser::expect_comma).is_err() {
                break;
            }
            list.push_str(", ");
        }
        Ok(Arc::<str>::from(list).into())
    }

    fn write(&self, out: &mut String) {
        put!(out, "FontFamily::new({:?})", &**self);
    }
}

impl Css for Var {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        let name = input.expect_ident_cloned()?;
        variable(&name).ok_or_else(|| {
            at.new_custom_error(format!(
                "a variable's name starts with `--`, as `--{name}`"
            ))
        })
    }

    fn write(&self, out: &mut String) {
        put!(out, "var({:?})", self.name());
    }
}

/// The variable CSS calls `name`, if it names one.
///
/// Its name is leaked, as [`Var`] holds a `'static` one: this runs only
/// in a macro, whose process ends with the crate it is compiling.
pub(super) fn variable(name: &str) -> Option<Var> {
    let name = name.strip_prefix("--").filter(|n| !n.is_empty())?;
    Some(crate::var(String::from(name).leak()))
}

/// What is in `var(..)`: the variable, and the value to use without it.
fn parse_var<'i, T: Css>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, (Var, Option<T>)> {
    input.expect_function_matching("var")?;
    input.parse_nested_block(|input| {
        let var = Var::parse(input)?;
        let or = if input.try_parse(Parser::expect_comma).is_ok() {
            Some(T::parse(input)?)
        } else {
            None
        };
        Ok((var, or))
    })
}

/// Reads a variable with another after it, which may have one too.
fn var_or_var<T: Css>(
    input: &mut Parser<'_, '_>,
) -> Option<Value<T>> {
    input.expect_function_matching("var").ok()?;
    let read = input.parse_nested_block(|input| {
        let var = Var::parse(input)?;
        input.expect_comma()?;
        if !is_var(input) {
            return Err(fail(input, ""));
        }
        // Kept for good, as the names of variables are.
        let or: &'static _ = Box::leak(Box::new(part::<T>(input)?));
        Ok(Value::VarOr(var, or))
    });
    read.ok()
}

pub(super) fn is_var(input: &mut Parser<'_, '_>) -> bool {
    let start = input.state();
    let found = input.expect_function_matching("var").is_ok();
    input.reset(&start);
    found
}

/// Reads part of a property's value: a `T` or a variable. The keywords
/// for any property are only ever the whole of one.
pub(super) fn part<'i, T: Css>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, Value<T>> {
    if is_calculated::<T>() && starts_math(input) {
        return math(input);
    }
    if !T::HOLDS_VARS && is_var(input) {
        let start = input.state();
        return match parse_var(input) {
            Ok((var, or)) => Ok(Value::Var(var, or)),
            // Its fallback may be a variable or a calculation too.
            Err(error) if is_calculated::<T>() => {
                input.reset(&start);
                math(input).map_err(|_| error)
            }
            Err(error) => {
                input.reset(&start);
                match var_or_var(input) {
                    Some(value) => Ok(value),
                    None => Err(error),
                }
            }
        };
    }
    T::parse(input).map(Value::Is)
}

/// Whether a variable is next and nothing but `inset` after it.
fn is_last_var(input: &mut Parser<'_, '_>) -> bool {
    let start = input.state();
    let found = input.expect_function_matching("var").is_ok()
        && (input.is_exhausted()
            || input.expect_ident_matching("inset").is_ok());
    input.reset(&start);
    found
}

impl Css for VarValue {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if starts_math(input) {
            return math_var(input);
        }
        if is_var(input) {
            let at = input.current_source_location();
            let start = input.state();
            if let Ok((var, None)) = parse_var::<Self>(input) {
                return Ok(Self::Var(var));
            }
            input.reset(&start);
            return math_var(input).map_err(|_| {
                at.new_custom_error(
                    "a variable set to another can only fall back on a \
                     length, an angle, a time or a number",
                )
            });
        }
        if let Ok(number) = input.try_parse(f64::parse) {
            return Ok(Self::Number(number));
        }
        if let Ok(time) = input.try_parse(Time::parse) {
            return Ok(Self::Time(time));
        }
        if let Ok(angle) = input.try_parse(Angle::parse) {
            return Ok(Self::Angle(angle));
        }
        if let Ok(easing) = input.try_parse(Easing::parse) {
            return Ok(Self::Easing(easing));
        }
        let start = input.state();
        if matches!(input.next(), Ok(Token::Dimension { .. })) {
            input.reset(&start);
            return Length::parse(input).map(Self::Length);
        }
        input.reset(&start);
        Color::parse(input).map(Self::Color)
    }

    fn write(&self, out: &mut String) {
        let (name, value): (_, &dyn Fn(&mut String)) = match self {
            Self::Color(v) => ("Color", &|out| v.write(out)),
            Self::Length(v) => ("Length", &|out| v.write(out)),
            Self::Angle(v) => ("Angle", &|out| v.write(out)),
            Self::Number(v) => ("Number", &|out| v.write(out)),
            Self::Time(v) => ("Time", &|out| v.write(out)),
            Self::Easing(v) => ("Easing", &|out| v.write(out)),
            Self::Calc(v) => ("Calc", &|out| v.write(out)),
            Self::Var(v) => ("Var", &|out| v.write(out)),
        };
        put!(out, "VarValue::{name}(");
        value(out);
        out.push(')');
    }
}

/// Reads one of the keywords for any property, if one is next.
pub(super) fn keyword(input: &mut Parser<'_, '_>) -> Option<Keyword> {
    [
        ("inherit", Keyword::Inherit),
        ("initial", Keyword::Initial),
        ("unset", Keyword::Unset),
    ]
    .into_iter()
    .find(|(name, _)| {
        input.try_parse(|i| i.expect_ident_matching(name)).is_ok()
    })
    .map(|(_, keyword)| keyword)
}

impl<T: Css> Css for Value<T> {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        match keyword(input) {
            Some(keyword) => Ok(Self::Keyword(keyword)),
            None => part(input),
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Is(value) => {
                out.push_str("Value::Is(");
                value.write(out);
            }
            Self::Var(var, or) => {
                out.push_str("Value::Var(");
                var.write(out);
                match or {
                    Some(or) => {
                        out.push_str(", Some(");
                        or.write(out);
                        out.push(')');
                    }
                    None => out.push_str(", None"),
                }
            }
            Self::VarOr(var, or) => {
                out.push_str("Value::VarOr(");
                var.write(out);
                out.push_str(", &");
                or.write(out);
            }
            Self::Calc(calc) => {
                out.push_str("Value::Calc(");
                calc.write(out);
            }
            Self::Keyword(keyword) => {
                put!(out, "Value::Keyword(Keyword::{keyword:?}");
            }
        }
        out.push(')');
    }

    fn is_negative(&self) -> bool {
        match self {
            Self::Is(value) | Self::Var(_, Some(value)) => {
                value.is_negative()
            }
            _ => false,
        }
    }
}

/// Reads a type from its [`WORDS`](Word::WORDS).
macro_rules! reads_words {
    ($ty:ident) => {
        impl $crate::parse::Css for $ty {
            fn parse<'i>(
                input: &mut cssparser::Parser<'i, '_>,
            ) -> Result<Self, $crate::parse::Failure<'i>> {
                $crate::parse::parse_word(input)
            }

            fn write(&self, out: &mut String) {
                out.push_str(&format!(
                    "{}::{self:?}",
                    stringify!($ty),
                ));
            }
        }
    };
}
pub(crate) use reads_words;

/// Reads one of a type's words.
pub(crate) fn parse_word<'i, T: Word>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, T> {
    let at = input.current_source_location();
    let word = input.expect_ident_cloned()?;
    let known = || T::WORDS.iter();
    let meant = known().find(|(w, _)| word.eq_ignore_ascii_case(w));
    meant.map(|&(_, value)| value).ok_or_else(|| {
        let known: Vec<_> =
            known().map(|(word, _)| format!("`{word}`")).collect();
        at.new_custom_error(format!(
            "`{word}` isn't supported here; it takes {}",
            known.join(", "),
        ))
    })
}
