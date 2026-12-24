//! [`Gradients`]: the frame's gradient fills, as tables the shape shader
//! reads.
//!
//! Each gradient-filled instance has a record: the map from its box's
//! space into the gradient's, the gradient's geometry, and its stops in a
//! second table. The shader finds each pixel's place along the gradient and
//! interpolates the stops, as zgui does, so there is no ramp texture to
//! bake or cache. A record of several filling one shape names the one under
//! it, and the shader blends down them before the shape cuts them. Stops interpolate in sRGB, as Vello 0.11 interpolates
//! them whatever the gradient's colour space.

use bytemuck::{Pod, Zeroable};
use kurbo::Affine;
use peniko::color::{ColorSpaceTag, Srgb};
use peniko::{
    Extend, Gradient, GradientKind, InterpolationAlphaSpace,
};
use scenery_render::PlacedGradient;

/// One gradient fill, as the shader reads it.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct Record {
    /// The map from the box's space into the gradient's, as kurbo's
    /// coefficients `[a, b, c, d, e, f]`, padded to two `vec4`s.
    pub to_gradient: [f32; 8],
    /// Linear: start then end. Radial: centre, then the start and end
    /// radii. Sweep: centre, then the start and end angles in radians.
    pub geometry: [f32; 4],
    /// The kind in the low byte, the extend mode in the next and 1 in the
    /// third for interpolating straight colours; the first stop; how many
    /// there are; and one more than the index of the record under this
    /// one, or zero.
    pub info: [u32; 4],
}

/// One stop: its straight (not premultiplied) sRGB colour and its offset.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct Stop {
    pub color: [f32; 4],
    /// The offset, padded to a `vec4`.
    pub offset: [f32; 4],
}

/// Shader values for a gradient's kind.
const LINEAR: u32 = 0;
const RADIAL: u32 = 1;
const SWEEP: u32 = 2;

/// The frame's gradient records and stops. Rebuilt every frame; it keeps
/// its allocations.
#[derive(Debug, Default)]
pub(crate) struct Gradients {
    records: Vec<Record>,
    stops: Vec<Stop>,
}

impl Gradients {
    pub fn reset(&mut self) {
        self.records.clear();
        self.stops.clear();
    }

    /// Adds `gradient` filling a box whose space `to_box` maps the
    /// gradient's into, returning its record's index; or `None` if the
    /// shader can't draw it, so the shape goes to Vello: a radial gradient
    /// between two centres, or one with no length or no stops.
    pub fn push(
        &mut self,
        gradient: &Gradient,
        to_box: Affine,
    ) -> Option<u32> {
        let (kind, geometry) = geometry(&gradient.kind)?;
        if gradient.stops.is_empty() {
            return None;
        }
        let to_gradient = to_box.inverse();
        if !to_gradient.is_finite() {
            return None;
        }
        let [a, b, c, d, e, f] =
            to_gradient.as_coeffs().map(|v| v as f32);
        let extend = match gradient.extend {
            Extend::Pad => 0,
            Extend::Repeat => 1,
            Extend::Reflect => 2,
        };
        let straight = match gradient.interpolation_alpha_space {
            InterpolationAlphaSpace::Premultiplied => 0,
            InterpolationAlphaSpace::Unpremultiplied => 1,
        };
        let start = index(self.stops.len());
        self.stops.extend(gradient.stops.iter().map(|stop| {
            let color = stop.color;
            // As nearly every one is: the conversion does work even then.
            let color = if color.cs == ColorSpaceTag::Srgb {
                color.components
            } else {
                color.to_alpha_color::<Srgb>().components
            };
            Stop {
                color,
                offset: [stop.offset, 0.0, 0.0, 0.0],
            }
        }));
        self.records.push(Record {
            to_gradient: [a, b, c, d, e, f, 0.0, 0.0],
            geometry,
            info: [
                kind | extend << 8 | straight << 16,
                start,
                index(gradient.stops.len()),
                0,
            ],
        });
        Some(index(self.records.len() - 1))
    }

    /// Adds `gradients`, the first on top, filling a shape whose space
    /// `to_box` maps into its box's. Returns the first one's record, or
    /// `None`, adding nothing, if there are none or the shader can't draw
    /// one of them.
    #[inline(never)]
    pub fn push_all(
        &mut self,
        gradients: &[PlacedGradient],
        to_box: Affine,
    ) -> Option<u32> {
        let (records, stops) = (self.records.len(), self.stops.len());
        let mut top = None;
        for placed in gradients.iter().rev() {
            let to_box = to_box * placed.transform;
            let Some(record) = self.push(&placed.gradient, to_box)
            else {
                self.records.truncate(records);
                self.stops.truncate(stops);
                return None;
            };
            // Over the one just added.
            self.records[record as usize].info[3] =
                top.map_or(0, |under: u32| under + 1);
            top = Some(record);
        }
        top
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }
}

/// The shader's kind and geometry for `kind`, or `None` if it can't draw
/// it.
fn geometry(kind: &GradientKind) -> Option<(u32, [f32; 4])> {
    let f = |v: f64| v as f32;
    match *kind {
        GradientKind::Linear(line) if line.start != line.end => {
            Some((
                LINEAR,
                [
                    f(line.start.x),
                    f(line.start.y),
                    f(line.end.x),
                    f(line.end.y),
                ],
            ))
        }
        GradientKind::Radial(radial)
            if radial.start_center == radial.end_center
                && radial.start_radius != radial.end_radius =>
        {
            let centre = radial.start_center;
            Some((
                RADIAL,
                [
                    f(centre.x),
                    f(centre.y),
                    radial.start_radius,
                    radial.end_radius,
                ],
            ))
        }
        GradientKind::Sweep(sweep)
            if sweep.start_angle != sweep.end_angle =>
        {
            Some((
                SWEEP,
                [
                    f(sweep.center.x),
                    f(sweep.center.y),
                    sweep.start_angle,
                    sweep.end_angle,
                ],
            ))
        }
        _ => None,
    }
}

fn index(len: usize) -> u32 {
    u32::try_from(len)
        .expect("a frame holds under 2^32 gradient stops")
}
