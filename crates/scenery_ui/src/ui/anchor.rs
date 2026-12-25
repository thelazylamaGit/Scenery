//! CSS anchor positioning: placing boxes by where others were laid out.
//!
//! Layout knows nothing of anchors. After it ran, this pass works out
//! where each box placed by one goes, and gives layout a style with plain
//! lengths in place of what the anchors say, which it reads from then on.
//! A box that fits nowhere it is allowed is tried in each of its ways in
//! turn. Boxes that don't depend on each other are laid out together, so
//! that many take as few layouts as one.
//!
//! What a box is placed by is compared with what it was in the last
//! frame, and one with nothing changed is left alone.

use std::collections::HashMap;

use kurbo::{Point, Rect, Size, Vec2};
use scenery_ui_style::{AnchorAsk, PLACING_LENGTHS, Track};

use super::Ui;
use super::frame::Work;
use super::motion::Moves;
use super::scroll::clamp;
use super::transition::{timing_for, tween};
use crate::flags::Flags;
use crate::layout::CalcOwner;
use crate::node::NodeId;
use crate::paint::snap;
use crate::style::{
    Align, AnchorName, BoxStyle, Dimension, Position, PositionAnchor,
    PositionArea, PositionTryOrder, PositionVisibility, Visibility,
};
use crate::style_store::{Laid, StyleId};

/// How finely boxes are placed, in parts of a logical pixel: few enough
/// that layout's sums are exact, so moving a box never sizes it anew.
const PARTS: f64 = 64.0;

/// By how much a box may stick out and still fit.
const SLACK: f64 = 1.0 / 32.0;

fn round(value: f64) -> f64 {
    (value * PARTS).round() / PARTS
}

/// The boxes that anchors place, and the nodes that have names to be
/// anchors by.
#[derive(Default)]
pub(super) struct Anchors {
    boxes: Vec<Anchored>,
    named: Vec<NodeId>,
    /// Whether a box was hidden, and what is in it can't have focus.
    hid: bool,
}

/// A box that anchors place.
struct Anchored {
    node: NodeId,
    /// Where it is, while it is there.
    placement: Option<Box<Placement>>,
}

/// Where a box was put, and what that was worked out from.
struct Placement {
    /// Its style, held.
    style: StyleId,
    /// The anchors that it may ask for, in any of its ways.
    asked: Vec<PositionAnchor>,
    seen: Surroundings,
    /// Which way it is placed: its own style's, or a fallback's from 1.
    chosen: usize,
    /// Whether that fits.
    fits: bool,
    /// How far each anchor was scrolled when it was chosen, which is where
    /// it stays placed by: CSS's "remembered scroll offsets".
    remembered: Vec<(NodeId, Vec2)>,
    /// The lengths its anchors came to, which transitions go by.
    used: BoxStyle,
    /// What layout was given, and how far from there it was then moved.
    given: Option<Given>,
    moved: Vec2,
    /// What layout made of that.
    location: Point,
    size: Size,
}

/// What layout reads of a box: a style without anchors, and along which
/// axes it is aligned even if it sticks out by that.
#[derive(Clone, PartialEq)]
struct Given {
    style: BoxStyle,
    exact: [bool; 2],
    /// The size of the block, which insets from its end go by.
    block: Size,
}

/// What a box is placed by.
#[derive(Clone, PartialEq)]
struct Surroundings {
    block: Block,
    /// For each it asks for, the anchor.
    anchors: Vec<Option<Near>>,
}

/// The padding box of what a box is laid out in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Block {
    origin: Point,
    size: Size,
    /// That, or how far it scrolls.
    reach: Size,
}

/// An anchor, as the box that asks for it sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Near {
    node: NodeId,
    /// Its box from the corner of the [`Block`], with nothing scrolled.
    rect: Rect,
    /// How far what scrolls it, and not the box, moves it.
    offset: Vec2,
    /// Whether any of it can be seen from where the box is.
    visible: bool,
}

/// One way to place a box, worked out.
struct Way {
    given: Given,
    axes: [Axis; 2],
    /// Whether it needs an anchor of its own that isn't there.
    missing: bool,
}

/// One axis of a [`Way`].
#[derive(Clone, Copy, Debug, Default)]
struct Axis {
    /// What it is placed in, from the block's start: CSS's "inset-modified
    /// containing block". `None` where it would be in the flow.
    room: Option<(f64, f64)>,
    /// The middle of its anchor, if it goes over that.
    center: Option<f64>,
    /// Whether it moves along as its anchor is scrolled.
    follows: bool,
}

/// A box being placed.
struct Job {
    /// Its place in the list.
    at: usize,
    seen: Surroundings,
    /// Which ways are left to try.
    left: Vec<usize>,
    /// The one to go with if none fits.
    last: usize,
    /// Whether it wasn't there before.
    appears: bool,
    /// Whether every way is tried again, rather than others than it has.
    renewed: bool,
    /// Whether anything hangs on that it fits.
    judged: bool,
    step: Step,
}

enum Step {
    Try(usize),
    /// Layout has it that way: does it fit?
    Check(usize, Box<Way>),
    Choose(usize, bool),
    /// Layout has it as it is chosen: move it to its anchor.
    Move(Box<Way>),
    Done,
}

/// The anchors with a name, by that and what it is only for.
type Names = HashMap<(AnchorName, Option<NodeId>), Vec<NodeId>>;

/// What an anchor is asked for by, of a box styled `style` that names
/// none.
fn default_anchor(style: &BoxStyle) -> PositionAnchor {
    let anchoring = style.anchoring();
    match anchoring.anchor {
        PositionAnchor::Normal
            if anchoring.area == PositionArea::NONE =>
        {
            PositionAnchor::None
        }
        PositionAnchor::Normal => PositionAnchor::Auto,
        anchor => anchor,
    }
}

/// `style` in the way `way` has it.
fn in_way(style: &BoxStyle, way: usize) -> BoxStyle {
    let mut style = style.clone();
    if let Some(at) = way.checked_sub(1) {
        let fallbacks = style.anchoring().fallbacks.clone();
        if let Some(option) =
            fallbacks.as_deref().and_then(|all| all.get(at))
        {
            option.apply(&mut style);
        }
    }
    style
}

