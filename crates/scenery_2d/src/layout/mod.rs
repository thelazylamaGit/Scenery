//! [`Layout`]: flex layout for a node and its children, as CSS's flexbox
//! places boxes.
//!
//! A node whose layout has a [`direction`](Layout::direction) is a
//! container: its children are placed in a row or a column, each at its
//! own size, and it takes the size they need. Each child's place is a
//! layout offset under its own transform, so a child's
//! [`Transform`](crate::Transform) moves, turns and scales it from its
//! place without moving its siblings, as CSS's `transform` does.
//!
//! The vocabulary here has no world in it, so a future UI crate can share
//! it; the tree adapter that lays a world out through cephal is in
//! `engine`. The design is in `docs/layout.md`.

mod engine;

#[cfg(test)]
pub(crate) use engine::style;
pub(crate) use engine::{Inputs, LayoutState};

use kurbo::{Insets, Vec2};

/// Where a laid-out node is drawn: `progress` of the way from a box of
/// its own ([`offset`](Self::offset), [`size`](Self::size)) to the box
/// layout gives it. At 0 the node stays in its own box whatever layout
/// does; at 1, the default, it is drawn in its laid-out box.
///
/// A layout transition gives each node its old box and animates
/// `progress` from 0 to 1 (FLIP): the node starts where it was and moves
/// towards wherever layout puts it at each moment, so it lands in place
/// even if layout changes meanwhile. A node waiting for its turn stays at
/// 0.
///
/// The shift doesn't change layout: siblings are placed as if the node
/// were in its box, and writing a shift lays nothing out again. Set one
/// with [`World::layout_shift_mut`](crate::World::layout_shift_mut).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutShift {
    /// The node's own place: an offset from its parent's origin, y up,
    /// as layout's places are.
    pub offset: Vec2,
    /// The node's own size, as width and height, for kinds drawn at their
    /// laid-out size.
    pub size: Vec2,
    /// How far from its own box to its laid-out one the node is drawn;
    /// beyond 0 to 1 it overshoots, as a spring does.
    pub progress: f64,
}

impl LayoutShift {
    /// No shift: the node is drawn in its laid-out box.
    pub const NONE: Self = Self {
        offset: Vec2::ZERO,
        size: Vec2::ZERO,
        progress: 1.0,
    };

    /// Where a node with this shift is drawn, given the place layout gave
    /// it.
    pub fn place(&self, placed: Vec2) -> Vec2 {
        // Exact at 1, the common case, where a lerp could round.
        if self.progress == 1.0 {
            placed
        } else {
            self.offset.lerp(placed, self.progress)
        }
    }

    /// The size a node with this shift is drawn at, given the size layout
    /// gave it.
    pub fn size(&self, used: kurbo::Size) -> kurbo::Size {
        if self.progress == 1.0 {
            return used;
        }
        let size = self.size.lerp(used.to_vec2(), self.progress);
        kurbo::Size::new(size.x.max(0.0), size.y.max(0.0))
    }
}

impl Default for LayoutShift {
    fn default() -> Self {
        Self::NONE
    }
}

/// How a node lays out its children, and how it sits in its parent's
/// layout: CSS's flexbox properties, with CSS's defaults.
///
/// Set one with [`World::set_layout`](crate::World::set_layout). A node
/// with a [`direction`](Self::direction) is a container; any node whose
/// parent is a container is an item, laid out with its own layout's item
/// settings ([`grow`](Self::grow), [`shrink`](Self::shrink),
/// [`align_self`](Self::align_self)) or the defaults. Nothing is
/// inherited from a parent.
///
/// ```
/// use scenery_2d::{Align, Layout};
///
/// let row = Layout::new().flex_row().gap(16.0).padding(8.0).align_items(Align::Center);
/// let item = Layout::new().grow(1.0);
/// # let _ = (row, item);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The direction children are placed in; `None` for a node that
    /// doesn't lay out its children.
    pub direction: Option<Direction>,
    /// Whether children wrap onto more lines when they don't fit
    /// (`flex-wrap: wrap`).
    pub wrap: bool,
    /// Space between neighbouring children, and between lines when they
    /// wrap, in canvas units.
    pub gap: f64,
    /// Space between the node's edges and its children, in canvas units:
    /// `x0` left, `y0` top, `x1` right, `y1` bottom, as the canvas shows
    /// them.
    pub padding: Insets,
    /// How children are placed across the direction, unless they set
    /// their own [`align_self`](Self::align_self). CSS's default,
    /// [`Align::Stretch`], stretches an item without its own size along
    /// that axis.
    pub align_items: Align,
    /// How children share the space left along the direction.
    pub justify_content: Justify,
    /// How much of the space left along its parent's direction this item
    /// takes, relative to its siblings (`flex-grow`); 0 takes none.
    pub grow: f64,
    /// How much this item gives up when its siblings don't fit, relative
    /// to them (`flex-shrink`); 0 never shrinks.
    pub shrink: f64,
    /// How this item is placed across its parent's direction, instead of
    /// the parent's [`align_items`](Self::align_items).
    pub align_self: Option<Align>,
    /// Whether this item is out of its parent's flow (`position:
    /// absolute`): its siblings are placed as if it weren't there, and it
    /// sits at the start of its parent's content box.
    pub absolute: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self::new()
    }
}

