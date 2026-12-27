//! A frame's passes over what changed, and painting a window.

use std::collections::BinaryHeap;
use std::time::Duration;

use kurbo::{Affine, Point, Rect, Size, Vec2};
use scenery_render::{DisplayList, Mask, Paint, Sink};
use scenery_ui_style::Uses;

use super::Ui;
use super::cascade::Matched;
#[cfg(feature = "devtools")]
use super::report::Pass;
use super::scrollbar::Shape;
use super::transition::Showing;
use crate::flags::Flags;
use crate::layout::{
    Changes, Dirty, Inputs, LayoutState, content_box,
};
use crate::node::{Kind, Node, NodeId};
use crate::paint::{
    Place, SurfaceSlot, paint_outline, push_clip, record_box,
    replay_at, snapped_rect, union,
};
use crate::style::{BoxStyle, Display, Position, Visibility};
use crate::widget::PaintCx;

/// Where a window is being painted.
pub(super) struct Painting<'a, S> {
    /// The window's area, in logical pixels.
    pub(super) window: Rect,
    pub(super) scale: f64,
    /// From the space being painted in to the window.
    pub(super) shift: Vec2,
    /// Where what is being painted isn't cut off, in the window's logical
    /// pixels: the bounds of the clips it is in.
    pub(super) clip: Rect,
    /// What is asked for, in physical pixels.
    areas: &'a [Rect],
    pub(super) sink: &'a mut S,
    surface: &'a mut dyn FnMut(SurfaceSlot, &mut S),
}

impl<S> Painting<'_, S> {
    /// How far past its bounds something may draw, in physical pixels:
    /// to a whole pixel, and one more that a renderer smooths its edge
    /// over.
    const MARGIN: f64 = 2.0;

    /// Whether what draws in `area`, in the window's logical pixels,
    /// draws where it is asked for.
    pub(super) fn wants(&self, area: Rect) -> bool {
        let margin = Self::MARGIN / self.scale;
        let shown = area.inflate(margin, margin).intersect(self.clip);
        if shown.is_zero_area() {
            return false;
        }
        let shown = shown.scale_from_origin(self.scale);
        self.areas.iter().any(|area| area.overlaps(shown))
    }
}

#[cfg(feature = "text-input")]
impl<S> Painting<'_, S> {
    /// The bounds of all that [`wants`](Self::wants) says yes to.
    pub(super) fn wanted(&self) -> Rect {
        let margin = Self::MARGIN / self.scale;
        let areas = self.areas.iter().map(|area| {
            area.scale_from_origin(self.scale.recip())
                .inflate(margin, margin)
        });
        let all = areas.reduce(|all, area| all.union(area));
        all.unwrap_or_default().intersect(self.clip)
    }
}

/// The passes' working lists, kept for their allocations.
#[derive(Default)]
pub(super) struct Work {
    /// The style pass's nodes still to visit.
    restyle: Vec<(NodeId, Uses)>,
    /// The rules a node matches.
    matched: Vec<Matched>,
    /// Nodes with dirty bits this frame, and their bits.
    dirty: Vec<(NodeId, Flags)>,
    /// A walk's nodes still to visit.
    stack: Vec<NodeId>,
    /// What layout is asked to redo.
    layout: Vec<Dirty>,
    /// Each window's root and the size it fills.
    roots: Vec<(NodeId, Size)>,
    /// Nodes whose box layout moved or resized.
    moved: Vec<NodeId>,
    /// Scroll containers that didn't, but whose content reaches
    /// elsewhere: how far they scroll changed. Placing adds those that
    /// did, as it may have.
    overflowed: Vec<NodeId>,
    /// Nodes to place again, with their depth.
    compose: Vec<(u32, NodeId)>,
    /// A subtree just placed, parents first.
    placed: Vec<NodeId>,
    /// Nodes whose hit bounds must be worked out from their children,
    /// with their depth, deepest first.
    pub(super) bounds: BinaryHeap<(u32, u64)>,
    /// Nodes to record again, and whether all they draw may have
    /// changed, rather than the areas asked for.
    paint: Vec<(NodeId, bool)>,
    /// Moving transitions.
    showing: Showing,
    /// Where a node records before its recording is kept: a node that
    /// draws nothing then allocates nothing.
    recording: DisplayList,
}

impl Work {
    /// Whether no node has anything to redo in this pass.
    pub(super) fn is_clean(&self) -> bool {
        self.dirty.is_empty()
    }

    /// Has the passes still to come redo `what` of `id`.
    pub(super) fn redo(&mut self, id: NodeId, what: Flags) {
        self.dirty.push((id, what));
    }
}

