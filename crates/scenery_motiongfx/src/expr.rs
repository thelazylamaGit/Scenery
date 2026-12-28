//! Expressions as object inputs: [`Expr`]s that read signals, properties
//! and computed values, and that builder setters accept.
//!
//! An expression does what a closure in `.map(..)` does, but as data, so a
//! script or an editor can make one. In Rust, prefer closures.
//!
//! ```
//! use motiongfx::prelude::{ease, ms, s};
//! use scenery_motiongfx::canvas::prelude::*;
//! use scenery_motiongfx::expr::vector;
//!
//! let mut scene = Scene::new();
//! let radius = signal(10.0);
//! let r = radius.expr();
//! let circle = scene.add(Circle::new(&r * 2.0));
//! // A property is read through its scene.
//! let edge = scene.expr(circle.radius());
//! let dot = scene.add(Circle::new(2.0).position(vector(edge, 0.0)));
//!
//! let mut compiled =
//!     scene.compile([radius.to(20.0).over(s(1)).ease(ease::linear)]);
//! compiled.sample(ms(500));
//! assert_eq!(compiled[dot.position()], Point::new(30.0, 0.0));
//! ```
use std::fmt;
use std::sync::Arc;

use kurbo::Point;
use motiongfx::prelude::ThreadSafe;
use peniko::Color;
pub use scenery_expr::{
    Expr, ExprError, InputId, Type, format, lerp, select, vector,
};
use scenery_expr::{Program, Value};

use crate::bindings::{BindingDependency, DerivedValues};
use crate::input::{MappedRead, PreparedReader, Reader};
use crate::source::SourceId;
use crate::{
    BindingError, BindingPlan, BindingSource, Input, Scene, Signal,
    SignalId, SignalValues, Source, World,
};

/// A type an expression can read and work out: `f64`, `bool`, [`Point`],
/// `(f64, f64)`, [`Color`] and `Arc<str>`.
pub trait ExprValue:
    Clone + PartialEq + ThreadSafe + sealed::Convert
{
}
impl<T: Clone + PartialEq + ThreadSafe + sealed::Convert> ExprValue
    for T
{
}

mod sealed {
    use super::{Type, Value};

    pub trait Convert: Sized {
        const TYPE: Type;
        fn into_value(self) -> Value;
        /// `None` if `value` is of another type.
        fn from_value(value: Value) -> Option<Self>;
    }
}

macro_rules! convert {
    ($($type:ty, $kind:ident: $to:expr, $from:expr;)+) => {$(
        impl sealed::Convert for $type {
            const TYPE: Type = Type::$kind;
            fn into_value(self) -> Value {
                Value::$kind($to(self))
            }
            fn from_value(value: Value) -> Option<Self> {
                match value {
                    Value::$kind(value) => Some($from(value)),
                    _ => None,
                }
            }
        }
    )+};
}
convert! {
    f64, Number: std::convert::identity, std::convert::identity;
    bool, Bool: std::convert::identity, std::convert::identity;
    Point, Vector: |p: Point| [p.x, p.y], |[x, y]: [f64; 2]| Point::new(x, y);
    (f64, f64), Vector: |(x, y)| [x, y], |[x, y]: [f64; 2]| (x, y);
    Color, Color: |c: Color| c.components, Color::new;
    Arc<str>, Text: std::convert::identity, std::convert::identity;
}

/// Why a field can't follow an expression, found when the scene compiles.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputError {
    /// The expression was built from the wrong types.
    Expression(ExprError),
    /// The expression's value isn't what the field holds.
    Type {
        /// What the field holds.
        expected: Type,
        /// What the expression gives.
        found: Type,
    },
    /// The expression reads an input that wasn't made by
    /// [`Signal::expr`], or by [`Scene::expr`] for this kind of scene.
    Unconnected(InputId),
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expression(error) => {
                write!(f, "invalid expression: {error}")
            }
            Self::Type { expected, found } => write!(
                f,
                "a field that holds a {expected} can't follow an \
                 expression that gives a {found}"
            ),
            Self::Unconnected(InputId(id)) => write!(
                f,
                "an expression reads input {id}, which isn't a signal \
                 or a source of this scene"
            ),
        }
    }
}

impl std::error::Error for InputError {}

impl From<InputError> for BindingError {
    fn from(error: InputError) -> Self {
        Self::Expression(error)
    }
}

/// A signal as an expression input. Free of the scene's model, so
/// `signal.expr()` doesn't have to name one.
struct SignalInput(Arc<dyn ReadSignal>);

trait ReadSignal: Send + Sync {
    fn register(
        &self,
        signals: &mut SignalValues,
    ) -> (SignalId, BindingDependency);
    fn read(
        &self,
        signals: &SignalValues,
        id: SignalId,
    ) -> Option<Value>;
}

impl<T: ExprValue> ReadSignal for Signal<T> {
    fn register(
        &self,
        signals: &mut SignalValues,
    ) -> (SignalId, BindingDependency) {
        let id = signals.register(self);
        (id, BindingDependency::property(self.property(id)))
    }
    fn read(
        &self,
        signals: &SignalValues,
        id: SignalId,
    ) -> Option<Value> {
        signals.get::<T>(id).cloned().map(T::into_value)
    }
}

/// Any other source of a scene with model `M`, as an expression input.
struct SourceInput<M>(Box<dyn RegisterSource<M>>);

/// A registered source, and what it reads.
type Registered<M> = (Box<dyn ReadSource<M>>, Vec<BindingDependency>);

trait RegisterSource<M>: Send + Sync {
    fn register(
        &self,
        world: &mut World<M>,
        plan: &mut BindingPlan<World<M>>,
    ) -> Result<Registered<M>, BindingError>;
}

