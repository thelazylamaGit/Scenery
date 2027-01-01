//! Bindings: object fields calculated from other values after each sample,
//! such as a label that follows a circle.
//!
//! A [`BindingPlan`] holds every binding in a scene. It is checked once
//! ([`BindingPlan::prepare`]: missing properties, two bindings writing one
//! field, bound fields that are also animated, cycles), which turns it into
//! [`PreparedBindings`], evaluated after each sample in dependency order. Only bindings whose inputs may
//! have changed run: those reading a field that the timeline moves between
//! this sample and the last, the sample time, or a binding that
//! recalculated. A binding whose inputs are
//! unchanged still skips recalculating.

use crate::{Property, SubjectId, source::SourceId};
use motiongfx::prelude::{SubjectSource, ThreadSafe, Timeline};
use motiongfx::timeline::PlacedClip;
use std::any::{Any, TypeId};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// A binding problem found when the scene compiles.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BindingError {
    /// A binding reads or writes a property that doesn't exist, usually a
    /// handle from another scene.
    MissingProperty(String),
    /// A computed value registered in a different scene.
    ForeignDerived,
    /// Two bindings write the same field (or a point and one of its axes).
    ConflictingWriters(String),
    /// A bound field is also animated; the binding would overwrite it.
    AnimatedDestination(String),
    /// Bindings depend on each other in a loop.
    Cycle,
    /// An expression given to a field can't be read.
    #[cfg(feature = "expr")]
    Expression(crate::expr::InputError),
}

impl fmt::Display for BindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingProperty(p) => {
                write!(f, "binding property does not exist: {p}")
            }
            Self::ForeignDerived => write!(
                f,
                "derived value belongs to a different binding plan"
            ),
            Self::ConflictingWriters(p) => {
                write!(
                    f,
                    "multiple bindings write overlapping property {p}"
                )
            }
            Self::AnimatedDestination(p) => {
                write!(f, "bound property is also animated: {p}")
            }
            Self::Cycle => {
                write!(f, "binding dependencies contain a cycle")
            }
            #[cfg(feature = "expr")]
            Self::Expression(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for BindingError {}

trait SubjectKey: ThreadSafe {
    fn as_any(&self) -> &dyn Any;
    fn equals(&self, other: &dyn SubjectKey) -> bool;
    /// Hashes the subject, consistently with [`equals`](Self::equals).
    fn hash_into(&self, state: &mut dyn Hasher);
    fn describe(&self) -> String;
}
impl<I: SubjectId> SubjectKey for I {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn equals(&self, other: &dyn SubjectKey) -> bool {
        other.as_any().downcast_ref::<I>() == Some(self)
    }
    fn hash_into(&self, mut state: &mut dyn Hasher) {
        self.hash(&mut state);
    }
    fn describe(&self) -> String {
        format!("{self:?}")
    }
}

#[derive(Clone)]
pub(crate) struct PropertyKey {
    subject: Arc<dyn SubjectKey>,
    source: TypeId,
    path: &'static str,
}
impl std::fmt::Debug for PropertyKey {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("PropertyKey")
            .field("subject", &self.subject.describe())
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}
fn paths_overlap(a: &str, b: &str) -> bool {
    let (short, long) =
        if a.len() <= b.len() { (a, b) } else { (b, a) };
    long.strip_prefix(short)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}
/// Equal for the same field of the same subject, so returned properties
/// can be found in a set.
impl PartialEq for PropertyKey {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
            && self.path == other.path
            && self.subject.equals(&*other.subject)
    }
}
impl Eq for PropertyKey {}
impl Hash for PropertyKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.source.hash(state);
        self.path.hash(state);
        self.subject.hash_into(state);
    }
}

// Group writers by object, borrowing their keys. One flat chain array avoids
// allocating a vector for each object that usually has only one writer.
struct ObjectKey<'a>(&'a PropertyKey);

impl PartialEq for ObjectKey<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.source == other.0.source
            && self.0.subject.equals(&*other.0.subject)
    }
}
impl Eq for ObjectKey<'_> {}
impl Hash for ObjectKey<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.source.hash(state);
        self.0.subject.hash_into(state);
    }
}

struct Writer {
    node: usize,
    next: Option<usize>,
}

struct Writers<'a> {
    heads: HashMap<ObjectKey<'a>, usize>,
    entries: Vec<Writer>,
}

