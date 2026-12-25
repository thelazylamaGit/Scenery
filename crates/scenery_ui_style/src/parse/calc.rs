//! Reading `calc()`, `min()`, `max()` and `clamp()`, and writing them as
//! Rust.

use cssparser::{Parser, SourceLocation, Token};

use super::fail;
use super::value::{Css, Parsed, is_var, put, widen};
use crate::anchor::{AnchorName, AnchorPart, AnchorSide, AnchorSize};
use crate::calc::{Calc, CalcOp as Op, CalcUnit as Unit, Kind};
use crate::value::{Angle, Length, Value, Var, VarValue};
use crate::{Extent, Time};

/// Whether `token` starts one of the functions.
pub(super) fn is_math(token: &Token<'_>) -> bool {
    let Token::Function(name) = token else {
        return false;
    };
    ["calc", "min", "max", "clamp", "anchor", "anchor-size"]
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

/// Whether one of the functions is next.
pub(super) fn starts_math(input: &mut Parser<'_, '_>) -> bool {
    let start = input.state();
    let found = input.next().is_ok_and(is_math);
    input.reset(&start);
    found
}

/// Whether a `T` can be calculated.
pub(super) fn is_calculated<T: Css>() -> bool {
    [Unit::Number, Unit::Px, Unit::Percent, Unit::Deg, Unit::Ms]
        .into_iter()
        .any(|unit| T::of_unit(0.0, unit).is_some())
}

/// Reads one of the functions, or a variable whose fallback only they can
/// hold, for a property that takes a `T`. What comes to one value wherever
/// it is used is read as that.
pub(super) fn math<'i, T: Css>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, Value<T>> {
    let (calc, at) = read(input)?;
    let kind = match calc.kind() {
        Ok(kind) => kind,
        Err(why) => return Err(at.new_custom_error(why)),
    };
    let takes = |unit| T::of_unit(0.0, unit).is_some();
    if let Some(kind) = kind
        && (kind.unit.is_some_and(|unit| !takes(unit))
            || kind.percent && !takes(Unit::Percent))
    {
        return Err(at.new_custom_error(format!(
            "this comes to {}, which isn't taken here",
            name(kind),
        )));
    }
    // One that is negative is kept, as only a calculation may be where
    // the property takes none: it is then as near as can be.
    let plain = calc
        .single()
        .and_then(|(value, unit)| T::of_unit(value, unit))
        .filter(|value| !value.is_negative());
    Ok(match plain {
        Some(value) => Value::Is(value),
        None => Value::Calc(calc),
    })
}

/// As [`math`], for a variable to hold.
pub(super) fn math_var<'i>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, VarValue> {
    let (calc, at) = read(input)?;
    match calc.kind() {
        Ok(_) => Ok(VarValue::from_calc(calc)),
        Err(why) => Err(at.new_custom_error(why)),
    }
}

/// What `kind` is called in an error.
fn name(kind: Kind) -> &'static str {
    match (kind.unit, kind.percent) {
        (None, _) => "a percentage",
        (Some(Unit::Number), _) => "a number",
        (Some(Unit::Deg), false) => "an angle",
        (Some(Unit::Deg), true) => "an angle and a percentage",
        (Some(Unit::Ms), _) => "a time",
        (Some(_), false) => "a length",
        (Some(_), true) => "a length and a percentage",
    }
}

/// Reads one, and where it is.
fn read<'i>(
    input: &mut Parser<'i, '_>,
) -> Parsed<'i, (Calc, SourceLocation)> {
    input.skip_whitespace();
    let at = input.current_source_location();
    let mut ops = Vec::new();
    term(input, &mut ops)?;
    let calc = Calc::from_ops(ops).ok_or_else(|| {
        at.new_custom_error("this calculation is too long")
    })?;
    Ok((calc, at))
}

