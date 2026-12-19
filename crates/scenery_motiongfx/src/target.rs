//! [`Target`]: a compact [`Property`] for fields known at compile time.
use crate::Animate;
use crate::{
    Animation, BindingPlan, BindingSource, Computed, Property,
    Source, World,
};
use motiongfx::prelude::*;
use motiongfx::subject::SubjectId;
use std::marker::PhantomData;

/// Selects MotionGfx's interpolation marker for an ordinary field of this type.
///
/// Use [`Continuous<I>`](Continuous) directly to override the default.
pub trait DefaultInterpolation: Interpolation<Self::Marker> {
    /// The marker used by [`Property::new`].
    type Marker: 'static;
}

impl DefaultInterpolation for f64 {
    type Marker = ();
}

/// A field interpolated by MotionGfx's [`Interpolation<I>`](Interpolation).
#[derive(Debug)]
pub struct Continuous<I = ()>(PhantomData<fn() -> I>);

/// A field that switches values at the end of a change.
#[derive(Debug)]
pub enum Discrete {}

mod sealed {
    pub trait Sealed {}
    impl<I> Sealed for super::Continuous<I> {}
    impl Sealed for super::Discrete {}
}

/// Constructs a field's runtime property using its declared behaviour.
///
/// Choose [`Continuous`] or [`Discrete`] on the [`Field`] marker.
pub trait Behaviour<T>: sealed::Sealed + 'static {
    /// Attach this behaviour to a field path.
    fn property<I: Copy, S>(
        id: I,
        path: Path<S, T>,
    ) -> Property<I, S, T>;
}

impl<T: Interpolation<M>, M: 'static> Behaviour<T> for Continuous<M> {
    fn property<I: Copy, S>(
        id: I,
        path: Path<S, T>,
    ) -> Property<I, S, T> {
        Property::new::<M>(id, path)
    }
}

impl<T: Clone> Behaviour<T> for Discrete {
    fn property<I: Copy, S>(
        id: I,
        path: Path<S, T>,
    ) -> Property<I, S, T> {
        Property::discrete(id, path)
    }
}

/// Identifies one field of a stored object, such as a circle's radius.
///
/// # Examples
///
/// ```
/// use motiongfx::{path, prelude::Path};
/// use scenery_motiongfx::{Continuous, Field, Target};
///
/// struct Meter { level: f64 }
/// struct Level;
/// impl Field for Level {
///     type State = Meter;
///     type Value = f64;
///     type Behaviour = Continuous;
///
///     fn path() -> Path<Meter, f64> { path!(Meter.level) }
/// }
///
/// let level = Target::<u32, Level>::new(0);
/// let property = level.property();
/// ```
pub trait Field: Send + Sync + 'static {
    /// The object looked up by ID.
    type State: 'static;
    /// The value read or animated.
    type Value;
    /// How the field changes between values.
    type Behaviour: Behaviour<Self::Value>;
    /// The canonical path used for reading, binding and detecting overlaps.
    fn path() -> Path<Self::State, Self::Value>;
}

// A blanket implementation keeps path resolution consistent for every field.
pub(crate) trait ResolveField: Field {
    fn property<I: Copy>(
        id: I,
    ) -> Property<I, Self::State, Self::Value> {
        Self::Behaviour::property(id, Self::path())
    }
}
impl<F: Field> ResolveField for F {}

/// Finds the same object for bindings and animation steps.
///
/// Implement this for a query whose answer depends on the scene. Return
/// the same ID for queries that address the same object so that overlapping
/// changes are detected. Use [`crate::CompileContext::cache`] for expensive
/// lookups that can be shared within one compilation.
pub trait ResolveTarget<M>: ThreadSafe {
    /// The object's canonical identifier.
    type Id: SubjectId;
    /// The concrete error retained by [`crate::AnimationErrorKind::Target`].
    type Error: std::error::Error + Send + Sync + 'static;

    /// Find or register the object in this scene.
    ///
    /// # Errors
    ///
    /// Return the reason the query could not identify an object.
    fn resolve(&self, model: &mut M)
    -> Result<Self::Id, Self::Error>;

    /// Resolve a reader. Override when reading should not activate a writer.
    ///
    /// # Errors
    /// Returns the same lookup errors as [`Self::resolve`].
    fn resolve_read(
        &self,
        model: &mut M,
        _plan: &mut BindingPlan<World<M>>,
    ) -> Result<Self::Id, Self::Error> {
        self.resolve(model)
    }

    /// Resolve during lowering, optionally sharing expensive lookups through
    /// the compilation cache.
    ///
    /// # Errors
    /// Returns the same lookup errors as [`Self::resolve`].
    fn resolve_animation(
        &self,
        context: &mut crate::CompileContext<'_, M>,
    ) -> Result<Self::Id, Self::Error> {
        self.resolve(context.model_mut())
    }
}

