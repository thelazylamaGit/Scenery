//! [`Plan`]: how a display list is split between the shape pipeline and
//! Vello, and in what order.

use std::ops::Range;

use kurbo::Rect;
use scenery_render::{DisplayList, Item};

use crate::bounds::screen_bounds;
use crate::clips::{Clips, UNCLIPPED};
use crate::gradients::Gradients;
use crate::instance::Instance;
use crate::layers::{Layers, Pipeline};

/// A stretch of the frame drawn one way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Run {
    /// Drawn by the shape pipeline in one instanced draw: a range of
    /// [`Plan::instances`].
    Shapes(Range<u32>),
    /// Drawn by Vello: a range of [`Plan::vector_items`].
    Vector(Range<u32>),
}

/// An item Vello draws: where it is in the display list, and the clip
/// chain open around it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct VectorItem {
    pub position: u32,
    pub clip: u32,
}

/// Where a drawable item went, in paint order, before grouping by layer.
#[derive(Debug, Clone, Copy)]
struct Placed {
    layer: u32,
    slot: Slot,
}

#[derive(Debug, Clone, Copy)]
enum Slot {
    /// An index into the staged instances.
    Instance(u32),
    /// An item of the display list.
    Vector(VectorItem),
}

/// A display list split into runs: each layer's Vello content, then its
/// shapes, layer after layer. Items that don't reach the frame are left
/// out. Rebuilt every frame; it keeps its allocations.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// The shape runs' instances, grouped by layer, in paint order within.
    instances: Vec<Instance>,
    /// The Vello runs' items, grouped by layer, in paint order within.
    vector_items: Vec<VectorItem>,
    runs: Vec<Run>,
    layers: Layers,
    placed: Vec<Placed>,
    staged: Vec<Instance>,
    /// Per layer, how many instances and Vello items it has.
    per_layer: Vec<[u32; 2]>,
    /// The clip chains items are drawn in. Layers reorder items, so each
    /// carries its chain rather than relying on the markers around it.
    clips: Clips,
    /// The instances' gradient fills.
    gradients: Gradients,
}

fn index(len: usize) -> u32 {
    u32::try_from(len).expect("a frame holds under 2^32 items")
}

impl Plan {
    /// Plans `list` for a frame `width` × `height` pixels: each item the
    /// shape pipeline can draw exactly becomes an instance, the rest goes to
    /// Vello, and both are placed in layers by what they overlap.
    pub fn rebuild(
        &mut self,
        list: &DisplayList,
        width: u32,
        height: u32,
    ) {
        self.instances.clear();
        self.vector_items.clear();
        self.runs.clear();
        self.placed.clear();
        self.staged.clear();
        self.layers.reset(width, height);
        self.clips.reset();
        self.gradients.reset();
        let frame = Rect::new(0.0, 0.0, width.into(), height.into());

        for (position, item) in list.items().enumerate() {
            match item {
                Item::PushClip { transform, shape } => {
                    self.clips.push(
                        index(position),
                        transform,
                        shape,
                    );
                    continue;
                }
                Item::PushMask { transform, mask } => {
                    self.clips.push_mask(
                        index(position),
                        transform,
                        mask,
                    );
                    continue;
                }
                Item::PopClip | Item::PopMask => {
                    self.clips.pop();
                    continue;
                }
                _ => {}
            }
            let (mut clip, chain) = self.clips.current();
            let mut entry = chain.entry;
            let bounds = screen_bounds(&item);
            // Unbounded items cover the whole frame, conservatively.
            let visible = bounds
                .unwrap_or(frame)
                .intersect(frame)
                .intersect(chain.bounds);
            if visible.width() <= 0.0 || visible.height() <= 0.0 {
                continue;
            }
            // An exact chain clips nothing from an item wholly inside its
            // bounds: for Vello, fewer layers.
            if chain.exact
                && bounds
                    .is_some_and(|b| b.intersect(chain.bounds) == b)
            {
                (clip, entry) = (UNCLIPPED, Some(0));
            }
            // A chain only Vello can clip takes its items to Vello.
            let instance = entry.and_then(|entry| {
                Instance::of(&item, &mut self.gradients)
                    .map(|shape| shape.clipped(entry))
            });
            let pipeline = match instance {
                Some(_) => Pipeline::Shapes,
                None => Pipeline::Vello,
            };
            let layer = self.layers.place(visible, pipeline);
            let slot = match instance {
                Some(instance) => {
                    self.staged.push(instance);
                    Slot::Instance(index(self.staged.len() - 1))
                }
                None => Slot::Vector(VectorItem {
                    position: index(position),
                    clip,
                }),
            };
            self.placed.push(Placed { layer, slot });
        }
        self.group_by_layer();
    }

