//! [`Value`]s, their [`Type`]s, and what can be wrong with an expression.
use std::fmt;
use std::sync::Arc;

use crate::TemplateError;

/// The type of an expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    /// An `f64`.
    Number,
    /// True or false.
    Bool,
    /// Two numbers, such as a point.
    Vector,
    /// Red, green, blue and alpha.
    Color,
    /// A string.
    Text,
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Number => "number",
            Self::Bool => "bool",
            Self::Vector => "point",
            Self::Color => "colour",
            Self::Text => "text",
        })
    }
}

/// A value an expression reads or works out.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A number.
    Number(f64),
    /// True or false.
    Bool(bool),
    /// Two numbers, x then y.
    Vector([f64; 2]),
    /// Red, green, blue and alpha, each from 0 to 1, with the colour not
    /// multiplied by alpha.
    Color([f32; 4]),
    /// A string.
    Text(Arc<str>),
}

impl Value {
    /// The value's type.
    #[must_use]
    pub fn value_type(&self) -> Type {
        match self {
            Self::Number(_) => Type::Number,
            Self::Bool(_) => Type::Bool,
            Self::Vector(_) => Type::Vector,
            Self::Color(_) => Type::Color,
            Self::Text(_) => Type::Text,
        }
    }
}

/// Why an expression has no value, found when it is built.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExprError {
    /// An operation was given types it doesn't take.
    Operands {
        /// The operation's name, such as `add`.
        operation: &'static str,
        /// The types it was given.
        found: Vec<Type>,
    },
    /// A [`format`](crate::format()) template that can't be used.
    Template(TemplateError),
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Operands { operation, found } => {
                write!(f, "`{operation}` doesn't take (")?;
                for (index, found) in found.iter().enumerate() {
                    let comma = if index > 0 { ", " } else { "" };
                    write!(f, "{comma}{found}")?;
                }
                f.write_str(")")
            }
            Self::Template(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ExprError {}
