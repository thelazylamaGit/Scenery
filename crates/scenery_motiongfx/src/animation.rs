//! [`Animation`] values, the group functions that combine them, and how
//! `compile` turns them into core timeline fragments.
//!
//! An `Animation` is a description: nothing happens until
//! [`Scene::compile`](crate::Scene::compile) lowers it, so animations can be
//! built anywhere, returned from functions, stored, cloned and reused.
//! Lowering walks the tree once, in order, combining fragments with core's
//! own `chain`/`all`/`any`/`flow`. Markers and events lower to core cues,
//! which those combinators shift like clips. See
//! `docs/authoring-redesign.md` for the representation and its costs.

use crate::{
    AnimationDefaults, CompileContext, Field, Interp, Property,
    Spring, SpringError, Target, World, bindings::PropertyKey,
    spring::SpringCurves,
};
use motiongfx::prelude::*;
use motiongfx::subject::SubjectId;
use std::collections::HashSet;
use std::{
    any::Any,
    borrow::Cow,
    panic::Location,
    sync::{Arc, Mutex},
    time::Duration,
};

/// The name of a [`marker`]. Literal names are borrowed, not allocated.
pub type MarkerName = Cow<'static, str>;

/// One animation: a property, signal or text-selection change, a group,
/// a wait, a marker or an event. Build them with property methods
/// (`square.shift(..)`, `signal.to(..)`), [`chain`], [`all`], [`any`],
/// [`flow`], [`wait`], [`marker`] and [`event`].
///
/// `M` is the scene's model. [`canvas`](crate::canvas) exports
/// `Animation` with its 2D model filled in, so 2D code writes plain
/// `Animation`.
///
/// ```
/// use motiongfx::prelude::{ms, s};
/// use scenery_motiongfx::{Animate, Animation, all, chain, signal, wait};
/// let x = signal(0.0);
/// let y = signal(0.0);
/// let move_then_rise: Animation<()> = chain([
///     x.to(100.0).over(ms(500)),
///     wait(ms(200)),
///     all([x.to(0.0), y.to(50.0)]).delay(s(1)),
/// ]);
/// ```
#[must_use = "an animation does nothing until it is passed to `scene.compile(..)` or a group"]
pub struct Animation<M>(Node<M>);

enum Node<M> {
    Step(Arc<dyn Step<M>>, Timing),
    Group(Order, Vec<Animation<M>>),
    Wait(Duration),
    Marker(MarkerName, &'static Location<'static>),
    /// A payload for another crate (such as a sound) and how long it
    /// lasts on the timeline.
    Event(Arc<dyn Any + Send + Sync>, Duration),
    /// Every change inside may interrupt a running animation of the same
    /// property; see [`Animation::interrupt`]. Boxed so the common nodes
    /// stay small.
    Interrupt(Box<Animation<M>>),
    /// The animation, then every property it changes returning to its
    /// settled value with this timing; see [`Animation::back`]. Boxed like
    /// `Interrupt`.
    Back(Box<Animation<M>>, Timing),
    /// A group whose changes take this duration and ease unless they set
    /// their own; see [`Animation::over`]. Boxed like `Interrupt`.
    Defaults(Box<Animation<M>>, GroupTiming),
    /// A layout transition whose children's moves `Arrange` combines.
    #[cfg(feature = "layout")]
    Children(
        Box<Animation<M>>,
        Arc<Arrange<M>>,
        &'static Location<'static>,
    ),
}

/// Combines a layout transition's per-child moves, in child order, into
/// one animation: `flow`, `chain` or any other.
#[cfg(feature = "layout")]
pub(crate) type Arrange<M> = dyn Fn(std::vec::IntoIter<Animation<M>>) -> Animation<M>
    + Send
    + Sync;

/// The duration and ease a group gives the changes inside that don't set
/// their own, in place of the scene's.
#[derive(Clone, Copy, Default)]
struct GroupTiming {
    over: Option<Duration>,
    ease: Option<EaseFn>,
}

#[derive(Clone, Copy)]
enum Order {
    Chain,
    All,
    Any,
    Flow(Duration),
}

impl<M> Clone for Animation<M> {
    /// Cheap: steps are shared, so only group lists are copied.
    fn clone(&self) -> Self {
        Self(match &self.0 {
            Node::Step(step, timing) => {
                Node::Step(step.clone(), timing.clone())
            }
            Node::Group(order, children) => {
                Node::Group(*order, children.clone())
            }
            Node::Wait(duration) => Node::Wait(*duration),
            Node::Marker(name, location) => {
                Node::Marker(name.clone(), location)
            }
            Node::Event(payload, length) => {
                Node::Event(payload.clone(), *length)
            }
            Node::Interrupt(inner) => Node::Interrupt(inner.clone()),
            Node::Back(inner, timing) => {
                Node::Back(inner.clone(), timing.clone())
            }
            Node::Defaults(inner, timing) => {
                Node::Defaults(inner.clone(), *timing)
            }
            #[cfg(feature = "layout")]
            Node::Children(inner, arrange, location) => {
                Node::Children(
                    inner.clone(),
                    arrange.clone(),
                    location,
                )
            }
        })
    }
}

/// Shows the tree's shape and where each change was written, for
/// example `Chain([Step(src/main.rs:10:5), Wait(1s)])`.
impl<M> std::fmt::Debug for Animation<M> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match &self.0 {
            Node::Step(_, timing) => f
                .debug_tuple("Step")
                .field(&format_args!("{}", timing.location))
                .finish(),
            Node::Group(Order::Chain, children) => {
                f.debug_tuple("Chain").field(children).finish()
            }
            Node::Group(Order::All, children) => {
                f.debug_tuple("All").field(children).finish()
            }
            Node::Group(Order::Any, children) => {
                f.debug_tuple("Any").field(children).finish()
            }
            Node::Group(Order::Flow(interval), children) => f
                .debug_tuple("Flow")
                .field(interval)
                .field(children)
                .finish(),
            Node::Wait(duration) => {
                f.debug_tuple("Wait").field(duration).finish()
            }
            Node::Marker(name, _) => {
                f.debug_tuple("Marker").field(name).finish()
            }
            Node::Event(_, length) => {
                f.debug_tuple("Event").field(length).finish()
            }
            Node::Interrupt(inner) => {
                f.debug_tuple("Interrupt").field(inner).finish()
            }
            Node::Defaults(inner, _) => {
                f.debug_tuple("Defaults").field(inner).finish()
            }
            #[cfg(feature = "layout")]
            Node::Children(inner, ..) => {
                f.debug_tuple("Children").field(inner).finish()
            }
            Node::Back(inner, timing) => f
                .debug_tuple("Back")
                .field(inner)
                .field(&format_args!("{}", timing.location))
                .finish(),
        }
    }
}

