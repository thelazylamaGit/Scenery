//! [`Scene`] (building) and [`CompiledScene`] (playing), shared by every
//! model, plus the [`World`] they store objects and signals in.
use crate::simulation::{
    DEFAULT_RATE, Simulated, Simulation, SimulationStates, Stepper,
    step_index, step_time,
};
use crate::{
    BindingError, BindingPlan, PreparedBindings, Property, SignalId,
    SignalValues, SignalWorld, Source, SubjectId,
};
use motiongfx::prelude::{
    ClipId, EaseFn, Fragment, FragmentOrdering, Playhead,
    SubjectSource, ThreadSafe, Timeline,
};
use scenery_2d::{Insert, NodeId, scenery_text::fonts::NoFontsError};
use std::{
    any::{Any, TypeId},
    panic::Location,
    sync::Arc,
    time::Duration,
};

/// Problems found while compiling a scene.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum CompileError {
    /// An invalid binding, such as a cycle or two bindings writing one field.
    Binding(BindingError),
    /// Every problem found in the animations, each with the file and line
    /// of the animation that caused it.
    Animation(Vec<crate::AnimationError>),
    /// The scene has text, but the application has no fonts.
    NoFonts(NoFontsError),
}
impl From<BindingError> for CompileError {
    fn from(e: BindingError) -> Self {
        Self::Binding(e)
    }
}
impl std::fmt::Display for CompileError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match self {
            Self::Binding(e) => e.fmt(f),
            Self::NoFonts(e) => e.fmt(f),
            Self::Animation(errors) => {
                for (index, error) in errors.iter().enumerate() {
                    if index > 0 {
                        f.write_str("\n")?;
                    }
                    error.fmt(f)?;
                }
                Ok(())
            }
        }
    }
}
impl std::error::Error for CompileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        // Displays its inner error, so it forwards that error's source.
        match self {
            Self::Binding(e) => e.source(),
            Self::Animation(_) | Self::NoFonts(_) => None,
        }
    }
}

/// Everything a scene animates: the model `M` (its objects), the current
/// signal values and the sample time.
///
/// A model makes its objects animatable by implementing [`WorldObject`]
/// for each object type, with its own ID types.
pub struct World<M> {
    model: M,
    pub(crate) signals: SignalValues,
    pub(crate) simulations: SimulationStates,
    time: Duration,
    /// The timeline is copying what the fields are before anything moves
    /// them. One that inherits its value has none to copy yet; see
    /// `CompiledScene::bake_inherited`.
    pub(crate) is_capturing: bool,
}
impl<M: std::fmt::Debug> std::fmt::Debug for World<M> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("World")
            .field("model", &self.model)
            .field("time", &self.time)
            .finish_non_exhaustive()
    }
}
impl<M> World<M> {
    /// The model: the scene's objects.
    pub fn model(&self) -> &M {
        &self.model
    }
    /// The model, mutably.
    pub fn model_mut(&mut self) -> &mut M {
        &mut self.model
    }
    /// The time last sampled.
    pub fn time(&self) -> Duration {
        self.time
    }
    /// The current value of `signal`, or `None` if this scene never used it.
    pub fn signal_value<T: ThreadSafe>(
        &self,
        signal: &crate::Signal<T>,
    ) -> Option<&T> {
        self.signals.registered_value(signal)
    }
}
impl<M> SignalWorld for World<M> {
    fn signals_mut(&mut self) -> &mut SignalValues {
        &mut self.signals
    }
}
/// An object type stored in a [`World<M>`] under IDs of type `I`, such as
/// a 2D model's circles under `CircleId`. Implementing it makes the type
/// animatable in every world with that model.
///
/// Implement this rather than core's `SubjectSource<I, Self>` for
/// `World<M>`: a blanket impl provides that, and because this is a bound
/// on the object type, a handle trait can require it. A function generic
/// over handles can then animate their fields without its own
/// `where World<M>: SubjectSource<..>` clause.
pub trait WorldObject<I, M>: Sized + 'static {
    /// The object `id`, if `world` has it.
    fn get(world: &World<M>, id: I) -> Option<&Self>;
    /// The object `id`, mutably, if `world` has it.
    fn get_mut(world: &mut World<M>, id: I) -> Option<&mut Self>;
}
impl<M, I: SubjectId, S: WorldObject<I, M>> SubjectSource<I, S>
    for World<M>
{
    fn get_source(&self, id: I) -> Option<&S> {
        S::get(self, id)
    }
    fn apply_source<R>(
        &mut self,
        id: I,
        f: impl FnOnce(&mut S) -> R,
    ) -> Option<R> {
        S::get_mut(self, id).map(f)
    }
}
impl<M, T: ThreadSafe> WorldObject<SignalId, M> for T {
    fn get(world: &World<M>, id: SignalId) -> Option<&T> {
        world.signals.get(id)
    }
    fn get_mut(world: &mut World<M>, id: SignalId) -> Option<&mut T> {
        world.signals.get_mut(id)
    }
}

