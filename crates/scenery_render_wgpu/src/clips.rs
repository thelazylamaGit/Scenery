//! [`Clips`]: the frame's clip chains, as the planner meets them.
//!
//! A display list clips with push and pop markers around a stretch of
//! items, but layering reorders items, so each item instead carries the
//! chain of clips open around it. The shape pipeline clips to an entry in
//! a table: a screen rectangle, which every clip aligned with the screen
//! narrows, and at most one box at any angle, with a radius per corner,
//! which may be a mask's: softened by its blurred rectangle, inverted and
//! faded. Any other chain (a path clip, or a second turned box or mask)
//! can only be drawn by Vello, so its items go to Vello, which pushes the
//! chain's clips and masks around them.
//!
//! The shader masks each shape on its own, not the group, which looks the
//! same unless items overlap where the mask fades them; the plan sends
//! such a mask to Vello's layers (`plan::faded_overlap`).

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use kurbo::{Affine, Rect, Shape as _, Vec2};
use scenery_render::{ClipShape, Mask, RoundedBox, SoftEdge};

/// A chain no clip is open in: chain 0, table entry 0.
pub(crate) const UNCLIPPED: u32 = 0;

/// Everything open around an item.
#[derive(Debug, Clone)]
pub(crate) struct Chain {
    /// The screen box nothing in the chain draws outside: exact when
    /// [`Chain::exact`], a bounding box otherwise.
    pub bounds: Rect,
    /// Its entry in the shape pipeline's clip table, if the shader can
    /// clip to it.
    pub entry: Option<u16>,
    /// Whether the chain is exactly its bounds: only clips to rectangles
    /// aligned with the screen.
    pub exact: bool,
    /// The positions of its clips in the display list, outermost first: a
    /// range of [`Clips::layers`].
    layers: Range<u32>,
    /// The chain this one was opened in.
    parent: u32,
}

/// One entry of the shape pipeline's clip table, as the shader reads it.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct Entry {
    /// A screen rectangle `[x0, y0, x1, y1]` in pixels.
    pub rect: [f32; 4],
    /// The map from pixels into the box's space, centred on the box, as
    /// kurbo's coefficients `[a, b, c, d, e, f]`, padded to two `vec4`s.
    pub to_box: [f32; 8],
    /// The box's half width and height, unused, then 1 if there is a box.
    pub shape: [f32; 4],
    /// The box's corner radii, fitted: top left, top right, bottom right,
    /// bottom left (y down).
    pub radii: [f32; 4],
    /// A mask's blurred rectangle, centred on the box, in its own space:
    /// its half size, then unused (see [`soft_edge`]).
    pub blur: [f32; 4],
    /// Each corner's reach into the blurred rectangle, in the radii's
    /// order.
    pub reach: [f32; 4],
    /// The exponent of each corner's curve.
    pub exponent: [f32; 4],
    /// The blur's peak at each corner.
    pub peak: [f32; 4],
    /// The stretch from the box's space into the blur's along x and y, one
    /// over the blur's standard deviation, and its rectangle's shorter
    /// side.
    pub soft: [f32; 4],
    /// Unused, whether the mask is inverted (1) or not (0), its opacity,
    /// and whether it's blurred (1) or not (0). A clip is `[0, 0, 1, 0]`.
    pub paint: [f32; 4],
}

impl Entry {
    /// Clips nothing: far past any target, but finite, so the shader's
    /// arithmetic stays exact.
    const EVERYWHERE: Self = Self {
        rect: [-1e9, -1e9, 1e9, 1e9],
        to_box: [0.0; 8],
        shape: [0.0; 4],
        radii: [0.0; 4],
        blur: [0.0; 4],
        reach: [0.0; 4],
        exponent: [0.0; 4],
        peak: [0.0; 4],
        soft: [0.0; 4],
        paint: CLIP_PAINT,
    };

    fn has_box(&self) -> bool {
        self.shape[3] != 0.0
    }
}

