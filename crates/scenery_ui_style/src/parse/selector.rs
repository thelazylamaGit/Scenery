//! Reading selectors. `:is()` and `:not()` are worked out here: a
//! selector with them is kept as the plain ones that together match what
//! it does, so that a running program only looks for classes and states.

use std::mem;
use std::ops::AddAssign;

use cssparser::{CowRcStr, Parser, ToCss, Token};

use super::{Failure, Reader, fail};
use crate::sheet::{PartState, PseudoElement, Relation, State};

/// The most plain selectors one may stand for. Each is a rule of its own.
const MOST: usize = 64;

/// A selector with nothing left to work out.
#[derive(Clone, Debug)]
pub(super) struct Selector {
    pub(super) subject: ParsedCompound,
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
        both.state |= other.state;
        both.not_state |= other.not_state;
        let can_be = !both.state.intersects(both.not_state)
            && !both
                .classes
                .iter()
                .any(|class| both.not_classes.contains(class));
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
    /// Pseudo-elements.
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
struct Part {
    /// What a node may be to match it: any one of these.
    any: Vec<ParsedCompound>,
    pseudo: Option<(PseudoElement, PartState)>,
    specificity: Specificity,
}

impl Part {
    /// Asks for one of `any` too.
    fn and<'i>(
        &mut self,
        any: &[ParsedCompound],
        input: &Parser<'i, '_>,
    ) -> Result<(), Failure<'i>> {
        let mut both = Vec::new();
        for one in &self.any {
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
        self.any = both;
        few(self.any.len(), input)
    }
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
            if subject.pseudo.is_some() {
                return Err(fail(
                    input,
                    "a pseudo-element must end the selector",
                ));
            }
            if subject.any.iter().any(|c| c.classes.is_empty()) {
                return Err(fail(
                    input,
                    "`:root` can't be around another part of a \
                     selector",
                ));
            }
            let next = self.compound(input)?;
            let outer = mem::replace(&mut subject, next);
            around.push((relation, outer));
        }

        let mut specificity = subject.specificity;
        for (_, part) in &around {
            specificity += part.specificity;
        }
        let pseudo = subject.pseudo;
        let mut plain: Vec<_> = subject
            .any
            .into_iter()
            .map(|subject| Selector {
                subject,
                pseudo,
                around: Vec::new(),
                specificity,
            })
            .collect();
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
    ) -> Result<Part, Failure<'i>> {
        let start = input.current_source_location();
        let part = self.simple_selectors(input)?;
        // Rules are looked up by a node's classes.
        let named = part.any.iter().all(|compound| {
            !compound.classes.is_empty()
                || compound.state.contains(State::ROOT)
        });
        if !named {
            return Err(start.new_custom_error(
                "each part of a selector must name a class, and with \
                 `:is()`, whichever of it matches",
            ));
        }
        Ok(part)
    }

    fn simple_selectors<'i>(
        &mut self,
        input: &mut Parser<'i, '_>,
    ) -> Result<Part, Failure<'i>> {
        let mut part = Part {
            any: vec![ParsedCompound::default()],
            pseudo: None,
            specificity: Specificity::default(),
        };
        loop {
            let before = input.state();
            let at = input.current_source_location();
            let token = input.next_including_whitespace().cloned();
            match token {
                Ok(Token::Delim('.')) if part.pseudo.is_none() => {
                    let name = next_name(input)?;
                    let class = self.sheet.class(&name);
                    part.and(&[ParsedCompound::class(class)], input)?;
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
                        part.follow(pseudo_element(input)?, input)?;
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
                        "`{}` isn't supported in a selector, which \
                         is made of classes, states, spaces and `>`",
                        token.to_css_string()
                    )));
                }
            }
        }
    }

    /// Reads what follows a `:`, and adds it to `part`.
    fn pseudo_class<'i>(
        &mut self,
        part: &mut Part,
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
                 `:is()` and `:not()` are"
            ))
        })?;
        part.and(&[ParsedCompound::state(state)], input)
    }

    /// Reads what is in `:is()` or `:not()`, up to its end, and adds it to
    /// `part`.
    fn function<'i>(
        &mut self,
        name: &str,
        part: &mut Part,
        input: &mut Parser<'i, '_>,
    ) -> Result<(), Failure<'i>> {
        let is_not = name.eq_ignore_ascii_case("not");
        if !is_not && !name.eq_ignore_ascii_case("is") {
            return Err(fail(
                input,
                format!(
                    "`:{name}()` isn't supported; `:is()` and \
                     `:not()` are"
                ),
            ));
        }
        if part.pseudo.is_some() {
            return Err(fail(
                input,
                "`:is()` and `:not()` can't follow a pseudo-element",
            ));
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
        part.and(&any, input)
    }

    /// Reads one of what `:is()` or `:not()` lists.
    fn argument<'i>(
        &mut self,
        input: &mut Parser<'i, '_>,
    ) -> Result<Part, Failure<'i>> {
        input.skip_whitespace();
        if input.is_exhausted() {
            return Err(fail(input, "a selector is missing here"));
        }
        let part = self.simple_selectors(input)?;
        input.skip_whitespace();
        if part.pseudo.is_some() || !input.is_exhausted() {
            return Err(fail(
                input,
                "`:is()` and `:not()` take only classes and states of \
                 one node",
            ));
        }
        Ok(part)
    }
}

impl Part {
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

fn pseudo_element<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<PseudoElement, Failure<'i>> {
    let name = next_name(input)?;
    Ok(match name.to_ascii_lowercase().as_str() {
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
    })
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
        _ => return None,
    })
}
