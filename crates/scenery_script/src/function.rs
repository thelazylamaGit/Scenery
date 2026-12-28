//! [`Function`]: one entry of the scripting API.
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use motiongfx::prelude::EaseFn;
use scenery_expr::{Expr, Type as ExprType};

use crate::{
    Animation, Callback, Error, Language, Object, Script, Value,
};

/// What a parameter takes, or a function gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Type {
    /// Nothing; only a result.
    Nothing,
    /// A fixed number.
    Number,
    /// A list of fixed numbers.
    Numbers,
    /// A fixed text.
    Text,
    /// A value of this type, fixed or following signals.
    Input(ExprType),
    /// A value of any type an expression can have.
    Any,
    /// A number, or a list of them, fixed or following signals.
    Inputs,
    /// Either side of `add`, which has two uses.
    Addend,
    /// An object.
    Object,
    /// An animation.
    Animation,
    /// A list of animations.
    Animations,
    /// A duration.
    Duration,
    /// An ease.
    Ease,
    /// A function written in the script.
    Callback,
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nothing => "nothing",
            Self::Number => "a number",
            Self::Numbers => "a list of numbers",
            Self::Text => "a text",
            Self::Input(ExprType::Number) => {
                "a number or an expression of one"
            }
            Self::Input(ExprType::Bool) => {
                "true, false or a comparison"
            }
            Self::Input(ExprType::Vector) => "a point, as [x, y]",
            Self::Input(ExprType::Color) => {
                "a colour, as rgb(225, 50, 56)"
            }
            Self::Input(ExprType::Text) => "a text or fmt(..)",
            Self::Any => "a number, bool, text, point or colour",
            Self::Inputs => "a number or a list of numbers",
            Self::Addend => {
                "the scene, an object, a number or a point"
            }
            Self::Object => "an object",
            Self::Animation => "an animation",
            Self::Animations => "a list of animations",
            Self::Duration => "a duration, as s(2) or ms(100)",
            Self::Ease => "an ease, as ease::cubic::ease_in_out",
            Self::Callback => "a function",
        })
    }
}

/// One parameter of a [`Function`].
#[derive(Clone, Copy, Debug)]
pub struct Parameter {
    name: &'static str,
    takes: Type,
}

impl Parameter {
    /// Its name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }
    /// What it takes.
    #[must_use]
    pub fn takes(&self) -> Type {
        self.takes
    }
}

type Run = fn(&Cx<'_>, &mut Args<'_>) -> Result<Value, Error>;

/// One function of the scripting API, as every language registers it. A
/// language with methods also offers it as a method of its first argument.
pub struct Function {
    name: &'static str,
    doc: &'static str,
    parameters: Vec<Parameter>,
    returns: Type,
    run: Run,
}

impl fmt::Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Function")
            .field("name", &self.name)
            .field("parameters", &self.parameters)
            .field("returns", &self.returns)
            .finish_non_exhaustive()
    }
}

impl Function {
    pub(crate) fn new(
        name: &'static str,
        doc: &'static str,
        parameters: &[(&'static str, Type)],
        returns: Type,
        run: Run,
    ) -> Self {
        Self {
            name,
            doc,
            parameters: parameters
                .iter()
                .map(|&(name, takes)| Parameter { name, takes })
                .collect(),
            returns,
            run,
        }
    }
    /// The name scripts call it by.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }
    /// What it does, in a sentence or two.
    #[must_use]
    pub fn doc(&self) -> &'static str {
        self.doc
    }
    /// Its parameters, in order.
    #[must_use]
    pub fn parameters(&self) -> &[Parameter] {
        &self.parameters
    }
    /// What it gives.
    #[must_use]
    pub fn returns(&self) -> Type {
        self.returns
    }

    pub(crate) fn run(
        &self,
        cx: &Cx<'_>,
        arguments: Vec<Value>,
    ) -> Result<Value, Error> {
        if arguments.len() != self.parameters.len() {
            return Err(Error::Count {
                function: self.name,
                expected: self.parameters.len(),
                found: arguments.len(),
            });
        }
        let mut args = Args {
            function: self,
            next: 0,
            values: arguments.into_iter(),
        };
        (self.run)(cx, &mut args)
    }
}

/// What a function can use besides its arguments.
pub(crate) struct Cx<'a> {
    pub(crate) script: &'a Script,
    pub(crate) language: &'a dyn Language,
}

/// A call's arguments, taken in order. Each method checks the next one
/// against its declared parameter.
pub(crate) struct Args<'a> {
    function: &'a Function,
    next: usize,
    values: std::vec::IntoIter<Value>,
}