/// Timing of a single change: a tween or a spring, plus where the change
/// was written (for errors). Unset tween values fall back to the scene
/// defaults when the animation is compiled.
#[derive(Clone, Debug)]
pub struct Timing {
    motion: Motion,
    location: &'static Location<'static>,
}

#[derive(Clone, Debug)]
enum Motion {
    Tween {
        over: Option<Duration>,
        ease: Option<EaseFn>,
    },
    /// Boxed: most changes never spring, so they don't carry its size.
    Spring(Box<Spring>),
}

impl Timing {
    /// Where the animation was created, for error messages.
    pub fn location(&self) -> &'static Location<'static> {
        self.location
    }

    /// Resolve the defaults inherited by the animation inside an edit.
    #[cfg(feature = "math")]
    pub(crate) fn edit_defaults(
        &self,
        outer: AnimationDefaults,
    ) -> Option<AnimationDefaults> {
        let Motion::Tween { over, ease } = self.motion else {
            return None;
        };
        Some(AnimationDefaults {
            duration: over.unwrap_or(outer.duration),
            ease: ease.unwrap_or(outer.ease),
        })
    }

    /// Reserve exactly the child fragment's span. Its own tracks handle easing.
    #[cfg(feature = "math")]
    pub(crate) fn span(&self, duration: Duration) -> Self {
        Self {
            motion: Motion::Tween {
                over: Some(duration),
                ease: Some(ease::linear),
            },
            location: self.location,
        }
    }

    /// An instant change written at the same place, for a step whose
    /// parts switch at its start while the rest take its timing.
    #[cfg(feature = "layout")]
    pub(crate) fn instant(&self) -> Self {
        Self {
            motion: Motion::Tween {
                over: Some(Duration::ZERO),
                ease: None,
            },
            location: self.location,
        }
    }
}

/// How one change adds itself to the core timeline during `compile`.
/// Implemented for object properties and signals here, and for text
/// selections in [`canvas`](crate::canvas). Implementations resolve their
/// target, then call [`lower_change`] or [`lower_prepared_change`], which
/// also record how to return it for [`Animation::back`]: a step that
/// changes a property needs nothing else to return.
pub trait Step<M>: Send + Sync + 'static {
    /// Add this change to the timeline with `timing`, returning its
    /// fragment. Report problems with `context.report(..)` and return an
    /// empty fragment.
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment;
}

/// How to return one property a [`Animation::back`] covers, recorded by
/// the lowering helpers as its change lowers, so a return takes the
/// change's own path.
pub(crate) struct Return<M> {
    key: PropertyKey,
    lower: Arc<LowerReturn<M>>,
}

/// Lowers a [`Return`] with the `.back()`'s timing.
type LowerReturn<M> = dyn Fn(&mut CompileContext<'_, M>, &Timing) -> TrackFragment
    + Send
    + Sync;

impl<M> Clone for Return<M> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            lower: self.lower.clone(),
        }
    }
}

/// Why an animation can't take a duration, an ease or a spring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TimingError {
    /// A wait or marker was timed, or a group was given a spring.
    Untimed,
    /// An event was given an ease or a spring.
    Event,
    /// A spring was combined with a duration or an ease.
    Spring,
}

impl std::fmt::Display for TimingError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(match self {
            Self::Untimed => {
                "waits and markers have no timing of their own, and a \
                 group can't spring; set .spring() on each animation \
                 inside"
            }
            Self::Event => {
                "an event has a length but no easing or spring; set \
                 its length with .over(..)"
            }
            Self::Spring => {
                "a spring sets its own timing, so it cannot be \
                 combined with .over()/.ease() or an instant .set(..)"
            }
        })
    }
}

impl std::error::Error for TimingError {}

