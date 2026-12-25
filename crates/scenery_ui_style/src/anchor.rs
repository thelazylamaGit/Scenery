//! CSS anchor positioning: the values that place a box by where another
//! is, and the tactics to try where it doesn't fit.
//!
//! Text runs left to right and lines down the page here, so CSS's logical
//! sides are the physical ones: `start` is the left or the top, and
//! `block` is down.

use std::ops::{BitOr, Deref};
use std::sync::Arc;

use super::calc::{
    Amount, Calc, CalcOp, CalcUnit, Kind, Step, fold, reduce,
};
use super::items::Items;
use super::property::{Declaration, Properties, Property, Style};
use super::resolve::Resolving;
use super::transition::Time;
use super::value::{
    Context, Extent, IntoValue, Keyword, Specified, Value, Var,
    VarValue,
};
use super::{Align, BoxStyle, Dimension, Edges};

/// A name nodes are anchors by: CSS's `--name`, without the dashes, as
/// [`var`](super::var)'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AnchorName(&'static str);

impl AnchorName {
    /// The name `name`, without CSS's leading dashes.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    /// It, without CSS's leading dashes.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

impl From<&'static str> for AnchorName {
    fn from(name: &'static str) -> Self {
        Self(name)
    }
}

/// The names a node is an anchor by, as CSS's `anchor-name`. Made from
/// one, or an array of them.
#[derive(Clone, Debug, PartialEq)]
pub struct AnchorNames(Items<AnchorName>);

impl AnchorNames {
    /// CSS's `none`.
    pub const NONE: Self = Self::new(&[]);

    /// These names.
    #[must_use]
    pub const fn new(names: &'static [AnchorName]) -> Self {
        Self(Items::Static(names))
    }
}

impl Deref for AnchorNames {
    type Target = [AnchorName];

    fn deref(&self) -> &[AnchorName] {
        &self.0
    }
}

impl From<&'static str> for AnchorNames {
    fn from(name: &'static str) -> Self {
        [name].into()
    }
}

impl<const N: usize> From<[&'static str; N]> for AnchorNames {
    fn from(names: [&'static str; N]) -> Self {
        Self(Items::Shared(names.map(AnchorName).into()))
    }
}

#[cfg(feature = "parse")]
impl From<Vec<AnchorName>> for AnchorNames {
    fn from(names: Vec<AnchorName>) -> Self {
        Self(Items::Shared(names.into()))
    }
}

/// Which names of the anchors in a node only what is in it too can use,
/// as CSS's `anchor-scope`: so that each of several alike finds its own.
#[derive(Clone, Debug, PartialEq)]
pub enum AnchorScope {
    /// None of them.
    None,
    /// All of them.
    All,
    /// These.
    Names(AnchorNames),
}

impl AnchorScope {
    /// Whether it keeps `name` in.
    #[doc(hidden)]
    #[must_use]
    pub fn has(&self, name: AnchorName) -> bool {
        match self {
            Self::None => false,
            Self::All => true,
            Self::Names(names) => names.contains(&name),
        }
    }
}

impl From<&'static str> for AnchorScope {
    fn from(name: &'static str) -> Self {
        Self::Names(name.into())
    }
}

impl<const N: usize> From<[&'static str; N]> for AnchorScope {
    fn from(names: [&'static str; N]) -> Self {
        Self::Names(names.into())
    }
}

/// The anchor a node is placed by where nothing names another, as CSS's
/// `position-anchor`.
///
/// On a node, `position_anchor` takes a `NodeRef` too, for any node
/// without a name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PositionAnchor {
    /// [`Auto`](Self::Auto) if it has a `position-area`, or else none.
    #[default]
    Normal,
    /// None.
    None,
    /// For a popover, the node that opened it.
    Auto,
    /// The one with this name: the nearest it is in, or else the last.
    Name(AnchorName),
    /// Its parent's.
    MatchParent,
    /// A node, by its ID's bits.
    #[doc(hidden)]
    Node(u64),
}

impl From<&'static str> for PositionAnchor {
    fn from(name: &'static str) -> Self {
        Self::Name(AnchorName(name))
    }
}

/// Rows or columns of the three that an anchor's sides split its
/// surroundings into: before it, beside it and after it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Start,
    Center,
    End,
    SpanStart,
    SpanEnd,
    SpanAll,
}

impl Track {
    /// The same seen from the other end.
    const fn flipped(self) -> Self {
        match self {
            Self::Start => Self::End,
            Self::End => Self::Start,
            Self::SpanStart => Self::SpanEnd,
            Self::SpanEnd => Self::SpanStart,
            Self::Center | Self::SpanAll => self,
        }
    }
}

/// One of the words that make a [`PositionArea`]. Those with `Span` take
/// the middle too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "they are CSS's, and say it all")]
pub enum Area {
    Top,
    Right,
    Bottom,
    Left,
    SpanTop,
    SpanRight,
    SpanBottom,
    SpanLeft,
    Center,
    /// All three rows or columns.
    SpanAll,
    /// The top and the left, or whichever of them its place says: of two,
    /// the first is of rows. Only with others that name no side.
    Start,
    /// As [`Start`](Self::Start), the bottom and the right.
    End,
    SpanStart,
    SpanEnd,
}

/// Which way a word of a [`PositionArea`] goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    X,
    Y,
    Either,
}

/// Which of CSS's words go together in one area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Family {
    Any,
    Physical,
    #[cfg(feature = "parse")]
    Logical,
    #[cfg(feature = "parse")]
    LogicalSelf,
    Bare,
    #[cfg(feature = "parse")]
    BareSelf,
}

/// What one word of an area says.
pub(crate) type AreaWord = (Family, Axis, Track);