trait ReadSource<M>: Send + Sync {
    fn read(
        &self,
        world: &World<M>,
        values: &DerivedValues,
    ) -> Option<Value>;
    fn validate(&self, world: &World<M>) -> Result<(), BindingError>;
}

/// A source, before and after it is registered.
struct Erased<S>(S);

impl<M: 'static, S> RegisterSource<M> for Erased<S>
where
    S: Source<World<M>, Value: ExprValue> + ThreadSafe,
{
    fn register(
        &self,
        world: &mut World<M>,
        plan: &mut BindingPlan<World<M>>,
    ) -> Result<Registered<M>, BindingError> {
        let source = self.0.register(world, plan)?;
        let dependencies = source.dependencies();
        Ok((Box::new(Erased(source)), dependencies))
    }
}

impl<M, S> ReadSource<M> for Erased<S>
where
    S: BindingSource<World<M>, Value: ExprValue>,
{
    fn read(
        &self,
        world: &World<M>,
        values: &DerivedValues,
    ) -> Option<Value> {
        self.0.read(world, values).map(sealed::Convert::into_value)
    }
    fn validate(&self, world: &World<M>) -> Result<(), BindingError> {
        self.0.validate(world)
    }
}

impl<T: ExprValue> Signal<T> {
    /// This signal in an expression.
    pub fn expr(&self) -> Expr {
        input::<T>(
            self.source_id(),
            Arc::new(SignalInput(Arc::new(self.clone()))),
        )
    }
}

impl<M: 'static> Scene<M> {
    /// A property, computed value or other source of this scene in an
    /// expression. Each call makes a new input, so keep the expression to
    /// use it more than once.
    pub fn expr<S>(&self, source: S) -> Expr
    where
        S: Source<World<M>, Value: ExprValue>,
    {
        input::<S::Value>(
            SourceId::new(),
            Arc::new(SourceInput::<M>(Box::new(Erased(
                source.owned(),
            )))),
        )
    }
}

fn input<T: ExprValue>(
    id: SourceId,
    source: Arc<dyn std::any::Any + Send + Sync>,
) -> Expr {
    scenery_expr::Input::new(InputId(id.number()), T::TYPE)
        .with_source(source)
        .into()
}

/// One input of a registered expression.
enum InputReader<M> {
    Signal(Arc<dyn ReadSignal>, SignalId),
    Source(Box<dyn ReadSource<M>>),
}

/// An expression registered in a scene. It is a source like any other, so
/// the binding that reads it runs only when an input may have changed.
struct ExprReader<M> {
    program: Arc<Program>,
    /// In the order of the program's inputs.
    inputs: Box<[InputReader<M>]>,
}

impl<M, T: ExprValue> MappedRead<M, T> for ExprReader<M> {
    fn read(
        &self,
        world: &World<M>,
        values: &DerivedValues,
    ) -> Option<T> {
        let value = self.program.evaluate(|index| {
            match &self.inputs[index] {
                InputReader::Signal(signal, id) => {
                    signal.read(&world.signals, *id)
                }
                InputReader::Source(source) => {
                    source.read(world, values)
                }
            }
        })?;
        T::from_value(value)
    }
    fn validate(&self, world: &World<M>) -> Result<(), BindingError> {
        // A registered signal is always there.
        self.inputs.iter().try_for_each(|input| match input {
            InputReader::Signal(..) => Ok(()),
            InputReader::Source(source) => source.validate(world),
        })
    }
}

fn register<M: 'static, T: ExprValue>(
    program: &Arc<Program>,
    world: &mut World<M>,
    plan: &mut BindingPlan<World<M>>,
) -> Result<PreparedReader<M, T>, BindingError> {
    let mut dependencies = Vec::new();
    let mut inputs = Vec::with_capacity(program.inputs().len());
    for input in program.inputs() {
        let source = input.source();
        let reader = if let Some(SignalInput(signal)) =
            source.and_then(|source| source.downcast_ref())
        {
            let (id, dependency) =
                signal.register(&mut world.signals);
            dependencies.push(dependency);
            InputReader::Signal(signal.clone(), id)
        } else if let Some(SourceInput::<M>(source)) =
            source.and_then(|source| source.downcast_ref())
        {
            let (source, reads) = source.register(world, plan)?;
            dependencies.extend(reads);
            InputReader::Source(source)
        } else {
            return Err(InputError::Unconnected(input.id()).into());
        };
        inputs.push(reader);
    }
    Ok(PreparedReader {
        reader: Arc::new(ExprReader {
            program: program.clone(),
            inputs: inputs.into(),
        }),
        dependencies,
    })
}

/// Follow an expression. One that reads nothing becomes a fixed value. A
/// mistake in the expression is reported when the scene compiles.
impl<M: 'static, T: ExprValue> From<Expr> for Input<M, T> {
    fn from(expr: Expr) -> Self {
        let program = Program::compile(&expr)
            .map_err(InputError::Expression)
            .and_then(|program| match program.value_type() {
                found if found == T::TYPE => Ok(Arc::new(program)),
                found => Err(InputError::Type {
                    expected: T::TYPE,
                    found,
                }),
            });
        if let Ok(program) = &program
            && program.inputs().len() == 0
            && let Some(value) =
                program.evaluate(|_| None).and_then(T::from_value)
        {
            return Self::Fixed(value);
        }
        Self::Reader(Reader {
            register: Arc::new(move |world, plan| match &program {
                Ok(program) => register(program, world, plan),
                Err(error) => Err(error.clone().into()),
            }),
        })
    }
}

impl<M: 'static, T: ExprValue> From<&Expr> for Input<M, T> {
    fn from(expr: &Expr) -> Self {
        expr.clone().into()
    }
}
