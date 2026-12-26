//! Writing a stylesheet as Rust: a constant for each class, and the
//! sheet they are from.

use std::collections::HashMap;

use super::selector::ParsedCompound;
use super::value::{Css, put};
use super::{ParsedRule, ParsedSheet, is_state, is_tag};
#[cfg(feature = "replace")]
use crate::property::Declaration;
#[cfg(all(feature = "replace", feature = "devtools"))]
use crate::sheet::Written;
#[cfg(feature = "replace")]
use crate::sheet::{
    ClassInfo, Compound, Contents, PartRule, Reread, Rule,
};
use crate::sheet::{Media, State, UNLAYERED};
use crate::tag::Tag;

/// The name of every sheet's own static.
const SHEET: &str = "STYLESHEET";

/// What is filed under one class while writing.
#[derive(Default)]
pub(super) struct Filed {
    pub(super) rules: Vec<u16>,
    pub(super) states: State,
    pub(super) parts: Vec<u16>,
    pub(super) root_states: State,
    pub(super) part_states: State,
    pub(super) nested: bool,
    pub(super) media: bool,
    pub(super) inside: Vec<u16>,
    pub(super) inside_states: State,
    pub(super) starting: Vec<u16>,
}

impl Filed {
    /// Files rule `index` here.
    fn add(&mut self, index: u16, rule: &ParsedRule) {
        if rule.starting {
            self.starting.push(index);
            return;
        }
        let subject = &rule.selector.subject;
        let states = subject.state | subject.not_state;
        if let Some((_, own)) = &rule.selector.part {
            self.parts.push(index);
            self.root_states |= states;
            self.part_states |= own.state | own.not_state;
        } else {
            self.rules.push(index);
            self.states |= states;
        }
        self.nested |= !rule.selector.around.is_empty();
        self.media |= rule.media != Media::ALL;
    }

    #[cfg(feature = "replace")]
    fn leak(self, name: String) -> ClassInfo {
        let Self {
            rules,
            states,
            parts,
            root_states,
            part_states,
            nested,
            media,
            inside,
            inside_states,
            starting,
        } = self;
        ClassInfo {
            tag: Tag::from_numbered(&name),
            name: name.leak(),
            rules: rules.leak(),
            states,
            parts: parts.leak(),
            root_states,
            part_states,
            nested,
            media,
            inside: inside.leak(),
            inside_states,
            starting: starting.leak(),
        }
    }

    fn write(&self, name: &str, out: &mut String) {
        let Self {
            rules,
            states,
            parts,
            root_states,
            part_states,
            nested,
            media,
            inside,
            inside_states,
            starting,
        } = self;
        put!(out, "ClassInfo {{ name: {name:?}, tag: ");
        write_tag(Tag::from_numbered(name), out);
        put!(
            out,
            ", rules: &{rules:?}, \
             states: State::from_bits({}), parts: &{parts:?}, \
             root_states: State::from_bits({}), \
             part_states: State::from_bits({}), nested: {nested}, \
             media: {media}, inside: &{inside:?}, \
             inside_states: State::from_bits({}), \
             starting: &{starting:?} }}",
            states.bits(),
            root_states.bits(),
            part_states.bits(),
            inside_states.bits(),
        );
    }
}

impl ParsedSheet {
    /// The items to put in the module that includes this sheet.
    ///
    /// `file` is where it is from, if it isn't written in Rust, and
    /// `origin` what the compiler calls the file it is in, with the line
    /// before its first there. They name
    /// what they use through `__scenery_ui`, which the macro replaces with
    /// the path to it.
    ///
    /// # Errors
    ///
    /// If two classes would have the same constant.
    pub fn write(
        &self,
        file: Option<&str>,
        origin: (&str, u32),
    ) -> Result<String, String> {
        let mut out = String::new();
        let mut names = HashMap::from([(String::from(SHEET), None)]);
        for (index, class) in self.classes.iter().enumerate() {
            if is_state(&class.name) || is_tag(&class.name) {
                continue;
            }
            // Written raw, as a class may be a keyword, such as `.type`.
            let name = constant(&class.name);
            let css_name = class.name.as_str();
            let before = names.insert(name.clone(), Some(css_name));
            if let Some(before) = before {
                return Err(match before {
                    Some(before) => format!(
                        "`.{before}` and `.{css_name}` would both be \
                         `{name}` in Rust"
                    ),
                    None => format!(
                        "`.{css_name}` would be `{name}` in Rust, \
                         which is the stylesheet itself"
                    ),
                });
            }
            let docs = format!("```css\n{}```", class.css);
            put!(
                out,
                "#[doc = {docs:?}] pub const r#{name}: \
                 __scenery_ui::Class = \
                 __scenery_ui::Class::new(&{SHEET}, {index}); "
            );
        }
        self.write_sheet(file, origin, &mut out);
        Ok(out)
    }