/// A field resolved when a binding or an animation needs it.
///
/// The resolver supplies identity and the [`Field`] supplies the path and
/// interpolation. Bindings resolve at registration and animations during
/// lowering. Unused queries do no work.
///
/// # Examples
///
/// ```
/// use scenery_motiongfx::{DeferredTarget, canvas::{Text, Scene, selection_fields}};
/// let mut scene = Scene::new();
/// let text = scene.add(Text::new("hello"));
/// let word = text.select("hello");
/// use scenery_motiongfx::Animate;
/// let opacity = DeferredTarget::<_, selection_fields::opacity::Marker>::new(word);
/// scene.compile([opacity.to(0.5)]);
/// ```
#[must_use = "a deferred field does nothing until animated or followed"]
pub struct DeferredTarget<
    R,
    F: Field<Value = T>,
    T = <F as Field>::Value,
> {
    resolver: R,
    marker: PhantomData<fn() -> F>,
}

impl<R, F: Field> DeferredTarget<R, F> {
    /// Derive a value from this field using the usual binding graph.
    pub fn map<W: 'static, U, A>(
        &self,
        calculate: A,
    ) -> Computed<W, U>
    where
        Self: Source<W>,
        U: Clone + PartialEq + ThreadSafe,
        A: Fn(<Self as Source<W>>::Value) -> U + ThreadSafe,
    {
        Computed::new(self, calculate)
    }

    /// Animate field `F` of the object identified by `resolver`.
    pub const fn new(resolver: R) -> Self {
        Self {
            resolver,
            marker: PhantomData,
        }
    }
}

impl<R: Clone, F: Field> Clone for DeferredTarget<R, F> {
    fn clone(&self) -> Self {
        Self::new(self.resolver.clone())
    }
}

impl<R: std::fmt::Debug, F: Field> std::fmt::Debug
    for DeferredTarget<R, F>
{
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("DeferredTarget")
            .field("resolver", &self.resolver)
            .field("field", &std::any::type_name::<F>())
            .finish()
    }
}

/// A field that can be resolved to a concrete binding destination.
pub trait BindTarget<M, I, S, T> {
    /// Find the destination in this model.
    ///
    /// # Errors
    /// Returns a binding error for an unresolved target.
    fn resolve_destination(
        self,
        model: &mut M,
    ) -> Result<Property<I, S, T>, crate::BindingError>;
}

impl<M, I, S, T, D: Into<Property<I, S, T>>> BindTarget<M, I, S, T>
    for D
{
    fn resolve_destination(
        self,
        _: &mut M,
    ) -> Result<Property<I, S, T>, crate::BindingError> {
        Ok(self.into())
    }
}

impl<M, R: ResolveTarget<M>, F: Field>
    BindTarget<M, R::Id, F::State, F::Value>
    for DeferredTarget<R, F>
{
    fn resolve_destination(
        self,
        model: &mut M,
    ) -> Result<
        Property<R::Id, F::State, F::Value>,
        crate::BindingError,
    > {
        self.resolver
            .resolve(model)
            .map(F::property)
            .map_err(|err| {
                crate::BindingError::MissingProperty(err.to_string())
            })
    }
}

impl<M: 'static, R, F> Source<World<M>> for DeferredTarget<R, F>
where
    R: ResolveTarget<M> + Clone,
    F: Field,
    F::Value: Clone + PartialEq + ThreadSafe,
    World<M>: SubjectSource<R::Id, F::State>,
{
    type Value = F::Value;
    type Prepared = Property<R::Id, F::State, F::Value>;
    type Owned = Self;
    fn owned(&self) -> Self {
        self.clone()
    }
    fn register(
        &self,
        world: &mut World<M>,
        plan: &mut BindingPlan<World<M>>,
    ) -> Result<Self::Prepared, crate::BindingError> {
        self.resolver
            .resolve_read(world.model_mut(), plan)
            .map(F::property)
            .map_err(|err| {
                crate::BindingError::MissingProperty(err.to_string())
            })
    }
}

impl<M, R, F> crate::animation::PropertySource<M>
    for DeferredTarget<R, F>
where
    R: ResolveTarget<M>,
    F: Field,
    F::State: Clone + ThreadSafe,
    F::Value: Clone + ThreadSafe,
{
    type Id = R::Id;
    type Source = F::State;
    type Value = F::Value;

    fn resolve_property(
        &self,
        context: &mut crate::CompileContext<'_, M>,
    ) -> crate::animation::PropertyResult<R::Id, F::State, F::Value>
    {
        self.resolver
            .resolve_animation(context)
            .map(F::property)
            .map_err(|error| {
                crate::AnimationErrorKind::Target(
                    std::sync::Arc::new(error),
                )
            })
    }
}

impl<M, R, F> crate::animate::sealed::Build<M>
    for DeferredTarget<R, F>