    /// Orders the placed items by layer, keeping paint order within each,
    /// and emits each layer's Vello run and then its shape run.
    fn group_by_layer(&mut self) {
        let layers =
            self.placed.iter().map(|placed| placed.layer).max();
        let Some(last) = layers else {
            return;
        };
        self.per_layer.clear();
        self.per_layer.resize(last as usize + 1, [0; 2]);
        for placed in &self.placed {
            let kind = match placed.slot {
                Slot::Instance(_) => 0,
                Slot::Vector(_) => 1,
            };
            self.per_layer[placed.layer as usize][kind] += 1;
        }
        // Turn counts into each layer's starting offsets, emitting runs.
        let (mut instances, mut vectors) = (0, 0);
        for counts in &mut self.per_layer {
            let [shapes, vello] = *counts;
            if vello > 0 {
                self.runs.push(Run::Vector(vectors..vectors + vello));
            }
            if shapes > 0 {
                self.runs
                    .push(Run::Shapes(instances..instances + shapes));
            }
            *counts = [instances, vectors];
            instances += shapes;
            vectors += vello;
        }
        self.instances
            .resize(instances as usize, Instance::default());
        self.vector_items
            .resize(vectors as usize, VectorItem::default());
        for placed in &self.placed {
            let next = &mut self.per_layer[placed.layer as usize];
            match placed.slot {
                Slot::Instance(staged) => {
                    self.instances[next[0] as usize] =
                        self.staged[staged as usize];
                    next[0] += 1;
                }
                Slot::Vector(item) => {
                    self.vector_items[next[1] as usize] = item;
                    next[1] += 1;
                }
            }
        }
    }

    /// The shape runs' instances.
    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    /// The items a Vello run draws, in order.
    pub fn vector_items(&self, range: Range<u32>) -> &[VectorItem] {
        &self.vector_items[range.start as usize..range.end as usize]
    }

    /// How many items Vello draws, over every run.
    pub fn vector_item_count(&self) -> usize {
        self.vector_items.len()
    }

    /// The runs, in drawing order.
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// The gradient fills the plan's instances refer to.
    pub fn gradients(&self) -> &Gradients {
        &self.gradients
    }

    /// The clip chains the plan's items refer to.
    pub fn clips(&self) -> &Clips {
        &self.clips
    }

    /// How many Vello runs go through the scratch texture: every one after
    /// the first run, which Vello draws straight into the target.
    pub fn scratch_runs(&self) -> usize {
        self.runs
            .iter()
            .skip(1)
            .filter(|run| matches!(run, Run::Vector(_)))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kurbo::{Affine, BezPath, Circle, Line, Point, Stroke};
    use peniko::{Blob, Color, FontData};
    use scenery_render::test_util::{Glyphs, frame};
    use scenery_render::{ClipShape, Paint, Sink, StrokePaint};

    use super::*;

    const SIZE: (u32, u32) = (400, 300);

    fn plan(list: &DisplayList) -> Plan {
        let mut plan = Plan::default();
        plan.rebuild(list, SIZE.0, SIZE.1);
        plan
    }

    fn filled(color: Color) -> Paint<'static> {
        Paint {
            fill: Some(color.into()),
            stroke: None,
        }
    }

