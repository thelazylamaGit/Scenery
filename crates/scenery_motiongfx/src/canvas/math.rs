//! Display equations with shared text selection properties.
use super::{
    Color, Handle, Model2d, Node2d, Object, Point, Spawn, TextRange,
    Transformable,
};
use crate::{
    Animate, Animation, AnimationError, AnimationErrorKind,
    CompileContext, Property, Step, Timing, World, WorldObject, all,
    chain, lower_fallible_change,
};
use motiongfx::prelude::{Fragment, FragmentOrdering, ThreadSafe};
use scenery_2d::{
    Text as TextKind,
    math::{Appearance, Equation, Latex, Presentation},
};
use std::{sync::Arc, time::Duration};

/// A centred display equation in Latin Modern Math.
#[derive(Debug)]
pub enum Math {}
impl Node2d for Math {
    type Kind = TextKind;
}

super::fields::properties!(Math {
    impl Fillable;

    font_size: f64 => layout.size,
});

impl Math {
    /// Typeset one expression, optionally given as an array of groups.
    ///
    /// # Panics
    /// Panics on invalid or unsupported LaTeX.
    #[track_caller]
    pub fn latex<M: Model2d>(
        source: impl Into<Latex>,
    ) -> Object<Self, M> {
        let equation = match Equation::new(source.into()) {
            Ok(eq) => eq,
            Err(error) => panic!("{error}"),
        };
        let mut text = TextKind::new(equation.source().clone());
        text.math = Some(equation);
        Spawn::<Self>::object(text)
    }
}
impl<M: Model2d> Object<Math, M> {
    /// Colour the first occurrence, keeping its colour when it moves.
    ///
    /// # Panics
    /// Panics when the initial expression contains no such visible term.
    #[track_caller]
    pub fn color(mut self, term: &str, color: Color) -> Self {
        let text = &mut self.state_mut().kind;
        let Some(range) = text
            .math
            .as_ref()
            .expect("math object")
            .occurrences(term)
            .next()
        else {
            panic!("missing math term {term:?} in {:?}", text.content)
        };
        let index = text.select(
            TextRange::new(text.content.clone(), range)
                .expect("matched source"),
        );
        text.selection_mut(index).fill = Some(color);
        self
    }
}

#[derive(Clone)]
enum Edit {
    Morph(Latex),
    Append(String),
    Replace {
        needle: String,
        value: String,
        all: bool,
    },
}
impl Edit {
    fn target(&self, eq: &Equation) -> Result<Equation, String> {
        match self {
            Self::Morph(input) => eq.transition(input.clone()),
            Self::Append(s) => {
                eq.transition(format!("{}{s}", eq.source()).into())
            }
            Self::Replace { needle, value, all } => {
                eq.replace(needle, value, *all)
            }
        }
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
struct EditId {
    text: scenery_2d::Id<TextKind>,
    index: usize,
}

impl<M: Model2d> WorldObject<EditId, M> for Presentation {
    fn get(world: &World<M>, id: EditId) -> Option<&Self> {
        world
            .model()
            .canvas()
            .get(id.text)?
            .math_edits
            .get(id.index)
    }
    fn get_mut(
        world: &mut World<M>,
        id: EditId,
    ) -> Option<&mut Self> {
        world
            .model_mut()
            .canvas_mut()
            .get_mut(id.text)?
            .math_edits
            .get_mut(id.index)
    }
}

/// The entering or departing terms of a single edit, animated as a group.
/// Positions are offsets in canvas units. Rotation and scale use the ink centre.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord,
)]
pub struct EditPart {
    id: EditId,
    incoming: bool,
}
impl EditPart {
    fn side(self, state: &Presentation) -> &Appearance {
        if self.incoming {
            &state.incoming
        } else {
            &state.outgoing
        }
    }
}
impl<M: Model2d> WorldObject<EditPart, M> for Appearance {
    fn get(world: &World<M>, part: EditPart) -> Option<&Self> {
        Some(part.side(Presentation::get(world, part.id)?))
    }
    fn get_mut(
        world: &mut World<M>,
        part: EditPart,
    ) -> Option<&mut Self> {
        let state = Presentation::get_mut(world, part.id)?;
        Some(if part.incoming {
            &mut state.incoming
        } else {
            &mut state.outgoing
        })
    }
}

impl crate::PropertyHandle for EditPart {
    type Id = Self;
    fn property_id(&self) -> Self {
        *self
    }
}

// Only expose the animation interface. These slots belong to a single edit.
crate::properties!(mod edit_fields; EditPart => Appearance {
    position: Point => transform.position,
    position_x: f64 => transform.position.x,
    position_y: f64 => transform.position.y,
    scale: f64 => transform.scale,
    rotation: f64 => transform.rotation,
    opacity: f64,
});

