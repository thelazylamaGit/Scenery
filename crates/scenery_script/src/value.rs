//! [`Value`]: what crosses between a script and the API.
use std::any::Any;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use motiongfx::prelude::EaseFn;
use scenery_expr::{Expr, Program, Type, vector};
use scenery_motiongfx::Spring;

use crate::{Animation, Object};

/// Anything a script passes to a function or gets back.
#[derive(Clone)]
#[non_exhaustive]
pub enum Value {
    /// No value, as from a function that only does something.
    Nothing,
    /// A number, fixed while the script runs.
    Number(f64),
    /// True or false, fixed while the script runs.
    Bool(bool),
    /// Text, fixed while the script runs.
    Text(Arc<str>),
    /// A list, or a point as `[x, y]`.
    List(Vec<Value>),
    /// A colour, or a value that changes while the scene plays.
    Expr(Expr),
    /// Something to draw, a style, a tip or the scene.
    Object(Object),
    /// A change over time, or a group of them.
    Animation(Animation),
    /// A length of time.
    Duration(Duration),
    /// The curve a change follows.
    Ease(EaseFn),
    /// The spring a change follows instead of a curve.
    Spring(Spring),
    /// A function written in the script.
    Callback(Callback),
}

/// A function written in the script, which only its language can call; see
/// [`Language::call`](crate::Language::call).
#[derive(Clone)]
pub struct Callback(Arc<dyn Any + Send + Sync>);

impl Callback {
    /// Wrap a language's own function value.
    pub fn new(function: impl Any + Send + Sync) -> Self {
        Self(Arc::new(function))
    }
    /// The language's function value, if it is an `F`.
    #[must_use]
    pub fn get<F: Any>(&self) -> Option<&F> {
        self.0.downcast_ref()
    }
}

impl fmt::Debug for Callback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Callback").finish_non_exhaustive()
    }
}

/// Shows fixed values, and only the kind of the rest.
impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => number.fmt(f),
            Self::Bool(value) => value.fmt(f),
            Self::Text(text) => text.fmt(f),
            Self::List(values) => {
                write!(f, "a list of {}", values.len())
            }
            Self::Expr(expr) => expr.fmt(f),
            Self::Duration(duration) => duration.fmt(f),
            _ => f.write_str(self.kind()),
        }
    }
}

impl Value {
    /// What it is, for messages: "a number".
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Nothing => "nothing",
            Self::Number(_) => "a number",
            Self::Bool(_) => "true or false",
            Self::Text(_) => "a text",
            Self::List(_) => "a list",
            Self::Expr(expr) => match expr.value_type() {
                Ok(Type::Number) => "a number",
                Ok(Type::Bool) => "a comparison",
                Ok(Type::Vector) => "a point",
                Ok(Type::Color) => "a colour",
                Ok(Type::Text) => "a text",
                Err(_) => "an invalid expression",
            },
            Self::Object(object) => object.kind(),
            Self::Animation(_) => "an animation",
            Self::Duration(_) => "a duration",
            Self::Ease(_) => "an ease",
            Self::Spring(_) => "a spring",
            Self::Callback(_) => "a function",
        }
    }

    /// The value as an expression, or `None` if it can't be part of one. A
    /// list of two is a point.
    pub(crate) fn to_expr(&self) -> Option<Expr> {
        Some(match self {
            Self::Number(number) => Expr::from(*number),
            Self::Bool(value) => Expr::from(*value),
            Self::Text(text) => {
                scenery_expr::Value::Text(text.clone()).into()
            }
            Self::Expr(expr) => expr.clone(),
            Self::List(values) => {
                let [x, y] = &values[..] else { return None };
                let number = |value: &Self| match value {
                    Self::Number(_) | Self::Expr(_) => {
                        value.to_expr()
                    }
                    _ => None,
                };
                let point = vector(number(x)?, number(y)?);
                point.value_type().is_ok().then_some(point)?
            }
            _ => return None,
        })
    }

    /// The fixed value `expr` has, or `None` if it follows a signal.
    pub(crate) fn fixed(expr: &Expr) -> Option<scenery_expr::Value> {
        // Checked first, as compiling a long calculation takes time.
        if !expr.is_constant() {
            return None;
        }
        Program::compile(expr).ok()?.evaluate(|_| None)
    }
}

/// Numbers, bools, texts and points become the language's own values, so a
/// script can go on calculating with them.
impl From<scenery_expr::Value> for Value {
    fn from(value: scenery_expr::Value) -> Self {
        use scenery_expr::Value as Fixed;
        match value {
            Fixed::Number(number) => Self::Number(number),
            Fixed::Bool(value) => Self::Bool(value),
            Fixed::Text(text) => Self::Text(text),
            Fixed::Vector(point) => {
                Self::List(point.map(Self::Number).into())
            }
            color @ Fixed::Color(_) => Self::Expr(color.into()),
        }
    }
}
