//! What nodes look like and how they are laid out: CSS's properties.
//!
//! A [`Style`] sets properties, with [`Styled`]'s methods (CSS's names)
//! or [`Tailwind`]'s (short ones for common settings), on the builders
//! or as a value of its own. Values can be variables ([`var`]), set on
//! any node for all in it, which is how themes work.
//!
//! Each frame resolves the styles that changed into computed values: a
//! [`BoxStyle`] for every node, and a [`TextStyle`], which nodes inherit.
//!
//! Programs use this through `scenery_ui::style`. It is a crate of its own
//! so that the macros that read CSS while compiling and the UI that
//! applies it share one table of properties; what only those two need is
//! hidden from the documentation.
#![warn(missing_docs)]

use std::sync::Arc;

pub use cursor_icon::CursorIcon;
use kurbo::RoundedRectRadii;
pub use motiongfx_interp::css::{CubicBezier, Jump, Steps, Stop};
use peniko::Color;

mod anchor;
mod animate;
mod calc;
#[cfg(feature = "devtools")]
mod describe;
#[cfg(feature = "reactive")]
mod follow;
mod gradient;
mod items;
#[cfg(feature = "parse")]
mod parse;
mod part;
mod prop;
mod property;
mod resolve;
mod shadow;
mod sheet;
mod tag;
mod tailwind;
mod transition;
mod translate;
mod uses;
mod value;
#[cfg(any(feature = "parse", feature = "devtools"))]
mod word;

pub use anchor::{
    Anchor, AnchorName, AnchorNames, AnchorScope, AnchorSide,
    AnchorSize, Anchoring, Area, InterestDelay, PositionAnchor,
    PositionArea, PositionTries, PositionTry, PositionTryOrder,
    PositionVisibility, TryOption, anchor, anchor_size, flip_block,
    flip_inline, flip_start, position_try,
};
#[doc(hidden)]
pub use anchor::{
    AnchorAsk, AnchorPart, PLACING_LENGTHS, Track, Tried, TryRule,
    Turn,
};
pub use animate::AnimatedValue;
pub use calc::{Calc, clamp, max, min};
#[doc(hidden)]
pub use calc::{CalcOp, CalcUnit};
#[cfg(feature = "reactive")]
#[doc(hidden)]
pub use follow::{Follow, FollowTarget};
pub use gradient::{
    BoxGradient, ColorStop, ColorStops, ConicGradient, Corner,
    Direction, Gradient, Gradients, IntoRadialSize, IntoStop,
    LinearGradient, RadialExtent, RadialGradient, RadialShape, Side,
    StopPosition, conic_gradient, linear_gradient, radial_gradient,
    stop,
};
#[cfg(feature = "parse")]
#[doc(hidden)]
pub use parse::{ParseError, ParsedSheet};
pub use part::Part;
#[doc(hidden)]
pub use prop::{BackgroundParts, CustomProperty, One, Sides};
pub use prop::{Fixed, Follows, IntoProp};
pub use property::{
    AsNode, Properties, Property, Style, StyleTarget, Styled,
};
#[doc(hidden)]
pub use property::{Declaration, Difference};
#[doc(hidden)]
pub use resolve::{Cascade, Inherited, Resolved};
pub use shadow::{BoxShadow, Shadow, Shadows};
#[cfg(feature = "replace")]
#[doc(hidden)]
pub use sheet::Reread;
pub use sheet::{Class, ColorScheme, Stylesheet};
#[doc(hidden)]
pub use sheet::{
    ClassInfo, Compound, Contents, Media, Origin, PartRule,
    PseudoElement, Relation, Rule, State, UNLAYERED, Viewing,
    Written,
};
#[doc(hidden)]
pub use tag::Named;
pub use tag::Tag;
pub use tailwind::Tailwind;
pub use transition::{
    BoxTransition, Easing, List, Time, Transition,
    TransitionBehavior, ms,
};
pub use translate::{BoxTranslate, Translate};
#[doc(hidden)]
pub use uses::Uses;
pub use value::{
    Angle, ColorValue, ContentSize, Extent, FontFamily, FontStyle,
    FontVariantNumeric, IntoSides, IntoValue, Keyword, Length, Value,
    Var, VarValue, ZIndex, auto, current_color, deg, em, fit_content,
    max_content, min_content, pct, px, rem, var,
};

