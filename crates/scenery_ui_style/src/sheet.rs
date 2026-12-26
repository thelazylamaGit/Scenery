//! Stylesheets as the macros write them: classes, the rules that name
//! them, and what to restyle when a class or a state changes.

use std::fmt;
use std::iter;
use std::ops::{BitOr, BitOrAssign};
use std::ptr;

use super::part::Part;
use super::property::Declaration;
use super::tag::Named;

/// What CSS's pseudo-classes say of a node.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State(u16);

impl State {
    /// Nothing.
    pub const NONE: Self = Self(0);
    /// `:hover`.
    pub const HOVER: Self = Self(1);
    /// `:active`.
    pub const ACTIVE: Self = Self(1 << 1);
    /// `:focus-visible`.
    pub const FOCUS_VISIBLE: Self = Self(1 << 2);
    /// `:disabled`.
    pub const DISABLED: Self = Self(1 << 3);
    /// `:first-child`.
    pub const FIRST_CHILD: Self = Self(1 << 4);
    /// `:last-child`.
    pub const LAST_CHILD: Self = Self(1 << 5);
    /// `:root`.
    pub const ROOT: Self = Self(1 << 6);
    /// `:popover-open`.
    pub const POPOVER_OPEN: Self = Self(1 << 7);
    /// `:open`.
    pub const OPEN: Self = Self(1 << 8);
    /// `:modal`.
    pub const MODAL: Self = Self(1 << 9);
    /// `:interest-source`.
    pub const INTEREST_SOURCE: Self = Self(1 << 10);
    /// `:interest-target`.
    pub const INTEREST_TARGET: Self = Self(1 << 11);
    /// `:checked`.
    pub const CHECKED: Self = Self(1 << 12);
    /// `:indeterminate`.
    pub const INDETERMINATE: Self = Self(1 << 13);

    /// The state as bits.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// The state of these bits.
    #[must_use]
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    /// Whether all of `other` holds.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Each state that holds, alone.
    #[cfg(feature = "parse")]
    pub(crate) fn each(self) -> impl Iterator<Item = Self> {
        (0..u16::BITS)
            .map(|bit| Self(1 << bit))
            .filter(move |&state| self.contains(state))
    }

    /// Whether any of `other` holds.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl BitOr for State {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for State {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// The CSS that `include_css!` or `css!` read while compiling.
///
/// Its classes work without it being added anywhere. Adding it to a `Ui`
/// applies its rules that name no class, such as `:root` and `h1`.
pub struct Stylesheet {
    compiled: Contents,
    /// The file it is from, if it isn't written in Rust.
    #[cfg(feature = "hot-reload")]
    file: Option<&'static str>,
    /// Where its rules are written, as it was compiled.
    #[cfg(feature = "devtools")]
    origin: Origin,
    /// What the file said when it was last read while running.
    #[cfg(feature = "replace")]
    reread: std::sync::RwLock<Option<Reread>>,
}

/// Where a [`Stylesheet`]'s rules are written.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Origin {
    /// The file they are in, the CSS or the Rust one, as the compiler
    /// names it.
    pub file: &'static str,
    /// Each rule's own place, in the rules' order.
    pub rules: &'static [Written],
}

/// How and where a [`Rule`] is written.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Written {
    /// Its selector: one of them, where the rule has several.
    pub selector: &'static str,
    /// The line that is on, from 1.
    pub line: u32,
    /// The braces it is before, of its sheet's: rules with the same one
    /// set the same.
    pub block: usize,
}

/// What a [`Stylesheet`]'s file says, read while running.
#[cfg(feature = "replace")]
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Reread {
    /// What it says.
    pub contents: Contents,
    /// Where its rules are now.
    #[cfg(feature = "devtools")]
    pub(crate) rules: &'static [Written],
}

/// What a [`Stylesheet`] says.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Contents {
    /// Its classes, by [`Class::index`].
    pub classes: &'static [ClassInfo],
    /// What its selectors name besides classes, each with its number among
    /// them.
    pub named: &'static [(Named, u16)],
    /// Its rules, in order.
    pub rules: &'static [Rule],
    /// What the `:root` rules that name no class are filed under.
    pub root: &'static ClassInfo,
    /// Every [`ClassInfo::has`] together.
    pub has: Option<State>,
}