/// Values added or taken away.
fn sum<'i>(
    input: &mut Parser<'i, '_>,
    ops: &mut Vec<Op>,
) -> Parsed<'i, ()> {
    product(input, ops)?;
    loop {
        let start = input.state();
        let is_space = |input: &mut Parser<'i, '_>| {
            matches!(
                input.next_including_whitespace(),
                Ok(Token::WhiteSpace(_))
            )
        };
        let before = is_space(input);
        if !before {
            input.reset(&start);
        }
        let (op, signed) = match input.next() {
            Ok(Token::Delim('+')) => (Op::Add, false),
            Ok(Token::Delim('-')) => (Op::Subtract, false),
            // The sign was read as the number's own.
            Ok(
                Token::Number { has_sign: true, .. }
                | Token::Dimension { has_sign: true, .. }
                | Token::Percentage { has_sign: true, .. },
            ) => (Op::Add, true),
            _ => {
                input.reset(&start);
                return Ok(());
            }
        };
        if signed || !before || !is_space(input) {
            return Err(fail(
                input,
                "`+` and `-` need a space on each side",
            ));
        }
        product(input, ops)?;
        ops.push(op);
    }
}

/// Values multiplied or divided.
fn product<'i>(
    input: &mut Parser<'i, '_>,
    ops: &mut Vec<Op>,
) -> Parsed<'i, ()> {
    term(input, ops)?;
    loop {
        let op = if input.try_parse(|i| i.expect_delim('*')).is_ok() {
            Op::Multiply
        } else if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            Op::Divide
        } else {
            return Ok(());
        };
        term(input, ops)?;
        ops.push(op);
    }
}

/// A value, a variable, or a calculation in parentheses.
fn term<'i>(
    input: &mut Parser<'i, '_>,
    ops: &mut Vec<Op>,
) -> Parsed<'i, ()> {
    if is_var(input) {
        input.expect_function_matching("var")?;
        return input.parse_nested_block(|input| {
            let var = Var::parse(input)?;
            if input.try_parse(Parser::expect_comma).is_ok() {
                term(input, ops)?;
                ops.push(Op::VarOr(var));
            } else {
                ops.push(Op::Var(var));
            }
            Ok(())
        });
    }
    let at = input.current_source_location();
    let token = input.next()?.clone();
    match &token {
        Token::Number { value, .. } => {
            ops.push(Op::Value(widen(*value), Unit::Number));
        }
        Token::Percentage { unit_value, .. } => {
            let value = super::value::hundredths(*unit_value);
            ops.push(Op::Value(value, Unit::Percent));
        }
        Token::Dimension { value, unit, .. } => {
            let value = widen(*value);
            let op = Length::in_unit(value, unit)
                .map(Op::from)
                .or_else(|| Angle::in_unit(value, unit).map(Op::from))
                .or_else(|| Time::in_unit(value, unit).map(Op::from));
            ops.push(op.ok_or_else(|| {
                at.new_custom_error(format!(
                    "the unit `{unit}` isn't supported"
                ))
            })?);
        }
        Token::ParenthesisBlock => {
            input.parse_nested_block(|input| sum(input, ops))?;
        }
        Token::Function(name) if is_math(&token) => {
            let name = name.to_ascii_lowercase();
            input.parse_nested_block(|input| {
                match name.as_str() {
                    "anchor" | "anchor-size" => {
                        anchor(&name, input, ops)
                    }
                    name => function(name, input, ops),
                }
            })?;
        }
        _ => return Err(at.new_unexpected_token_error(token)),
    }
    Ok(())
}

/// What is in the parentheses of `anchor()` or `anchor-size()`: a name, a
/// side or a size, and what to use without one.
fn anchor<'i>(
    function: &str,
    input: &mut Parser<'i, '_>,
    ops: &mut Vec<Op>,
) -> Parsed<'i, ()> {
    let mut name = input.try_parse(AnchorName::parse).ok();
    let part = if function == "anchor" {
        AnchorPart::Side(AnchorSide::parse(input)?)
    } else {
        let size = input.try_parse(AnchorSize::parse);
        AnchorPart::Size(size.unwrap_or(AnchorSize::Same))
    };
    if name.is_none() {
        name = input.try_parse(AnchorName::parse).ok();
    }
    if input.try_parse(Parser::expect_comma).is_ok() {
        sum(input, ops)?;
        ops.push(Op::AnchorOr(name, part));
    } else if name.is_none()
        && part == AnchorPart::Size(AnchorSize::Same)
        && !input.is_exhausted()
    {
        // `anchor-size(10px)` is only what to use without one.
        sum(input, ops)?;
        ops.push(Op::AnchorOr(name, part));
    } else {
        ops.push(Op::Anchor(name, part));
    }
    Ok(())
}

