//! CSS transitions: properties that move to a new value rather than jump.
//!
//! The style pass works out what each node's style will be, as if nothing
//! moved: its *target*, in the shared store. Where that changes a property
//! the node's `transition` lists, a [track](super::motion) starts from the
//! value that was showing. What shows in between is kept by node, in
//! [`ShownStyles`], and the passes after it read that. So a node that isn't
//! moving, nor in one that is, has no entry and pays nothing.
//!
//! Each frame, [`show`](Ui::show) moves what is in between to the frame's
//! time, marking only the work the property needs.

use std::mem;
use std::sync::Arc;
use std::time::Duration;

use scenery_ui_style::{
    Cascade, Inherited, PLACING_LENGTHS, Resolved, Uses,
};

use super::Ui;
use super::cascade::Matched;
use super::motion::{Moves, Segment, Track};
use crate::arena::Key;
#[cfg(feature = "text-input")]
use crate::field::Field;
use crate::flags::Flags;
use crate::node::{Kind, NodeId};
use crate::style::{
    AnimatedValue, BoxStyle, BoxTransition, Display, Properties,
    Property, TextStyle, TransitionBehavior, Visibility,
};
use crate::style_store::StyleStore;
use crate::text::TextData;
use crate::widget::Held;

/// What a transition moves between.
#[derive(Clone, Debug)]
pub(super) struct Blend {
    pub(super) from: AnimatedValue,
    pub(super) to: AnimatedValue,
    /// The value at the frame's time, once a frame has moved it there.
    pub(super) now: AnimatedValue,
    /// Whether that is the last.
    over: bool,
    /// Where going back to reverses it, and how much of the way there
    /// that is: CSS's reversing-adjusted start value and reversing
    /// shortening factor.
    reverses_to: AnimatedValue,
    part: f64,
}

impl Blend {
    /// From `from` to `to`, all the way.
    fn new(from: AnimatedValue, to: AnimatedValue) -> Self {
        Self {
            now: from.clone(),
            over: false,
            reverses_to: from.clone(),
            from,
            to,
            part: 1.0,
        }
    }

    /// The value `progress` of the way.
    pub(super) fn at(&self, progress: f64) -> AnimatedValue {
        let value = self.from.blend(&self.to, progress);
        value.unwrap_or_else(|| self.to.clone())
    }
}

/// CSS uses the last entry that names the property, including `all`.
pub(super) fn timing_for(
    transitions: &[BoxTransition],
    property: Property,
) -> Option<&BoxTransition> {
    transitions
        .iter()
        .rfind(|t| t.properties.contains(property))
}

/// A node's box and text styles.
type Styles<'a> = (&'a BoxStyle, &'a TextStyle);

/// Brings the tracks of `node` in line with its style having changed from
/// `was` to `is`, at `now`, as CSS starts, turns and cancels `transitions`.
/// Those that start do from what `showing` has, and only if the node
/// `showed` before.
///
/// The lengths of a box that anchors place are left alone unless it
/// `appears`: what they come to is known once it is laid out.
fn retarget(
    tracks: &mut Vec<Track>,
    (node, now): (NodeId, Duration),
    transitions: &[BoxTransition],
    (was, is): (Styles<'_>, Styles<'_>),
    showing: Styles<'_>,
    appears: bool,
    showed: impl Fn() -> bool,
) {
    // Those it no longer lists stop where they are, and jump. Those held
    // are stopped where they are turned.
    tracks.retain(|track| {
        let Moves::Property(property) = track.what else {
            return true;
        };
        track.node != node
            || track.what.is_held()
            || transitions
                .iter()
                .any(|t| t.properties.contains(property))
    });
    let listed = transitions
        .iter()
        .map(|t| t.properties)
        .reduce(|all, some| all | some)
        .unwrap_or_default();
    let anchored = !appears && is.0.is_anchored();
    for property in listed.blending() {
        if anchored && PLACING_LENGTHS.contains(property) {
            continue;
        }
        let what = Moves::Property(property);
        let at = tracks
            .iter()
            .position(|t| t.node == node && t.what == what);
        if at.is_none() && !property.differs(was, is) {
            continue;
        }
        let Some(timing) = timing_for(transitions, property) else {
            continue;
        };
        let to = property.value(is.0, is.1);
        tween(tracks, (node, what), now, at, timing, to, || {
            showed()
                .then(|| property.value(showing.0, showing.1))
                .flatten()
        });
    }
}

