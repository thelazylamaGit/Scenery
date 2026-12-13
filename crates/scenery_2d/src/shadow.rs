//! [`Shadows`]: the box shadows a rectangle or circle casts.

use scenery_render::Shadow;

/// The box shadows of a rectangle or circle: one cast outside it and one
/// inside it, each a [`Shadow`] with CSS's `box-shadow` values, in canvas
/// units with the offset y up, like positions. Both turn and scale with
/// the object. A transparent shadow, as each is by default, isn't drawn,
/// so animating one from nothing needs only its colour to appear.
///
/// The outer shadow is drawn before the object, the inner one over its
/// fill and under its outline, as CSS paints `box-shadow` and
/// `box-shadow: inset`. Other kinds ignore their shadows; a shadow that
/// follows any shape is a drop shadow, a filter yet to come.
///
/// # Examples
///
/// ```
/// use peniko::Color;
/// use scenery_2d::{Rectangle, Shadow, World};
///
/// let mut world = World::new();
/// let card = world.add(Rectangle::new(200.0, 120.0).radius(12.0));
/// let shadows = world.shadows_mut(card).unwrap();
/// // Lifted: 8 units down, softened over 24.
/// shadows.outer = Shadow::new(Color::BLACK.with_alpha(0.3)).offset((0.0, -8.0)).blur(24.0);
/// // Lit from above: a thin highlight inside the top edge.
/// shadows.inner = Shadow::new(Color::WHITE.with_alpha(0.4)).offset((0.0, -1.0)).inset();
/// assert!(world.shadows(card).unwrap().outer.is_visible());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shadows {
    /// The shadow cast outside the object.
    pub outer: Shadow,
    /// The shadow cast inside it.
    pub inner: Shadow,
}

impl Shadows {
    /// No shadows.
    pub const NONE: Self = Self {
        outer: Shadow::NONE,
        inner: Shadow::NONE,
    };
}