impl<M: 'static> Animation<M> {
    /// Wrap a custom [`Step`]. Records the caller's location for errors.
    #[track_caller]
    pub fn from_step(step: impl Step<M>) -> Self {
        Self(Node::Step(
            Arc::new(step),
            Timing {
                motion: Motion::Tween {
                    over: None,
                    ease: None,
                },
                location: Location::caller(),
            },
        ))
    }

    /// A custom [`Step`] with `timing`, as a step that splits into parts
    /// gives each part its own.
    #[cfg(feature = "layout")]
    pub(crate) fn from_step_timed(
        step: impl Step<M>,
        timing: Timing,
    ) -> Self {
        Self(Node::Step(Arc::new(step), timing))
    }

    /// This animation with the moves of the layout transition inside
    /// combined by `arrange`; see the canvas's `.children(..)`.
    #[cfg(feature = "layout")]
    pub(crate) fn with_children(
        self,
        arrange: Arc<Arrange<M>>,
        location: &'static Location<'static>,
    ) -> Self {
        Self(Node::Children(Box::new(self), arrange, location))
    }

    /// The timing of a single change. Waits and markers have none, events
    /// only a length, and a group only defaults for the changes inside.
    fn motion(&mut self) -> Result<&mut Motion, TimingError> {
        match &mut self.0 {
            Node::Step(_, timing) | Node::Back(_, timing) => {
                Ok(&mut timing.motion)
            }
            Node::Interrupt(inner) => inner.motion(),
            #[cfg(feature = "layout")]
            Node::Children(inner, ..) => inner.motion(),
            Node::Event(..) => Err(TimingError::Event),
            Node::Group(..)
            | Node::Defaults(..)
            | Node::Wait(_)
            | Node::Marker(..) => Err(TimingError::Untimed),
        }
    }

    /// The timing this group gives the changes inside, made the first
    /// time it is set; `None` if this isn't a group.
    fn group_timing(&mut self) -> Option<&mut GroupTiming> {
        if matches!(self.0, Node::Group(..)) {
            let group = std::mem::replace(
                &mut self.0,
                Node::Wait(Duration::ZERO),
            );
            self.0 = Node::Defaults(
                Box::new(Self(group)),
                GroupTiming::default(),
            );
        }
        match &mut self.0 {
            Node::Defaults(_, timing) => Some(timing),
            Node::Interrupt(inner) => inner.group_timing(),
            #[cfg(feature = "layout")]
            Node::Children(inner, ..) => inner.group_timing(),
            _ => None,
        }
    }

    /// How long this change takes. Without it, the scene default applies.
    /// On a group, how long each change inside takes unless it sets its
    /// own; a group inside can set its own in turn. On an [`event`], how
    /// long the event lasts instead of the length it was created with.
    ///
    /// # Panics
    ///
    /// At the caller's line, on a wait or marker, or on a spring.
    #[track_caller]
    pub fn over(self, duration: Duration) -> Self {
        // Not `unwrap_or_else`: a closure would lose the caller's line.
        match self.try_over(duration) {
            Ok(animation) => animation,
            Err(error) => panic!("{error}"),
        }
    }

    /// [`over`](Self::over), for callers that can't check what the
    /// animation is, such as scripts.
    ///
    /// # Errors
    ///
    /// Where `over` panics.
    pub fn try_over(
        mut self,
        duration: Duration,
    ) -> Result<Self, TimingError> {
        if let Node::Event(_, length) = &mut self.0 {
            *length = duration;
            return Ok(self);
        }
        if let Some(timing) = self.group_timing() {
            timing.over = Some(duration);
            return Ok(self);
        }
        match self.motion()? {
            Motion::Tween { over, .. } => *over = Some(duration),
            Motion::Spring(_) => return Err(TimingError::Spring),
        }
        Ok(self)
    }

    /// Easing curve. Without it, the scene default applies. On a group,
    /// the curve of each change inside unless it sets its own.
    ///
    /// # Panics
    ///
    /// At the caller's line, on a wait, marker or event, or on a spring.
    #[track_caller]
    pub fn ease(self, ease: EaseFn) -> Self {
        match self.try_ease(ease) {
            Ok(animation) => animation,
            Err(error) => panic!("{error}"),
        }
    }

    /// [`ease`](Self::ease), for callers that can't check what the
    /// animation is.
    ///
    /// # Errors
    ///
    /// Where `ease` panics.
    pub fn try_ease(
        mut self,
        ease: EaseFn,
    ) -> Result<Self, TimingError> {
        if let Some(timing) = self.group_timing() {
            timing.ease = Some(ease);
            return Ok(self);
        }
        match self.motion()? {
            Motion::Tween { ease: slot, .. } => *slot = Some(ease),
            Motion::Spring(_) => return Err(TimingError::Spring),
        }
        Ok(self)
    }

    /// Animate with a spring instead of a tween; the spring decides the
    /// duration. Invalid settings, or a spring on a discrete property, are
    /// reported by `compile`.
    ///
    /// # Panics
    ///
    /// At the caller's line, on a group, wait, marker or event, or after
    /// `.over()`, `.ease()` or `.set(..)`.
    #[track_caller]
    pub fn spring(self, spring: impl Into<Spring>) -> Self {
        match self.try_spring(spring) {
            Ok(animation) => animation,
            Err(error) => panic!("{error}"),
        }
    }

    /// [`spring`](Self::spring), for callers that can't check what the
    /// animation is.
    ///
    /// # Errors
    ///
    /// Where `spring` panics.
    pub fn try_spring(
        mut self,
        spring: impl Into<Spring>,
    ) -> Result<Self, TimingError> {
        let motion = self.motion()?;
        if let Motion::Tween { over: Some(_), .. }
        | Motion::Tween { ease: Some(_), .. } = motion
        {
            return Err(TimingError::Spring);
        }
        *motion = Motion::Spring(Box::new(spring.into()));
        Ok(self)
    }

    /// Start this animation (or group) `duration` later. Same as
    /// `chain([wait(duration), animation])`, so the delay counts towards
    /// the enclosing group's length.
    pub fn delay(self, duration: Duration) -> Self {
        chain([wait(duration), self])
    }

    /// Let this animation take over from a running animation of the same
    /// property instead of overlapping it, which `compile` reports as an
    /// error. On a group, every change inside may take over. Events have
    /// no property to take over, so an event is never cut short: it plays
    /// out even inside an interrupting group.
    ///
    /// The running animation is cut where this one starts: up to there it
    /// follows its own timing, and this one starts from the value it had
    /// reached. Only an animation that started earlier is cut; two that
    /// start at the same moment still overlap. The rest of an earlier
    /// interrupting animation that would start while this one runs (such
    /// as the fade-out after the fade-in it cut) is dropped, so a repeated
    /// "fade in, then out" can retrigger mid-fade. An animation of `x` does
    /// not cut one of the whole `position`; that is still an overlap.
    ///
    /// The value carries over at a cut, but not the speed: this animation
    /// starts its curve from the beginning. For animations that interrupt
    /// often, use an ease-out curve such as `cubic::ease_out`; an ease-in
    /// curve starts so slowly that repeatedly interrupted motion stalls.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::{ms, s};
    /// use scenery_motiongfx::{Animate, Animation, all, signal};
    /// let x = signal(0.0);
    /// // Heads for 100, but turns back towards 0 after 200 ms.
    /// let turn: Animation<()> = all([
    ///     x.to(100.0).over(s(1)),
    ///     x.to(0.0).over(ms(500)).delay(ms(200)).interrupt(),
    /// ]);
    /// ```
    pub fn interrupt(self) -> Self {
        match self.0 {
            // Nothing inside to cut with.
            Node::Wait(_)
            | Node::Marker(..)
            | Node::Event(..)
            | Node::Interrupt(_) => self,
            node => Self(Node::Interrupt(Box::new(Self(node)))),
        }
    }

    /// After this animation, return every property it changes to the
    /// value it would have settled at without it, all together. Timing
    /// set after `.back()` (`.over()`, `.ease()`, `.spring()`) applies to
    /// the return; without it the scene defaults apply.
    ///
    /// The settled value is the property's value before this animation,
    /// so a highlight goes back to how it was. If this animation
    /// [interrupts](Self::interrupt) an earlier one that also returns,
    /// it goes back to where that one would have; if it cuts any other
    /// animation, to where that one was heading. So a flash that
    /// retriggers mid-way still ends on the original colour.
    ///
    /// Sounds and markers inside aren't returned. On a wait, marker or
    /// sound, `.back()` changes nothing. `.interrupt()` and `.back()` may
    /// come in either order; both make the return part of the
    /// interrupting animation.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::ms;
    /// use scenery_motiongfx::{Animate, Animation, signal};
    /// let glow = signal(0.0);
    /// // Up to 1 over 40 ms, then back to 0 over 100 ms; a retrigger
    /// // takes over and still ends at 0.
    /// let flash: Animation<()> = glow
    ///     .to(1.0)
    ///     .over(ms(40))
    ///     .back()
    ///     .over(ms(100))
    ///     .interrupt();
    /// ```
    #[track_caller]
    pub fn back(self) -> Self {
        match self.0 {
            // Nothing inside to return.
            Node::Wait(_) | Node::Marker(..) | Node::Event(..) => {
                self
            }
            // Keep `.interrupt()` outermost, so the return is part of the
            // interrupting animation.
            Node::Interrupt(inner) => {
                Self(Node::Interrupt(Box::new(inner.back())))
            }
            node => Self(Node::Back(
                Box::new(Self(node)),
                Timing {
                    motion: Motion::Tween {
                        over: None,
                        ease: None,
                    },
                    location: Location::caller(),
                },
            )),
        }
    }

    /// Wait `duration` after this animation: the counterpart of
    /// [`delay`](Self::delay). Same as `chain([animation, wait(duration)])`.
    pub fn wait(self, duration: Duration) -> Self {
        chain([self, wait(duration)])
    }

    /// Lower this tree into one core fragment, in source order. Child
    /// fragments stream straight into core's combinators.
    pub(crate) fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
    ) -> TrackFragment {
        match &self.0 {
            Node::Step(step, timing) => step.lower(context, timing),
            Node::Group(Order::Flow(interval), children) => {
                lower_flow(*interval, children, context)
            }
            Node::Group(order, children) => {
                let fragments =
                    children.iter().map(|child| child.lower(context));
                match order {
                    Order::Chain => fragments.ord_chain(),
                    Order::Any => fragments.ord_any(),
                    _ => fragments.ord_all(),
                }
            }
            Node::Wait(duration) => TrackFragment::silent(*duration),
            Node::Marker(name, location) => context
                .register_marker(name, location)
                .map_or_else(TrackFragment::new, TrackFragment::cue),
            Node::Event(payload, length) => {
                let id =
                    context.register_event(payload.clone(), *length);
                let mut fragment = TrackFragment::silent(*length);
                fragment.add_cue(id, Duration::ZERO);
                fragment
            }
            Node::Interrupt(inner) => {
                inner.lower(context).interrupting()
            }
            Node::Defaults(inner, timing) => {
                let outer = context.defaults;
                if let Some(over) = timing.over {
                    context.defaults.duration = over;
                }
                if let Some(ease) = timing.ease {
                    context.defaults.ease = ease;
                }
                let fragment = inner.lower(context);
                context.defaults = outer;
                fragment
            }
            Node::Back(inner, timing) => {
                // The changes inside record their returns as they lower.
                let outer = context.returns.replace(Vec::new());
                let fragment = inner.lower(context);
                let returns =
                    std::mem::replace(&mut context.returns, outer)
                        .unwrap_or_default();
                // A `.back()` around this one returns them too.
                if let Some(outer) = &mut context.returns {
                    outer.extend(returns.iter().cloned());
                }
                let returns = widest_returns(returns)
                    .map(|back| (back.lower)(context, timing))
                    .collect::<Vec<_>>();
                fragment.with_back(returns.ord_all())
            }
            #[cfg(feature = "layout")]
            Node::Children(inner, arrange, location) => {
                let outer = context.children.replace(arrange.clone());
                let fragment = inner.lower(context);
                // A transition inside takes it.
                let unused =
                    std::mem::replace(&mut context.children, outer);
                if unused.is_some() {
                    context.report(AnimationError {
                        location,
                        kind: AnimationErrorKind::Target(Arc::new(
                            NoTransition,
                        )),
                    });
                }
                fragment
            }
        }
    }
}