/// Every anchor `style` asks for, in any of its ways.
fn asked(style: &BoxStyle) -> Vec<PositionAnchor> {
    let mut all = Vec::new();
    for way in 0..=ways(style) {
        let style = in_way(style, way);
        let own = default_anchor(&style);
        let mut add = |anchor| {
            if anchor != PositionAnchor::None
                && !all.contains(&anchor)
            {
                all.push(anchor);
            }
        };
        add(own);
        style.each_anchor(|name| {
            add(name.map_or(own, PositionAnchor::Name));
        });
    }
    all
}

/// How many fallbacks `style` has.
fn ways(style: &BoxStyle) -> usize {
    style.anchoring().fallbacks.as_deref().map_or(0, <[_]>::len)
}

/// Where anchors are taken to be scrolled.
#[derive(Clone, Copy)]
enum Scrolled {
    /// Where they were when the box's way was chosen.
    Then,
    /// Where they are.
    Now,
}

impl Scrolled {
    /// For the way a box is in, if `own`, or another.
    fn of(own: bool) -> Self {
        if own { Self::Then } else { Self::Now }
    }
}

/// What a way of placing a box is worked out with.
struct Around<'a> {
    block: &'a Block,
    asked: &'a [PositionAnchor],
    anchors: &'a [Option<Near>],
    /// Where the anchors are taken to be scrolled, or `None` for where
    /// they are.
    remembered: Option<&'a [(NodeId, Vec2)]>,
}

impl Around<'_> {
    fn near(&self, anchor: PositionAnchor) -> Option<&Near> {
        let at = self.asked.iter().position(|&a| a == anchor)?;
        self.anchors[at].as_ref()
    }

    /// Where `near` is taken to be, in the parts boxes are placed by.
    fn rect(&self, near: &Near) -> Rect {
        let remembered = self.remembered.and_then(|all| {
            all.iter().find(|(node, _)| *node == near.node)
        });
        let offset = remembered.map_or(near.offset, |(_, by)| *by);
        let rect = near.rect + offset;
        Rect::new(
            round(rect.x0),
            round(rect.y0),
            round(rect.x1),
            round(rect.y1),
        )
    }

    /// The part of the block that a box styled `style` is placed in,
    /// before its insets, by axis, and which area that is of what
    /// surrounds its anchor, if it is one.
    fn region(
        &self,
        style: &BoxStyle,
    ) -> ([(f64, f64); 2], Option<[Track; 2]>) {
        let Block { size, reach, .. } = *self.block;
        let near = self.near(default_anchor(style));
        let whole =
            |size: Size| [(0.0, size.width), (0.0, size.height)];
        let Some(near) = near else {
            return (whole(size), None);
        };
        let rect = self.rect(near);
        let Some((x, y)) = style.anchoring().area.tracks() else {
            let mut region = whole(size);
            let reach = whole(reach);
            let aligns = [style.justify_self, style.align_self];
            for (at, align) in aligns.into_iter().enumerate() {
                if align == Some(Align::AnchorCenter) {
                    region[at] = reach[at];
                }
            }
            return (region, None);
        };
        let part = |track, from: f64, to: f64, reach: f64| {
            let (start, end) = (from.min(0.0), to.max(reach));
            match track {
                Track::Start => (start, from),
                Track::Center => (from, to),
                Track::End => (to, end),
                Track::SpanStart => (start, to),
                Track::SpanEnd => (from, end),
                Track::SpanAll => (start, end),
            }
        };
        let region = [
            part(x, rect.x0, rect.x1, reach.width),
            part(y, rect.y0, rect.y1, reach.height),
        ];
        (region, Some([x, y]))
    }

    /// Puts the lengths its anchors come to in `style`. Returns along
    /// which axes its insets go by its own anchor, and whether it asks for
    /// that and has none.
    fn settle(&self, style: &mut BoxStyle) -> ([bool; 2], bool) {
        let own = default_anchor(style);
        let (region, _) = self.region(style);
        let default = self.near(own);
        let mut follows = [false; 2];
        let mut missing = false;
        style.settle_anchors(|name, ask| {
            let anchor = name.map_or(own, PositionAnchor::Name);
            let near = self.near(anchor);
            missing |= near.is_none() && name.is_none();
            let near = near?;
            let rect = self.rect(near);
            Some(match ask {
                AnchorAsk::Size { x: true } => rect.width(),
                AnchorAsk::Size { x: false } => rect.height(),
                AnchorAsk::Side { x, end, part } => {
                    let axis = usize::from(!x);
                    // One that scrolls as it does will do.
                    follows[axis] |= default.is_some_and(|own| {
                        own.node == near.node
                            || own.offset == near.offset
                    });
                    let (from, to) = match x {
                        true => (rect.x0, rect.x1),
                        false => (rect.y0, rect.y1),
                    };
                    let at = from + (to - from) * part;
                    let (start, stop) = region[axis];
                    if end { stop - at } else { at - start }
                }
            })
        });
        (follows, missing)
    }

    /// How layout places a box styled `style`, whose lengths are
    /// settled.
    fn way(
        &self,
        style: &BoxStyle,
        (follows, missing): ([bool; 2], bool),
    ) -> Way {
        let own = default_anchor(style);
        let near = self.near(own);
        let anchor = near.map(|near| self.rect(near));
        let (region, area) = self.region(style);
        let mut given = Given {
            style: style.clone(),
            exact: [false; 2],
            block: self.block.size,
        };
        let out = &mut given.style;
        // What placed it is in its lengths now.
        out.anchoring = None;
        let width = region[0].1 - region[0].0;
        let mut axes = [Axis::default(); 2];
        let lengths = [
            (
                [&mut out.inset.left, &mut out.inset.right],
                [&mut out.margin.left, &mut out.margin.right],
                [
                    &mut out.width,
                    &mut out.min_width,
                    &mut out.max_width,
                ],
                &mut out.justify_self,
                self.block.size.width,
            ),
            (
                [&mut out.inset.top, &mut out.inset.bottom],
                [&mut out.margin.top, &mut out.margin.bottom],
                [
                    &mut out.height,
                    &mut out.min_height,
                    &mut out.max_height,
                ],
                &mut out.align_self,
                self.block.size.height,
            ),
        ];
        let mut centers = false;
        for (at, (insets, margins, sizes, align, block)) in
            lengths.into_iter().enumerate()
        {
            let (from, to) = region[at];
            let inset = insets.each_ref().map(|i| i.at(to - from));
            let lone = inset[0].is_some() != inset[1].is_some();
            let track = area.map(|area| area[at]);
            let mut centered = *align == Some(Align::AnchorCenter);
            if let (None, Some(track)) = (&*align, track) {
                *align = match track {
                    // Towards the inset it has, wherever that puts it.
                    _ if lone => {
                        given.exact[at] = true;
                        Some(match inset[0] {
                            Some(_) => Align::Start,
                            None => Align::End,
                        })
                    }
                    Track::Center => Some(Align::Center),
                    Track::Start | Track::SpanStart => {
                        Some(Align::End)
                    }
                    Track::End | Track::SpanEnd => Some(Align::Start),
                    Track::SpanAll => {
                        centered = true;
                        None
                    }
                };
            }
            centers |= centered;
            let axis = &mut axes[at];
            axis.follows = follows[at];
            if centered && let Some(anchor) = anchor {
                axis.center = Some(match at {
                    0 => anchor.center().x,
                    _ => anchor.center().y,
                });
                *align = Some(Align::Start);
            }
            let placed = track.is_some() || axis.center.is_some();
            axis.follows |= placed;
            let [start, end] =
                inset.map(|i| i.or(placed.then_some(0.0)));
            if start.is_some() || end.is_some() {
                axis.room = Some((
                    from + start.unwrap_or(0.0),
                    to - end.unwrap_or(0.0),
                ));
            }
            let px = |value: f64| Dimension::Px(round(value));
            let [first, last] = insets;
            if let Some(start) = start {
                *first = px(from + start);
            }
            if let Some(end) = end {
                *last = Dimension::Px(block - round(to - end));
            }
            for margin in margins {
                match margin.at(width) {
                    Some(margin_px) => *margin = px(margin_px),
                    None if placed => *margin = Dimension::Px(0.0),
                    None => {}
                }
            }
            if placed {
                // Its percentages are of that part.
                for size in sizes {
                    if let Some(px) = size.at(to - from) {
                        *size = Dimension::Px(px.max(0.0));
                    }
                }
            }
        }
        let area = style.anchoring().area != PositionArea::NONE;
        Way {
            given,
            axes,
            missing: missing || ((area || centers) && near.is_none()),
        }
    }
}

