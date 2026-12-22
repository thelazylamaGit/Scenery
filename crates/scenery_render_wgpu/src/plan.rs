//! [`Plan`]: how a display list is split between the shape pipeline and
//! Vello, and in what order.

use std::ops::Range;

use kurbo::Rect;
use scenery_render::{DisplayList, Item, Mask};

use crate::bounds::screen_bounds;
use crate::clips::{Clips, UNCLIPPED};
use crate::gradients::Gradients;
use crate::instance::Instance;
use crate::layers::{Layers, Pipeline};
use crate::shadows::Shadows;
#[cfg(feature = "text-atlas")]
use crate::text::Text;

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
    /// A range of the staged instances: one, or a glyph run's.
    Instances { start: u32, len: u32 },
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
    /// The shadow instances' records.
    shadows: Shadows,
    /// The screen boxes of a mask's items, while checking them for
    /// overlaps.
    masked: Vec<Rect>,
    /// The glyph atlas, which glyph runs asking for it are drawn from.
    #[cfg(feature = "text-atlas")]
    text: Text,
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
        self.shadows.reset();
        #[cfg(feature = "text-atlas")]
        self.text.begin_frame();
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
                    // Only a mask the shader could draw is worth looking
                    // ahead for.
                    let per_item = mask.is_clip()
                        || self.clips.current().1.entry.is_none()
                        || !faded_overlap(
                            list,
                            position,
                            mask,
                            transform,
                            &mut self.masked,
                        );
                    self.clips.push_mask(
                        index(position),
                        transform,
                        mask,
                        per_item,
                    );
                    continue;
                }
                Item::PopClip | Item::PopMask => {
                    self.clips.pop();
                    continue;
                }
                Item::Section => {
                    // Not in a mask Vello draws as one group: split
                    // between runs, it would fade each part on its own.
                    if self.clips.current().1.entry.is_some() {
                        self.layers.split();
                    }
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
            let staged = entry.and_then(|entry| {
                let start = self.staged.len();
                self.stage(&item).then(|| {
                    for instance in &mut self.staged[start..] {
                        *instance = instance.clipped(entry);
                    }
                    (index(start), index(self.staged.len() - start))
                })
            });
            let slot = match staged {
                // A run of spaces: drawn, with nothing to draw.
                Some((_, 0)) => continue,
                Some((start, len)) => Slot::Instances { start, len },
                None => Slot::Vector(VectorItem {
                    position: index(position),
                    clip,
                }),
            };
            let pipeline = match slot {
                Slot::Instances { .. } => Pipeline::Shapes,
                Slot::Vector(_) => Pipeline::Vello,
            };
            let layer = self.layers.place(visible, pipeline);
            self.placed.push(Placed { layer, slot });
        }
        #[cfg(feature = "text-atlas")]
        self.text.end_frame();
        self.group_by_layer();
    }

    /// Stages `item` as instances of the shape pipeline and returns
    /// `true`, or returns `false`, staging nothing, if it goes to Vello.
    fn stage(&mut self, item: &Item<'_>) -> bool {
        #[cfg(feature = "text-atlas")]
        if let Item::Glyphs { run, glyphs } = item {
            return self.text.stage(run, glyphs, &mut self.staged);
        }
        let instance = Instance::of(
            item,
            &mut self.gradients,
            &mut self.shadows,
        );
        if let Some(instance) = instance {
            self.staged.push(instance);
        }
        instance.is_some()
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
        // Whether the instances were staged in layer order already, as
        // they are when shapes don't interleave with Vello content: then
        // the staged buffer is the result, with nothing to fill or copy.
        let mut in_order = true;
        let mut instance_layer = 0;
        for placed in &self.placed {
            let (kind, count) = match placed.slot {
                Slot::Instances { len, .. } => {
                    in_order &= placed.layer >= instance_layer;
                    instance_layer = placed.layer;
                    (0, len)
                }
                Slot::Vector(_) => (1, 1),
            };
            self.per_layer[placed.layer as usize][kind] += count;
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
        if in_order {
            // `staged` is cleared before the next frame fills it.
            std::mem::swap(&mut self.instances, &mut self.staged);
        } else {
            self.instances
                .resize(instances as usize, Instance::default());
        }
        self.vector_items
            .resize(vectors as usize, VectorItem::default());
        for placed in &self.placed {
            let next = &mut self.per_layer[placed.layer as usize];
            match placed.slot {
                Slot::Instances { .. } if in_order => {}
                Slot::Instances { start, len } => {
                    let (to, from) =
                        (next[0] as usize, start as usize);
                    let len = len as usize;
                    self.instances[to..to + len].copy_from_slice(
                        &self.staged[from..from + len],
                    );
                    next[0] += len as u32;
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

    /// The records of the plan's shadow instances.
    pub fn shadows(&self) -> &Shadows {
        &self.shadows
    }

    /// The clip chains the plan's items refer to.
    pub fn clips(&self) -> &Clips {
        &self.clips
    }

    /// The glyph atlas and what it drew this frame.
    #[cfg(feature = "text-atlas")]
    pub fn text(&self) -> &Text {
        &self.text
    }

    /// The glyph atlas, to write and clear its uploads.
    #[cfg(feature = "text-atlas")]
    pub fn text_mut(&mut self) -> &mut Text {
        &mut self.text
    }
}

/// Whether any two of the items under the mask pushed at `start` overlap
/// where it fades them, so that masking each on its own would show the
/// lower through the upper. Their screen boxes stand for them,
/// conservatively; `boxes` is scratch space.
fn faded_overlap(
    list: &DisplayList,
    start: usize,
    mask: &Mask,
    transform: kurbo::Affine,
    boxes: &mut Vec<Rect>,
) -> bool {
    boxes.clear();
    let mut depth = 0_u32;
    for item in list.items_in(start + 1..list.len()) {
        match item {
            Item::PushClip { .. } | Item::PushMask { .. } => {
                depth += 1
            }
            Item::PopClip | Item::PopMask => {
                let Some(outer) = depth.checked_sub(1) else {
                    break;
                };
                depth = outer;
            }
            Item::Section => {}
            _ => {
                boxes.push(screen_bounds(&item).unwrap_or(Rect::new(
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                    f64::INFINITY,
                    f64::INFINITY,
                )))
            }
        }
    }
    if boxes.len() < 2 {
        return false;
    }
    // Where the mask leaves items unchanged, in its own space: inside its
    // edge, short of the soft band and round corners; for an inverted
    // mask, outside its bounds. A faded mask changes them everywhere.
    let to_mask = transform.inverse();
    let edge = mask.edge();
    let bounds = mask.bounds();
    let radii = edge.radii();
    let inset = radii
        .top_left
        .max(radii.top_right)
        .max(radii.bottom_right)
        .max(radii.bottom_left);
    let core = Rect::new(
        2.0 * edge.rect().x0 - bounds.x0 + inset,
        2.0 * edge.rect().y0 - bounds.y0 + inset,
        2.0 * edge.rect().x1 - bounds.x1 - inset,
        2.0 * edge.rect().y1 - bounds.y1 - inset,
    );
    let unchanged = |overlap: Rect| {
        if mask.opacity < 1.0 || !to_mask.is_finite() {
            return false;
        }
        let local = to_mask.transform_rect_bbox(overlap);
        if mask.inverted {
            let shared = local.intersect(bounds);
            shared.width() <= 0.0 || shared.height() <= 0.0
        } else {
            core.contains_rect(local)
        }
    };
    // Sweep along x: each box meets only those starting before it ends.
    boxes.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            if b.x0 >= a.x1 {
                break;
            }
            let overlap = a.intersect(*b);
            if overlap.width() > 0.0
                && overlap.height() > 0.0
                && !unchanged(overlap)
            {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kurbo::{Affine, BezPath, Circle, Line, Point, Stroke};
    use peniko::{Blob, Color, FontData};
    use scenery_render::test_util::{Glyphs, frame};
    use scenery_render::{
        ClipShape, Mask, Paint, RoundedBox, Sink, StrokePaint,
    };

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
    fn a_section_has_runs_of_its_own() {
        let style = Stroke::new(1.0).with_dashes(0.0, [2.0, 2.0]);
        let mut list = DisplayList::new();
        // With nothing before it, it adds no layer.
        list.section();
        let dashes = |list: &mut DisplayList, x| {
            let (t, c) = circle_at(x, 50.0);
            list.circle(t, c, dashed(&style));
        };
        dashes(&mut list, 50.0);
        dashes(&mut list, 100.0);
        list.section();
        list.section();
        // Far from both, so it would have joined their run.
        dashes(&mut list, 300.0);
        assert_eq!(
            plan(&list).runs(),
            [Run::Vector(0..2), Run::Vector(2..3)]
        );
    }

    #[test]
    fn a_group_faded_by_vello_is_not_split_by_a_section() {
        let mut list = DisplayList::new();
        let half = Mask::rect(Rect::new(0.0, 0.0, 400.0, 300.0))
            .opacity(0.5);
        list.push_mask(Affine::IDENTITY, half);
        // They overlap, so must fade as one.
        for x in [50.0, 55.0] {
            list.section();
            let (t, c) = circle_at(x, 50.0);
            list.circle(t, c, filled(Color::WHITE));
        }
        list.pop_mask();
        assert_eq!(plan(&list).runs(), [Run::Vector(0..2)]);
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

    /// A backing rectangle and a dot on it, under a mask 100 wide with a
    /// feather of 20 at (100, 100).
    fn masked_pair(list: &mut DisplayList, mask: Mask, dot: f64) {
        let at = Affine::translate((100.0, 100.0));
        list.push_mask(at, mask);
        list.rect(
            at,
            RoundedBox::new(Rect::new(-60.0, -30.0, 60.0, 30.0), 0.0),
            filled(Color::WHITE),
        );
        list.circle(
            at * Affine::translate((dot, 0.0)),
            Circle::new(Point::ZERO, 5.0),
            filled(Color::BLACK),
        );
        list.pop_mask();
    }

    fn window() -> Mask {
        Mask::rect(Rect::new(-50.0, -25.0, 50.0, 25.0)).feather(20.0)
    }

    #[test]
    fn shapes_in_a_mask_stay_instanced_and_carry_it() {
        let mut list = DisplayList::new();
        // The dot overlaps the backing only where the mask is opaque.
        masked_pair(&mut list, window(), 0.0);
        let plan = plan(&list);
        assert_eq!(plan.runs(), [Run::Shapes(0..2)]);
        let entries: Vec<u32> = plan
            .instances()
            .iter()
            .map(|instance| instance.shape >> 16)
            .collect();
        assert_eq!(entries, [1, 1]);
        let entry = plan.clips().table()[1];
        // The box is the mask's bounds, blurred, opaque, not inverted.
        assert_eq!(entry.shape, [60.0, 35.0, 0.0, 1.0]);
        assert_eq!(entry.paint[1..], [0.0, 1.0, 1.0]);
        // Half the error function, which the shader's difference of two
        // doubles: a wide rectangle peaks at one.
        assert!(
            entry.peak.iter().all(|&peak| peak > 0.499),
            "peaks {:?}",
            entry.peak
        );
    }

    #[test]
    fn shapes_overlapping_where_a_mask_fades_go_to_vello() {
        for (mask, dot) in [
            // The dot sits in the soft band.
            (window(), 45.0),
            // A faded mask fades the overlap wherever it is.
            (window().opacity(0.5), 0.0),
        ] {
            let mut list = DisplayList::new();
            masked_pair(&mut list, mask, dot);
            let plan = plan(&list);
            assert_eq!(plan.runs(), [Run::Vector(0..2)], "{mask:?}");
            let item = plan.vector_items(0..1)[0];
            assert_eq!(plan.clips().layers(item.clip), [0]);
        }
    }

    #[test]
    fn a_mask_in_a_turned_clip_goes_to_vello() {
        let mut list = DisplayList::new();
        list.push_clip(
            Affine::rotate(0.2),
            Rect::new(0.0, 0.0, 300.0, 300.0).into(),
        );
        masked_pair(&mut list, window(), 0.0);
        list.pop_clip();
        let plan = plan(&list);
        assert_eq!(plan.runs(), [Run::Vector(0..2)]);
        let item = plan.vector_items(0..1)[0];
        assert_eq!(plan.clips().layers(item.clip), [0, 1]);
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

    /// Atlas text is instances like boxes: in one run with the boxes
    /// around it, each glyph carrying the clip it's drawn in.
    #[cfg(feature = "text-atlas")]
    #[test]
    fn atlas_text_batches_with_shapes_and_carries_its_clip() {
        use scenery_render::{
            Glyph, GlyphMethod, GlyphRun, GlyphStyle,
        };
        let font = FontData::new(
            Blob::new(Arc::new(include_bytes!(
                "../../scenery_text/fonts/FiraSans-Regular.ttf"
            ))),
            0,
        );
        let mut list = DisplayList::new();
        let (t, c) = circle_at(50.0, 50.0);
        list.circle(t, c, filled(Color::WHITE));
        list.push_clip(
            Affine::translate((40.0, 40.0)),
            Rect::new(0.0, 0.0, 30.0, 30.0).into(),
        );
        list.glyphs(
            GlyphRun {
                transform: Affine::translate((45.0, 60.0)),
                font: &font,
                font_size: 14.0,
                normalized_coords: &[],
                style: GlyphStyle::Fill,
                method: GlyphMethod::Atlas,
            },
            (36..40).map(|id| {
                Glyph::new(
                    id,
                    (id - 36) as f32 * 8.0,
                    0.0,
                    Color::BLACK,
                )
            }),
        );
        list.pop_clip();
        list.circle(t, c, filled(Color::BLACK));
        let plan = plan(&list);
        assert_eq!(plan.runs(), [Run::Shapes(0..6)]);
        let entries: Vec<u32> = plan
            .instances()
            .iter()
            .map(|instance| instance.shape >> 16)
            .collect();
        assert_eq!(entries, [0, 1, 1, 1, 1, 0]);
        assert_eq!(plan.text().glyphs(), 4);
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
        // Shadows' records are numbered as the plan numbers them: in paint
        // order, visible ones only.
        let mut shadows = Shadows::default();
        for item in 0..list.len() {
            if screen_bounds(&list.get(item).expect("in the list"))
                .is_some_and(|bounds| {
                    let visible = bounds
                        .intersect(Rect::new(0.0, 0.0, 400.0, 300.0));
                    visible.width() > 0.0 && visible.height() > 0.0
                })
                && let Some(instance) = Instance::of(
                    &list.get(item).expect("in the list"),
                    &mut Gradients::default(),
                    &mut shadows,
                )
            {
                instance_owner.push((item, instance));
            }
        }
        for (run_index, run) in plan.runs().iter().enumerate() {
            match run {
                Run::Shapes(range) => {
                    for at in range.clone() {
                        let instance = plan.instances()[at as usize];
                        // Planned instances carry their clip entry in the
                        // shape word's high half.
                        let unclipped = Instance {
                            shape: instance.shape & 0xffff,
                            ..instance
                        };
                        let owner = instance_owner
                            .iter()
                            .position(|(_, candidate)| {
                                *candidate == unclipped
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