impl Ui {
    /// Brings everything up to date with the changes since the last
    /// frame, doing only the work they need: resolves the styles that
    /// changed, lays out what changed size or content, places what moved, records what changed appearance,
    /// and works out each window's [`damage`](Self::damage). Then drops
    /// what was removed, and offers its slots to new nodes.
    ///
    /// If nodes moved, a still pointer may now be over another: hover
    /// follows, handlers are told, and what they change is done in the
    /// same frame, once. So a hover that moves what it hovers can't keep
    /// the window from settling.
    ///
    /// It starts by running what follows the signals set since the last:
    /// closures on nodes, and effects.
    ///
    /// `now` is the moment the frame is for, measured from any fixed
    /// moment the caller keeps: what moves on its own is shown as it is
    /// then. Time doesn't go back, so an earlier `now` is taken as the
    /// last.
    ///
    /// A frame with no changes does nothing but check.
    pub fn frame(&mut self, now: Duration) {
        #[cfg(feature = "devtools")]
        if let Some(reporter) = &mut self.reporter {
            reporter.begin(now);
            self.run_frame::<true>(now);
            self.finish_report();
            return;
        }
        self.run_frame::<false>(now);
    }

    /// Notes for the inspector that a pass of the frame ended.
    #[cfg(feature = "devtools")]
    fn passed(&mut self, pass: Pass) {
        if let Some(reporter) = &mut self.reporter {
            reporter.passed(pass);
        }
    }

    /// Runs a frame, noting when each pass ends if it is to `REPORT`.
    // One of these is all of `frame` without `devtools`.
    #[cfg_attr(not(feature = "devtools"), inline(always))]
    fn run_frame<const REPORT: bool>(&mut self, now: Duration) {
        self.clock.advance(now);
        if !self.motions.is_idle() {
            self.animate();
            self.find_turned();
        }
        let mut work = self.work.take().unwrap_or_default();
        for window in &mut self.windows {
            std::mem::swap(&mut window.damage, &mut window.pending);
            window.pending.clear();
        }
        #[cfg(feature = "text-input")]
        self.type_on(self.clock.now());
        if self.fonts.revision() != self.font_revision {
            self.font_revision = self.fonts.revision();
            self.mark_texts();
        }

        self.repeat_bar_press();
        self.follow_interest();
        self.run_timeouts();

        #[cfg(feature = "hot-reload")]
        self.reload();

        #[cfg(feature = "reactive")]
        self.follow_signals();
        self.open_wanted();
        #[cfg(feature = "devtools")]
        if REPORT {
            self.passed(Pass::Update);
        }
        self.run_passes::<REPORT>(&mut work);
        #[cfg(feature = "reactive")]
        self.fill_lists::<REPORT>(&mut work);
        if self.anchors_hid() {
            self.drop_unreachable();
        }
        #[cfg(feature = "text-input")]
        self.reveal_caret();
        if !self.scrolled.is_empty() {
            self.send_scrolls();
        }
        self.focus_opened();
        self.settle_input();
        #[cfg(feature = "reactive")]
        self.follow_signals();
        self.open_wanted();
        self.remove_hidden_tooltips();
        if self.is_dirty() {
            #[cfg(feature = "devtools")]
            if REPORT {
                self.passed(Pass::Other);
            }
            self.run_passes::<REPORT>(&mut work);
            #[cfg(feature = "reactive")]
            self.fill_lists::<REPORT>(&mut work);
        }
        if !self.bars.is_empty() || self.bars.pending() {
            self.update_bars();
        }
        self.update_backdrops(&mut work.matched);
        if !self.motions.is_idle() {
            self.sample_parts(self.clock.motion());
        }
        if self.hover_turned_bars() {
            // Once, so a style that hides what is hovered can't keep the
            // frame from ending.
            self.update_bars();
        }
        self.motions.end_skip();
        self.finish_removed();
        if self.access_changes.wanted {
            self.update_access();
        }

        for window in &mut self.windows {
            let area =
                Rect::from_origin_size(Point::ZERO, window.size);
            window.damage.clip(area);
        }
        self.nodes.recycle();
        self.texts.recycle();
        self.widgets.recycle();
        #[cfg(feature = "text-input")]
        self.typing.fields.recycle();
        self.work = Some(work);
    }

    /// When the next [`frame`](Self::frame) is wanted, on the clock its
    /// `now` is measured by: `None` if nothing waits for one, so the
    /// window can sleep until something changes. Ask after
    /// [`input`](Self::input), after changing nodes and after each frame.
    ///
    /// A time no later than the last frame's means as soon as the display
    /// can show it: something changed, or moves. A later one is when a
    /// text field's caret next blinks, a transition's delay ends, or a
    /// tooltip or [timeout](Self::set_timeout) is due.
    #[must_use]
    pub fn next_frame(&self) -> Option<Duration> {
        if self.has_work() {
            return Some(self.clock.now());
        }
        let moves = self
            .next_motion()
            .into_iter()
            .chain(self.next_bar_change())
            .chain(self.next_bar_press())
            .chain(self.interests.next())
            .chain(self.timeouts.next())
            .min();
        #[cfg(feature = "text-input")]
        let moves = moves.into_iter().chain(self.next_typing()).min();
        moves
    }