/// `.children(..)` on an animation with no layout transition inside.
#[cfg(feature = "layout")]
#[derive(Debug)]
struct NoTransition;

#[cfg(feature = "layout")]
impl std::fmt::Display for NoTransition {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(
            ".children(..) arranges the moves of a layout transition \
             (`.layout().to(..)`), and this animation has none",
        )
    }
}

#[cfg(feature = "layout")]
impl std::error::Error for NoTransition {}

/// The returns to lower, one per property: the first change of each, and
/// none for a part (`position.x`) whose whole (`position`) also returns.
/// Linear in the number of changes: each is a set lookup, plus one per
/// wider path it has.
fn widest_returns<M>(
    returns: Vec<Return<M>>,
) -> impl Iterator<Item = Return<M>> {
    let all = returns
        .iter()
        .map(|back| back.key.clone())
        .collect::<HashSet<_>>();
    let mut kept = HashSet::new();
    returns.into_iter().filter_map(move |back| {
        let covered =
            back.key.wholes().any(|whole| all.contains(&whole));
        (!covered && kept.insert(back.key.clone())).then_some(back)
    })
}

/// `flow` gives each child a slot `interval` apart, but a marker takes no
/// slot: it names where the next child starts, or the group's end if no
/// child follows it.
fn lower_flow<M: 'static>(
    interval: Duration,
    children: &[Animation<M>],
    context: &mut CompileContext<'_, M>,
) -> TrackFragment {
    let last_slot = children
        .iter()
        .rposition(|child| !matches!(child.0, Node::Marker(..)));
    let mut slots = 0;
    // Each marker's slot start, or `None` for the group's end.
    let mut markers = Vec::new();
    let mut fragment = children
        .iter()
        .enumerate()
        .filter_map(|(index, child)| match &child.0 {
            Node::Marker(name, location) => {
                if let Some(id) =
                    context.register_marker(name, location)
                {
                    let follows =
                        last_slot.is_some_and(|last| index < last);
                    markers.push((
                        id,
                        follows.then(|| interval * slots),
                    ));
                }
                None
            }
            _ => {
                slots += 1;
                Some(child.lower(context))
            }
        })
        .ord_flow(interval);
    for (id, time) in markers {
        let time = time.unwrap_or(fragment.duration());
        fragment.add_cue(id, time);
    }
    fragment
}