where
    M: 'static,
    R: ResolveTarget<M>,
    F: Field,
    F::State: Clone + ThreadSafe,
    F::Value: Clone + ThreadSafe,
    World<M>: SubjectSource<R::Id, F::State>,
{
    type Value = F::Value;
    fn build<A>(
        self,
        change: crate::animation::Change<F::Value, A>,
    ) -> Animation<M>
    where
        A: Fn(&F::Value) -> F::Value + Clone + ThreadSafe,
    {
        crate::animation::change(self, change)
    }
}

/// One field of one object, like [`Property`], but storing only the
/// object's ID: the field is part of the type (`F`). Object handles return
/// these, e.g. `circle.radius()`.
#[must_use = "a field does nothing until animated (`.to(..)`) or followed"]
// Keeping the value in the type disambiguates target and fixed Input conversions.
pub struct Target<I, F: Field<Value = T>, T = <F as Field>::Value> {
    id: I,
    // `fn() -> ..` names the types without owning values of them, so a
    // `Target` is `Copy`, `Send` and `Sync` whatever they are.
    marker: PhantomData<fn() -> (T, F)>,
}
/// Shows the object ID and the field's type name.
impl<I: std::fmt::Debug, F: Field> std::fmt::Debug for Target<I, F> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Target")
            .field("id", &self.id)
            .field("field", &std::any::type_name::<F>())
            .finish()
    }
}
impl<I: Copy, F: Field> Copy for Target<I, F> {}
impl<I: Copy, F: Field> Clone for Target<I, F> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<I: Copy, F: Field> Target<I, F> {
    /// The field `F` of object `id`.
    pub const fn new(id: I) -> Self {
        Self {
            id,
            marker: PhantomData,
        }
    }
    /// The object whose field this is.
    pub(crate) const fn id(self) -> I {
        self.id
    }
    /// The same field as a [`Property`].
    pub fn property(self) -> Property<I, F::State, F::Value> {
        F::property(self.id)
    }
    /// A value calculated from this field, for other objects to follow.
    pub fn map<W: 'static, U, A>(
        &self,
        calculate: A,
    ) -> Computed<W, U>
    where
        Self: Source<W>,
        U: Clone + PartialEq + ThreadSafe,
        A: Fn(<Self as Source<W>>::Value) -> U + ThreadSafe,
    {
        Computed::new(self, calculate)
    }
}
/// Animating the field through [`Animate`](crate::Animate), like a
/// [`Property`].
impl<M, I, F> crate::animate::sealed::Build<M> for Target<I, F>
where
    M: 'static,
    I: SubjectId,
    F: Field,
    F::State: Clone + ThreadSafe,
    F::Value: Clone + ThreadSafe,
    World<M>: SubjectSource<I, F::State>,
{
    type Value = F::Value;
    fn build<A>(
        self,
        change: crate::animation::Change<F::Value, A>,
    ) -> Animation<M>
    where
        A: Fn(&F::Value) -> F::Value + Clone + ThreadSafe,
    {
        crate::animation::change(self, change)
    }
}

impl<I, F> Target<I, F>
where
    I: SubjectId,
    F: Field,
    F::State: Clone + ThreadSafe,
    F::Value: Clone + ThreadSafe,
{
    /// Animate a point or vector to `(x, y)`.
    #[track_caller]
    pub fn to_xy<M: 'static>(self, x: f64, y: f64) -> Animation<M>
    where
        F::Value: From<(f64, f64)>,
        World<M>: SubjectSource<I, F::State>,
    {
        self.to(F::Value::from((x, y)))
    }
}
impl<I: Copy, F: Field> From<Target<I, F>>
    for Property<I, F::State, F::Value>
{
    fn from(target: Target<I, F>) -> Self {
        target.property()
    }
}
impl<W, I, F> Source<W> for Target<I, F>
where
    I: SubjectId,
    F: Field,
    F::Value: Clone + PartialEq + ThreadSafe,
    W: SubjectSource<I, F::State>,
{
    type Value = F::Value;
    type Prepared = Property<I, F::State, F::Value>;
    type Owned = Self;
    fn owned(&self) -> Self {
        *self
    }
    fn register(
        &self,
        _: &mut W,
        _: &mut BindingPlan<W>,
    ) -> Result<Self::Prepared, crate::BindingError> {
        Ok(self.property())
    }
}
impl<W, I, F> BindingSource<W> for Target<I, F>
where
    I: SubjectId,
    F: Field,
    F::Value: Clone + PartialEq + ThreadSafe,
    W: SubjectSource<I, F::State>,
{
    type Value = F::Value;
    fn read(
        &self,
        world: &W,
        values: &crate::bindings::DerivedValues,
    ) -> Option<F::Value> {
        self.property().read(world, values)
    }
    fn dependencies(
        &self,
    ) -> Vec<crate::bindings::BindingDependency> {
        <Property<I, F::State, F::Value> as BindingSource<W>>::dependencies(
            &self.property(),
        )
    }
    fn validate(&self, world: &W) -> Result<(), crate::BindingError> {
        self.property().validate(world)
    }
}
