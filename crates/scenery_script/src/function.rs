//! [`Function`]: one entry of the scripting API.
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use motiongfx::prelude::EaseFn;
use scenery_expr::{Expr, Type as ExprType};
use scenery_motiongfx::Spring;

use crate::{
    Animation, Callback, Error, Language, Object, ObjectType, Script,
    Value, Warning,
};

/// What a parameter takes, or a function gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Type {
    /// Nothing; only a result.
    Nothing,
    /// A value of this type that doesn't follow signals.
    Fixed(ExprType),
    /// A list of fixed numbers.
    Numbers,
    /// A value of this type, fixed or following signals.
    Expr(ExprType),
    /// A signal of this type, which `to` can animate. It can be used
    /// wherever [`Expr`](Self::Expr) is taken.
    Signal(ExprType),
    /// A property of this type of an object in the scene, or a part of one,
    /// which `to` can animate. It can be used wherever
    /// [`Expr`](Self::Expr) is taken.
    Property(ExprType),
    /// A value of any type an expression can have.
    Any,
    /// A number, or a list of them, fixed or following signals.
    Exprs,
    /// Either side of `add`, which has two uses.
    Addend,
    /// An object, or a value with parts.
    ObjectOrPoint,
    /// An object of this type.
    Object(ObjectType),
    /// An object of any of these types.
    OneOf(&'static [ObjectType]),
    /// A list of objects.
    Objects,
    /// An animation.
    Animation,
    /// A list of animations.
    Animations,
    /// A duration.
    Duration,
    /// An ease.
    Ease,
    /// A spring.
    Spring,
    /// A function written in the script.
    Callback,
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nothing => "nothing",
            Self::Fixed(ExprType::Number) => "a number",
            Self::Fixed(ExprType::Bool) => "true or false",
            Self::Fixed(ExprType::Vector) => "a fixed point",
            Self::Fixed(ExprType::Color) => "a fixed colour",
            Self::Fixed(ExprType::Text) => "a text",
            Self::Numbers => "a list of numbers",
            Self::Expr(ExprType::Number) => {
                "a number or an expression of one"
            }
            Self::Expr(ExprType::Bool) => {
                "true, false or a comparison"
            }
            Self::Expr(ExprType::Vector) => "a point, as [x, y]",
            Self::Expr(ExprType::Color) => {
                "a colour, as rgb(225, 50, 56)"
            }
            Self::Expr(ExprType::Text) => "a text or fmt(..)",
            Self::Signal(_) => "a signal",
            Self::Property(_) => {
                "a property of an object in the scene"
            }
            Self::Any => "a number, bool, text, point or colour",
            Self::Exprs => "a number or a list of numbers",
            Self::Addend => {
                "the scene, an object, a number or a point"
            }
            Self::ObjectOrPoint => "an object or a point",
            Self::Object(ObjectType::Scene) => {
                "the scene, as scene() gives"
            }
            Self::Object(ObjectType::TextStyle) => {
                "a style, as text_style() gives"
            }
            Self::Object(ObjectType::Tip) => {
                "a tip, as rounded_triangle(..) gives"
            }
            Self::Object(object) => object.kind(),
            Self::OneOf(_) => "an object",
            Self::Objects => "a list of objects",
            Self::Animation => "an animation",
            Self::Animations => "a list of animations",
            Self::Duration => "a duration, as s(2) or ms(100)",
            Self::Ease => "an ease, as ease::cubic::ease_in_out",
            Self::Spring => {
                "a spring, as Spring::timed(ms(500)) or presets::SNAPPY"
            }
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

/// One way to call a [`Function`].
#[derive(Clone, Debug)]
pub struct Signature {
    parameters: Vec<Parameter>,
    returns: Type,
}

impl Signature {
    fn new(
        parameters: &[(&'static str, Type)],
        returns: Type,
    ) -> Self {
        Self {
            parameters: parameters
                .iter()
                .map(|&(name, takes)| Parameter { name, takes })
                .collect(),
            returns,
        }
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
}

type Run = fn(&Cx<'_>, &mut Args<'_>) -> Result<Value, Error>;

/// One function of the scripting API, as every language registers it. A
/// language with methods also offers it as a method of its first argument,
/// unless it is in a [`module`](Self::module).
pub struct Function {
    module: Option<&'static str>,
    name: &'static str,
    doc: &'static str,
    signature: Signature,
    /// Each way to call it, if `signature` covers several.
    uses: Vec<Signature>,
    run: Run,
}

impl fmt::Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Function")
            .field("name", &self.name)
            .field("signature", &self.signature)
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
            module: None,
            name,
            doc,
            signature: Signature::new(parameters, returns),
            uses: Vec::new(),
            run,
        }
    }
    /// Put it in a module.
    pub(crate) fn within(mut self, module: &'static str) -> Self {
        self.module = Some(module);
        self
    }
    /// Describe one of several ways to call it.
    pub(crate) fn used_as(
        mut self,
        parameters: &[(&'static str, Type)],
        returns: Type,
    ) -> Self {
        self.uses.push(Signature::new(parameters, returns));
        self
    }
    /// Describe a way to call it for each of `types`.
    pub(crate) fn used_with<T, P>(
        self,
        types: impl IntoIterator<Item = T>,
        signature: impl Fn(T) -> (P, Type),
    ) -> Self
    where
        P: AsRef<[(&'static str, Type)]>,
    {
        types.into_iter().fold(self, |function, each| {
            let (parameters, returns) = signature(each);
            function.used_as(parameters.as_ref(), returns)
        })
    }
    /// The module it is in, as `Spring` in `Spring::timed(..)`.
    #[must_use]
    pub fn module(&self) -> Option<&'static str> {
        self.module
    }
    /// The name scripts call it by, which no other function has.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }
    /// What it does, in a sentence or two.
    #[must_use]
    pub fn doc(&self) -> &'static str {
        self.doc
    }
    /// Its parameters, in order. One that takes several types gives an error
    /// for a call that isn't among the [`signatures`](Self::signatures).
    #[must_use]
    pub fn parameters(&self) -> &[Parameter] {
        &self.signature.parameters
    }
    /// Every way to call it, for an editor to describe. A language calls it
    /// the same way for all of them.
    #[must_use]
    pub fn signatures(&self) -> &[Signature] {
        if self.uses.is_empty() {
            std::slice::from_ref(&self.signature)
        } else {
            &self.uses
        }
    }

    pub(crate) fn run(
        &self,
        cx: &Cx<'_>,
        arguments: Vec<Value>,
    ) -> Result<Value, Error> {
        let expected = self.parameters().len();
        if arguments.len() != expected {
            return Err(Error::Count {
                function: self.name,
                expected,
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

impl Cx<'_> {
    /// Warn about this call unless what it did was `used`.
    pub(crate) fn check(&self, warning: Warning, used: bool) {
        if used {
            self.language.fine(warning);
        } else {
            self.language.warn(warning);
        }
    }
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
            self.function.parameters()[self.next - 1];
        // Say that it must be fixed only where a fixed one would do.
        if let Value::Expr(expr) = value
            && matches!(takes, Type::Fixed(_) | Type::Numbers)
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
            found: value.kind(),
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
    pub(crate) fn expr(&mut self) -> Result<Expr, Error> {
        let value = self.take();
        let takes = self.function.parameters()[self.next - 1].takes;
        match value.to_expr() {
            Some(expr)
                if expr.value_type().map(Type::Expr) == Ok(takes) =>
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

    /// Whatever was passed, for a function that checks it itself.
    pub(crate) fn unchecked(&mut self) -> Value {
        self.take()
    }

    /// The scene, an object, or a value of any type, even where only some
    /// will do.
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
    pub(crate) fn exprs(&mut self) -> Result<Vec<Value>, Error> {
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

    /// An object of a type the parameter takes.
    pub(crate) fn object(&mut self) -> Result<Object, Error> {
        let value = self.take();
        let Value::Object(object) = value else {
            return self.refuse(&value);
        };
        let found = object.object_type();
        match self.function.parameters()[self.next - 1].takes {
            Type::Object(takes) if takes == found => Ok(object),
            Type::OneOf(types) if types.contains(&found) => {
                Ok(object)
            }
            // Only the object a property is set on can be of many types.
            Type::OneOf(_) => Err(Error::Property {
                object: found.kind(),
                property: self.function.name.into(),
            }),
            _ => self.refuse(&Value::Object(object)),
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

    pub(crate) fn spring(&mut self) -> Result<Spring, Error> {
        match self.take() {
            Value::Spring(spring) => Ok(spring),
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