impl Area {
    const fn word(self) -> AreaWord {
        use Family::{Any, Bare, Physical};
        match self {
            Self::Top => (Physical, Axis::Y, Track::Start),
            Self::Bottom => (Physical, Axis::Y, Track::End),
            Self::SpanTop => (Physical, Axis::Y, Track::SpanStart),
            Self::SpanBottom => (Physical, Axis::Y, Track::SpanEnd),
            Self::Left => (Physical, Axis::X, Track::Start),
            Self::Right => (Physical, Axis::X, Track::End),
            Self::SpanLeft => (Physical, Axis::X, Track::SpanStart),
            Self::SpanRight => (Physical, Axis::X, Track::SpanEnd),
            Self::Center => (Any, Axis::Either, Track::Center),
            Self::SpanAll => (Any, Axis::Either, Track::SpanAll),
            Self::Start => (Bare, Axis::Either, Track::Start),
            Self::End => (Bare, Axis::Either, Track::End),
            Self::SpanStart => (Bare, Axis::Either, Track::SpanStart),
            Self::SpanEnd => (Bare, Axis::Either, Track::SpanEnd),
        }
    }
}

/// The part of what is around its anchor that a node is placed in, as
/// CSS's `position-area`: a side of the anchor, a corner, or more.
///
/// Made from one [`Area`] or two, as CSS writes them:
///
/// ```
/// use scenery_ui_style::{Area, Style, Styled};
///
/// // position-area: bottom span-right
/// let menu =
///     Style::new().position_area((Area::Bottom, Area::SpanRight));
/// // position-area: top
/// let tooltip = Style::new().position_area(Area::Top);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PositionArea(Option<(Track, Track)>);

impl PositionArea {
    /// CSS's `none`: it is placed against its containing block, by its
    /// insets.
    pub const NONE: Self = Self(None);

    /// The area of these columns and rows.
    #[doc(hidden)]
    #[must_use]
    pub const fn new(x: Track, y: Track) -> Self {
        Self(Some((x, y)))
    }

    /// Its columns and its rows; `None` for [`NONE`](Self::NONE).
    #[doc(hidden)]
    #[must_use]
    pub const fn tracks(self) -> Option<(Track, Track)> {
        self.0
    }

    /// The area of a word or two; `None` if they don't go together.
    pub(crate) fn of(
        a: AreaWord,
        b: Option<AreaWord>,
    ) -> Option<Self> {
        let (family, axis, a) = a;
        let (other, other_axis, b) = b.unwrap_or(match axis {
            Axis::Either => (family, axis, a),
            _ => (Family::Any, Axis::Either, Track::SpanAll),
        });
        if family != other
            && family != Family::Any
            && other != Family::Any
        {
            return None;
        }
        Some(match (axis, other_axis) {
            (Axis::X, Axis::Y | Axis::Either)
            | (Axis::Either, Axis::Y) => Self::new(a, b),
            // Of two that could be either, the first is of rows.
            (Axis::Y | Axis::Either, Axis::X | Axis::Either) => {
                Self::new(b, a)
            }
            _ => return None,
        })
    }
}

impl From<Area> for PositionArea {
    fn from(area: Area) -> Self {
        Self::of(area.word(), None).expect("any word is an area")
    }
}

/// # Panics
///
/// If they don't go together: both go the same way, as `Top` and `Bottom`
/// do, or only one names a side.
impl From<(Area, Area)> for PositionArea {
    #[track_caller]
    fn from((a, b): (Area, Area)) -> Self {
        Self::of(a.word(), Some(b.word())).unwrap_or_else(|| {
            panic!("{a:?} and {b:?} don't go together")
        })
    }
}

/// Which side of an anchor [`anchor`] is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnchorSide {
    /// The side of the property it is used in: a `left` is the anchor's
    /// left, so that the node covers the anchor.
    Inside,
    /// The side across from that: a `left` is the anchor's right, so that
    /// the node is beside it.
    Outside,
    /// The top, for `top` and `bottom` alone.
    Top,
    /// The right, for `left` and `right` alone.
    Right,
    /// The bottom, for `top` and `bottom` alone.
    Bottom,
    /// The left, for `left` and `right` alone.
    Left,
    /// The left or the top.
    Start,
    /// The right or the bottom.
    End,
    /// So many hundredths of the way from its start to its end.
    Percent(f64),
}

impl AnchorSide {
    /// Half of the way: CSS's `center`.
    pub const CENTER: Self = Self::Percent(50.0);
}

/// Which size of an anchor [`anchor_size`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorSize {
    /// The one along the way that the property it is used in goes, as
    /// where CSS names none.
    Same,
    /// Its width.
    Width,
    /// Its height.
    Height,
}

/// What a calculation takes of an anchor.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnchorPart {
    /// Where one of its sides is.
    Side(AnchorSide),
    /// One of its sizes.
    Size(AnchorSize),
}

/// Where an anchor's side is, or its size, from [`anchor`] and
/// [`anchor_size`]. It can be [calculated](Calc) with, as any length can.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Anchor {
    name: Option<AnchorName>,
    part: AnchorPart,
}

/// Where the `side` of a node's anchor is, for its insets, as CSS's
/// `anchor()`.
///
/// It is the node's own [`position_anchor`](super::Styled::position_anchor),
/// unless [`of`](Anchor::of) names another. The node must be out of the
/// flow, and without an anchor the property is unset.
///
/// ```
/// use scenery_ui_style::{
///     AnchorSide, Position, Style, Styled, anchor, px,
/// };
///
/// // Four pixels below it, starting where it does.
/// let below = Style::new()
///     .position(Position::Absolute)
///     .position_anchor("field")
///     // anchor(bottom) + 4px
///     .top(anchor(AnchorSide::Bottom) + px(4.0))
///     // anchor(left)
///     .left(anchor(AnchorSide::Left));
/// ```
pub const fn anchor(side: AnchorSide) -> Anchor {
    Anchor {
        name: None,
        part: AnchorPart::Side(side),
    }
}

