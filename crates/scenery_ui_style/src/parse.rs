//! Reading stylesheets: CSS text to rules, and rules to the Rust the
//! macros write. `cssparser` finds the tokens, blocks and declarations;
//! what they mean is here.

use std::error::Error;
use std::fmt;
use std::mem;

use cssparser::{
    AtRuleParser, BasicParseErrorKind, CowRcStr, DeclarationParser,
    ParseErrorKind, Parser, ParserInput, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser,
    StyleSheetParser, ToCss,
};

use crate::property::Declaration;
use crate::sheet::{Media, PseudoElement};
use crate::tag::Named;
use crate::{AnchorName, Extent, Length, Value};

mod anchor;
mod calc;
mod declaration;
mod gradient;
mod layer;
mod selector;
#[cfg(test)]
mod tests;
mod transition;
mod value;
mod write;

pub(crate) use declaration::signed;
use layer::{LayerName, Layers};
use selector::Selector;
pub(crate) use value::{Css, parse_word, reads_words};

/// Why something couldn't be read, before its place is worked out.
pub(crate) type Failure<'i> = cssparser::ParseError<'i, String>;

fn fail<'i>(
    input: &Parser<'i, '_>,
    message: impl Into<String>,
) -> Failure<'i> {
    let message: String = message.into();
    input.new_custom_error(message)
}

/// A mistake in a stylesheet, or something in it that isn't supported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// The line it is on, from 1.
    pub line: u32,
    /// The column it is at, from 1.
    pub column: u32,
    /// What is wrong.
    pub message: String,
}

impl ParseError {
    fn new(failure: &Failure<'_>) -> Self {
        let message = match &failure.kind {
            ParseErrorKind::Custom(message) => message.clone(),
            ParseErrorKind::Basic(kind) => match kind {
                BasicParseErrorKind::UnexpectedToken(token) => {
                    format!(
                        "didn't expect `{}`",
                        token.to_css_string()
                    )
                }
                BasicParseErrorKind::EndOfInput => {
                    "something is missing before the end".into()
                }
                BasicParseErrorKind::AtRuleInvalid(name) => {
                    format!("`@{name}` isn't supported")
                }
                BasicParseErrorKind::AtRuleBodyInvalid
                | BasicParseErrorKind::QualifiedRuleInvalid => {
                    "this isn't a rule: `.class { property: value; }`"
                        .into()
                }
            },
        };
        Self {
            line: failure.location.line + 1,
            column: failure.location.column,
            message,
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            line,
            column,
            message,
        } = self;
        write!(f, "{line}:{column}: {message}")
    }
}

impl Error for ParseError {}

/// A stylesheet as read, to be [written](Self::write) as Rust.
#[derive(Debug, Default)]
pub struct ParsedSheet {
    classes: Vec<ParsedClass>,
    rules: Vec<ParsedRule>,
    blocks: Vec<ParsedBlock>,
    layers: Layers,
    tries: Vec<ParsedTry>,
}

#[derive(Debug)]
struct ParsedClass {
    name: String,
    /// The CSS of every rule that names it.
    css: String,
}

#[derive(Debug)]
struct ParsedRule {
    selector: Selector,
    /// The selector as written, and the line it is on.
    written: (String, u32),
    media: Media,
    /// Whether it is in `@starting-style`.
    starting: bool,
    /// The `@layer` it is in, of its sheet's.
    layer: Option<usize>,
    /// What it sets, of its sheet's.
    block: usize,
}

/// What is between a rule's braces: held once, however many rules its
/// selectors come to.
#[derive(Debug)]
struct ParsedBlock {
    declarations: Vec<Declaration>,
    /// The line its first selector is on.
    line: u32,
}

/// A `@position-try`.
#[derive(Debug)]
struct ParsedTry {
    name: AnchorName,
    layer: Option<usize>,
    declarations: Vec<Declaration>,
}

impl ParsedSheet {
    /// Reads `css`.
    ///
    /// # Errors
    ///
    /// Everything wrong with it, in order: reading goes on after each.
    pub fn parse(css: &str) -> Result<Self, Vec<ParseError>> {
        Self::default().read(css)
    }