impl<'a> Writers<'a> {
    fn new<W>(nodes: &'a [Node<W>]) -> Self {
        let capacity =
            nodes.iter().map(|node| node.destinations.len()).sum();
        let mut heads: HashMap<ObjectKey<'a>, usize> =
            HashMap::with_capacity(capacity);
        let mut entries: Vec<Writer> = Vec::with_capacity(capacity);
        // Prepending in reverse keeps the original registration order.
        for (node, binding) in nodes.iter().enumerate().rev() {
            for destination in &binding.destinations {
                let next =
                    heads.get(&ObjectKey(destination)).copied();
                if next
                    .is_some_and(|index| entries[index].node == node)
                {
                    continue;
                }
                heads.insert(ObjectKey(destination), entries.len());
                entries.push(Writer { node, next });
            }
        }
        Self { heads, entries }
    }

    fn for_object(
        &self,
        property: &PropertyKey,
    ) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(
            self.heads.get(&ObjectKey(property)).copied(),
            |&index| self.entries[index].next,
        )
        .map(|index| self.entries[index].node)
    }
}

#[cfg(test)]
mod writer_tests {
    use super::*;

    #[derive(Clone)]
    struct Pair {
        x: f64,
        y: f64,
    }
    #[derive(Clone)]
    struct Other {
        x: f64,
    }

    #[test]
    fn object_index_matches_full_scan_with_typed_ids_and_repeated_destinations()
     {
        let keys = [
            PropertyKey::of(Property::new::<()>(
                1u32,
                motiongfx::path!(Pair.x),
            )),
            PropertyKey::of(Property::new::<()>(
                1u32,
                motiongfx::path!(Pair.y),
            )),
            PropertyKey::of(Property::new::<()>(
                1u64,
                motiongfx::path!(Pair.x),
            )),
            PropertyKey::of(Property::new::<()>(
                2u32,
                motiongfx::path!(Pair.x),
            )),
            PropertyKey::of(Property::new::<()>(
                1u32,
                motiongfx::path!(Other.x),
            )),
        ];
        let mut seed = 0xA543_67F2u64;
        let nodes: Vec<Node<()>> = (0..100)
            .map(|_| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1);
                let first = (seed % keys.len() as u64) as usize;
                let destinations = if seed.is_multiple_of(3) {
                    Vec::new()
                } else {
                    vec![
                        keys[first].clone(),
                        keys[(first + 1) % keys.len()].clone(),
                        keys[first].clone(),
                    ]
                };
                Node {
                    kind: Kind::Bind,
                    destinations,
                    dependencies: Vec::new(),
                    validate: Box::new(|_| Ok(())),
                    evaluate: Box::new(|_, _, _| false),
                }
            })
            .collect();
        let writers = Writers::new(&nodes);
        for key in &keys {
            let expected: Vec<_> = nodes
                .iter()
                .enumerate()
                .filter(|(_, node)| {
                    node.destinations.iter().any(|destination| {
                        destination.source == key.source
                            && destination
                                .subject
                                .equals(&*key.subject)
                    })
                })
                .map(|(index, _)| index)
                .collect();
            assert_eq!(
                writers.for_object(key).collect::<Vec<_>>(),
                expected
            );
        }
    }
}
impl PropertyKey {
    pub(crate) fn of<I: SubjectId, S: 'static, T>(
        property: Property<I, S, T>,
    ) -> Self {
        Self {
            subject: Arc::new(property.id),
            source: TypeId::of::<S>(),
            path: property.path.field.field_path(),
        }
    }
    fn overlaps(&self, other: &Self) -> bool {
        self.source == other.source
            && self.subject.equals(&*other.subject)
            && paths_overlap(self.path, other.path)
    }
    /// The keys of the wholes this is part of, such as `position` and
    /// the whole object for `position.x`.
    pub(crate) fn wholes(&self) -> impl Iterator<Item = Self> + '_ {
        // Every path starts with `.`, so each `.` after the first ends a
        // wider path, and the empty path is the whole object.
        self.path
            .match_indices('.')
            .map(|(at, _)| &self.path[..at])
            .map(|path| Self {
                subject: self.subject.clone(),
                source: self.source,
                path,
            })
    }
    /// The clips of `timeline` that move this, or a part of it, by when
    /// they start.
    fn clips<W: 'static>(
        &self,
        timeline: &Timeline<W>,
    ) -> Vec<PlacedClip> {
        let mut clips =
            timeline.clips_of(self.subject.as_ref().as_any());
        clips.retain(|placed| {
            let field = placed.field;
            field.source_id() == self.source
                && paths_overlap(self.path, field.field_path())
        });
        clips
    }
    fn describe(&self) -> String {
        format!("{}{}", self.subject.describe(), self.path)
    }
}