/// How layout has a box, along one axis.
#[derive(Clone, Copy, Debug)]
struct Along {
    start: f64,
    size: f64,
    margin: (f64, f64),
}

impl Along {
    fn outer(self) -> f64 {
        self.margin.0 + self.size + self.margin.1
    }

    /// How far from there it goes, in `axis` of a block `reach` long whose
    /// anchor is now `scrolled` from where it was taken to be.
    fn moves(self, axis: &Axis, reach: f64, scrolled: f64) -> f64 {
        let mut by = 0.0;
        if let (Some(center), Some((from, to))) =
            (axis.center, axis.room)
        {
            let outer = self.outer();
            let wanted = center - outer / 2.0;
            // It stays in its part, or else in the whole.
            let within = |from: f64, to: f64| {
                (outer <= to - from + SLACK)
                    .then(|| wanted.min(to - outer).max(from))
            };
            let (first, last) = (from.min(0.0), to.max(reach));
            let start = within(from, to)
                .or_else(|| within(first, last))
                .unwrap_or(first);
            by = start - (self.start - self.margin.0);
        }
        if axis.follows {
            by += scrolled;
        }
        // Less moves nothing that shows.
        if by.abs() < 0.5 / PARTS { 0.0 } else { by }
    }

    /// Whether it is all in `axis`'s part of a block `reach` long, once it
    /// is moved `by`.
    fn fits(self, axis: &Axis, reach: f64, by: f64) -> bool {
        let (from, to) = axis.room.unwrap_or((0.0, reach));
        let start = self.start - self.margin.0 + by;
        from <= to
            && start >= from - SLACK
            && start + self.outer() <= to + SLACK
    }
}

/// Where `given` goes `by` further, from where `has` says layout put it:
/// with both its insets moved, so that it is sized as it was.
fn move_given(
    given: &Given,
    axes: &[Axis; 2],
    has: [Along; 2],
    by: Vec2,
) -> Given {
    let mut out = given.clone();
    let style = &mut out.style;
    let lengths = [
        (
            [&mut style.inset.left, &mut style.inset.right],
            [&style.margin.left, &style.margin.right],
            &mut style.justify_self,
            given.block.width,
            by.x,
        ),
        (
            [&mut style.inset.top, &mut style.inset.bottom],
            [&style.margin.top, &style.margin.bottom],
            &mut style.align_self,
            given.block.height,
            by.y,
        ),
    ];
    for (at, (insets, margins, align, block, by)) in
        lengths.into_iter().enumerate()
    {
        let Some((from, to)) = axes[at].room.filter(|_| by != 0.0)
        else {
            continue;
        };
        let both = insets.iter().all(|i| **i != Dimension::Auto);
        // Those take what room is left.
        let spread =
            both && margins.iter().any(|m| **m == Dimension::Auto);
        let start = if spread {
            from + by
        } else {
            has[at].start - has[at].margin.0 + by
        };
        let start = round(start);
        let end = start + (round(to) - round(from)).max(0.0);
        // If layout can't have it exactly, more room keeps what fills it
        // on as many lines, and less may not.
        let spare = f64::from(block * PARTS % 1.0 != 0.0) / PARTS;
        let [first, last] = insets;
        *first = Dimension::Px(start);
        *last = Dimension::Px(block - end - spare);
        let stretches =
            both && matches!(align, None | Some(Align::Stretch));
        if !stretches && !spread {
            *align = Some(Align::Start);
        }
        out.exact[at] = true;
    }
    out
}

impl Given {
    fn laid(&self, slot: usize) -> Box<Laid> {
        use cephal::style::AlignmentSafety;
        let mut laid = Laid::new(&self.style, CalcOwner::node(slot));
        let engine = &mut laid.engine;
        for (exact, align) in self
            .exact
            .into_iter()
            .zip([&mut engine.justify_self, &mut engine.align_self])
        {
            if exact && let Some(align) = align {
                align.safety = AlignmentSafety::Unsafe;
            }
        }
        Box::new(laid)
    }
}