fn group<M: 'static>(
    order: Order,
    animations: impl IntoIterator<Item = Animation<M>>,
) -> Animation<M> {
    Animation(Node::Group(order, animations.into_iter().collect()))
}

/// Run animations one after another.
pub fn chain<M: 'static>(
    animations: impl IntoIterator<Item = Animation<M>>,
) -> Animation<M> {
    group(Order::Chain, animations)
}

/// Start animations together; the group lasts as long as the longest.
pub fn all<M: 'static>(
    animations: impl IntoIterator<Item = Animation<M>>,
) -> Animation<M> {
    group(Order::All, animations)
}

/// Start animations together; the group ends when the shortest one does.
///
/// The longer animations keep running past the group's end, so whatever
/// follows in a [`chain`] starts while they finish. With a [`wait`] inside,
/// what follows starts at most that long after the group starts.
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::{ms, s};
/// use scenery_motiongfx::{Animate, Animation, any, chain, signal};
/// let x = signal(0.0);
/// let y = signal(0.0);
/// // `y` starts rising 500 ms in, while `x` is still moving.
/// let overlap: Animation<()> = chain([
///     any([x.to(100.0).over(s(2)), y.to(10.0).over(ms(500))]),
///     y.to(50.0),
/// ]);
/// ```
pub fn any<M: 'static>(
    animations: impl IntoIterator<Item = Animation<M>>,
) -> Animation<M> {
    group(Order::Any, animations)
}

/// Start animations `interval` apart; the group lasts until the last ends.
pub fn flow<M: 'static>(
    interval: Duration,
    animations: impl IntoIterator<Item = Animation<M>>,
) -> Animation<M> {
    group(Order::Flow(interval), animations)
}

/// A pause. Inside [`all`] it does not delay siblings, which all start
/// together; use `.delay(..)` for that.
pub fn wait<M: 'static>(duration: Duration) -> Animation<M> {
    Animation(Node::Wait(duration))
}

/// A named point in time, read after compiling with
/// [`CompiledScene::marker`](crate::CompiledScene::marker). In a [`chain`]
/// it is where the previous step ends; in [`all`] and [`any`], the group
/// start; in
/// [`flow`], where the next child starts (it takes no slot). Names must be
/// unique; `compile` reports duplicates with both locations.
#[track_caller]
pub fn marker<M: 'static>(
    name: impl Into<MarkerName>,
) -> Animation<M> {
    Animation(Node::Marker(name.into(), Location::caller()))
}

/// A timed event carrying `payload` for another crate to act on, lasting
/// `length` on the timeline (change it with `.over(..)`).
///
/// Events are how adapters such as `audio` put things that aren't
/// property changes, like sounds, on the timeline. Each is placed like any
/// other animation: in a [`chain`] the next step starts after it, and in
/// [`all`] it can lengthen the group. After compiling,
/// [`CompiledScene::events`](crate::CompiledScene::events) lists every
/// event of a payload type with its start time. Sampling ignores events.
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::ms;
/// use scenery_motiongfx::{Animation, chain, event};
/// #[derive(Debug, PartialEq)]
/// struct Caption(&'static str);
/// let captions: Animation<()> = chain([
///     event(Caption("Hello"), ms(800)),
///     event(Caption("World"), ms(800)).over(ms(500)),
/// ]);
/// ```
pub fn event<M: 'static, E: Send + Sync + 'static>(
    payload: E,
    length: Duration,
) -> Animation<M> {
    Animation(Node::Event(Arc::new(payload), length))
}

pub(crate) type PropertyResult<I, S, T> =
    Result<Property<I, S, T>, AnimationErrorKind>;

/// Reconstruct a property only when its animation is used. Immediate
/// targets store just an ID, while queries and signals register here.
pub(crate) trait PropertySource<M>: ThreadSafe {
    type Id: SubjectId;
    type Source: Clone + ThreadSafe;
    type Value: Clone + ThreadSafe;
    fn resolve_property(
        &self,
        context: &mut CompileContext<'_, M>,
    ) -> PropertyResult<Self::Id, Self::Source, Self::Value>;
}

impl<M, I, S, T> PropertySource<M> for Property<I, S, T>
where
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
{
    type Id = I;
    type Source = S;
    type Value = T;
    fn resolve_property(
        &self,
        _: &mut CompileContext<'_, M>,
    ) -> Result<Self, AnimationErrorKind> {
        Ok(*self)
    }
}

impl<M, I, F> PropertySource<M> for Target<I, F>
where
    I: SubjectId,
    F::State: Clone + ThreadSafe,
    F::Value: Clone + ThreadSafe,
    F: Field,
{
    type Id = I;
    type Source = F::State;
    type Value = F::Value;
    fn resolve_property(
        &self,
        _: &mut CompileContext<'_, M>,
    ) -> PropertyResult<I, F::State, F::Value> {
        Ok(self.property())
    }
}

/// What a change sets its property to, as an animation keeps it until it
/// compiles (possibly more than once). `pub` only so the sealed
/// `Build` trait can name it; this module isn't public, so other crates
/// can't.
#[derive(Clone)]
pub enum Change<T, F> {
    /// A value, given to core as data: no closure, so no allocation.
    To(T),
    /// A calculation from the value at the change's start.
    With(F),
    /// From a value to the one at the change's start: an entrance.
    From(T),
}

impl<T: std::fmt::Debug, F> std::fmt::Debug for Change<T, F> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match self {
            Self::To(value) => {
                f.debug_tuple("To").field(value).finish()
            }
            Self::With(_) => f.write_str("With(..)"),
            Self::From(value) => {
                f.debug_tuple("From").field(value).finish()
            }
        }
    }
}