    /// Whether the next frame has changes to bring up to date.
    fn has_work(&self) -> bool {
        #[cfg(feature = "hot-reload")]
        if self.reloader.as_ref().is_some_and(|r| r.is_waiting()) {
            return true;
        }
        #[cfg(feature = "reactive")]
        if self.signals_changed() || self.lists_waiting() {
            return true;
        }
        self.is_dirty()
            || !self.scrolled.is_empty()
            || self.bars.pending()
            || self.top.is_waiting()
            || self.interests.is_waiting()
            || self.timeouts.is_waiting()
            || self.fonts.revision() != self.font_revision
            || self.windows.iter().any(|w| !w.pending.is_empty())
            || self.access_waiting()
    }

    /// Whether any node is waiting for a pass.
    fn is_dirty(&self) -> bool {
        self.roots().any(|root| {
            self.flags(root).is_some_and(|f| {
                f.intersects(Flags::DIRTY | Flags::DIRTY_BELOW)
            })
        })
    }

    pub(super) fn run_passes<const REPORT: bool>(
        &mut self,
        work: &mut Work,
    ) {
        /// Notes for the inspector that a pass ended.
        macro_rules! passed {
            ($pass:ident) => {
                #[cfg(feature = "devtools")]
                if REPORT {
                    self.passed(Pass::$pass);
                }
            };
        }
        self.pass = self.pass.wrapping_add(1).max(1);
        self.restyle(
            &mut work.restyle,
            &mut work.dirty,
            &mut work.matched,
        );
        passed!(Style);
        self.show(
            &mut work.dirty,
            &mut work.showing,
            &mut work.matched,
        );
        passed!(Animate);
        self.run_layout(work);
        self.place_anchored(work);
        passed!(Layout);
        self.compose(work);
        passed!(Position);
        if self.access_changes.wanted {
            self.list_access(&work.dirty);
        }
        #[cfg(feature = "text-input")]
        self.select_new_nodes();
        self.record(work);
        passed!(DrawList);
    }

    /// Marks every node that shows text of its own to be measured and drawn
    /// again, and every widget that draws some, as after the fonts changed.
    fn mark_texts(&mut self) {
        let mut texts = std::mem::take(&mut self.scratch);
        texts.extend(
            self.nodes
                .iter()
                .filter(|(_, node)| match node.kind {
                    Kind::Div | Kind::Surface => false,
                    Kind::Custom(key) => {
                        self.reads(key).intersects(Uses::TEXT)
                    }
                    _ => true,
                })
                .map(|(key, _)| NodeId(key)),
        );
        for &id in &texts {
            self.mark(id, Flags::LAYOUT | Flags::PAINT);
        }
        texts.clear();
        self.scratch = texts;
    }

    fn run_layout(&mut self, work: &mut Work) {
        work.layout.clear();
        work.layout.extend(work.dirty.iter().filter_map(
            |&(id, flags)| {
                flags
                    .intersects(Flags::STYLE | Flags::LAYOUT)
                    .then_some(Dirty {
                        id,
                        restyled: flags.contains(Flags::STYLE),
                        changed: flags.contains(Flags::LAYOUT),
                    })
            },
        ));
        work.moved.clear();
        work.overflowed.clear();
        if work.layout.is_empty() {
            return;
        }
        let dirty = std::mem::take(&mut work.layout);
        self.lay_out(work, |layout, inputs, roots, changes| {
            layout.run(inputs, &dirty, roots, changes);
        });
        work.layout = dirty;
    }

    /// Has `run` lay out in every window with what layout reads and what
    /// it notes.
    pub(super) fn lay_out(
        &mut self,
        work: &mut Work,
        run: impl FnOnce(
            &mut LayoutState,
            Inputs<'_>,
            &[(NodeId, Size)],
            Changes<'_>,
        ),
    ) {
        work.roots.clear();
        for window in &self.windows {
            work.roots.push((window.content, window.size));
        }
        run(
            &mut self.layout,
            Inputs {
                nodes: &self.nodes,
                store: &mut self.store,
                styles: &self.styles,
                shown: &self.shown,
                texts: &mut self.texts,
                widgets: &mut self.widgets,
                #[cfg(feature = "text-input")]
                fields: &mut self.typing.fields,
                fonts: &mut self.fonts,
            },
            &work.roots,
            Changes {
                moved: &mut work.moved,
                overflowed: &mut work.overflowed,
                #[cfg(feature = "devtools")]
                laid_out: self
                    .reporter
                    .as_mut()
                    .map(|r| &mut r.report.laid_out),
            },
        );
        #[cfg(feature = "text-input")]
        self.settle_fields();
    }