    /// Whether what is number `index` is a class, and not a `:state()` or
    /// an element.
    pub(super) fn is_class(&self, index: u16) -> bool {
        self.is_filed(index)
            && !is_tag(&self.classes[usize::from(index)].name)
    }

    /// Whether rules can be found by what is number `index`: a class or an
    /// element.
    pub(super) fn is_filed(&self, index: u16) -> bool {
        !is_state(&self.classes[usize::from(index)].name)
    }

    /// The elements named, each with its number.
    fn tags(&self) -> Vec<(Tag, u16)> {
        let names = (0..).zip(&self.classes);
        names
            .filter_map(|(index, class)| {
                Some((Tag::from_numbered(&class.name)?, index))
            })
            .collect()
    }

    /// What is filed under each class, and under `:root`.
    pub(super) fn filed(&self) -> (Vec<Filed>, Filed) {
        let mut root = Filed::default();
        let mut filed: Vec<Filed> =
            self.classes.iter().map(|_| Filed::default()).collect();
        for (index, rule) in (0..).zip(&self.rules) {
            let selector = &rule.selector;
            let classes = &selector.subject.classes;
            // A class first, as fewer nodes have it.
            let under = classes
                .iter()
                .rfind(|class| self.is_class(**class))
                .or_else(|| {
                    classes
                        .iter()
                        .find(|class| self.is_filed(**class))
                });
            let Some(&under) = under else {
                root.add(index, rule);
                continue;
            };
            filed[usize::from(under)].add(index, rule);
            if rule.starting {
                // What is around a node changing doesn't have it appear.
                continue;
            }
            for (_, part) in &selector.around {
                let named = part.classes.iter();
                for &class in named.chain(&part.not_classes) {
                    let around = &mut filed[usize::from(class)];
                    around.inside_states |=
                        part.state | part.not_state;
                    if !around.inside.contains(&under) {
                        around.inside.push(under);
                    }
                }
            }
        }
        (filed, root)
    }

    fn write_sheet(
        &self,
        file: Option<&str>,
        (origin, before): (&str, u32),
        out: &mut String,
    ) {
        let (filed, root) = self.filed();
        put!(
            out,
            "#[doc = \"The stylesheet these classes are from.\"] \
             pub static {SHEET}: \
             __scenery_ui::Stylesheet = {{ \
             use __scenery_ui::*; \
             use ::core::option::Option::{{None, Some}}; "
        );
        // Each block in a static of its own. Some hold what has a
        // destructor, which a borrow of them inside another can't.
        for (index, block) in self.blocks.iter().enumerate() {
            let count = block.declarations.len();
            put!(
                out,
                "static SETS_{index}: [Declaration; {count}] = ["
            );
            for declaration in &block.declarations {
                declaration.write(out);
                out.push(',');
            }
            out.push_str("]; ");
        }
        out.push_str("Stylesheet::new(Contents { classes: &[");
        for (class, filed) in self.classes.iter().zip(&filed) {
            filed.write(&class.name, out);
            out.push(',');
        }
        out.push_str("], tags: &[");
        for (tag, index) in self.tags() {
            put!(out, "(Tag::{tag:?}, {index}),");
        }
        out.push_str("], rules: &[");
        let layers = self.layers.places();
        for rule in &self.rules {
            rule.write(&layers, out);
            out.push(',');
        }
        out.push_str("], root: &");
        root.write("", out);
        put!(
            out,
            " }}, {file:?}, Origin {{ file: {origin:?}, rules: &["
        );
        for ParsedRule {
            written: (selector, line),
            block,
            ..
        } in &self.rules
        {
            let line = before + line;
            put!(
                out,
                "Written {{ selector: {selector:?}, line: {line}, \
                 block: {block} }},"
            );
        }
        out.push_str("] }) };");
    }