/// The calculation type of a change to a fixed value, which has none.
pub(crate) type NoCalculation<T> = fn(&T) -> T;

/// An object-field change: the field and what it changes to.
struct PropertyStep<P, T, F> {
    source: P,
    target: Change<T, F>,
}

impl<M, P, F> Step<M> for PropertyStep<P, P::Value, F>
where
    M: 'static,
    P: PropertySource<M>,
    F: Fn(&P::Value) -> P::Value + Clone + ThreadSafe,
    World<M>: SubjectSource<P::Id, P::Source>,
{
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        match self.source.resolve_property(context) {
            Ok(property) => {
                self.target.lower(context, property, timing)
            }
            Err(kind) => report(context, timing, kind),
        }
    }
}

/// Build a change without resolving its source until compilation.
#[track_caller]
pub(crate) fn change<M, P, F>(
    source: P,
    target: Change<P::Value, F>,
) -> Animation<M>
where
    M: 'static,
    P: PropertySource<M>,
    F: Fn(&P::Value) -> P::Value + Clone + ThreadSafe,
    World<M>: SubjectSource<P::Id, P::Source>,
{
    Animation::from_step(PropertyStep { source, target })
}

impl<T, F> Change<T, F>
where
    T: Clone + ThreadSafe,
    F: Fn(&T) -> T + Clone + ThreadSafe,
{
    /// Register this change of `property` with the core builder, timed
    /// like [`lower_change`].
    pub(crate) fn lower<M, I, S>(
        &self,
        context: &mut CompileContext<'_, M>,
        property: Property<I, S, T>,
        timing: &Timing,
    ) -> TrackFragment
    where
        M: 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        World<M>: SubjectSource<I, S>,
    {
        match self {
            Self::To(value) => {
                lower_to(context, property, timing, |b, id, path| {
                    b.to_builder(id, path, value.clone())
                })
            }
            Self::With(calculate) => lower_change(
                context,
                property,
                calculate.clone(),
                timing,
            ),
            Self::From(start) => {
                lower_to(context, property, timing, |b, id, path| {
                    b.from_builder(id, path, start.clone())
                })
            }
        }
    }

    /// Register this change of `property` along a path `prepare` works
    /// out from its start and end; see [`lower_prepared_change`].
    pub(crate) fn lower_prepared<M, I, S, P, G, E>(
        &self,
        context: &mut CompileContext<'_, M>,
        property: Property<I, S, T>,
        prepare: P,
        timing: &Timing,
    ) -> TrackFragment
    where
        M: 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        World<M>: SubjectSource<I, S>,
        P: Fn(&T, &T) -> Result<G, E> + ThreadSafe,
        G: Fn(f32) -> T + ThreadSafe,
        E: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        match self {
            Self::To(value) => lower_prepared(
                context,
                property,
                prepare,
                timing,
                |b, id, path| b.to_builder(id, path, value.clone()),
            ),
            Self::With(calculate) => lower_prepared_change(
                context,
                property,
                calculate.clone(),
                prepare,
                timing,
            ),
            Self::From(start) => lower_prepared(
                context,
                property,
                prepare,
                timing,
                |b, id, path| b.from_builder(id, path, start.clone()),
            ),
        }
    }
}

/// Register one change with the core builder: a spring if set (refused
/// on discrete properties), otherwise the change's own duration and ease,
/// falling back to the scene defaults. Problems are reported with the
/// change's location.
pub fn lower_change<M, I, S, T>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    target: impl Action<T>,
    timing: &Timing,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
{
    lower_to(context, property, timing, |b, id, path| {
        b.act_builder(id, path, target)
    })
}

/// Register a change whose target preparation can fail during timeline baking.
///
/// Like [`lower_change`], preparation reads the value at the action's start.
/// Failures become [`AnimationErrorKind::Target`] errors returned by
/// [`Scene::try_compile`](crate::Scene::try_compile), with the action's location.
/// A failed target holds its start value while the remaining actions are checked.
pub fn lower_fallible_change<M, I, S, T, E>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    prepare: impl Fn(&T) -> Result<T, E> + ThreadSafe,
    timing: &Timing,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    E: std::error::Error + ThreadSafe,
    World<M>: SubjectSource<I, S>,
{
    let errors = context.cache::<BakingErrors>().clone();
    let location = timing.location;
    lower_change(
        context,
        property,
        move |start: &T| {
            prepare(start).unwrap_or_else(|error| {
                errors.push(location, error.into());
                start.clone()
            })
        },
        timing,
    )
}

/// Register one change along a path worked out from its start and end
/// when it bakes, timed like [`lower_change`].
///
/// Use this when the path depends on both ends and is costly to work out
/// per sample, such as a zoom's arc. `prepare` runs once per bake, after
/// `target` resolves the end; its path is then called with the eased or
/// sprung progress, and should pass through the start at 0 and the end
/// at 1. Return `Ok` for a path that cannot fail; the error can be any
/// error type, or a boxed one when a path can fail in several ways.
///
/// # Errors
///
/// A failed `prepare` becomes an [`AnimationErrorKind::Target`] error
/// returned by [`Scene::try_compile`](crate::Scene::try_compile), with
/// the change's location. The change then follows the property's own
/// interpolation while the remaining actions are checked.
pub fn lower_prepared_change<M, I, S, T, P, F, E>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    target: impl Action<T>,
    prepare: P,
    timing: &Timing,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
    P: Fn(&T, &T) -> Result<F, E> + ThreadSafe,
    F: Fn(f32) -> T + ThreadSafe,
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    lower_prepared(
        context,
        property,
        prepare,
        timing,
        |b, id, path| b.act_builder(id, path, target),
    )
}

/// Register a change like [`lower_prepared_change`], whose return for
/// [`Animation::back`] follows `back`'s path instead of `prepare`'s:
/// `back` is called with the return's start (where the change left the
/// property) and end (its settled value).
///
/// # Errors
///
/// As for [`lower_prepared_change`], for either path.
pub fn lower_prepared_change_with_return<
    M,
    I,
    S,
    T,
    P,
    F,
    E,
    R,
    G,
    D,