    /// What `name: value` declares, for a style changed while a program
    /// runs.
    ///
    /// # Errors
    ///
    /// What is wrong with it.
    #[cfg(feature = "devtools")]
    #[doc(hidden)]
    pub fn declarations(
        name: &str,
        value: &str,
    ) -> Result<Vec<Declaration>, String> {
        let css = format!(".a {{ {name}: {value}\n}}");
        let sheet = Self::parse(&css).map_err(|errors| {
            let messages = errors.into_iter().map(|e| e.message);
            messages.collect::<Vec<_>>().join("; ")
        })?;
        // The value may have ended the rule and begun another.
        let mut blocks = sheet.blocks.into_iter();
        match (blocks.next(), blocks.next()) {
            (Some(block), None) if !block.declarations.is_empty() => {
                Ok(block.declarations)
            }
            _ => Err(format!("`{value}` isn't one value")),
        }
    }

    /// Reads `css`, whose classes called `names` are numbered as they
    /// are there, whether or not it still has them.
    #[cfg(feature = "replace")]
    pub(crate) fn parse_again<'a>(
        css: &str,
        names: impl Iterator<Item = &'a str>,
    ) -> Result<Self, Vec<ParseError>> {
        let mut sheet = Self::default();
        for name in names {
            sheet.class(name);
        }
        sheet.read(css)
    }

    /// Adds the rules in `css` to this.
    fn read(self, css: &str) -> Result<Self, Vec<ParseError>> {
        let mut input = ParserInput::new(css);
        let mut input = Parser::new(&mut input);
        let mut reader = Reader {
            sheet: self,
            media: (Media::ALL, String::new()),
            starting: false,
            layer: None,
            errors: Vec::new(),
        };
        reader.read_rules(&mut input);
        let Reader {
            mut sheet,
            mut errors,
            ..
        } = reader;
        sheet.place_tries(&mut errors);
        if errors.is_empty() {
            Ok(sheet)
        } else {
            errors.sort_by_key(|e| (e.line, e.column));
            Err(errors)
        }
    }

    /// Adds what a rule sets, whose first selector is on `line`. Returns
    /// its number.
    fn block(
        &mut self,
        declarations: Vec<Declaration>,
        line: u32,
    ) -> usize {
        self.blocks.push(ParsedBlock { declarations, line });
        self.blocks.len() - 1
    }

    /// The number of the class called `name`, new or not, or of the state
    /// if it is `:state(..)`, or of what else is [`Named`] so.
    fn class(&mut self, name: &str) -> u16 {
        let at = self.classes.iter().position(|c| c.name == name);
        let at = at.unwrap_or_else(|| {
            self.classes.push(ParsedClass {
                name: name.into(),
                css: String::new(),
            });
            self.classes.len() - 1
        });
        u16::try_from(at).expect("no stylesheet has 65536 classes")
    }
}

/// How a `:state()` is numbered among classes: under a name none can
/// have.
fn is_state(name: &str) -> bool {
    name.starts_with(':')
}

/// Whether `name` is how something [`Named`] is numbered among classes.
fn is_named(name: &str) -> bool {
    Named::from_numbered(name).is_some()
}

struct Reader {
    sheet: ParsedSheet,
    /// The `@media` being read, and how it was written.
    media: (Media, String),
    /// Whether an `@starting-style` is.
    starting: bool,
    /// The `@layer` being read.
    layer: Option<usize>,
    errors: Vec<ParseError>,
}

impl Reader {
    fn read_rules(&mut self, input: &mut Parser<'_, '_>) {
        let mut errors = Vec::new();
        for rule in StyleSheetParser::new(input, self) {
            if let Err((error, _)) = rule {
                errors.push(ParseError::new(&error));
            }
        }
        self.errors.append(&mut errors);
    }
}

impl<'i> QualifiedRuleParser<'i> for Reader {
    /// The selectors, each with it as written and its line.
    type Prelude = Vec<(Selector, (String, u32))>;
    type QualifiedRule = ();
    type Error = String;

