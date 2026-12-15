//! Layout transitions: a change of a whole layout, animated by moving
//! each node from its old box to its new one (FLIP), as in
//! `docs/layout.md`.
//!
//! Lowering switches the layout at the step's start and gives every node
//! the change can move a hold at its old box and a move blending from
//! there to its laid-out box, with the step's timing. The old boxes
//! aren't known then: they depend on every sibling's values at the step's
//! start. So the shifts read them from records, which [`plan`] fills
//! after baking by sampling the scene just before each transition.

use std::any::TypeId;
use std::convert::Infallible;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use kurbo::Vec2;
use motiongfx::prelude::*;
use scenery_2d::{ChildOrder, Layout, LayoutShift, NodeId};

use super::Model2d;
use crate::animation::{
    Arrange, Change, lower_return, remember_return,
};
use crate::{
    Animation, AnimationError, AnimationErrorKind, CompileContext,
    CompiledScene, Field, Property, Step, Timing, World, WorldObject,
    chain, lower_change, lower_prepared_change,
};

/// A change of a node's whole layout, animated as FLIP.
pub(super) struct Transition<A> {
    pub id: NodeId,
    pub change: Change<Layout, A>,
}

impl<M, A> Step<M> for Transition<A>
where
    M: Model2d,
    A: Fn(&Layout) -> Layout + Clone + ThreadSafe,
{
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let id = self.id;
        let layout = layout_property(id);
        let arrange = context.children.take();
        let fragment = lower_transition(
            context,
            id,
            timing,
            arrange.clone(),
            None,
            |context, timing| {
                self.change.lower(context, layout, timing)
            },
        );
        // Its return is a transition back: the layout switches back, and
        // the boxes move from where they are then.
        remember_return(
            context,
            layout,
            move |context, layout, timing| {
                lower_transition(
                    context,
                    id,
                    timing,
                    arrange.clone(),
                    None,
                    |context, timing| {
                        lower_return(context, layout, timing)
                    },
                )
            },
        );
        fragment
    }
}

/// A change of a container's children, animated as FLIP: the change
/// applies at the step's start, and the boxes it moves go from their old
/// places to their new ones with the step's timing.
pub(super) enum Structure {
    /// `child` put at `index` among `container`'s children and brought
    /// in, scaling up from nothing where it lands.
    Insert {
        container: NodeId,
        index: usize,
        child: NodeId,
    },
    /// `child` moved to `index` among `container`'s children.
    Move {
        container: NodeId,
        child: NodeId,
        index: usize,
    },
    /// `child` taken out of its container's flow, scaled down where it
    /// was, then deactivated.
    Remove { child: NodeId },
}

impl<M: Model2d> Step<M> for Structure {
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        // No returns: `.back()` doesn't undo a change of structure.
        let returns = context.returns.take();
        let fragment = self.lower_parts(context, timing);
        context.returns = returns;
        fragment
    }
}