/// How large a node's anchor is, for its sizes, limits, margins and
/// insets, as CSS's `anchor-size()`.
///
/// ```
/// use scenery_ui_style::{AnchorSize, Style, Styled, anchor_size};
///
/// // A menu at least as wide as its button.
/// let menu = Style::new().min_width(anchor_size(AnchorSize::Width));
/// ```
pub const fn anchor_size(size: AnchorSize) -> Anchor {
    Anchor {
        name: None,
        part: AnchorPart::Size(size),
    }
}

impl Anchor {
    /// This of the anchor called `name`: CSS's `anchor(--name left)`.
    pub const fn of(self, name: &'static str) -> Self {
        Self {
            name: Some(AnchorName(name)),
            part: self.part,
        }
    }

    /// This, or `other` where there is no such anchor: CSS's
    /// `anchor(left, 10px)`.
    ///
    /// # Panics
    ///
    /// If `other` isn't a length or a percentage.
    #[track_caller]
    pub fn or(self, other: impl Into<Calc>) -> Calc {
        other
            .into()
            .followed_by(CalcOp::AnchorOr(self.name, self.part))
    }
}

impl From<Anchor> for CalcOp {
    fn from(Anchor { name, part }: Anchor) -> Self {
        Self::Anchor(name, part)
    }
}

impl IntoValue<Extent> for Anchor {
    fn into_value(self) -> Value<Extent> {
        Value::Calc(self.into())
    }
}

impl Calc {
    /// Whether some of it is an anchor's.
    pub(crate) fn has_anchors(&self) -> bool {
        self.ops().iter().any(|op| {
            matches!(op, CalcOp::Anchor(..) | CalcOp::AnchorOr(..))
        })
    }

    /// What it comes to with what `at` says each part of an anchor is.
    fn with_anchors(
        &self,
        at: &mut dyn FnMut(
            Option<AnchorName>,
            AnchorPart,
        ) -> Option<f64>,
    ) -> Option<Amount> {
        let ops = fold(self.ops(), &mut |step| match step {
            Step::Anchor(name, part, or) => match at(name, part) {
                Some(px) => {
                    Some(vec![CalcOp::Value(px, CalcUnit::Px)])
                }
                None => or?,
            },
            step => step.join(),
        })?;
        Some(reduce(&ops, None))
    }
}

impl Dimension {
    /// Whether some of it is an anchor's, and so only known once that is
    /// laid out.
    #[doc(hidden)]
    #[must_use]
    pub fn has_anchors(&self) -> bool {
        matches!(self, Self::Calc(calc) if calc.has_anchors())
    }

    /// This with what `at` says each part of an anchor is, in logical
    /// pixels; `None` if there is no anchor for one, and nothing to use
    /// without.
    #[doc(hidden)]
    pub fn with_anchors(
        &self,
        mut at: impl FnMut(Option<AnchorName>, AnchorPart) -> Option<f64>,
    ) -> Option<Self> {
        let Self::Calc(calc) = self else {
            return Some(self.clone());
        };
        calc.with_anchors(&mut at)?.into_dimension()
    }

    /// This with each part of an anchor what `turn` makes of it.
    fn map_anchors(
        &mut self,
        turn: impl Fn(AnchorPart) -> AnchorPart,
    ) {
        let Self::Calc(calc) = self else { return };
        if !calc.has_anchors() {
            return;
        }
        let ops = calc.ops().iter().map(|op| match *op {
            CalcOp::Anchor(name, part) => {
                CalcOp::Anchor(name, turn(part))
            }
            CalcOp::AnchorOr(name, part) => {
                CalcOp::AnchorOr(name, turn(part))
            }
            op => op,
        });
        if let Some(turned) = Calc::from_ops(ops.collect()) {
            *calc = Arc::new(turned);
        }
    }
}

/// How to turn where a node is placed around its anchor, as CSS's
/// `<try-tactic>`: first over the diagonal, if at all, then over each
/// axis.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub swap: bool,
    pub x: bool,
    pub y: bool,
}

impl Turn {
    /// This, and then `next`.
    pub(crate) const fn then(self, next: Self) -> Self {
        let (x, y) = if next.swap {
            (self.y, self.x)
        } else {
            (self.x, self.y)
        };
        Self {
            swap: self.swap != next.swap,
            x: x != next.x,
            y: y != next.y,
        }
    }

    /// Turns where a node styled `style`, in `area`, goes.
    fn apply(self, style: &mut BoxStyle, area: &mut PositionArea) {
        use std::mem::swap;
        if self.swap {
            for edges in [&mut style.inset, &mut style.margin] {
                swap(&mut edges.top, &mut edges.left);
                swap(&mut edges.right, &mut edges.bottom);
            }
            swap(&mut style.width, &mut style.height);
            swap(&mut style.min_width, &mut style.min_height);
            swap(&mut style.max_width, &mut style.max_height);
            swap(&mut style.align_self, &mut style.justify_self);
            if let PositionArea(Some((x, y))) = area {
                swap(x, y);
            }
            let BoxStyle {
                inset,
                margin,
                width,
                height,
                min_width,
                min_height,
                max_width,
                max_height,
                ..
            } = style;
            let sizes = [
                width, height, min_width, min_height, max_width,
                max_height,
            ];
            let edges = [inset, margin];
            let edges = edges.into_iter().flat_map(Edges::each_mut);
            for dimension in edges.chain(sizes) {
                dimension.map_anchors(AnchorPart::swapped);
            }
        }
        let flip = |on: bool,
                    [start, end]: [&mut Dimension; 2],
                    margins: [&mut Dimension; 2],
                    align: &mut Option<Align>| {
            if !on {
                return;
            }
            swap(start, end);
            let [margin_start, margin_end] = margins;
            swap(margin_start, margin_end);
            start.map_anchors(AnchorPart::flipped);
            end.map_anchors(AnchorPart::flipped);
            *align = align.map(Align::flipped);
        };
        flip(
            self.x,
            [&mut style.inset.left, &mut style.inset.right],
            [&mut style.margin.left, &mut style.margin.right],
            &mut style.justify_self,
        );
        flip(
            self.y,
            [&mut style.inset.top, &mut style.inset.bottom],
            [&mut style.margin.top, &mut style.margin.bottom],
            &mut style.align_self,
        );
        if let PositionArea(Some((x, y))) = area {
            if self.x {
                *x = x.flipped();
            }
            if self.y {
                *y = y.flipped();
            }
        }
    }
}

