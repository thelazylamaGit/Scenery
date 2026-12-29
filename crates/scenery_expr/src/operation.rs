//! [`Operation`]: what an expression can do, by name, and on which types.
use std::sync::Arc;

use crate::Type;
use crate::template::Template;

/// How two values are compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Comparison {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Operation {
    Add,
    Sub,
    Mul,
    Div,
    Neg,
    Sin,
    Cos,
    Vector,
    X,
    Y,
    Lerp,
    Select,
    Compare(Comparison),
    Format(Arc<Template>),
}

impl Operation {
    /// The name errors show, and a file can store.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Sub => "sub",
            Self::Mul => "mul",
            Self::Div => "div",
            Self::Neg => "neg",
            Self::Sin => "sin",
            Self::Cos => "cos",
            Self::Vector => "vector",
            Self::X => "x",
            Self::Y => "y",
            Self::Lerp => "lerp",
            Self::Select => "select",
            Self::Compare(Comparison::Less) => "lt",
            Self::Compare(Comparison::LessOrEqual) => "le",
            Self::Compare(Comparison::Greater) => "gt",
            Self::Compare(Comparison::GreaterOrEqual) => "ge",
            Self::Compare(Comparison::Equal) => "eq",
            Self::Compare(Comparison::NotEqual) => "ne",
            Self::Format(_) => "format",
        }
    }

    /// The type of the result for `operands`, or `None` if it doesn't take
    /// them.
    pub(crate) fn result(&self, operands: &[Type]) -> Option<Type> {
        use Type::{Bool, Color, Number, Text, Vector};
        Some(match (self, operands) {
            (Self::Add | Self::Sub, [Number, Number])
            | (Self::Mul | Self::Div, [Number, Number])
            | (Self::Neg | Self::Sin | Self::Cos, [Number])
            | (Self::X | Self::Y, [Vector]) => Number,
            (Self::Add | Self::Sub, [Vector, Vector])
            | (Self::Mul | Self::Div, [Vector, Number])
            | (Self::Mul, [Number, Vector])
            | (Self::Neg, [Vector])
            | (Self::Vector, [Number, Number]) => Vector,
            (Self::Lerp, &[a, b, Number])
                if a == b && matches!(a, Number | Vector | Color) =>
            {
                a
            }
            (Self::Select, &[Bool, a, b]) if a == b => a,
            (Self::Compare(_), [Number, Number])
            | (
                Self::Compare(
                    Comparison::Equal | Comparison::NotEqual,
                ),
                [Bool, Bool],
            ) => Bool,
            (Self::Format(_), numbers)
                if numbers.iter().all(|found| *found == Number) =>
            {
                Text
            }
            _ => return None,
        })
    }
}