impl<M: Model2d> Transformable<M> for EditPart {
    fn position(&self) -> impl Animate<M, Value = Point> {
        Self::position(self)
    }
    fn position_x(&self) -> impl Animate<M, Value = f64> {
        Self::position_x(self)
    }
    fn position_y(&self) -> impl Animate<M, Value = f64> {
        Self::position_y(self)
    }
    fn scale(&self) -> impl Animate<M, Value = f64> {
        Self::scale(self)
    }
    fn rotation(&self) -> impl Animate<M, Value = f64> {
        Self::rotation(self)
    }
    fn opacity(&self) -> impl Animate<M, Value = f64> {
        Self::opacity(self)
    }
}

#[derive(Clone, Copy, Debug)]
struct Controls {
    id: EditId,
    duration: Duration,
}

/// A replacement of one occurrence or all occurrences together.
#[derive(Clone, Copy, Debug)]
pub struct Replacement(Controls);
/// An extension of an expression with new terms.
#[derive(Clone, Copy, Debug)]
pub struct Append(Controls);
/// A rearrangement with matched, departing and entering terms.
#[derive(Clone, Copy, Debug)]
pub struct Morph(Controls);

macro_rules! controls {
    ($($kind:ident),*) => {$(
        impl $kind {
            /// Terms added by this edit, initially at their final positions.
            pub fn incoming(self) -> EditPart {
                EditPart { id: self.0.id, incoming: true }
            }

            /// Move retained terms and resize fraction rules to their new layout.
            pub fn reflow<M: Model2d>(self) -> Animation<M> {
                Property::new(self.0.id, motiongfx::path!(Presentation.reflow)).to(1.0)
            }

            /// The duration inherited from the edit or the enclosing animation.
            pub fn duration(self) -> Duration {
                self.0.duration
            }
        }
    )*};
}
controls!(Replacement, Append, Morph);

impl Replacement {
    /// The replaced occurrences at their original positions.
    pub fn outgoing(self) -> EditPart {
        EditPart {
            id: self.0.id,
            incoming: false,
        }
    }
}
impl Morph {
    /// Unmatched terms from the old layout.
    pub fn outgoing(self) -> EditPart {
        EditPart {
            id: self.0.id,
            incoming: false,
        }
    }
    /// Translate departing terms towards the centre of the entering terms.
    /// With no incoming terms the departing ones stay in place.
    pub fn move_outgoing<M: Model2d>(self) -> Animation<M> {
        Property::new(
            self.0.id,
            motiongfx::path!(Presentation.travel),
        )
        .to(1.)
    }
}

/// Fade old terms during the first third of reflow, then reveal new ones.
pub fn replacement<M: Model2d>(edit: Replacement) -> Animation<M> {
    let reveal = edit.duration() / 3;
    let reflow = edit.duration() - reveal;
    chain([
        all([
            edit.outgoing().fade_out().over(reflow / 3),
            edit.reflow().over(reflow),
        ]),
        edit.incoming().fade_in().over(reveal),
    ])
}

/// Move matching terms and fade departing terms towards their replacements.
pub fn morph<M: Model2d>(edit: Morph) -> Animation<M> {
    all([
        edit.reflow(),
        edit.move_outgoing(),
        edit.outgoing().fade_out(),
        edit.incoming().fade_in(),
    ])
}

/// Reflow the expression while the additional terms fade in.
pub fn append<M: Model2d>(edit: Append) -> Animation<M> {
    all([edit.reflow(), edit.incoming().fade_in()])
}

