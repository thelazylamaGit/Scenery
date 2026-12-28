//! Calculations as data: typed expressions over named inputs, for scripts,
//! editors and Rust.
//!
//! An [`Expr`] is an immutable value, built with operators and functions
//! such as [`select`] and [`format`](format()). [`Program::compile`] turns
//! one into flat instructions that work out its value from its inputs'.
//!
//! ```
//! use scenery_expr::{Expr, Input, InputId, Program, Type, Value};
//!
//! let radius = Expr::from(Input::new(InputId(0), Type::Number));
//! let program = Program::compile(&(&radius * &radius * 3.0))?;
//! let area = program.evaluate(|_| Some(Value::Number(2.0)));
//! assert_eq!(area, Some(Value::Number(12.0)));
//! # Ok::<(), scenery_expr::ExprError>(())
//! ```
#![warn(missing_docs)]

mod expr;
mod operation;
mod program;
mod template;
mod value;

pub use expr::{Expr, Input, InputId, format, lerp, select, vector};
pub use program::Program;
pub use template::TemplateError;
pub use value::{ExprError, Type, Value};