impl Structure {
    fn lower_parts<M: Model2d>(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let canvas = context.model().canvas();
        match *self {
            Self::Insert {
                container,
                index,
                child,
            }
            | Self::Move {
                container,
                child,
                index,
            } => {
                if canvas.parent(child) != Some(container) {
                    context.report(AnimationError {
                        location: timing.location(),
                        kind: AnimationErrorKind::Target(Arc::new(
                            NotAChild { container, child },
                        )),
                    });
                    return TrackFragment::new();
                }
                let entering = matches!(self, Self::Insert { .. });
                // Baking reads the order before the step.
                context
                    .model_mut()
                    .canvas_mut()
                    .child_order_mut(container);
                let arrange = context.children.take();
                let moves = lower_transition(
                    context,
                    container,
                    timing,
                    arrange,
                    None,
                    |context, timing| {
                        let mut switch = vec![lower_change(
                            context,
                            order::Marker::property(container),
                            move |order: &ChildOrder| {
                                order.moved(child, index)
                            },
                            timing,
                        )];
                        if entering {
                            switch.push(lower_change(
                                context,
                                active_property(child),
                                |_: &bool| true,
                                timing,
                            ));
                            switch.push(lower_change(
                                context,
                                absolute_property(child),
                                |_: &bool| false,
                                timing,
                            ));
                        }
                        switch.ord_all()
                    },
                );
                if !entering {
                    return moves;
                }
                // From nothing back to its own scale, about its box's centre.
                let enter = Animation::from_step_timed(
                    Scale { id: child, to: 0.0 },
                    timing.instant(),
                )
                .back_with(timing.clone())
                .lower(context);
                [moves, enter].ord_all()
            }
            Self::Remove { child } => {
                let parent = canvas.parent(child).filter(|&parent| {
                    canvas
                        .layout(parent)
                        .is_some_and(Layout::is_container)
                });
                let mut parts = Vec::with_capacity(2);
                if let Some(parent) = parent {
                    context
                        .model_mut()
                        .canvas_mut()
                        .child_order_mut(parent);
                    let arrange = context.children.take();
                    // Out of the flow at once, held where it was while
                    // its siblings close the gap.
                    parts.push(lower_transition(
                        context,
                        parent,
                        timing,
                        arrange,
                        Some(child),
                        |context, timing| {
                            lower_change(
                                context,
                                absolute_property(child),
                                |_: &bool| true,
                                timing,
                            )
                        },
                    ));
                }
                // Scaled down, then deactivated with its own scale back.
                parts.push(
                    chain([
                        Animation::from_step_timed(
                            Scale { id: child, to: 0.0 },
                            timing.clone(),
                        ),
                        Animation::from_step_timed(
                            Leave { child, parent },
                            timing.instant(),
                        ),
                    ])
                    .back_with(timing.instant())
                    .lower(context),
                );
                parts.ord_all()
            }
        }
    }
}

/// A node's scale changing to `to`.
struct Scale {
    id: NodeId,
    to: f64,
}

impl<M: Model2d> Step<M> for Scale {
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let to = self.to;
        lower_change(
            context,
            super::node::fields::scale::Marker::property(self.id),
            move |_: &f64| to,
            timing,
        )
    }
}

/// The end of a removal: `child` deactivated and, in a container
/// (`parent`), back in its flow, unshifted and last among its siblings,
/// so indices count the children shown.
struct Leave {
    child: NodeId,
    parent: Option<NodeId>,
}

impl<M: Model2d> Step<M> for Leave {
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        // Only the scale returns; the rest is the removal itself.
        let returns = context.returns.take();
        let child = self.child;
        let mut parts = vec![lower_change(
            context,
            active_property(child),
            |_: &bool| false,
            timing,
        )];
        if let Some(parent) = self.parent {
            parts.push(lower_change(
                context,
                absolute_property(child),
                |_: &bool| false,
                timing,
            ));
            parts.push(lower_change(
                context,
                shift::Marker::property(child),
                |_: &LayoutShift| LayoutShift::NONE,
                timing,
            ));
            parts.push(lower_change(
                context,
                order::Marker::property(parent),
                move |order: &ChildOrder| {
                    order.moved(child, usize::MAX)
                },
                timing,
            ));
        }
        context.returns = returns;
        parts.ord_all()
    }
}

/// `insert` or `move_child` given a node that isn't the container's
/// child.
#[derive(Debug)]
struct NotAChild {
    container: NodeId,
    child: NodeId,
}

impl std::fmt::Display for NotAChild {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        write!(
            f,
            "{:?} isn't a child of {:?}: `insert` and `move_child` \
             reorder a container's own children (add it with \
             `scene.add_to`, inactive until inserted)",
            self.child, self.container,
        )
    }
}

impl std::error::Error for NotAChild {}

fn active_property(id: NodeId) -> Property<NodeId, bool, bool> {
    super::node::fields::active::Marker::property(id)
}

fn absolute_property(id: NodeId) -> Property<NodeId, Layout, bool> {
    super::layout::fields::absolute::Marker::property(id)
}

/// The node's whole layout, as an ordinary field.
fn layout_property(id: NodeId) -> Property<NodeId, Layout, Layout> {
    super::layout::fields::layout::Marker::property(id)
}

