//! The one place scripts' animations are made, timed and grouped, so a
//! change to how Rust does it reaches nothing else here.
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use motiongfx::prelude::{EaseFn, ease};
use scenery_expr::{Expr, Value as Fixed};
use scenery_motiongfx::canvas::{self, Color, CompiledScene, Point};
use scenery_motiongfx::expr::ExprValue;
use scenery_motiongfx::spring::{Spring, presets};
use scenery_motiongfx::{
    Animate, Signal, all, any, chain, flow, signal, wait,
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
    kind: Kind,
    timing: Unset,
    parts: u32,
    depth: u32,
}

fn within_limits(parts: u32, depth: u32) -> Result<(), Error> {
    if parts > MAX_PARTS || depth > MAX_DEPTH {
        return Err(Error::TooManyAnimations);
    }
    Ok(())
}

/// What an animation is, for telling an author why it can't spring.
#[derive(Clone, Copy)]
enum Kind {
    /// A change that passes through the values between.
    Change,
    /// A change all at once, as of a text.
    Discrete,
    Wait,
    Group,
}

/// The timing that has yet to be set, for telling an author when setting it
/// changes nothing.
#[derive(Clone, Copy)]
struct Unset {
    /// What setting it on this animation would change.
    here: Timing,
    /// What a group around this animation would still set.
    around: Timing,
    /// The part of `around` that setting it here leaves: with `back`, only
    /// the return's is set.
    behind: Timing,
    /// Whether it does more than wait, so that `back` has something to
    /// return.
    changes: bool,
}

/// A duration and an ease: whether there is a use for each.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Timing {
    duration: bool,
    ease: bool,
}

impl Timing {
    const NEITHER: Self = Self {
        duration: false,
        ease: false,
    };
    const BOTH: Self = Self {
        duration: true,
        ease: true,
    };
}

impl Unset {
    /// Of one motion, in front of what `behind` leaves unset.
    fn motion(behind: Timing) -> Self {
        Self {
            here: Timing::BOTH,
            around: Timing::BOTH,
            behind,
            changes: true,
        }
    }
    /// Of a group, which sets what `animations` don't.
    fn group(animations: &[Animation]) -> Self {
        // One made from an empty list would use it if there were more.
        if animations.is_empty() {
            return Self::motion(Timing::NEITHER);
        }
        let any = |unset: fn(Timing) -> bool| {
            animations
                .iter()
                .any(|animation| unset(animation.timing.around))
        };
        let inside = Timing {
            duration: any(|timing| timing.duration),
            ease: any(|timing| timing.ease),
        };
        Self {
            here: inside,
            around: inside,
            behind: Timing::NEITHER,
            changes: animations
                .iter()
                .any(|animation| animation.timing.changes),
        }
    }
}

impl fmt::Debug for Animation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Animation")
            .field("parts", &self.parts)
            .finish_non_exhaustive()
    }
}

impl Animation {
    fn single(inner: canvas::Animation, kind: Kind) -> Self {
        let mut timing = Unset::motion(Timing::NEITHER);
        if let Kind::Wait = kind {
            timing.around = Timing::NEITHER;
            timing.changes = false;
        }
        Self {
            inner,
            kind,
            timing,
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
        within_limits(parts, depth)?;
        let timing = Unset::group(&animations);
        let animations = animations
            .into_iter()
            .map(|animation| animation.inner)
            .collect();
        Ok(Self {
            inner: make(animations),
            kind: Kind::Group,
            timing,
            parts,
            depth,
        })
    }

    pub(crate) fn wait(duration: Duration) -> Self {
        Self::single(wait(duration), Kind::Wait)
    }
    pub(crate) fn chain(
        animations: Vec<Self>,
    ) -> Result<Self, Error> {
        Self::group(animations, chain)
    }
    pub(crate) fn all(animations: Vec<Self>) -> Result<Self, Error> {
        Self::group(animations, all)
    }
    pub(crate) fn any(animations: Vec<Self>) -> Result<Self, Error> {
        Self::group(animations, any)
    }
    pub(crate) fn flow(
        interval: Duration,
        animations: Vec<Self>,
    ) -> Result<Self, Error> {
        Self::group(animations, |animations| {
            flow(interval, animations)
        })
    }

    /// Whether [`over`](Self::over) would change anything.
    pub(crate) fn uses_duration(&self) -> bool {
        self.timing.here.duration
    }
    /// Whether [`ease`](Self::ease) would change anything.
    pub(crate) fn uses_ease(&self) -> bool {
        self.timing.here.ease
    }

    /// Set how long it takes, replacing an earlier duration.
    pub(crate) fn over(
        mut self,
        duration: Duration,
    ) -> Result<Self, Error> {
        self.timing.around.duration = self.timing.behind.duration;
        let inner = self.inner.try_over(duration)?;
        Ok(Self { inner, ..self })
    }
    /// Set its curve, replacing an earlier one.
    pub(crate) fn ease(
        mut self,
        ease: EaseFn,
    ) -> Result<Self, Error> {
        self.timing.around.ease = self.timing.behind.ease;
        let inner = self.inner.try_ease(ease)?;
        Ok(Self { inner, ..self })
    }
    /// Let a spring decide its duration and curve.
    pub(crate) fn spring(
        mut self,
        spring: Spring,
    ) -> Result<Self, Error> {
        match self.kind {
            Kind::Group => return Err(Error::GroupSpring),
            Kind::Discrete => return Err(Error::DiscreteSpring),
            Kind::Change | Kind::Wait => {}
        }
        self.timing.around = self.timing.behind;
        let inner = self.inner.try_spring(spring)?;
        Ok(Self { inner, ..self })
    }
    /// Let it take over from a running animation of the same thing.
    pub(crate) fn interrupt(self) -> Self {
        Self {
            inner: self.inner.interrupt(),
            // It is wrapped, so it nests as a group does.
            depth: self.depth + 1,
            ..self
        }
    }
    /// Return what it changes afterwards. Timing set after this is the
    /// return's.
    pub(crate) fn back(self) -> Result<Self, Error> {
        // Each change inside may need one more to return it.
        let parts = self.parts.saturating_mul(2);
        let depth = self.depth + 1;
        within_limits(parts, depth)?;
        Ok(Self {
            inner: self.inner.back(),
            // A group's return is one motion, so it can spring.
            kind: match self.kind {
                Kind::Group => Kind::Change,
                other => other,
            },
            timing: if self.timing.changes {
                Unset::motion(self.timing.around)
            } else {
                self.timing
            },
            parts,
            depth,
        })
    }
    /// Start it this much later.
    pub(crate) fn delay(
        self,
        duration: Duration,
    ) -> Result<Self, Error> {
        Self::chain(vec![Self::wait(duration), self])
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

/// What `to` changes: a signal, or a property of an object in the scene.
#[derive(Clone)]
pub(crate) struct Animatable {
    to: Arc<To>,
    /// Its x and y, if they can be animated on their own.
    parts: Option<Arc<Parts>>,
}

type To = dyn Fn(Fixed) -> Option<canvas::Animation> + Send + Sync;
type Parts =
    dyn Fn(Axis, &canvas::Scene) -> (Expr, Animatable) + Send + Sync;

/// Which part of a point.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Axis {
    X,
    Y,
}

impl fmt::Debug for Animatable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Animatable").finish_non_exhaustive()
    }
}

