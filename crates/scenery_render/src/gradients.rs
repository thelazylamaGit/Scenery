//! [`PlacedGradient`]: one of several gradients filling a shape together,
//! and the area to paint them over.

use kurbo::{Affine, Rect};
use peniko::color::{ColorSpaceTag, DynamicColor, Srgb};
use peniko::{Color, Gradient, InterpolationAlphaSpace};

/// A gradient and where it is in the shape it fills: one of the several of
/// a [`Fill::Gradients`](crate::Fill::Gradients).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PlacedGradient {
    /// The gradient, in its own space, opacity included in its stops.
    pub gradient: Gradient,
    /// From the gradient's space to the shape's.
    pub transform: Affine,
}

impl PlacedGradient {
    /// `gradient`, placed in a shape by `transform`.
    #[must_use]
    pub fn new(gradient: Gradient, transform: Affine) -> Self {
        Self {
            gradient,
            transform,
        }
    }

    /// Puts `color` under `gradients`, the first of which is on top, as
    /// CSS paints a `background-color` under its images.
    ///
    /// It goes into the lowest one's stops, where it costs nothing to
    /// draw. That is exact only for a gradient mixed as it is blended, in
    /// sRGB with colours premultiplied, as CSS's are. Under any other it
    /// is a gradient of its own, of that one colour.
    pub fn lay_over(gradients: &mut Vec<Self>, color: Color) {
        if color.components[3] <= 0.0 {
            return;
        }
        match gradients.last_mut() {
            Some(lowest) if lowest.mixes_as_blended() => {
                for stop in lowest.gradient.stops.iter_mut() {
                    let over = stop.color.to_alpha_color::<Srgb>();
                    stop.color = DynamicColor::from_alpha_color(
                        blended(over, color),
                    );
                }
            }
            _ => {
                let flat =
                    Gradient::new_linear((0.0, 0.0), (1.0, 0.0))
                        .with_stops([color, color]);
                gradients.push(Self::new(flat, Affine::IDENTITY));
            }
        }
    }

    /// Whether a colour between two stops, over another colour, is the
    /// same as the one between those stops each over it.
    fn mixes_as_blended(&self) -> bool {
        let Gradient {
            interpolation_cs,
            interpolation_alpha_space,
            ref stops,
            ..
        } = self.gradient;
        !stops.is_empty()
            && interpolation_cs == ColorSpaceTag::Srgb
            && interpolation_alpha_space
                == InterpolationAlphaSpace::Premultiplied
    }
}

/// `over` drawn over `under`.
fn blended(over: Color, under: Color) -> Color {
    let over = over.premultiply();
    let shows = 1.0 - over.components[3];
    (over + under.premultiply() * shows).un_premultiply()
}

/// `bounds`, of a shape drawn through `transform`, and two of the target's
/// pixels more on each side: what to paint in a layer that the shape cuts,
/// so that only the cut has an antialiased edge there.
#[must_use]
pub fn layer_area(bounds: Rect, transform: Affine) -> Rect {
    let [a, b, c, d, ..] = transform.as_coeffs();
    let pixels_per_unit = a.hypot(b).min(c.hypot(d));
    let pixel = if pixels_per_unit > 0.0 {
        1.0 / pixels_per_unit
    } else {
        0.0
    };
    bounds.inflate(2.0 * pixel, 2.0 * pixel)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::from_rgb8(255, 0, 0);
    const BLUE: Color = Color::from_rgb8(0, 0, 255);

    fn placed(stops: [Color; 2]) -> PlacedGradient {
        let gradient = Gradient::new_linear((0.0, 0.0), (1.0, 0.0))
            .with_stops(stops);
        PlacedGradient::new(gradient, Affine::IDENTITY)
    }

    /// The premultiplied colour `t` between `gradient`'s two stops.
    fn between(gradient: &PlacedGradient, t: f32) -> [f32; 4] {
        let [a, b] = [0, 1].map(|at| {
            let stop = &gradient.gradient.stops[at];
            stop.color.to_alpha_color::<Srgb>().premultiply()
        });
        a.lerp_rect(b, t).components
    }

    #[test]
    fn a_colour_under_a_gradient_is_the_same_mixed_or_blended() {
        let clear = RED.with_alpha(0.0);
        for under in [BLUE, BLUE.with_alpha(0.4)] {
            let alone = placed([clear, Color::WHITE.with_alpha(0.8)]);
            let mut gradients = vec![alone.clone()];
            PlacedGradient::lay_over(&mut gradients, under);
            assert_eq!(gradients.len(), 1);
            for step in 0..=8 {
                let t = step as f32 / 8.0;
                let over = between(&alone, t);
                let below = under.premultiply().components;
                let folded = between(&gradients[0], t);
                for channel in 0..4 {
                    let blended = over[channel]
                        + below[channel] * (1.0 - over[3]);
                    assert!(
                        (blended - folded[channel]).abs() < 1e-5,
                        "{t}: {blended} not {}",
                        folded[channel]
                    );
                }
            }
        }
    }

    #[test]
    fn a_colour_goes_into_only_the_lowest_gradient() {
        let top = placed([RED, Color::TRANSPARENT]);
        let mut gradients = vec![top.clone(), top.clone()];
        PlacedGradient::lay_over(&mut gradients, BLUE);
        assert_eq!(gradients[0], top);
        assert_eq!(gradients[1], placed([RED, BLUE]));
        // None at all changes nothing.
        let before = gradients.clone();
        PlacedGradient::lay_over(&mut gradients, Color::TRANSPARENT);
        assert_eq!(gradients, before);
    }

    #[test]
    fn a_colour_that_cant_go_into_the_stops_is_a_gradient_itself() {
        let faded = placed([RED, Color::TRANSPARENT]);
        let straight = PlacedGradient {
            gradient: faded
                .gradient
                .clone()
                .with_interpolation_alpha_space(
                    InterpolationAlphaSpace::Unpremultiplied,
                ),
            ..faded.clone()
        };
        let oklab = PlacedGradient {
            gradient: faded
                .gradient
                .clone()
                .with_interpolation_cs(ColorSpaceTag::Oklab),
            ..faded
        };
        for gradient in [straight, oklab] {
            let mut gradients = vec![gradient.clone()];
            PlacedGradient::lay_over(&mut gradients, BLUE);
            assert_eq!(gradients, [gradient, placed([BLUE, BLUE])]);
        }
        let mut none = Vec::new();
        PlacedGradient::lay_over(&mut none, BLUE);
        assert_eq!(none, [placed([BLUE, BLUE])]);
    }
}