/// What a binding source reads, so the plan can order bindings.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct BindingDependency(Dependency);
#[derive(Clone, Debug)]
enum Dependency {
    Property(PropertyKey),
    Computed {
        plan: u64,
        index: usize,
    },
    /// The sample time, which changes on every sample that moves it.
    Time,
}
impl BindingDependency {
    pub(crate) fn property<I: SubjectId, S: 'static, T>(
        property: Property<I, S, T>,
    ) -> Self {
        Self(Dependency::Property(PropertyKey::of(property)))
    }
    pub(crate) fn subject<I: SubjectId, S: 'static>(
        &self,
    ) -> Option<I> {
        let Dependency::Property(key) = &self.0 else {
            return None;
        };
        if key.source != TypeId::of::<S>() {
            return None;
        }
        key.subject.as_ref().as_any().downcast_ref::<I>().copied()
    }

    /// The sample time, for sources that depend only on when the scene is
    /// sampled.
    pub fn time() -> Self {
        Self(Dependency::Time)
    }
    /// The whole object `id` of type `S`: everything stored in it.
    pub fn object<I: SubjectId, S: 'static>(id: I) -> Self {
        Self(Dependency::Property(PropertyKey {
            subject: Arc::new(id),
            source: TypeId::of::<S>(),
            // The object itself; every field path starts with `.`.
            path: "",
        }))
    }
}

/// Cached computed values, read through [`ComputedSlot`]s.
#[doc(hidden)]
#[derive(Default)]
pub struct DerivedValues(Vec<Option<Box<dyn Any + Send + Sync>>>);
impl std::fmt::Debug for DerivedValues {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("DerivedValues")
            .field("len", &self.0.len())
            .finish_non_exhaustive()
    }
}

/// A registered source a binding reads while sampling: a property, a
/// computed value's [`ComputedSlot`], or a tuple of up to five of these.
/// Implementations must report everything they read in `dependencies`.
pub trait BindingSource<W>: Clone + ThreadSafe {
    /// The value read.
    type Value: Clone + PartialEq + ThreadSafe;
    #[doc(hidden)]
    fn read(
        &self,
        world: &W,
        values: &DerivedValues,
    ) -> Option<Self::Value>;
    #[doc(hidden)]
    fn dependencies(&self) -> Vec<BindingDependency>;
    #[doc(hidden)]
    fn validate(&self, world: &W) -> Result<(), BindingError>;
}

impl<W, I, S, T> BindingSource<W> for Property<I, S, T>
where
    I: SubjectId,
    S: 'static,
    T: Clone + PartialEq + ThreadSafe,
    W: SubjectSource<I, S>,
{
    type Value = T;
    fn read(&self, world: &W, _: &DerivedValues) -> Option<T> {
        world
            .get_source(self.id)
            .map(|s| self.path.lens.get_ref(s).clone())
    }
    fn dependencies(&self) -> Vec<BindingDependency> {
        vec![BindingDependency(Dependency::Property(
            PropertyKey::of(*self),
        ))]
    }
    fn validate(&self, world: &W) -> Result<(), BindingError> {
        world.get_source(self.id).map(|_| ()).ok_or_else(|| {
            BindingError::MissingProperty(
                PropertyKey::of(*self).describe(),
            )
        })
    }
}

/// A computed value registered in one [`BindingPlan`]; reads its cached
/// result.
pub struct ComputedSlot<T> {
    plan: u64,
    index: usize,
    marker: PhantomData<fn() -> T>,
}
impl<T> Copy for ComputedSlot<T> {}
impl<T> std::fmt::Debug for ComputedSlot<T> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("ComputedSlot")
            .field("plan", &self.plan)
            .field("index", &self.index)
            .finish()
    }
}
impl<T> Clone for ComputedSlot<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<W, T: Clone + PartialEq + ThreadSafe> BindingSource<W>
    for ComputedSlot<T>
{
    type Value = T;
    fn read(&self, _: &W, values: &DerivedValues) -> Option<T> {
        values
            .0
            .get(self.index)?
            .as_ref()?
            .downcast_ref::<T>()
            .cloned()
    }
    fn dependencies(&self) -> Vec<BindingDependency> {
        vec![BindingDependency(Dependency::Computed {
            plan: self.plan,
            index: self.index,
        })]
    }
    fn validate(&self, _: &W) -> Result<(), BindingError> {
        Ok(())
    }
}