impl Layout {
    /// Lays out no children, and takes the defaults as an item: CSS's
    /// initial values.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            direction: None,
            wrap: false,
            gap: 0.0,
            padding: Insets::ZERO,
            align_items: Align::Stretch,
            justify_content: Justify::Start,
            grow: 0.0,
            shrink: 1.0,
            align_self: None,
            absolute: false,
        }
    }

    /// Places children left to right (`display: flex`).
    #[must_use]
    pub const fn flex_row(self) -> Self {
        self.direction(Direction::Row)
    }

    /// Places children top to bottom (`display: flex;
    /// flex-direction: column`).
    #[must_use]
    pub const fn flex_col(self) -> Self {
        self.direction(Direction::Column)
    }

    /// Places children in `direction`.
    #[must_use]
    pub const fn direction(self, direction: Direction) -> Self {
        Self {
            direction: Some(direction),
            ..self
        }
    }

    /// With children wrapping onto more lines when they don't fit.
    #[must_use]
    pub const fn wrap(self) -> Self {
        Self { wrap: true, ..self }
    }

    /// With `gap` canvas units between neighbouring children.
    #[must_use]
    pub const fn gap(self, gap: f64) -> Self {
        Self { gap, ..self }
    }

    /// With `padding` inside the node's edges: one value for every side,
    /// `(horizontal, vertical)`, or `(left, top, right, bottom)`.
    #[must_use]
    pub fn padding(self, padding: impl Into<Insets>) -> Self {
        Self {
            padding: padding.into(),
            ..self
        }
    }

    /// With children placed across the direction by `align`.
    #[must_use]
    pub const fn align_items(self, align: Align) -> Self {
        Self {
            align_items: align,
            ..self
        }
    }

    /// With the space left along the direction shared by `justify`.
    #[must_use]
    pub const fn justify_content(self, justify: Justify) -> Self {
        Self {
            justify_content: justify,
            ..self
        }
    }

    /// As an item, taking `grow` shares of the space left.
    #[must_use]
    pub const fn grow(self, grow: f64) -> Self {
        Self { grow, ..self }
    }

    /// As an item, giving up `shrink` shares when its siblings don't fit.
    #[must_use]
    pub const fn shrink(self, shrink: f64) -> Self {
        Self { shrink, ..self }
    }

    /// As an item, placed across its parent's direction by `align`.
    #[must_use]
    pub const fn align_self(self, align: Align) -> Self {
        Self {
            align_self: Some(align),
            ..self
        }
    }

    /// As an item, out of its parent's flow (`position: absolute`).
    #[must_use]
    pub const fn absolute(self) -> Self {
        Self {
            absolute: true,
            ..self
        }
    }

    /// Whether this layout places children.
    #[must_use]
    pub const fn is_container(&self) -> bool {
        self.direction.is_some()
    }
}

/// The direction a container places its children in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Left to right (`flex-direction: row`).
    Row,
    /// Top to bottom (`flex-direction: column`).
    Column,
}

/// Where items sit across their container's direction
/// (`align-items` and `align-self`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    /// Against the start: the top of a row, the left of a column.
    Start,
    /// Centred.
    Center,
    /// Against the end: the bottom of a row, the right of a column.
    End,
    /// Stretched to fill the line, unless the item has its own size along
    /// that axis.
    Stretch,
    /// With their first baselines lined up.
    Baseline,
}

/// How a container shares the space left along its direction
/// (`justify-content`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Justify {
    /// Children packed at the start.
    Start,
    /// Children packed in the middle.
    Center,
    /// Children packed at the end.
    End,
    /// The first and last child against the edges, the rest spread
    /// evenly between them.
    SpaceBetween,
    /// Equal space around each child: half as much at the edges as
    /// between children.
    SpaceAround,
    /// Equal space between children and at the edges.
    SpaceEvenly,
}