/// What a [`Step`](crate::Step) can use while the scene compiles: the
/// model, caches and error reporting. Steps add their changes to the
/// timeline with [`lower_change`](crate::lower_change).
pub struct CompileContext<'a, M> {
    world: &'a mut World<M>,
    pub(crate) defaults: crate::AnimationDefaults,
    errors: Vec<crate::AnimationError>,
    /// Where the clips lowered so far were written, in their order.
    pub(crate) lines: Vec<Line>,
    /// Marker names seen so far, with where each was first used.
    markers: std::collections::HashMap<
        crate::MarkerName,
        &'static Location<'static>,
    >,
    /// The payload and length of each event, by [`event_name`].
    events: Vec<(Arc<dyn Any + Send + Sync>, Duration)>,
    caches: std::collections::HashMap<TypeId, Box<dyn std::any::Any>>,
    /// The returns recorded for the [`Animation::back`](crate::Animation::back)
    /// being lowered, or `None` outside one.
    pub(crate) returns: Option<Vec<crate::animation::Return<M>>>,
    /// Passes over the baked scene that steps need, run after the
    /// scene's own plans.
    pub(crate) plans: Vec<Plan<M>>,
    /// Set if properties may inherit their first value.
    pub(crate) bake: Option<Bake<M>>,
    /// Names for fields that are a whole value (an empty field path),
    /// by the value's type, for overlap errors.
    pub(crate) whole_fields: Vec<(TypeId, &'static str)>,
    /// How the layout transition being lowered combines its children's
    /// moves, set by `.children(..)`.
    #[cfg(feature = "layout")]
    pub(crate) children: Option<Arc<crate::animation::Arrange<M>>>,
}
impl<M> std::fmt::Debug for CompileContext<'_, M> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("CompileContext")
            .field("errors", &self.errors)
            .finish_non_exhaustive()
    }
}
impl<M> CompileContext<'_, M> {
    /// The model being compiled.
    pub fn model(&self) -> &M {
        self.world.model()
    }
    /// The model, mutably; for example to register a text selection.
    pub fn model_mut(&mut self) -> &mut M {
        self.world.model_mut()
    }
    /// Register a standalone signal and return its animatable property.
    ///
    /// Custom animation steps use this before calling `lower_change`.
    /// Registering the same signal again returns the same slot.
    pub(crate) fn register_signal<T: Clone + ThreadSafe>(
        &mut self,
        signal: &crate::Signal<T>,
    ) -> Property<SignalId, T, T> {
        signal.property(self.world.signals.register(signal))
    }
    /// A cache of type `T`, shared by every step while this scene compiles;
    /// for example to resolve each text selection once.
    pub fn cache<T: Default + 'static>(&mut self) -> &mut T {
        self.caches
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut()
            .expect("cache key and value type agree")
    }
    /// Record a problem with one animation. `compile` reports them all
    /// together.
    pub fn report(&mut self, error: crate::AnimationError) {
        self.errors.push(error);
    }
    /// Claim a marker name. Returns whether it was free; if not, reports
    /// the duplicate.
    pub(crate) fn register_marker(
        &mut self,
        name: &crate::MarkerName,
        location: &'static Location<'static>,
    ) -> bool {
        if let Some(&first) = self.markers.get(name) {
            self.report(crate::AnimationError {
                location,
                kind: crate::AnimationErrorKind::DuplicateMarker {
                    name: name.clone(),
                    first,
                },
            });
            return false;
        }
        self.markers.insert(name.clone(), location);
        true
    }
    /// The moment of an event. Every use gets its own, so an animation
    /// reused in several places fires its events once per place.
    pub(crate) fn register_event(
        &mut self,
        payload: Arc<dyn Any + Send + Sync>,
        length: Duration,
    ) -> Fragment<World<M>> {
        let name = event_name(self.events.len());
        self.events.push((payload, length));
        Fragment::marker(name)
    }

    /// Note that the clips of `fragment`, lowered since there were `mark`
    /// lines, were written at `location`, unless what lowered them has
    /// noted where each was.
    pub(crate) fn written_at(
        &mut self,
        mark: usize,
        fragment: &Fragment<World<M>>,
        location: &'static Location<'static>,
    ) {
        let clips = fragment.clips().len();
        let noted = self.lines[mark..].iter().map(|line| line.clips);
        if noted.sum::<usize>() != clips {
            self.lines.truncate(mark);
            self.lines.push(Line {
                location,
                clips,
                goes_back: false,
            });
        }
    }

    /// The same for the clips of a way back.
    pub(crate) fn goes_back_at(
        &mut self,
        mark: usize,
        fragment: &Fragment<World<M>>,
        location: &'static Location<'static>,
    ) {
        self.lines.truncate(mark);
        self.lines.push(Line {
            location,
            clips: fragment.clips().len(),
            goes_back: true,
        });
    }
}

/// Where some clips that follow each other were written.
pub(crate) struct Line {
    location: &'static Location<'static>,
    clips: usize,
    /// Whether they are part of a way back, which gives way to anything
    /// newer.
    goes_back: bool,
}

/// The name of the core marker at the start of the event `index`, which no
/// marker of a scene has.
fn event_name(index: usize) -> String {
    format!("\0{index}")
}

/// One event of a compiled scene; see [`CompiledScene::events`].
struct TimedEvent {
    start: Duration,
    length: Duration,
    payload: Arc<dyn Any + Send + Sync>,
}