    /// Places every node whose box moved, or that moved in the tree, and
    /// everything below it; damages what it drew where it was and where
    /// it is, and lists those whose size changed to record again.
    fn compose(&mut self, work: &mut Work) {
        work.compose.clear();
        work.paint.clear();
        // Listed here and not by layout, which would have to look at every
        // node it lays out.
        for &id in &work.moved {
            // Few clip, which what scrolls does. A new one hasn't been
            // placed: its bars are found as it is styled.
            if self.places[id.slot()].reach.clips
                && self.contains(id)
                && self.is_scrolled_by_people(id)
            {
                work.overflowed.push(id);
            }
        }
        let candidates = work.moved.iter().copied().chain(
            work.dirty
                .iter()
                .filter(|(_, flags)| flags.contains(Flags::TRANSFORM))
                .map(|&(id, _)| id),
        );
        for id in candidates {
            if self.contains(id) {
                work.compose.push((self.depth(id), id));
            }
        }
        // Parents first, so each subtree is placed once, from a placed
        // parent.
        work.compose.sort_unstable_by_key(|&(depth, _)| depth);
        let mut compose = std::mem::take(&mut work.compose);
        for &(_, top) in &compose {
            if self.places[top.slot()].composed == self.pass {
                continue;
            }
            let place = &self.places[top.slot()];
            let (before, was_top) = (place.hit, place.top);
            work.placed.clear();
            work.stack.clear();
            work.stack.push(top);
            while let Some(id) = work.stack.pop() {
                self.place(id, &mut work.paint);
                work.placed.push(id);
                work.stack.extend(self.children(id));
            }
            self.bound_placed(&work.placed);
            let is_top = self.places[top.slot()].top;
            if is_top != was_top {
                // It joins its parent's bounds, or is no longer in them.
                if let Some(parent) = self.parent(top) {
                    self.list_bounds(parent, work);
                }
            } else {
                self.report_bounds(top, before, work);
            }
            self.report_drawn(top);
        }
        let mut changed = !compose.is_empty();
        compose.clear();
        work.compose = compose;
        for &id in &work.overflowed {
            if !self.contains(id) {
                continue;
            }
            if self.access_changes.wanted {
                // How far it scrolls is told.
                self.access_changes.marked.push(id);
            }
            // Its thumbs show how much of its content is in view.
            self.bars.refresh(id);
            self.damage_scrollbars(id);
            if self.places[id.slot()].scrolls
                && self.places[id.slot()].composed != self.pass
            {
                self.scroll_settled(id, false);
                changed = true;
            }
        }

        // Those whose children came or went, or that stopped or started
        // clipping or showing them.
        let mut dirty = std::mem::take(&mut work.dirty);
        for &(id, flags) in &dirty {
            let slot = id.slot();
            if self.places[slot].composed == self.pass {
                continue;
            }
            let reach = self.reach(id);
            let restyled = self.places[slot].reach != reach;
            self.places[slot].reach = reach;
            if self.places[slot].scrolls
                && (restyled || flags.contains(Flags::SCROLL))
            {
                self.scroll_settled(id, restyled);
                changed = true;
            }
            if restyled {
                // What it clipped or hid may draw past it now.
                self.draws_in(id, self.places[slot].own_drawn());
                let children: Vec<_> = self.children(id).collect();
                for child in children {
                    self.report_drawn(child);
                }
            }
            if restyled || flags.contains(Flags::LAYOUT) {
                self.list_bounds(id, work);
                changed = true;
            }
        }
        for &(id, flags) in &dirty {
            if flags.contains(Flags::PAINT_BELOW) {
                self.damage_all_in(id, &mut work.stack);
                changed = true;
            }
        }
        std::mem::swap(&mut work.dirty, &mut dirty);
        self.rebound(work);
        if changed {
            self.find_again();
        }
    }

    /// Has what is under each pointer looked for again.
    pub(super) fn find_again(&mut self) {
        self.places_changed =
            self.places_changed.wrapping_add(1).max(1);
    }

    /// Damages where `id` and all in it draw. Those that also moved have
    /// damaged where they were.
    pub(super) fn damage_all_in(
        &mut self,
        id: NodeId,
        stack: &mut Vec<NodeId>,
    ) {
        stack.clear();
        stack.push(id);
        while let Some(id) = stack.pop() {
            let place = &self.places[id.slot()];
            if place.draws {
                self.damage_in(place.space, place.area());
            }
            stack.extend(self.children(id));
        }
    }

    /// How many ancestors `id` has.
    pub(super) fn depth(&self, id: NodeId) -> u32 {
        let mut depth = 0;
        let mut at = self.parent(id);
        while let Some(parent) = at {
            depth += 1;
            at = self.parent(parent);
        }
        depth
    }