impl Anchors {
    /// Notes whether anchors place `id`, and whether it is one by a name,
    /// as its style goes from `was` to `is`.
    pub(super) fn note(
        &mut self,
        id: NodeId,
        was: &BoxStyle,
        is: &BoxStyle,
    ) {
        // One that no longer is, is let go of by the pass.
        if is.is_anchored()
            && !was.is_anchored()
            && self.boxes.iter().all(|anchored| anchored.node != id)
        {
            self.boxes.push(Anchored {
                node: id,
                placement: None,
            });
        }
        let has_names =
            |style: &BoxStyle| !style.anchoring().names.is_empty();
        match (has_names(was), has_names(is)) {
            (false, true) => self.named.push(id),
            (true, false) => {
                self.named.retain(|&named| named != id);
            }
            _ => {}
        }
    }
}

// What there is.

impl Ui {
    /// Which of `id`'s
    /// [`position_try_fallbacks`](crate::style::Styled::position_try_fallbacks)
    /// the last [`frame`](Self::frame) placed it by, the first being 0;
    /// `None` if by its own style, or if none place it.
    ///
    /// Until there is CSS's `@container anchored(fallback: ..)`, a node can
    /// be styled by it from Rust: to turn an arrow, say.
    #[must_use]
    pub fn position_fallback(&self, id: NodeId) -> Option<usize> {
        let boxes = &self.anchors.boxes;
        let anchored = boxes.iter().find(|b| b.node == id)?;
        anchored.placement.as_ref()?.chosen.checked_sub(1)
    }

    /// What `id` is laid out in: its parent, or if it is out of the flow,
    /// the nearest that is positioned or moved. `None` for the window.
    fn block_of(&self, id: NodeId) -> Option<NodeId> {
        let style =
            |id: NodeId| self.store.get(self.styles[id.slot()]);
        let holds = |id: NodeId| {
            let style = style(id);
            style.position != Position::Static
                || style.translate.is_some()
        };
        let mut at = self.parent(id);
        match style(id).position {
            Position::Fixed => return None,
            Position::Absolute => {
                while let Some(id) = at
                    && !holds(id)
                {
                    at = self.parent(id);
                }
            }
            Position::Static | Position::Relative => {}
        }
        at
    }

    /// Where layout put `id`'s corner in its window, with nothing
    /// scrolled.
    fn laid_at(&self, id: NodeId) -> Point {
        let mut at = Vec2::ZERO;
        let mut next = Some(id);
        while let Some(id) = next {
            let location = self.layout.get(id.slot()).location;
            at += Vec2::new(location.x.into(), location.y.into());
            next = self.parent(id);
        }
        at.to_point()
    }

    /// As [`laid_at`](Self::laid_at), all of its border box.
    fn laid_rect(&self, id: NodeId) -> Rect {
        let size = self.layout.get(id.slot()).size;
        Rect::from_origin_size(
            self.laid_at(id),
            (f64::from(size.width), f64::from(size.height)),
        )
    }

    /// As [`laid_at`](Self::laid_at), its padding box.
    fn laid_padding(&self, id: NodeId) -> Rect {
        let rect = self.laid_rect(id);
        let border = self.layout.get(id.slot()).border;
        Rect::new(
            rect.x0 + f64::from(border.left),
            rect.y0 + f64::from(border.top),
            rect.x1 - f64::from(border.right),
            rect.y1 - f64::from(border.bottom),
        )
    }

    /// What a box laid out in `block` of `window` is placed in.
    fn block(&self, window: usize, block: Option<NodeId>) -> Block {
        let Some(id) = block else {
            let size = self.windows[window].size;
            return Block {
                origin: Point::ZERO,
                size,
                reach: size,
            };
        };
        let rect = self.laid_padding(id);
        let size = rect.size();
        let style = self.store.get(self.styles[id.slot()]);
        let reach = self.layout.inflow_reach(id.slot());
        let further = |scrolls: bool, size: f64, reach: f64| {
            if scrolls { size.max(reach) } else { size }
        };
        Block {
            origin: rect.origin(),
            size,
            reach: Size::new(
                further(
                    style.overflow_x.scrolls(),
                    size.width,
                    reach.width,
                ),
                further(
                    style.overflow_y.scrolls(),
                    size.height,
                    reach.height,
                ),
            ),
        }
    }

    /// How far `id` moves what is in it by being scrolled, in the whole
    /// physical pixels it is drawn by, as layout has it now.
    fn moves_content(&self, id: NodeId) -> Vec2 {
        let slot = id.slot();
        if !self.places[slot].scrolls
            || !self.store.get(self.styles[slot]).clips()
        {
            return Vec2::ZERO;
        }
        let offset = self.scroll_offset(id).unwrap_or_default();
        let shown =
            clamp(offset, self.scroll_range(id)) + self.stretch(id);
        let scale = self
            .window_of(id)
            .map_or(1.0, |window| self.windows[window].scale);
        Vec2::new(snap(-shown.x, scale), snap(-shown.y, scale))
    }

    /// How far all that `id` is in moves it by being scrolled.
    fn scrolled_by(&self, id: NodeId) -> Vec2 {
        let mut by = Vec2::ZERO;
        let mut at = id;
        while !self.is_on_top(at)
            && let Some(parent) = self.parent(at)
        {
            by += self.moves_content(parent);
            at = parent;
        }
        by
    }

    /// How far `id` and what it is in are moved by their `translate`, up
    /// to `block`, whose own moves all that is placed in it alike.
    fn translated_to(
        &self,
        id: Option<NodeId>,
        block: Option<NodeId>,
    ) -> Vec2 {
        self.lineage_of(id)
            .take_while(|&at| !self.is_below(block, at))
            .map(|at| self.translated(at))
            .sum()
    }