/// How a box that's only a clip paints: opaque, not inverted, unblurred.
const CLIP_PAINT: [f32; 4] = [0.0, 0.0, 1.0, 0.0];

/// The clip chains of one frame and the shape pipeline's table of them.
/// Rebuilt every frame; it keeps its allocations.
#[derive(Debug)]
pub(crate) struct Clips {
    chains: Vec<Chain>,
    /// Every chain's clips, as display-list positions.
    layers: Vec<u32>,
    table: Vec<Entry>,
    /// The chain items are in now.
    current: u32,
}

impl Default for Clips {
    fn default() -> Self {
        let mut clips = Self {
            chains: Vec::new(),
            layers: Vec::new(),
            table: Vec::new(),
            current: UNCLIPPED,
        };
        clips.reset();
        clips
    }
}

/// Whether `transform` keeps a rectangle a rectangle on screen: no turn
/// other than a quarter turn, and no skew.
fn aligned(transform: Affine) -> bool {
    let [a, b, c, d, ..] = transform.as_coeffs();
    (b == 0.0 && c == 0.0) || (a == 0.0 && d == 0.0)
}

impl Clips {
    /// Forgets every chain but the unclipped one.
    pub fn reset(&mut self) {
        self.chains.clear();
        self.layers.clear();
        self.table.clear();
        self.current = UNCLIPPED;
        let everywhere = Rect::new(
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::INFINITY,
        );
        self.chains.push(Chain {
            bounds: everywhere,
            entry: Some(0),
            exact: true,
            layers: 0..0,
            parent: UNCLIPPED,
        });
        self.table.push(Entry::EVERYWHERE);
    }

    /// Opens the clip at display-list position `position`, to `shape`
    /// drawn through `transform`, inside the current chain.
    pub fn push(
        &mut self,
        position: u32,
        transform: Affine,
        shape: ClipShape<'_>,
    ) {
        let parent = self.current;
        let outer = &self.chains[parent as usize];
        let reach = match shape {
            ClipShape::RoundedBox(rect) => rect.rect(),
            ClipShape::Path(path) => path.bounding_box(),
        };
        let bounds = outer
            .bounds
            .intersect(transform.transform_rect_bbox(reach));
        let screen_rect = match shape {
            ClipShape::RoundedBox(rect)
                if aligned(transform) && rect.is_sharp() =>
            {
                Some(rect.rect())
            }
            _ => None,
        };
        let exact = outer.exact && screen_rect.is_some();
        let entry = outer
            .entry
            .and_then(|entry| {
                let outer = self.table[usize::from(entry)];
                match (screen_rect, shape) {
                    (Some(_), _) => Some(Entry {
                        rect: table_rect(bounds),
                        ..outer
                    }),
                    (None, ClipShape::RoundedBox(rect))
                        if !outer.has_box() =>
                    {
                        boxed(outer, transform, rect)
                    }
                    _ => None,
                }
            })
            .and_then(|entry| self.add(entry));
        self.open(position, bounds, exact, entry);
    }

    /// Opens the mask at display-list position `position`, drawn through
    /// `transform`, inside the current chain. One that's only a clip is
    /// opened as that clip. The shader draws any other when it can and
    /// `per_item` allows: masking each item on its own looks like masking
    /// them as a group.
    pub fn push_mask(
        &mut self,
        position: u32,
        transform: Affine,
        mask: &Mask,
        per_item: bool,
    ) {
        if mask.is_clip() {
            self.push(
                position,
                transform,
                ClipShape::RoundedBox(mask.edge()),
            );
            return;
        }
        let parent = self.current;
        let outer = &self.chains[parent as usize];
        // An inverted mask shows its content past its bounds.
        let bounds = if mask.inverted {
            outer.bounds
        } else {
            outer.bounds.intersect(
                transform.transform_rect_bbox(mask.bounds()),
            )
        };
        let entry = outer
            .entry
            .map(|entry| self.table[usize::from(entry)])
            .filter(|outer| per_item && !outer.has_box())
            .and_then(|outer| masked(outer, transform, mask))
            .and_then(|entry| self.add(entry));
        self.open(position, bounds, false, entry);
    }

