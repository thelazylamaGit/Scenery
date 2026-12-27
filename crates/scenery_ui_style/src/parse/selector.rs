//! Reading selectors. `:is()` and `:not()` are worked out here: a
//! selector with them is kept as the plain ones that together match what
//! it does, so that a running program only looks for elements, attributes,
//! classes and states.

use std::mem;
use std::ops::AddAssign;

use cssparser::{CowRcStr, Parser, ToCss, Token};

use super::{Failure, Reader, fail};
use crate::part::Part;
use crate::sheet::{PartState, PseudoElement, Relation, State};
use crate::tag::{Named, Tag};

/// The most plain selectors one may stand for. Each is a rule of its own.
const MOST: usize = 64;

/// A selector with nothing left to work out.
#[derive(Clone, Debug)]
pub(super) struct Selector {
    pub(super) subject: ParsedCompound,
    /// The part of the component `subject` is, and what it asks of it.
    pub(super) part: Option<(Part, ParsedCompound)>,
    pub(super) pseudo: Option<(PseudoElement, PartState)>,
    /// The nearest first.
    pub(super) around: Vec<(Relation, ParsedCompound)>,
    pub(super) specificity: Specificity,
}

/// What a selector asks of one node: all of it at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct ParsedCompound {
    pub(super) classes: Vec<u16>,
    pub(super) state: State,
    /// The classes it must not have.
    pub(super) not_classes: Vec<u16>,
    /// The states it must not be in, any of them.
    pub(super) not_state: State,
    /// What must be in it, each of them.
    pub(super) has: Vec<Self>,
    /// What must not be in it, any of them.
    pub(super) not_has: Vec<Self>,
}

impl ParsedCompound {
    fn class(class: u16) -> Self {
        Self {
            classes: vec![class],
            ..Self::default()
        }
    }

    fn state(state: State) -> Self {
        Self {
            state,
            ..Self::default()
        }
    }

    fn has(asked: Self) -> Self {
        Self {
            has: vec![asked],
            ..Self::default()
        }
    }

    fn not_has(asked: Self) -> Self {
        Self {
            not_has: vec![asked],
            ..Self::default()
        }
    }

    /// Whether it asks what is in a node.
    fn asks_inside(&self) -> bool {
        !self.has.is_empty() || !self.not_has.is_empty()
    }

    /// What is asked by both, unless no node can be that.
    fn and(&self, other: &Self) -> Option<Self> {
        let mut both = self.clone();
        for (all, more) in [
            (&mut both.classes, &other.classes),
            (&mut both.not_classes, &other.not_classes),
        ] {
            for class in more {
                if !all.contains(class) {
                    all.push(*class);
                }
            }
        }
        for (all, more) in [
            (&mut both.has, &other.has),
            (&mut both.not_has, &other.not_has),
        ] {
            for asked in more {
                if !all.contains(asked) {
                    all.push(asked.clone());
                }
            }
        }
        both.state |= other.state;
        both.not_state |= other.not_state;
        let can_be = !both.state.intersects(both.not_state)
            && !both
                .classes
                .iter()
                .any(|class| both.not_classes.contains(class))
            && !both.has.iter().any(|has| both.not_has.contains(has));
        can_be.then_some(both)
    }

    /// What a node may be so as not to be this: any one of these.
    fn negated(&self) -> Vec<Self> {
        let not_class = |&class: &u16| Self {
            not_classes: vec![class],
            ..Self::default()
        };
        let not_state = |state| Self {
            not_state: state,
            ..Self::default()
        };
        self.classes
            .iter()
            .map(not_class)
            .chain(self.state.each().map(not_state))
            .chain(self.not_classes.iter().copied().map(Self::class))
            .chain(self.not_state.each().map(Self::state))
            .chain(self.has.iter().cloned().map(Self::not_has))
            .chain(self.not_has.iter().cloned().map(Self::has))
            .collect()
    }
}

/// How specific a selector is, as CSS counts it. Nothing here has an ID.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord,
)]
pub(super) struct Specificity {
    /// Classes and pseudo-classes.
    pub(super) classes: usize,
    /// Elements and pseudo-elements.
    pub(super) elements: usize,
}

impl Specificity {
    const CLASS: Self = Self {
        classes: 1,
        elements: 0,
    };
    const ELEMENT: Self = Self {
        classes: 0,
        elements: 1,
    };