    /// Whether any of `anchor` shows past what clips it on the way out to
    /// `block`.
    fn shows_in(
        &self,
        anchor: NodeId,
        block: Option<NodeId>,
    ) -> bool {
        let hidden = |id: NodeId| {
            self.flags(id)
                .is_some_and(|f| f.contains(Flags::FORCE_HIDDEN))
        };
        let slot = anchor.slot();
        if self.inherited[slot].presence.visibility
            == Visibility::Hidden
            || self.lineage(anchor).any(hidden)
        {
            return false;
        }
        let rect = self.laid_rect(anchor);
        let ink = self.places[slot].ink;
        let mut shown = match ink.is_zero_area() {
            true => rect,
            false => rect.union(ink + rect.origin().to_vec2()),
        } + self.translated(anchor);
        let sized = !shown.is_zero_area();
        let mut at = anchor;
        while !self.is_on_top(at)
            && let Some(parent) = self.parent(at)
            && !self.is_below(block, parent)
        {
            at = parent;
            shown = shown + self.moves_content(at);
            if self.store.get(self.styles[at.slot()]).clips() {
                let port = self.laid_padding(at);
                shown = Rect::new(
                    shown.x0.max(port.x0),
                    shown.y0.max(port.y0),
                    shown.x1.min(port.x1),
                    shown.y1.min(port.y1),
                );
                let (width, height) = (shown.width(), shown.height());
                if width.min(height) < 0.0
                    || (sized && width.min(height) <= 0.0)
                {
                    return false;
                }
            }
            shown = shown + self.translated(at);
        }
        true
    }
}

// Which anchor.

impl Ui {
    /// Whether `a` comes before `b` in the tree: what holds another does.
    fn is_before(&self, a: NodeId, b: NodeId) -> bool {
        let path = |id| {
            let mut path: Vec<_> = self.lineage(id).collect();
            path.reverse();
            path
        };
        let (a, b) = (path(a), path(b));
        let shared =
            a.iter().zip(&b).take_while(|(a, b)| a == b).count();
        let (Some(&a), Some(&b)) = (a.get(shared), b.get(shared))
        else {
            return a.len() < b.len();
        };
        let mut next = Some(a);
        while let Some(id) = next {
            if id == b {
                return true;
            }
            next = self.nodes.get(id.0).and_then(|n| n.next_sibling);
        }
        false
    }

    /// How high over its window's content `id` is, which is 0.
    fn height_of(&self, window: usize, id: NodeId) -> usize {
        self.lineage(id)
            .find(|&id| self.is_on_top(id))
            .and_then(|id| {
                let top = &self.windows[window].top;
                top.iter().position(|entry| entry.node == id)
            })
            .map_or(0, |at| at + 1)
    }

    /// CSS's "acceptable anchor element": whether `anchor` is there, and
    /// always laid out before `id`, which goes by it.
    fn can_anchor(&self, anchor: NodeId, id: NodeId) -> bool {
        if !self.contains(anchor) || self.is_gone(anchor) {
            return false;
        }
        let Some(window) = self.window_of(id) else {
            return false;
        };
        if self.window_of(anchor) != Some(window) {
            return false;
        }
        let (block, layer) =
            (self.block_of(id), self.height_of(window, id));
        let mut at = Some(anchor);
        while let Some(next) = at {
            let around = self.block_of(next);
            if around == block && next != id {
                let style = self.store.get(self.styles[next.slot()]);
                let in_flow = matches!(
                    style.position,
                    Position::Static | Position::Relative
                );
                let under = self.height_of(window, next);
                if under < layer
                    || (under == layer
                        && (in_flow || self.is_before(next, id)))
                {
                    return true;
                }
            }
            at = around;
        }
        false
    }

    /// The nearest that `id` is in that keeps `name` for what is in it.
    fn scope_of(
        &self,
        id: NodeId,
        name: AnchorName,
    ) -> Option<NodeId> {
        self.lineage(id).find(|id| {
            let style = self.store.get(self.styles[id.slot()]);
            style.anchoring().scope.has(name)
        })
    }

    fn names(&self) -> Names {
        let mut names = Names::new();
        for &id in &self.anchors.named {
            let style = self.store.get(self.styles[id.slot()]);
            for &name in &*style.anchoring().names {
                let scope = self.scope_of(id, name);
                names.entry((name, scope)).or_default().push(id);
            }
        }
        names
    }

    /// CSS's "target anchor element": what `id` means by `anchor`.
    fn anchor_of(
        &self,
        id: NodeId,
        anchor: PositionAnchor,
        names: &mut Option<Names>,
    ) -> Option<NodeId> {
        let found = match anchor {
            PositionAnchor::Normal | PositionAnchor::None => None,
            PositionAnchor::Auto => self.source_of(id),
            PositionAnchor::Node(bits) => {
                Some(NodeId::from_bits(bits))
            }
            PositionAnchor::MatchParent => {
                let parent = self.parent(id)?;
                let style =
                    self.store.get(self.styles[parent.slot()]);
                self.anchor_of(parent, default_anchor(style), names)
            }
            PositionAnchor::Name(name) => {
                let names = names.get_or_insert_with(|| self.names());
                let scope = self
                    .parent(id)
                    .and_then(|parent| self.scope_of(parent, name));
                let named = names.get(&(name, scope))?;
                let mut found: Option<(NodeId, bool)> = None;
                for &anchor in named {
                    if !self.can_anchor(anchor, id) {
                        continue;
                    }
                    let around = self.is_below(Some(id), anchor);
                    let better = found.is_none_or(|(last, holds)| {
                        // What holds it is before any other, and the
                        // nearest of those comes last.
                        (around && !holds)
                            || (around == holds
                                && self.is_before(last, anchor))
                    });
                    if better {
                        found = Some((anchor, around));
                    }
                }
                return found.map(|(anchor, _)| anchor);
            }
        };
        found.filter(|&anchor| self.can_anchor(anchor, id))
    }
}

// The pass.

impl Ui {
    /// Whether focus may be in what the last pass hid. Forgets it.
    pub(super) fn anchors_hid(&mut self) -> bool {
        std::mem::take(&mut self.anchors.hid)
    }