/// A length that may be left to layout: CSS's `auto`, pixels, a
/// percentage of the containing block, or a sum of the two.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Dimension {
    /// Sized by its content or its container.
    #[default]
    Auto,
    /// Logical pixels.
    Px(f64),
    /// A fraction of the containing block's size: `0.5` is 50%.
    Percent(f64),
    /// Pixels and percentages together, as `calc(100% - 20px)`; shared,
    /// as few styles have one. [`at`](Self::at) works it out.
    Calc(Arc<Calc>),
    /// As much as its content asks for, which only a size can be.
    Content(ContentSize),
}

impl Dimension {
    /// No length.
    pub const ZERO: Self = Self::Px(0.0);
}

/// A value for each side of a box, in CSS's order: a length in logical
/// pixels, unless `T` says otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges<T = f64> {
    /// The top side.
    pub top: T,
    /// The right side.
    pub right: T,
    /// The bottom side.
    pub bottom: T,
    /// The left side.
    pub left: T,
}

impl Edges {
    /// Nothing on any side.
    pub const ZERO: Self = Self::all(0.0);
}

impl Edges<Dimension> {
    /// Every side left to layout.
    pub const AUTO: Self = Self {
        top: Dimension::Auto,
        right: Dimension::Auto,
        bottom: Dimension::Auto,
        left: Dimension::Auto,
    };
    /// No length on any side.
    pub const NONE: Self = Self {
        top: Dimension::ZERO,
        right: Dimension::ZERO,
        bottom: Dimension::ZERO,
        left: Dimension::ZERO,
    };
}

impl<T> Edges<T> {
    /// The top, right, bottom and left, in that order.
    #[doc(hidden)]
    #[must_use]
    pub const fn each_ref(&self) -> [&T; 4] {
        [&self.top, &self.right, &self.bottom, &self.left]
    }
}

impl<T: Copy> Edges<T> {
    /// `value` on every side.
    #[must_use]
    pub const fn all(value: T) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    /// `vertical` on the top and bottom, `horizontal` on the left and
    /// right.
    #[must_use]
    pub const fn symmetric(vertical: T, horizontal: T) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    /// The top, right, bottom and left, in that order.
    #[doc(hidden)]
    #[must_use]
    pub const fn sides(self) -> [T; 4] {
        [self.top, self.right, self.bottom, self.left]
    }
}

/// How a box lays out its children, as CSS's `display`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Display {
    /// Children stacked down the page, each as wide as the box.
    #[default]
    Block,
    /// Children along a line, as a flexbox.
    Flex,
    /// No box at all: the node and everything below it take no space
    /// and draw nothing.
    None,
}

/// How a box is placed, as CSS's `position`.
///
/// `sticky` waits for scrolling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Position {
    /// In the flow of its siblings.
    #[default]
    Static,
    /// In the flow, then moved by its insets without moving anything
    /// else. [`Absolute`](Self::Absolute) boxes in it are placed against
    /// it.
    Relative,
    /// Out of the flow, taking no space, and placed by its insets against
    /// the padding box of its nearest ancestor that isn't
    /// [`Static`](Self::Static), or else the window.
    Absolute,
    /// As [`Absolute`](Self::Absolute), but always against the window.
    Fixed,
}

/// The direction of a flex container's main axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlexDirection {
    /// Left to right.
    #[default]
    Row,
    /// Top to bottom.
    Column,
    /// Right to left.
    RowReverse,
    /// Bottom to top.
    ColumnReverse,
}

/// Whether a flex container's items wrap onto more lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlexWrap {
    /// One line; items shrink or overflow.
    #[default]
    NoWrap,
    /// As many lines as the items need.
    Wrap,
}

/// Where items sit across a container's line, as CSS's `align-items`,
/// `align-self` and `justify-self`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// At the start of the cross axis.
    Start,
    /// At the container's own start: `Start`, unless `flex-wrap` turns
    /// the cross axis around.
    FlexStart,
    /// Centred.
    Center,
    /// At the end.
    End,
    /// At the container's own end.
    FlexEnd,
    /// Stretched to fill the line.
    Stretch,
    /// Lined up by their first baselines.
    Baseline,
    /// Centred on its anchor, as near as what it is placed against lets
    /// it be: only for a node out of the flow, by `align_self` and
    /// `justify_self`. Anything else is centred as usual.
    AnchorCenter,
}