    /// As a rule holds it, which compares the same. More than fit count
    /// as the most that do.
    pub(super) fn packed(self) -> u8 {
        let classes = self.classes.min(0x3f) as u8;
        let elements = self.elements.min(0b11) as u8;
        classes << 2 | elements
    }
}

impl AddAssign for Specificity {
    fn add_assign(&mut self, other: Self) {
        self.classes += other.classes;
        self.elements += other.elements;
    }
}

/// One part of a selector as it is read.
struct Reading {
    /// What a node may be to match it: any one of these.
    any: Vec<ParsedCompound>,
    /// The part of a component it is for, and what that may be.
    part: Option<(Part, Vec<ParsedCompound>)>,
    pseudo: Option<(PseudoElement, PartState)>,
    specificity: Specificity,
}

impl Reading {
    /// Whether it is `::tooltip` alone, of whatever has one.
    fn is_any_tooltip(&self) -> bool {
        matches!(&self.part, Some((Part::Tooltip, _)))
            && self.any == [ParsedCompound::default()]
    }

    /// Asks for one of `any` too, of what was named last.
    fn and<'i>(
        &mut self,
        any: &[ParsedCompound],
        input: &Parser<'i, '_>,
    ) -> Result<(), Failure<'i>> {
        let asked = match &mut self.part {
            Some((_, own)) => own,
            None => &mut self.any,
        };
        let mut both = Vec::new();
        for one in &*asked {
            for other in any {
                if let Some(new) = one.and(other)
                    && !both.contains(&new)
                {
                    both.push(new);
                }
            }
        }
        if both.is_empty() {
            return Err(fail(
                input,
                "no node can match this selector: it asks for \
                 something and for its opposite",
            ));
        }
        *asked = both;
        few(asked.len(), input)
    }
}

/// Reads the name of an element, if that is next.
fn element_name<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<Option<Tag>, Failure<'i>> {
    let before = input.state();
    let at = input.current_source_location();
    let Ok(Token::Ident(name)) = input.next_including_whitespace()
    else {
        input.reset(&before);
        return Ok(None);
    };
    let tag = Tag::named(name).ok_or_else(|| {
        let all = Tag::ALL.map(|tag| format!("`{tag}`")).join(", ");
        at.new_custom_error(format!(
            "`{name}` isn't an element here; {all} are, and a class \
             starts with a dot"
        ))
    })?;
    Ok(Some(tag))
}

fn few<'i>(
    count: usize,
    input: &Parser<'i, '_>,
) -> Result<(), Failure<'i>> {
    if count <= MOST {
        return Ok(());
    }
    Err(fail(
        input,
        format!(
            "this selector's `:is()` and `:not()` stand for more than \
             {MOST} selectors without them"
        ),
    ))
}