macro_rules! tuple_source {
    ($($name:ident:$index:tt),+) => {
        impl<W, $($name: BindingSource<W>),+> BindingSource<W> for ($($name,)+) {
            type Value = ($($name::Value,)+);
            fn read(&self, world: &W, values: &DerivedValues) -> Option<Self::Value> {
                Some(($(self.$index.read(world, values)?,)+))
            }
            fn dependencies(&self) -> Vec<BindingDependency> {
                let mut dependencies = Vec::new();
                $(dependencies.extend(self.$index.dependencies());)+
                dependencies
            }
            fn validate(&self, world: &W) -> Result<(), BindingError> {
                $(self.$index.validate(world)?;)+
                Ok(())
            }
        }
    }
}
tuple_source!(A:0);
tuple_source!(A:0, B:1);
tuple_source!(A:0, B:1, C:2);
tuple_source!(A:0, B:1, C:2, D:3);
tuple_source!(A:0, B:1, C:2, D:3, E:4);

type Evaluate<W> = Box<
    dyn FnMut(&mut W, &mut DerivedValues, bool) -> bool + Send + Sync,
>;
type Validate<W> =
    Box<dyn Fn(&W) -> Result<(), BindingError> + Send + Sync>;

/// Why a node runs in an evaluation, as bit flags.
type Mark = u8;
/// One of its inputs may have changed: it compares its input first and
/// skips if it is the same.
const SOURCE: Mark = 1;
/// Something else wrote one of a `bind_mut`'s targets: it writes again
/// even if its input is the same, to keep the last word.
const TARGET: Mark = 2;

/// When an animated property moves.
struct Moves {
    /// Where it starts and stops moving, one after the other.
    edges: Box<[u64]>,
    /// The nodes to run while it does, and how to mark them.
    nodes: Box<[(usize, Mark)]>,
}

/// A span in which a property doesn't move, without its end. Empty while
/// it does.
#[derive(Clone, Copy)]
struct Still {
    from: u64,
    until: u64,
}

impl Still {
    const NEVER: Self = Self {
        from: u64::MAX,
        until: 0,
    };
    fn contains(self, now: u64) -> bool {
        self.from <= now && now < self.until
    }
}

impl Moves {
    fn new(clips: &[PlacedClip], nodes: Vec<(usize, Mark)>) -> Self {
        let mut edges = Vec::<u64>::with_capacity(clips.len() * 2);
        for placed in clips {
            let start = nanos(placed.clip.start);
            let end = placed.clip.end();
            let end = placed.taken_over_at.unwrap_or(end);
            let end = nanos(end).max(start);
            match edges.last_mut() {
                Some(last) if start <= *last => {
                    *last = end.max(*last);
                }
                _ => edges.extend([start, end]),
            }
        }
        Self {
            edges: edges.into_boxed_slice(),
            nodes: nodes.into_boxed_slice(),
        }
    }
    /// The span around `now` in which it is what it is then.
    fn still(&self, now: u64) -> Still {
        let passed = self.edges.partition_point(|&edge| edge <= now);
        if passed % 2 == 1 {
            return Still::NEVER;
        }
        let edge = |at: usize| self.edges.get(at).copied();
        Still {
            from: passed.checked_sub(1).and_then(edge).unwrap_or(0),
            until: edge(passed).unwrap_or(u64::MAX),
        }
    }
}

/// Centuries away for what doesn't fit.
fn nanos(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)
}

/// Sorts `(node, mark)` pairs by node and merges each node's marks.
fn merge_marks(pairs: &mut Vec<(usize, Mark)>) {
    pairs.sort_unstable_by_key(|&(node, _)| node);
    pairs.dedup_by(|later, kept| {
        let same = later.0 == kept.0;
        if same {
            kept.1 |= later.1;
        }
        same
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bind,
    Computed,
    BindMut,
}
struct Node<W> {
    kind: Kind,
    dependencies: Vec<BindingDependency>,
    /// What it writes: a bound field, or a `bind_mut`'s whole objects.
    destinations: Vec<PropertyKey>,
    validate: Validate<W>,
    /// Runs the node, or with `force` runs it even if its input is
    /// unchanged. Returns whether its output may have changed, so the
    /// nodes reading it should run.
    evaluate: Evaluate<W>,
}

type InheritedReads<W> = fn(
    &W,
    &[BindingDependency],
    &dyn Fn(&BindingDependency) -> bool,
    &mut Vec<BindingDependency>,
) -> Result<(), BindingError>;

/// Every binding and computed value in one scene. Add them with
/// [`bind`](Self::bind), [`bind_mut`](Self::bind_mut) and
/// [`computed`](Self::computed), then check them once with
/// [`prepare`](Self::prepare), which returns the [`PreparedBindings`] to
/// evaluate after each sample. A [`Scene`](crate::Scene) does all of this
/// for you.
pub struct BindingPlan<W> {
    id: u64,
    registered: HashMap<SourceId, usize>,
    nodes: Vec<Node<W>>,
    values: DerivedValues,
    // Only readers of inherited fields need the complete set of paint owners.
    pub(crate) inherited_reads: Option<InheritedReads<W>>,
}
impl<W> Default for BindingPlan<W> {
    fn default() -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            registered: HashMap::new(),
            nodes: Vec::new(),
            values: DerivedValues::default(),
            inherited_reads: None,
        }
    }
}
impl<W> fmt::Debug for BindingPlan<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BindingPlan")
            .field("nodes", &self.nodes.len())
            .finish_non_exhaustive()
    }
}