/// An event read from a [`CompiledScene`], with its payload of type `E`.
#[derive(Debug)]
pub struct Event<'a, E> {
    /// When the event starts.
    pub start: Duration,
    /// How long it lasts on the timeline.
    pub length: Duration,
    /// What it carries, as passed to [`event`](crate::event).
    pub payload: &'a E,
}
// Derived impls would require `E: Clone`/`Copy`; only the reference is
// copied.
impl<E> Clone for Event<'_, E> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<E> Copy for Event<'_, E> {}

/// Every marker with its time, sorted by time.
type Markers = Box<[(crate::MarkerName, Duration)]>;

/// Split the timeline's markers into the scene's markers and events, both
/// sorted by time (the timeline sorts its markers).
fn resolve_markers(
    markers: &[motiongfx::prelude::Marker],
    payloads: &[(Arc<dyn Any + Send + Sync>, Duration)],
) -> (Markers, Box<[TimedEvent]>) {
    let mut events = Vec::with_capacity(payloads.len());
    let mut named = Vec::new();
    for marker in markers {
        let Some(name) = &marker.name else { continue };
        let event = name.strip_prefix('\0').and_then(|index| {
            payloads.get(index.parse::<usize>().ok()?)
        });
        match event {
            Some((payload, length)) => events.push(TimedEvent {
                start: marker.at,
                length: *length,
                payload: payload.clone(),
            }),
            None => named.push((name.clone().into(), marker.at)),
        }
    }
    (named.into_boxed_slice(), events.into_boxed_slice())
}
/// Makes a [`FinishBake`] from what a context has gathered.
type Bake<M> = fn(&mut CompileContext<'_, M>) -> FinishBake<M>;
/// Works out first values that depend on other animated properties, once
/// the rest of the scene is baked and its simulations have run.
pub(crate) type FinishBake<M> =
    Box<dyn FnOnce(&mut CompiledScene<M>)>;
type Prepare<M> = Box<dyn FnOnce(&mut Scene<M>) + Send + Sync>;
pub(crate) type Plan<M> =
    Box<dyn FnOnce(&mut CompiledScene<M>) + Send + Sync>;
/// Whether a model is ready to play: see [`Scene::check_with`].
pub(crate) type Check<M> = fn(&mut M) -> Result<(), CompileError>;
/// Writes a value into a `bind_mut`'s objects, made by
/// [`BindMutTargets::writer`].
pub type BindMutWriter<M, V> =
    Box<dyn FnMut(&mut World<M>, V) + Send + Sync>;
/// The objects a [`Scene::bind_mut`] writes, such as one handle. A model
/// implements it for its handles, borrowing their objects from its own
/// storage.
pub trait BindMutTargets<M>: Sized {
    /// What the callback receives, such as `&mut Circle`.
    type Objects<'a>;
    /// Each target object, whole, so bindings that read one of them run
    /// after the `bind_mut`.
    fn dependencies(&self) -> Vec<crate::BindingDependency>;
    /// Check the targets, then build a writer that passes the borrowed
    /// objects and a value to `write`.
    ///
    /// # Panics
    ///
    /// If a target isn't in this scene or is borrowed twice.
    fn writer<V: 'static, F>(
        self,
        write: F,
        world: &World<M>,
    ) -> BindMutWriter<M, V>
    where
        F: for<'a> FnMut(Self::Objects<'a>, V) + ThreadSafe;
}
/// A scene being built: add objects, bind values, then
/// [`compile`](Self::compile) it with its animations.
///
/// `M` is the model that stores the objects; [`canvas::Scene`] is this
/// type with its 2D model filled in, and [`canvas`] has an example.
///
/// [`canvas`]: crate::canvas
/// [`canvas::Scene`]: crate::canvas::Scene
pub struct Scene<M> {
    world: World<M>,
    bindings: BindingPlan<World<M>>,
    registration_error: Option<Box<BindingError>>,
    preparation: Vec<(TypeId, Prepare<M>)>,
    planning: Vec<Plan<M>>,
    /// Checks the model once everything is in it. The canvas sets it, as
    /// only it knows what it holds.
    check: Option<Check<M>>,
    defaults: crate::AnimationDefaults,
    simulations: Vec<Box<dyn Stepper<M>>>,
    simulation_rate: u32,
}
impl<M: Default + 'static> Default for Scene<M> {
    fn default() -> Self {
        Self::with_model(M::default())
    }
}
impl<M: Default + 'static> Scene<M> {
    /// An empty scene.
    pub fn new() -> Self {
        Self::default()
    }
}
impl<M: 'static> Scene<M> {
    /// A scene starting from `model`.
    pub fn with_model(model: M) -> Self {
        Self {
            world: World {
                model,
                signals: SignalValues::default(),
                simulations: SimulationStates::default(),
                time: Duration::ZERO,
                is_capturing: false,
            },
            bindings: BindingPlan::default(),
            registration_error: None,
            preparation: Vec::new(),
            planning: Vec::new(),
            check: None,
            defaults: crate::AnimationDefaults::default(),
            simulations: Vec::new(),
            simulation_rate: DEFAULT_RATE,
        }
    }
    /// Duration and ease for every animation that does not set its own.
    /// Read when the scene compiles, so it applies to all animations,
    /// including ones built before this call.
    pub fn defaults(&mut self, duration: Duration, ease: EaseFn) {
        self.defaults = crate::AnimationDefaults { duration, ease };
    }
    /// How many steps per second every simulation in this scene takes
    /// (60 unless set). Each step's closure receives `dt = 1 / rate`
    /// seconds. Read when the scene compiles, so it applies to simulations
    /// added before this call too.
    ///
    /// Keep it at or above the frame rate you play or export at: a frame
    /// shows the latest step, so a slower rate repeats states.
    ///
    /// # Panics
    ///
    /// If `steps_per_second` is zero.
    #[track_caller]
    pub fn simulation_rate(&mut self, steps_per_second: u32) {
        assert!(
            steps_per_second > 0,
            "a simulation needs at least one step per second"
        );
        self.simulation_rate = steps_per_second;
    }
    /// A value that advances in fixed steps from its previous state, such
    /// as a falling ball's height and speed. `step` receives the state to
    /// change and the step length `dt` in seconds (see
    /// [`simulation_rate`](Self::simulation_rate)).
    ///
    /// The simulation runs once when the scene compiles, from time 0 to the
    /// scene's end, and stores every step; sampling looks the state up, so
    /// seeking is exact in both directions. Keep the state small: it is
    /// stored once per step.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::s;
    /// use scenery_motiongfx::{Scene, wait};
    ///
    /// let mut scene = Scene::<()>::new();
    /// // Falls from rest under gravity.
    /// let height = scene.simulate((100.0, 0.0), |(height, speed): &mut (f64, f64), dt| {
    ///     *speed -= 9.8 * dt;
    ///     *height += *speed * dt;
    /// });
    /// let mut compiled = scene.compile([wait(s(1))]);
    /// compiled.sample(s(1));
    /// let &(fallen, _) = compiled.simulated(height);
    /// assert!(fallen < 100.0);
    /// ```
    pub fn simulate<T, F>(
        &mut self,
        initial: T,
        mut step: F,
    ) -> Simulated<T>
    where
        T: Clone + PartialEq + ThreadSafe,
        F: FnMut(&mut T, f64) + ThreadSafe,
    {
        let handle = self.world.simulations.add(initial);
        self.simulations.push(Box::new(Simulation {
            handle,
            read: |_: &World<M>, _: &PreparedBindings<World<M>>| (),
            step: move |state: &mut T, (), dt| step(state, dt),
        }));
        handle
    }
    /// Like [`simulate`](Self::simulate), but each step also reads
    /// `inputs` (a signal, computed value, property, or a tuple of them) as
    /// they are at that step's time, so the timeline can change what the
    /// simulation does. `step` receives the state, the inputs' values and
    /// `dt` in seconds.
    ///
    /// # Panics
    ///
    /// If `inputs` reads a property that doesn't exist in this scene.
    #[track_caller]
    pub fn simulate_with<T, S, F>(
        &mut self,
        initial: T,
        inputs: S,
        step: F,
    ) -> Simulated<T>
    where
        T: Clone + PartialEq + ThreadSafe,
        S: Source<World<M>>,
        F: FnMut(&mut T, S::Value, f64) + ThreadSafe,
    {
        let Some(inputs) = self.register_source(&inputs) else {
            return self.world.simulations.add(initial);
        };
        self.bindings
            .validate_source(&self.world, &inputs)
            .unwrap_or_else(|error| {
                panic!("invalid simulation input: {error}")
            });
        let handle = self.world.simulations.add(initial);
        let read =
            move |world: &World<M>,
                  bindings: &PreparedBindings<World<M>>| {
                bindings
                    .read_source(world, &inputs)
                    .expect("validated simulation input exists")
            };
        self.simulations.push(Box::new(Simulation {
            handle,
            read,
            step,
        }));
        handle
    }
    /// The model: the objects added so far.
    pub fn model(&self) -> &M {
        self.world.model()
    }
    /// The model, mutably.
    pub fn model_mut(&mut self) -> &mut M {
        self.world.model_mut()
    }
    /// Runs `check` on the model at the end of compiling.
    pub(crate) fn check_with(&mut self, check: Check<M>) {
        self.check = Some(check);
    }
    /// The world being built, for writing a field through its path.
    pub(crate) fn world_mut(&mut self) -> &mut World<M> {
        &mut self.world
    }
    /// Register a signal and expose its property to reusable components.
    ///
    /// Repeated registration returns the same property. The property's
    /// interpolation is the signal's, unlike a read-only source reader.
    pub fn register_signal<T: Clone + ThreadSafe>(
        &mut self,
        signal: &crate::Signal<T>,
    ) -> Property<SignalId, T, T> {
        signal.property(self.world.signals.register(signal))
    }
    /// Add an object and return its typed handle: `scene.add(Circle::new(
    /// 10.0))`. An array or tuple of objects returns an array or tuple of
    /// handles. A handle is an index into this scene: use it only with
    /// this scene and the [`CompiledScene`] compiled from it.
    #[track_caller]
    pub fn add<T: Insert<Self>>(&mut self, object: T) -> T::Output {
        object.insert(self, None)
    }
    /// Add `object` under `parent`, as its last child: it moves, turns,
    /// scales and fades with `parent`, its position is an offset in
    /// `parent`'s frame, and it is drawn after `parent`'s other children.
    /// An array or tuple of objects adds each in order and returns an
    /// array or tuple of their handles.
    ///
    /// # Panics
    ///
    /// If `parent` is not in this scene.
    #[track_caller]
    pub fn add_to<T: Insert<Self>>(
        &mut self,
        parent: impl Into<NodeId>,
        object: T,
    ) -> T::Output {
        object.insert(self, Some(parent.into()))
    }
    /// The sample time as a source, for values that depend on time
    /// directly.
    pub fn time(&self) -> crate::SampleTime {
        crate::SampleTime
    }
    /// Run `prepare` just before the scene compiles. A later call with the
    /// same key `K` replaces the earlier one, which suits settings where the
    /// last call wins, such as the background colour.
    pub fn prepare_with<K: 'static>(
        &mut self,
        prepare: impl FnOnce(&mut Self) + ThreadSafe,
    ) {
        self.prepare_keyed(TypeId::of::<K>(), prepare);
    }
    pub(crate) fn prepare_keyed(
        &mut self,
        key: TypeId,
        prepare: impl FnOnce(&mut Self) + ThreadSafe,
    ) {
        self.preparation.retain(|(previous, _)| *previous != key);
        self.preparation.push((key, Box::new(prepare)));
    }
    fn register_source<S: Source<World<M>>>(
        &mut self,
        source: &S,
    ) -> Option<S::Prepared> {
        match source.register(&mut self.world, &mut self.bindings) {
            Ok(prepared) => Some(prepared),
            Err(error) => {
                self.registration_error
                    .get_or_insert_with(|| Box::new(error));
                None
            }
        }
    }
    /// Set `destination` to `calculate(value)` of `source` after each
    /// sample, recalculating only when the value changes. Object builders
    /// usually do this for you (`Circle::new(&radius)`); use `bind` to wire
    /// objects that already exist.
    pub fn bind<I, S, T, A, F>(
        &mut self,
        destination: impl crate::BindTarget<M, I, S, T>,
        source: A,
        calculate: F,
    ) where
        I: SubjectId,
        S: 'static,
        T: Clone + ThreadSafe,
        World<M>: SubjectSource<I, S>,
        A: Source<World<M>>,
        F: Fn(A::Value) -> T + ThreadSafe,
    {
        let Some(source) = self.register_source(&source) else {
            return;
        };
        match destination.resolve_destination(self.world.model_mut())
        {
            Ok(property) => {
                self.bindings.bind(property, source, calculate)
            }
            Err(error) => {
                self.registration_error
                    .get_or_insert_with(|| Box::new(error));
            }
        }
    }

    pub(crate) fn bind_world<S, F>(
        &mut self,
        targets: Vec<crate::BindingDependency>,
        source: S,
        write: F,
    ) where
        S: Source<World<M>>,
        F: FnMut(&mut World<M>, S::Value) + ThreadSafe,
    {
        let Some(source) = self.register_source(&source) else {
            return;
        };
        self.bindings.bind_mut(targets, source, write);
    }

    pub(crate) fn register_computed<
        T: Clone + PartialEq + ThreadSafe,
    >(
        &mut self,
        source: &crate::Computed<World<M>, T>,
    ) -> Option<crate::bindings::ComputedSlot<T>> {
        self.register_source(source)
    }

    // Plan retained objects from the actual baked timeline, including easing,
    // holds and springs. Ordinary scenes keep the single-sample compile path.
    pub(crate) fn plan_source<T, F>(
        &mut self,
        source: crate::Computed<World<M>, T>,
        finish: F,
    ) where
        T: Clone + PartialEq + ThreadSafe,
        F: FnOnce(&mut CompiledScene<M>, Vec<(Duration, T)>)
            + ThreadSafe,
    {
        let Some(source) = self.register_computed(&source) else {
            return;
        };
        self.planning.push(Box::new(move |compiled| {
            let duration = compiled.duration();
            let constant = compiled.bindings.is_constant(source);
            let steps = if constant || duration.is_zero() {
                0
            } else {
                let steps = duration.as_secs_f64() * 120.0;
                steps.ceil().clamp(120.0, 2400.0) as u32
            };
            let mut samples = Vec::with_capacity(steps as usize + 1);
            for index in 0..=steps {
                let time = if steps == 0 {
                    Duration::ZERO
                } else {
                    duration
                        .mul_f64(f64::from(index) / f64::from(steps))
                };
                compiled.sample(time);
                let value = compiled
                    .bindings
                    .read_source(&compiled.world, &source)
                    .expect("planning source was validated");
                samples.push((time, value));
            }
            finish(compiled, samples);
        }));
    }
    /// Like [`bind`](Self::bind), but `write` gets mutable access to whole
    /// objects: `targets` is one handle, or a tuple or array of them. Use
    /// it to change several objects from one calculation, or to change one
    /// in place (such as rewriting a path's geometry) instead of building a
    /// new value.
    ///
    /// `write` runs when `source`'s value changes, and again when an
    /// animation or binding writes one of the targets, so it always has the
    /// last word on them. Bindings that read a target run after it. Set
    /// fields from the value alone, so seeking gives the same result; for
    /// state carried from one moment to the next, use
    /// [`simulate`](Self::simulate).
    ///
    /// # Panics
    ///
    /// At the caller's line, if the source or targets are not in this scene.
    ///
    /// # Examples
    ///
    /// See `tests/shared_scene.rs`, which implements the targets for a
    /// model's handle.
    #[track_caller]
    pub fn bind_mut<T, S, F>(
        &mut self,
        targets: T,
        source: S,
        write: F,
    ) where
        T: BindMutTargets<M>,
        S: Source<World<M>>,
        F: for<'a> FnMut(T::Objects<'a>, S::Value) + ThreadSafe,
    {
        let Some(source) = self.register_source(&source) else {
            return;
        };
        self.bindings
            .validate_source(&self.world, &source)
            .unwrap_or_else(|error| {
                panic!("invalid bind_mut source: {error}")
            });
        let dependencies = targets.dependencies();
        let mut writer = targets.writer(write, &self.world);
        self.bindings.bind_mut(
            dependencies,
            source,
            move |world: &mut World<M>, value| writer(world, value),
        );
    }
    /// Compile animations into a playable [`CompiledScene`]. The steps run
    /// in order, like [`chain`](crate::chain).
    ///
    /// # Panics
    ///
    /// On any problem [`try_compile`](Self::try_compile) reports, listing
    /// every one with its file and line.
    #[track_caller]
    pub fn compile(
        self,
        steps: impl IntoIterator<Item = crate::Animation<M>>,
    ) -> CompiledScene<M> {
        self.try_compile(steps).unwrap_or_else(|error| {
            panic!("invalid scene preparation: {error}")
        })
    }
    /// Compile animations into a playable [`CompiledScene`], or return
    /// every problem found. The steps run in order, like
    /// [`chain`](crate::chain).
    ///
    /// # Errors
    ///
    /// [`CompileError::Animation`] with every animation problem found (each
    /// with its file and line), [`CompileError::Binding`] for an invalid
    /// binding, or [`CompileError::NoFonts`] for text with no fonts to draw
    /// it with.
    pub fn try_compile(
        mut self,
        steps: impl IntoIterator<Item = crate::Animation<M>>,
    ) -> Result<CompiledScene<M>, CompileError> {
        for (_, prepare) in std::mem::take(&mut self.preparation) {
            prepare(&mut self);
        }
        if let Some(error) = self.registration_error {
            return Err(CompileError::Binding(*error));
        }
        let mut context = CompileContext {
            world: &mut self.world,
            defaults: self.defaults,
            errors: Vec::new(),
            lines: Vec::new(),
            markers: Default::default(),
            events: Vec::new(),
            caches: Default::default(),
            returns: None,
            plans: Vec::new(),
            bake: None,
            whole_fields: Vec::new(),
            #[cfg(feature = "layout")]
            children: None,
        };
        // Lower each step as it is read; the list is never copied.
        let fragment = steps
            .into_iter()
            .map(|step| step.lower(&mut context))
            .ord_chain();
        let finish_bake = context.bake.map(|bake| bake(&mut context));
        let bake_errors = context
            .caches
            .remove(&TypeId::of::<crate::animation::BakingErrors>())
            .map(|errors| {
                errors
                    .downcast::<crate::animation::BakingErrors>()
                    .expect("compilation cache key matches its type")
            });
        let CompileContext {
            mut errors,
            lines,
            events,
            plans,
            whole_fields,
            ..
        } = context;
        let mut timeline = Timeline::new();
        let clips = timeline.insert(Duration::ZERO, fragment);
        errors.extend(overlaps(
            &timeline,
            &clips,
            &lines,
            &whole_fields,
        ));
        if !errors.is_empty() {
            return Err(CompileError::Animation(errors));
        }
        let (markers, events) =
            resolve_markers(timeline.markers(), &events);
        self.world.is_capturing = true;
        timeline.capture(&self.world);
        self.world.is_capturing = false;
        timeline.bake();
        let bindings =
            self.bindings.prepare(&self.world, &timeline)?;
        let mut animation = CompiledScene {
            world: self.world,
            timeline,
            playhead: Playhead::new(),
            bindings,
            unset: None,
            is_stale: true,
            markers,
            events,
        };
        if let Some(bake_errors) = &bake_errors {
            bake_errors.check()?;
        }
        animation
            .run_simulations(self.simulations, self.simulation_rate);
        if let Some(finish) = finish_bake {
            finish(&mut animation);
            if let Some(bake_errors) = &bake_errors {
                bake_errors.check()?;
            }
        }
        if !(self.planning.is_empty() && plans.is_empty()) {
            for plan in self.planning.into_iter().chain(plans) {
                plan(&mut animation);
            }
            animation.invalidate();
        }
        if let Some(check) = self.check {
            check(&mut animation.world.model)?;
        }
        animation.sample(Duration::ZERO);
        Ok(animation)
    }
}
impl<M> std::fmt::Debug for Scene<M> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Scene").finish_non_exhaustive()
    }
}
/// Of two changes of one field that start together, only the later-written
/// one is ever seen. Report each other one at its own line, naming the
/// change that replaces it; changes written at the same two lines to the
/// same field (one per object a call animates) are reported once.
fn overlaps<M: 'static>(
    timeline: &Timeline<World<M>>,
    ids: &[ClipId],
    lines: &[Line],
    whole_fields: &[(TypeId, &'static str)],
) -> Vec<crate::AnimationError> {
    // Ids count up in the order the clips were lowered in.
    let line = |id: ClipId| {
        let mut index = ids.binary_search(&id).ok()?;
        lines.iter().find(|line| {
            let is_in = index < line.clips;
            index = index.saturating_sub(line.clips);
            is_in
        })
    };
    let mut seen = std::collections::HashSet::new();
    let clips = timeline.clips().into_iter();
    clips
        .filter(|placed| {
            placed.taken_over_at == Some(placed.clip.start)
        })
        .filter_map(|placed| {
            let replaced = line(placed.id)?;
            let later = line(placed.taken_over_by?)?;
            if replaced.goes_back || later.goes_back {
                return None;
            }
            let (location, later) =
                (replaced.location, later.location);
            let field = placed.field;
            let name = match field.field_path() {
                "" => whole_fields
                    .iter()
                    .find(|(id, _)| *id == field.source_id())
                    .map_or("", |(_, name)| name),
                path => path,
            };
            seen.insert((location, later, name)).then_some(
                crate::AnimationError {
                    location,
                    kind: crate::AnimationErrorKind::Overlap {
                        field: name,
                        later,
                    },
                },
            )
        })
        .collect()
}
/// A compiled scene, ready to [`sample`](Self::sample) at any time,
/// forwards or backwards. Renderers draw [`model`](Self::model).
pub struct CompiledScene<M> {
    world: World<M>,
    timeline: Timeline<World<M>>,
    playhead: Playhead,
    bindings: PreparedBindings<World<M>>,
    /// Clears fields that inherit until their first animation starts.
    unset: Option<Unset<M>>,
    /// The next sample writes every field anew.
    is_stale: bool,
    markers: Markers,
    /// Sorted by start time.
    events: Box<[TimedEvent]>,
}
/// Called after the timeline has written a sample, with the time of the one
/// before (if what that left is still there) and its own.
type Unset<M> = Box<
    dyn Fn(&mut World<M>, Option<Duration>, Duration) + Send + Sync,
>;
impl<M: 'static> std::fmt::Debug for CompiledScene<M> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("CompiledScene")
            .field("time", &self.world.time)
            .field("duration", &self.duration())
            .field("markers", &self.markers())
            .field("events", &self.events.len())
            .finish_non_exhaustive()
    }
}
/// The value of a field as last sampled, read with the accessor that
/// animates it: `compiled[dot.opacity()]`.
///
/// ```
/// use motiongfx::prelude::s;
/// use scenery_motiongfx::canvas::{Circle, Scene};
/// use scenery_motiongfx::Animate;
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(10.0));
/// let mut compiled = scene.compile([dot.radius().to(40.0)]);
/// compiled.sample(s(1));
/// assert_eq!(compiled[dot.radius()], 40.0);
/// ```
///
/// # Panics
///
/// If the field's object isn't in this scene, as happens with a handle
/// from another scene.
impl<M, I, F> std::ops::Index<crate::Target<I, F>>
    for CompiledScene<M>