    /// Places `id` from its parent's place and its layout.
    fn place(
        &mut self,
        id: NodeId,
        repaint: &mut Vec<(NodeId, bool)>,
    ) {
        let slot = id.slot();
        let reach = self.reach(id);
        let parent = self.parent(id);
        let top = self.is_on_top(id);
        let (origin, space) = match parent {
            Some(parent) => {
                let place = &self.places[parent.slot()];
                let location = self.layout.get(slot).location;
                let offset =
                    (f64::from(location.x), f64::from(location.y));
                let space = if top {
                    // Laid out in the window, and scrolled by nothing.
                    let window = self.spaces.window(place.space);
                    self.windows[window].space
                } else {
                    self.space_in(parent)
                };
                let moved = self.translated(id);
                (place.origin + offset + moved, space)
            }
            None => {
                let window = self
                    .windows
                    .iter()
                    .find(|w| w.content == id)
                    .expect("a node without a parent is a root");
                (Point::ZERO, window.space)
            }
        };
        let size = self.layout.get(slot).size;
        let size =
            Size::new(f64::from(size.width), f64::from(size.height));
        let scale = self.windows[self.spaces.window(space)].scale;
        let rect = snapped_rect(origin, size, scale);

        let place = &self.places[slot];
        let placed_before = place.composed != 0;
        let changed = !placed_before
            || place.rect != rect
            || place.space != space;
        if changed && self.access_changes.wanted {
            self.access_changes.marked.push(id);
        }
        if changed && placed_before && place.shows() {
            self.damage_in(place.space, place.area());
        }
        let place = &self.places[slot];
        let clips_again = place.reach.clips != reach.clips;
        let outdated = !placed_before
            || place.rect.is_zero_area() != rect.is_zero_area()
            || (place.sized && place.rect.size() != rect.size())
            || self.text_width_changed(id);
        let place = &mut self.places[slot];
        place.origin = origin;
        place.rect = rect;
        place.space = space;
        place.composed = self.pass;
        place.top = top;
        place.reach = reach;
        if changed && outdated {
            // That of its old size, damaged where it was. Recording it
            // again finds the new, and damages that.
            place.ink = Rect::ZERO;
        }
        place.hit = place.own_hit();
        place.drawn = place.own_drawn();
        let (scrolls, area) = (place.scrolls, place.area());
        if changed && place.shows() {
            self.damage_in(space, area);
        }
        if scrolls {
            self.scroll_settled(id, clips_again);
        }
        if outdated {
            repaint.push((id, true));
        }
    }

    /// How far its style moves `id` from where layout put it.
    pub(super) fn translated(&self, id: NodeId) -> Vec2 {
        let slot = id.slot();
        let Some(translate) = &self.shown_box(slot).translate else {
            return Vec2::ZERO;
        };
        let size = self.layout.get(slot).size;
        translate.of(Size::new(size.width.into(), size.height.into()))
    }

    /// Whether `id` is text whose box has another width than it was last
    /// drawn in.
    fn text_width_changed(&self, id: NodeId) -> bool {
        let Some(Kind::Text(key)) =
            self.nodes.get(id.0).map(|node| node.kind)
        else {
            return false;
        };
        let width = content_box(self.layout.get(id.slot())).width();
        self.texts
            .get(key)
            .is_some_and(|text| text.drawn_width() != Some(width))
    }

