//! Values, as Rhai holds them and as the API takes them.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rhai::{Array, Dynamic, FnPtr, ImmutableString, Position};
use scenery_expr::{Expr, Program, Type};
use scenery_script::{Callback, Value};

use crate::error::{Log, Pending};

/// The name of [`Animated`] in Rhai, and so in its errors.
pub(crate) const EXPRESSION: &str = "expression";

/// A value that changes while the scene plays. It has a type of its own so
/// that operators can be registered for it, and Rhai's can't be used on it.
#[derive(Clone, Debug)]
pub(crate) struct Animated {
    expr: Expr,
    /// Set on the answer to a comparison.
    pending: Option<Arc<Pending>>,
}

/// Any other value of the API that Rhai has no type for.
#[derive(Clone, Debug)]
pub(crate) struct Opaque(pub(crate) Value);

/// What the API takes for `value`, or `None` if it takes nothing like it,
/// as for a map.
pub(crate) fn to_value(value: &Dynamic) -> Option<Value> {
    // A variable a closure captured is shared.
    let value = value.flatten_clone();
    if let Some(animated) = value.read_lock::<Animated>() {
        if let Some(pending) = &animated.pending {
            pending.used.store(true, Ordering::Relaxed);
        }
        return Some(Value::Expr(animated.expr.clone()));
    }
    if let Some(Opaque(value)) = value.read_lock().as_deref() {
        return Some(value.clone());
    }
    Some(if value.is_unit() {
        Value::Nothing
    } else if let Ok(number) = value.as_float() {
        Value::Number(number)
    } else if let Ok(number) = value.as_int() {
        Value::Number(number as f64)
    } else if let Ok(value) = value.as_bool() {
        Value::Bool(value)
    } else if let Ok(character) = value.as_char() {
        Value::Text(character.to_string().into())
    } else if let Ok(text) = value.as_immutable_string_ref() {
        Value::Text(text.as_str().into())
    } else if let Ok(list) = value.as_array_ref() {
        Value::List(list.iter().map(to_value).collect::<Option<_>>()?)
    } else {
        Value::Callback(Callback::new(value.try_cast::<FnPtr>()?))
    })
}

/// What Rhai holds for `value`, which the call at `position` gave.
pub(crate) fn to_dynamic(
    value: Value,
    log: &Arc<Log>,
    position: Position,
) -> Dynamic {
    match value {
        Value::Nothing => Dynamic::UNIT,
        Value::Number(number) => number.into(),
        Value::Bool(value) => value.into(),
        Value::Text(text) => ImmutableString::from(&*text).into(),
        Value::List(values) => values
            .into_iter()
            .map(|value| to_dynamic(value, log, position))
            .collect::<Array>()
            .into(),
        Value::Expr(expr) if !is_fixed_color(&expr) => {
            let is_bool = expr.value_type() == Ok(Type::Bool);
            // A signal isn't an answer waiting to be used.
            let pending = is_bool && expr.as_input().is_none();
            let pending = pending.then(|| {
                Arc::new(Pending {
                    log: Arc::clone(log),
                    position,
                    used: AtomicBool::new(false),
                })
            });
            Dynamic::from(Animated { expr, pending })
        }
        other => Dynamic::from(Opaque(other)),
    }
}

/// Colours are expressions even when nothing changes them.
fn is_fixed_color(expr: &Expr) -> bool {
    expr.value_type() == Ok(Type::Color)
        && Program::compile(expr)
            .is_ok_and(|program| program.inputs().len() == 0)
}
