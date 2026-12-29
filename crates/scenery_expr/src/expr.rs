//! [`Expr`]: a calculation as an immutable value, and what builds one.
use std::any::Any;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};
use std::sync::Arc;

use crate::operation::{Comparison, Operation};
use crate::template::Template;
use crate::{ExprError, Type, Value};

/// Names one input of an expression. Inputs with the same ID are the same
/// input; what an ID stands for is up to whoever made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InputId(pub u64);

/// Something an expression reads each time it is worked out, such as a
/// signal.
#[derive(Clone)]
pub struct Input {
    id: InputId,
    value_type: Type,
    source: Option<Arc<dyn Any + Send + Sync>>,
}

impl Input {
    /// The input `id`, whose value is a `value_type`.
    #[must_use]
    pub fn new(id: InputId, value_type: Type) -> Self {
        Self {
            id,
            value_type,
            source: None,
        }
    }
    /// This input, carrying what it reads. Expressions don't look at it;
    /// whoever connects them gets it back with [`source`](Self::source).
    #[must_use]
    pub fn with_source(
        self,
        source: Arc<dyn Any + Send + Sync>,
    ) -> Self {
        Self {
            source: Some(source),
            ..self
        }
    }
    /// Which input this is.
    #[must_use]
    pub fn id(&self) -> InputId {
        self.id
    }
    /// The type of its value.
    #[must_use]
    pub fn value_type(&self) -> Type {
        self.value_type
    }
    /// What it reads, if it was made with a source.
    #[must_use]
    pub fn source(&self) -> Option<&(dyn Any + Send + Sync)> {
        self.source.as_deref()
    }
}

impl fmt::Debug for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Input")
            .field("id", &self.id)
            .field("value_type", &self.value_type)
            .finish_non_exhaustive()
    }
}

/// A calculation: a constant, an [`Input`], or an operation on other
/// expressions. Cloning shares it.
///
/// Numbers and points add, subtract and scale with `+ - * /`. Building
/// never fails: an operation on the wrong types gives an expression whose
/// [`value_type`](Self::value_type) is the error, and so does anything
/// built from it.
///
/// ```
/// use scenery_expr::{Expr, Input, InputId, Type, select, vector};
///
/// let x = Expr::from(Input::new(InputId(0), Type::Number));
/// let point = vector(&x * 2.0, select(x.gt(3.0), 1.0, -1.0));
/// assert_eq!(point.value_type(), Ok(Type::Vector));
/// assert!((x + "text").value_type().is_err());
/// ```
#[derive(Clone)]
#[must_use = "an expression does nothing until something follows it"]
pub struct Expr(Arc<Node>);

pub(crate) enum Node {
    Constant(Value),
    Input(Input),
    Apply {
        operation: Operation,
        operands: Vec<Expr>,
        value_type: Type,
        /// See [`Expr::is_constant`].
        constant: bool,
        /// See [`Expr::depth`].
        depth: u32,
    },
    Invalid(ExprError),
}

/// Dropping a long chain of operations one inside another would overflow
/// the stack, so the operands are dropped in a loop.
impl Drop for Node {
    fn drop(&mut self) {
        let mut pending = self.take_operands();
        while let Some(Expr(node)) = pending.pop() {
            if let Some(mut node) = Arc::into_inner(node) {
                pending.append(&mut node.take_operands());
            }
        }
    }
}

impl Node {
    fn take_operands(&mut self) -> Vec<Expr> {
        match self {
            Self::Apply { operands, .. } => std::mem::take(operands),
            _ => Vec::new(),
        }
    }
}

/// Shows the outermost operation only: an expression can be very deep.
impl fmt::Debug for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.node() {
            Node::Constant(value) => {
                f.debug_tuple("Constant").field(value).finish()
            }
            Node::Input(input) => input.fmt(f),
            Node::Apply { operation, .. } => {
                write!(f, "Expr({}, ..)", operation.name())
            }
            Node::Invalid(error) => {
                f.debug_tuple("Invalid").field(error).finish()
            }
        }
    }
}

impl Expr {
    pub(crate) fn node(&self) -> &Node {
        &self.0
    }