impl Handle<Math> {
    /// Change the equation instantly, preserving selections on matched terms.
    #[track_caller]
    pub fn set_latex<M: Model2d>(
        self,
        source: impl Into<Latex>,
    ) -> Animation<M> {
        Animation::from_step(Set(self, source.into()))
    }
    /// Rearrange the equation using [morph].
    #[track_caller]
    pub fn morph_to<M: Model2d>(
        self,
        source: impl Into<Latex>,
    ) -> Animation<M> {
        self.morph_to_with(source, morph)
    }
    /// Rearrange the equation with a custom animation of its terms.
    #[track_caller]
    pub fn morph_to_with<M: Model2d>(
        self,
        source: impl Into<Latex>,
        animate: impl Fn(Morph) -> Animation<M> + ThreadSafe,
    ) -> Animation<M> {
        Animation::from_step(Change(
            self,
            Edit::Morph(source.into()),
            move |controls| animate(Morph(controls)),
        ))
    }
    /// Append source verbatim using [append].
    #[track_caller]
    pub fn append<M: Model2d>(self, suffix: &str) -> Animation<M> {
        self.append_with(suffix, append)
    }
    /// Append source with a custom animation of the layout and added terms.
    #[track_caller]
    pub fn append_with<M: Model2d>(
        self,
        suffix: &str,
        animate: impl Fn(Append) -> Animation<M> + ThreadSafe,
    ) -> Animation<M> {
        Animation::from_step(Change(
            self,
            Edit::Append(suffix.into()),
            move |controls| animate(Append(controls)),
        ))
    }
    /// Replace the first visible occurrence using [replacement].
    #[track_caller]
    pub fn replace<M: Model2d>(
        self,
        needle: &str,
        value: &str,
    ) -> Animation<M> {
        self.replace_with(needle, value, replacement)
    }
    /// Replace the first visible occurrence using a custom animation.
    #[track_caller]
    pub fn replace_with<M: Model2d>(
        self,
        needle: &str,
        value: &str,
        animate: impl Fn(Replacement) -> Animation<M> + ThreadSafe,
    ) -> Animation<M> {
        self.replacing(needle, value, false, animate)
    }
    /// Replace all visible occurrences together using [replacement].
    #[track_caller]
    pub fn replace_all<M: Model2d>(
        self,
        needle: &str,
        value: &str,
    ) -> Animation<M> {
        self.replace_all_with(needle, value, replacement)
    }
    /// Replace all non-overlapping visible occurrences with a custom animation.
    ///
    /// The closure runs during compilation. Use [Replacement::reflow] to move
    /// retained terms, and animate incoming and outgoing terms independently.
    #[track_caller]
    pub fn replace_all_with<M: Model2d>(
        self,
        needle: &str,
        value: &str,
        animate: impl Fn(Replacement) -> Animation<M> + ThreadSafe,
    ) -> Animation<M> {
        self.replacing(needle, value, true, animate)
    }
    #[track_caller]
    fn replacing<M: Model2d>(
        self,
        needle: &str,
        value: &str,
        all: bool,
        animate: impl Fn(Replacement) -> Animation<M> + ThreadSafe,
    ) -> Animation<M> {
        Animation::from_step(Change(
            self,
            Edit::Replace {
                needle: needle.into(),
                value: value.into(),
                all,
            },
            move |controls| animate(Replacement(controls)),
        ))
    }
}

struct Set(Handle<Math>, Latex);
impl<M: Model2d> Step<M> for Set {
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> Fragment<World<M>> {
        let source = self.1.clone();
        let property = Property::discrete(
            self.0.id,
            motiongfx::path!(TextKind.math),
        );
        lower_fallible_change(
            context,
            property,
            move |start| {
                start
                    .as_ref()
                    .expect("math object")
                    .set_latex(source.clone())
                    .map(Some)
                    .map_err(std::io::Error::other)
            },
            &timing.span(Duration::ZERO),
        )
    }
}

struct Change<F>(Handle<Math>, Edit, F);
impl<M: Model2d, F: Fn(Controls) -> Animation<M> + ThreadSafe> Step<M>
    for Change<F>
{
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> Fragment<World<M>> {
        let Some(defaults) = timing.edit_defaults(context.defaults)
        else {
            let message = "apply springs to individual equation edit properties";
            context.report(AnimationError {
                location: timing.location(),
                kind: AnimationErrorKind::Target(Arc::new(
                    std::io::Error::other(message),
                )),
            });
            return Fragment::new();
        };
        // Allocate on lowering, so repeated uses of a cloned animation never
        // share entrance values or carry an old transform into a later edit.
        let text = self.0.id;
        let Some(object) =
            context.model_mut().canvas_mut().get_mut(text)
        else {
            context.report(AnimationError {
                location: timing.location(),
                kind: AnimationErrorKind::Target(Arc::new(
                    std::io::Error::other("equation does not exist"),
                )),
            });
            return Fragment::new();
        };
        let index = object.math_edits.len();
        object.math_edits.push(Presentation::default());
        let animation = (self.2)(Controls {
            id: EditId { text, index },
            duration: defaults.duration,
        });
        let outer =
            std::mem::replace(&mut context.defaults, defaults);
        let fragment = animation.lower(context);
        context.defaults = outer;

        // The equation property owns the entire interval, including waits.
        // Its endpoints are baked from the previous settled expression.
        let property = Property::with_interp(
            text,
            motiongfx::path!(TextKind.math),
            |a, b, t| {
                Some(
                    a.as_ref().expect("math object").interpolate(
                        b.as_ref().expect("math object"),
                        t,
                    ),
                )
            },
        );
        let edit = self.1.clone();
        let mark = context.lines.len();
        let transition = lower_fallible_change(
            context,
            property,
            move |start| {
                let eq = start.as_ref().expect("math object");
                edit.target(eq)
                    .map(|eq| Some(eq.with_presentation(index)))
                    .map_err(std::io::Error::other)
            },
            &timing.span(fragment.duration()),
        );
        context.written_at(mark, &transition, timing.location());
        // In the order they were lowered in, as their lines are.
        [fragment, transition].ord_all()
    }
}