impl Edges<Dimension> {
    fn each_mut(&mut self) -> [&mut Dimension; 4] {
        [
            &mut self.top,
            &mut self.right,
            &mut self.bottom,
            &mut self.left,
        ]
    }
}

impl AnchorPart {
    /// The same after `top` and `left` change places.
    fn swapped(self) -> Self {
        match self {
            Self::Side(side) => Self::Side(match side {
                AnchorSide::Top => AnchorSide::Left,
                AnchorSide::Left => AnchorSide::Top,
                AnchorSide::Bottom => AnchorSide::Right,
                AnchorSide::Right => AnchorSide::Bottom,
                side => side,
            }),
            Self::Size(size) => Self::Size(match size {
                AnchorSize::Same => AnchorSize::Same,
                AnchorSize::Width => AnchorSize::Height,
                AnchorSize::Height => AnchorSize::Width,
            }),
        }
    }

    /// The same after both ends of an axis change places.
    fn flipped(self) -> Self {
        let Self::Side(side) = self else { return self };
        Self::Side(match side {
            AnchorSide::Top => AnchorSide::Bottom,
            AnchorSide::Bottom => AnchorSide::Top,
            AnchorSide::Left => AnchorSide::Right,
            AnchorSide::Right => AnchorSide::Left,
            AnchorSide::Start => AnchorSide::End,
            AnchorSide::End => AnchorSide::Start,
            AnchorSide::Percent(part) => {
                AnchorSide::Percent(100.0 - part)
            }
            AnchorSide::Inside | AnchorSide::Outside => side,
        })
    }
}

impl Align {
    /// The same after both ends of its axis change places.
    fn flipped(self) -> Self {
        match self {
            Self::Start => Self::End,
            Self::End => Self::Start,
            Self::FlexStart => Self::FlexEnd,
            Self::FlexEnd => Self::FlexStart,
            Self::Center
            | Self::Stretch
            | Self::Baseline
            | Self::AnchorCenter => self,
        }
    }
}

/// Another way to place a node, tried where it would stick out of what it
/// is placed in: one of CSS's `position-try-fallbacks`.
///
/// Made with [`flip_block`], [`flip_inline`] and [`flip_start`], from an
/// [`Area`] or two, or with [`position_try`].
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct PositionTry(pub(crate) Tried);

#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub enum Tried {
    /// Only another area.
    Area(PositionArea),
    /// What it is anyway, with what a `@position-try` sets, then turned.
    Turned(Option<TryRule>, Turn),
}

/// What a `@position-try` sets, and its name, if it has one.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct TryRule {
    pub(crate) name: Option<AnchorName>,
    pub(crate) sets: Items<Declaration>,
}

impl TryRule {
    /// What the macros write.
    #[must_use]
    pub const fn new(
        name: &'static str,
        sets: &'static [Declaration],
    ) -> Self {
        Self {
            name: Some(AnchorName(name)),
            sets: Items::Static(sets),
        }
    }
}

/// On the other side of its anchor, above or below: CSS's `flip-block`.
pub const fn flip_block() -> PositionTry {
    turned(Turn {
        swap: false,
        x: false,
        y: true,
    })
}

/// On the other side of its anchor, left or right: CSS's `flip-inline`.
pub const fn flip_inline() -> PositionTry {
    turned(Turn {
        swap: false,
        x: true,
        y: false,
    })
}

/// Beside its anchor where it was above or below, and the other way
/// around, as over a diagonal: CSS's `flip-start`.
pub const fn flip_start() -> PositionTry {
    turned(Turn {
        swap: true,
        x: false,
        y: false,
    })
}

const fn turned(turn: Turn) -> PositionTry {
    PositionTry(Tried::Turned(None, turn))
}

/// With what `change` sets over its own style, as one of CSS's
/// `@position-try` rules.
///
/// It takes only what places a box: insets, margins, sizes and their
/// limits, `align_self`, `justify_self`, `position_anchor` and
/// `position_area`.
///
/// ```
/// use scenery_ui_style::{
///     Area, Style, Styled, flip_block, position_try, px,
/// };
///
/// let menu = Style::new()
///     .position_area(Area::Bottom)
///     .position_try_fallbacks([
///         flip_block(),
///         position_try(|s| s.position_area(Area::Right).width(px(90.0))),
///     ]);
/// ```
///
/// # Panics
///
/// If `change` sets anything else, or anything only in a state.
#[track_caller]
pub fn position_try(
    change: impl FnOnce(Style) -> Style,
) -> PositionTry {
    let style = change(Style::new());
    let sets: Vec<_> = style.declarations().cloned().collect();
    assert!(
        style.states() == super::State::NONE,
        "what is tried can't depend on a state"
    );
    for declaration in &sets {
        assert!(
            TRIED.has(declaration),
            "{declaration:?} doesn't place a box, so it can't be tried"
        );
    }
    let rule = TryRule {
        name: None,
        sets: Items::Shared(sets.into()),
    };
    PositionTry(Tried::Turned(Some(rule), Turn::default()))
}

impl PositionTry {
    /// What the macros write.
    #[doc(hidden)]
    pub const fn made(tried: Tried) -> Self {
        Self(tried)
    }

    /// This, and then `next`: `flip_block().then(flip_inline())` is CSS's
    /// `flip-block flip-inline`, the opposite corner.
    ///
    /// # Panics
    ///
    /// If either is an area, or `next` was made with [`position_try`].
    #[track_caller]
    pub fn then(self, next: Self) -> Self {
        let (Tried::Turned(rule, turn), Tried::Turned(None, then)) =
            (self.0, next.0)
        else {
            panic!("only flips can follow, and not after an area");
        };
        Self(Tried::Turned(rule, turn.then(then)))
    }
}

