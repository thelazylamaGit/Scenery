//! Reading what places a node by another, and writing it as Rust.

use cssparser::{Parser, RuleBodyParser};

use super::calc::{math, starts_math};
use super::gradient::write_static;
use super::value::{Css, Parsed, hundredths, keyword, put, variable};
use super::{Body, ParseError, ParsedSheet, Reader, fail};
use crate::anchor::{
    AnchorName, AnchorNames, AnchorScope, AnchorSide, AnchorSize,
    AreaWord, Axis, Family, InterestDelay, PositionAnchor,
    PositionArea, PositionTries, PositionTry, PositionTryOrder,
    PositionVisibility, TRIED, Track, Tried, TryRule, Turn,
};
use crate::calc::CalcUnit;
use crate::items::Items;
use crate::property::Declaration;
use crate::{Extent, Time, Value};

/// Whether `word` is next, which is then read.
fn word(input: &mut Parser<'_, '_>, word: &str) -> bool {
    input.try_parse(|i| i.expect_ident_matching(word)).is_ok()
}

/// Reads the next word that `known` knows.
fn known<'i, T>(
    input: &mut Parser<'i, '_>,
    what: &str,
    known: impl Fn(&str) -> Option<T>,
) -> Parsed<'i, T> {
    input.skip_whitespace();
    let at = input.current_source_location();
    let word = input.expect_ident_cloned()?;
    known(&word.to_ascii_lowercase()).ok_or_else(|| {
        at.new_custom_error(format!("`{word}` isn't {what}"))
    })
}

impl Css for AnchorName {
    /// Its name is leaked, as a variable's is.
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let at = input.current_source_location();
        let name = input.expect_ident_cloned()?;
        match variable(&name) {
            Some(var) => Ok(Self::new(var.name())),
            None => Err(at.new_custom_error(format!(
                "a name starts with `--`, as `--{name}`"
            ))),
        }
    }

    fn write(&self, out: &mut String) {
        put!(out, "AnchorName::new({:?})", self.name());
    }
}

fn names<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, AnchorNames> {
    Ok(input.parse_comma_separated(AnchorName::parse)?.into())
}

impl Css for AnchorNames {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if word(input, "none") {
            return Ok(Self::NONE);
        }
        names(input)
    }

    fn write(&self, out: &mut String) {
        out.push_str("AnchorNames::new(&[");
        for name in &**self {
            name.write(out);
            out.push(',');
        }
        out.push_str("])");
    }
}

impl Css for AnchorScope {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if word(input, "none") {
            Ok(Self::None)
        } else if word(input, "all") {
            Ok(Self::All)
        } else {
            names(input).map(Self::Names)
        }
    }

    fn write(&self, out: &mut String) {
        out.push_str("AnchorScope::");
        match self {
            Self::None => out.push_str("None"),
            Self::All => out.push_str("All"),
            Self::Names(names) => {
                out.push_str("Names(");
                names.write(out);
                out.push(')');
            }
        }
    }
}

impl Css for PositionAnchor {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        Ok(if word(input, "normal") {
            Self::Normal
        } else if word(input, "none") {
            Self::None
        } else if word(input, "auto") {
            Self::Auto
        } else if word(input, "match-parent") {
            Self::MatchParent
        } else {
            Self::Name(AnchorName::parse(input)?)
        })
    }

    fn write(&self, out: &mut String) {
        out.push_str("PositionAnchor::");
        match self {
            Self::Name(name) => {
                out.push_str("Name(");
                name.write(out);
                out.push(')');
            }
            other => put!(out, "{other:?}"),
        }
    }
}