/// A [`BindingPlan`] checked by [`BindingPlan::prepare`]: its bindings in
/// evaluation order, with when the timeline moves what each one reads. Call
/// [`evaluate`](Self::evaluate) after each sample.
pub struct PreparedBindings<W> {
    /// Each node's [`Node::evaluate`], by node index.
    evaluators: Box<[Evaluate<W>]>,
    values: DerivedValues,
    /// Evaluation order: every node after the nodes it reads.
    order: Box<[usize]>,
    /// The nodes that read each node's output, and how to mark them.
    dependents: Box<[Vec<(usize, Mark)>]>,
    /// The animated properties that nodes read, or write over.
    watched: Box<[Moves]>,
    /// For each of those, the span around the last evaluation in which it
    /// doesn't move. By themselves, as every evaluation goes through them.
    stills: Box<[Still]>,
    /// The nodes that read the sample time.
    timed: Box<[usize]>,
    /// The time of the last evaluation.
    time: u64,
    /// Why each node runs in the current evaluation; 0 if it doesn't.
    dirty: Box<[Mark]>,
    /// The next evaluation runs every node.
    first_evaluation: bool,
}
impl<W> fmt::Debug for PreparedBindings<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedBindings")
            .field("nodes", &self.evaluators.len())
            .field("watched", &self.watched.len())
            .field("timed", &self.timed.len())
            .finish_non_exhaustive()
    }
}