impl Reader {
    /// Reads one selector: up to a comma, or the block. Returns the plain
    /// ones it stands for.
    pub(super) fn selector<'i>(
        &mut self,
        input: &mut Parser<'i, '_>,
    ) -> Result<Vec<Selector>, Failure<'i>> {
        input.skip_whitespace();
        let mut subject = self.compound(input)?;
        // The outermost first.
        let mut around = Vec::new();
        loop {
            // Parts end only at a space, a `>` or the end, and a space
            // means nothing beside either of the others.
            input.skip_whitespace();
            if input.is_exhausted() {
                break;
            }
            let child = input.try_parse(|i| i.expect_delim('>'));
            let relation = match child {
                Ok(()) => Relation::Child,
                Err(_) => Relation::Inside,
            };
            input.skip_whitespace();
            if subject.pseudo.is_some() || subject.part.is_some() {
                return Err(fail(
                    input,
                    "a pseudo-element must end the selector",
                ));
            }
            if !subject.any.iter().all(|part| self.can_hold(part)) {
                return Err(fail(
                    input,
                    "`:root` can only be around another part of a \
                     selector with `:has()`, and nothing else",
                ));
            }
            let next = self.compound(input)?;
            let outer = mem::replace(&mut subject, next);
            around.push((relation, outer));
        }

        if subject.is_any_tooltip()
            && let Some((_, own)) = subject.part.take()
        {
            // Found by what it is, as an element, and not by what it is of.
            subject.any = own;
            let tooltip = Named::Tag(Tag::Tooltip).numbered();
            let tooltip = self.sheet.class(&tooltip);
            subject.and(&[ParsedCompound::class(tooltip)], input)?;
        }

        let mut specificity = subject.specificity;
        for (_, part) in &around {
            specificity += part.specificity;
        }
        let Reading {
            any, part, pseudo, ..
        } = subject;
        let mut plain: Vec<_> = any
            .into_iter()
            .map(|subject| Selector {
                subject,
                part: None,
                pseudo,
                around: Vec::new(),
                specificity,
            })
            .collect();
        if let Some((part, own)) = part {
            few(plain.len() * own.len(), input)?;
            plain = plain
                .iter()
                .flat_map(|selector| {
                    own.iter().map(move |own| Selector {
                        part: Some((part, own.clone())),
                        ..selector.clone()
                    })
                })
                .collect();
        }
        for (relation, part) in around.into_iter().rev() {
            few(plain.len() * part.any.len(), input)?;
            plain = plain
                .iter()
                .flat_map(|selector| {
                    part.any.iter().map(move |outer| {
                        let mut new = selector.clone();
                        new.around.push((relation, outer.clone()));
                        new
                    })
                })
                .collect();
        }
        Ok(plain)
    }

    /// Reads classes and states written together: `.button.primary:hover`.
    fn compound<'i>(
        &mut self,
        input: &mut Parser<'i, '_>,
    ) -> Result<Reading, Failure<'i>> {
        let start = input.current_source_location();
        let part = self.simple_selectors(input)?;
        if let Some((_, own)) = &part.part {
            let only = |own: &ParsedCompound| {
                let mut classes =
                    own.classes.iter().chain(&own.not_classes);
                !own.asks_inside()
                    && !classes
                        .any(|class| self.sheet.is_filed(*class))
                    && !(own.state | own.not_state).intersects(
                        State::ROOT
                            | State::FIRST_CHILD
                            | State::LAST_CHILD,
                    )
            };
            if !own.iter().all(only) {
                return Err(start.new_custom_error(
                    "only states can follow a component's part, and \
                     not `:root`, `:first-child` or `:last-child`",
                ));
            }
        }
        if part.is_any_tooltip() {
            return Ok(part);
        }
        // Rules are looked up by a node's classes, element and attributes.
        // Only a window's root has others, and it is no component.
        let is_root = part.part.is_none()
            && part.any.iter().all(|compound| {
                compound.state.contains(State::ROOT)
                    || self.names_class(compound)
            });
        if !is_root && !self.names_classes(&part) {
            return Err(start.new_custom_error(
                "each part of a selector must name a class, an \
                 element or `[interestfor]`, and with `:is()`, \
                 whichever of it matches",
            ));
        }
        Ok(part)
    }

    /// Whether `part` names a class, an element or an attribute, whichever
    /// way it matches.
    fn names_classes(&self, part: &Reading) -> bool {
        part.any.iter().all(|compound| self.names_class(compound))
    }

    /// Whether what is in a node that is `compound` can be told when it
    /// becomes one: a window's root always is.
    fn can_hold(&self, compound: &ParsedCompound) -> bool {
        let of_root = ParsedCompound {
            has: Vec::new(),
            not_has: Vec::new(),
            ..compound.clone()
        };
        self.names_class(compound)
            || (compound.asks_inside()
                && of_root == ParsedCompound::state(State::ROOT))
    }

    fn names_class(&self, compound: &ParsedCompound) -> bool {
        let mut classes = compound.classes.iter();
        classes.any(|class| self.sheet.is_filed(*class))
    }

    fn simple_selectors<'i>(
        &mut self,
        input: &mut Parser<'i, '_>,
    ) -> Result<Reading, Failure<'i>> {
        let mut part = Reading {
            any: vec![ParsedCompound::default()],
            part: None,
            pseudo: None,
            specificity: Specificity::default(),
        };
        // Only first, as what follows would run into its name.
        if let Some(tag) = element_name(input)? {
            let tag = self.sheet.class(&Named::Tag(tag).numbered());
            part.and(&[ParsedCompound::class(tag)], input)?;
            part.specificity += Specificity::ELEMENT;
        }
        loop {
            let before = input.state();
            let at = input.current_source_location();
            let token = input.next_including_whitespace().cloned();
            match token {
                Ok(Token::Delim('.'))
                    if part.pseudo.is_none()
                        && part.part.is_none() =>
                {
                    let name = next_name(input)?;
                    let class = self.sheet.class(&name);
                    part.and(&[ParsedCompound::class(class)], input)?;
                    part.specificity += Specificity::CLASS;
                }
                Ok(Token::SquareBracketBlock)
                    if part.pseudo.is_none()
                        && part.part.is_none() =>
                {
                    let named =
                        input.parse_nested_block(attribute)?;
                    let named = self.sheet.class(&named.numbered());
                    part.and(&[ParsedCompound::class(named)], input)?;
                    part.specificity += Specificity::CLASS;
                }
                Ok(Token::Colon) => {
                    let doubled =
                        input.try_parse(|input| {
                            match input.next_including_whitespace() {
                                Ok(Token::Colon) => Ok(()),
                                _ => Err(()),
                            }
                        });
                    if doubled.is_ok() {
                        match pseudo_element(input)? {
                            Element::Part(of) => {
                                part.enter(of, input)?;
                            }
                            Element::Painted(pseudo) => {
                                part.follow(pseudo, input)?;
                            }
                        }
                        part.specificity += Specificity::ELEMENT;
                    } else {
                        self.pseudo_class(&mut part, input)?;
                    }
                }
                Ok(Token::WhiteSpace(_) | Token::Delim('>'))
                | Err(_) => {
                    input.reset(&before);
                    return Ok(part);
                }
                Ok(token) => {
                    return Err(at.new_custom_error(format!(
                        "`{}` isn't supported here in a selector, \
                         which is made of elements, classes, states, \
                         `[interestfor]`, spaces and `>`",
                        token.to_css_string()
                    )));
                }
            }
        }
    }

    /// Reads what follows a `:`, and adds it to `part`.
    fn pseudo_class<'i>(
        &mut self,
        part: &mut Reading,
        input: &mut Parser<'i, '_>,
    ) -> Result<(), Failure<'i>> {
        let at = input.current_source_location();
        let name = match input.next_including_whitespace()?.clone() {
            Token::Ident(name) => name,
            Token::Function(name) => {
                return self.function(&name, part, input);
            }
            token => {
                return Err(at.new_unexpected_token_error(token));
            }
        };
        part.specificity += Specificity::CLASS;
        if let Some((pseudo, states)) = &mut part.pseudo {
            if *pseudo == PseudoElement::Backdrop {
                return Err(at.new_custom_error(
                    "nothing can follow `::backdrop`",
                ));
            }
            states.0 |= part_state(&name).ok_or_else(|| {
                at.new_custom_error(format!(
                    "unknown scrollbar state :{name}"
                ))
            })?;
            return Ok(());
        }
        let state = pseudo_class(&name).ok_or_else(|| {
            at.new_custom_error(format!(
                "`:{name}` isn't supported; `:hover`, `:active`, \
                 `:focus-visible`, `:disabled`, `:first-child`, \
                 `:last-child`, `:root`, `:popover-open`, `:open`, \
                 `:modal`, `:interest-source`, `:interest-target`, \
                 `:state()`, `:is()`, `:not()` and `:has()` are"
            ))
        })?;
        part.and(&[ParsedCompound::state(state)], input)
    }

    /// Reads what is in `:is()`, `:not()`, `:has()` or `:state()`, up to its
    /// end, and adds it to `part`.
    fn function<'i>(
        &mut self,
        name: &str,
        part: &mut Reading,
        input: &mut Parser<'i, '_>,
    ) -> Result<(), Failure<'i>> {
        let is_not = name.eq_ignore_ascii_case("not");
        let is_state = name.eq_ignore_ascii_case("state");
        let is_has = name.eq_ignore_ascii_case("has");
        if !is_not
            && !is_has
            && !is_state
            && !name.eq_ignore_ascii_case("is")
        {
            return Err(fail(
                input,
                format!(
                    "`:{name}()` isn't supported; `:is()`, `:not()`, \
                     `:has()` and `:state()` are"
                ),
            ));
        }
        if part.pseudo.is_some() {
            return Err(fail(
                input,
                format!(
                    "`:{name}()` can't follow what isn't a node, such \
                     as a scrollbar or a backdrop"
                ),
            ));
        }
        if is_state {
            let state = input.parse_nested_block(|input| {
                Ok(input.expect_ident_cloned()?)
            })?;
            let state = self.sheet.class(&format!(":state({state})"));
            part.specificity += Specificity::CLASS;
            return part.and(&[ParsedCompound::class(state)], input);
        }
        let listed = input.parse_nested_block(|input| {
            input.parse_comma_separated(|input| self.argument(input))
        })?;
        // As the most specific in it, whichever matches.
        part.specificity += listed
            .iter()
            .map(|argument| argument.specificity)
            .max()
            .unwrap_or_default();
        if is_not {
            // Not one of them: each in turn isn't so.
            for one in listed.iter().flat_map(|a| &a.any) {
                part.and(&one.negated(), input)?;
            }
            return Ok(());
        }
        let any: Vec<_> =
            listed.into_iter().flat_map(|a| a.any).collect();
        few(any.len(), input)?;
        if is_has {
            if any.iter().any(ParsedCompound::asks_inside) {
                return Err(fail(
                    input,
                    "`:has()` can't be in another",
                ));
            }
            let any: Vec<_> =
                any.into_iter().map(ParsedCompound::has).collect();
            return part.and(&any, input);
        }
        part.and(&any, input)
    }

    /// Reads one of what `:is()`, `:not()` or `:has()` lists.
    fn argument<'i>(
        &mut self,
        input: &mut Parser<'i, '_>,
    ) -> Result<Reading, Failure<'i>> {
        input.skip_whitespace();
        if input.is_exhausted() {
            return Err(fail(input, "a selector is missing here"));
        }
        let part = self.simple_selectors(input)?;
        input.skip_whitespace();
        if part.pseudo.is_some()
            || part.part.is_some()
            || !input.is_exhausted()
        {
            return Err(fail(
                input,
                "`:is()`, `:not()` and `:has()` take only classes and \
                 states of one node",
            ));
        }
        Ok(part)
    }
}