/// How a container spreads its items along the main axis, as CSS's
/// `justify-content`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    /// Packed at the start: the left of a row, even a reversed one.
    Start,
    /// Packed where the main axis starts: the right of a reversed row.
    FlexStart,
    /// Packed in the middle.
    Center,
    /// Packed at the end.
    End,
    /// Packed where the main axis ends.
    FlexEnd,
    /// The first and last at the edges, the rest evenly between.
    SpaceBetween,
    /// Equal space around each item.
    SpaceAround,
    /// Equal space between items and the edges.
    SpaceEvenly,
}

/// What happens to content that doesn't fit along one axis, as CSS's
/// `overflow-x` and `overflow-y`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overflow {
    /// Drawn outside the box.
    #[default]
    Visible,
    /// Cut off at the box's padding edge, following its corners, and
    /// scrolled only when the program asks. As a flex container's item,
    /// the box can be shrunk to less than its content.
    Hidden,
    /// Cut off as [`Hidden`](Self::Hidden) does, but laid out as
    /// [`Visible`](Self::Visible), and never scrolled.
    Clip,
    /// Cut off as [`Hidden`](Self::Hidden) does, and scrolled by the
    /// wheel, the keyboard and a scrollbar too.
    Scroll,
    /// As [`Scroll`](Self::Scroll). Scrollbars float over the content,
    /// so the two differ only where a browser would keep room for one.
    Auto,
}

impl Overflow {
    /// Whether content is cut off at the box's edge.
    #[doc(hidden)]
    #[must_use]
    pub fn clips(self) -> bool {
        self != Self::Visible
    }

    /// Whether the box can be scrolled along this axis, by the program
    /// at least: CSS's scroll container.
    #[doc(hidden)]
    #[must_use]
    pub fn scrolls(self) -> bool {
        matches!(self, Self::Hidden | Self::Scroll | Self::Auto)
    }

    /// Whether a person can scroll it along this axis.
    #[doc(hidden)]
    #[must_use]
    pub fn user_scrolls(self) -> bool {
        matches!(self, Self::Scroll | Self::Auto)
    }
}

/// How wide a scroll container's scrollbars are, as CSS's
/// `scrollbar-width`. They float over the content, so this takes no room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollbarWidth {
    /// As wide as they are unless styled.
    #[default]
    Auto,
    /// Narrower.
    Thin,
    /// None shown; it scrolls all the same.
    None,
}

/// How far a box's background goes, as CSS's `background-clip`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackgroundClip {
    /// To the outside of its border, which is drawn over it.
    #[default]
    BorderBox,
    /// To the inside of its border.
    PaddingBox,
}

/// How a line of text too long for its box ends, as CSS's
/// `text-overflow`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextOverflow {
    /// Where the box cuts it off, if it does.
    #[default]
    Clip,
    /// With an ellipsis (…), after as much as fits.
    Ellipsis,
}

/// Which space above and below text its box leaves out, as CSS's
/// `text-box-trim`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextBoxTrim {
    /// None: each line is as tall as its `line-height`.
    #[default]
    None,
    /// What is above its first line.
    TrimStart,
    /// What is below its last line.
    TrimEnd,
    /// Both.
    TrimBoth,
}

/// What `text-box-trim` trims to, over the text and under it, as CSS's
/// `text-box-edge`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextBoxEdge {
    /// The font's ascent and descent, so only what `line-height` adds goes.
    #[default]
    Auto,
    /// The ascent and the baseline.
    TextAlphabetic,
    /// The top of capitals, and the descent.
    Cap,
    /// The top of capitals and the baseline: what makes capitals and
    /// digits look centred.
    CapAlphabetic,
    /// The top of an "x", and the descent.
    Ex,
    /// The top of an "x" and the baseline.
    ExAlphabetic,
}

