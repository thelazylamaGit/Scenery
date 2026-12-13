//! Box shadows: the outer and inner [`Shadow`] of rectangles and circles.

use kurbo::Vec2;
use motiongfx::field_path::field::UntypedField;
use motiongfx::prelude::Interpolation;
use peniko::Color;
use peniko_motiongfx::Peniko;
use scenery_2d::{NodeId, Shadow, Shadows};

use super::{Handle, Model2d, Node2d, Object};
use crate::{Input, Target, World, WorldObject};

/// Objects that cast box shadows: rectangles and circles. Give them a
/// [`shadow`](Object::shadow) and an
/// [`inner_shadow`](Object::inner_shadow), and animate either whole
/// (`shadow()`) or one value at a time (`shadow_blur()`, ...).
pub trait Shadowed: Node2d {}

/// A shadow target of a [`Shadowed`] object's handle.
type ShadowField<V, F> = Target<NodeId, Shadows, V, F>;

impl<T: Shadowed, M: Model2d> Object<T, M> {
    /// Cast `shadow` around the object, as CSS's `box-shadow` does: its
    /// shape offset, grown by the spread and blurred, under the object
    /// and never inside it. Its offset is in canvas units, y up, and it
    /// moves, turns, scales and fades with the object. A fixed value, or a
    /// source for it to follow.
    ///
    /// ```
    /// use motiongfx::prelude::s;
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let lifted = Shadow::new(Color::BLACK.with_alpha(0.4)).offset((0.0, -12.0)).blur(24.0);
    /// let card = scene.add(
    ///     Rectangle::new(200.0, 120.0)
    ///         .radius(12.0)
    ///         .shadow(Shadow::new(Color::BLACK.with_alpha(0.3)).offset((0.0, -2.0)).blur(4.0)),
    /// );
    /// // The card lifts: its shadow falls further and softens.
    /// let mut compiled = scene.compile([card.shadow().to(lifted).over(s(1))]);
    /// compiled.sample(s(1));
    /// assert_eq!(compiled[card.shadow()], lifted);
    /// ```
    pub fn shadow(self, shadow: impl Into<Input<M, Shadow>>) -> Self {
        self.cast(
            motiongfx::path!(Shadows.outer).field.untyped(),
            shadow.into(),
            |shadows| &mut shadows.outer,
            |id| ShadowTarget::new(id).into(),
        )
    }

    /// Cast `shadow` inside the object, as CSS's `box-shadow: inset`
    /// does: over its fill and under its outline, darkest at the edges
    /// it falls away from, for a pressed look or a highlight. As for
    /// [`shadow`](Object::shadow), a fixed value or a source.
    pub fn inner_shadow(
        self,
        shadow: impl Into<Input<M, Shadow>>,
    ) -> Self {
        self.cast(
            motiongfx::path!(Shadows.inner).field.untyped(),
            shadow.into(),
            |shadows| &mut shadows.inner,
            |id| InnerShadowTarget::new(id).into(),
        )
    }

    /// Stores or binds one of the object's shadows once it is added: the
    /// world keeps shadows apart from the kind, as it does gradients.
    fn cast(
        mut self,
        field: UntypedField,
        shadow: Input<M, Shadow>,
        slot: fn(&mut Shadows) -> &mut Shadow,
        target: fn(
            NodeId,
        )
            -> crate::Property<NodeId, Shadows, Shadow>,
    ) -> Self {
        self.on_insert(field, move |scene, handle| {
            let id = NodeId::from(handle.id);
            match shadow.as_fixed() {
                Some(fixed) => {
                    *slot(
                        scene
                            .model_mut()
                            .canvas_mut()
                            .shadows_mut(id)
                            .expect("the object was just added"),
                    ) = *fixed;
                }
                None => scene.bind(
                    target(id),
                    shadow.clone(),
                    std::convert::identity,
                ),
            }
        });
        self
    }
}

/// The outer shadow, whole.
type ShadowTarget = ShadowField<Shadow, fields::shadow::Marker>;
/// The inner shadow, whole.
type InnerShadowTarget =
    ShadowField<Shadow, fields::inner_shadow::Marker>;

/// Methods of every [`Shadowed`] object's handle. An object without a
/// shadow animates from [`Shadow::NONE`]: transparent, where it is cast.
impl<T: Shadowed> Handle<T> {
    /// The outer shadow, to animate whole (`.to(..)`, each value
    /// interpolating) or for other objects to follow.
    pub fn shadow(self) -> ShadowTarget {
        Target::new(self.id.into())
    }

    /// How far the outer shadow falls from the object, in canvas units, y
    /// up.
    pub fn shadow_offset(
        self,
    ) -> ShadowField<Vec2, fields::shadow_offset::Marker> {
        Target::new(self.id.into())
    }

    /// How far the outer shadow's edge blurs: twice its Gaussian's
    /// standard deviation, as in CSS.
    pub fn shadow_blur(
        self,
    ) -> ShadowField<f64, fields::shadow_blur::Marker> {
        Target::new(self.id.into())
    }

    /// How far the outer shadow grows past the object before it blurs
    /// (shrinks, if negative).
    pub fn shadow_spread(
        self,
    ) -> ShadowField<f64, fields::shadow_spread::Marker> {
        Target::new(self.id.into())
    }

    /// The outer shadow's colour.
    pub fn shadow_color(
        self,
    ) -> ShadowField<Color, fields::shadow_color::Marker> {
        Target::new(self.id.into())
    }

