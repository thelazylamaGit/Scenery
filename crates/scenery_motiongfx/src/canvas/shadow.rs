//! Box shadows: the list of [`Shadow`]s a rectangle or circle casts.

use kurbo::Vec2;
use motiongfx::prelude::Interpolation;
use peniko::Color;
use peniko_motiongfx::Peniko;
use scenery_2d::{NodeId, Shadow};

use super::{Handle, Model2d, Node2d, Object};
use crate::{Input, Target, World, WorldObject};

/// Objects that cast box shadows: rectangles and circles. Give them a list
/// with [`shadow`](Object::shadow), and animate each by its index,
/// whole or one value at a time: `card.shadow(0).blur().to(24.0)`.
pub trait Shadowed: Node2d {}

/// One of an object's box shadows: the subject a shadow target animates,
/// as [`Handle::shadow`] makes it. The object's list is set when it's
/// added, so `index` must be within it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct ShadowId {
    /// The object casting the shadow.
    pub node: NodeId,
    /// Where the shadow is in the object's list.
    pub index: u32,
}

/// A field of one of an object's shadows.
pub type ShadowField<V, F> = Target<ShadowId, Shadow, V, F>;

/// One of an object's shadows, whole, as [`Handle::shadow`] returns it.
pub type ShadowTarget = ShadowField<Shadow, fields::shadow::Marker>;

impl<T: Shadowed, M: Model2d> Object<T, M> {
    /// Cast `shadows`, CSS's `box-shadow` list: each one the object's shape
    /// offset, grown by its spread and blurred, outside the object or,
    /// [`inset`](Shadow::inset), inside it, over its fill and under its
    /// outline. The first is drawn on top. Offsets are in canvas units, y
    /// up, and the shadows move, turn, scale and fade with the object.
    /// Each is a fixed value or a source for it to follow.
    ///
    /// The list's length is fixed here: animations change its shadows,
    /// not their number, so give a shadow that appears later as
    /// [`Shadow::NONE`] (transparent) to animate in.
    ///
    /// ```
    /// use motiongfx::prelude::s;
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let shade = Color::BLACK.with_alpha(0.3);
    /// let card = scene.add(Rectangle::new(200.0, 120.0).radius(12.0).shadow([
    ///     Shadow::new(shade).offset((0.0, -2.0)).blur(4.0),
    ///     Shadow::new(Color::WHITE.with_alpha(0.5)).offset((0.0, -1.0)).inset(),
    /// ]));
    /// // The card lifts: its shadow falls further and softens.
    /// let lifted = Shadow::new(shade).offset((0.0, -12.0)).blur(24.0);
    /// let mut compiled = scene.compile([card.shadow(0).to(lifted).over(s(1))]);
    /// compiled.sample(s(1));
    /// assert_eq!(compiled[card.shadow(0)], lifted);
    /// ```
    pub fn shadow<I>(
        mut self,
        shadows: impl IntoIterator<Item = I>,
    ) -> Self
    where
        I: Into<Input<M, Shadow>>,
    {
        let shadows: Vec<Input<M, Shadow>> =
            shadows.into_iter().map(Into::into).collect();
        let field = motiongfx::path!(Shadow).field.untyped();
        self.on_insert(field, move |scene, handle| {
            let node = NodeId::from(handle.id);
            // Sources start transparent, until their bindings write them.
            scene.model_mut().canvas_mut().set_shadows(
                node,
                shadows.iter().map(|shadow| {
                    shadow.as_fixed().copied().unwrap_or(Shadow::NONE)
                }),
            );
            for (index, shadow) in shadows.iter().enumerate() {
                if shadow.as_fixed().is_none() {
                    scene.bind(
                        ShadowTarget::new(ShadowId {
                            node,
                            index: shadow_index(index),
                        }),
                        shadow.clone(),
                        std::convert::identity,
                    );
                }
            }
        });
        self
    }
}

/// `index` as a [`ShadowId`] holds it.
///
/// # Panics
///
/// If it's past what any shadow list could hold.
fn shadow_index(index: usize) -> u32 {
    u32::try_from(index).expect("a shadow index fits in a u32")
}