/// What a `::` names.
enum Element {
    /// A node of its own, which is a component's part.
    Part(Part),
    /// Something a node paints besides itself.
    Painted(PseudoElement),
}

impl Reading {
    /// Has the selector be for the `part` of what it was for.
    fn enter<'i>(
        &mut self,
        part: Part,
        input: &Parser<'i, '_>,
    ) -> Result<(), Failure<'i>> {
        if self.part.is_some() || self.pseudo.is_some() {
            return Err(fail(
                input,
                "a component's part can't follow a pseudo-element",
            ));
        }
        self.part = Some((part, vec![ParsedCompound::default()]));
        Ok(())
    }

    /// Has the selector be for the `pseudo` of what it was for.
    fn follow<'i>(
        &mut self,
        pseudo: PseudoElement,
        input: &Parser<'i, '_>,
    ) -> Result<(), Failure<'i>> {
        let states = match self.pseudo {
            None => PartState::default(),
            // `::scrollbar:hover::scrollbar-thumb`: a part, by the state
            // of the bar it is in.
            Some((PseudoElement::Scrollbar, states))
                if !matches!(
                    pseudo,
                    PseudoElement::Scrollbar
                        | PseudoElement::Backdrop
                ) =>
            {
                states.of_bar()
            }
            Some(_) => {
                return Err(fail(
                    input,
                    "only a scrollbar's parts can follow a \
                     pseudo-element, and only `::scrollbar`",
                ));
            }
        };
        self.pseudo = Some((pseudo, states));
        Ok(())
    }
}