    /// Records again what each changed node draws, damaging its old and
    /// new areas.
    fn record(&mut self, work: &mut Work) {
        let Work {
            dirty,
            paint,
            recording: list,
            ..
        } = work;
        paint.extend(
            dirty
                .iter()
                .filter(|(_, flags)| {
                    flags.intersects(Flags::PAINT | Flags::PAINT_PART)
                })
                .map(|&(id, flags)| {
                    (id, flags.contains(Flags::PAINT))
                }),
        );
        for &(id, whole) in paint.iter() {
            let Some(node) = self.nodes.get(id.0) else {
                continue;
            };
            let kind = node.kind;
            let slot = id.slot();
            let place = &self.places[slot];
            if place.recorded == self.pass {
                continue;
            }
            #[cfg(feature = "devtools")]
            if let Some(reporter) = &mut self.reporter {
                reporter.report.recorded.push(id);
            }
            let space = place.space;
            if whole && place.shows() {
                self.damage_in(space, place.area());
            }
            let place = &self.places[slot];

            let size = place.rect.size();
            #[cfg(feature = "text-input")]
            let selected = self.selected_in(id);
            #[cfg(not(feature = "text-input"))]
            let selected = 0..0;
            let presence = self.inherited[slot].presence;
            let shows = presence.visibility == Visibility::Visible;
            list.clear();
            let mut ink = Rect::ZERO;
            let mut draws = false;
            let mut sized = false;
            if shows && size.width > 0.0 && size.height > 0.0 {
                let style = self.shown_box(slot);
                ink = record_box(style, size, list);
                draws = style.has_outline();
                sized = draws || !list.is_empty();
                let layout = self.layout.get(slot);
                match kind {
                    Kind::Text(key) => {
                        // Its exact width, which it was measured in. In
                        // whole pixels it might no longer fit.
                        let content = content_box(layout);
                        let text = self
                            .texts
                            .get_mut(key)
                            .expect("a live text node has its text");
                        let text = text.paint(
                            &mut self.fonts,
                            content,
                            selected,
                            list,
                        );
                        ink = union(ink, text);
                    }
                    Kind::Custom(key) => {
                        let held = self.widgets.get_mut(key).expect(
                            "a live custom node has its widget",
                        );
                        sized = true;
                        let inherited = &self.inherited[slot];
                        let shown = self.shown.text(slot);
                        let window = self.spaces.window(space);
                        let mut cx = PaintCx {
                            size,
                            fonts: &mut self.fonts,
                            scale_factor: self.windows[window].scale,
                            text: shown.unwrap_or(&inherited.text),
                            inherited,
                            reads: Uses::NONE,
                            reads_scale: false,
                        };
                        held.widget.paint(&mut cx, list);
                        held.reads = cx.reads;
                        held.reads_scale = cx.reads_scale;
                    }
                    Kind::Div | Kind::Marker => {}
                    // Its text is painted as the window is.
                    #[cfg(feature = "text-input")]
                    Kind::Field(_) => draws = true,
                    Kind::Surface => {
                        draws = true;
                        sized = true;
                    }
                }
                draws |= !list.is_empty();
            }
            // Swapped in, so each keeps its allocations for next time.
            match &mut self.recordings[slot] {
                Some(kept) => std::mem::swap(kept.as_mut(), list),
                None if list.is_empty() => {}
                None => {
                    self.recordings[slot] =
                        Some(Box::new(std::mem::take(list)));
                }
            }
            let place = &mut self.places[slot];
            place.ink = ink;
            place.draws = draws;
            place.sized = sized;
            place.recorded = self.pass;
            let (area, shows) = (place.own_drawn(), place.shows());
            self.draws_in(id, area);
            if whole && shows {
                let area = self.places[slot].area();
                self.damage_in(space, area);
            }
        }
        let mut partial = std::mem::take(&mut self.partial);
        for (id, area) in partial.drain(..) {
            if !self.nodes.contains(id.0) {
                continue;
            }
            let place = &self.places[id.slot()];
            let area = area + place.rect.origin().to_vec2();
            self.damage_in(place.space, area.intersect(place.area()));
        }
        self.partial = partial;
    }

    /// Damages where each node removed this frame drew, and drops its
    /// handlers and the space of what was in it.
    fn finish_removed(&mut self) {
        let mut removed = std::mem::take(&mut self.scratch);
        removed
            .extend(self.nodes.removed().map(|(key, _)| NodeId(key)));
        for id in &removed {
            let slot = id.slot();
            if !self.bars.is_empty() {
                self.bars.remove(*id);
            }
            self.handlers[slot] = None;
            let place = &self.places[slot];
            if place.draws && place.composed != 0 {
                self.damage_in(place.space, place.area());
            }
        }
        self.forget_relations();
        if !removed.is_empty() {
            self.forget_tooltips();
            self.interests.attention_moved();
        }
        // Once nothing that was in them is left to look at.
        for &id in &removed {
            if self.places[id.slot()].scrolls {
                self.spaces.remove_within(id);
            }
        }
        removed.clear();
        self.scratch = removed;
    }

    /// Paints `window` into `sink`, as the last [`frame`](Self::frame)
    /// left it: its content, then what is open over it, each node's
    /// recording replayed at its place, in physical pixels. Leaves out what is
    /// wholly out of view; [`paint_areas`](Self::paint_areas) paints less.
    ///
    /// Each surface node is handed to `surface` with its place, inside a clip
    /// to its box, for the host to paint it with: wrap `sink` in a
    /// [`Transformed`](scenery_render::Transformed) with
    /// [`SurfaceSlot::transform`], and give a movie a
    /// [`View`](scenery_render::View) of [`SurfaceSlot::viewport`].
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn paint<S: Sink>(
        &self,
        window: super::WindowId,
        sink: &mut S,
        surface: impl FnMut(SurfaceSlot, &mut S),
    ) {
        let state = self.window(window);
        let size = state.size.to_rect();
        let all = [size.scale_from_origin(state.scale)];
        self.paint_within(window, size, &all, sink, surface);
    }