    /// The inner shadow, to animate whole or for other objects to follow.
    pub fn inner_shadow(self) -> InnerShadowTarget {
        Target::new(self.id.into())
    }

    /// How far the inner shadow falls, in canvas units, y up: it shows
    /// along the edges it falls away from.
    pub fn inner_shadow_offset(
        self,
    ) -> ShadowField<Vec2, fields::inner_shadow_offset::Marker> {
        Target::new(self.id.into())
    }

    /// How far the inner shadow's edge blurs.
    pub fn inner_shadow_blur(
        self,
    ) -> ShadowField<f64, fields::inner_shadow_blur::Marker> {
        Target::new(self.id.into())
    }

    /// How far the inner shadow grows in from the object's edge (out, if
    /// negative).
    pub fn inner_shadow_spread(
        self,
    ) -> ShadowField<f64, fields::inner_shadow_spread::Marker> {
        Target::new(self.id.into())
    }

    /// The inner shadow's colour.
    pub fn inner_shadow_color(
        self,
    ) -> ShadowField<Color, fields::inner_shadow_color::Marker> {
        Target::new(self.id.into())
    }
}

/// A node's shadows: [`Shadows::NONE`] until one is cast, and made on
/// first write, so any [`Shadowed`] object can animate one in.
impl<M: Model2d> WorldObject<NodeId, M> for Shadows {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().shadows(id)
    }
    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().shadows_mut(id)
    }
}

/// The interpolation marker for [`Shadow`], which the orphan rule
/// requires since neither the trait nor the type is this crate's.
enum ShadowInterp {}

/// Each value interpolates, the colour as fills do.
impl Interpolation<ShadowInterp> for Shadow {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let tf = f64::from(t);
        Shadow {
            offset: <Vec2 as Interpolation<Peniko>>::interp(
                &a.offset, &b.offset, t,
            ),
            blur: a.blur + (b.blur - a.blur) * tf,
            spread: a.spread + (b.spread - a.spread) * tf,
            color: <Color as Interpolation<Peniko>>::interp(
                &a.color, &b.color, t,
            ),
            inset: if t < 0.5 { a.inset } else { b.inset },
        }
    }
}

/// The animatable fields of [`Shadowed`] objects, stored per node apart
/// from their kinds.
pub mod fields {
    use super::{Color, Shadow, Shadows, Vec2};
    crate::canvas::node::markers!(Shadows;
        shadow: Shadow => new(Shadows.outer);
        shadow_offset: Vec2 => new(Shadows.outer.offset);
        shadow_blur: f64 => new(Shadows.outer.blur);
        shadow_spread: f64 => new(Shadows.outer.spread);
        shadow_color: Color => new(Shadows.outer.color);
        inner_shadow: Shadow => new(Shadows.inner);
        inner_shadow_offset: Vec2 => new(Shadows.inner.offset);
        inner_shadow_blur: f64 => new(Shadows.inner.blur);
        inner_shadow_spread: f64 => new(Shadows.inner.spread);
        inner_shadow_color: Color => new(Shadows.inner.color);
    );
}

#[cfg(test)]
mod tests {
    use motiongfx::prelude::s;

    use crate::canvas::prelude::*;

    #[test]
    fn shadows_animate_whole_and_by_value() {
        let mut scene = Scene::new();
        let black = Color::BLACK.with_alpha(0.5);
        let card = scene.add(Rectangle::new(100.0, 50.0).shadow(
            Shadow::new(black).offset((0.0, -4.0)).blur(8.0),
        ));
        // A circle without a shadow animates one in from none.
        let dot = scene.add(Circle::new(10.0));
        let mut compiled = scene.compile([all([
            card.shadow_blur().to(24.0).over(s(1)),
            card.inner_shadow_color().to(Color::WHITE).over(s(1)),
            dot.shadow()
                .to(Shadow::new(black)
                    .offset((2.0, -2.0))
                    .blur(4.0)
                    .spread(1.0))
                .over(s(1)),
        ])]);
        compiled.sample(s(0));
        assert_eq!(compiled[card.shadow()].blur, 8.0);
        assert_eq!(compiled[dot.shadow()], Shadow::NONE);

        compiled.sample(s(1) / 2);
        assert_eq!(compiled[card.shadow_blur()], 16.0);
        assert_eq!(
            compiled[card.shadow_offset()],
            Vec2::new(0.0, -4.0)
        );
        let halfway = compiled[dot.shadow()];
        assert_eq!(halfway.offset, Vec2::new(1.0, -1.0));
        assert_eq!((halfway.blur, halfway.spread), (2.0, 0.5));

        compiled.sample(s(1));
        assert_eq!(compiled[card.inner_shadow_color()], Color::WHITE);
        // Seeking back restores the shadow as it was cast.
        compiled.sample(s(0));
        assert_eq!(compiled[card.shadow_blur()], 8.0);
        assert_eq!(compiled[dot.shadow_spread()], 0.0);
    }

    #[test]
    fn an_inner_shadow_can_follow_another_objects() {
        let mut scene = Scene::new();
        let glow = Shadow::new(Color::WHITE).blur(6.0);
        let a =
            scene.add(Rectangle::new(40.0, 40.0).inner_shadow(glow));
        let b = scene
            .add(Circle::new(20.0).inner_shadow(a.inner_shadow()));
        let mut compiled = scene
            .compile([a.inner_shadow_blur().to(12.0).over(s(1))]);
        compiled.sample(s(1));
        assert_eq!(compiled[b.inner_shadow()].blur, 12.0);
    }
}