/// Start or reverse a CSS transition, returning the surviving track index.
pub(super) fn tween(
    tracks: &mut Vec<Track>,
    (node, what): (NodeId, Moves),
    now: Duration,
    at: Option<usize>,
    timing: &BoxTransition,
    to: Option<AnimatedValue>,
    from: impl FnOnce() -> Option<AnimatedValue>,
) -> Option<usize> {
    // What it moves from, and what of a turned one stays.
    let (from, turned) = match at {
        Some(at) => {
            let track = &tracks[at];
            let blend = track.blend.as_ref()?;
            if Some(&blend.to) == to.as_ref() {
                return Some(at);
            }
            let progress = track.progress(now);
            let turned = (Some(&blend.reverses_to) == to.as_ref())
                .then(|| {
                    let part =
                        progress * blend.part + 1.0 - blend.part;
                    (blend.to.clone(), part.abs().clamp(0.0, 1.0))
                });
            (Some(blend.at(progress)), turned)
        }
        None => (from(), None),
    };
    let new = match (from, to) {
        (Some(from), Some(to))
            if from != to
                && timing.moves()
                && from.blend(&to, 0.5).is_some() =>
        {
            let mut blend = Blend::new(from, to);
            let (mut delay, mut seconds) =
                (timing.delay, timing.duration);
            if let Some((reverses_to, part)) = turned {
                // Back over the part it ran, in that part of the
                // time.
                seconds *= part;
                if delay < 0.0 {
                    delay *= part;
                }
                blend.reverses_to = reverses_to;
                blend.part = part;
            }
            Some(Track {
                node,
                what,
                segment: Segment::Tween {
                    delay,
                    seconds,
                    easing: timing.easing,
                },
                start: Some(now),
                blend: Some(Box::new(blend)),
            })
        }
        _ => None,
    };
    match (at, new) {
        (Some(at), Some(new)) => {
            tracks[at] = new;
            Some(at)
        }
        (None, Some(new)) => {
            tracks.push(new);
            Some(tracks.len() - 1)
        }
        (Some(at), None) => {
            tracks.swap_remove(at);
            None
        }
        (None, None) => None,
    }
}

/// What a node shows while it isn't its target.
#[derive(Debug)]
struct Shown {
    boxed: BoxStyle,
    text: Arc<TextStyle>,
    /// Whether its target changed since this was worked out.
    outdated: bool,
    /// The pass that last found it still needed.
    pass: u32,
    /// The pass that last brought what is in the node in line with it.
    walked: u32,
}

/// What nodes show while they, or those they are in, move between two
/// styles: apart from the shared store, where each in-between value would
/// be an entry of its own.
#[derive(Debug, Default)]
pub(crate) struct ShownStyles {
    /// By node slot, no longer than it has had to be.
    by_slot: Vec<Option<Box<Shown>>>,
    /// The nodes with an entry.
    nodes: Vec<NodeId>,
}

impl ShownStyles {
    #[inline]
    fn get(&self, slot: usize) -> Option<&Shown> {
        self.by_slot.get(slot)?.as_deref()
    }

    fn get_mut(&mut self, slot: usize) -> Option<&mut Shown> {
        self.by_slot.get_mut(slot)?.as_deref_mut()
    }

    /// The text style shown in `slot`, if not its target.
    #[inline]
    pub(crate) fn text(&self, slot: usize) -> Option<&TextStyle> {
        self.get(slot).map(|shown| &*shown.text)
    }

    /// The box style shown in `slot`, if not its target.
    #[inline]
    pub(crate) fn boxed(&self, slot: usize) -> Option<&BoxStyle> {
        self.get(slot).map(|shown| &shown.boxed)
    }

    /// Whether what `slot` shows isn't its target.
    #[inline]
    pub(super) fn has(&self, slot: usize) -> bool {
        self.get(slot).is_some()
    }

    /// Notes that the target of `slot` changed.
    pub(super) fn outdate(&mut self, slot: usize) {
        if let Some(shown) = self.get_mut(slot) {
            shown.outdated = true;
        }
    }

    fn insert(&mut self, node: NodeId, shown: Shown) {
        let slot = node.slot();
        if self.by_slot.len() <= slot {
            self.by_slot.resize_with(slot + 1, || None);
        }
        let entry = &mut self.by_slot[slot];
        match entry {
            Some(kept) => **kept = shown,
            None => {
                *entry = Some(Box::new(shown));
                self.nodes.push(node);
            }
        }
    }

    /// Has the removed `node` show nothing.
    pub(super) fn forget(&mut self, node: NodeId) {
        if self.has(node.slot()) {
            self.by_slot[node.slot()] = None;
            self.nodes.retain(|&other| other != node);
        }
    }
}

/// What a frame's moving of transitions works with, kept for its
/// allocations.
#[derive(Default)]
pub(super) struct Showing {
    /// Nodes to work out again (`true`), or only what is in them, with
    /// their depth.
    nodes: Vec<(u32, NodeId, bool)>,
    /// One node's values that are moving.
    moving: Vec<(Property, AnimatedValue)>,
    stack: Vec<NodeId>,
}