impl<W: 'static> BindingPlan<W> {
    pub(crate) fn registered_computed<T>(
        &self,
        id: SourceId,
    ) -> Option<ComputedSlot<T>> {
        self.registered.get(&id).map(|&index| ComputedSlot {
            plan: self.id,
            index,
            marker: PhantomData,
        })
    }
    pub(crate) fn remember_computed<T>(
        &mut self,
        id: SourceId,
        slot: ComputedSlot<T>,
    ) {
        self.registered.insert(id, slot.index);
    }
    /// Check a source read outside the plan (such as by a simulation):
    /// its properties exist and its computed values belong to this plan.
    ///
    /// # Errors
    ///
    /// The first problem found.
    pub fn validate_source<S: BindingSource<W>>(
        &self,
        world: &W,
        source: &S,
    ) -> Result<(), BindingError> {
        source.validate(world)?;
        for BindingDependency(dependency) in source.dependencies() {
            if let Dependency::Computed { plan, index } = dependency
                && !self.is_own_computed(plan, index)
            {
                return Err(BindingError::ForeignDerived);
            }
        }
        Ok(())
    }

    fn is_own_computed(&self, plan: u64, index: usize) -> bool {
        plan == self.id
            && self
                .nodes
                .get(index)
                .is_some_and(|node| node.kind == Kind::Computed)
    }

    /// Set `destination` to `calculate(value)` whenever `source`'s value
    /// changes. `calculate` should depend only on its input, so seeking
    /// reproduces the same result.
    pub fn bind<I, S, T, Source, F>(
        &mut self,
        destination: impl Into<Property<I, S, T>>,
        source: Source,
        calculate: F,
    ) where
        I: SubjectId,
        S: 'static,
        T: Clone + ThreadSafe,
        W: SubjectSource<I, S>,
        Source: BindingSource<W>,
        F: Fn(Source::Value) -> T + ThreadSafe,
    {
        let destination = destination.into();
        let validation_source = source.clone();
        let mut previous = None;
        self.nodes.push(Node {
            kind: Kind::Bind,
            dependencies: source.dependencies(),
            destinations: vec![PropertyKey::of(destination)],
            validate: Box::new(move |world| {
                validation_source.validate(world)?;
                world
                    .get_source(destination.id)
                    .map(|_| ())
                    .ok_or_else(|| {
                        BindingError::MissingProperty(
                            PropertyKey::of(destination).describe(),
                        )
                    })
            }),
            evaluate: Box::new(move |world, values, force| {
                let input = source
                    .read(world, values)
                    .expect("validated binding source exists");
                if !force && previous.as_ref() == Some(&input) {
                    return false;
                }
                let output = calculate(input.clone());
                world.apply_source(destination.id, |object| {
                    *destination.path.lens.get_mut(object) = output
                });
                previous = Some(input);
                true
            }),
        });
        self.values.0.push(None);
    }

    /// Run `write` with `source`'s value whenever it changes, or when
    /// anything else writes one of `targets` (whole objects, from
    /// [`BindingDependency::object`]), so `write` always has the last
    /// word on them. `write` should set fields from the value alone, so
    /// seeking reproduces the same result.
    pub fn bind_mut<Source, F>(
        &mut self,
        targets: Vec<BindingDependency>,
        source: Source,
        mut write: F,
    ) where
        Source: BindingSource<W>,
        F: FnMut(&mut W, Source::Value) + ThreadSafe,
    {
        let destinations = targets
            .into_iter()
            .filter_map(|BindingDependency(target)| match target {
                Dependency::Property(key) => Some(key),
                _ => None,
            })
            .collect();
        let validation_source = source.clone();
        let mut previous = None;
        self.nodes.push(Node {
            kind: Kind::BindMut,
            dependencies: source.dependencies(),
            destinations,
            validate: Box::new(move |world| {
                validation_source.validate(world)
            }),
            // Forced when something else wrote one of its targets.
            evaluate: Box::new(move |world, values, force| {
                let input = source
                    .read(world, values)
                    .expect("validated bind_mut source exists");
                if !force && previous.as_ref() == Some(&input) {
                    return false;
                }
                write(world, input.clone());
                previous = Some(input);
                true
            }),
        });
        self.values.0.push(None);
    }

    /// Cache `calculate(value)` of `source`, recalculated when its value
    /// changes, for other bindings to read through the returned slot.
    pub fn computed<Source, T, F>(
        &mut self,
        source: Source,
        calculate: F,
    ) -> ComputedSlot<T>
    where
        Source: BindingSource<W>,
        T: Clone + PartialEq + ThreadSafe,
        F: Fn(Source::Value) -> T + ThreadSafe,
    {
        let index = self.nodes.len();
        let validation_source = source.clone();
        let mut previous = None;
        self.nodes.push(Node {
            kind: Kind::Computed,
            dependencies: source.dependencies(),
            destinations: Vec::new(),
            validate: Box::new(move |world| {
                validation_source.validate(world)
            }),
            evaluate: Box::new(move |world, values, force| {
                let input = source
                    .read(world, values)
                    .expect("validated derived source exists");
                if !force && previous.as_ref() == Some(&input) {
                    return false;
                }
                let output = calculate(input.clone());
                previous = Some(input);
                let slot = &mut values.0[index];
                if let Some(cached) = slot.as_mut() {
                    let cached = cached
                        .downcast_mut::<T>()
                        .expect("derived output type is fixed");
                    // An unchanged result, such as a rounded or clamped
                    // value, stops here: nothing reading it needs to run.
                    if !force && *cached == output {
                        return false;
                    }
                    *cached = output;
                } else {
                    *slot = Some(Box::new(output));
                }
                true
            }),
        });
        self.values.0.push(None);
        ComputedSlot {
            plan: self.id,
            index,
            marker: PhantomData,
        }
    }

    /// Check every binding against `world` and a baked `timeline`, and
    /// work out the order to evaluate them in and when the timeline moves
    /// what each one reads.
    ///
    /// # Errors
    ///
    /// A [`BindingError`] for a missing property, two bindings writing one
    /// field, a bound field that the timeline animates, a computed value
    /// from another plan, or a cycle. The plan is dropped: these are
    /// mistakes in how the bindings were added, not conditions to retry.
    pub fn prepare(
        self,
        world: &W,
        timeline: &Timeline<W>,
    ) -> Result<PreparedBindings<W>, BindingError> {
        let count = self.nodes.len();
        // `predecessors[node]` must run before `node`. A `bind_mut` writes
        // whole objects, so ordering its readers after it is held back
        // until the rest is known; see below.
        let mut predecessors: Vec<Vec<(usize, Mark)>> =
            vec![Vec::new(); count];
        let mut bind_mut_readers = Vec::new();
        // The clips that move each property that is read or written over,
        // and the nodes that do so.
        let mut watchers = HashMap::<
            PropertyKey,
            (Vec<PlacedClip>, Vec<(usize, Mark)>),
        >::new();
        let mut watch =
            |property: &PropertyKey, node: usize, mark: Mark| {
                let (clips, nodes) =
                    watchers.entry(property.clone()).or_insert_with(
                        || (property.clips(timeline), Vec::new()),
                    );
                if !clips.is_empty() {
                    nodes.push((node, mark));
                }
            };
        let mut timed = Vec::new();
        let writers = Writers::new(&self.nodes);
        let mut inherited = Vec::new();
        let bound = |read: &BindingDependency| {
            let Dependency::Property(key) = &read.0 else {
                return false;
            };
            writers.for_object(key).any(|i| {
                let node = &self.nodes[i];
                node.kind == Kind::Bind
                    && node
                        .destinations
                        .iter()
                        .any(|d| d.overlaps(key))
            })
        };
        for (index, node) in self.nodes.iter().enumerate() {
            (node.validate)(world)?;
            for destination in &node.destinations {
                for other_index in writers
                    .for_object(destination)
                    .take_while(|&writer| writer < index)
                {
                    let other = &self.nodes[other_index];
                    if !other
                        .destinations
                        .iter()
                        .any(|other| destination.overlaps(other))
                    {
                        continue;
                    }
                    // A `bind_mut` writes after any binding of the same
                    // object, and after earlier `bind_mut`s of it. Two
                    // bindings of one field are ambiguous.
                    match (node.kind, other.kind) {
                        (Kind::BindMut, _) => {
                            predecessors[index]
                                .push((other_index, TARGET));
                        }
                        (_, Kind::BindMut) => {
                            predecessors[other_index]
                                .push((index, TARGET));
                        }
                        _ => {
                            return Err(
                                BindingError::ConflictingWriters(
                                    destination.describe(),
                                ),
                            );
                        }
                    }
                }
                match node.kind {
                    Kind::Bind
                        if !destination
                            .clips(timeline)
                            .is_empty() =>
                    {
                        return Err(
                            BindingError::AnimatedDestination(
                                destination.describe(),
                            ),
                        );
                    }
                    // A `bind_mut` writes again after the timeline does.
                    Kind::BindMut => {
                        watch(destination, index, TARGET);
                    }
                    _ => {}
                }
            }
            if let Some(expand) = self.inherited_reads {
                inherited.clear();
                expand(
                    world,
                    &node.dependencies,
                    &bound,
                    &mut inherited,
                )?;
            }
            for BindingDependency(dependency) in
                node.dependencies.iter().chain(&inherited)
            {
                match dependency {
                    Dependency::Computed {
                        plan,
                        index: computed,
                    } => {
                        if !self.is_own_computed(*plan, *computed) {
                            return Err(BindingError::ForeignDerived);
                        }
                        predecessors[index].push((*computed, SOURCE));
                    }
                    Dependency::Property(source) => {
                        watch(source, index, SOURCE);
                        for writer in writers.for_object(source) {
                            let other = &self.nodes[writer];
                            if !other
                                .destinations
                                .iter()
                                .any(|d| d.overlaps(source))
                            {
                                continue;
                            }
                            if other.kind == Kind::BindMut {
                                // A `bind_mut` reading its own target sees
                                // the value it wrote last time.
                                if writer != index {
                                    bind_mut_readers
                                        .push((writer, index));
                                }
                            } else {
                                // Reading its own destination is a cycle.
                                predecessors[index]
                                    .push((writer, SOURCE));
                            }
                        }
                    }
                    Dependency::Time => timed.push(index),
                }
            }
        }
        // A binding reading a `bind_mut`'s object runs after it, unless the
        // `bind_mut` depends on that binding: then it reads the object as
        // it was before the `bind_mut` wrote. Usually the two touch
        // different fields, such as one binding `x` and the other `y`.
        let mut feeds = Vec::new();
        for (writer, reader) in bind_mut_readers {
            feeds.clear();
            feeds.push(writer);
            let mut seen = vec![false; count];
            while let Some(node) = feeds.pop() {
                for &(predecessor, _) in &predecessors[node] {
                    if !std::mem::replace(
                        &mut seen[predecessor],
                        true,
                    ) {
                        feeds.push(predecessor);
                    }
                }
            }
            if !seen[reader] {
                predecessors[reader].push((writer, SOURCE));
            }
        }

        // Kahn's algorithm, taking the earliest-added ready node first, so
        // independent nodes run in the order they were added.
        let mut dependents = vec![Vec::new(); count];
        let mut incoming = vec![0; count];
        for (index, predecessors) in
            predecessors.iter_mut().enumerate()
        {
            merge_marks(predecessors);
            incoming[index] = predecessors.len();
            for &(predecessor, mark) in predecessors.iter() {
                dependents[predecessor].push((index, mark));
            }
        }
        let mut ready: BinaryHeap<Reverse<usize>> = incoming
            .iter()
            .enumerate()
            .filter_map(|(i, &n)| (n == 0).then_some(Reverse(i)))
            .collect();
        let mut order = Vec::with_capacity(count);
        while let Some(Reverse(index)) = ready.pop() {
            order.push(index);
            for &(dependent, _) in &dependents[index] {
                incoming[dependent] -= 1;
                if incoming[dependent] == 0 {
                    ready.push(Reverse(dependent));
                }
            }
        }
        if order.len() != count {
            return Err(BindingError::Cycle);
        }

        timed.dedup();
        let watched = watchers
            .into_values()
            .filter(|(_, nodes)| !nodes.is_empty())
            .map(|(clips, mut nodes)| {
                merge_marks(&mut nodes);
                Moves::new(&clips, nodes)
            })
            .collect::<Box<[_]>>();
        Ok(PreparedBindings {
            evaluators: self
                .nodes
                .into_iter()
                .map(|node| node.evaluate)
                .collect(),
            values: self.values,
            order: order.into_boxed_slice(),
            dependents: dependents.into_boxed_slice(),
            stills: vec![Still::NEVER; watched.len()]
                .into_boxed_slice(),
            watched,
            timed: timed.into_boxed_slice(),
            time: 0,
            dirty: vec![0; count].into_boxed_slice(),
            first_evaluation: true,
        })
    }
}