>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    target: impl Action<T>,
    prepare: P,
    back: R,
    timing: &Timing,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
    P: Fn(&T, &T) -> Result<F, E> + ThreadSafe,
    F: Fn(f32) -> T + ThreadSafe,
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
    R: Fn(&T, &T) -> Result<G, D> + ThreadSafe,
    G: Fn(f32) -> T + ThreadSafe,
    D: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    lower_prepared_returning(
        context,
        property,
        Arc::new(prepare),
        Arc::new(back),
        timing,
        |b, id, path| b.act_builder(id, path, target),
    )
}

#[derive(Clone, Default)]
pub(crate) struct BakingErrors(Arc<Mutex<Vec<AnimationError>>>);
impl BakingErrors {
    /// Record `error`, found while baking the change written at
    /// `location`.
    fn push(
        &self,
        location: &'static Location<'static>,
        error: Box<dyn std::error::Error + Send + Sync>,
    ) {
        self.0
            .lock()
            .expect("bake errors mutex is not poisoned")
            .push(AnimationError {
                location,
                kind: AnimationErrorKind::Target(Arc::from(error)),
            });
    }
    /// Fail with every error recorded since the last check.
    pub(crate) fn check(&self) -> Result<(), crate::CompileError> {
        let errors = std::mem::take(
            &mut *self
                .0
                .lock()
                .expect("bake errors mutex is not poisoned"),
        );
        if errors.is_empty() {
            Ok(())
        } else {
            Err(crate::CompileError::Animation(errors))
        }
    }
}

/// Register the change `build` makes for `property`, like
/// [`lower_action`], and record a return to its settled value for a
/// [`Animation::back`] around it.
fn lower_to<M, I, S, T, B>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    timing: &Timing,
    build: B,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
    B: for<'b, 'w> FnOnce(
        &'b mut TimelineBuilder<'w, World<M>>,
        I,
        Path<S, T>,
    ) -> ActionBuilder<'b, T>,
{
    remember_return(context, property, lower_return);
    lower_action(context, property, timing, build)
}

/// Record `lower` as how to return `property`, if a [`Animation::back`]
/// is being lowered; otherwise nothing, so changes outside one pay only
/// the check.
pub(crate) fn remember_return<M, I, S, T, L>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    lower: L,
) where
    M: 'static,
    I: SubjectId,
    S: 'static,
    T: 'static,
    L: Fn(
            &mut CompileContext<'_, M>,
            Property<I, S, T>,
            &Timing,
        ) -> TrackFragment
        + ThreadSafe,
{
    if let Some(returns) = &mut context.returns {
        returns.push(Return {
            key: PropertyKey::of(property),
            lower: Arc::new(move |context, timing| {
                lower(context, property, timing)
            }),
        });
    }
}

/// Return `property` to the value it would have settled at, timed like
/// [`lower_change`]: what a [`Animation::back`] lowers for a change.
pub(crate) fn lower_return<M, I, S, T>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    timing: &Timing,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
{
    lower_action(context, property, timing, |b, id, path| {
        b.back_builder(id, path)
    })
}

/// Register the action `build` makes for `property` with the core
/// builder, timed like [`lower_change`].
fn lower_action<M, I, S, T, B>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    timing: &Timing,
    build: B,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
    B: for<'b, 'w> FnOnce(
        &'b mut TimelineBuilder<'w, World<M>>,
        I,
        Path<S, T>,
    ) -> ActionBuilder<'b, T>,
{
    if let Motion::Spring(_) = timing.motion
        && let Interp::Discrete = property.interp
    {
        return report(
            context,
            timing,
            AnimationErrorKind::DiscreteSpring,
        );
    }
    let interp = property.interp.function();
    lower_interpolated(context, property, timing, |b, id, path| {
        build(b, id, path).with_interp(interp)
    })
}

/// Register the change `build` makes for `property` along a path
/// `prepare` works out from its start and end, like [`lower_along`], and
/// record a return along the same kind of path for a [`Animation::back`]
/// around it.
fn lower_prepared<M, I, S, T, B, P, F, E>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    prepare: P,
    timing: &Timing,
    build: B,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
    B: for<'b, 'w> FnOnce(
        &'b mut TimelineBuilder<'w, World<M>>,
        I,
        Path<S, T>,
    ) -> ActionBuilder<'b, T>,
    P: Fn(&T, &T) -> Result<F, E> + ThreadSafe,
    F: Fn(f32) -> T + ThreadSafe,
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let prepare = Arc::new(prepare);
    lower_prepared_returning(
        context,
        property,
        prepare.clone(),
        prepare,
        timing,
        build,
    )
}

/// Register the change `build` makes for `property` along `prepare`'s
/// path, recording a return along `back`'s.
fn lower_prepared_returning<M, I, S, T, B, P, F, E, R, G, D>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    prepare: Arc<P>,
    back: Arc<R>,
    timing: &Timing,
    build: B,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
    B: for<'b, 'w> FnOnce(
        &'b mut TimelineBuilder<'w, World<M>>,
        I,
        Path<S, T>,
    ) -> ActionBuilder<'b, T>,
    P: Fn(&T, &T) -> Result<F, E> + ThreadSafe,
    F: Fn(f32) -> T + ThreadSafe,
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
    R: Fn(&T, &T) -> Result<G, D> + ThreadSafe,
    G: Fn(f32) -> T + ThreadSafe,
    D: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    remember_return(
        context,
        property,
        move |context, property, timing| {
            lower_along(
                context,
                property,
                back.clone(),
                timing,
                |b, id, path| b.back_builder(id, path),
            )
        },
    );
    lower_along(context, property, prepare, timing, build)
}