/// Lower a transition of `id`'s layout: `switch` at the start, then each
/// box it moves from its old place to its new one with `timing`. With
/// `arrange`, the moves of `id`'s children are combined by it, in child
/// order; the other nodes move from the start. A `pinned` node stays in
/// its old box, with no move.
fn lower_transition<M: Model2d>(
    context: &mut CompileContext<'_, M>,
    id: NodeId,
    timing: &Timing,
    arrange: Option<Arc<Arrange<M>>>,
    pinned: Option<NodeId>,
    switch: impl FnOnce(
        &mut CompileContext<'_, M>,
        &Timing,
    ) -> TrackFragment,
) -> TrackFragment {
    // The parts record no returns of their own: replaying the shifts
    // would move the boxes the wrong way. The caller records one return
    // for the whole transition.
    let returns = context.returns.take();
    let mut parts = vec![switch(context, &timing.instant())];
    let nodes: Arc<[NodeId]> =
        moved_by(context.model().canvas(), id).into();
    let records: Records =
        nodes.iter().map(|_| OnceLock::new()).collect();
    // Every node first jumps to its old box (a hold), then moves from it
    // to its laid-out box: two changes, so each path passes through the
    // value before it, as core expects of a path, and seeking back before
    // the transition restores it. A node whose move starts later waits in
    // its old box, whatever layout does meanwhile.
    let holds = Shifts {
        nodes: nodes.clone(),
        records: records.clone(),
        members: (0..nodes.len()).collect(),
        hold: true,
    }
    .lower(context, &timing.instant());
    let mut at_start: Vec<usize> = (0..nodes.len())
        .filter(|&index| Some(nodes[index]) != pinned)
        .collect();
    let mut moves = Vec::with_capacity(2);
    if let Some(arrange) = arrange {
        let canvas = context.model().canvas();
        // Each node goes with the child of `id` it is under; nodes come
        // parents first, so a parent's child is known before its own.
        let children: Vec<NodeId> = canvas
            .children(id)
            .filter(|&child| Some(child) != pinned)
            .collect();
        let direct: std::collections::HashSet<NodeId> =
            children.iter().copied().collect();
        let mut owner = std::collections::HashMap::new();
        for &node in nodes.iter() {
            let child = if direct.contains(&node) {
                Some(node)
            } else {
                canvas
                    .parent(node)
                    .and_then(|parent| owner.get(&parent).copied())
            };
            if let Some(child) = child {
                owner.insert(node, child);
            }
        }
        let children_moves: Vec<Animation<M>> = children
            .iter()
            .map(|&child| {
                let members = (0..nodes.len())
                    .filter(|&index| {
                        owner.get(&nodes[index]) == Some(&child)
                    })
                    .collect();
                Animation::from_step_timed(
                    Shifts {
                        nodes: nodes.clone(),
                        records: records.clone(),
                        members,
                        hold: false,
                    },
                    timing.clone(),
                )
            })
            .collect();
        at_start.retain(|&index| !owner.contains_key(&nodes[index]));
        // Until its move starts, each node keeps its hold.
        moves
            .push(arrange(children_moves.into_iter()).lower(context));
    }
    moves.push(
        Shifts {
            nodes: nodes.clone(),
            records: records.clone(),
            members: at_start,
            hold: false,
        }
        .lower(context, timing),
    );
    parts.push([holds, moves.ord_all()].ord_chain());
    let cue = context.register_event(
        Arc::new(TransitionStart { nodes, records }),
        Duration::ZERO,
    );
    parts.push(TrackFragment::cue(cue));
    if !std::mem::replace(&mut context.cache::<Planned>().0, true) {
        context.plans.push(Box::new(plan::<M>));
        context
            .whole_fields
            .push((TypeId::of::<LayoutShift>(), "layout"));
    }
    context.returns = returns;
    parts.ord_all()
}

/// Each node's old box, as [`plan`] measures it for a transition: the
/// box it was drawn in just before, which its hold pins it at and its
/// move starts from.
type Records = Arc<[OnceLock<LayoutShift>]>;