impl Css for AnchorSide {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if starts_math(input) {
            let at = input.current_source_location();
            return match math::<Extent>(input)? {
                Value::Is(Extent::Percent(part)) => {
                    Ok(Self::Percent(part))
                }
                _ => Err(at.new_custom_error(
                    "between an anchor's sides there are percentages",
                )),
            };
        }
        if let Ok(part) = input.try_parse(Parser::expect_percentage) {
            return Ok(Self::Percent(hundredths(part)));
        }
        known(input, "a side of an anchor", |word| {
            Some(match word {
                "inside" => Self::Inside,
                "outside" => Self::Outside,
                "top" => Self::Top,
                "right" => Self::Right,
                "bottom" => Self::Bottom,
                "left" => Self::Left,
                "start" | "self-start" => Self::Start,
                "end" | "self-end" => Self::End,
                "center" => Self::CENTER,
                _ => return None,
            })
        })
    }

    fn write(&self, out: &mut String) {
        put!(out, "AnchorSide::{self:?}");
    }
}

impl Css for AnchorSize {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        known(input, "a size of an anchor", |word| {
            Some(match word {
                "width" | "inline" | "self-inline" => Self::Width,
                "height" | "block" | "self-block" => Self::Height,
                _ => return None,
            })
        })
    }

    fn write(&self, out: &mut String) {
        put!(out, "AnchorSize::{self:?}");
    }
}

/// What `word` says of an area.
fn area_word(word: &str) -> Option<AreaWord> {
    use Family::{
        Any, Bare, BareSelf, Logical, LogicalSelf, Physical,
    };
    let (spans, side) = match word.strip_prefix("span-") {
        Some("all") => {
            return Some((Any, Axis::Either, Track::SpanAll));
        }
        Some(side) => (true, side),
        None => (false, word),
    };
    if word == "center" {
        return Some((Any, Axis::Either, Track::Center));
    }
    let (family, axis, starts) = match side {
        "top" | "y-start" | "self-y-start" => {
            (Physical, Axis::Y, true)
        }
        "bottom" | "y-end" | "self-y-end" => {
            (Physical, Axis::Y, false)
        }
        "left" | "x-start" | "self-x-start" => {
            (Physical, Axis::X, true)
        }
        "right" | "x-end" | "self-x-end" => {
            (Physical, Axis::X, false)
        }
        "block-start" => (Logical, Axis::Y, true),
        "block-end" => (Logical, Axis::Y, false),
        "inline-start" => (Logical, Axis::X, true),
        "inline-end" => (Logical, Axis::X, false),
        "self-block-start" => (LogicalSelf, Axis::Y, true),
        "self-block-end" => (LogicalSelf, Axis::Y, false),
        "self-inline-start" => (LogicalSelf, Axis::X, true),
        "self-inline-end" => (LogicalSelf, Axis::X, false),
        "start" => (Bare, Axis::Either, true),
        "end" => (Bare, Axis::Either, false),
        "self-start" => (BareSelf, Axis::Either, true),
        "self-end" => (BareSelf, Axis::Either, false),
        _ => return None,
    };
    let track = match (spans, starts) {
        (false, true) => Track::Start,
        (false, false) => Track::End,
        (true, true) => Track::SpanStart,
        (true, false) => Track::SpanEnd,
    };
    Some((family, axis, track))
}

impl Css for PositionArea {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if word(input, "none") {
            return Ok(Self::NONE);
        }
        let read = |input: &mut Parser<'i, '_>| {
            known(
                input,
                "part of an area around an anchor",
                area_word,
            )
        };
        let a = read(input)?;
        let b = input.try_parse(read).ok();
        Self::of(a, b).ok_or_else(|| {
            fail(input, "these two don't make an area together")
        })
    }

    fn write(&self, out: &mut String) {
        out.push_str("PositionArea::");
        match self.tracks() {
            None => out.push_str("NONE"),
            Some((x, y)) => {
                put!(out, "new(Track::{x:?}, Track::{y:?})");
            }
        }
    }
}

/// Reads one way to flip.
fn flip<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Turn> {
    known(input, "a way to flip", |word| {
        let turn = Turn::default();
        Some(match word {
            "flip-block" | "flip-y" => Turn { y: true, ..turn },
            "flip-inline" | "flip-x" => Turn { x: true, ..turn },
            "flip-start" => Turn { swap: true, ..turn },
            _ => return None,
        })
    })
}