/// What putting another value of `property`, of its box, needs done.
fn needs(property: Property) -> Flags {
    use Property as P;
    match property {
        P::BackgroundColor
        | P::BorderTopColor
        | P::BorderRightColor
        | P::BorderBottomColor
        | P::BorderLeftColor
        | P::BorderTopLeftRadius
        | P::BorderTopRightRadius
        | P::BorderBottomRightRadius
        | P::BorderBottomLeftRadius
        | P::BoxShadow
        | P::OutlineWidth
        | P::OutlineColor
        | P::OutlineOffset => Flags::PAINT,
        P::Translate => Flags::TRANSFORM,
        _ => Flags::STYLE | Flags::PAINT,
    }
}

impl Ui {
    /// The box style `slot` shows.
    #[inline]
    pub(super) fn shown_box(&self, slot: usize) -> &BoxStyle {
        match self.shown.get(slot) {
            Some(shown) => &shown.boxed,
            None => self.store.get(self.styles[slot]),
        }
    }

    /// The text style `slot` shows, and has what is in it show.
    #[inline]
    pub(super) fn shown_text(&self, slot: usize) -> &Arc<TextStyle> {
        match self.shown.get(slot) {
            Some(shown) => &shown.text,
            None => &self.inherited[slot].text,
        }
    }

    /// Whether `id`, or something it is in, isn't there at all.
    pub(super) fn is_gone(&self, id: NodeId) -> bool {
        self.lineage(id).any(|id| {
            self.store.get(self.styles[id.slot()]).display
                == Display::None
        })
    }

    /// Whether `id` was there in the last frame. What wasn't has nothing
    /// to move from.
    pub(super) fn showed(&self, id: NodeId) -> bool {
        self.lineage(id).all(|id| {
            let place = &self.places[id.slot()];
            place.composed != 0 && !place.reach.hidden
        })
    }

    /// `id`, and each node it is in.
    pub(super) fn lineage(
        &self,
        id: NodeId,
    ) -> impl Iterator<Item = NodeId> {
        std::iter::successors(Some(id), |&id| self.parent(id))
    }

    /// Has what changes by the next frame change at once, whatever its
    /// `transition` says; from then on, they apply again.
    ///
    /// For a change of theme: only some nodes' colours have transitions,
    /// so the rest would be in the new theme while those are on the way.
    /// A handler asks by
    /// [`EventCx::skip_transitions`](crate::EventCx::skip_transitions).
    pub fn skip_transitions(&mut self) {
        self.motions.skip();
    }

    /// Starts, turns and stops the transitions of `id`, whose target is
    /// about to be `boxed` and `inherited`, or `only` some properties of
    /// it are. Where one [holds](Moves::is_held) what shows until it ends,
    /// puts that in them.
    #[inline(never)]
    pub(super) fn start_transitions(
        &mut self,
        id: NodeId,
        only: Option<Properties>,
        (boxed, inherited): (&mut BoxStyle, &mut Inherited),
        matched: &mut Vec<Matched>,
    ) {
        // The others are as they were, which may be held.
        let sets = |p| only.is_none_or(|only| only.contains(p));
        if sets(Property::Display) {
            self.turn_display(id, boxed);
        }
        let starting = self.starting_style(id, boxed, matched);
        let starting = starting.as_ref();
        if let Some(starting) = starting {
            let from = starting.inherited.presence.visibility;
            self.start_turning(
                id,
                Some(boxed),
                inherited,
                Some(from),
            );
        } else if sets(Property::Visibility) {
            self.turn_visibility(id, Some(boxed), inherited);
        }
        if boxed.transition.is_some() || self.shown.has(id.slot()) {
            let text = &inherited.text;
            self.transition_to(id, Some(boxed), text, starting);
        }
    }