impl Animatable {
    /// Something holding a `T`, which `to` changes to a value.
    pub(crate) fn new<T: FromFixed>(
        to: impl Fn(T) -> canvas::Animation + Send + Sync + 'static,
    ) -> Self {
        Self {
            to: Arc::new(move |target| {
                T::from_fixed(target).map(&to)
            }),
            parts: None,
        }
    }

    /// Let its x and y, which `parts` gives, be animated on their own.
    pub(crate) fn with_parts(
        self,
        parts: impl Fn(Axis, &canvas::Scene) -> (Expr, Self)
        + Send
        + Sync
        + 'static,
    ) -> Self {
        let parts = Some(Arc::new(parts) as Arc<Parts>);
        Self { parts, ..self }
    }

    /// One part of a point as an expression, and what animates it. `None`
    /// if it can't be animated on its own.
    pub(crate) fn part(
        &self,
        axis: Axis,
        scene: &canvas::Scene,
    ) -> Option<(Expr, Self)> {
        self.parts.as_ref().map(|parts| parts(axis, scene))
    }

    /// A signal starting at `initial`, also as an expression. Bools and
    /// texts can't blend, so theirs change at the end of an animation.
    pub(crate) fn signal(initial: Fixed) -> (Expr, Self) {
        fn both<T: ExprValue + FromFixed>(
            signal: Signal<T>,
        ) -> (Expr, Animatable) {
            let expr = signal.expr();
            (expr, Animatable::new(move |value: T| signal.to(value)))
        }
        match initial {
            Fixed::Number(number) => both(signal(number)),
            Fixed::Bool(value) => both(Signal::discrete(value)),
            Fixed::Vector([x, y]) => both(signal(Point::new(x, y))),
            Fixed::Color(color) => both(signal(Color::new(color))),
            Fixed::Text(text) => both(Signal::discrete(text)),
        }
    }

    /// A change to `target`, or `None` if it is of another type.
    pub(crate) fn to(&self, target: Fixed) -> Option<Animation> {
        let kind = match target {
            Fixed::Bool(_) | Fixed::Text(_) => Kind::Discrete,
            _ => Kind::Change,
        };
        (self.to)(target).map(|inner| Animation::single(inner, kind))
    }
}

/// A type scripts can animate.
pub(crate) trait FromFixed: Sized + 'static {
    /// `None` if `value` is of another type.
    fn from_fixed(value: Fixed) -> Option<Self>;
}

macro_rules! from_fixed {
    ($($type:ty: $value:pat => $result:expr;)+) => {$(
        impl FromFixed for $type {
            fn from_fixed(value: Fixed) -> Option<Self> {
                match value {
                    $value => Some($result),
                    _ => None,
                }
            }
        }
    )+};
}
from_fixed! {
    f64: Fixed::Number(number) => number;
    bool: Fixed::Bool(value) => value;
    Point: Fixed::Vector([x, y]) => Self::new(x, y);
    Color: Fixed::Color(color) => Self::new(color);
    Arc<str>: Fixed::Text(text) => text;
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
        sine quad cubic quart quint expo circ back elastic bounce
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

/// A named spring, such as `presets::SNAPPY`.
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    /// Its name.
    pub name: &'static str,
    /// How it moves, in a sentence.
    pub doc: &'static str,
    /// The spring.
    pub spring: Spring,
}

/// Every named spring. Languages offer them under `presets`.
pub fn presets() -> impl Iterator<Item = Preset> {
    [
        ("SMOOTH", "Doesn't overshoot.", presets::SMOOTH),
        ("SNAPPY", "Overshoots slightly.", presets::SNAPPY),
        ("BOUNCY", "Overshoots visibly.", presets::BOUNCY),
    ]
    .into_iter()
    .map(|(name, doc, spring)| Preset {
        name,
        doc,
        spring: spring.into(),
    })
}