    /// Places what anchors do, now that the rest is laid out.
    pub(super) fn place_anchored(&mut self, work: &mut Work) {
        if self.anchors.boxes.is_empty() || work.is_clean() {
            return;
        }
        let mut boxes = std::mem::take(&mut self.anchors.boxes);
        boxes.retain_mut(|anchored| {
            let id = anchored.node;
            let live = self.contains(id);
            let stays = live
                && self
                    .store
                    .get(self.styles[id.slot()])
                    .is_anchored();
            if (!stays || self.is_gone(id))
                && let Some(placement) = anchored.placement.take()
            {
                self.store.release(placement.style);
            }
            if live && !stays {
                self.force_hidden(id, false, work);
            }
            stays
        });
        let nodes = &self.nodes;
        self.anchors.named.retain(|id| nodes.contains(id.0));

        let mut waiting: Vec<usize> = (0..boxes.len())
            .filter(|&at| {
                let id = boxes[at].node;
                !self.is_gone(id) && self.window_of(id).is_some()
            })
            .collect();
        let mut names = None;
        let mut jobs: Vec<Job> = Vec::new();
        let mut given = Vec::new();
        while !waiting.is_empty() || !jobs.is_empty() {
            let unsettled: Vec<NodeId> = waiting
                .iter()
                .copied()
                .chain(jobs.iter().map(|job| job.at))
                .map(|at| boxes[at].node)
                .collect();
            let mut ready = |ui: &Self, at: usize, force: bool| {
                let id = boxes[at].node;
                let anchored = &boxes[at].placement;
                let style = ui.styles[id.slot()];
                let asked = match anchored {
                    Some(p) if p.style == style => p.asked.clone(),
                    _ => asked(ui.store.get(style)),
                };
                let anchors: Vec<_> = asked
                    .iter()
                    .map(|&a| ui.anchor_of(id, a, &mut names))
                    .collect();
                let waits = |on: Option<NodeId>| {
                    unsettled.len() > 1
                        && ui.lineage_of(on).any(|on| {
                            on != id && unsettled.contains(&on)
                        })
                };
                let waits = waits(Some(id))
                    || anchors.iter().any(|&anchor| waits(anchor));
                (force || !waits).then_some((asked, anchors))
            };
            let mut started = Vec::new();
            waiting.retain(|&at| match ready(self, at, false) {
                Some(asks) => {
                    started.push((at, asks));
                    false
                }
                None => true,
            });
            if started.is_empty() && jobs.is_empty() {
                // They wait for each other, so one has to go first.
                let at = waiting.remove(0);
                started.extend(
                    ready(self, at, true).map(|asks| (at, asks)),
                );
            }
            for (at, (asked, anchors)) in started {
                let job =
                    self.begin(&mut boxes[at], at, asked, &anchors);
                jobs.extend(job);
            }
            jobs.retain_mut(|job| {
                let anchored = &mut boxes[job.at];
                !self.advance(anchored, job, &mut given, work)
            });
            if !given.is_empty() {
                self.lay_out(
                    work,
                    |layout, inputs, roots, changes| {
                        layout.place(
                            inputs, &mut given, roots, changes,
                        );
                    },
                );
            }
        }
        self.anchors.boxes = boxes;
    }

    /// `id`, if there is one, and each node it is in.
    fn lineage_of(
        &self,
        id: Option<NodeId>,
    ) -> impl Iterator<Item = NodeId> {
        id.into_iter().flat_map(|id| self.lineage(id))
    }

    fn near(
        &self,
        id: NodeId,
        block: Option<NodeId>,
        origin: Point,
        anchor: NodeId,
    ) -> Near {
        Near {
            node: anchor,
            rect: self.laid_rect(anchor) - origin.to_vec2()
                + self.translated_to(Some(anchor), block)
                - self.translated_to(self.parent(id), block),
            offset: self.scrolled_by(anchor) - self.scrolled_by(id),
            visible: self.shows_in(anchor, block),
        }
    }

    /// Looks at what `anchored` is placed by, and says how to go on if any
    /// of it changed.
    fn begin(
        &mut self,
        anchored: &mut Anchored,
        at: usize,
        asked: Vec<PositionAnchor>,
        anchors: &[Option<NodeId>],
    ) -> Option<Job> {
        let id = anchored.node;
        let slot = id.slot();
        let window = self.window_of(id)?;
        let around = self.block_of(id);
        let block = self.block(window, around);
        let seen = Surroundings {
            block,
            anchors: anchors
                .iter()
                .map(|anchor| {
                    anchor.map(|anchor| {
                        self.near(id, around, block.origin, anchor)
                    })
                })
                .collect(),
        };
        let style = self.styles[slot];
        let moving = self
            .motions
            .moving(id)
            .any(|(property, _)| PLACING_LENGTHS.contains(property));
        let (location, size) = self.laid_in(id, block.origin);
        let mut kept = None;
        if let Some(placement) = &mut anchored.placement {
            let same_way = placement.style == style || {
                let was = self.store.get(placement.style);
                was.is_placed_as(self.store.get(style))
            };
            let same_box = placement.location == location
                && placement.size == size;
            if placement.style == style
                && same_box
                && !moving
                && !self.shown.has(slot)
                && placement.seen == seen
                && self.layout.is_placed(slot)
            {
                return None;
            }
            if placement.size != size && placement.moved != Vec2::ZERO
                || !self.layout.is_placed(slot)
            {
                // Where it was moved from isn't where it would be now.
                placement.given = None;
            }
            if same_way {
                kept = Some(placement.chosen);
            }
        }
        let boxed = self.store.get(style);
        let fallbacks = ways(boxed);
        let never_sticks_out = boxed
            .anchoring()
            .visibility
            .contains(PositionVisibility::NO_OVERFLOW);
        let appears = anchored.placement.is_none();
        match &mut anchored.placement {
            Some(placement) => {
                if placement.style != style {
                    self.store.hold(style);
                    self.store.release(placement.style);
                    placement.style = style;
                }
                placement.asked = asked;
            }
            None => {
                self.store.hold(style);
                anchored.placement = Some(Box::new(Placement {
                    style,
                    asked,
                    seen: seen.clone(),
                    chosen: 0,
                    fits: true,
                    remembered: Vec::new(),
                    used: BoxStyle::INITIAL,
                    given: None,
                    moved: Vec2::ZERO,
                    location: Point::ZERO,
                    size: Size::ZERO,
                }));
            }
        }
        let placement = anchored.placement.as_mut()?;
        let (first, left) = match kept {
            Some(chosen) => {
                // Those of anchors it had no need of before.
                let seen = seen.anchors.iter().flatten();
                for near in seen {
                    let known = &mut placement.remembered;
                    if known
                        .iter()
                        .all(|(node, _)| *node != near.node)
                    {
                        known.push((near.node, near.offset));
                    }
                }
                let others = (0..=fallbacks).filter(|&w| w != chosen);
                (chosen, others.collect())
            }
            None => {
                placement.remembered = seen.offsets();
                (0, (0..=fallbacks).collect())
            }
        };
        let mut job = Job {
            at,
            seen,
            left,
            last: first,
            appears,
            renewed: kept.is_none(),
            judged: fallbacks > 0 || never_sticks_out,
            step: Step::Try(first),
        };
        self.order_ways(id, placement, &mut job);
        if kept.is_none() {
            job.last = job.left.remove(0);
            job.step = Step::Try(job.last);
        }
        Some(job)
    }