    /// Adds `entry` to the table, returning its index, or `None` if the
    /// table is full.
    fn add(&mut self, entry: Entry) -> Option<u16> {
        let index = u16::try_from(self.table.len()).ok()?;
        self.table.push(entry);
        Some(index)
    }

    /// Opens a chain inside the current one, adding the clip or mask at
    /// display-list position `position`.
    fn open(
        &mut self,
        position: u32,
        bounds: Rect,
        exact: bool,
        entry: Option<u16>,
    ) {
        let parent = self.current;
        let start = self.layers.len();
        let outer = self.chains[parent as usize].layers.clone();
        self.layers.extend_from_within(
            outer.start as usize..outer.end as usize,
        );
        self.layers.push(position);
        self.chains.push(Chain {
            bounds,
            entry,
            exact,
            layers: index(start)..index(self.layers.len()),
            parent,
        });
        self.current = index(self.chains.len() - 1);
    }

    /// Closes the innermost clip or mask. A pop with none open is ignored.
    pub fn pop(&mut self) {
        self.current = self.chains[self.current as usize].parent;
    }

    /// The chain items are in now, and its index.
    pub fn current(&self) -> (u32, &Chain) {
        (self.current, &self.chains[self.current as usize])
    }

    /// The display-list positions of chain `chain`'s clips and masks,
    /// outermost first.
    pub fn layers(&self, chain: u32) -> &[u32] {
        let range = &self.chains[chain as usize].layers;
        &self.layers[range.start as usize..range.end as usize]
    }

    /// The shape pipeline's clip table: never empty, entry 0 clips
    /// nothing.
    pub fn table(&self) -> &[Entry] {
        &self.table
    }
}

/// `outer` narrowed by `rect` drawn through `transform`, or `None` if the
/// transform has no inverse.
fn boxed(
    outer: Entry,
    transform: Affine,
    rect: RoundedBox,
) -> Option<Entry> {
    let shape = rect.rect();
    let centre = shape.center().to_vec2();
    let to_box = Affine::translate(-centre) * transform.inverse();
    if !to_box.is_finite() {
        return None;
    }
    let [a, b, c, d, e, f] = to_box.as_coeffs().map(|v| v as f32);
    let half = Vec2::new(shape.width(), shape.height()) * 0.5;
    let r = rect.radii();
    Some(Entry {
        to_box: [a, b, c, d, e, f, 0.0, 0.0],
        shape: [half.x as f32, half.y as f32, 0.0, 1.0],
        radii: [
            r.top_left,
            r.top_right,
            r.bottom_right,
            r.bottom_left,
        ]
        .map(|r| r as f32),
        paint: CLIP_PAINT,
        ..outer
    })
}

/// `outer` faded by `mask` drawn through `transform`, or `None` if it has
/// no inverse. The box is the mask's bounds, which cut a hard axis, or its
/// rounded edge when nothing is soft.
fn masked(
    outer: Entry,
    transform: Affine,
    mask: &Mask,
) -> Option<Entry> {
    let soft = mask.soft_edge();
    let shape = match soft {
        Some(_) => RoundedBox::sharp(mask.bounds()),
        None => mask.edge(),
    };
    let boxed = boxed(outer, transform, shape)?;
    let opacity = mask.opacity.clamp(0.0, 1.0) as f32;
    let inverted = f32::from(u8::from(mask.inverted));
    let Some(soft) = soft else {
        return Some(Entry {
            paint: [0.0, inverted, opacity, 0.0],
            ..boxed
        });
    };
    let blurred = soft_edge(soft);
    Some(Entry {
        blur: blurred.blur,
        reach: blurred.reach,
        exponent: blurred.exponent,
        peak: blurred.peak,
        soft: blurred.soft,
        paint: [0.0, inverted, opacity, 1.0],
        ..boxed
    })
}