impl From<PositionArea> for PositionTry {
    fn from(area: PositionArea) -> Self {
        Self(Tried::Area(area))
    }
}

impl From<Area> for PositionTry {
    fn from(area: Area) -> Self {
        PositionArea::from(area).into()
    }
}

impl From<(Area, Area)> for PositionTry {
    #[track_caller]
    fn from(areas: (Area, Area)) -> Self {
        PositionArea::from(areas).into()
    }
}

/// The ways to place a node to try in turn, as CSS's
/// `position-try-fallbacks`. Made from one [`PositionTry`], or an array or
/// `Vec` of them.
#[derive(Clone, Debug, PartialEq)]
pub struct PositionTries(Items<PositionTry>);

impl PositionTries {
    /// CSS's `none`.
    pub const NONE: Self = Self::new(&[]);

    /// These, the first tried first.
    #[must_use]
    pub const fn new(tries: &'static [PositionTry]) -> Self {
        Self(Items::Static(tries))
    }
}

impl Deref for PositionTries {
    type Target = [PositionTry];

    fn deref(&self) -> &[PositionTry] {
        &self.0
    }
}

impl From<Vec<PositionTry>> for PositionTries {
    fn from(tries: Vec<PositionTry>) -> Self {
        Self(Items::Shared(tries.into()))
    }
}

impl<const N: usize> From<[PositionTry; N]> for PositionTries {
    fn from(tries: [PositionTry; N]) -> Self {
        Self(Items::Shared(tries.into()))
    }
}

impl From<PositionTry> for PositionTries {
    fn from(only: PositionTry) -> Self {
        [only].into()
    }
}

/// Which way of placing a node is tried first, as CSS's
/// `position-try-order`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PositionTryOrder {
    /// Its own style, then its fallbacks in turn.
    #[default]
    Normal,
    /// Whichever has the most room across.
    MostWidth,
    /// Whichever has the most room down.
    MostHeight,
}

/// Where a node placed by an anchor is hidden, as CSS's
/// `position-visibility`. Several are joined with `|`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PositionVisibility(u8);

impl PositionVisibility {
    /// Nowhere.
    pub const ALWAYS: Self = Self(0);
    /// Where it has no such anchor.
    pub const ANCHOR_VALID: Self = Self(1);
    /// Where its anchor is hidden, or scrolled out of sight. CSS's
    /// initial value.
    pub const ANCHOR_VISIBLE: Self = Self(1 << 1);
    /// Where it sticks out of what it is placed in however it is tried.
    pub const NO_OVERFLOW: Self = Self(1 << 2);

    /// Whether it has all of `other`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// This as bits.
    #[doc(hidden)]
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// What the macros write.
    #[doc(hidden)]
    #[must_use]
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }
}

impl Default for PositionVisibility {
    fn default() -> Self {
        Self::ANCHOR_VISIBLE
    }
}

impl BitOr for PositionVisibility {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// How long interest is shown or lost before it counts, as CSS's
/// `interest-delay-start` and `interest-delay-end`. A [`Time`] is one too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InterestDelay {
    /// As long as is usual: 250 ms to show, 150 ms to lose it.
    Normal,
    /// This long.
    Time(Time),
}

/// How a node is placed by an anchor, or is one: what few nodes have, and
/// so apart from the rest of a [`BoxStyle`].
#[derive(Clone, Debug, PartialEq)]
pub struct Anchoring {
    /// The names it is an anchor by.
    pub names: AnchorNames,
    /// Which names of the anchors in it are only for what is in it.
    pub scope: AnchorScope,
    /// The anchor it is placed by.
    pub anchor: PositionAnchor,
    /// Where around that it is placed.
    pub area: PositionArea,
    /// How else to place it where it doesn't fit, if any way.
    pub fallbacks: Option<Arc<[TryOption]>>,
    /// Which of those to try first.
    pub order: PositionTryOrder,
    /// Where it is hidden.
    pub visibility: PositionVisibility,
}

impl Default for Anchoring {
    fn default() -> Self {
        Self::INITIAL
    }
}

impl Anchoring {
    /// CSS's initial values, the default.
    pub const INITIAL: Self = Self {
        names: AnchorNames::NONE,
        scope: AnchorScope::None,
        anchor: PositionAnchor::Normal,
        area: PositionArea::NONE,
        fallbacks: None,
        order: PositionTryOrder::Normal,
        visibility: PositionVisibility::ANCHOR_VISIBLE,
    };
}

/// One of the ways to place a node, a [`PositionTry`] worked out for it.
#[derive(Clone, Debug, PartialEq)]
pub struct TryOption(Worked);

#[derive(Clone, Debug, PartialEq)]
enum Worked {
    Area(PositionArea),
    Turned(Option<Arc<Sets>>, Turn),
}

/// What a `@position-try` sets, worked out for a node.
#[derive(Clone, Debug, PartialEq)]
struct Sets {
    name: Option<AnchorName>,
    properties: Properties,
    /// Where their values are.
    style: BoxStyle,
}

impl TryOption {
    /// The name of the `@position-try` it is from, without CSS's leading
    /// dashes, if it is from one that has any.
    #[must_use]
    pub fn name(&self) -> Option<&'static str> {
        match &self.0 {
            Worked::Turned(Some(sets), _) => Some(sets.name?.name()),
            _ => None,
        }
    }

    /// Changes `style`, that of the node it is for, to this way.
    #[doc(hidden)]
    pub fn apply(&self, style: &mut BoxStyle) {
        match &self.0 {
            Worked::Area(area) => {
                style.anchoring_mut().area = *area;
            }
            Worked::Turned(sets, turn) => {
                if let Some(sets) = sets {
                    for property in sets.properties.iter() {
                        property.copy_box(&sets.style, style);
                    }
                }
                let mut area = style.area();
                turn.apply(style, &mut area);
                if area != style.area() {
                    style.anchoring_mut().area = area;
                }
            }
        }
    }

    /// Its area, or the name of its `@position-try` and how it is turned.
    #[cfg(feature = "devtools")]
    pub(crate) fn parts(
        &self,
    ) -> Result<PositionArea, (Option<Option<AnchorName>>, Turn)>
    {
        match &self.0 {
            Worked::Area(area) => Ok(*area),
            Worked::Turned(sets, turn) => {
                Err((sets.as_ref().map(|sets| sets.name), *turn))
            }
        }
    }
}