/// Whether a node shows, as CSS's `visibility`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    /// It shows.
    #[default]
    Visible,
    /// It keeps its place, but draws nothing and can't be under the
    /// pointer or have focus. What is in it can still be
    /// [`Visible`](Self::Visible).
    Hidden,
}

/// Whether a node can be under the pointer, as CSS's `pointer-events`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerEvents {
    /// The pointer finds it where its box is.
    #[default]
    Auto,
    /// The pointer passes through it to what is behind.
    None,
}

/// What the pointer looks like over a node, as CSS's `cursor`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    /// The system's choice: its usual arrow.
    #[default]
    Auto,
    /// Nothing.
    None,
    /// One of the system's pointers.
    Icon(CursorIcon),
}

impl From<CursorIcon> for Cursor {
    fn from(icon: CursorIcon) -> Self {
        Self::Icon(icon)
    }
}

/// Whether a pointer can select the text in a node, as CSS's
/// `user-select`.
///
/// Text in something to click, such as a button, can't be selected either
/// way, and text in a field always can.
///
/// It is inherited, so an application whose labels aren't for selecting says
/// so once, on its root, and allows it where there is something to read or
/// copy:
///
/// ```css
/// .app { user-select: none; }
/// .log, .article { user-select: text; }
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UserSelect {
    /// It can, together with the text before and after it. A drag may also
    /// start beside text.
    #[default]
    Text,
    /// It can't, as for a label or a drag handle. A selection around it
    /// leaves it out, and a drag that starts there selects nothing.
    None,
}

/// Whether a node shows, and how it meets the pointer: the properties
/// CSS inherits that aren't about text, resolved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    /// Whether it shows.
    pub visibility: Visibility,
    /// Whether the pointer finds it.
    pub pointer_events: PointerEvents,
    /// What the pointer looks like over it.
    pub cursor: Cursor,
    /// Whether it can select the text in it.
    pub user_select: UserSelect,
}

impl Presence {
    /// Whether the pointer finds it.
    #[doc(hidden)]
    #[must_use]
    pub fn is_found(self) -> bool {
        self.visibility == Visibility::Visible
            && self.pointer_events == PointerEvents::Auto
    }
}