    fn apply<const N: usize>(
        operation: Operation,
        operands: [Self; N],
    ) -> Self {
        Self::apply_to(operation, operands.into())
    }

    fn apply_to(operation: Operation, operands: Vec<Self>) -> Self {
        let types: Result<Vec<Type>, ExprError> =
            operands.iter().map(Self::value_type).collect();
        let node =
            types.and_then(|found| match operation.result(&found) {
                Some(value_type) => Ok(Node::Apply {
                    constant: operands.iter().all(Self::is_constant),
                    depth: operands
                        .iter()
                        .map(Self::depth)
                        .max()
                        .unwrap_or(0)
                        .saturating_add(1),
                    operation,
                    operands,
                    value_type,
                }),
                None => Err(ExprError::Operands {
                    operation: operation.name(),
                    found,
                }),
            });
        Self(Arc::new(node.unwrap_or_else(Node::Invalid)))
    }

    /// The type of its value.
    ///
    /// # Errors
    ///
    /// The first mistake made building it.
    pub fn value_type(&self) -> Result<Type, ExprError> {
        match self.node() {
            Node::Constant(value) => Ok(value.value_type()),
            Node::Input(input) => Ok(input.value_type()),
            Node::Apply { value_type, .. } => Ok(*value_type),
            Node::Invalid(error) => Err(error.clone()),
        }
    }

    /// Whether it reads no input, so its value never changes.
    #[must_use]
    pub fn is_constant(&self) -> bool {
        match self.node() {
            Node::Constant(_) => true,
            Node::Apply { constant, .. } => *constant,
            Node::Input(_) | Node::Invalid(_) => false,
        }
    }

    /// How many operations are inside one another, at most. Compiling and
    /// running take at least this many steps, so whoever takes expressions
    /// from others can refuse very deep ones.
    #[must_use]
    pub fn depth(&self) -> u32 {
        match self.node() {
            Node::Apply { depth, .. } => *depth,
            _ => 0,
        }
    }

    /// The input, if that is all this is.
    #[must_use]
    pub fn as_input(&self) -> Option<&Input> {
        match self.node() {
            Node::Input(input) => Some(input),
            _ => None,
        }
    }

    /// Its sine, in radians.
    pub fn sin(&self) -> Self {
        Self::apply(Operation::Sin, [self.clone()])
    }
    /// Its cosine, in radians.
    pub fn cos(&self) -> Self {
        Self::apply(Operation::Cos, [self.clone()])
    }

    /// The x of a point.
    pub fn x(&self) -> Self {
        Self::apply(Operation::X, [self.clone()])
    }
    /// The y of a point.
    pub fn y(&self) -> Self {
        Self::apply(Operation::Y, [self.clone()])
    }

    fn compare(&self, how: Comparison, other: Self) -> Self {
        Self::apply(Operation::Compare(how), [self.clone(), other])
    }
    /// Whether it is less than `other`.
    pub fn lt(&self, other: impl Into<Self>) -> Self {
        self.compare(Comparison::Less, other.into())
    }
    /// Whether it is less than or equal to `other`.
    pub fn le(&self, other: impl Into<Self>) -> Self {
        self.compare(Comparison::LessOrEqual, other.into())
    }
    /// Whether it is greater than `other`.
    pub fn gt(&self, other: impl Into<Self>) -> Self {
        self.compare(Comparison::Greater, other.into())
    }
    /// Whether it is greater than or equal to `other`.
    pub fn ge(&self, other: impl Into<Self>) -> Self {
        self.compare(Comparison::GreaterOrEqual, other.into())
    }
    /// Whether it equals `other`; both numbers or both bools.
    pub fn eq(&self, other: impl Into<Self>) -> Self {
        self.compare(Comparison::Equal, other.into())
    }
    /// Whether it differs from `other`; both numbers or both bools.
    pub fn ne(&self, other: impl Into<Self>) -> Self {
        self.compare(Comparison::NotEqual, other.into())
    }
}