/// Reads several ways to flip, one after another, if one is next.
fn flips(input: &mut Parser<'_, '_>) -> Option<Turn> {
    let mut turn = input.try_parse(flip).ok()?;
    while let Ok(next) = input.try_parse(flip) {
        turn = turn.then(next);
    }
    Some(turn)
}

impl Css for PositionTry {
    /// One with a name has what that sets filled in once the whole
    /// stylesheet is read.
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        let mut turn = flips(input);
        let name = input.try_parse(AnchorName::parse).ok();
        if name.is_some() && turn.is_none() {
            turn = flips(input);
        }
        if name.is_none() && turn.is_none() {
            return PositionArea::parse(input).map(Self::from);
        }
        let rule = name.map(|name| TryRule {
            name: Some(name),
            sets: Items::Static(&[]),
        });
        let turn = turn.unwrap_or_default();
        Ok(Self(Tried::Turned(rule, turn)))
    }

    fn write(&self, out: &mut String) {
        out.push_str("PositionTry::made(Tried::");
        match &self.0 {
            Tried::Area(area) => {
                out.push_str("Area(");
                area.write(out);
            }
            Tried::Turned(rule, turn) => {
                out.push_str("Turned(");
                match rule {
                    Some(TryRule { name, sets }) => {
                        out.push_str("Some(");
                        write_static(
                            "Declaration",
                            sets,
                            Declaration::write,
                            out,
                        );
                        let name = name.map_or("", AnchorName::name);
                        put!(
                            out,
                            "TryRule::new({name:?}, &ITEMS) }})"
                        );
                    }
                    None => out.push_str("None"),
                }
                put!(out, ", {turn:?}");
            }
        }
        out.push_str("))");
    }
}

impl Css for PositionTries {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if word(input, "none") {
            return Ok(Self::NONE);
        }
        Ok(input.parse_comma_separated(PositionTry::parse)?.into())
    }

    fn write(&self, out: &mut String) {
        write_static("PositionTry", self, Css::write, out);
        out.push_str("PositionTries::new(&ITEMS) }");
    }
}

impl Css for PositionVisibility {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if word(input, "always") {
            return Ok(Self::ALWAYS);
        }
        let read = |input: &mut Parser<'i, '_>| {
            known(input, "a reason to hide", |word| {
                Some(match word {
                    // What browsers had before the names were settled
                    // too.
                    "anchor-valid" | "anchors-valid" => {
                        Self::ANCHOR_VALID
                    }
                    "anchor-visible" | "anchors-visible" => {
                        Self::ANCHOR_VISIBLE
                    }
                    "no-overflow" => Self::NO_OVERFLOW,
                    _ => return None,
                })
            })
        };
        let mut all = read(input)?;
        while let Ok(next) = input.try_parse(read) {
            if all.contains(next) {
                return Err(fail(input, "this is said twice"));
            }
            all = all | next;
        }
        Ok(all)
    }

    fn write(&self, out: &mut String) {
        put!(out, "PositionVisibility::from_bits({})", self.bits());
    }
}

impl Css for InterestDelay {
    fn parse<'i>(input: &mut Parser<'i, '_>) -> Parsed<'i, Self> {
        if word(input, "normal") {
            return Ok(Self::Normal);
        }
        Time::parse(input).map(Self::Time)
    }

    fn write(&self, out: &mut String) {
        out.push_str("InterestDelay::");
        match self {
            Self::Normal => out.push_str("Normal"),
            Self::Time(time) => {
                out.push_str("Time(");
                time.write(out);
                out.push(')');
            }
        }
    }

    fn of_unit(value: f64, unit: CalcUnit) -> Option<Self> {
        Time::of_unit(value, unit).map(Self::Time)
    }

    fn is_negative(&self) -> bool {
        matches!(self, Self::Time(time) if time.is_negative())
    }
}