    /// The style `id`, which is about to be `boxed`, appears from: what
    /// its rules make of it with those in `@starting-style`. `None` if it
    /// was there before, still isn't, or matches none of those.
    fn starting_style(
        &self,
        id: NodeId,
        boxed: &BoxStyle,
        matched: &mut Vec<Matched>,
    ) -> Option<Resolved> {
        if !self.uses_starting
            || boxed.transition.is_none()
            || boxed.display == Display::None
            || self.showed(id)
        {
            return None;
        }
        // What it is in is at its target already.
        let (parent, parent_box) = match self.parent(id) {
            Some(parent) if self.is_gone(parent) => return None,
            Some(parent) => {
                let slot = parent.slot();
                let boxed = self.store.get(self.styles[slot]);
                (&self.inherited[slot], boxed)
            }
            None => (&self.initial, &BoxStyle::INITIAL),
        };
        let state = self.state(id, parent.disabled);
        if !self.match_starting(id, (state, None), matched) {
            return None;
        }
        let cascade = Cascade {
            rules: matched,
            style: self.declared[id.slot()]
                .as_deref()
                .map(|d| &d.style),
            state,
            moving: &[],
        };
        #[cfg_attr(
            not(feature = "text-input"),
            expect(unused_mut, reason = "only fields change it")
        )]
        let mut starting = cascade.resolve(parent, parent_box);
        #[cfg(feature = "text-input")]
        if let Some(field) = self.field(id) {
            field.keep_inside(&mut starting.boxed);
        }
        Some(starting)
    }

    /// Starts, turns and stops the transitions of `id` as its target is
    /// about to be `boxed`, or its box what it was, with `text`. If it
    /// appears, they are from `starting`, or there are none.
    #[inline(never)]
    pub(super) fn transition_to(
        &mut self,
        id: NodeId,
        boxed: Option<&BoxStyle>,
        text: &TextStyle,
        starting: Option<&Resolved>,
    ) {
        let slot = id.slot();
        let was = self.store.get(self.styles[slot]);
        let boxed = boxed.unwrap_or(was);
        let transitions = self
            .motions
            .allowed(boxed.transition.as_deref().unwrap_or_default());
        let mut tracks = mem::take(&mut self.motions.running);
        let (was, showing) = match starting {
            Some(Resolved {
                boxed, inherited, ..
            }) => {
                let starting: Styles<'_> = (boxed, &inherited.text);
                (starting, starting)
            }
            None => (
                (was, &*self.inherited[slot].text),
                (self.shown_box(slot), &**self.shown_text(slot)),
            ),
        };
        retarget(
            &mut tracks,
            (id, self.clock.motion()),
            transitions,
            (was, (boxed, text)),
            showing,
            starting.is_some(),
            || {
                starting.is_some()
                    || (boxed.display != Display::None
                        && self.showed(id))
            },
        );
        self.motions.running = tracks;
        self.shown.outdate(slot);
    }

    /// Starts, turns and stops the transition of whether `id` shows, as
    /// its target is about to be what `inherited` has, and puts there
    /// what it shows until then. Its box is about to be `boxed`, or what
    /// it was.
    ///
    /// The nodes in it inherit that, so it is kept where they, the
    /// pointer and the painter look, rather than in [`ShownStyles`]:
    /// [`find_turned`](Self::find_turned) has it resolved again when it
    /// changes.
    #[inline]
    pub(super) fn turn_visibility(
        &mut self,
        id: NodeId,
        boxed: Option<&BoxStyle>,
        inherited: &mut Inherited,
    ) {
        // Asked of every node resolved, and so of all for a theme.
        let shown = self.inherited[id.slot()].presence.visibility;
        if shown != inherited.presence.visibility
            || !self.motions.is_idle()
        {
            self.start_turning(id, boxed, inherited, None);
        }
    }

    /// As [`turn_visibility`](Self::turn_visibility). If `id` appears, it
    /// is from `starting`, or at once.
    #[inline(never)]
    fn start_turning(
        &mut self,
        id: NodeId,
        boxed: Option<&BoxStyle>,
        inherited: &mut Inherited,
        starting: Option<Visibility>,
    ) {
        let slot = id.slot();
        let shown = self.inherited[slot].presence.visibility;
        let shown = starting.unwrap_or(shown);
        let target = inherited.presence.visibility;
        let what = Moves::Property(Property::Visibility);
        if shown == target && self.motions.find(id, what).is_none() {
            return;
        }
        let boxed = boxed
            .unwrap_or_else(|| self.store.get(self.styles[slot]));
        let timing = timing_for(
            self.motions.allowed(
                boxed.transition.as_deref().unwrap_or_default(),
            ),
            Property::Visibility,
        )
        .filter(|_| boxed.display != Display::None)
        .copied();
        let there = starting.is_some() || self.showed(id);
        let held = self.hold(
            (id, what),
            timing,
            there.then_some(AnimatedValue::Visibility(shown)),
            AnimatedValue::Visibility(target),
        );
        if let Some(AnimatedValue::Visibility(shows)) = held {
            inherited.presence.visibility = shows;
        }
    }

    /// Starts, turns and stops the transition of `id`'s display, as its
    /// target is about to be what `boxed` has, and puts there what it is
    /// until then: a node going away stays until its transition ends. So
    /// all that reads whether it is there finds it.
    ///
    /// One that appears does at once, as CSS has it move from its
    /// starting style, which has it there.
    fn turn_display(&mut self, id: NodeId, boxed: &mut BoxStyle) {
        let shown = self.store.get(self.styles[id.slot()]).display;
        let target = boxed.display;
        let what = Moves::Property(Property::Display);
        if shown == target && self.motions.find(id, what).is_none() {
            return;
        }
        let transitions = self
            .motions
            .allowed(boxed.transition.as_deref().unwrap_or_default());
        let timing = timing_for(transitions, Property::Display)
            .filter(|t| {
                t.behavior == TransitionBehavior::AllowDiscrete
            })
            .copied();
        let held = self.hold(
            (id, what),
            timing,
            self.showed(id).then_some(AnimatedValue::Display(shown)),
            AnimatedValue::Display(target),
        );
        if let Some(AnimatedValue::Display(display)) = held {
            boxed.display = display;
        }
    }

    /// Starts, turns or stops the track of a [held](Moves::is_held)
    /// property that was `from`, if its node was there, and is to be
    /// `to`. Returns what it is in this frame, if it moves.
    pub(super) fn hold(
        &mut self,
        (id, what): (NodeId, Moves),
        timing: Option<BoxTransition>,
        from: Option<AnimatedValue>,
        to: AnimatedValue,
    ) -> Option<AnimatedValue> {
        let now = self.clock.motion();
        let at = self.motions.find(id, what);
        let tracks = &mut self.motions.running;
        let arrived = at.is_some_and(|at| {
            let track = &tracks[at];
            track.is_over(now)
                && track.blend.as_ref().is_some_and(|b| b.to == to)
        });
        let Some(timing) = timing.filter(|_| !arrived) else {
            if let Some(at) = at {
                tracks.swap_remove(at);
            }
            return None;
        };
        let track = (id, what);
        let at =
            tween(tracks, track, now, at, &timing, Some(to), || {
                from
            })?;
        tracks[at].value(now)
    }

    /// Has the nodes whose transitions change whether they show, or are
    /// there, by the frame's time resolved again.
    pub(super) fn find_turned(&mut self) {
        let now = self.clock.motion();
        let mut i = 0;
        while i < self.motions.running.len() {
            let track = &self.motions.running[i];
            let id = track.node;
            if !track.what.is_held() {
                i += 1;
                continue;
            }
            if !self.contains(id) {
                self.motions.running.swap_remove(i);
                continue;
            }
            let slot = id.slot();
            let turned = match track.value(now) {
                Some(AnimatedValue::Display(display)) => {
                    display
                        != self.store.get(self.styles[slot]).display
                }
                Some(AnimatedValue::Visibility(visibility)) => {
                    visibility
                        != self.inherited[slot].presence.visibility
                }
                Some(AnimatedValue::Overlay(stays)) => {
                    stays != self.is_on_top(id)
                }
                _ => false,
            };
            let gone = self.is_gone(id);
            if gone || (track.is_over(now) && !turned) {
                self.motions.running.swap_remove(i);
            } else {
                i += 1;
            }
            if gone || turned {
                self.mark(id, Flags::STYLE);
            }
        }
    }

    /// Moves what transitions move to the frame's time, and adds what
    /// that needs redone to `dirty`, which holds what the style pass
    /// changed.
    pub(super) fn show(
        &mut self,
        dirty: &mut Vec<(NodeId, Flags)>,
        work: &mut Showing,
        matched: &mut Vec<Matched>,
    ) {
        if self.motions.is_idle() && self.shown.nodes.is_empty() {
            return;
        }
        let changed = !dirty.is_empty();
        let mut ended = self.move_tracks(changed);
        work.nodes.clear();
        if changed {
            ended |= self.list_stopped(work);
        }
        self.write_tracks(dirty, work);

        // Those whose target changed, and what is in those that pass on
        // something else than their target. Parents first, as what is in
        // them goes by what they show.
        work.nodes.sort_unstable_by_key(|&(depth, _, again)| {
            (depth, !again)
        });
        let nodes = mem::take(&mut work.nodes);
        for &(_, id, again) in &nodes {
            let shown = self.shown.get(id.slot());
            if shown.is_some_and(|s| s.walked == self.pass) {
                // From one it is in, or for another of its tracks.
                continue;
            }
            if again {
                self.show_node(id, dirty, work, matched);
            }
            work.stack.clear();
            work.stack.push(id);
            while let Some(id) = work.stack.pop() {
                if let Some(shown) = self.shown.get_mut(id.slot()) {
                    shown.walked = self.pass;
                }
                // Once it shows its target, those moving by themselves
                // still have what it passed on before.
                let passes_on = self.passes_on_shown(id);
                let follows = |child: &NodeId| {
                    passes_on || self.shown.has(child.slot())
                };
                let children: Vec<_> =
                    self.children(id).filter(follows).collect();
                for child in children {
                    self.show_node(child, dirty, work, matched);
                    work.stack.push(child);
                }
            }
        }
        work.nodes = nodes;

        if ended {
            self.motions.running.retain(|track| {
                track.blend.as_ref().is_none_or(|b| !b.over)
            });
        }
        self.drop_shown(ended, dirty);
    }

    /// Works out each track's value at the frame's time. Returns whether
    /// any ended. Those of nodes that are gone are dropped, looked for
    /// only where the style pass `changed` something.
    fn move_tracks(&mut self, changed: bool) -> bool {
        let now = self.clock.motion();
        let mut ended = false;
        let mut i = 0;
        while i < self.motions.running.len() {
            let track = &self.motions.running[i];
            if matches!(track.what, Moves::Pseudo { .. })
                || track.what.is_held()
            {
                i += 1;
                continue;
            }
            let node = track.node;
            if track.blend.is_some()
                && (!self.contains(node)
                    || (changed && self.is_gone(node)))
            {
                self.motions.running.swap_remove(i);
                if self.contains(node) {
                    self.shown.outdate(node.slot());
                }
                continue;
            }
            i += 1;
            let track = &mut self.motions.running[i - 1];
            let (progress, over) =
                (track.progress(now), track.is_over(now));
            if let Some(blend) = &mut track.blend {
                blend.over = over;
                ended |= over;
                blend.now = if over {
                    blend.to.clone()
                } else {
                    blend.at(progress)
                };
            }
        }
        ended
    }

    /// Lists the nodes whose target changed and that nothing moves any
    /// more, as what is in them may still follow what they showed.
    /// Returns whether there are any.
    fn list_stopped(&self, work: &mut Showing) -> bool {
        let stopped = self.shown.nodes.iter().filter(|id| {
            let shown = self.shown.get(id.slot());
            shown.is_some_and(|shown| shown.outdated)
                && self.motions.moving(**id).next().is_none()
        });
        let before = work.nodes.len();
        work.nodes
            .extend(stopped.map(|&id| (self.depth(id), id, true)));
        work.nodes.len() > before
    }

    /// Writes each track's value into what its node shows, where that is
    /// all there is to it, and lists the other nodes in `work`.
    fn write_tracks(
        &mut self,
        dirty: &mut Vec<(NodeId, Flags)>,
        work: &mut Showing,
    ) {
        for i in 0..self.motions.running.len() {
            let track = &self.motions.running[i];
            let (node, what) = (track.node, track.what);
            let (Moves::Property(property), Some(blend)) =
                (what, &track.blend)
            else {
                continue;
            };
            if what.is_held() {
                continue;
            }
            let slot = node.slot();
            // What it uses itself of what it passes on.
            let own = match property {
                Property::Color => Uses::COLOR,
                Property::FontSize => Uses::FONT_SIZE,
                _ => Uses::NONE,
            };
            let simple = self
                .shown
                .get(slot)
                .is_some_and(|shown| !shown.outdated)
                && !self.uses[slot].intersects(own);
            let lends = self.nodes.get(node.0).is_some_and(|n| {
                n.flags().contains(Flags::BOX_INHERITED)
            });
            if !simple || property.is_text() || lends {
                work.nodes.push((self.depth(node), node, !simple));
            }
            if !simple {
                self.shown.outdate(slot);
                continue;
            }
            let value = blend.now.clone();
            let pass = self.pass;
            let shown =
                self.shown.get_mut(slot).expect("looked at above");
            shown.pass = pass;
            let showing = property.value(&shown.boxed, &shown.text);
            if showing.as_ref() == Some(&value) {
                continue;
            }
            if property.is_text() {
                let was = Arc::clone(&shown.text);
                property.write_text(
                    value,
                    Arc::make_mut(&mut shown.text),
                );
                let text = Arc::clone(&shown.text);
                let flags = self.show_text(node, &was, &text);
                dirty.push((node, flags));
            } else {
                let color = shown.text.color;
                property.write_box(value, &mut shown.boxed, color);
                if property == Property::Opacity {
                    // Read when the frame is put together: what is drawn
                    // stays as it is.
                    self.damage_all_in(node, &mut work.stack);
                } else {
                    dirty.push((node, needs(property)));
                }
            }
        }
    }

    /// Whether what `id` passes on, as it is shown, isn't what its
    /// target would.
    fn passes_on_shown(&self, id: NodeId) -> bool {
        let slot = id.slot();
        let Some(shown) = self.shown.get(slot) else {
            return false;
        };
        let text = &self.inherited[slot].text;
        let lends = || {
            self.nodes.get(id.0).is_some_and(|n| {
                n.flags().contains(Flags::BOX_INHERITED)
            }) && shown.boxed != *self.store.get(self.styles[slot])
        };
        (!Arc::ptr_eq(&shown.text, text) && shown.text != *text)
            || lends()
    }

    /// Works out what `id` shows, from what its parent does and its own
    /// tracks' values.
    fn show_node(
        &mut self,
        id: NodeId,
        dirty: &mut Vec<(NodeId, Flags)>,
        work: &mut Showing,
        matched: &mut Vec<Matched>,
    ) {
        let slot = id.slot();
        let uses = self.uses[slot];
        let moving = &mut work.moving;
        moving.clear();
        moving.extend(self.motions.moving(id));
        let (mut again, parent_text) = match self.parent(id) {
            Some(parent) => {
                let target = &self.inherited[parent.slot()];
                let shown = self.shown_text(parent.slot());
                let mut changed = Uses::NONE;
                if !Arc::ptr_eq(&target.text, shown) {
                    let mut showing = target.clone();
                    showing.text = Arc::clone(shown);
                    changed = target.changes(&showing);
                }
                if self.shown.has(parent.slot()) {
                    changed |= Uses::BOX;
                }
                (uses.intersects(changed), Arc::clone(shown))
            }
            None => (false, Arc::clone(&self.initial.text)),
        };
        for (property, _) in &*moving {
            again |= match property {
                Property::Color => uses.intersects(Uses::COLOR),
                Property::FontSize => {
                    uses.intersects(Uses::FONT_SIZE)
                }
                _ => false,
            };
        }

        let (boxed, text) = if again {
            self.resolve_shown(id, moving, matched)
        } else {
            let target = self.store.get(self.styles[slot]);
            let mut boxed = target.clone();
            let mut text = if uses.intersects(Uses::TEXT) {
                Arc::clone(&self.inherited[slot].text)
            } else {
                parent_text
            };
            for (property, value) in moving.drain(..) {
                if property.is_text() {
                    let text = Arc::make_mut(&mut text);
                    property.write_text(value, text);
                } else {
                    let color = text.color;
                    property.write_box(value, &mut boxed, color);
                }
            }
            (boxed, text)
        };

        let was = Arc::clone(self.shown_text(slot));
        let flags = box_change(self.shown_box(slot), &boxed)
            | self.show_text(id, &was, &text);
        if flags != Flags::NONE {
            dirty.push((id, flags));
        }
        let shown = Shown {
            boxed,
            text,
            outdated: false,
            pass: self.pass,
            walked: 0,
        };
        self.shown.insert(id, shown);
    }

    /// Resolves `id` in its parent as that is shown, with `moving` over
    /// all it is told.
    fn resolve_shown(
        &mut self,
        id: NodeId,
        moving: &[(Property, AnimatedValue)],
        matched: &mut Vec<Matched>,
    ) -> (BoxStyle, Arc<TextStyle>) {
        #[cfg(feature = "devtools")]
        if let Some(reporter) = &mut self.reporter {
            reporter.report.restyled.push(id);
        }
        let (parent, parent_box) = match self.parent(id) {
            Some(parent) => {
                let slot = parent.slot();
                let mut parent = self.inherited[slot].clone();
                parent.text = Arc::clone(self.shown_text(slot));
                (parent, self.shown_box(slot))
            }
            None => (self.initial.clone(), &BoxStyle::INITIAL),
        };
        let state = self.state(id, parent.disabled);
        self.match_rules(id, state, matched);
        let cascade = Cascade {
            rules: matched,
            style: self.declared[id.slot()]
                .as_deref()
                .map(|d| &d.style),
            state,
            moving,
        };
        let resolved = cascade.resolve(&parent, parent_box);
        let mut boxed = resolved.boxed;
        // Which may be held.
        let target = self.store.get(self.styles[id.slot()]);
        boxed.display = target.display;
        // Which the top layer decides for what is in it.
        boxed.position = target.position;
        #[cfg(feature = "text-input")]
        if let Some(field) = self.field(id) {
            field.keep_inside(&mut boxed);
        }
        (boxed, resolved.inherited.text)
    }

    /// Lets go of what nodes show that is their target again: those this
    /// pass didn't come to, and if any track `ended`, those done moving.
    fn drop_shown(
        &mut self,
        ended: bool,
        dirty: &mut Vec<(NodeId, Flags)>,
    ) {
        let mut nodes = mem::take(&mut self.shown.nodes);
        nodes.retain(|&id| {
            let slot = id.slot();
            let Some(shown) = self.shown.get(slot) else {
                return false;
            };
            let seen = shown.pass == self.pass;
            if seen
                && (!ended
                    || shown.boxed
                        != *self.store.get(self.styles[slot])
                    || shown.text != self.inherited[slot].text
                    || self.motions.moving(id).next().is_some())
            {
                return true;
            }
            let shown = self.shown.by_slot[slot]
                .take()
                .expect("looked at above");
            if !seen {
                let target = self.store.get(self.styles[slot]);
                let mut flags = box_change(&shown.boxed, target);
                let text = Arc::clone(&self.inherited[slot].text);
                flags |= self.show_text(id, &shown.text, &text);
                if flags != Flags::NONE {
                    dirty.push((id, flags));
                }
            }
            false
        });
        self.shown.nodes = nodes;
    }

    /// What the widget at `key` asked of its node's style when it last
    /// painted.
    pub(super) fn reads(&self, key: Key<Held>) -> Uses {
        self.widgets.get(key).map_or(Uses::NONE, |held| held.reads)
    }

    /// Has `id` show `text` where it showed `was`, if it is text or has
    /// some of its own to draw. Returns what that needs redone.
    pub(super) fn show_text(
        &mut self,
        id: NodeId,
        was: &Arc<TextStyle>,
        text: &Arc<TextStyle>,
    ) -> Flags {
        let kind = self.nodes.get(id.0).map(|n| n.kind);
        let needs = match kind {
            Some(Kind::Text(key)) => {
                set_text(self.texts.get_mut(key), text)
            }
            #[cfg(feature = "text-input")]
            Some(Kind::Field(key)) => {
                set_field(self.typing.fields.get_mut(key), was, text)
            }
            Some(Kind::Custom(key)) => {
                let reads = self.reads(key);
                let recolours = was.color != text.color
                    && reads.intersects(Uses::COLOR);
                let resets =
                    reads.intersects(Uses::TEXT) && was != text;
                if recolours || resets {
                    Flags::PAINT
                } else {
                    Flags::NONE
                }
            }
            _ => Flags::NONE,
        };
        if recolours_scrollbars(was, text) {
            self.damage_scrollbars(id);
        }
        needs
    }
}

