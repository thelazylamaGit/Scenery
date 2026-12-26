//! Reading declarations: a property, or a shorthand for several.

use cssparser::Parser;

use super::value::{Css, keyword, put, variable, widen};
use super::{Failure, anchor, fail, gradient, transition};
use crate::property::{Declaration, parse_property, property};
use crate::{
    Align, ColorValue, ContentSize, Extent, InterestDelay, Keyword,
    Length, Overflow, TextBoxEdge, TextBoxTrim, Value, VarValue,
};

/// The names CSS has that the table of properties doesn't: shorthands
/// for several.
const SHORTHANDS: [&str; 27] = [
    "background",
    "border",
    "border-bottom",
    "border-color",
    "border-left",
    "border-radius",
    "border-right",
    "border-top",
    "border-width",
    "flex",
    "gap",
    "inset",
    "inset-block",
    "inset-inline",
    "interest-delay",
    "margin",
    "margin-block",
    "margin-inline",
    "outline",
    "overflow",
    "padding",
    "padding-block",
    "padding-inline",
    "position-try",
    "scrollbar-color",
    "text-box",
    "transition",
];

/// What to say of a property CSS calls `name` that there isn't.
pub(super) fn unsupported(name: &str) -> String {
    if name.eq_ignore_ascii_case("overlay") {
        return "`overlay` can't be set, as in CSS, only named in \
                `transition`"
            .into();
    }
    format!("the property `{name}` isn't supported")
}

/// Whether there is a property CSS calls `name`.
pub(super) fn is_supported(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("--")
        || SHORTHANDS.contains(&name.as_str())
        || property(&name).is_some()
}

/// Reads the value of the property CSS calls `name`, adding what it sets
/// to `out`.
pub(super) fn parse<'i>(
    name: &str,
    input: &mut Parser<'i, '_>,
    out: &mut Vec<Declaration>,
) -> Result<(), Failure<'i>> {
    input.skip_whitespace();
    let (at, start) =
        (input.current_source_location(), input.position());
    read(name, input, out)?;
    let css = input.slice_from(start);
    anchor::check(&name.to_ascii_lowercase(), css)
        .map_err(|why| at.new_custom_error(why))
}