    fn dashed(style: &Stroke) -> Paint<'_> {
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style,
                color: Color::WHITE,
            }),
        }
    }

    fn circle_at(x: f64, y: f64) -> (Affine, Circle) {
        (Affine::translate((x, y)), Circle::new(Point::ZERO, 10.0))
    }

    #[test]
    fn vello_content_apart_from_shapes_goes_first_in_one_run() {
        let style = Stroke::new(1.0).with_dashes(0.0, [2.0, 2.0]);
        let mut list = DisplayList::new();
        let (t, c) = circle_at(50.0, 50.0);
        list.circle(t, c, filled(Color::WHITE));
        // Vello content after the shape, but somewhere else.
        let (t, c) = circle_at(300.0, 200.0);
        list.circle(t, c, dashed(&style));
        let (t, c) = circle_at(350.0, 250.0);
        list.circle(t, c, dashed(&style));
        let plan = plan(&list);
        assert_eq!(
            plan.runs(),
            [Run::Vector(0..2), Run::Shapes(0..1)]
        );
        let positions: Vec<u32> = plan
            .vector_items(0..2)
            .iter()
            .map(|item| item.position)
            .collect();
        assert_eq!(positions, [1, 2]);
    }

    #[test]
    fn vello_content_over_a_shape_waits_for_it() {
        let style = Stroke::new(1.0).with_dashes(0.0, [2.0, 2.0]);
        let mut list = DisplayList::new();
        let (t, c) = circle_at(50.0, 50.0);
        list.circle(t, c, filled(Color::WHITE));
        list.circle(t, c, dashed(&style));
        list.circle(t, c, filled(Color::BLACK));
        let plan = plan(&list);
        assert_eq!(
            plan.runs(),
            [Run::Shapes(0..1), Run::Vector(0..1), Run::Shapes(1..2)]
        );
    }

    #[test]
    fn shapes_in_an_aligned_clip_stay_instanced_and_carry_it() {
        let mut list = DisplayList::new();
        let (t, c) = circle_at(50.0, 50.0);
        list.circle(t, c, filled(Color::WHITE));
        list.push_clip(
            Affine::translate((40.0, 40.0)),
            Rect::new(0.0, 0.0, 15.0, 15.0).into(),
        );
        list.circle(t, c, filled(Color::BLACK));
        // Wholly inside the clip: drawn unclipped.
        list.circle(
            Affine::translate((47.0, 47.0)),
            Circle::new(Point::ZERO, 2.0),
            filled(Color::BLACK),
        );
        // Wholly outside the clip: left out.
        let (far, c) = circle_at(200.0, 200.0);
        list.circle(far, c, filled(Color::BLACK));
        list.pop_clip();
        let plan = plan(&list);
        assert_eq!(plan.runs(), [Run::Shapes(0..3)]);
        let entries: Vec<u32> = plan
            .instances()
            .iter()
            .map(|instance| instance.shape >> 16)
            .collect();
        assert_eq!(entries, [0, 1, 0]);
        assert_eq!(
            plan.clips().table()[1].rect,
            [40.0, 40.0, 55.0, 55.0]
        );
    }

    #[test]
    fn shapes_in_a_turned_clip_stay_instanced() {
        let mut list = DisplayList::new();
        let (t, c) = circle_at(50.0, 50.0);
        list.push_clip(
            Affine::rotate(0.2),
            Rect::new(0.0, 0.0, 100.0, 100.0).into(),
        );
        // Inside the turned clip's bounding box but not exactly inside the
        // clip, so it keeps its entry.
        list.circle(t, c, filled(Color::WHITE));
        list.pop_clip();
        let plan = plan(&list);
        assert_eq!(plan.runs(), [Run::Shapes(0..1)]);
        assert_eq!(plan.instances()[0].shape >> 16, 1);
        assert_eq!(plan.clips().table()[1].shape[3], 1.0);
    }

    #[test]
    fn shapes_in_a_path_clip_go_to_vello_with_it() {
        let mut list = DisplayList::new();
        let (t, c) = circle_at(50.0, 50.0);
        let mut triangle = BezPath::new();
        triangle.move_to((0.0, 0.0));
        triangle.line_to((100.0, 0.0));
        triangle.line_to((0.0, 100.0));
        triangle.close_path();
        let triangle = Arc::new(triangle);
        list.push_clip(Affine::IDENTITY, ClipShape::Path(&triangle));
        list.circle(t, c, filled(Color::WHITE));
        list.pop_clip();
        list.circle(t, c, filled(Color::BLACK));
        let plan = plan(&list);
        assert_eq!(
            plan.runs(),
            [Run::Vector(0..1), Run::Shapes(0..1)]
        );
        let [item] = plan.vector_items(0..1) else {
            panic!("one Vello item");
        };
        assert_eq!(item.position, 1);
        assert_eq!(plan.clips().layers(item.clip), [0]);
    }

    #[test]
    fn items_off_the_frame_are_left_out() {
        let mut list = DisplayList::new();
        let (t, c) = circle_at(-500.0, 50.0);
        list.circle(t, c, filled(Color::WHITE));
        let (t, c) = circle_at(50.0, 50.0);
        list.circle(t, c, filled(Color::WHITE));
        let plan = plan(&list);
        assert_eq!(plan.runs(), [Run::Shapes(0..1)]);
    }

    /// Whatever the layout, every visible item is drawn once, and every
    /// item is drawn after each earlier item it overlaps.
    #[test]
    fn keeps_every_overlap_in_paint_order() {
        let font = FontData::new(Blob::new(Arc::new([0u8; 4])), 0);
        let dashes = Stroke::new(2.0).with_dashes(0.0, [3.0, 2.0]);
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move |bound: f64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 10_000) as f64 / 10_000.0 * bound
        };
        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        for _ in 0..200 {
            let (x, y) = (next(400.0), next(300.0));
            match next(3.0) as u32 {
                0 => {
                    let (t, c) = circle_at(x, y);
                    list.circle(t, c, filled(Color::WHITE));
                }
                1 => {
                    let (t, c) = circle_at(x, y);
                    list.circle(t, c, dashed(&dashes));
                }
                _ => list.segment(
                    Affine::IDENTITY,
                    Line::new(
                        (x, y),
                        (x + next(60.0), y + next(60.0)),
                    ),
                    StrokePaint {
                        style: &Stroke::new(3.0),
                        color: Color::WHITE,
                    },
                ),
            }
        }
        let plan = plan(&list);

        // When each paint-order position is drawn: (run, place in run).
        let mut drawn = vec![None; list.len()];
        let mut instance_owner = Vec::new();
        for item in 0..list.len() {
            if let Some(instance) = Instance::of(
                &list.get(item).expect("in the list"),
                &mut Gradients::default(),
            ) && screen_bounds(
                &list.get(item).expect("in the list"),
            )
            .is_some_and(|bounds| {
                let visible = bounds
                    .intersect(Rect::new(0.0, 0.0, 400.0, 300.0));
                visible.width() > 0.0 && visible.height() > 0.0
            }) {
                instance_owner.push((item, instance));
            }
        }
        for (run_index, run) in plan.runs().iter().enumerate() {
            match run {
                Run::Shapes(range) => {
                    for at in range.clone() {
                        let instance = plan.instances()[at as usize];
                        let owner = instance_owner
                            .iter()
                            .position(|(_, candidate)| {
                                *candidate == instance
                            })
                            .expect("every instance has an owner");
                        let (item, _) = instance_owner.remove(owner);
                        drawn[item] = Some((run_index, at));
                    }
                }
                Run::Vector(range) => {
                    for (offset, &item) in plan
                        .vector_items(range.clone())
                        .iter()
                        .enumerate()
                    {
                        drawn[item.position as usize] = Some((
                            run_index,
                            u32::try_from(offset).unwrap(),
                        ));
                    }
                }
            }
        }
        for earlier in 0..list.len() {
            for later in earlier + 1..list.len() {
                let (Some(a), Some(b)) =
                    (drawn[earlier], drawn[later])
                else {
                    continue;
                };
                let bounds = |item| {
                    screen_bounds(
                        &list.get(item).expect("in the list"),
                    )
                };
                let overlap = match (bounds(earlier), bounds(later)) {
                    (Some(a), Some(b)) => {
                        let shared = a.intersect(b);
                        shared.width() > 0.0 && shared.height() > 0.0
                    }
                    _ => true,
                };
                if overlap {
                    assert!(
                        a < b,
                        "item {earlier} overlaps {later} but is drawn after it"
                    );
                }
            }
        }
    }
}