/// Reads a name, directly after the `.` or `:` before it.
fn next_name<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<CowRcStr<'i>, Failure<'i>> {
    let at = input.current_source_location();
    match input.next_including_whitespace()?.clone() {
        Token::Ident(name) => Ok(name),
        token => Err(at.new_unexpected_token_error(token)),
    }
}

/// Reads what is in `[]`.
fn attribute<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<Named, Failure<'i>> {
    let at = input.current_source_location();
    let name = input.expect_ident_cloned()?;
    if name.eq_ignore_ascii_case("interestfor")
        && input.is_exhausted()
    {
        return Ok(Named::InterestFor);
    }
    Err(at.new_custom_error(
        "only `[interestfor]` is supported of attributes, without a \
         value",
    ))
}

/// Reads what follows a `::`.
fn pseudo_element<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<Element, Failure<'i>> {
    let at = input.current_source_location();
    let name = match input.next_including_whitespace()?.clone() {
        Token::Ident(name) => name,
        Token::Function(name) => {
            return input
                .parse_nested_block(|input| part_of(&name, input))
                .map(Element::Part);
        }
        token => return Err(at.new_unexpected_token_error(token)),
    };
    let part = match name.to_ascii_lowercase().as_str() {
        "checkmark" => Some(Part::Checkmark),
        "tooltip" => Some(Part::Tooltip),
        "slider-track" => Some(Part::SliderTrack),
        "slider-fill" => Some(Part::SliderFill),
        "slider-fill-over" => Some(Part::SliderFillOver),
        "slider-thumb" => Some(Part::SliderThumb(0)),
        "slider-segment" => Some(Part::SliderSegment(0)),
        "slider-tick" => Some(Part::SliderTick),
        "slider-tick-label" => Some(Part::SliderTickLabel),
        _ => None,
    };
    if let Some(part) = part {
        return Ok(Element::Part(part));
    }
    Ok(Element::Painted(match name.to_ascii_lowercase().as_str() {
        "scrollbar" => PseudoElement::Scrollbar,
        "scrollbar-thumb" => PseudoElement::ScrollbarThumb,
        "scrollbar-track" => PseudoElement::ScrollbarTrack,
        "scrollbar-button" => PseudoElement::ScrollbarButton,
        "backdrop" => PseudoElement::Backdrop,
        _ => {
            return Err(fail(
                input,
                format!("unknown pseudo-element ::{name}"),
            ));
        }
    }))
}