    fn parse_prelude<'t>(
        &mut self,
        input: &mut Parser<'i, 't>,
    ) -> Result<Self::Prelude, Failure<'i>> {
        let listed = input.parse_comma_separated(|input| {
            input.skip_whitespace();
            let line = input.current_source_location().line + 1;
            let start = input.position();
            let plain = self.selector(input)?;
            let written: String =
                input.slice_from(start).trim().into();
            Ok(plain.into_iter().map(move |selector| {
                (selector, (written.clone(), line))
            }))
        })?;
        Ok(listed.into_iter().flatten().collect())
    }

    fn parse_block<'t>(
        &mut self,
        selectors: Self::Prelude,
        start: &ParserState,
        input: &mut Parser<'i, 't>,
    ) -> Result<(), Failure<'i>> {
        let mut body = Body {
            thick: selectors.iter().all(|(s, _)| {
                matches!(
                    s.pseudo,
                    Some((
                        PseudoElement::Scrollbar
                            | PseudoElement::ScrollbarThumb,
                        _
                    ))
                )
            }),
            in_starting: self.starting,
            declarations: Vec::new(),
            starting: Vec::new(),
        };
        for item in RuleBodyParser::new(input, &mut body) {
            if let Err((error, _)) = item {
                self.errors.push(ParseError::new(&error));
            }
        }
        let starts = self.starting || !body.starting.is_empty();
        let on_part = selectors.iter().any(|(s, _)| match s.pseudo {
            None | Some((PseudoElement::Backdrop, _)) => false,
            Some(_) => true,
        });
        if starts && on_part {
            return Err(fail(
                input,
                "a scrollbar's parts have no `@starting-style`",
            ));
        }
        let css = input.slice_from(start.position());
        let mut css = format!("{css}}}\n");
        if self.starting {
            css = format!("@starting-style {{\n{css}}}\n");
        }
        let (media, condition) = &self.media;
        if *media != Media::ALL {
            css = format!("@media {condition} {{\n{css}}}\n");
        }
        css = self.sheet.layers.around(self.layer, css);
        let line =
            selectors.first().map_or(0, |(_, (_, line))| *line);
        let block = self.sheet.block(body.declarations, line);
        let starting_block = (!body.starting.is_empty())
            .then(|| self.sheet.block(body.starting, line));
        for (selector, written) in selectors {
            let around = selector.around.iter().map(|(_, part)| part);
            for part in around.chain([&selector.subject]) {
                let named = part.classes.iter();
                for &class in named.chain(&part.not_classes) {
                    let class =
                        &mut self.sheet.classes[usize::from(class)];
                    if !class.css.ends_with(&css) {
                        class.css.push_str(&css);
                    }
                }
            }
            let nested = starting_block.map(|block| ParsedRule {
                selector: selector.clone(),
                written: written.clone(),
                media: *media,
                starting: true,
                layer: self.layer,
                block,
            });
            self.sheet.rules.push(ParsedRule {
                selector,
                written,
                media: *media,
                starting: self.starting,
                layer: self.layer,
                block,
            });
            self.sheet.rules.extend(nested);
        }
        Ok(())
    }
}

/// An at-rule, as read up to its block or its end.
enum Around {
    /// `@media`, and what it asks as it was written.
    Media(Media, String),
    /// `@starting-style`.
    Starting,
    /// `@position-try`, and its name, which has declarations in it.
    Try(AnchorName),
    /// `@layer`, and the names it gives.
    Layer(Vec<LayerName>),
}

impl<'i> AtRuleParser<'i> for Reader {
    type Prelude = Around;
    type AtRule = ();
    type Error = String;

