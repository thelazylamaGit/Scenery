//! The bits every node keeps: what needs redoing, and its interaction
//! state.

use std::fmt;
use std::ops::{BitAnd, BitOr, BitOrAssign};

/// A set of node flags: the work a node is waiting for, and its
/// interaction state. Read one with [`Ui::flags`](crate::Ui::flags).
///
/// Dirty bits are set by changes and cleared by the pass that redoes the
/// work; [`DIRTY_BELOW`](Self::DIRTY_BELOW) lets a pass skip every subtree
/// with nothing to do.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Flags(u32);

impl Flags {
    /// No flags.
    pub const NONE: Self = Self(0);
    /// Its style needs resolving.
    pub const STYLE: Self = Self(1 << 0);
    /// Its size or its children's places may have changed.
    pub const LAYOUT: Self = Self(1 << 1);
    /// Its world transform, clip or bounds need recomputing.
    pub const TRANSFORM: Self = Self(1 << 2);
    /// Its recording needs redrawing.
    pub const PAINT: Self = Self(1 << 3);
    /// What assistive technology sees of it changed.
    pub const ACCESSIBILITY: Self = Self(1 << 4);
    /// Every dirty bit.
    pub const DIRTY: Self = Self(
        Self::STYLE.0
            | Self::LAYOUT.0
            | Self::TRANSFORM.0
            | Self::PAINT.0
            | Self::ACCESSIBILITY.0
            | Self::PAINT_PART.0
            | Self::PAINT_BELOW.0
            | Self::PROPERTIES.0
            | Self::SCROLL.0,
    );
    /// Some node below it has a dirty bit set.
    pub const DIRTY_BELOW: Self = Self(1 << 5);
    /// Its recording needs redrawing, but only the areas asked for of
    /// what it draws changed.
    pub(crate) const PAINT_PART: Self = Self(1 << 6);
    /// How it and all in it are painted together changed: their order
    /// among its siblings, their opacity, or what clips them.
    pub(crate) const PAINT_BELOW: Self = Self(1 << 7);
    /// A pointer is over it, or over something in it.
    pub const HOVER: Self = Self(1 << 8);
    /// It, or something in it, is being pressed.
    pub const ACTIVE: Self = Self(1 << 9);
    /// It has keyboard focus.
    pub const FOCUS: Self = Self(1 << 10);
    /// It has focus that should show, as CSS's `:focus-visible`: got from
    /// the keyboard, or of a text field.
    pub const FOCUS_VISIBLE: Self = Self(1 << 11);
    /// It, and everything in it, ignores input.
    pub const DISABLED: Self = Self(1 << 12);
    /// It can have keyboard focus.
    pub const FOCUSABLE: Self = Self(1 << 13);
    /// Tab stays among the nodes in it once one has focus.
    pub const FOCUS_SCOPE: Self = Self(1 << 14);

    /// Some child of it is or was positioned or levelled by `z-index`, so
    /// they may not be painted in their order in the tree.
    pub(crate) const LAYERED: Self = Self(1 << 15);

    /// What its own style sets some properties to changed, and nothing
    /// else [`STYLE`](Self::STYLE) is for.
    pub(crate) const PROPERTIES: Self = Self(1 << 16);

    /// Some child of it takes or took part of its box style through
    /// `inherit`, so it passes that on too.
    pub(crate) const BOX_INHERITED: Self = Self(1 << 17);

    /// What is in it was scrolled, all of it together.
    pub(crate) const SCROLL: Self = Self(1 << 18);

    /// It is an open popover or dialog, or a select whose picker is open.
    pub const OPEN: Self = Self(1 << 19);

    /// It is over everything in its window: open, or closed and still on
    /// its way out.
    pub(crate) const TOP_LAYER: Self = Self(1 << 20);

    /// It can open as a popover.
    pub(crate) const POPOVER: Self = Self(1 << 21);

    /// It can open as a dialog.
    pub(crate) const DIALOG: Self = Self(1 << 22);