where
    M: 'static,
    I: SubjectId,
    F: crate::Field,
    World<M>: SubjectSource<I, F::State>,
{
    type Output = F::Value;
    #[track_caller]
    fn index(&self, target: crate::Target<I, F>) -> &F::Value {
        &self[target.property()]
    }
}

/// The value of a [`Property`] as last sampled, like indexing with a
/// handle's field.
///
/// # Panics
///
/// If the property's object isn't in this scene.
impl<M, I, S, T> std::ops::Index<Property<I, S, T>>
    for CompiledScene<M>
where
    M: 'static,
    I: SubjectId,
    S: 'static,
    World<M>: SubjectSource<I, S>,
{
    type Output = T;
    #[track_caller]
    fn index(&self, property: Property<I, S, T>) -> &T {
        property.get(&self.world).unwrap_or_else(|| {
            panic!("object {:?} is not in this scene", property.id())
        })
    }
}

impl<M: 'static> CompiledScene<M> {
    pub(crate) fn stop_clock<T>(
        &mut self,
        source: crate::bindings::ComputedSlot<T>,
    ) {
        self.bindings.stop_clock(source);
    }

    /// The world as last sampled, including signal values and time.
    pub fn world(&self) -> &World<M> {
        &self.world
    }
    /// The objects as last sampled.
    pub fn model(&self) -> &M {
        self.world.model()
    }
    /// The model, mutably, for work a sample leaves to the model, such as
    /// bringing a 2D world's transforms up to date. Changing animated
    /// fields here would be overwritten by the next sample.
    pub(crate) fn model_mut(&mut self) -> &mut M {
        self.world.model_mut()
    }
    /// Write and calculate everything anew in the next sample, as what the
    /// last one left is out of date.
    pub(crate) fn invalidate(&mut self) {
        self.playhead.forget_world();
        self.bindings.invalidate();
        self.is_stale = true;
    }

    /// Write the fields of one object anew in the next sample.
    #[cfg(feature = "layout")]
    pub(crate) fn invalidate_object<I: SubjectId>(&mut self, id: I) {
        self.playhead.forget_subject(&self.timeline, &id);
    }

    /// Work out what the objects `ids` start their first animation from,
    /// where that is a value they inherit: the one they have by then, with
    /// everything else playing. Until then they go on inheriting, for
    /// which `unset` takes their own value away again.
    pub(crate) fn bake_inherited<I, S>(
        &mut self,
        ids: Vec<I>,
        unset: fn(&mut World<M>, I),
    ) where
        I: SubjectId,
        S: Clone + PartialEq + ThreadSafe,
        World<M>: SubjectSource<I, S>,
    {
        let mut pending = Vec::new();
        for id in ids {
            let clips = self.timeline.clips_of(&id);
            let first = clips.iter().find(|placed| {
                placed.field.source_id() == TypeId::of::<S>()
            });
            let Some(first) = first else { continue };
            let start = first.clip.start;
            // The others had a value of their own to start from.
            let known: Option<S> =
                self.timeline.source_at(&id, Duration::ZERO);
            if known.is_none() {
                pending.push((start, id));
            }
        }
        if pending.is_empty() {
            return;
        }
        pending.sort_by_key(|&(start, _)| start);
        let mut waiting = Vec::with_capacity(pending.len());
        for group in pending.chunk_by(|a, b| a.0 == b.0) {
            self.sample(group[0].0);
            for &(start, id) in group {
                let Some(first) = self.world.get_source(id) else {
                    continue;
                };
                let first = first.clone();
                self.timeline.set_baseline(&id, first.clone());
                // One that enters has its first value from the start.
                let before =
                    self.timeline.source_at(&id, Duration::ZERO);
                if before == Some(first) {
                    waiting.push((start, id));
                }
            }
            self.invalidate();
        }
        self.unset = Some(Box::new(move |world, last, now| {
            // Those before have started; of the others, only those that
            // had by the last sample can have a value.
            let first =
                waiting.partition_point(|&(start, _)| start <= now);
            for &(start, id) in &waiting[first..] {
                if last.is_some_and(|last| last < start) {
                    break;
                }
                unset(world, id);
            }
        }));
    }

    /// How long the animation runs.
    pub fn duration(&self) -> Duration {
        self.timeline.duration()
    }
    /// The time of the marker called `name`, if the animation has one.
    pub fn marker(&self, name: &str) -> Option<Duration> {
        self.markers
            .iter()
            .find(|(marker, _)| marker == name)
            .map(|(_, time)| *time)
    }
    /// Every marker with its time, sorted by time.
    pub fn markers(&self) -> &[(crate::MarkerName, Duration)] {
        &self.markers
    }
    /// Every [`event`](crate::event) whose payload is an `E`, sorted by
    /// start time; events of other payload types are skipped.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::ms;
    /// use scenery_motiongfx::{Scene, event};
    /// struct Caption(&'static str);
    /// let scene = Scene::<()>::new().compile([
    ///     event(Caption("Hello"), ms(800)),
    ///     event(Caption("World"), ms(800)),
    /// ]);
    /// let starts: Vec<_> = scene
    ///     .events::<Caption>()
    ///     .map(|event| (event.payload.0, event.start))
    ///     .collect();
    /// assert_eq!(starts, [("Hello", ms(0)), ("World", ms(800))]);
    /// ```
    pub fn events<E: 'static>(
        &self,
    ) -> impl Iterator<Item = Event<'_, E>> + '_ {
        self.events.iter().filter_map(|event| {
            Some(Event {
                start: event.start,
                length: event.length,
                payload: event.payload.downcast_ref()?,
            })
        })
    }
    /// The state of `simulation` at the time last sampled.
    ///
    /// # Panics
    ///
    /// If this scene has no simulation of type `T` at the handle's
    /// position, as with a handle from another scene.
    #[track_caller]
    pub fn simulated<T: 'static>(
        &self,
        simulation: Simulated<T>,
    ) -> &T {
        self.world
            .simulations
            .state(simulation, self.world.time)
            .expect("the simulation belongs to this scene")
    }
    /// Run every simulation from time 0 to the end, `rate` steps per
    /// second, storing each step. Each step reads its inputs from the
    /// scene sampled at that step's time.
    fn run_simulations(
        &mut self,
        mut simulations: Vec<Box<dyn Stepper<M>>>,
        rate: u32,
    ) {
        self.world.simulations.set_rate(rate);
        if simulations.is_empty() {
            return;
        }
        let steps = step_index(self.duration(), rate);
        let dt = 1.0 / f64::from(rate);
        for simulation in &simulations {
            simulation.reserve(&mut self.world, steps);
        }
        for index in 0..steps {
            self.sample(step_time(index, rate));
            for simulation in &mut simulations {
                simulation.step(&mut self.world, &self.bindings, dt);
            }
        }
    }
    /// Show the scene at `time` (clamped to the duration): apply the
    /// animations, then the bindings whose inputs may have changed.
    pub fn sample(&mut self, time: Duration) {
        let time = time.min(self.duration());
        let last = (!self.is_stale).then_some(self.world.time);
        self.is_stale = false;
        self.world.time = time;
        // Everything is captured since it compiled.
        self.timeline.bake();
        self.timeline
            .sample(self.playhead.seek(time), &mut self.world);
        if let Some(unset) = &self.unset {
            unset(&mut self.world, last, time);
        }
        self.bindings.evaluate(&mut self.world, time);
    }
}