    /// This as a running program holds one, never to be freed.
    #[cfg(feature = "replace")]
    pub(crate) fn leak(self) -> Reread {
        let (filed, root) = self.filed();
        let tags = self.tags();
        let classes: Vec<_> = self
            .classes
            .into_iter()
            .zip(filed)
            .map(|(class, filed)| filed.leak(class.name))
            .collect();
        #[cfg(feature = "devtools")]
        let written: Vec<_> = self
            .rules
            .iter()
            .map(|rule| Written {
                selector: rule.written.0.clone().leak(),
                line: rule.written.1,
                block: rule.block,
            })
            .collect();
        let layers = self.layers.places();
        let blocks: Vec<&'static [Declaration]> = self
            .blocks
            .into_iter()
            .map(|block| &*block.declarations.leak())
            .collect();
        let rules: Vec<_> = self
            .rules
            .into_iter()
            .map(|rule| rule.leak(&layers, &blocks))
            .collect();
        Reread {
            contents: Contents {
                classes: classes.leak(),
                tags: tags.leak(),
                rules: rules.leak(),
                root: Box::leak(Box::new(root.leak(String::new()))),
            },
            #[cfg(feature = "devtools")]
            rules: written.leak(),
        }
    }
}

impl ParsedRule {
    /// Which layers it goes over, by where `layers` has its own.
    fn layer(&self, layers: &[u16]) -> u16 {
        self.layer.map_or(UNLAYERED, |layer| layers[layer])
    }

    #[cfg(feature = "replace")]
    fn leak(
        self,
        layers: &[u16],
        blocks: &[&'static [Declaration]],
    ) -> Rule {
        let layer = self.layer(layers);
        let Self {
            selector,
            media,
            block,
            ..
        } = self;
        let around: Vec<_> = selector
            .around
            .into_iter()
            .map(|(relation, part)| (relation, part.leak()))
            .collect();
        Rule {
            part: selector.part.map(|(part, own)| {
                let own = own.leak();
                &*Box::leak(Box::new(PartRule { part, own }))
            }),
            pseudo: selector.pseudo,
            subject: selector.subject.leak(),
            around: around.leak(),
            specificity: selector.specificity.packed(),
            layer,
            media,
            declarations: blocks[block],
        }
    }

    /// Writes it. What it sets is already.
    fn write(&self, layers: &[u16], out: &mut String) {
        out.push_str("Rule { part: ");
        if let Some((part, own)) = &self.selector.part {
            put!(
                out,
                "Some(&PartRule {{ part: Part::{part:?}, own: "
            );
            own.write(out);
            out.push_str(" })");
        } else {
            out.push_str("None");
        }
        out.push_str(", pseudo: ");
        if let Some((part, state)) = self.selector.pseudo {
            put!(
                out,
                "Some((PseudoElement::{part:?}, PartState({})))",
                state.0
            );
        } else {
            out.push_str("None");
        }
        out.push_str(", subject: ");
        self.selector.subject.write(out);
        out.push_str(", around: &[");
        for (relation, part) in &self.selector.around {
            put!(out, "(Relation::{relation:?}, ");
            part.write(out);
            out.push_str("),");
        }
        let specificity = self.selector.specificity.packed();
        let layer = self.layer(layers);
        put!(
            out,
            "], specificity: {specificity}, layer: {layer}, media: "
        );
        if self.media == Media::ALL {
            out.push_str("Media::ALL");
        } else {
            out.push_str("Media { min_width: ");
            self.media.min_width.write(out);
            out.push_str(", max_width: ");
            self.media.max_width.write(out);
            let motion = self.media.reduced_motion;
            put!(out, ", reduced_motion: {motion:?} }}");
        }
        put!(out, ", declarations: &SETS_{} }}", self.block);
    }
}

impl ParsedCompound {
    #[cfg(feature = "replace")]
    fn leak(self) -> Compound {
        Compound {
            classes: self.classes.leak(),
            state: self.state,
            not_classes: self.not_classes.leak(),
            not_state: self.not_state,
        }
    }

    fn write(&self, out: &mut String) {
        put!(
            out,
            "Compound {{ classes: &{:?}, state: State::from_bits({}), \
             not_classes: &{:?}, not_state: State::from_bits({}) }}",
            self.classes,
            self.state.bits(),
            self.not_classes,
            self.not_state.bits(),
        );
    }
}

fn write_tag(tag: Option<Tag>, out: &mut String) {
    match tag {
        Some(tag) => put!(out, "Some(Tag::{tag:?})"),
        None => out.push_str("None"),
    }
}

/// The constant for the class `name`: `play_button` for `play-button`.
fn constant(name: &str) -> String {
    let mut constant: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    if constant.starts_with(char::is_numeric) {
        constant.insert(0, '_');
    }
    // The only names that can't be written raw.
    if matches!(&*constant, "_" | "crate" | "self" | "super" | "Self")
    {
        constant.push('_');
    }
    constant
}