/// Register the action `build` makes for `property` along a path
/// `prepare` works out from its start and end, timed like
/// [`lower_change`]. A failure is reported with the change's location,
/// and the action falls back to the property's own interpolation.
fn lower_along<M, I, S, T, B, P, F, E>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    prepare: Arc<P>,
    timing: &Timing,
    build: B,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
    B: for<'b, 'w> FnOnce(
        &'b mut TimelineBuilder<'w, World<M>>,
        I,
        Path<S, T>,
    ) -> ActionBuilder<'b, T>,
    P: Fn(&T, &T) -> Result<F, E> + ThreadSafe,
    F: Fn(f32) -> T + ThreadSafe,
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let errors = context.cache::<BakingErrors>().clone();
    let location = timing.location;
    let interp = property.interp.function();
    let prepare = move |start: &T, end: &T| {
        let path = match prepare(start, end) {
            Ok(path) => PreparedPath::Prepared(path),
            Err(error) => {
                errors.push(location, error.into());
                PreparedPath::Fallback {
                    interp,
                    start: start.clone(),
                    end: end.clone(),
                }
            }
        };
        move |progress: f32| path.at(progress)
    };
    lower_interpolated(context, property, timing, |b, id, path| {
        build(b, id, path).with_prepared_interp(prepare)
    })
}

/// A prepared path, or the property's interpolation if preparing failed.
enum PreparedPath<F, T> {
    Prepared(F),
    Fallback {
        interp: InterpFn<T>,
        start: T,
        end: T,
    },
}

impl<F: Fn(f32) -> T, T> PreparedPath<F, T> {
    fn at(&self, progress: f32) -> T {
        match self {
            Self::Prepared(path) => path(progress),
            Self::Fallback { interp, start, end } => {
                interp(start, end, progress)
            }
        }
    }
}

/// Register the interpolated action `build` makes for `property` with
/// the core builder, timed like [`lower_change`].
fn lower_interpolated<M, I, S, T, B>(
    context: &mut CompileContext<'_, M>,
    property: Property<I, S, T>,
    timing: &Timing,
    build: B,
) -> TrackFragment
where
    M: 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    World<M>: SubjectSource<I, S>,
    B: for<'b, 'w> FnOnce(
        &'b mut TimelineBuilder<'w, World<M>>,
        I,
        Path<S, T>,
    ) -> InterpActionBuilder<'b, T>,
{
    let defaults = context.defaults;
    let action =
        build(&mut context.builder, property.id, property.path);
    let played = play(action, timing, defaults, &mut context.springs);
    finish(context, timing, played)
}

/// Play `action` with `timing`: a spring if set, its curve shared through
/// `springs`, otherwise its duration and ease, falling back to `defaults`.
fn play<T: 'static>(
    action: InterpActionBuilder<'_, T>,
    timing: &Timing,
    defaults: AnimationDefaults,
    springs: &mut SpringCurves,
) -> Result<(ActionId, TrackFragment), SpringError> {
    let id = action.id();
    let fragment = match &timing.motion {
        Motion::Spring(spring) => {
            action.play_spring(springs.prepare(**spring)?)
        }
        Motion::Tween { over, ease } => {
            let duration = over.unwrap_or(defaults.duration);
            // An instant change has no in-between to ease. Storing none
            // saves its entry, and a sample at that exact time reaches the
            // value even under an ease that doesn't end at 1.
            if duration.is_zero() {
                action.play(duration)
            } else {
                action
                    .with_ease(ease.unwrap_or(defaults.ease))
                    .play(duration)
            }
        }
    };
    Ok((id, fragment))
}

/// The fragment of a played change, recording where it was written so
/// `compile` can point an overlap at that line; or its spring error.
fn finish<M: 'static>(
    context: &mut CompileContext<'_, M>,
    timing: &Timing,
    played: Result<(ActionId, TrackFragment), SpringError>,
) -> TrackFragment {
    match played {
        Ok((id, fragment)) => {
            context.actions.push((id, timing.location));
            fragment
        }
        Err(error) => {
            report(context, timing, AnimationErrorKind::Spring(error))
        }
    }
}

/// Record a problem with one change; it adds no time to the timeline.
fn report<M: 'static>(
    context: &mut CompileContext<'_, M>,
    timing: &Timing,
    kind: AnimationErrorKind,
) -> TrackFragment {
    context.report(AnimationError {
        location: timing.location,
        kind,
    });
    TrackFragment::silent(Duration::ZERO)
}

/// A problem found while compiling animations, with the source location
/// of the animation that caused it.
#[derive(Debug, Clone)]
pub struct AnimationError {
    /// Where the animation was written.
    pub location: &'static Location<'static>,
    /// What is wrong with it.
    pub kind: AnimationErrorKind,
}

/// What is wrong with an animation; see [`AnimationError`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum AnimationErrorKind {
    /// `.spring()` on a property that changes instantly (text content,
    /// caps/joins).
    DiscreteSpring,
    /// Invalid spring settings.
    Spring(SpringError),
    /// A target that could not be resolved (for example a missing text
    /// selection). Downcast it to inspect the concrete error.
    Target(Arc<dyn std::error::Error + Send + Sync>),
    /// A marker name used twice; `first` is where it was first used.
    DuplicateMarker {
        /// The repeated name.
        name: MarkerName,
        /// Where the name was first used.
        first: &'static Location<'static>,
    },
    /// This change overlaps a later-written change (at `later`) on the
    /// same or an overlapping property, such as `position` and
    /// `position_x`. The later one would replace this one entirely.
    Overlap {
        /// The property this change animates.
        field: &'static str,
        /// Where the change that replaces this one was written.
        later: &'static Location<'static>,
    },
}

impl std::fmt::Display for AnimationError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        write!(f, "{}: ", self.location)?;
        match &self.kind {
            AnimationErrorKind::DiscreteSpring => f.write_str(
                "this property changes instantly and cannot spring; use .over(..) instead",
            ),
            AnimationErrorKind::Spring(error) => error.fmt(f),
            AnimationErrorKind::Target(error) => error.fmt(f),
            AnimationErrorKind::DuplicateMarker { name, first } => write!(
                f,
                "marker \"{name}\" is already used at {first}; marker names must be unique"
            ),
            AnimationErrorKind::Overlap { field, later } => write!(
                f,
                "this animation of `{field}` overlaps a later one at {later}, which would replace it; run them one after another with chain([..]), animate different properties, or add .interrupt() to the later one if it should take over from where this one is (it must start later)"
            ),
        }
    }
}

/// The message already includes the underlying error, so `source()` is
/// empty; match on [`kind`](Self::kind) to inspect it.
impl std::error::Error for AnimationError {}