/// Methods of every [`Shadowed`] object's handle.
impl<T: Shadowed> Handle<T> {
    /// The shadow at `index` in the object's list, to animate whole
    /// (`.to(..)`, every value interpolating) or for other objects to
    /// follow; its values are its [`offset`](ShadowTarget::offset),
    /// [`blur`](ShadowTarget::blur), [`spread`](ShadowTarget::spread),
    /// [`color`](ShadowTarget::color) and [`inset`](ShadowTarget::inset).
    ///
    /// # Panics
    ///
    /// When the scene compiles or reads it, if the object's list has no
    /// shadow at `index`.
    pub fn shadow(self, index: usize) -> ShadowTarget {
        Target::new(ShadowId {
            node: self.id.into(),
            index: shadow_index(index),
        })
    }
}

/// The values of one shadow, from [`Handle::shadow`].
impl ShadowTarget {
    /// How far the shadow falls from the object, in canvas units, y up.
    /// An inset shadow shows along the inner edges it moves away from, so
    /// one moved down (negative y) lies along the top edge, as light from
    /// above catches it.
    pub fn offset(self) -> ShadowField<Vec2, fields::offset::Marker> {
        Target::new(self.id())
    }

    /// How far its edge blurs: twice its Gaussian's standard deviation,
    /// as in CSS.
    pub fn blur(self) -> ShadowField<f64, fields::blur::Marker> {
        Target::new(self.id())
    }

    /// How far it grows past the object before it blurs (into it, if
    /// inset; shrinks, if negative).
    pub fn spread(self) -> ShadowField<f64, fields::spread::Marker> {
        Target::new(self.id())
    }

    /// Its colour.
    pub fn color(self) -> ShadowField<Color, fields::color::Marker> {
        Target::new(self.id())
    }

    /// Whether it's inside the object rather than outside: it switches
    /// rather than blends, so set it (`.set(true)`).
    pub fn inset(self) -> ShadowField<bool, fields::inset::Marker> {
        Target::new(self.id())
    }
}

/// One of a node's shadows. An index past the end of the node's list is
/// a mistake, as indexing a slice past its end is, so it panics rather
/// than leave an animation silently undone.
impl<M: Model2d> WorldObject<ShadowId, M> for Shadow {
    #[inline]
    fn get(world: &World<M>, id: ShadowId) -> Option<&Self> {
        let shadows = world.model().canvas().shadows(id.node)?;
        Some(in_list(shadows, id))
    }
    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: ShadowId,
    ) -> Option<&mut Self> {
        let shadows =
            world.model_mut().canvas_mut().shadows_mut(id.node)?;
        let count = shadows.len();
        match shadows.get_mut(id.index as usize) {
            Some(shadow) => Some(shadow),
            None => out_of_range(id, count),
        }
    }
}

/// The shadow `id` names in `shadows`, its node's list.
fn in_list(shadows: &[Shadow], id: ShadowId) -> &Shadow {
    match shadows.get(id.index as usize) {
        Some(shadow) => shadow,
        None => out_of_range(id, shadows.len()),
    }
}

/// Panics for a shadow index past the end of its node's list.
#[cold]
#[track_caller]
fn out_of_range(id: ShadowId, count: usize) -> ! {
    panic!(
        "shadow({}) of {:?}: it has {count} shadow{}; give it more with \
         `.shadow([..])` when adding it",
        id.index,
        id.node,
        if count == 1 { "" } else { "s" },
    )
}

/// The interpolation marker for [`Shadow`], which the orphan rule
/// requires since neither the trait nor the type is this crate's.
enum ShadowInterp {}

/// Each value interpolates, the colour as fills do. A shadow can't be
/// partly inset, so between an inset and an outer one, as CSS does, the
/// whole shadow switches halfway rather than blending.
impl Interpolation<ShadowInterp> for Shadow {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        if a.inset != b.inset {
            return if t < 0.5 { *a } else { *b };
        }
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
            inset: a.inset,
        }
    }
}

