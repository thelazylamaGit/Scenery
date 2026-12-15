//! Layout transitions: a change of a whole layout, animated by moving
//! each node from its old box to its new one (FLIP), as in
//! `docs/layout.md`.
//!
//! Lowering switches the layout at the step's start and gives every node
//! the change can move a shift change with the step's timing. Neither the
//! old boxes nor the new ones are known then: they depend on every
//! sibling's values at the step's start. So each shift change reads its
//! start from a record, which [`plan`] fills after baking by sampling the
//! scene just before and at each transition's start.

use std::convert::Infallible;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use kurbo::Vec2;
use motiongfx::prelude::*;
use scenery_2d::{Layout, LayoutShift, NodeId};

use super::Model2d;
use crate::animation::Change;
use crate::{
    AnimationError, AnimationErrorKind, CompileContext,
    CompiledScene, Field, Step, Timing, World, WorldObject,
    lower_prepared_change,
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
        // A return would switch the layout back while replaying this
        // transition's shifts, which belong to the other direction.
        if context.returns.is_some() {
            context.report(AnimationError {
                location: timing.location(),
                kind: AnimationErrorKind::Target(Arc::new(NoReturn)),
            });
            return TrackFragment::silent(Duration::ZERO);
        }
        let layout =
            super::layout::fields::layout::Marker::property(self.id);
        let switch =
            self.change.lower(context, layout, &timing.instant());
        let nodes: Arc<[NodeId]> =
            moved_by(context.model().canvas(), self.id).into();
        let records: Arc<[OnceLock<LayoutShift>]> =
            nodes.iter().map(|_| OnceLock::new()).collect();
        let mut parts = Vec::with_capacity(nodes.len() + 2);
        parts.push(switch);
        for (index, &node) in nodes.iter().enumerate() {
            let records = records.clone();
            parts.push(lower_prepared_change(
                context,
                shift::Marker::property(node),
                |_: &LayoutShift| LayoutShift::ZERO,
                move |_: &LayoutShift, _: &LayoutShift| {
                    let records = records.clone();
                    Ok::<_, Infallible>(move |progress: f32| {
                        records[index].get().map_or(
                            LayoutShift::ZERO,
                            |shift| {
                                scaled(
                                    *shift,
                                    1.0 - f64::from(progress),
                                )
                            },
                        )
                    })
                },
                timing,
            ));
        }
        let cue = context.register_event(
            Arc::new(Moves { nodes, records }),
            Duration::ZERO,
        );
        parts.push(TrackFragment::cue(cue));
        let planned = &mut context.cache::<Planned>().0;
        if !std::mem::replace(planned, true) {
            context.plans.push(Box::new(plan::<M>));
        }
        parts.ord_all()
    }
}

/// `.back()` around a layout transition, which isn't supported yet.
#[derive(Debug)]
struct NoReturn;

impl std::fmt::Display for NoReturn {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(
            "a layout transition can't be returned with .back() yet; \
             animate back to the old layout with .to(..)",
        )
    }
}

impl std::error::Error for NoReturn {}

/// Whether this compile registered [`plan`] yet.
#[derive(Default)]
struct Planned(bool);

/// The nodes one transition moves, and each one's shift at the
/// transition's start, filled by [`plan`].
#[derive(Clone)]
struct Moves {
    nodes: Arc<[NodeId]>,
    records: Arc<[OnceLock<LayoutShift>]>,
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

/// Fills each transition's records, in time order: its nodes' drawn
/// boxes just before its start (including shifts still running, so an
/// interrupted transition starts from where it got to) minus their new
/// ones. Transitions starting together share the two samples. One at
/// time zero has no before, and applies at once.
fn plan<M: Model2d>(compiled: &mut CompiledScene<M>) {
    let transitions: Vec<(Duration, Moves)> = compiled
        .events::<Moves>()
        .map(|event| (event.start, event.payload.clone()))
        .collect();
    let mut before = Vec::new();
    for group in transitions.chunk_by(|a, b| a.0 == b.0) {
        let start = group[0].0;
        let Some(just_before) =
            start.checked_sub(Duration::from_nanos(1))
        else {
            continue;
        };
        let boxes =
            |compiled: &mut CompiledScene<M>,
             time: Duration,
             out: &mut Vec<Option<DrawnBox>>| {
                compiled.sample(time);
                let canvas = compiled.model_mut().canvas_mut();
                canvas.update();
                out.clear();
                out.extend(group.iter().flat_map(|(_, moves)| {
                    moves
                        .nodes
                        .iter()
                        .map(|&node| drawn_box(canvas, node))
                }));
            };
        boxes(compiled, just_before, &mut before);
        let mut after = Vec::new();
        boxes(compiled, start, &mut after);
        let records =
            group.iter().flat_map(|(_, moves)| moves.records.iter());
        for ((record, old), new) in records.zip(&before).zip(&after) {
            let shift = match (old, new) {
                (Some(old), Some(new)) => old.minus(new),
                _ => LayoutShift::ZERO,
            };
            // Each record is filled once: a scene compiles once.
            let _ = record.set(shift);
        }
    }
}

/// Where a node is drawn relative to its parent's origin, and at what
/// size if layout sizes it.
#[derive(Clone, Copy)]
struct DrawnBox {
    offset: Vec2,
    size: Option<Vec2>,
}

impl DrawnBox {
    /// The shift that draws a node in `new` where `self` is.
    fn minus(&self, new: &Self) -> LayoutShift {
        LayoutShift {
            offset: self.offset - new.offset,
            size: match (self.size, new.size) {
                (Some(old), Some(new)) => old - new,
                _ => Vec2::ZERO,
            },
        }
    }
}

fn drawn_box(
    canvas: &scenery_2d::World,
    node: NodeId,
) -> Option<DrawnBox> {
    let offset = canvas.layout_offset(node)?;
    let shift = canvas.layout_shift(node)?;
    let size = canvas
        .laid_out_size(node)
        .map(|size| size.to_vec2() + shift.size);
    Some(DrawnBox { offset, size })
}

/// `shift` scaled by `t`.
fn scaled(shift: LayoutShift, t: f64) -> LayoutShift {
    LayoutShift {
        offset: shift.offset * t,
        size: shift.size * t,
    }
}

/// The interpolation marker for shifts, which the orphan rule requires.
enum ShiftInterp {}

impl Interpolation<ShiftInterp> for LayoutShift {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let t = f64::from(t);
        LayoutShift {
            offset: a.offset.lerp(b.offset, t),
            size: a.size.lerp(b.size, t),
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

/// The shift, as transitions animate it; not offered to authors.
mod fields {
    use super::LayoutShift;
    crate::canvas::node::markers!(LayoutShift;
        shift: LayoutShift => new(LayoutShift);
    );
}
use fields::shift;