/// `then` while `condition` is true, otherwise `otherwise`. Both must have
/// the same type.
pub fn select(
    condition: impl Into<Expr>,
    then: impl Into<Expr>,
    otherwise: impl Into<Expr>,
) -> Expr {
    let operands = [condition.into(), then.into(), otherwise.into()];
    let [condition, then, otherwise] = &operands;
    // A choice already made is only what it chose, if the types are right.
    let chosen = match condition.node() {
        Node::Constant(Value::Bool(true)) => Some(then.clone()),
        Node::Constant(Value::Bool(false)) => Some(otherwise.clone()),
        _ => None,
    };
    let select = Expr::apply(Operation::Select, operands);
    chosen
        .filter(|_| select.value_type().is_ok())
        .unwrap_or(select)
}

/// The value `t` of the way from `start` to `end`, which are both numbers,
/// points or colours. `t` isn't limited to 0 to 1.
pub fn lerp(
    start: impl Into<Expr>,
    end: impl Into<Expr>,
    t: impl Into<Expr>,
) -> Expr {
    let operands = [start.into(), end.into(), t.into()];
    Expr::apply(Operation::Lerp, operands)
}

/// The point with these coordinates.
pub fn vector(x: impl Into<Expr>, y: impl Into<Expr>) -> Expr {
    Expr::apply(Operation::Vector, [x.into(), y.into()])
}

/// `template` with each number in place of a `{}`, or of a `{:.2}` for two
/// decimals, as [`std::format!`] writes them. `{{` and `}}` are braces.
///
/// ```
/// use scenery_expr::{Program, Value, format};
/// let label = format("{:.1}% of {}", [12.345.into(), 8.0.into()]);
/// let value = Program::compile(&label)?.evaluate(|_| None);
/// assert_eq!(value, Some(Value::Text("12.3% of 8".into())));
/// # Ok::<(), scenery_expr::ExprError>(())
/// ```
pub fn format(
    template: &str,
    numbers: impl IntoIterator<Item = Expr>,
) -> Expr {
    let numbers: Vec<Expr> = numbers.into_iter().collect();
    match Template::parse(template, numbers.len()) {
        Ok(template) => Expr::apply_to(
            Operation::Format(Arc::new(template)),
            numbers,
        ),
        Err(error) => {
            Expr(Arc::new(Node::Invalid(ExprError::Template(error))))
        }
    }
}

impl From<Value> for Expr {
    fn from(value: Value) -> Self {
        Self(Arc::new(Node::Constant(value)))
    }
}
impl From<Input> for Expr {
    fn from(input: Input) -> Self {
        Self(Arc::new(Node::Input(input)))
    }
}
impl From<&Expr> for Expr {
    fn from(expr: &Expr) -> Self {
        expr.clone()
    }
}
impl From<f64> for Expr {
    fn from(number: f64) -> Self {
        Value::Number(number).into()
    }
}
impl From<bool> for Expr {
    fn from(value: bool) -> Self {
        Value::Bool(value).into()
    }
}
impl From<(f64, f64)> for Expr {
    fn from((x, y): (f64, f64)) -> Self {
        Value::Vector([x, y]).into()
    }
}
impl From<&str> for Expr {
    fn from(text: &str) -> Self {
        Value::Text(text.into()).into()
    }
}

macro_rules! operators {
    ($($trait:ident $method:ident),+) => {$(
        impl<T: Into<Expr>> $trait<T> for Expr {
            type Output = Expr;
            fn $method(self, other: T) -> Expr {
                Expr::apply(Operation::$trait, [self, other.into()])
            }
        }
        impl<T: Into<Expr>> $trait<T> for &Expr {
            type Output = Expr;
            fn $method(self, other: T) -> Expr {
                self.clone().$method(other)
            }
        }
        impl $trait<Expr> for f64 {
            type Output = Expr;
            fn $method(self, other: Expr) -> Expr {
                Expr::from(self).$method(other)
            }
        }
        impl $trait<&Expr> for f64 {
            type Output = Expr;
            fn $method(self, other: &Expr) -> Expr {
                Expr::from(self).$method(other)
            }
        }
    )+};
}
operators!(Add add, Sub sub, Mul mul, Div div);

impl Neg for Expr {
    type Output = Self;
    fn neg(self) -> Self {
        Self::apply(Operation::Neg, [self])
    }
}
impl Neg for &Expr {
    type Output = Expr;
    fn neg(self) -> Expr {
        -self.clone()
    }
}
