//! Rhai's errors, in words for the script's author.
use std::sync::{Arc, Mutex};

use rhai::{EvalAltResult, ParseError, Position};
use scenery_script::{Error, ScriptError, Unrecorded};

use crate::convert::{Animated, EXPRESSION};

/// What is wrong, and where.
#[derive(Clone, Debug)]
pub(crate) struct Mistake {
    position: Position,
    message: String,
    /// Whether it is a value that would have been frozen.
    unrecorded: bool,
}

/// Mistakes made where Rhai can't return an error, such as `to_string`.
#[derive(Debug, Default)]
pub(crate) struct Log(Mutex<Option<Mistake>>);

impl Log {
    /// Keep the mistake if it is the first.
    pub(crate) fn record(
        &self,
        what: Unrecorded,
        position: Position,
    ) {
        self.0
            .lock()
            .expect("no one panics while recording")
            .get_or_insert_with(|| Mistake::from(what).at(position));
    }
    /// The first mistake recorded.
    pub(crate) fn first(&self) -> Option<Mistake> {
        self.0
            .lock()
            .expect("no one panics while recording")
            .clone()
    }
}

/// A comparison that changes while the scene plays and has yet to be used.
///
/// Rhai takes any answer to `==` or a list function's closure that isn't a
/// bool for `false`, so dropping one unused is the only sign that this
/// happened.
#[derive(Debug)]
pub(crate) struct Pending {
    pub(crate) log: Arc<Log>,
    pub(crate) position: Position,
    pub(crate) used: std::sync::atomic::AtomicBool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !*self.used.get_mut() {
            self.log
                .record(Unrecorded::UnusedComparison, self.position);
        }
    }
}

impl From<Unrecorded> for Mistake {
    fn from(what: Unrecorded) -> Self {
        Self {
            unrecorded: true,
            ..Self::new(what.to_string())
        }
    }
}

impl Mistake {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            position: Position::NONE,
            message: message.into(),
            unrecorded: false,
        }
    }
    /// Give it a position, unless it has a closer one.
    fn at(mut self, position: Position) -> Self {
        if self.position.is_none() {
            self.position = position;
        }
        self
    }
    pub(crate) fn is_unrecorded(&self) -> bool {
        self.unrecorded
    }

    pub(crate) fn in_file(self, file: &str) -> ScriptError {
        ScriptError {
            file: file.to_owned(),
            position: self.position.line().map(|line| {
                (line, self.position.position().unwrap_or(1))
            }),
            message: self.message,
        }
    }

    /// The mistake that stopped the script from being read.
    pub(crate) fn parsing(error: &ParseError) -> Self {
        let message = error.err_type().to_string();
        let message = if message.starts_with("'switch'") {
            "`switch` can't be used: use if, or select(condition, a, b) \
             for a value that changes while the scene plays"
                .to_owned()
        } else {
            message
        };
        Self::new(message).at(error.position())
    }

    /// The mistake that stopped the script while it ran.
    pub(crate) fn running(error: &EvalAltResult) -> Self {
        use EvalAltResult as E;
        let mistake = match error {
            // The innermost position is the mistake's own.
            E::ErrorInFunctionCall(_, _, inner, _) => {
                Self::running(inner)
            }
            E::ErrorRuntime(value, _) => {
                if let Some(mistake) = value.read_lock::<Self>() {
                    return mistake.clone().at(error.position());
                }
                match value.read_lock::<Error>().as_deref() {
                    Some(Error::Language(inner)) => {
                        inner.downcast_ref().map_or_else(
                            || Self::new(inner.to_string()),
                            Self::running,
                        )
                    }
                    Some(Error::Unrecorded(what)) => {
                        Self::from(*what)
                    }
                    Some(error) => Self::new(error.to_string()),
                    None => Self::new(message(error)),
                }
            }
            E::ErrorMismatchDataType(expected, found, _)
                if is_animated(found) =>
            {
                Self::from(match expected.as_str() {
                    "bool" => Unrecorded::Condition,
                    "i64" => Unrecorded::Index,
                    _ => Unrecorded::Operation,
                })
            }
            E::ErrorIndexingType(on, _)
                if on.contains(EXPRESSION) =>
            {
                Self::from(Unrecorded::Operation)
            }
            E::ErrorDotExpr(message, _)
                if message.starts_with("No writable property") =>
            {
                Self::new(
                    "a property can't be assigned: set it before \
                     `scene.add(..)`, or animate it, as \
                     dot.radius.to(5)",
                )
            }
            E::ErrorDotExpr(message, _)
                if message.contains(EXPRESSION) =>
            {
                Self::new(
                    "a value that changes while the scene plays has no \
                     properties: for part of a position, use \
                     dot.position_x or dot.position_y",
                )
            }
            E::ErrorFor(_) => Self::new(
                "`for` needs a list or a range, such as 0..10, that \
                 doesn't change while the scene plays",
            ),
            E::ErrorFunctionNotFound(signature, _) => {
                not_found(signature)
                    .unwrap_or_else(|| Self::new(message(error)))
            }
            E::ErrorTooManyOperations(_) | E::ErrorTerminated(..) => {
                Self::new(
                    "the script was stopped for running too long: it may \
                 have a loop that never ends",
                )
            }
            _ => Self::new(message(error)),
        };
        mistake.at(error.position())
    }
}

/// A call Rhai found no function for, such as `sqrt (expression)`.
fn not_found(signature: &str) -> Option<Mistake> {
    let (name, types) = signature.split_once(" (")?;
    let types = types.trim_end_matches(')');
    if let Some(function) = scenery_script::function(name) {
        // Its parameters take any type, so only the count can be wrong.
        let error = Error::Count {
            function: function.name(),
            expected: function.parameters().len(),
            found: types
                .split(", ")
                .filter(|t| !t.is_empty())
                .count(),
        };
        return Some(Mistake::new(error.to_string()));
    }
    types.split(", ").any(|name| name == EXPRESSION).then(|| {
        let what = match name {
            "!" => Unrecorded::Condition,
            ".." | "..=" | "range" => Unrecorded::Loop,
            _ => Unrecorded::Operation,
        };
        let mut mistake = Mistake::from(what);
        // Rhai's own, or misspelled: it doesn't say which.
        if what == Unrecorded::Operation
            && name.starts_with(char::is_alphabetic)
        {
            mistake.message = format!(
                "`{name}` isn't a scene function, and {what}"
            );
        }
        mistake
    })
}

/// Whether `name` is [`Animated`]'s; some errors have its name in Rust.
fn is_animated(name: &str) -> bool {
    name == EXPRESSION || name == std::any::type_name::<Animated>()
}

/// Rhai's own message, without the position it ends with.
fn message(error: &EvalAltResult) -> String {
    let message = error.to_string();
    let position = format!(" ({})", error.position());
    match message.strip_suffix(&position) {
        Some(message) => message.to_owned(),
        None => message,
    }
}
