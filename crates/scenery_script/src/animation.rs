//! The one place scripts' animations are made, timed and grouped, so a
//! change to how Rust does it reaches nothing else here.
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use motiongfx::prelude::{EaseFn, ease};
use scenery_expr::{Expr, Value as Fixed};
use scenery_motiongfx::canvas::{self, Color, CompiledScene, Point};
use scenery_motiongfx::{
    Animate, Signal, all, chain, flow, signal, wait,
};

use crate::Error;

/// How deep animations can nest: compiling and dropping them recurses.
const MAX_DEPTH: u32 = 200;
/// How many changes, groups and waits one animation can hold. Repeating a
/// group inside itself doubles it each time, so a short loop would
/// otherwise use all the memory.
const MAX_PARTS: u32 = 100_000;

/// A change over time, or a group of them; the only kind of animation
/// scripts have.
#[derive(Clone)]
pub struct Animation {
    inner: canvas::Animation,
    parts: u32,
    depth: u32,
}

impl fmt::Debug for Animation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Animation")
            .field("parts", &self.parts)
            .finish_non_exhaustive()
    }
}

impl Animation {
    fn single(inner: canvas::Animation) -> Self {
        Self {
            inner,
            parts: 1,
            depth: 1,
        }
    }

    /// Combine `animations` with `make`, unless that would be too many.
    fn group(
        animations: Vec<Self>,
        make: impl FnOnce(Vec<canvas::Animation>) -> canvas::Animation,
    ) -> Result<Self, Error> {
        let (mut parts, mut depth) = (1_u32, 1);
        for animation in &animations {
            parts = parts.saturating_add(animation.parts);
            depth = depth.max(animation.depth + 1);
        }
        if parts > MAX_PARTS || depth > MAX_DEPTH {
            return Err(Error::TooManyAnimations);
        }
        let animations = animations
            .into_iter()
            .map(|animation| animation.inner)
            .collect();
        Ok(Self {
            inner: make(animations),
            parts,
            depth,
        })
    }

    pub(crate) fn wait(duration: Duration) -> Self {
        Self::single(wait(duration))
    }
    pub(crate) fn chain(
        animations: Vec<Self>,
    ) -> Result<Self, Error> {
        Self::group(animations, chain)
    }
    pub(crate) fn all(animations: Vec<Self>) -> Result<Self, Error> {
        Self::group(animations, all)
    }
    pub(crate) fn flow(
        interval: Duration,
        animations: Vec<Self>,
    ) -> Result<Self, Error> {
        Self::group(animations, |animations| {
            flow(interval, animations)
        })
    }

    /// Set how long it takes, replacing an earlier duration.
    pub(crate) fn over(
        self,
        duration: Duration,
    ) -> Result<Self, Error> {
        let inner = self.inner.try_over(duration)?;
        Ok(Self { inner, ..self })
    }
    /// Set its curve, replacing an earlier one.
    pub(crate) fn ease(self, ease: EaseFn) -> Result<Self, Error> {
        let inner = self.inner.try_ease(ease)?;
        Ok(Self { inner, ..self })
    }

    /// Compile `scene` with `animations`, one after another.
    pub(crate) fn compile(
        scene: canvas::Scene,
        animations: Vec<Self>,
    ) -> Result<CompiledScene, Error> {
        let all = Self::chain(animations)?;
        scene.try_compile([all.inner]).map_err(Error::Compile)
    }
}

/// A signal of any type a script can animate.
#[derive(Clone, Debug)]
pub(crate) enum AnySignal {
    Number(Signal<f64>),
    Bool(Signal<bool>),
    Point(Signal<Point>),
    Color(Signal<Color>),
    Text(Signal<Arc<str>>),
}

impl AnySignal {
    /// A signal starting at `initial`. Bools and texts can't blend, so
    /// theirs change at the end of an animation.
    pub(crate) fn new(initial: Fixed) -> Self {
        match initial {
            Fixed::Number(number) => Self::Number(signal(number)),
            Fixed::Bool(value) => Self::Bool(Signal::discrete(value)),
            Fixed::Vector([x, y]) => {
                Self::Point(signal(Point::new(x, y)))
            }
            Fixed::Color(color) => {
                Self::Color(signal(Color::new(color)))
            }
            Fixed::Text(text) => Self::Text(Signal::discrete(text)),
        }
    }

    pub(crate) fn expr(&self) -> Expr {
        match self {
            Self::Number(signal) => signal.expr(),
            Self::Bool(signal) => signal.expr(),
            Self::Point(signal) => signal.expr(),
            Self::Color(signal) => signal.expr(),
            Self::Text(signal) => signal.expr(),
        }
    }

    /// A change to `target`, or `None` if it is of another type.
    pub(crate) fn to(&self, target: Fixed) -> Option<Animation> {
        Some(Animation::single(match (self, target) {
            (Self::Number(signal), Fixed::Number(number)) => {
                signal.to(number)
            }
            (Self::Bool(signal), Fixed::Bool(value)) => {
                signal.to(value)
            }
            (Self::Point(signal), Fixed::Vector([x, y])) => {
                signal.to(Point::new(x, y))
            }
            (Self::Color(signal), Fixed::Color(color)) => {
                signal.to(Color::new(color))
            }
            (Self::Text(signal), Fixed::Text(text)) => {
                signal.to(text)
            }
            _ => return None,
        }))
    }
}

/// A named curve, such as `ease::cubic::ease_in_out`.
#[derive(Clone, Copy, Debug)]
pub struct Ease {
    /// The family it is in, such as `cubic`; `linear` has none.
    pub family: Option<&'static str>,
    /// Its name in the family.
    pub name: &'static str,
    /// The curve.
    pub curve: EaseFn,
}

/// Every named curve. Languages offer them under `ease`, by family.
pub fn eases() -> impl Iterator<Item = Ease> {
    macro_rules! families {
        ($($family:ident)+) => {
            [$((stringify!($family), [
                ("ease_in", ease::$family::ease_in as EaseFn),
                ("ease_out", ease::$family::ease_out),
                ("ease_in_out", ease::$family::ease_in_out),
            ])),+]
        };
    }
    let families = families!(
        sine quad cubic quart quint expo circ back elastic
    );
    let linear = Ease {
        family: None,
        name: "linear",
        curve: ease::linear,
    };
    std::iter::once(linear).chain(families.into_iter().flat_map(
        |(family, curves)| {
            curves.into_iter().map(move |(name, curve)| Ease {
                family: Some(family),
                name,
                curve,
            })
        },
    ))
}