/// The terms of a soft edge that don't depend on the pixel.
#[derive(Debug, Default)]
struct Blurred {
    blur: [f32; 4],
    reach: [f32; 4],
    exponent: [f32; 4],
    peak: [f32; 4],
    soft: [f32; 4],
}

/// The terms of Vello's blurred rounded rectangle that don't depend on
/// the pixel, per corner, for the shader's `soft_edge`, which takes the
/// terms of the corner in the pixel's quarter. Ported from Vello's
/// `fine.wgsl` (Apache-2.0 OR MIT), after
/// <https://raphlinus.github.io/graphics/2020/04/21/blurred-rounded-rects.html>,
/// so the backends draw the same edge, Vello's a quarter at a time
/// ([`SoftEdge::pieces`]).
fn soft_edge(soft: SoftEdge) -> Blurred {
    let (width, height) = (soft.rect.width(), soft.rect.height());
    let std_dev = soft.std_dev.max(1e-5);
    let inverse = 1.0 / std_dev;
    let min_edge = width.min(height);
    let radius_max = 0.5 * min_edge;
    // An empty rectangle covers nothing; Vello's terms would divide by
    // zero. A zero peak draws nothing.
    if radius_max <= 0.0 {
        return Blurred {
            soft: [1.0, 1.0, 0.0, 0.0],
            ..Blurred::default()
        };
    }
    // Pull in the long end, making the shape less eccentric.
    let gauss = |side: f64| (-(0.5 * inverse * side).powi(2)).exp();
    let delta = 1.25 * std_dev * (gauss(width) - gauss(height));
    let (width, height) =
        (width + delta.min(0.0), height - delta.max(0.0));
    let r = soft.radii;
    let corners =
        [r.top_left, r.top_right, r.bottom_right, r.bottom_left];
    let mut blurred = Blurred::default();
    for (i, radius) in corners.into_iter().enumerate() {
        let r0 = radius.hypot(std_dev * 1.15).min(radius_max);
        let r1 = radius.hypot(std_dev * 2.0).min(radius_max);
        blurred.reach[i] = r1 as f32;
        blurred.exponent[i] = (2.0 * r1 / r0) as f32;
        blurred.peak[i] = (0.5
            * erf7(
                inverse * 0.5 * (width.max(height) - 0.5 * radius),
            )) as f32;
    }
    let [a, _, _, d, ..] = soft.transform.as_coeffs();
    blurred.blur =
        [(width * 0.5) as f32, (height * 0.5) as f32, 0.0, 0.0];
    blurred.soft = [
        (1.0 / a) as f32,
        (1.0 / d) as f32,
        inverse as f32,
        min_edge as f32,
    ];
    blurred
}

/// Vello's approximation of the error function.
fn erf7(x: f64) -> f64 {
    let y =
        (x * std::f64::consts::FRAC_2_SQRT_PI).clamp(-100.0, 100.0);
    let yy = y * y;
    let z = y + (0.24295 + (0.03395 + 0.0104 * yy) * yy) * (y * yy);
    z / (1.0 + z * z).sqrt()
}

fn index(len: usize) -> u32 {
    u32::try_from(len).expect("a frame holds under 2^32 clips")
}