    /// Sorts the ways left to try by how much room they have, if `id` asks
    /// for that.
    fn order_ways(
        &self,
        id: NodeId,
        placement: &Placement,
        job: &mut Job,
    ) {
        let style = self.placing_style(id);
        let axis = match style.anchoring().order {
            PositionTryOrder::Normal => return,
            PositionTryOrder::MostWidth => 0,
            PositionTryOrder::MostHeight => 1,
        };
        let around = Around::new(placement, &job.seen, Scrolled::Now);
        job.left.sort_by_cached_key(|&way| {
            let mut style = in_way(&style, way);
            let settled = around.settle(&mut style);
            let way = around.way(&style, settled);
            let block =
                [around.block.size.width, around.block.size.height]
                    [axis];
            let (from, to) =
                way.axes[axis].room.unwrap_or((0.0, block));
            // The most first; what is alike stays in order.
            std::cmp::Reverse(((to - from) * PARTS) as i64)
        });
    }

    /// The style `id` is placed by: what it shows, but for the lengths
    /// this pass itself moves by its transitions.
    fn placing_style(&self, id: NodeId) -> BoxStyle {
        let slot = id.slot();
        let mut style = self.shown_box(slot).clone();
        if self.shown.has(slot) {
            let target = self.store.get(self.styles[slot]);
            for property in PLACING_LENGTHS.iter() {
                style.copy(property, target);
            }
        }
        style
    }

    /// Where layout has `id`, from `origin`, and how large.
    fn laid_in(&self, id: NodeId, origin: Point) -> (Point, Size) {
        let rect = self.laid_rect(id) - origin.to_vec2();
        (rect.origin(), rect.size())
    }

    /// Takes `job`, of `anchored`, as far as it goes without another
    /// layout, listing in `given` what that needs. Returns whether it is
    /// done.
    fn advance(
        &mut self,
        anchored: &mut Anchored,
        job: &mut Job,
        given: &mut Vec<(NodeId, Option<Box<Laid>>)>,
        work: &mut Work,
    ) -> bool {
        let id = anchored.node;
        let Some(placement) = &mut anchored.placement else {
            return true;
        };
        loop {
            match std::mem::replace(&mut job.step, Step::Done) {
                Step::Try(way) if !job.judged => {
                    job.step = Step::Choose(way, true);
                }
                Step::Try(way) => {
                    let style = self.placing_style(id);
                    let own = way == placement.chosen && !job.renewed;
                    let around = Around::new(
                        placement,
                        &job.seen,
                        Scrolled::of(own),
                    );
                    let mut style = in_way(&style, way);
                    let settled = around.settle(&mut style);
                    let worked = around.way(&style, settled);
                    if !worked.has_room() {
                        job.step = job.next();
                        continue;
                    }
                    let waits = self.give(
                        id,
                        placement,
                        &worked.given,
                        given,
                    );
                    job.step = Step::Check(way, Box::new(worked));
                    if waits {
                        return false;
                    }
                }
                Step::Check(way, worked) => {
                    let own = way == placement.chosen && !job.renewed;
                    let fits =
                        self.fits(id, placement, job, &worked, own);
                    job.step = if fits {
                        Step::Choose(way, true)
                    } else {
                        job.next()
                    };
                }
                Step::Choose(way, fits) => {
                    if way != placement.chosen || job.renewed {
                        placement.chosen = way;
                        placement.remembered = job.seen.offsets();
                    }
                    placement.fits = fits;
                    let mut style =
                        in_way(&self.placing_style(id), way);
                    let around = Around::new(
                        placement,
                        &job.seen,
                        Scrolled::Then,
                    );
                    let settled = around.settle(&mut style);
                    let mut shown = style.clone();
                    self.move_lengths(
                        id,
                        (!job.appears).then_some(&placement.used),
                        &mut shown,
                    );
                    let worked = around.way(&shown, settled);
                    placement.used = style;
                    let waits = self.give(
                        id,
                        placement,
                        &worked.given,
                        given,
                    );
                    job.step = Step::Move(Box::new(worked));
                    if waits {
                        return false;
                    }
                }
                Step::Move(worked) => {
                    let has = self.along(id, placement, &job.seen);
                    let by = placement.moves(&job.seen, &worked, has);
                    if by != placement.moved {
                        placement.moved = by;
                        let moved = move_given(
                            &worked.given,
                            &worked.axes,
                            has,
                            by,
                        );
                        given.push((id, Some(moved.laid(id.slot()))));
                    }
                    let own = default_anchor(&placement.used);
                    let anchor = placement
                        .asked
                        .iter()
                        .position(|&asked| asked == own)
                        .and_then(|at| job.seen.anchors[at]);
                    let visibility =
                        placement.used.anchoring().visibility;
                    let hidden = |on, when: bool| {
                        when && visibility.contains(on)
                    };
                    let hidden = hidden(
                        PositionVisibility::ANCHOR_VALID,
                        worked.missing,
                    ) || hidden(
                        PositionVisibility::ANCHOR_VISIBLE,
                        anchor.is_some_and(|near| !near.visible),
                    ) || hidden(
                        PositionVisibility::NO_OVERFLOW,
                        !placement.fits,
                    );
                    self.force_hidden(id, hidden, work);
                    if !given.is_empty() {
                        return false;
                    }
                }
                Step::Done => {
                    let origin = job.seen.block.origin;
                    (placement.location, placement.size) =
                        self.laid_in(id, origin);
                    placement.seen = job.seen.clone();
                    return true;
                }
            }
        }
    }