fn read<'i>(
    name: &str,
    input: &mut Parser<'i, '_>,
    out: &mut Vec<Declaration>,
) -> Result<(), Failure<'i>> {
    use Declaration as D;

    if let Some(var) = variable(name) {
        out.push(D::Var(var, VarValue::parse(input)?));
        return Ok(());
    }
    let name = name.to_ascii_lowercase();
    let length = |input: &mut Parser<'i, '_>| {
        signed::<Value<Length>>(&name, input)
    };
    let extent = |input: &mut Parser<'i, '_>| {
        signed::<Value<Extent>>(&name, input)
    };
    match name.as_str() {
        "background" => gradient::background(input, out)?,
        "inset" => {
            let [top, right, bottom, left] = four(input, extent)?;
            out.extend([
                D::Top(top),
                D::Right(right),
                D::Bottom(bottom),
                D::Left(left),
            ]);
        }
        "inset-inline" => {
            let [left, right] = two(input, extent)?;
            out.extend([D::Left(left), D::Right(right)]);
        }
        "inset-block" => {
            let [top, bottom] = two(input, extent)?;
            out.extend([D::Top(top), D::Bottom(bottom)]);
        }
        "margin" => {
            let [top, right, bottom, left] = four(input, extent)?;
            out.extend([
                D::MarginTop(top),
                D::MarginRight(right),
                D::MarginBottom(bottom),
                D::MarginLeft(left),
            ]);
        }
        "padding" => {
            let [top, right, bottom, left] = four(input, length)?;
            out.extend([
                D::PaddingTop(top),
                D::PaddingRight(right),
                D::PaddingBottom(bottom),
                D::PaddingLeft(left),
            ]);
        }
        "border-width" => {
            out.extend(border_widths(four(input, length)?));
        }
        "border-color" => {
            let color = |input: &mut Parser<'i, '_>| {
                signed::<Value<ColorValue>>(&name, input)
            };
            out.extend(border_colors(four(input, color)?));
        }
        "border-radius" => {
            let [tl, tr, br, bl] = four(input, length)?;
            out.extend([
                D::BorderTopLeftRadius(tl),
                D::BorderTopRightRadius(tr),
                D::BorderBottomRightRadius(br),
                D::BorderBottomLeftRadius(bl),
            ]);
        }
        "margin-inline" => {
            let [left, right] = two(input, extent)?;
            out.extend([D::MarginLeft(left), D::MarginRight(right)]);
        }
        "margin-block" => {
            let [top, bottom] = two(input, extent)?;
            out.extend([D::MarginTop(top), D::MarginBottom(bottom)]);
        }
        "padding-inline" => {
            let [left, right] = two(input, length)?;
            out.extend([
                D::PaddingLeft(left),
                D::PaddingRight(right),
            ]);
        }
        "padding-block" => {
            let [top, bottom] = two(input, length)?;
            out.extend([
                D::PaddingTop(top),
                D::PaddingBottom(bottom),
            ]);
        }
        "gap" => {
            let [row, column] = two(input, length)?;
            out.extend([D::RowGap(row), D::ColumnGap(column)]);
        }
        "border" => {
            let (width, color) = line(&name, input)?;
            out.extend(border_widths([
                width.clone(),
                width.clone(),
                width.clone(),
                width,
            ]));
            out.extend(border_colors([
                color.clone(),
                color.clone(),
                color.clone(),
                color,
            ]));
        }
        "border-top" => {
            let (width, color) = line(&name, input)?;
            out.extend([
                D::BorderTopWidth(width),
                D::BorderTopColor(color),
            ]);
        }
        "border-right" => {
            let (width, color) = line(&name, input)?;
            out.extend([
                D::BorderRightWidth(width),
                D::BorderRightColor(color),
            ]);
        }
        "border-bottom" => {
            let (width, color) = line(&name, input)?;
            out.extend([
                D::BorderBottomWidth(width),
                D::BorderBottomColor(color),
            ]);
        }
        "border-left" => {
            let (width, color) = line(&name, input)?;
            out.extend([
                D::BorderLeftWidth(width),
                D::BorderLeftColor(color),
            ]);
        }
        "outline" => {
            let (width, color) = line(&name, input)?;
            out.extend([
                D::OutlineWidth(width),
                D::OutlineColor(color),
            ]);
        }
        "overflow" => {
            let [x, y] =
                two(input, |i| signed::<Value<Overflow>>(&name, i))?;
            out.extend([D::OverflowX(x), D::OverflowY(y)]);
        }
        "scrollbar-color" => {
            // `auto` is what they are unless styled: their initial value.
            let auto = input
                .try_parse(|i| i.expect_ident_matching("auto"))
                .is_ok();
            let [thumb, track] = if auto {
                let initial = || Value::Keyword(Keyword::Initial);
                [initial(), initial()]
            } else {
                let thumb = Value::<ColorValue>::parse(input)?;
                [thumb, Value::<ColorValue>::parse(input)?]
            };
            out.extend([
                D::ScrollbarThumbColor(thumb),
                D::ScrollbarTrackColor(track),
            ]);
        }
        "text-box" => {
            let (trim, edge) = text_box(input)?;
            out.extend([D::TextBoxTrim(trim), D::TextBoxEdge(edge)]);
        }
        "flex" => flex(input, out)?,
        "interest-delay" => {
            let [start, end] = two(input, |i| {
                signed::<Value<InterestDelay>>(&name, i)
            })?;
            out.extend([
                D::InterestDelayStart(start),
                D::InterestDelayEnd(end),
            ]);
        }
        "position-try" => anchor::shorthand(input, out)?,
        "transition" => transition::shorthand(input, out)?,
        _ => out.push(single(&name, input)?),
    }
    Ok(())
}