/// `rect` as the table stores it.
fn table_rect(rect: Rect) -> [f32; 4] {
    [rect.x0, rect.y0, rect.x1, rect.y1].map(|v| v as f32)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kurbo::BezPath;

    use super::*;

    #[test]
    fn aligned_clips_nest_into_one_rectangle() {
        let mut clips = Clips::default();
        clips.push(
            0,
            Affine::translate((10.0, 0.0)),
            Rect::new(0.0, 0.0, 100.0, 50.0).into(),
        );
        clips.push(
            1,
            Affine::scale(2.0),
            Rect::new(20.0, 10.0, 200.0, 100.0).into(),
        );
        let (inner, chain) = clips.current();
        assert_eq!(chain.bounds, Rect::new(40.0, 20.0, 110.0, 50.0));
        assert!(chain.exact);
        assert_eq!(chain.entry, Some(2));
        assert_eq!(clips.table()[2].rect, [40.0, 20.0, 110.0, 50.0]);
        assert!(!clips.table()[2].has_box());
        assert_eq!(clips.layers(inner), [0, 1]);
        clips.pop();
        clips.pop();
        clips.pop();
        assert_eq!(clips.current().0, UNCLIPPED);
    }

    #[test]
    fn one_turned_or_rounded_box_is_the_shaders() {
        let mut clips = Clips::default();
        let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
        let turned =
            Affine::translate((50.0, 0.0)) * Affine::rotate(0.3);
        clips.push(0, Affine::IDENTITY, outer.into());
        clips.push(
            1,
            turned,
            RoundedBox::new(Rect::new(0.0, 0.0, 40.0, 20.0), 30.0)
                .into(),
        );
        let chain = clips.current().1;
        assert!(!chain.exact);
        let entry = clips.table()[usize::from(chain.entry.unwrap())];
        assert_eq!(entry.rect, [0.0, 0.0, 100.0, 100.0]);
        // Centred, and the radii fitted to the box.
        assert_eq!(entry.shape, [20.0, 10.0, 0.0, 1.0]);
        assert_eq!(entry.radii, [10.0; 4]);
        let [a, b, c, d, e, f, ..] = entry.to_box.map(f64::from);
        let to_box = Affine::new([a, b, c, d, e, f]);
        let centre = turned * kurbo::Point::new(20.0, 10.0);
        assert!((to_box * centre).to_vec2().hypot() < 1e-4);
        // An aligned rectangle inside it narrows the rectangle, keeping
        // the box.
        clips.push(
            2,
            Affine::IDENTITY,
            Rect::new(50.0, 0.0, 80.0, 30.0).into(),
        );
        let inner = clips.table()
            [usize::from(clips.current().1.entry.unwrap())];
        assert_eq!(inner.rect, [50.0, 0.0, 80.0, 30.0]);
        assert_eq!(inner.shape, entry.shape);
        assert_eq!(inner.radii, entry.radii);
        // A second box is Vello's, and so is anything inside it.
        clips.push(3, turned, outer.into());
        assert_eq!(clips.current().1.entry, None);
        assert_eq!(clips.layers(clips.current().0), [0, 1, 2, 3]);
        clips.push(4, Affine::IDENTITY, outer.into());
        assert_eq!(clips.current().1.entry, None);
    }

    #[test]
    fn uneven_corners_are_the_shaders_too() {
        let mut clips = Clips::default();
        clips.push(
            0,
            Affine::rotate(0.2),
            RoundedBox::new(
                Rect::new(0.0, 0.0, 40.0, 20.0),
                (100.0, 100.0, 0.0, 0.0),
            )
            .into(),
        );
        let entry = clips.table()
            [usize::from(clips.current().1.entry.unwrap())];
        assert_eq!(entry.radii, [20.0, 20.0, 0.0, 0.0]);
    }

    #[test]
    fn a_soft_edge_has_terms_per_corner() {
        let mask = Mask::rounded_rect(
            Rect::new(0.0, 0.0, 100.0, 50.0),
            (10.0, 0.0, 20.0, 0.0),
        )
        .feather(8.0);
        let blurred = soft_edge(mask.soft_edge().unwrap());
        // A rounder corner reaches further, with a gentler curve.
        assert!(blurred.reach[2] > blurred.reach[0]);
        assert!(blurred.reach[0] > blurred.reach[1]);
        assert_eq!(blurred.reach[1], blurred.reach[3]);
        assert_eq!(blurred.blur[..2], [50.0, 25.0]);
    }

    #[test]
    fn a_path_clip_is_vellos() {
        let mut clips = Clips::default();
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((10.0, 0.0));
        path.line_to((0.0, 10.0));
        path.close_path();
        let path = Arc::new(path);
        clips.push(0, Affine::IDENTITY, ClipShape::Path(&path));
        let chain = clips.current().1;
        assert_eq!(chain.entry, None);
        assert_eq!(chain.bounds, Rect::new(0.0, 0.0, 10.0, 10.0));
    }
}