impl<W> PreparedBindings<W> {
    // Compilation-only query: endpoints alone cannot prove constancy.
    pub(crate) fn is_constant<T>(
        &self,
        source: ComputedSlot<T>,
    ) -> bool {
        let mut varying = vec![false; self.evaluators.len()];
        for &node in self.timed.iter() {
            varying[node] = true;
        }
        for moves in &self.watched {
            for &(node, _) in &moves.nodes {
                varying[node] = true;
            }
        }
        for &node in self.order.iter() {
            if varying[node] {
                for &(dependent, _) in &self.dependents[node] {
                    varying[dependent] = true;
                }
            }
        }
        !varying[source.index]
    }

    // A planned clock with no fades need not wake on scene time.
    pub(crate) fn stop_clock<T>(&mut self, source: ComputedSlot<T>) {
        let mut timed = std::mem::take(&mut self.timed).into_vec();
        timed.retain(|&node| node != source.index);
        self.timed = timed.into_boxed_slice();
    }

    pub(crate) fn invalidate(&mut self) {
        self.first_evaluation = true;
    }
    /// The current value of `source`, after [`evaluate`](Self::evaluate).
    pub fn read_source<S: BindingSource<W>>(
        &self,
        world: &W,
        source: &S,
    ) -> Option<S::Value> {
        source.read(world, &self.values)
    }