impl Stylesheet {
    /// What the macros write. Without the `hot-reload` feature `file`
    /// goes no further, and `origin` neither without `devtools`, so a
    /// program doesn't hold where it was built.
    #[doc(hidden)]
    #[must_use]
    pub const fn new(
        contents: Contents,
        file: Option<&'static str>,
        origin: Origin,
    ) -> Self {
        #[cfg(not(feature = "hot-reload"))]
        let _ = file;
        #[cfg(not(feature = "devtools"))]
        let _ = origin;
        Self {
            compiled: contents,
            #[cfg(feature = "hot-reload")]
            file,
            #[cfg(feature = "devtools")]
            origin,
            #[cfg(feature = "replace")]
            reread: std::sync::RwLock::new(None),
        }
    }

    /// What it says now.
    #[cfg(not(feature = "replace"))]
    fn contents(&self) -> Contents {
        self.compiled
    }

    /// What it says now.
    #[cfg(feature = "replace")]
    fn contents(&self) -> Contents {
        self.reread
            .read()
            .expect("lock poisoned")
            .map_or(self.compiled, |reread| reread.contents)
    }

    /// The file rule `index` is in, and its place there.
    #[cfg(feature = "devtools")]
    #[doc(hidden)]
    #[must_use]
    pub fn source(
        &self,
        index: usize,
    ) -> Option<(&'static str, Written)> {
        #[cfg(feature = "replace")]
        let reread = *self.reread.read().expect("lock poisoned");
        #[cfg(feature = "replace")]
        let rules = reread.map_or(self.origin.rules, |r| r.rules);
        #[cfg(not(feature = "replace"))]
        let rules = self.origin.rules;
        Some((self.origin.file, *rules.get(index)?))
    }

    /// How many classes it numbers.
    #[doc(hidden)]
    #[must_use]
    pub fn class_count(&self) -> u16 {
        // The parser refuses more.
        self.contents().classes.len() as u16
    }

    /// What its selectors name besides classes, each with its number.
    #[doc(hidden)]
    #[must_use]
    pub fn named(&self) -> &'static [(Named, u16)] {
        self.contents().named
    }

    /// What its rules for `named` are filed under, if it has any.
    #[doc(hidden)]
    #[must_use]
    pub fn filed_for(&'static self, named: Named) -> Option<Class> {
        let mut all = self.named().iter();
        let &(_, index) = all.find(|(other, _)| *other == named)?;
        Some(Class::new(self, index))
    }

    /// If a rule of it asks what is in a node, by `:has()`, the states it
    /// asks that to be in.
    #[doc(hidden)]
    #[must_use]
    pub fn has(&self) -> Option<State> {
        self.contents().has
    }

    /// Its rules, in order.
    #[doc(hidden)]
    #[must_use]
    pub fn rules(&self) -> &'static [Rule] {
        self.contents().rules
    }

    /// What a `:root` rule is filed under, if it names no class.
    #[doc(hidden)]
    #[must_use]
    pub fn root(&self) -> &'static ClassInfo {
        self.contents().root
    }
}

#[cfg(feature = "replace")]
impl Stylesheet {
    /// The file it is from, if it isn't written in Rust.
    #[cfg(feature = "hot-reload")]
    #[doc(hidden)]
    #[must_use]
    pub fn file(&self) -> Option<&'static str> {
        self.file
    }

    /// Reads `css` as this sheet's, its classes keeping their numbers.
    /// What it returns is never freed.
    ///
    /// # Errors
    ///
    /// Everything wrong with it, in order.
    #[doc(hidden)]
    pub fn read(
        &self,
        css: &str,
    ) -> Result<Reread, Vec<super::ParseError>> {
        let names = self.compiled.classes.iter().map(|c| c.name);
        super::ParsedSheet::parse_again(css, names)
            .map(super::ParsedSheet::leak)
    }

    /// This with `declarations` in rule `index`, for all its selectors,
    /// each where that sets the same property, or else after the others.
    /// What it returns is never freed.
    ///
    /// # Panics
    ///
    /// If it has no such rule.
    #[cfg(feature = "devtools")]
    #[doc(hidden)]
    #[must_use]
    pub fn with_declared(
        &self,
        index: usize,
        declarations: Vec<Declaration>,
    ) -> Reread {
        let reread = *self.reread.read().expect("lock poisoned");
        let contents = self.contents();
        let mut rules = contents.rules.to_vec();
        let mut all = rules[index].declarations.to_vec();
        for new in declarations {
            // The last that sets it is the one that holds.
            let held =
                all.iter_mut().rev().find(|d| d.same_property(&new));
            match held {
                Some(held) => *held = new,
                None => all.push(new),
            }
        }
        let all: &'static [Declaration] = all.leak();
        let written =
            reread.map_or(self.origin.rules, |reread| reread.rules);
        let block = written[index].block;
        for (rule, written) in rules.iter_mut().zip(written) {
            if written.block == block {
                rule.declarations = all;
            }
        }
        Reread {
            contents: Contents {
                rules: rules.leak(),
                ..contents
            },
            rules: written,
        }
    }

    /// Makes it say what `reread` does, which it [`read`](Self::read). Nodes
    /// with its classes must be styled again.
    #[doc(hidden)]
    pub fn replace(&self, reread: Reread) {
        *self.reread.write().expect("lock poisoned") = Some(reread);
    }
}