/// A node's box: its layout and what it paints behind its content.
///
/// Every field is CSS's property of the same name, with CSS's initial
/// value as the default, except `box-sizing`, which is always
/// `border-box` (sizes include padding and border), as most UI
/// frameworks and resets make it.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxStyle {
    /// How it lays out its children.
    pub display: Display,
    /// Whether it is in the flow, and what its insets do.
    pub position: Position,
    /// How far each side is from its containing block's, for a box that
    /// isn't [`Position::Static`]: CSS's `top`, `right`, `bottom` and
    /// `left`.
    pub inset: Edges<Dimension>,
    /// Which siblings it is painted over, for a box that isn't
    /// [`Position::Static`] or is a flex container's item: those with a
    /// lower number, and those before it with the same. `None` is `auto`.
    pub z_index: Option<i32>,
    /// A flex container's main axis.
    pub flex_direction: FlexDirection,
    /// Whether a flex container's items wrap.
    pub flex_wrap: FlexWrap,
    /// Where items sit across the line; `None` is CSS's `normal`
    /// (stretch).
    pub align_items: Option<Align>,
    /// Where this item sits across its line, over its container's
    /// `align_items`.
    pub align_self: Option<Align>,
    /// Where it sits between the left and the right it is placed against,
    /// for a box out of the flow.
    pub justify_self: Option<Align>,
    /// How items spread along the main axis; `None` is `normal` (start).
    pub justify_content: Option<Justify>,
    /// How much of a flex line's spare space this item takes.
    pub flex_grow: f64,
    /// How much this item gives up when a flex line is too full.
    pub flex_shrink: f64,
    /// This item's size along the main axis before growing or
    /// shrinking.
    pub flex_basis: Dimension,
    /// Its width.
    pub width: Dimension,
    /// Its height.
    pub height: Dimension,
    /// The least width it may have.
    pub min_width: Dimension,
    /// The least height it may have.
    pub min_height: Dimension,
    /// The most width it may have.
    pub max_width: Dimension,
    /// The most height it may have.
    pub max_height: Dimension,
    /// Space outside its border; `Auto` takes what is to spare.
    pub margin: Edges<Dimension>,
    /// Space inside its border, around its content.
    pub padding: Edges,
    /// Its border's widths.
    pub border_width: Edges,
    /// Space between a container's columns.
    pub column_gap: f64,
    /// Space between a container's rows.
    pub row_gap: f64,
    /// How it is placed by an anchor, or is one, if it does or is.
    pub anchoring: Option<Arc<Anchoring>>,
    /// How long interest in it is shown before it counts, in seconds;
    /// `None` is `normal`.
    pub interest_delay_start: Option<f64>,
    /// How long interest in it is lost before it counts, in seconds.
    pub interest_delay_end: Option<f64>,
    /// Whether content outside the box is drawn across, or scrolled.
    pub overflow_x: Overflow,
    /// Whether content outside the box is drawn down, or scrolled.
    pub overflow_y: Overflow,
    /// How a line of text that doesn't fit ends, if `overflow` cuts it
    /// off.
    pub text_overflow: TextOverflow,
    /// Which space above and below text in it is left out.
    pub text_box_trim: TextBoxTrim,
    /// How wide its scrollbars are, if it has any.
    pub scrollbar_width: ScrollbarWidth,
    /// How far it is moved from where it was laid out, with all in it.
    pub translate: Option<Arc<BoxTranslate>>,
    /// How much of it and all in it shows, from 0 to 1.
    pub opacity: f64,
    /// The shadows its box casts, the first on top, if any.
    pub box_shadow: Option<Arc<[BoxShadow]>>,
    /// The width of the line around it; zero for none.
    pub outline_width: f64,
    /// Its outline's colour; `None` if it has no outline to colour.
    pub outline_color: Option<Color>,
    /// How far outside its border its outline is.
    pub outline_offset: f64,
    /// The colour behind its content, if any.
    pub background_color: Option<Color>,
    /// The gradients over that colour, the first on top, if any.
    pub background_image: Option<Arc<[BoxGradient]>>,
    /// How far that colour and those gradients go.
    pub background_clip: BackgroundClip,
    /// Its border's colours; `None` for a side with no border to
    /// colour.
    pub border_color: Edges<Option<Color>>,
    /// Its corners' radii, fitted to its size as CSS fits them.
    pub border_radius: RoundedRectRadii,
    /// Which of its properties move to a new value rather than jump, if
    /// any do.
    pub transition: Option<Arc<[BoxTransition]>>,
}

impl BoxStyle {
    /// CSS's initial values, the default.
    pub const INITIAL: Self = Self {
        display: Display::Block,
        position: Position::Static,
        inset: Edges::AUTO,
        z_index: None,
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::NoWrap,
        align_items: None,
        align_self: None,
        justify_self: None,
        justify_content: None,
        flex_grow: 0.0,
        flex_shrink: 1.0,
        flex_basis: Dimension::Auto,
        width: Dimension::Auto,
        height: Dimension::Auto,
        min_width: Dimension::Auto,
        min_height: Dimension::Auto,
        max_width: Dimension::Auto,
        max_height: Dimension::Auto,
        margin: Edges::NONE,
        padding: Edges::ZERO,
        border_width: Edges::ZERO,
        column_gap: 0.0,
        row_gap: 0.0,
        anchoring: None,
        interest_delay_start: None,
        interest_delay_end: None,
        overflow_x: Overflow::Visible,
        overflow_y: Overflow::Visible,
        text_overflow: TextOverflow::Clip,
        text_box_trim: TextBoxTrim::None,
        scrollbar_width: ScrollbarWidth::Auto,
        translate: None,
        opacity: 1.0,
        box_shadow: None,
        outline_width: 0.0,
        outline_color: None,
        outline_offset: 0.0,
        background_color: None,
        background_image: None,
        background_clip: BackgroundClip::BorderBox,
        border_color: Edges::all(None),
        border_radius: RoundedRectRadii {
            top_left: 0.0,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: 0.0,
        },
        transition: None,
    };

    /// Whether any side has a border.
    #[doc(hidden)]
    #[must_use]
    pub fn has_border(&self) -> bool {
        self.border_width != Edges::ZERO
    }