impl BoxStyle {
    /// How it is placed by an anchor, to change.
    pub(crate) fn anchoring_mut(&mut self) -> &mut Anchoring {
        Arc::make_mut(self.anchoring.get_or_insert_default())
    }

    /// Where around its anchor it is placed.
    fn area(&self) -> PositionArea {
        self.anchoring().area
    }

    /// How it is placed by an anchor, or is one.
    #[doc(hidden)]
    #[must_use]
    pub fn anchoring(&self) -> &Anchoring {
        static INITIAL: Anchoring = Anchoring::INITIAL;
        self.anchoring.as_deref().unwrap_or(&INITIAL)
    }

    /// Whether where it is placed depends on anchors, or could: it has
    /// other ways to be, or is hidden where it doesn't fit.
    #[doc(hidden)]
    #[must_use]
    pub fn is_anchored(&self) -> bool {
        use super::Position;
        if !matches!(
            self.position,
            Position::Absolute | Position::Fixed
        ) {
            return false;
        }
        let placed = self.anchoring.as_deref().is_some_and(|a| {
            a.area != PositionArea::NONE
                || a.anchor != PositionAnchor::Normal
                || a.fallbacks.is_some()
                || a.visibility
                    .contains(PositionVisibility::NO_OVERFLOW)
        });
        let centred = [self.align_self, self.justify_self]
            .contains(&Some(Align::AnchorCenter));
        placed
            || centred
            || self.placing_lengths().any(Dimension::has_anchors)
    }
}

/// What a length asks of an anchor, worked out for the property it is in.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnchorAsk {
    /// How far in from the box's start, or its `end`, a place on the
    /// anchor is, along `x` or down: `part` of the way from the anchor's
    /// start to its end.
    Side { x: bool, end: bool, part: f64 },
    /// How large the anchor is along `x`, or down.
    Size { x: bool },
}

impl AnchorPart {
    /// What it asks for in a property along `x`, or down; `inset` says
    /// that that is an inset, and whether from the end. `None` if it
    /// can't be used there.
    fn asks(self, x: bool, inset: Option<bool>) -> Option<AnchorAsk> {
        let side = match self {
            Self::Size(size) => {
                let x = match size {
                    AnchorSize::Same => x,
                    AnchorSize::Width => true,
                    AnchorSize::Height => false,
                };
                return Some(AnchorAsk::Size { x });
            }
            Self::Side(side) => side,
        };
        let end = inset?;
        let part = match side {
            AnchorSide::Inside => f64::from(end),
            AnchorSide::Outside => f64::from(!end),
            AnchorSide::Left if x => 0.0,
            AnchorSide::Right if x => 1.0,
            AnchorSide::Top if !x => 0.0,
            AnchorSide::Bottom if !x => 1.0,
            AnchorSide::Start => 0.0,
            AnchorSide::End => 1.0,
            AnchorSide::Percent(part) => part / 100.0,
            AnchorSide::Left
            | AnchorSide::Right
            | AnchorSide::Top
            | AnchorSide::Bottom => return None,
        };
        Some(AnchorAsk::Side { x, end, part })
    }
}

impl BoxStyle {
    /// Puts what `at` answers for each part of an anchor in place of it,
    /// in the lengths that place the box. One with no answer, and nothing
    /// to use without, is unset.
    #[doc(hidden)]
    pub fn settle_anchors(
        &mut self,
        mut at: impl FnMut(Option<AnchorName>, AnchorAsk) -> Option<f64>,
    ) {
        let Edges {
            top,
            right,
            bottom,
            left,
        } = &mut self.inset;
        let insets = [
            (left, true, Some(false)),
            (right, true, Some(true)),
            (top, false, Some(false)),
            (bottom, false, Some(true)),
        ];
        let sizes = [
            (&mut self.width, true, None),
            (&mut self.min_width, true, None),
            (&mut self.max_width, true, None),
            (&mut self.height, false, None),
            (&mut self.min_height, false, None),
            (&mut self.max_height, false, None),
        ];
        let mut settle = |length: &mut Dimension, x, inset, unset| {
            if length.has_anchors() {
                *length = length
                    .with_anchors(|name, part| {
                        at(name, part.asks(x, inset)?)
                    })
                    .unwrap_or(unset);
            }
        };
        for (length, x, inset) in insets.into_iter().chain(sizes) {
            settle(length, x, inset, Dimension::Auto);
        }
        let Edges {
            top,
            right,
            bottom,
            left,
        } = &mut self.margin;
        for (length, x) in [
            (left, true),
            (right, true),
            (top, false),
            (bottom, false),
        ] {
            settle(length, x, None, Dimension::Px(0.0));
        }
    }

    /// Calls `with` with each anchor its lengths name; `None` is its own.
    #[doc(hidden)]
    pub fn each_anchor(
        &self,
        mut with: impl FnMut(Option<AnchorName>),
    ) {
        for length in self.placing_lengths() {
            let Dimension::Calc(calc) = length else {
                continue;
            };
            for op in calc.ops() {
                if let CalcOp::Anchor(name, _)
                | CalcOp::AnchorOr(name, _) = op
                {
                    with(*name);
                }
            }
        }
    }

    /// The lengths that place it: its insets, margins, sizes and limits.
    fn placing_lengths(&self) -> impl Iterator<Item = &Dimension> {
        let sizes = [
            &self.width,
            &self.height,
            &self.min_width,
            &self.min_height,
            &self.max_width,
            &self.max_height,
        ];
        let edges = [&self.inset, &self.margin];
        edges.into_iter().flat_map(Edges::each_ref).chain(sizes)
    }