/// Reads a property that isn't a shorthand, with the words CSS has for
/// some of its values.
fn single<'i>(
    name: &str,
    input: &mut Parser<'i, '_>,
) -> Result<Declaration, Failure<'i>> {
    use Declaration as D;

    let mut word =
        |word| input.try_parse(|i| i.expect_ident_matching(word));
    let known = match name {
        "font-weight" if word("normal").is_ok() => {
            Some(D::FontWeight(Value::Is(400.0)))
        }
        "font-weight" if word("bold").is_ok() => {
            Some(D::FontWeight(Value::Is(700.0)))
        }
        "opacity" => input
            .try_parse(Parser::expect_percentage)
            .ok()
            .map(|part| D::Opacity(Value::Is(widen(part)))),
        "letter-spacing" if word("normal").is_ok() => {
            Some(D::LetterSpacing(Value::Is(Length::Px(0.0))))
        }
        "max-width" if word("none").is_ok() => {
            Some(D::MaxWidth(Value::Is(Extent::Auto)))
        }
        "max-height" if word("none").is_ok() => {
            Some(D::MaxHeight(Value::Is(Extent::Auto)))
        }
        "transition-property" => transition::no_properties(input),
        "width" => content_size(input).map(D::Width),
        "height" => content_size(input).map(D::Height),
        "flex-basis" => content_size(input).map(D::FlexBasis),
        _ => None,
    };
    if let Some(declaration) = known {
        return Ok(declaration);
    }
    let at = input.current_source_location();
    let read = parse_property(name, input)?;
    if read == D::AlignItems(Value::Is(Align::AnchorCenter)) {
        return Err(at.new_custom_error(
            "only `align-self` and `justify-self` take \
             `anchor-center`",
        ));
    }
    Ok(read)
}

/// Reads a size its content decides, which only some properties take.
fn content_size(input: &mut Parser<'_, '_>) -> Option<Value<Extent>> {
    let size = input.try_parse(|input| {
        let name = input.expect_ident().map_err(|_| ())?;
        Ok(match name.to_ascii_lowercase().as_str() {
            "min-content" => ContentSize::Min,
            "max-content" => ContentSize::Max,
            "fit-content" => ContentSize::Fit,
            _ => return Err(()),
        })
    });
    size.ok().map(|size| Value::Is(Extent::Content(size)))
}

/// Reads a `T`, which may be negative only where `name` takes that.
pub(crate) fn signed<'i, T: Css>(
    name: &str,
    input: &mut Parser<'i, '_>,
) -> Result<T, Failure<'i>> {
    input.skip_whitespace();
    let at = input.current_source_location();
    let value = T::parse(input)?;
    let takes_negative = name.starts_with("margin")
        || name.starts_with("inset")
        || matches!(
            name,
            "top"
                | "right"
                | "bottom"
                | "left"
                | "letter-spacing"
                | "outline-offset"
                | "transition-delay"
        );
    if value.is_negative() && !takes_negative {
        Err(at.new_custom_error("it can't be negative"))
    } else {
        Ok(value)
    }
}

/// Reads one value for both places, or one for each.
fn two<'i, T: Clone>(
    input: &mut Parser<'i, '_>,
    read: impl Fn(&mut Parser<'i, '_>) -> Result<T, Failure<'i>>,
) -> Result<[T; 2], Failure<'i>> {
    let a = read(input)?;
    let b = or_next(input, &read, &a)?;
    Ok([a, b])
}

/// Reads `text-box`: what to trim and to what, in either order.
fn text_box<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<(Value<TextBoxTrim>, Value<TextBoxEdge>), Failure<'i>> {
    let normal =
        input.try_parse(|i| i.expect_ident_matching("normal"));
    if normal.is_ok() {
        return Ok((
            Value::Is(TextBoxTrim::None),
            Value::Is(TextBoxEdge::Auto),
        ));
    }
    if let Some(keyword) = keyword(input) {
        return Ok((
            Value::Keyword(keyword),
            Value::Keyword(keyword),
        ));
    }
    let trim = |input: &mut Parser<'i, '_>| {
        input.try_parse(TextBoxTrim::parse).ok()
    };
    let first = trim(input);
    let edge = match first {
        Some(_) => input.try_parse(TextBoxEdge::parse).ok(),
        None => Some(TextBoxEdge::parse(input)?),
    };
    // Left out, it isn't what it is unless set.
    let trim = first.or_else(|| trim(input));
    Ok((
        Value::Is(trim.unwrap_or(TextBoxTrim::TrimBoth)),
        Value::Is(edge.unwrap_or_default()),
    ))
}

/// Reads one to four values for four places, as CSS spreads them: the
/// third is the first's unless given, and the fourth the second's.
fn four<'i, T: Clone>(
    input: &mut Parser<'i, '_>,
    read: impl Fn(&mut Parser<'i, '_>) -> Result<T, Failure<'i>>,
) -> Result<[T; 4], Failure<'i>> {
    let [a, b] = two(input, &read)?;
    let c = or_next(input, &read, &a)?;
    let d = or_next(input, &read, &b)?;
    Ok([a, b, c, d])
}