/// The animatable fields of each of a [`Shadowed`] object's shadows.
pub mod fields {
    use super::{Color, Shadow, Vec2};
    crate::canvas::node::markers!(Shadow;
        shadow: Shadow => new(Shadow);
        offset: Vec2 => new(Shadow.offset);
        blur: f64 => new(Shadow.blur);
        spread: f64 => new(Shadow.spread);
        color: Color => new(Shadow.color);
        inset: bool => discrete(Shadow.inset);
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
        let card = scene.add(Rectangle::new(100.0, 50.0).shadow([
            Shadow::new(black).offset((0.0, -4.0)).blur(8.0),
            Shadow::new(Color::WHITE.with_alpha(0.0)).inset(),
        ]));
        // A slot kept transparent to animate in.
        let dot = scene.add(Circle::new(10.0).shadow([Shadow::NONE]));
        let glow = Shadow::new(black)
            .offset((2.0, -2.0))
            .blur(4.0)
            .spread(1.0);
        let mut compiled = scene.compile([all([
            card.shadow(0).blur().to(24.0).over(s(1)),
            card.shadow(1).color().to(Color::WHITE).over(s(1)),
            dot.shadow(0).to(glow).over(s(1)),
        ])]);
        compiled.sample(s(0));
        assert_eq!(compiled[card.shadow(0)].blur, 8.0);
        assert_eq!(compiled[dot.shadow(0)], Shadow::NONE);

        compiled.sample(s(1) / 2);
        assert_eq!(compiled[card.shadow(0).blur()], 16.0);
        assert_eq!(
            compiled[card.shadow(0).offset()],
            Vec2::new(0.0, -4.0)
        );
        let halfway = compiled[dot.shadow(0)];
        assert_eq!(halfway.offset, Vec2::new(1.0, -1.0));
        assert_eq!((halfway.blur, halfway.spread), (2.0, 0.5));

        compiled.sample(s(1));
        assert_eq!(compiled[card.shadow(1).color()], Color::WHITE);
        assert!(compiled[card.shadow(1).inset()]);
        // Seeking back restores the shadows as they were cast.
        compiled.sample(s(0));
        assert_eq!(compiled[card.shadow(0).blur()], 8.0);
        assert_eq!(compiled[dot.shadow(0).spread()], 0.0);
    }

    #[test]
    fn between_inset_and_outer_a_shadow_switches_halfway() {
        let mut scene = Scene::new();
        let outer = Shadow::new(Color::BLACK).blur(10.0);
        let inset = Shadow::new(Color::WHITE).blur(2.0).inset();
        let card =
            scene.add(Rectangle::new(40.0, 40.0).shadow([outer]));
        let mut compiled =
            scene.compile([card.shadow(0).to(inset).over(s(1))]);
        compiled.sample(s(1) / 4);
        assert_eq!(compiled[card.shadow(0)], outer);
        compiled.sample(s(1) * 3 / 4);
        assert_eq!(compiled[card.shadow(0)], inset);
        // The flag alone is set, not blended.
        compiled.sample(s(0));
        assert!(!compiled[card.shadow(0).inset()]);
    }

    #[test]
    fn a_shadow_can_follow_another_objects() {
        let mut scene = Scene::new();
        let glow = Shadow::new(Color::WHITE).blur(6.0).inset();
        let a = scene.add(Rectangle::new(40.0, 40.0).shadow([glow]));
        let b = scene.add(Circle::new(20.0).shadow([a.shadow(0)]));
        let mut compiled =
            scene.compile([a.shadow(0).blur().to(12.0).over(s(1))]);
        compiled.sample(s(1));
        assert_eq!(compiled[b.shadow(0)].blur, 12.0);
        assert!(compiled[b.shadow(0)].inset);
    }

    #[test]
    #[should_panic(expected = "shadow(1) of")]
    fn a_shadow_past_the_end_of_the_list_panics_when_compiled() {
        let mut scene = Scene::new();
        let card = scene.add(
            Rectangle::new(40.0, 40.0)
                .shadow([Shadow::new(Color::BLACK)]),
        );
        scene.compile([card.shadow(1).blur().to(8.0).over(s(1))]);
    }
}