    /// Has the sides whose border has a width and no colour take
    /// `color`, which is only asked for then.
    pub(crate) fn color_border(&mut self, color: impl Fn() -> Color) {
        if !self.has_border() {
            return;
        }
        let (widths, colors) =
            (&self.border_width, &mut self.border_color);
        for (width, side) in [
            (widths.top, &mut colors.top),
            (widths.right, &mut colors.right),
            (widths.bottom, &mut colors.bottom),
            (widths.left, &mut colors.left),
        ] {
            if width > 0.0 {
                side.get_or_insert_with(&color);
            }
        }
    }

    /// Whether a line of text too long for it ends with an ellipsis.
    #[doc(hidden)]
    #[must_use]
    pub fn has_ellipsis(&self) -> bool {
        self.text_overflow == TextOverflow::Ellipsis
            && self.overflow_x.clips()
    }

    /// Whether what is in it shows only inside it, along either axis.
    #[doc(hidden)]
    #[must_use]
    pub fn clips(&self) -> bool {
        self.overflow_x.clips() || self.overflow_y.clips()
    }

    /// Whether it can be scrolled along either axis: CSS's scroll
    /// container.
    #[doc(hidden)]
    #[must_use]
    pub fn scrolls(&self) -> bool {
        self.overflow_x.scrolls() || self.overflow_y.scrolls()
    }

    /// Whether it has an outline.
    #[doc(hidden)]
    #[must_use]
    pub fn has_outline(&self) -> bool {
        self.outline_width > 0.0
    }
}

impl Default for BoxStyle {
    fn default() -> Self {
        Self::INITIAL
    }
}

/// Whether text wraps to fit its box, as CSS's `white-space`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhiteSpace {
    /// Lines break between words where the box is too narrow.
    #[default]
    Normal,
    /// One line, however narrow the box.
    NoWrap,
}

/// Lines' alignment in their box, as CSS's `text-align`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    /// Along the start (left) edge.
    #[default]
    Start,
    /// Centred.
    Center,
    /// Along the end (right) edge.
    End,
}

/// How text in a node is set: the properties CSS inherits for text,
/// resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// The font families, best first.
    pub font_family: FontFamily,
    /// The font size in logical pixels.
    pub font_size: f64,
    /// The weight, 1 to 1000; 400 is normal, 700 bold.
    pub font_weight: f64,
    /// Whether it's italic.
    pub italic: bool,
    /// The distance between baselines, as a multiple of the font size.
    pub line_height: f64,
    /// Extra space after each character, in logical pixels.
    pub letter_spacing: f64,
    /// Whether digits are all one width (`font-variant-numeric:
    /// tabular-nums`), so changing numbers don't shift their
    /// neighbours.
    pub tabular_nums: bool,
    /// Where lines sit in the box.
    pub text_align: TextAlign,
    /// Whether lines wrap.
    pub white_space: WhiteSpace,
    /// What `text-box-trim` trims it to.
    pub text_box_edge: TextBoxEdge,
    /// The text's colour.
    pub color: Color,
    /// The colour of a scrollbar's thumb in it, the part that moves;
    /// `None` for the one it has unless styled.
    pub scrollbar_thumb_color: Option<Color>,
    /// The colour of a scrollbar's track in it, which the thumb moves
    /// along; `None` for the one it has unless styled.
    pub scrollbar_track_color: Option<Color>,
}

impl TextStyle {
    /// The weight of normal text.
    pub const NORMAL: f64 = 400.0;
    /// The weight of bold text.
    pub const BOLD: f64 = 700.0;
}

impl Default for TextStyle {
    /// 14 px in the system's font, in black, as a starting point until
    /// themes set it.
    fn default() -> Self {
        Self {
            font_family: FontFamily::new("system-ui"),
            font_size: 14.0,
            font_weight: Self::NORMAL,
            italic: false,
            line_height: 1.3,
            letter_spacing: 0.0,
            tabular_nums: false,
            text_align: TextAlign::Start,
            white_space: WhiteSpace::Normal,
            text_box_edge: TextBoxEdge::Auto,
            color: Color::BLACK,
            scrollbar_thumb_color: None,
            scrollbar_track_color: None,
        }
    }
}