/// Some of a transition's nodes, by their indices in its records: with
/// `hold`, jumping to their old boxes; otherwise, moving from there
/// towards their laid-out boxes, wherever layout puts them meanwhile.
///
/// The boxes are read from the records as they are sampled, since the
/// records are filled after baking; core reads a prepared path's ends
/// when sampled too, so a node between its hold and its move shows its
/// hold.
struct Shifts {
    nodes: Arc<[NodeId]>,
    records: Records,
    members: Vec<usize>,
    hold: bool,
}

impl<M: Model2d> Step<M> for Shifts {
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        self.members
            .iter()
            .map(|&index| {
                let records = self.records.clone();
                let hold = self.hold;
                lower_prepared_change(
                    context,
                    shift::Marker::property(self.nodes[index]),
                    |_: &LayoutShift| LayoutShift::NONE,
                    move |&before: &LayoutShift, _: &LayoutShift| {
                        let records = records.clone();
                        Ok::<_, Infallible>(move |progress: f32| {
                            let Some(&old) = records[index].get()
                            else {
                                return LayoutShift::NONE;
                            };
                            if hold {
                                // Before the hold, what it replaces.
                                if progress > 0.0 {
                                    old
                                } else {
                                    before
                                }
                            } else if progress == 1.0 {
                                LayoutShift::NONE
                            } else {
                                LayoutShift {
                                    progress: f64::from(progress),
                                    ..old
                                }
                            }
                        })
                    },
                    timing,
                )
            })
            .collect::<Vec<_>>()
            .ord_all()
    }
}

impl<M: Model2d> Animation<M> {
    /// Combine the moves of this layout transition's children, in child
    /// order, with `arrange`: `flow` to start each a moment after the one
    /// before, `chain` to move them one at a time, or anything else that
    /// makes one animation of them. Each move has the transition's
    /// timing, and carries what is laid out under its child. The
    /// container itself, and nodes outside it, move from the start.
    ///
    /// ```
    /// use motiongfx::prelude::ms;
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let row = scene.add(Group::new().flex_row().gap(10.0));
    /// for _ in 0..4 {
    ///     scene.add_to(row, Rectangle::new(20.0, 20.0));
    /// }
    /// let column = Layout::new().flex_col().gap(10.0);
    /// scene.compile([
    ///     wait(ms(500)),
    ///     row.layout()
    ///         .to(column)
    ///         .over(ms(600))
    ///         .children(|moves| flow(ms(40), moves.rev())),
    /// ]);
    /// ```
    ///
    /// # Errors
    ///
    /// Compiling reports a `.children(..)` with no layout transition
    /// inside.
    #[track_caller]
    pub fn children<F>(self, arrange: F) -> Self
    where
        F: Fn(std::vec::IntoIter<Animation<M>>) -> Animation<M>
            + ThreadSafe,
    {
        self.with_children(
            Arc::new(arrange),
            std::panic::Location::caller(),
        )
    }
}

/// Whether this compile registered [`plan`] yet.
#[derive(Default)]
struct Planned(bool);

/// A transition's start, where [`plan`] measures its nodes' old boxes.
#[derive(Clone)]
struct TransitionStart {
    nodes: Arc<[NodeId]>,
    records: Records,
}

/// The nodes a change of `id`'s layout can move: every node laid out
/// under the top container `id` is in, or under `id` itself. A node in
/// the middle of the tree that isn't a container moves its children
/// with it, so they need no shift of their own.
fn moved_by(canvas: &scenery_2d::World, id: NodeId) -> Vec<NodeId> {
    let is_container = |node: NodeId| {
        canvas.layout(node).is_some_and(Layout::is_container)
    };
    let mut root = id;
    while let Some(parent) = canvas.parent(root)
        && is_container(parent)
    {
        root = parent;
    }
    let mut nodes = vec![root];
    let mut at = 0;
    while let Some(&node) = nodes.get(at) {
        at += 1;
        if node == id || is_container(node) {
            nodes.extend(canvas.children(node));
        }
    }
    nodes
}