    fn parse_prelude<'t>(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i, 't>,
    ) -> Result<Self::Prelude, Failure<'i>> {
        if name.eq_ignore_ascii_case(STARTING) {
            return Ok(Around::Starting);
        }
        if name.eq_ignore_ascii_case("position-try") {
            if self.starting || self.media.0 != Media::ALL {
                return Err(fail(
                    input,
                    "`@position-try` inside another at-rule isn't \
                     supported",
                ));
            }
            return AnchorName::parse(input).map(Around::Try);
        }
        if name.eq_ignore_ascii_case("layer") {
            return layer::names(input).map(Around::Layer);
        }
        if !name.eq_ignore_ascii_case("media") {
            return Err(input.new_error(
                BasicParseErrorKind::AtRuleInvalid(name),
            ));
        }
        input.skip_whitespace();
        let start = input.position();
        let media = parse_media(input)?;
        let written = input.slice_from(start).trim().into();
        Ok(Around::Media(media, written))
    }

    /// `@layer base, theme;`, which only gives their order.
    fn rule_without_block(
        &mut self,
        prelude: Around,
        _: &ParserState,
    ) -> Result<(), ()> {
        match prelude {
            Around::Layer(names) if !names.is_empty() => {
                for name in names {
                    self.sheet.layers.get(self.layer, &name);
                }
                Ok(())
            }
            _ => Err(()),
        }
    }

    fn parse_block<'t>(
        &mut self,
        around: Around,
        _: &ParserState,
        input: &mut Parser<'i, 't>,
    ) -> Result<(), Failure<'i>> {
        let (media, written) = match around {
            Around::Media(media, written) => (media, written),
            Around::Starting => {
                let outer = mem::replace(&mut self.starting, true);
                self.read_rules(input);
                self.starting = outer;
                return Ok(());
            }
            Around::Try(name) => {
                let declarations = self.position_try(input);
                self.sheet.tries.push(ParsedTry {
                    name,
                    layer: self.layer,
                    declarations,
                });
                return Ok(());
            }
            Around::Layer(names) => {
                let name = match &names[..] {
                    [] => &LayerName::new(),
                    [name] => name,
                    _ => {
                        return Err(fail(
                            input,
                            "a `@layer` with rules in it has one name",
                        ));
                    }
                };
                let inner = self.sheet.layers.get(self.layer, name);
                let outer = mem::replace(&mut self.layer, inner);
                self.read_rules(input);
                self.layer = outer;
                return Ok(());
            }
        };
        if self.media.0 != Media::ALL {
            return Err(fail(
                input,
                "`@media` inside another isn't supported; join them \
                 with `and`",
            ));
        }
        self.media = (media, written);
        self.read_rules(input);
        self.media = (Media::ALL, String::new());
        Ok(())
    }
}

/// Reads `(min-width: 600px) and (prefers-reduced-motion: reduce)`.
fn parse_media<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<Media, Failure<'i>> {
    let mut media = Media::ALL;
    loop {
        input.expect_parenthesis_block()?;
        input.parse_nested_block(|input| {
            let at = input.current_source_location();
            let name = input.expect_ident_cloned()?;
            if name.eq_ignore_ascii_case("prefers-reduced-motion") {
                let reduced = parse_reduced_motion(input)?;
                if media.reduced_motion == Some(!reduced) {
                    // Both at once never are.
                    media.max_width = f64::NEG_INFINITY;
                }
                media.reduced_motion = Some(reduced);
                return Ok(());
            }
            let is_min = name.eq_ignore_ascii_case("min-width");
            if !is_min && !name.eq_ignore_ascii_case("max-width") {
                return Err(at.new_custom_error(format!(
                    "`{name}` isn't supported; `min-width`, \
                     `max-width` and `prefers-reduced-motion` are"
                )));
            }
            input.expect_colon()?;
            let width = signed::<Length>("width", input)?;
            let width = width.in_initial_font();
            if is_min {
                media.min_width = media.min_width.max(width);
            } else {
                media.max_width = media.max_width.min(width);
            }
            Ok(())
        })?;
        if input.is_exhausted() {
            return Ok(media);
        }
        input.expect_ident_matching("and")?;
    }
}