/// Reads `position-try`: which way to try first, if any goes before the
/// others, and the ways.
pub(super) fn shorthand<'i>(
    input: &mut Parser<'i, '_>,
    out: &mut Vec<Declaration>,
) -> Parsed<'i, ()> {
    let (order, tries) = if let Some(keyword) = keyword(input) {
        (Value::Keyword(keyword), Value::Keyword(keyword))
    } else {
        let order = input.try_parse(PositionTryOrder::parse);
        (
            Value::Is(order.unwrap_or_default()),
            Value::Is(PositionTries::parse(input)?),
        )
    };
    out.extend([
        Declaration::PositionTryOrder(order),
        Declaration::PositionTryFallbacks(tries),
    ]);
    Ok(())
}

/// Whether `css`, the value of the property `name`, asks for no more of an
/// anchor than the property takes, or what is wrong.
pub(super) fn check(
    name: &str,
    css: &str,
) -> Result<(), &'static str> {
    let css = css.to_ascii_lowercase();
    let is_inset = name.starts_with("inset")
        || matches!(name, "top" | "right" | "bottom" | "left");
    let is_size = name.starts_with("margin")
        || name.ends_with("width")
            && !name.contains("border")
            && !name.contains("outline")
            && !name.contains("bar")
        || name.ends_with("height") && name != "line-height";
    if is_inset || name.starts_with("--") {
        Ok(())
    } else if css.contains("anchor(") {
        Err("only `top`, `right`, `bottom`, `left` and `inset` take \
             `anchor()`")
    } else if css.contains("anchor-size(") && !is_size {
        Err("only sizes, margins and insets take `anchor-size()`")
    } else {
        Ok(())
    }
}

impl Reader {
    /// Reads what is in a `@position-try`.
    pub(super) fn position_try(
        &mut self,
        input: &mut Parser<'_, '_>,
    ) -> Vec<Declaration> {
        let mut body = Body {
            thick: false,
            // Neither can be in it.
            in_starting: true,
            declarations: Vec::new(),
            starting: Vec::new(),
        };
        let mut items = RuleBodyParser::new(input, &mut body);
        while let Some(item) = {
            let before = items.parser.declarations.len();
            items.next().map(|item| (item, before))
        } {
            match item {
                (Err((error, _)), _) => {
                    self.errors.push(ParseError::new(&error));
                }
                (Ok(()), before) => {
                    let set = &items.parser.declarations[before..];
                    if !set.iter().all(|set| TRIED.has(set)) {
                        let error = fail(
                            items.input,
                            "`@position-try` takes only what places a \
                             box: insets, margins, sizes, \
                             `align-self`, `justify-self`, \
                             `position-anchor` and `position-area`",
                        );
                        self.errors.push(ParseError::new(&error));
                    }
                }
            }
        }
        body.declarations
    }
}

impl ParsedSheet {
    /// Puts what each `@position-try` sets where it is named.
    pub(super) fn place_tries(
        &mut self,
        errors: &mut Vec<ParseError>,
    ) {
        let layers = self.layers.places();
        // The one that holds, as in CSS: what is in no layer goes over
        // what is, then the last does.
        let named = |name| {
            let tries = self.tries.iter().filter(|t| t.name == name);
            tries
                .max_by_key(|t| {
                    t.layer.map_or(u16::MAX, |l| layers[l])
                })
                .map(|t| &t.declarations)
        };
        for block in &mut self.blocks {
            for declaration in &mut block.declarations {
                let Declaration::PositionTryFallbacks(Value::Is(
                    tries,
                )) = declaration
                else {
                    continue;
                };
                let mut placed = tries.to_vec();
                for PositionTry(tried) in &mut placed {
                    let Tried::Turned(
                        Some(TryRule {
                            name: Some(name),
                            sets,
                        }),
                        _,
                    ) = tried
                    else {
                        continue;
                    };
                    match named(*name) {
                        Some(held) => {
                            *sets =
                                Items::Shared(held.clone().into());
                        }
                        None => errors.push(ParseError {
                            line: block.line,
                            column: 1,
                            message: format!(
                                "there is no `@position-try --{}`",
                                name.name(),
                            ),
                        }),
                    }
                }
                *tries = placed.into();
            }
        }
    }
}