/// Reads another value, or takes `or` if there is none.
fn or_next<'i, T: Clone>(
    input: &mut Parser<'i, '_>,
    read: impl Fn(&mut Parser<'i, '_>) -> Result<T, Failure<'i>>,
    or: &T,
) -> Result<T, Failure<'i>> {
    let start = input.state();
    let more = input.next().is_ok_and(|token| {
        // What is after the value, for the caller to refuse.
        !matches!(token, cssparser::Token::Delim('!'))
    });
    input.reset(&start);
    if more { read(input) } else { Ok(or.clone()) }
}

fn border_widths(
    [top, right, bottom, left]: [Value<Length>; 4],
) -> [Declaration; 4] {
    [
        Declaration::BorderTopWidth(top),
        Declaration::BorderRightWidth(right),
        Declaration::BorderBottomWidth(bottom),
        Declaration::BorderLeftWidth(left),
    ]
}

fn border_colors(
    [top, right, bottom, left]: [Value<ColorValue>; 4],
) -> [Declaration; 4] {
    [
        Declaration::BorderTopColor(top),
        Declaration::BorderRightColor(right),
        Declaration::BorderBottomColor(bottom),
        Declaration::BorderLeftColor(left),
    ]
}

/// What `border`, one of its sides and `outline` (`name`) take: a width, `solid` and a
/// colour, in any order, or `none`.
fn line<'i>(
    name: &str,
    input: &mut Parser<'i, '_>,
) -> Result<(Value<Length>, Value<ColorValue>), Failure<'i>> {
    let mut width = None;
    let mut color = None;
    let mut styled = false;
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        width = Some(Value::Is(Length::Px(0.0)));
        styled = true;
    }
    while !input.is_exhausted() {
        let solid =
            input.try_parse(|i| i.expect_ident_matching("solid"));
        if solid.is_ok() {
            styled = true;
            continue;
        }
        // A variable could be either: before `solid` it is the width,
        // where widths are nearly always written.
        let as_width = input.try_parse(|input| {
            match signed::<Value<Length>>(name, input)? {
                Value::Var(..) if styled => Err(fail(input, "")),
                width => Ok(width),
            }
        });
        match as_width {
            Ok(value) if width.is_none() => width = Some(value),
            Err(_) if color.is_none() => {
                color = Some(Value::<ColorValue>::parse(input)?);
            }
            _ => {
                return Err(fail(
                    input,
                    format!(
                        "`{name}` takes one width, `solid` and one \
                         colour"
                    ),
                ));
            }
        }
    }
    // `border: 0` is as common as `border: none`.
    let is_zero = width == Some(Value::Is(Length::Px(0.0)));
    if !styled && !is_zero {
        return Err(fail(
            input,
            format!(
                "`{name}` needs its style too, as `1px solid red`"
            ),
        ));
    }
    // CSS's `medium`, what a border is if only its style is given.
    let width = width.unwrap_or(Value::Is(Length::Px(3.0)));
    let color = color.unwrap_or(Value::Is(ColorValue::Current));
    Ok((width, color))
}

/// `flex`: `none`, `auto`, or how much to grow, to shrink and from what.
fn flex<'i>(
    input: &mut Parser<'i, '_>,
    out: &mut Vec<Declaration>,
) -> Result<(), Failure<'i>> {
    let mut word =
        |word| input.try_parse(|i| i.expect_ident_matching(word));
    let (grow, shrink, basis) = if word("none").is_ok() {
        (0.0, 0.0, Value::Is(Extent::Auto))
    } else if word("auto").is_ok() {
        (1.0, 1.0, Value::Is(Extent::Auto))
    } else {
        let grow = signed("flex", input)?;
        let shrink =
            input.try_parse(|i| signed("flex", i)).unwrap_or(1.0);
        let none = Value::Is(Extent::Percent(0.0));
        let basis = or_next(input, |i| signed("flex", i), &none)?;
        (grow, shrink, basis)
    };
    out.extend([
        Declaration::FlexGrow(Value::Is(grow)),
        Declaration::FlexShrink(Value::Is(shrink)),
        Declaration::FlexBasis(basis),
    ]);
    Ok(())
}

impl Declaration {
    /// Writes the Rust that makes this.
    pub(super) fn write(&self, out: &mut String) {
        put!(out, "Declaration::{}(", self.variant());
        if let Self::Var(var, _) = self {
            var.write(out);
            out.push_str(", ");
        }
        self.write_value(out);
        out.push(')');
    }
}