/// Reads what follows `prefers-reduced-motion`: whether it asks that the
/// user wants less, as it does with no value.
fn parse_reduced_motion<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<bool, Failure<'i>> {
    if input.is_exhausted() {
        return Ok(true);
    }
    input.expect_colon()?;
    let at = input.current_source_location();
    let value = input.expect_ident_cloned()?;
    if value.eq_ignore_ascii_case("reduce") {
        Ok(true)
    } else if value.eq_ignore_ascii_case("no-preference") {
        Ok(false)
    } else {
        Err(at.new_custom_error(format!(
            "`prefers-reduced-motion` is `reduce` or \
             `no-preference`, not `{value}`"
        )))
    }
}

/// What is between a rule's braces.
struct Body {
    /// Whether all it styles has a `thickness`.
    thick: bool,
    /// Whether it is in `@starting-style`, which then can't be in it.
    in_starting: bool,
    declarations: Vec<Declaration>,
    /// What an `@starting-style` in it sets.
    starting: Vec<Declaration>,
}

impl<'i> DeclarationParser<'i> for Body {
    type Declaration = ();
    type Error = String;

    fn parse_value<'t>(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i, 't>,
        start: &ParserState,
    ) -> Result<(), Failure<'i>> {
        if self.thick && name.eq_ignore_ascii_case("thickness") {
            // Reuse width's interpolation without accepting percentages
            // or auto. A painted part has no containing layout box.
            let length = signed::<Value<Length>>(&name, input)?;
            self.declarations.push(Declaration::Width(
                match length {
                    Value::Is(px) => Value::Is(Extent::Length(px)),
                    Value::Var(var, fallback) => {
                        Value::Var(var, fallback.map(Extent::Length))
                    }
                    // Lengths fall back on others as calculations.
                    Value::VarOr(..) => return Err(fail(input, "")),
                    Value::Calc(calc) => Value::Calc(calc),
                    Value::Keyword(keyword) => {
                        Value::Keyword(keyword)
                    }
                },
            ));
        } else {
            if !declaration::is_supported(&name) {
                return Err(start
                    .source_location()
                    .new_custom_error(declaration::unsupported(
                        &name,
                    )));
            }
            declaration::parse(&name, input, &mut self.declarations)?;
        }
        input.skip_whitespace();
        let at = input.current_source_location();
        if input.try_parse(cssparser::parse_important).is_ok() {
            return Err(
                at.new_custom_error("`!important` isn't supported")
            );
        }
        Ok(input.expect_exhausted()?)
    }
}

impl<'i> QualifiedRuleParser<'i> for Body {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = String;

    fn parse_prelude<'t>(
        &mut self,
        input: &mut Parser<'i, 't>,
    ) -> Result<(), Failure<'i>> {
        Err(fail(input, "rules inside rules aren't supported"))
    }
}

/// `@starting-style`'s name.
const STARTING: &str = "starting-style";

/// `@starting-style` in a rule, for what the rule is for.
impl<'i> AtRuleParser<'i> for Body {
    type Prelude = ();
    type AtRule = ();
    type Error = String;

    fn parse_prelude<'t>(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i, 't>,
    ) -> Result<(), Failure<'i>> {
        if name.eq_ignore_ascii_case(STARTING) && !self.in_starting {
            Ok(())
        } else {
            Err(input
                .new_error(BasicParseErrorKind::AtRuleInvalid(name)))
        }
    }

    fn parse_block<'t>(
        &mut self,
        (): (),
        _: &ParserState,
        input: &mut Parser<'i, 't>,
    ) -> Result<(), Failure<'i>> {
        let mut body = Self {
            thick: self.thick,
            in_starting: true,
            declarations: Vec::new(),
            starting: Vec::new(),
        };
        // As in CSS, one mistake leaves out what it is in.
        for item in RuleBodyParser::new(input, &mut body) {
            item.map_err(|(error, _)| error)?;
        }
        self.starting.append(&mut body.declarations);
        Ok(())
    }
}

impl RuleBodyItemParser<'_, (), String> for Body {
    fn parse_declarations(&self) -> bool {
        true
    }

    /// So that a rule here is reported as what it is.
    fn parse_qualified(&self) -> bool {
        true
    }
}