/// Fills each transition's records, in time order: each node's box just
/// before the transition's start, including shifts still running, so an
/// interrupting transition starts from where things got to. Transitions
/// starting together share the samples. One at time zero has no before,
/// and applies at once.
fn plan<M: Model2d>(compiled: &mut CompiledScene<M>) {
    let transitions: Vec<(Duration, TransitionStart)> = compiled
        .events::<TransitionStart>()
        .map(|event| (event.start, event.payload.clone()))
        .collect();
    let mut old = Vec::new();
    for group in transitions.chunk_by(|a, b| a.0 == b.0) {
        let Some(just_before) =
            group[0].0.checked_sub(Duration::from_nanos(1))
        else {
            continue;
        };
        let nodes = || {
            group.iter().flat_map(|(_, transition)| {
                transition.nodes.iter().zip(transition.records.iter())
            })
        };
        let canvas = sampled(compiled, just_before);
        old.clear();
        old.extend(nodes().map(|(&node, _)| drawn_box(canvas, node)));
        // The new sizes, for nodes that had none before.
        let canvas = sampled(compiled, group[0].0);
        for ((&node, record), old) in nodes().zip(&old) {
            if let Some(old) = old {
                let new = drawn_box(canvas, node);
                // Each record is filled once: a scene compiles once.
                let _ = record.set(old.held(new.as_ref()));
            }
        }
    }
}

/// The canvas sampled at `time` and laid out, as painting would.
fn sampled<M: Model2d>(
    compiled: &mut CompiledScene<M>,
    time: Duration,
) -> &scenery_2d::World {
    compiled.sample(time);
    let canvas = compiled.model_mut().canvas_mut();
    canvas.update();
    canvas
}

/// Where a node is drawn relative to its parent's origin, and at what
/// size if layout sizes it.
#[derive(Clone, Copy)]
struct DrawnBox {
    offset: Vec2,
    size: Option<Vec2>,
}

impl DrawnBox {
    /// A shift holding a node in this box; at `new`'s size if this one
    /// had none (a node that wasn't laid out before).
    fn held(&self, new: Option<&Self>) -> LayoutShift {
        LayoutShift {
            offset: self.offset,
            size: self
                .size
                .or(new.and_then(|new| new.size))
                .unwrap_or(Vec2::ZERO),
            progress: 0.0,
        }
    }
}

/// `None` for a node that isn't shown, such as one about to enter: it
/// has no box to move from.
fn drawn_box(
    canvas: &scenery_2d::World,
    node: NodeId,
) -> Option<DrawnBox> {
    let mut at = Some(node);
    while let Some(node) = at {
        if canvas.active(node) != Some(&true) {
            return None;
        }
        at = canvas.parent(node);
    }
    let offset = canvas.layout_offset(node)?;
    let shift = canvas.layout_shift(node)?;
    let size = canvas
        .laid_out_size(node)
        .map(|size| shift.size(size).to_vec2());
    Some(DrawnBox { offset, size })
}

/// The interpolation marker for shifts, which the orphan rule requires.
enum ShiftInterp {}

impl Interpolation<ShiftInterp> for LayoutShift {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let t = f64::from(t);
        LayoutShift {
            offset: a.offset.lerp(b.offset, t),
            size: a.size.lerp(b.size, t),
            progress: a.progress + (b.progress - a.progress) * t,
        }
    }
}

/// A node's shift; zero for a node outside layouts.
impl<M: Model2d> WorldObject<NodeId, M> for LayoutShift {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().layout_shift(id)
    }

    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().layout_shift_mut(id)
    }
}

/// The order of a node's children; set by structural steps.
impl<M: Model2d> WorldObject<NodeId, M> for ChildOrder {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().child_order(id)
    }

    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().child_order_mut(id)
    }
}

/// The shift and child order, as transitions animate them; not offered
/// to authors.
mod fields {
    use super::{ChildOrder, LayoutShift};
    crate::canvas::node::markers!(LayoutShift;
        shift: LayoutShift => new(LayoutShift);
    );
    crate::canvas::node::markers!(ChildOrder;
        order: ChildOrder => discrete(ChildOrder);
    );
}
use fields::{order, shift};