/// What is in the parentheses of the function `name`.
fn function<'i>(
    name: &str,
    input: &mut Parser<'i, '_>,
    ops: &mut Vec<Op>,
) -> Parsed<'i, ()> {
    sum(input, ops)?;
    match name {
        "calc" => {}
        "clamp" => {
            for _ in 0..2 {
                if input.try_parse(Parser::expect_comma).is_err() {
                    return Err(fail(
                        input,
                        "`clamp()` takes three values: the least, the \
                         one wanted and the most",
                    ));
                }
                sum(input, ops)?;
            }
            ops.push(Op::Clamp);
        }
        name => {
            let op = if name == "min" { Op::Min } else { Op::Max };
            while input.try_parse(Parser::expect_comma).is_ok() {
                sum(input, ops)?;
                ops.push(op);
            }
        }
    }
    Ok(())
}

fn write_anchor(
    name: Option<AnchorName>,
    part: AnchorPart,
    out: &mut String,
) {
    match name {
        Some(name) => {
            out.push_str("Some(");
            name.write(out);
            out.push(')');
        }
        None => out.push_str("None"),
    }
    match part {
        AnchorPart::Side(side) => {
            put!(out, ", AnchorPart::Side(AnchorSide::{side:?}))");
        }
        AnchorPart::Size(size) => {
            put!(out, ", AnchorPart::Size(AnchorSize::{size:?}))");
        }
    }
}

impl Calc {
    /// Writes the Rust that makes this.
    pub(super) fn write(&self, out: &mut String) {
        out.push_str("Calc::new(&[");
        for op in self.ops() {
            out.push_str("CalcOp::");
            match op {
                Op::Value(value, unit) => {
                    out.push_str("Value(");
                    value.write(out);
                    put!(out, ", CalcUnit::{unit:?})");
                }
                Op::Var(var) => {
                    out.push_str("Var(");
                    var.write(out);
                    out.push(')');
                }
                Op::VarOr(var) => {
                    out.push_str("VarOr(");
                    var.write(out);
                    out.push(')');
                }
                Op::Anchor(name, part) => {
                    out.push_str("Anchor(");
                    write_anchor(*name, *part, out);
                }
                Op::AnchorOr(name, part) => {
                    out.push_str("AnchorOr(");
                    write_anchor(*name, *part, out);
                }
                op => put!(out, "{op:?}"),
            }
            out.push_str(", ");
        }
        out.push_str("])");
    }
}

/// `value` from the right or the bottom, as from the left or the top;
/// `None` if that is too long a calculation.
pub(super) fn from_end(
    value: Value<Extent>,
) -> Option<Value<Extent>> {
    let mut ops = vec![Op::Value(100.0, Unit::Percent)];
    match value {
        Value::Is(Extent::Percent(value)) => {
            return Some(Value::Is(Extent::Percent(100.0 - value)));
        }
        Value::Is(extent) => {
            ops.extend_from_slice(Calc::from(extent).ops())
        }
        Value::Var(var, None) => ops.push(Op::Var(var)),
        Value::Var(var, Some(or)) => {
            ops.extend_from_slice(Calc::from(or).ops());
            ops.push(Op::VarOr(var));
        }
        Value::Calc(calc) => ops.extend_from_slice(calc.ops()),
        // Only ever the whole of a property, not a part of one, and only
        // for what can't be calculated.
        Value::Keyword(_) | Value::VarOr(..) => return None,
    }
    ops.push(Op::Subtract);
    Calc::from_ops(ops).map(Value::Calc)
}