    /// Has layout read `to` for `id`, where it doesn't yet. Returns
    /// whether it has to run for that.
    fn give(
        &self,
        id: NodeId,
        placement: &mut Placement,
        to: &Given,
        given: &mut Vec<(NodeId, Option<Box<Laid>>)>,
    ) -> bool {
        if placement.given.as_ref() == Some(to) {
            return false;
        }
        placement.given = Some(to.clone());
        placement.moved = Vec2::ZERO;
        given.push((id, Some(to.laid(id.slot()))));
        true
    }

    /// How layout has `id`, along each axis, before it was moved.
    fn along(
        &self,
        id: NodeId,
        placement: &Placement,
        seen: &Surroundings,
    ) -> [Along; 2] {
        let (at, size) = self.laid_in(id, seen.block.origin);
        let at = at - placement.moved;
        let margin = self.layout.get(id.slot()).margin;
        [
            Along {
                start: at.x,
                size: size.width,
                margin: (margin.left.into(), margin.right.into()),
            },
            Along {
                start: at.y,
                size: size.height,
                margin: (margin.top.into(), margin.bottom.into()),
            },
        ]
    }

    /// Whether `id` fits the way layout has it, `worked`, which is the way
    /// it was in before if `own`.
    fn fits(
        &self,
        id: NodeId,
        placement: &Placement,
        job: &Job,
        worked: &Way,
        own: bool,
    ) -> bool {
        let has = self.along(id, placement, &job.seen);
        let Block { reach, .. } = job.seen.block;
        let reach = [reach.width, reach.height];
        if !own {
            return (0..2).all(|at| {
                let axis = &worked.axes[at];
                let by = has[at].moves(axis, reach[at], 0.0);
                has[at].fits(axis, reach[at], by)
            });
        }
        // The room it has goes along with its anchor, and so by where
        // that is now: or a pixel scrolled would turn it over.
        let by = placement.moves(&job.seen, worked, has);
        let around = Around::new(placement, &job.seen, Scrolled::Now);
        let mut style =
            in_way(&self.placing_style(id), placement.chosen);
        let settled = around.settle(&mut style);
        let now = around.way(&style, settled);
        (0..2).all(|at| {
            let by = [by.x, by.y][at];
            has[at].fits(&now.axes[at], reach[at], by)
        })
    }

    /// Starts and turns the transitions of `id`'s lengths, which were
    /// `was`, if it was there, and are to be `to`; and puts what they are
    /// at there.
    fn move_lengths(
        &mut self,
        id: NodeId,
        was: Option<&BoxStyle>,
        to: &mut BoxStyle,
    ) {
        let listed = to.transition.clone();
        let transitions = self
            .motions
            .allowed(listed.as_deref().unwrap_or_default());
        if transitions.is_empty() && self.motions.is_idle() {
            return;
        }
        let transitions = transitions.to_vec();
        let text = std::sync::Arc::clone(self.shown_text(id.slot()));
        let now = self.clock.motion();
        for property in PLACING_LENGTHS.iter() {
            let Some(timing) = timing_for(&transitions, property)
            else {
                continue;
            };
            let what = Moves::Property(property);
            let at = self.motions.find(id, what);
            let target = property.value(to, &text);
            let from = was.and_then(|was| property.value(was, &text));
            if at.is_none() && (from.is_none() || from == target) {
                continue;
            }
            tween(
                &mut self.motions.running,
                (id, what),
                now,
                at,
                timing,
                target,
                || from,
            );
        }
        let color = text.color;
        for (property, value) in self.motions.moving(id) {
            if PLACING_LENGTHS.contains(property) {
                property.write_box(value, to, color);
            }
        }
    }

    /// Hides `id` and all in it, as CSS's `visibility: force-hidden`, or
    /// doesn't.
    fn force_hidden(
        &mut self,
        id: NodeId,
        hidden: bool,
        work: &mut Work,
    ) {
        let Some(node) = self.nodes.get(id.0) else {
            return;
        };
        if node.flags().contains(Flags::FORCE_HIDDEN) == hidden {
            return;
        }
        if hidden {
            node.insert_flags(Flags::FORCE_HIDDEN);
            self.anchors.hid = true;
        } else {
            node.remove_flags(Flags::FORCE_HIDDEN);
        }
        work.redo(
            id,
            Flags::TRANSFORM
                | Flags::PAINT_BELOW
                | Flags::ACCESSIBILITY,
        );
    }
}

impl Way {
    /// Whether what it is placed in isn't turned inside out.
    fn has_room(&self) -> bool {
        self.axes
            .iter()
            .filter_map(|axis| axis.room)
            .all(|(from, to)| from <= to)
    }
}

impl Job {
    /// What to do as a way doesn't fit.
    fn next(&mut self) -> Step {
        if self.left.is_empty() {
            Step::Choose(self.last, false)
        } else {
            Step::Try(self.left.remove(0))
        }
    }
}

impl Surroundings {
    /// How far each anchor is scrolled now.
    fn offsets(&self) -> Vec<(NodeId, Vec2)> {
        let anchors = self.anchors.iter().flatten();
        anchors.map(|near| (near.node, near.offset)).collect()
    }
}

impl<'a> Around<'a> {
    /// For `placement` in what is `seen`, with the anchors as they are
    /// `scrolled`.
    fn new(
        placement: &'a Placement,
        seen: &'a Surroundings,
        scrolled: Scrolled,
    ) -> Self {
        Self {
            block: &seen.block,
            asked: &placement.asked,
            anchors: &seen.anchors,
            remembered: match scrolled {
                Scrolled::Then => Some(&placement.remembered),
                Scrolled::Now => None,
            },
        }
    }
}

impl Placement {
    /// How far it goes from where layout `has` it, the way `worked`.
    fn moves(
        &self,
        seen: &Surroundings,
        worked: &Way,
        has: [Along; 2],
    ) -> Vec2 {
        let own = default_anchor(&self.used);
        let near = self
            .asked
            .iter()
            .position(|&asked| asked == own)
            .and_then(|at| seen.anchors[at]);
        let scrolled = near.map_or(Vec2::ZERO, |near| {
            let then = self
                .remembered
                .iter()
                .find(|(node, _)| *node == near.node);
            then.map_or(Vec2::ZERO, |(_, then)| near.offset - *then)
        });
        let Size { width, height } = seen.block.reach;
        Vec2::new(
            has[0].moves(&worked.axes[0], width, scrolled.x),
            has[1].moves(&worked.axes[1], height, scrolled.y),
        )
    }
}