impl Args<'_> {
    fn take(&mut self) -> Value {
        self.next += 1;
        // `run` checked the count.
        self.values.next().unwrap_or(Value::Nothing)
    }

    /// The argument just taken isn't what its parameter takes.
    fn refuse<T>(&self, value: &Value) -> Result<T, Error> {
        let function = self.function.name;
        let Parameter { name, takes } =
            self.function.parameters[self.next - 1];
        // Say that it must be fixed only where a fixed one would do.
        if let Value::Expr(expr) = value
            && matches!(
                takes,
                Type::Number | Type::Numbers | Type::Text
            )
            && Value::fixed(expr).is_none()
        {
            return Err(Error::Follows {
                function,
                parameter: name,
            });
        }
        Err(Error::Argument {
            function,
            parameter: name,
            expected: takes,
            found: match value {
                Value::Expr(expr) => match expr.value_type() {
                    Ok(ExprType::Number) => "a number",
                    Ok(ExprType::Bool) => "a comparison",
                    Ok(ExprType::Vector) => "a point",
                    Ok(ExprType::Color) => "a colour",
                    Ok(ExprType::Text) => "a text",
                    Err(_) => "an invalid expression",
                },
                other => other.kind(),
            },
        })
    }

    /// An error saying what the function takes instead.
    pub(crate) fn needs<T>(
        &self,
        needs: &'static str,
    ) -> Result<T, Error> {
        Err(Error::Value {
            function: self.function.name,
            needs,
        })
    }

    pub(crate) fn number(&mut self) -> Result<f64, Error> {
        match self.take() {
            Value::Number(number) if number.is_finite() => Ok(number),
            Value::Number(_) => self.needs("a finite number"),
            other => self.refuse(&other),
        }
    }

    pub(crate) fn numbers(&mut self) -> Result<Vec<f64>, Error> {
        let values = match self.take() {
            Value::List(values) => values,
            other => return self.refuse(&other),
        };
        values
            .iter()
            .map(|value| match value {
                Value::Number(number) => Ok(*number),
                other => self.refuse(other),
            })
            .collect()
    }

    pub(crate) fn text(&mut self) -> Result<Arc<str>, Error> {
        match self.take() {
            Value::Text(text) => Ok(text),
            other => self.refuse(&other),
        }
    }

    /// A value of the parameter's own type, as an expression.
    pub(crate) fn input(&mut self) -> Result<Expr, Error> {
        let value = self.take();
        let takes = self.function.parameters[self.next - 1].takes;
        match value.to_expr() {
            Some(expr)
                if expr.value_type().map(Type::Input)
                    == Ok(takes) =>
            {
                self.finite(expr)
            }
            _ => self.refuse(&value),
        }
    }

    /// Refuse a fixed number that nothing can be drawn with.
    fn finite(&self, expr: Expr) -> Result<Expr, Error> {
        use scenery_expr::Value as Fixed;
        let finite = match Value::fixed(&expr) {
            Some(Fixed::Number(number)) => number.is_finite(),
            Some(Fixed::Vector([x, y])) => {
                x.is_finite() && y.is_finite()
            }
            _ => true,
        };
        if finite {
            Ok(expr)
        } else {
            self.needs("finite numbers")
        }
    }

    /// A value of any type an expression can have, as it was passed.
    pub(crate) fn any(&mut self) -> Result<Value, Error> {
        let value = self.take();
        if value.to_expr().is_some() {
            Ok(value)
        } else {
            self.refuse(&value)
        }
    }

    /// The scene, an object, or a value of any type.
    pub(crate) fn addend(&mut self) -> Result<Value, Error> {
        let value = self.take();
        if matches!(value, Value::Object(_))
            || value.to_expr().is_some()
        {
            Ok(value)
        } else {
            self.refuse(&value)
        }
    }

    /// One number, or a list of them.
    pub(crate) fn inputs(&mut self) -> Result<Vec<Value>, Error> {
        let values = match self.take() {
            Value::List(values) => values,
            value => vec![value],
        };
        for value in &values {
            if !matches!(value, Value::Number(_) | Value::Expr(_)) {
                return self.refuse(value);
            }
        }
        Ok(values)
    }

    pub(crate) fn object(&mut self) -> Result<Object, Error> {
        match self.take() {
            Value::Object(object) => Ok(object),
            other => self.refuse(&other),
        }
    }

    pub(crate) fn animation(&mut self) -> Result<Animation, Error> {
        match self.take() {
            Value::Animation(animation) => Ok(animation),
            other => self.refuse(&other),
        }
    }

    pub(crate) fn animations(
        &mut self,
    ) -> Result<Vec<Animation>, Error> {
        let values = match self.take() {
            Value::List(values) => values,
            other => return self.refuse(&other),
        };
        values
            .into_iter()
            .map(|value| match value {
                Value::Animation(animation) => Ok(animation),
                other => self.refuse(&other),
            })
            .collect()
    }

    pub(crate) fn duration(&mut self) -> Result<Duration, Error> {
        match self.take() {
            Value::Duration(duration) => Ok(duration),
            other => self.refuse(&other),
        }
    }

    pub(crate) fn ease(&mut self) -> Result<EaseFn, Error> {
        match self.take() {
            Value::Ease(ease) => Ok(ease),
            other => self.refuse(&other),
        }
    }

    pub(crate) fn callback(&mut self) -> Result<Callback, Error> {
        match self.take() {
            Value::Callback(callback) => Ok(callback),
            other => self.refuse(&other),
        }
    }
}