    /// Paints what [`paint`](Self::paint) does of `areas` of `window`, in
    /// physical pixels, leaving out what draws nothing there. Drawn over
    /// the same background, the pixels in them are the same; those
    /// outside may not be, so keep to the areas what is drawn. Surfaces
    /// that aren't in them aren't handed to `surface`.
    ///
    /// Give it the window's [`damage`](Self::damage), scaled and rounded
    /// out to whole pixels, to redo only what changed in pixels that hold
    /// the last frame.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn paint_areas<S: Sink>(
        &self,
        window: super::WindowId,
        areas: &[Rect],
        sink: &mut S,
        surface: impl FnMut(SurfaceSlot, &mut S),
    ) {
        let size = self.window(window).size.to_rect();
        self.paint_within(window, size, areas, sink, surface);
    }

    /// Paints what draws in `clip`, in logical pixels, and in `areas`, in
    /// physical ones.
    pub(super) fn paint_within<S: Sink>(
        &self,
        window: super::WindowId,
        clip: Rect,
        areas: &[Rect],
        sink: &mut S,
        mut surface: impl FnMut(SurfaceSlot, &mut S),
    ) {
        let state = self.window(window);
        let mut to = Painting {
            window: state.size.to_rect(),
            scale: state.scale,
            shift: Vec2::ZERO,
            clip,
            areas,
            sink,
            surface: &mut surface,
        };
        self.paint_node(state.content, &mut to);
        for entry in &state.top {
            let id = entry.node;
            // It is over what it is in, but not there without it.
            if !self.places[id.slot()].top || !self.showed(id) {
                continue;
            }
            Self::paint_backdrop(&entry.backdrop, &mut to);
            if to.wants(self.places[id.slot()].drawn)
                && self.paint_wanted(id, &mut to)
            {
                self.paint_outline_of(id, &mut to);
            }
        }
    }

    /// Paints `id` and all in it, but not its outline, which is drawn
    /// over its siblings: returns whether it has one still to draw.
    fn paint_node<S: Sink>(
        &self,
        id: NodeId,
        to: &mut Painting<'_, S>,
    ) -> bool {
        let place = &self.places[id.slot()];
        // What is in the top layer is painted after all of this.
        if !to.wants(place.drawn + to.shift) || place.top {
            return false;
        }
        self.paint_wanted(id, to)
    }

    /// As [`paint_node`](Self::paint_node), for `id` that is in the area
    /// to paint.
    fn paint_wanted<S: Sink>(
        &self,
        id: NodeId,
        to: &mut Painting<'_, S>,
    ) -> bool {
        let slot = id.slot();
        let style = self.shown_box(slot);
        if style.display == Display::None
            || style.opacity <= 0.0
            || self.places[slot].reach.hidden
        {
            return false;
        }
        let faded = style.opacity < 1.0;
        if faded {
            let area =
                (self.drawn_area(id) + to.shift).intersect(to.window);
            if area.is_zero_area() {
                return false;
            }
            // To whole pixels, so its edge fades nothing.
            let area = (area.scale_from_origin(to.scale)).expand();
            to.sink.push_mask(
                Affine::IDENTITY,
                Mask::rect(area).opacity(style.opacity),
            );
        }
        self.paint_shown(id, style, to);
        let outlined = style.has_outline();
        if !faded {
            return outlined;
        }
        // It fades with the rest, as one picture, so it can't wait to go
        // over the node's siblings.
        if outlined {
            self.paint_outline_of(id, to);
        }
        to.sink.pop_mask();
        false
    }

    /// The area `id` and all in it draw in, in the space `id` is in.
    fn drawn_area(&self, id: NodeId) -> Rect {
        let place = &self.places[id.slot()];
        let own = if place.draws {
            place.area()
        } else {
            Rect::ZERO
        };
        let inside = self
            .children(id)
            .filter(|id| !self.places[id.slot()].top)
            .fold(Rect::ZERO, |area, id| {
                union(area, self.drawn_area(id))
            });
        let inside = if place.scrolls {
            inside + self.shift_within(id)
        } else {
            inside
        };
        let inside = if place.reach.clips {
            inside.intersect(place.rect)
        } else {
            inside
        };
        union(own, inside)
    }

    /// Paints `id`, styled `style`, and all in it, at full opacity.
    fn paint_shown<S: Sink>(
        &self,
        id: NodeId,
        style: &BoxStyle,
        to: &mut Painting<'_, S>,
    ) {
        let slot = id.slot();
        let place: &Place = &self.places[slot];
        let rect = place.rect + to.shift;
        let node =
            self.nodes.get(id.0).expect("linked nodes are live");
        // With nothing in it, it was looked at as a whole.
        let leaf = node.first_child.is_none();
        if let Some(recording) = &self.recordings[slot]
            && !recording.is_empty()
            && (leaf || to.wants(place.area() + to.shift))
        {
            replay_at(recording, rect, to.scale, to.sink);
        }
        if let Kind::Surface = node.kind
            && place.draws
            && to.wants(rect)
        {
            // It changes every frame, and what is around it rarely.
            to.sink.section();
            push_clip(style, rect, to.scale, to.sink);
            (to.surface)(
                SurfaceSlot {
                    node: id,
                    rect,
                    scale_factor: to.scale,
                },
                to.sink,
            );
            to.sink.pop_clip();
            to.sink.section();
        }
        #[cfg(feature = "text-input")]
        if let Kind::Field(_) = node.kind
            && place.draws
        {
            self.paint_field(id, style, to);
        }
        if leaf {
            return;
        }
        let clips = style.clips();
        let (clip, shift) = (to.clip, to.shift);
        if clips {
            if !to.wants(rect) {
                return;
            }
            push_clip(style, rect, to.scale, to.sink);
            to.clip = clip.intersect(rect);
        }
        if place.scrolls {
            to.shift += self.shift_within(id);
        }
        match self.layered_children(id, node) {
            None => {
                let children = || self.children(id);
                self.paint_layer(children, to);
            }
            Some(children) => {
                let in_flex = style.display == Display::Flex;
                let layers = children.chunk_by(|&a, &b| {
                    self.layer(a, in_flex) == self.layer(b, in_flex)
                });
                for layer in layers {
                    let children = || layer.iter().copied();
                    self.paint_layer(children, to);
                }
            }
        }
        (to.clip, to.shift) = (clip, shift);
        // Over what is in it, and not moved by its scrolling.
        if style.overflow_x.user_scrolls()
            || style.overflow_y.user_scrolls()
        {
            self.paint_scrollbars(id, to);
        }
        if clips {
            to.sink.pop_clip();
        }
    }

    /// Paints `id`'s scrollbars, if it shows any. Apart, so painting
    /// what has none pays nothing for them.
    #[inline(never)]
    pub(super) fn paint_scrollbars<S: Sink>(
        &self,
        id: NodeId,
        to: &mut Painting<'_, S>,
    ) {
        let transform =
            Affine::scale(to.scale) * Affine::translate(to.shift);
        self.paint_bars(id, |part| {
            if !to.wants(part.area + to.shift) {
                return;
            }
            let paint = Paint {
                fill: Some(part.color.into()),
                stroke: None,
            };
            match part.shape {
                Shape::Track(shape) | Shape::Button(shape) => {
                    to.sink.rect(transform, shape.into(), paint);
                }
                Shape::Thumb(shape) => {
                    to.sink.rect(transform, shape.into(), paint);
                }
                Shape::Arrow(path) => {
                    to.sink.outline(transform, path, paint);
                }
            }
        });
    }

    /// Paints siblings, then their outlines, so that no sibling covers a
    /// focused one's: as CSS does within a layer.
    fn paint_layer<S: Sink, I: Iterator<Item = NodeId>>(
        &self,
        siblings: impl Fn() -> I,
        to: &mut Painting<'_, S>,
    ) {
        let mut outlined = false;
        for id in siblings() {
            outlined |= self.paint_node(id, to);
        }
        if outlined {
            for id in siblings() {
                // A faded one's is drawn with the rest of it.
                if self.shown_box(id.slot()).opacity >= 1.0
                    && !self.places[id.slot()].top
                {
                    self.paint_outline_of(id, to);
                }
            }
        }
    }

    /// Paints `id`'s outline, if it has one.
    fn paint_outline_of<S: Sink>(
        &self,
        id: NodeId,
        to: &mut Painting<'_, S>,
    ) {
        let slot = id.slot();
        // Laid out with no size, as what is in a hidden node is, it draws
        // nothing.
        let place = &self.places[slot];
        if place.draws && to.wants(place.area() + to.shift) {
            let rect = place.rect + to.shift;
            paint_outline(
                self.shown_box(slot),
                rect,
                to.scale,
                to.sink,
            );
        }
    }

    /// The children of `id`, which is `node`, in the order they are painted, if that may not be
    /// their order in the tree.
    ///
    /// CSS's order, but among siblings only, as if every node made a
    /// stacking context: those with a negative `z-index`, those in the
    /// flow, then those positioned, by `z-index`.
    pub(super) fn layered_children(
        &self,
        id: NodeId,
        node: &Node,
    ) -> Option<Vec<NodeId>> {
        if !node.flags().contains(Flags::LAYERED) {
            return None;
        }
        let in_flex = self.store.get(self.styles[id.slot()]).display
            == Display::Flex;
        let mut children: Vec<_> = self.children(id).collect();
        children.sort_by_key(|&child| self.layer(child, in_flex));
        Some(children)
    }

    /// Where `id`, in a flex container or not, is painted among its
    /// siblings: its level, and whether it is over those in the flow.
    fn layer(&self, id: NodeId, in_flex: bool) -> (i32, bool) {
        let BoxStyle {
            position,
            z_index,
            ref translate,
            ..
        } = *self.store.get(self.styles[id.slot()]);
        let positioned = position != Position::Static;
        let levelled = in_flex && z_index.is_some();
        match positioned || levelled {
            true => (z_index.unwrap_or(0), true),
            // Moved, it is painted as if it were positioned.
            false => (0, translate.is_some()),
        }
    }
}