impl PartialEq for Stylesheet {
    /// Whether these are the same sheet, rather than sheets that say the
    /// same.
    fn eq(&self, other: &Self) -> bool {
        ptr::eq(self, other)
    }
}

impl Eq for Stylesheet {}

impl fmt::Debug for Stylesheet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let classes = self.contents().classes;
        let names = classes.iter().map(|class| class.name);
        // Those of a state or an element aren't classes.
        let names =
            names.filter(|name| !name.starts_with([':', '<', '[']));
        f.debug_set().entries(names).finish()
    }
}

/// A class of a [`Stylesheet`], to give to nodes: the macros write a
/// constant for each, `.play-button`'s being `play_button`.
///
/// A class belongs to its sheet. Two sheets' `.row` are different
/// classes, so one can't restyle the other's nodes by accident.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Class {
    sheet: &'static Stylesheet,
    index: u16,
}

impl Class {
    /// What the macros write: class `index` of `sheet`.
    #[doc(hidden)]
    #[must_use]
    pub const fn new(sheet: &'static Stylesheet, index: u16) -> Self {
        Self { sheet, index }
    }

    /// Whether it is one, and not a `:state()`, an element or an
    /// attribute, which are numbered along with them.
    #[doc(hidden)]
    #[must_use]
    pub fn is_class(self) -> bool {
        !self.name().starts_with([':', '<', '['])
    }

    /// Its name in CSS, without the dot.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.info().name
    }

    /// The sheet it is from.
    #[must_use]
    pub fn sheet(self) -> &'static Stylesheet {
        self.sheet
    }

    /// Its place among its sheet's classes.
    #[doc(hidden)]
    #[must_use]
    pub fn index(self) -> u16 {
        self.index
    }

    /// What its sheet says of it.
    #[doc(hidden)]
    #[must_use]
    pub fn info(self) -> &'static ClassInfo {
        &self.sheet.contents().classes[usize::from(self.index)]
    }
}

impl fmt::Debug for Class {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, ".{}", self.name())
    }
}

/// One class, where any number are taken.
impl IntoIterator for Class {
    type Item = Self;
    type IntoIter = iter::Once<Self>;

    fn into_iter(self) -> Self::IntoIter {
        iter::once(self)
    }
}

/// What a sheet says of one class, or of a `:state()` or an element, which
/// are numbered along with them under names such as `:state(active)` and
/// `<h1>`.
#[doc(hidden)]
#[derive(Debug)]
pub struct ClassInfo {
    /// Its name in CSS.
    pub name: &'static str,
    /// What it stands for, if it is an element or an attribute, and no
    /// class.
    pub named: Option<Named>,
    /// The rules filed under it, in order: each rule is under the last
    /// class its selector's last part names.
    pub rules: &'static [u16],
    /// The states those rules ask of the node itself.
    pub states: State,
    /// As `rules`, those for the parts of a component with it.
    pub parts: &'static [u16],
    /// The states they ask of the component.
    pub root_states: State,
    /// The states they ask of the parts.
    pub part_states: State,
    /// Whether any of either asks something of the nodes it is in.
    pub nested: bool,
    /// Whether any of either is in an `@media`.
    pub media: bool,
    /// The classes whose rules ask for this one on a node around them:
    /// what to restyle in a node that gains or loses it.
    pub inside: &'static [u16],
    /// The states they ask for along with it.
    pub inside_states: State,
    /// If a rule asks what is in a node with this, by `:has()`, the states
    /// it asks that to be in.
    pub has: Option<State>,
    /// As `rules`, those in `@starting-style`: apart, as they are looked
    /// at only when a node appears. Nothing else here is of them.
    pub starting: &'static [u16],
}