    /// Run the bindings whose inputs may have changed since the last call:
    /// those reading a field that the timeline moves between then and
    /// `time`, those reading the sample time, and those reading a binding
    /// that recalculated. The first call runs every binding. Call after
    /// each timeline sample, with its time.
    pub fn evaluate(&mut self, world: &mut W, time: Duration) {
        let reset = self.first_evaluation;
        self.first_evaluation = false;
        let now = nanos(time);
        if reset || now != self.time {
            self.time = now;
            for (still, moves) in
                self.stills.iter_mut().zip(&self.watched)
            {
                if still.contains(now) && !reset {
                    continue;
                }
                *still = moves.still(now);
                for &(node, mark) in &moves.nodes {
                    self.dirty[node] |= mark;
                }
            }
            for &node in &self.timed {
                self.dirty[node] |= SOURCE;
            }
        }
        for &index in self.order.iter() {
            // Cleared even when resetting, so marks made by this pass don't
            // carry over to the next.
            let mark = std::mem::take(&mut self.dirty[index]);
            if !reset && mark == 0 {
                continue;
            }
            let force = reset || mark & TARGET != 0;
            if (self.evaluators[index])(
                world,
                &mut self.values,
                force,
            ) {
                for &(dependent, mark) in &self.dependents[index] {
                    self.dirty[dependent] |= mark;
                }
            }
        }
    }
}