/// Sets the text of a node in `style`, unless it is. Returns what that
/// needs redone.
#[inline]
pub(super) fn set_text(
    text: Option<&mut TextData>,
    style: &Arc<TextStyle>,
) -> Flags {
    // It knows itself what it was set in.
    match text.and_then(|text| text.set_style(style)) {
        Some(true) => Flags::LAYOUT | Flags::PAINT,
        Some(false) => Flags::PAINT,
        None => Flags::NONE,
    }
}

/// Sets what is in a field, which was in `was`, in `style`. Returns what
/// that needs redone.
#[cfg(feature = "text-input")]
pub(super) fn set_field(
    field: Option<&mut Field>,
    was: &Arc<TextStyle>,
    style: &Arc<TextStyle>,
) -> Flags {
    if Arc::ptr_eq(was, style) || was == style {
        return Flags::NONE;
    }
    match field.is_some_and(|field| field.set_style(style)) {
        true => Flags::LAYOUT | Flags::PAINT,
        // Its colours are drawn, not laid out.
        false => Flags::PAINT,
    }
}

/// Whether scrollbars look different in `is` than in `was`. They aren't
/// recorded.
#[inline]
pub(super) fn recolours_scrollbars(
    was: &Arc<TextStyle>,
    is: &Arc<TextStyle>,
) -> bool {
    !Arc::ptr_eq(was, is)
        && (was.scrollbar_thumb_color != is.scrollbar_thumb_color
            || was.scrollbar_track_color != is.scrollbar_track_color)
}