    /// Whether it is placed as `other` is, so that a way of placing it
    /// found for the one stands for the other: CSS's "fallback-sensitive
    /// changes" are all else.
    #[doc(hidden)]
    #[must_use]
    pub fn is_placed_as(&self, other: &Self) -> bool {
        let (a, b) = (self.anchoring(), other.anchoring());
        self.position == other.position
            && self.align_self == other.align_self
            && self.justify_self == other.justify_self
            && a.anchor == b.anchor
            && a.area == b.area
            && a.fallbacks == b.fallbacks
            && a.order == b.order
            && self.placing_lengths().eq(other.placing_lengths())
    }

    /// Takes on `other`'s value of `property`, if it is of the box.
    #[doc(hidden)]
    pub fn copy(&mut self, property: Property, other: &Self) {
        property.copy_box(other, self);
    }
}

/// The lengths that place a box, which its anchors settle.
#[doc(hidden)]
pub const PLACING_LENGTHS: Properties = {
    use Property as P;
    let others = 1 << P::AlignSelf as u32
        | 1 << P::JustifySelf as u32
        | 1 << P::PositionAnchor as u32
        | 1 << P::PositionArea as u32;
    Properties::from_bits(TRIED.bits() & !others)
};

/// The properties a `@position-try` can set.
pub(crate) const TRIED: Properties = {
    use Property as P;
    let all = [
        P::Top,
        P::Right,
        P::Bottom,
        P::Left,
        P::MarginTop,
        P::MarginRight,
        P::MarginBottom,
        P::MarginLeft,
        P::Width,
        P::Height,
        P::MinWidth,
        P::MinHeight,
        P::MaxWidth,
        P::MaxHeight,
        P::AlignSelf,
        P::JustifySelf,
        P::PositionAnchor,
        P::PositionArea,
    ];
    let mut bits = 0;
    let mut at = 0;
    while at < all.len() {
        bits |= 1 << all[at] as u32;
        at += 1;
    }
    Properties::from_bits(bits)
};

/// Works out `tries` for the node `to` is of, whose parent has `parent`'s.
/// Its other properties are settled, and kept as they are.
pub(super) fn work_out<'a>(
    tries: &'a Value<PositionTries>,
    to: &mut Resolving<'a>,
) {
    let tries = match tries {
        Value::Is(tries) => &**tries,
        Value::Keyword(Keyword::Inherit) => {
            to.cx.uses.add(super::Uses::BOX);
            to.boxed.anchoring_mut().fallbacks =
                to.parent_box.anchoring().fallbacks.clone();
            return;
        }
        _ => &[],
    };
    let options = tries.iter().map(|PositionTry(tried)| {
        TryOption(match tried {
            Tried::Area(area) => Worked::Area(*area),
            Tried::Turned(None, turn) => Worked::Turned(None, *turn),
            Tried::Turned(Some(rule), turn) => {
                let own = std::mem::replace(
                    &mut to.boxed,
                    BoxStyle::INITIAL,
                );
                let mut properties = Properties::NONE;
                for declaration in &*rule.sets {
                    declaration.apply(to);
                    properties.insert(declaration.properties());
                }
                let style = std::mem::replace(&mut to.boxed, own);
                let sets = Sets {
                    name: rule.name,
                    properties,
                    style,
                };
                Worked::Turned(Some(Arc::new(sets)), *turn)
            }
        })
    });
    let options: Vec<_> = options.collect();
    to.boxed.anchoring_mut().fallbacks =
        (!options.is_empty()).then(|| options.into());
}

/// Values that are kept as they are written, and that no variable holds.
macro_rules! kept {
    ($($ty:ty),+ $(,)?) => {$(
        impl Specified for $ty {
            type Computed = Self;

            fn compute(&self, _: &Context<'_>) -> Self {
                self.clone()
            }

            fn from_var(_: &VarValue) -> Option<Self> {
                None
            }
        }
    )+};
}

kept!(
    AnchorNames,
    AnchorScope,
    PositionAnchor,
    PositionArea,
    PositionTries,
    PositionTryOrder,
    PositionVisibility,
);

impl Specified for InterestDelay {
    /// In seconds; `None` for `normal`.
    type Computed = Option<f64>;

    fn compute(&self, cx: &Context<'_>) -> Option<f64> {
        match self {
            Self::Normal => None,
            Self::Time(time) => Some(time.compute(cx)),
        }
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        Time::from_var(value).map(Self::Time)
    }

    fn from_amount(
        kind: Kind,
        amount: Amount,
    ) -> Option<Option<f64>> {
        let seconds = Time::from_amount(kind, amount)?;
        Some(Some(seconds.max(0.0)))
    }
}

impl From<Time> for InterestDelay {
    fn from(time: Time) -> Self {
        Self::Time(time)
    }
}