/// A styleable part of an originating node.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PseudoElement {
    /// The overlay and its interaction strip.
    Scrollbar,
    /// The draggable part.
    ScrollbarThumb,
    /// The surface behind the thumb.
    ScrollbarTrack,
    /// The arrow at either end.
    ScrollbarButton,
    /// What is behind a node in the top layer, over the whole window.
    Backdrop,
}

/// States of a pseudo-element, independent of its owner's states.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PartState(pub u8);

impl PartState {
    /// The pointer is over the part.
    pub const HOVER: u8 = 1;
    /// The part is pressed.
    pub const ACTIVE: u8 = 2;
    /// The content is moving.
    pub const SCROLLING: u8 = 4;
    /// The bar runs across the view.
    pub const HORIZONTAL: u8 = 8;
    /// The bar runs down the view.
    pub const VERTICAL: u8 = 16;
    /// The pointer is over any of the bar the part is in.
    pub const BAR_HOVER: u8 = 32;
    /// Any of the bar the part is in is pressed.
    pub const BAR_ACTIVE: u8 = 64;

    /// These states of a bar, as asked by a part in it.
    #[cfg(feature = "parse")]
    pub(crate) fn of_bar(self) -> Self {
        let mut states = self.0
            & (Self::SCROLLING | Self::HORIZONTAL | Self::VERTICAL);
        if self.0 & Self::HOVER != 0 {
            states |= Self::BAR_HOVER;
        }
        if self.0 & Self::ACTIVE != 0 {
            states |= Self::BAR_ACTIVE;
        }
        Self(states)
    }

    /// Whether all the selector's conditions hold.
    pub fn matches(self, actual: Self) -> bool {
        actual.0 & self.0 == self.0
    }
}

/// The [`Rule::layer`] of what is in none, which goes over all that is.
#[doc(hidden)]
pub const UNLAYERED: u16 = u16::MAX;

/// One selector and what it sets.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct Rule {
    /// Which part of a component it is for, if the rest of the selector is
    /// of the component.
    pub part: Option<&'static PartRule>,
    /// Which part of the subject the declarations style, if any.
    pub pseudo: Option<(PseudoElement, PartState)>,
    /// The selector's last part: what the node itself must be.
    pub subject: Compound,
    /// What the nodes it is in must be, the nearest first.
    pub around: &'static [(Relation, Compound)],
    /// How specific the selector is: the more, the higher.
    pub specificity: u8,
    /// Its `@layer`'s place in its sheet, later ones going over it, or
    /// [`UNLAYERED`].
    pub layer: u16,
    /// Where it applies.
    pub media: Media,
    /// What it sets.
    pub declarations: &'static [Declaration],
}

/// What a selector asks of a component's part: `::slider-thumb:hover`.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct PartRule {
    /// Which it must be, numbered 0 for whichever.
    pub part: Part,
    /// What it must be itself.
    pub own: Compound,
}

/// One part of a selector: `.button.primary:hover`.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Compound {
    /// The classes it names, and the element.
    pub classes: &'static [u16],
    /// The states it names.
    pub state: State,
    /// The classes a node must not have.
    pub not_classes: &'static [u16],
    /// The states a node must not be in, any of them.
    pub not_state: State,
    /// What must be in it, each of them: `:has()`.
    pub has: &'static [Compound],
    /// What must not be in it, any of them.
    pub not_has: &'static [Compound],
}

/// How a node sits in one that a selector asks for.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    /// A space: anywhere in it.
    Inside,
    /// `>`: directly in it.
    Child,
}

/// Where a rule applies: the window widths, in logical pixels, both ends
/// included, and what the user prefers.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Media {
    /// The least.
    pub min_width: f64,
    /// The most.
    pub max_width: f64,
    /// Only where the user asked for less motion, or only where they
    /// didn't.
    pub reduced_motion: Option<bool>,
}

/// What an `@media` asks about, as it is for a window.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewing {
    /// The window's width in logical pixels.
    pub width: f64,
    /// Whether the user asked for less motion.
    pub reduced_motion: bool,
}

impl Media {
    /// Everywhere.
    pub const ALL: Self = Self {
        min_width: 0.0,
        max_width: f64::INFINITY,
        reduced_motion: None,
    };

    /// Whether a window seen as `viewing` is in it.
    #[must_use]
    pub fn matches(&self, viewing: Viewing) -> bool {
        (self.min_width..=self.max_width).contains(&viewing.width)
            && self
                .reduced_motion
                .is_none_or(|asked| asked == viewing.reduced_motion)
    }
}