/// [`box_needs`], where the two may be the same.
fn box_change(was: &BoxStyle, is: &BoxStyle) -> Flags {
    if was == is {
        Flags::NONE
    } else {
        box_needs(was, is)
    }
}

/// What a node's box needs redone when `is` takes the place of `was`,
/// from which it differs.
pub(super) fn box_needs(was: &BoxStyle, is: &BoxStyle) -> Flags {
    let mut needs = Flags::NONE;
    if was.opacity != is.opacity {
        needs |= Flags::PAINT_BELOW;
    }
    if was.translate != is.translate {
        needs |= Flags::TRANSFORM;
        if was.translate.is_some() != is.translate.is_some() {
            // It may be painted over others now, and what is `absolute`
            // in it is placed against it.
            needs |= Flags::PAINT_BELOW | Flags::STYLE;
        }
    }
    if needs != Flags::NONE {
        // These alone are for when the frame is put together.
        let put = BoxStyle {
            opacity: is.opacity,
            translate: is.translate.clone(),
            ..was.clone()
        };
        if put == *is {
            return needs;
        }
    }
    needs |= Flags::STYLE | Flags::PAINT;
    if was.z_index != is.z_index
        || was.position != is.position
        || was.clips() != is.clips()
    {
        needs |= Flags::PAINT_BELOW;
    }
    if was.display != is.display
        || was.clips() != is.clips()
        || was.overflow_x.user_scrolls()
            != is.overflow_x.user_scrolls()
        || was.overflow_y.user_scrolls()
            != is.overflow_y.user_scrolls()
    {
        needs |= Flags::ACCESSIBILITY;
    }
    needs
}

/// What layout reads of what `slot` shows, if that differs from its
/// target.
pub(crate) fn shown_layout<'a>(
    shown: &'a ShownStyles,
    store: &StyleStore,
    target: crate::style_store::StyleId,
    slot: usize,
) -> Option<&'a BoxStyle> {
    shown
        .boxed(slot)
        .filter(|boxed| !store.lays_out_as(boxed, target))
}
