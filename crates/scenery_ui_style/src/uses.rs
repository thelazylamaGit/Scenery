//! What a node's style takes from the nodes around it, so that a change to
//! what they pass on resolves only those it matters to.

use std::cell::Cell;
use std::ops::{BitOr, BitOrAssign};

use super::value::Var;

/// Some of what a node can pass on to those in it: what one of them uses,
/// or what of it changed. What these share is what must be resolved again.
///
/// Variables share bits, so two can look alike. That resolves a node that
/// didn't need it, never the other way round.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Uses(u64);

impl Uses {
    /// Nothing.
    pub const NONE: Self = Self(0);
    /// All there is.
    pub const ALL: Self = Self(u64::MAX);
    /// What every node uses: whether it is disabled.
    pub const ALWAYS: Self = Self(1 << 0);
    /// Its text style, by setting part of its own over it.
    pub const TEXT: Self = Self(1 << 1);
    /// Its font size, in an `em`.
    pub const FONT_SIZE: Self = Self(1 << 2);
    /// Its text colour, as `currentcolor`, or for a border.
    pub const COLOR: Self = Self(1 << 3);
    /// Its variables, by setting some over them.
    pub const VARS: Self = Self(1 << 4);
    /// Its presence, by setting part of its own over it.
    pub const PRESENCE: Self = Self(1 << 5);
    /// Its box style, through `inherit`.
    pub const BOX: Self = Self(1 << 6);

    /// The bits that aren't for variables.
    const PARTS: u32 = 7;

    /// The variable `var`, with those that share its bit.
    pub(crate) fn var(var: Var) -> Self {
        let name = var.name().as_bytes();
        let hash = name.iter().fold(0_u32, |hash, &byte| {
            hash.wrapping_mul(31).wrapping_add(byte.into())
        });
        Self(1 << (Self::PARTS + hash % (u64::BITS - Self::PARTS)))
    }

    /// These without `other`.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Whether these share anything with `other`.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl BitOr for Uses {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for Uses {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// [`Uses`] noted while values are looked up, by those that only read.
#[derive(Debug)]
pub(crate) struct Noted(Cell<Uses>);

impl Noted {
    pub(crate) fn new() -> Self {
        Self(Cell::new(Uses::ALWAYS))
    }

    pub(crate) fn add(&self, uses: Uses) {
        self.0.set(self.0.get() | uses);
    }

    pub(crate) fn get(&self) -> Uses {
        self.0.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_is_never_taken_for_a_part() {
        for name in ["", "a", "accent", "surface-hover"] {
            let var = Uses::var(crate::var(name));
            assert!(var.0 >= 1 << Uses::PARTS, "{name}");
            assert!(Uses::ALL.intersects(var));
            assert_eq!(var, Uses::var(crate::var(name)));
        }
    }
}