/// Lets a property of type `$to` be set to each of the types after it, or
/// to a keyword.
macro_rules! takes {
    ($($to:ty: $($(#[$n:ident])? $from:ty),+;)+) => {$(
        $(takes!(@ $to, $from $(, $n)?);)+

        impl IntoValue<$to> for Keyword {
            fn into_value(self) -> Value<$to> {
                Value::Keyword(self)
            }
        }
    )+};
    (@ $to:ty, $from:ty) => {
        impl IntoValue<$to> for $from {
            fn into_value(self) -> Value<$to> {
                Value::Is(self.into())
            }
        }
    };
    (@ $to:ty, $from:ty, many) => {
        impl<const N: usize> IntoValue<$to> for [$from; N] {
            fn into_value(self) -> Value<$to> {
                Value::Is(self.into())
            }
        }
    };
}

takes! {
    AnchorNames: AnchorNames, &'static str, #[many] &'static str;
    AnchorScope: AnchorScope, &'static str, #[many] &'static str;
    PositionAnchor: PositionAnchor, &'static str;
    PositionArea: PositionArea, Area, (Area, Area);
    PositionTries: PositionTries, PositionTry, Vec<PositionTry>,
        #[many] PositionTry;
    PositionTryOrder: PositionTryOrder;
    PositionVisibility: PositionVisibility;
    InterestDelay: InterestDelay, Time;
}

impl IntoValue<InterestDelay> for Var {
    fn into_value(self) -> Value<InterestDelay> {
        Value::Var(self, None)
    }
}

super::value::calculated!(InterestDelay);

#[cfg(test)]
mod tests {
    use super::super::{
        Cascade, Inherited, State, Styled, em, pct, px,
    };
    use super::*;

    fn resolve(style: &Style) -> BoxStyle {
        let cascade = Cascade {
            rules: &[],
            style: Some(style),
            state: State::NONE,
            moving: &[],
        };
        let parent = Inherited::default();
        cascade.resolve(&parent, &BoxStyle::INITIAL).boxed
    }

    /// `style` placed in its only other way.
    fn tried(style: Style) -> BoxStyle {
        let mut boxed = resolve(&style);
        let options = boxed.anchoring().fallbacks.clone();
        options.expect("it has one")[0].apply(&mut boxed);
        boxed
    }

    /// Those of `expected` that a tactic turns.
    fn assert_alike(turned: &BoxStyle, expected: &Style) {
        let expected = resolve(expected);
        assert_eq!(turned.inset, expected.inset);
        assert_eq!(turned.margin, expected.margin);
        assert_eq!(turned.width, expected.width);
        assert_eq!(turned.max_height, expected.max_height);
        assert_eq!(turned.align_self, expected.align_self);
        assert_eq!(turned.justify_self, expected.justify_self);
        assert_eq!(turned.area(), expected.area());
    }

    #[test]
    fn flips_turn_all_that_places_a_node() {
        let from = Style::new()
            .top(anchor(AnchorSide::Bottom) + px(4.0))
            .left(anchor(AnchorSide::Percent(25.0)))
            .margin_top(px(1.0))
            .max_height(anchor_size(AnchorSize::Width))
            .align_self(Align::Start)
            .position_area((Area::Bottom, Area::SpanRight));
        let to = |tactic: PositionTry| {
            tried(from.clone().position_try_fallbacks(tactic))
        };
        assert_alike(
            &to(flip_block()),
            &Style::new()
                .bottom(anchor(AnchorSide::Top) + px(4.0))
                .left(anchor(AnchorSide::Percent(25.0)))
                .margin_bottom(px(1.0))
                .max_height(anchor_size(AnchorSize::Width))
                .align_self(Align::End)
                .position_area((Area::Top, Area::SpanRight)),
        );
        assert_alike(
            &to(flip_inline()),
            &Style::new()
                .top(anchor(AnchorSide::Bottom) + px(4.0))
                .right(anchor(AnchorSide::Percent(75.0)))
                .margin_top(px(1.0))
                .max_height(anchor_size(AnchorSize::Width))
                .align_self(Align::Start)
                .position_area((Area::Bottom, Area::SpanLeft)),
        );
        let turned = to(flip_start());
        assert_alike(
            &turned,
            &Style::new()
                .left(anchor(AnchorSide::Right) + px(4.0))
                .top(anchor(AnchorSide::Percent(25.0)))
                .margin_left(px(1.0))
                .justify_self(Align::Start)
                .position_area((Area::Right, Area::SpanBottom)),
        );
        let height = anchor_size(AnchorSize::Height);
        let wide = resolve(&Style::new().max_width(height));
        assert_eq!(turned.max_width, wide.max_width);
        // One after another is as one flip of what the other did.
        let one = to(flip_inline().then(flip_start()));
        let other = to(flip_start().then(flip_block()));
        assert_eq!(one.inset, other.inset);
        assert_eq!(one.area(), other.area());
    }

    #[test]
    fn a_position_to_try_is_set_over_the_rest() {
        let style = tried(
            Style::new()
                .font_size(px(10.0))
                .top(px(1.0))
                .left(px(2.0))
                .position_try_fallbacks(
                    position_try(|s| {
                        s.left(em(2.0)).position_area(Area::Left)
                    })
                    .then(flip_inline()),
                ),
        );
        assert_eq!(style.inset.top, Dimension::Px(1.0));
        assert_eq!(style.inset.left, Dimension::Auto);
        assert_eq!(style.inset.right, Dimension::Px(20.0));
        assert_eq!(style.area(), Area::Right.into());
    }

    #[test]
    #[should_panic(expected = "doesn't place a box")]
    fn only_what_places_a_box_can_be_tried() {
        let _ = position_try(|s| s.opacity(0.0));
    }

    #[test]
    #[should_panic(expected = "don't go together")]
    fn an_area_has_a_word_for_each_way() {
        let _ = PositionArea::from((Area::Top, Area::Bottom));
    }

    #[test]
    fn a_length_with_an_anchor_waits_for_where_that_is() {
        let below = anchor(AnchorSide::Bottom);
        let style = Style::new()
            .top(below.or(pct(50.0)) * 2.0 + px(4.0))
            .left(below.of("a") + px(1.0));
        let style = resolve(&style);
        let top =
            |at: Option<f64>| style.inset.top.with_anchors(|_, _| at);
        assert!(style.inset.top.has_anchors());
        assert_eq!(top(Some(10.0)), Some(Dimension::Px(24.0)));
        let without = top(None).and_then(|top| top.at(100.0));
        assert_eq!(without, Some(104.0));
        assert_eq!(style.inset.left.with_anchors(|_, _| None), None);
    }

    #[test]
    fn what_is_said_of_no_anchor_costs_nothing() {
        let style = Style::new()
            .position_anchor(PositionAnchor::Normal)
            .position_try_fallbacks(PositionTries::NONE);
        assert_eq!(resolve(&style), BoxStyle::INITIAL);
    }
}
