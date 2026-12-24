//! Writing a stylesheet as Rust: a constant for each class, and the
//! sheet they are from.

use std::collections::HashMap;

use super::value::{Css, put};
use super::{ParsedCompound, ParsedRule, ParsedSheet};
#[cfg(all(feature = "hot-reload", feature = "devtools"))]
use crate::sheet::Written;
#[cfg(feature = "hot-reload")]
use crate::sheet::{ClassInfo, Compound, Contents, Reread, Rule};
use crate::sheet::{Media, State};

/// The name of every sheet's own static.
const SHEET: &str = "STYLESHEET";

/// What is filed under one class while writing.
#[derive(Default)]
pub(super) struct Filed {
    pub(super) rules: Vec<u16>,
    pub(super) states: State,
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
        self.rules.push(index);
        self.states |= rule.selector.subject.state;
        self.nested |= !rule.selector.around.is_empty();
        self.media |= rule.media != Media::ALL;
    }

    #[cfg(feature = "hot-reload")]
    fn leak(self, name: String) -> ClassInfo {
        let Self {
            rules,
            states,
            nested,
            media,
            inside,
            inside_states,
            starting,
        } = self;
        ClassInfo {
            name: name.leak(),
            rules: rules.leak(),
            states,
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
            nested,
            media,
            inside,
            inside_states,
            starting,
        } = self;
        put!(
            out,
            "ClassInfo {{ name: {name:?}, rules: &{rules:?}, \
             states: State::from_bits({}), nested: {nested}, \
             media: {media}, inside: &{inside:?}, \
             inside_states: State::from_bits({}), \
             starting: &{starting:?} }}",
            states.bits(),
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

    /// What is filed under each class, and under `:root`.
    pub(super) fn filed(&self) -> (Vec<Filed>, Filed) {
        let mut root = Filed::default();
        let mut filed: Vec<Filed> =
            self.classes.iter().map(|_| Filed::default()).collect();
        for (index, rule) in (0..).zip(&self.rules) {
            let selector = &rule.selector;
            let Some(&under) = selector.subject.classes.last() else {
                root.add(index, rule);
                continue;
            };
            filed[usize::from(under)].add(index, rule);
            if rule.starting {
                // What is around a node changing doesn't have it appear.
                continue;
            }
            for (_, part) in &selector.around {
                for &class in &part.classes {
                    let around = &mut filed[usize::from(class)];
                    around.inside_states |= part.state;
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
        // Each rule's in a static of its own. Some hold what has a
        // destructor, which a borrow of them inside another can't.
        for (index, rule) in self.rules.iter().enumerate() {
            let count = rule.declarations.len();
            put!(
                out,
                "static SETS_{index}: [Declaration; {count}] = ["
            );
            for declaration in &rule.declarations {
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
        out.push_str("], rules: &[");
        for (index, rule) in self.rules.iter().enumerate() {
            rule.write(index, out);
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
            ..
        } in &self.rules
        {
            let line = before + line;
            put!(
                out,
                "Written {{ selector: {selector:?}, line: {line} }},"
            );
        }
        out.push_str("] }) };");
    }

    /// This as a running program holds one, never to be freed.
    #[cfg(feature = "hot-reload")]
    pub(crate) fn leak(self) -> Reread {
        let (filed, root) = self.filed();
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
            })
            .collect();
        let rules: Vec<_> =
            self.rules.into_iter().map(ParsedRule::leak).collect();
        Reread {
            contents: Contents {
                classes: classes.leak(),
                rules: rules.leak(),
                root: Box::leak(Box::new(root.leak(String::new()))),
            },
            #[cfg(feature = "devtools")]
            rules: written.leak(),
        }
    }
}

impl ParsedRule {
    /// How many classes and states its selector names.
    pub(super) fn specificity(&self) -> u8 {
        let around =
            self.selector.around.iter().map(|(_, part)| part);
        let count: usize = around
            .chain([&self.selector.subject])
            .map(|part| {
                part.classes.len()
                    + part.pseudo.map_or(0, |(_, states)| {
                        states.0.count_ones() as usize
                    })
                    + part.state.bits().count_ones() as usize
            })
            .sum();
        u8::try_from(count).unwrap_or(u8::MAX)
    }

    #[cfg(feature = "hot-reload")]
    fn leak(self) -> Rule {
        let specificity = self.specificity();
        let Self {
            selector,
            media,
            declarations,
            ..
        } = self;
        let around: Vec<_> = selector
            .around
            .into_iter()
            .map(|(relation, part)| (relation, part.leak()))
            .collect();
        Rule {
            pseudo: selector.subject.pseudo,
            subject: selector.subject.leak(),
            around: around.leak(),
            specificity,
            media,
            declarations: declarations.leak(),
        }
    }

    /// Writes it as rule `index`, whose declarations are already.
    fn write(&self, index: usize, out: &mut String) {
        out.push_str("Rule { pseudo: ");
        if let Some((part, state)) = self.selector.subject.pseudo {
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
        let specificity = self.specificity();
        put!(out, "], specificity: {specificity}, media: ");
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
        put!(out, ", declarations: &SETS_{index} }}");
    }
}

impl ParsedCompound {
    #[cfg(feature = "hot-reload")]
    fn leak(self) -> Compound {
        Compound {
            classes: self.classes.leak(),
            state: self.state,
        }
    }

    fn write(&self, out: &mut String) {
        put!(
            out,
            "Compound {{ classes: &{:?}, state: State::from_bits({}) }}",
            self.classes,
            self.state.bits(),
        );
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