    /// It has focus first when what it is in opens.
    pub(crate) const AUTOFOCUS: Self = Self(1 << 23);

    /// It and all in it are hidden by where they are placed: CSS's
    /// `visibility: force-hidden`.
    pub(crate) const FORCE_HIDDEN: Self = Self(1 << 24);

    /// The pointer or the keyboard rests on it, and it shows interest in
    /// another: CSS's `:interest-source`.
    pub const INTEREST_SOURCE: Self = Self(1 << 25);

    /// Another shows interest in it: CSS's `:interest-target`.
    pub const INTEREST_TARGET: Self = Self(1 << 26);

    /// It is a checkbox or the like, and on, or a chosen option: CSS's
    /// `:checked`.
    pub const CHECKED: Self = Self(1 << 27);

    /// It names a control, which a click on it uses: HTML's `label`.
    pub(crate) const LABEL: Self = Self(1 << 28);

    /// Its widget drew in the text's colour.
    pub(crate) const DRAWS_COLOR: Self = Self(1 << 29);

    /// It is a checkbox neither on nor off: CSS's `:indeterminate`.
    pub const INDETERMINATE: Self = Self(1 << 30);

    const NAMES: [(Self, &'static str); 31] = [
        (Self::STYLE, "STYLE"),
        (Self::LAYOUT, "LAYOUT"),
        (Self::TRANSFORM, "TRANSFORM"),
        (Self::PAINT, "PAINT"),
        (Self::ACCESSIBILITY, "ACCESSIBILITY"),
        (Self::PAINT_PART, "PAINT_PART"),
        (Self::PAINT_BELOW, "PAINT_BELOW"),
        (Self::DIRTY_BELOW, "DIRTY_BELOW"),
        (Self::HOVER, "HOVER"),
        (Self::ACTIVE, "ACTIVE"),
        (Self::FOCUS, "FOCUS"),
        (Self::FOCUS_VISIBLE, "FOCUS_VISIBLE"),
        (Self::DISABLED, "DISABLED"),
        (Self::FOCUSABLE, "FOCUSABLE"),
        (Self::FOCUS_SCOPE, "FOCUS_SCOPE"),
        (Self::LAYERED, "LAYERED"),
        (Self::PROPERTIES, "PROPERTIES"),
        (Self::BOX_INHERITED, "BOX_INHERITED"),
        (Self::SCROLL, "SCROLL"),
        (Self::OPEN, "OPEN"),
        (Self::TOP_LAYER, "TOP_LAYER"),
        (Self::POPOVER, "POPOVER"),
        (Self::DIALOG, "DIALOG"),
        (Self::AUTOFOCUS, "AUTOFOCUS"),
        (Self::FORCE_HIDDEN, "FORCE_HIDDEN"),
        (Self::INTEREST_SOURCE, "INTEREST_SOURCE"),
        (Self::INTEREST_TARGET, "INTEREST_TARGET"),
        (Self::CHECKED, "CHECKED"),
        (Self::LABEL, "LABEL"),
        (Self::DRAWS_COLOR, "DRAWS_COLOR"),
        (Self::INDETERMINATE, "INDETERMINATE"),
    ];

    /// The flags as bits.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    pub(crate) const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// Whether every flag in `other` is set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether any flag in `other` is set.
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// These flags without those in `other`.
    #[must_use]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

impl BitOr for Flags {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for Flags {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

impl BitAnd for Flags {
    type Output = Self;

    fn bitand(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

impl fmt::Debug for Flags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut set = f.debug_set();
        for (flag, name) in Self::NAMES {
            if self.contains(flag) {
                set.entry(&format_args!("{name}"));
            }
        }
        set.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_is_every_dirty_bit() {
        assert!(Flags::DIRTY.contains(Flags::LAYOUT | Flags::PAINT));
        assert!(
            !Flags::DIRTY
                .intersects(Flags::DIRTY_BELOW | Flags::HOVER)
        );
        assert_eq!(
            format!("{:?}", Flags::PAINT | Flags::HOVER),
            "{PAINT, HOVER}"
        );
    }
}