/// Reads what is in `::part(area)` or `::slider-thumb(2)`.
fn part_of<'i>(
    name: &str,
    input: &mut Parser<'i, '_>,
) -> Result<Part, Failure<'i>> {
    if name.eq_ignore_ascii_case("part") {
        let part = input.expect_ident_cloned()?;
        if !input.is_exhausted() {
            return Err(fail(
                input,
                "`::part()` takes one name: a node is one part",
            ));
        }
        // Read while compiling, or into a sheet that is never freed.
        return Ok(Part::Named(String::from(&*part).leak()));
    }
    let part = if name.eq_ignore_ascii_case("slider-thumb") {
        Part::SliderThumb
    } else if name.eq_ignore_ascii_case("slider-segment") {
        Part::SliderSegment
    } else {
        return Err(fail(
            input,
            format!(
                "`::{name}()` isn't supported; `::part()`, \
                 `::slider-thumb()` and `::slider-segment()` are"
            ),
        ));
    };
    if input.try_parse(|input| input.expect_delim('*')).is_ok() {
        return Ok(part(0));
    }
    let at = input.current_source_location();
    let number = input.expect_integer()?;
    match u16::try_from(number) {
        Ok(number @ 1..) => Ok(part(number)),
        _ => Err(at.new_custom_error(format!(
            "`::{name}()` counts from 1, or is `*` for all"
        ))),
    }
}

fn part_state(name: &str) -> Option<u8> {
    Some(match name.to_ascii_lowercase().as_str() {
        "hover" => PartState::HOVER,
        "active" => PartState::ACTIVE,
        "scrolling" => PartState::SCROLLING,
        "horizontal" => PartState::HORIZONTAL,
        "vertical" => PartState::VERTICAL,
        _ => return None,
    })
}

fn pseudo_class(name: &str) -> Option<State> {
    Some(match name.to_ascii_lowercase().as_str() {
        "hover" => State::HOVER,
        "active" => State::ACTIVE,
        "focus-visible" => State::FOCUS_VISIBLE,
        "disabled" => State::DISABLED,
        "first-child" => State::FIRST_CHILD,
        "last-child" => State::LAST_CHILD,
        "root" => State::ROOT,
        "popover-open" => State::POPOVER_OPEN,
        "open" => State::OPEN,
        "modal" => State::MODAL,
        "interest-source" => State::INTEREST_SOURCE,
        "interest-target" => State::INTEREST_TARGET,
        "checked" => State::CHECKED,
        "indeterminate" => State::INDETERMINATE,
        _ => return None,
    })
}
