//! Display equations with shared text selection properties.
use super::{
    Color, Handle, Model2d, Node2d, Object, Spawn, TextRange,
};
use crate::{
    Animation, CompileContext, Property, Step, Timing,
    lower_fallible_change,
};
use motiongfx::prelude::TrackFragment;
use scenery_2d::{
    Text as TextKind,
    math::{Equation, Latex},
};

/// A centred display equation in Latin Modern Math.
#[derive(Debug)]
pub enum Math {}
impl Node2d for Math {
    type Kind = TextKind;
}

super::fields::object!(Math, TextKind [fill];
    set font_size: f64 => new(layout.size);
);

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
        text.selection_mut(index).fill = color;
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

impl Handle<Math> {
    /// Move matching terms and fade unmatched terms.
    #[track_caller]
    pub fn morph_to<M: Model2d>(
        self,
        source: impl Into<Latex>,
    ) -> Animation<M> {
        Animation::from_step(Change(self, Edit::Morph(source.into())))
    }
    /// Append source verbatim and reflow the equation around its centre.
    #[track_caller]
    pub fn append<M: Model2d>(self, suffix: &str) -> Animation<M> {
        Animation::from_step(Change(
            self,
            Edit::Append(suffix.into()),
        ))
    }
    /// Replace the first visible occurrence at the start of this edit.
    #[track_caller]
    pub fn replace<M: Model2d>(
        self,
        needle: &str,
        value: &str,
    ) -> Animation<M> {
        Animation::from_step(Change(
            self,
            Edit::Replace {
                needle: needle.into(),
                value: value.into(),
                all: false,
            },
        ))
    }
    /// Replace all non-overlapping visible occurrences in one layout change.
    #[track_caller]
    pub fn replace_all<M: Model2d>(
        self,
        needle: &str,
        value: &str,
    ) -> Animation<M> {
        Animation::from_step(Change(
            self,
            Edit::Replace {
                needle: needle.into(),
                value: value.into(),
                all: true,
            },
        ))
    }
}

struct Change(Handle<Math>, Edit);

impl<M: Model2d> Step<M> for Change {
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let property = Property::with_interp(
            self.0.id,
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
        lower_fallible_change(
            context,
            property,
            move |start| {
                let eq = start.as_ref().expect("math object");
                edit.target(eq)
                    .map(Some)
                    .map_err(std::io::Error::other)
            },
            timing,
        )
    }
}
