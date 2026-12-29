//! What a script did wrong, in words for its author.
use std::fmt;
use std::sync::Arc;

use scenery_expr::ExprError;
use scenery_motiongfx::{
    AnimationErrorKind, BindingError, CompileError, TimingError,
};

use crate::Type;

/// Why a call failed.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Error {
    /// The wrong number of arguments.
    Count {
        /// The function's name.
        function: &'static str,
        /// How many it takes.
        expected: usize,
        /// How many it was given.
        found: usize,
    },
    /// An argument of the wrong kind.
    Argument {
        /// The function's name.
        function: &'static str,
        /// The parameter's name.
        parameter: &'static str,
        /// What it takes.
        expected: Type,
        /// What it was given, such as "a list".
        found: &'static str,
    },
    /// An argument that follows a signal, where only a fixed one will do.
    Follows {
        /// The function's name.
        function: &'static str,
        /// The parameter's name.
        parameter: &'static str,
    },
    /// An argument of the right kind that can't be used.
    Value {
        /// The function's name.
        function: &'static str,
        /// What it takes instead.
        needs: &'static str,
    },
    /// An operation on values it doesn't take, or a bad template.
    Expression(ExprError),
    /// A calculation that can't be kept as an expression.
    Unrecorded(Unrecorded),
    /// `to` on something other than a signal or a property.
    NotAnimatable,
    /// A property the object doesn't have.
    Property {
        /// What it was set on or read from, such as "a circle".
        object: &'static str,
        /// The property's name.
        property: Arc<str>,
    },
    /// A property read from an object that isn't in the scene.
    NotAdded {
        /// What it was read from, such as "a circle".
        object: &'static str,
        /// The property's name.
        property: Arc<str>,
    },
    /// An object in the scene that was set or added again.
    AlreadyAdded(&'static str),
    /// An object that can't be added to a scene, such as a style.
    NotDrawn(&'static str),
    /// Timing the animation doesn't take.
    Timing(TimingError),
    /// A spring on a group, which only the changes inside can have.
    GroupSpring,
    /// A spring on a change that happens all at once.
    DiscreteSpring,
    /// Animations nested or repeated past what a scene can hold.
    TooManyAnimations,
    /// A calculation too long to work out on every frame.
    TooDeep,
    /// `scene()` was called again.
    SecondScene,
    /// The scene was used after it was compiled.
    AlreadyCompiled,
    /// The script ended without compiling its scene.
    NotCompiled,
    /// The scene couldn't be compiled.
    Compile(CompileError),
    /// An error of the script's language, from inside a callback.
    Language(Arc<dyn std::error::Error + Send + Sync>),
}

/// Something a script did with a value that changes while the scene plays
/// that only works on a fixed one. The script runs once, so doing it anyway
/// would freeze the value.
///
/// A language finds these its own way; the messages are here so that every
/// language names the same replacements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unrecorded {
    /// Used as an `if`, `&&` or `||` condition, or negated.
    Condition,
    /// Compared, but the answer went nowhere, as inside `filter`.
    UnusedComparison,
    /// Used as the length of a loop, or looped over.
    Loop,
    /// Used as an index.
    Index,
    /// Turned into, or joined to, text.
    Text,
    /// Given to a function of the language itself.
    Operation,
}

impl fmt::Display for Unrecorded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Condition => {
                "this condition changes while the scene plays, but the \
                 script runs once: use select(condition, a, b) in \
                 place of an if, and(a, b), or(a, b), and \
                 select(condition, false, true) for its opposite"
            }
            Self::UnusedComparison => {
                "this comparison changes while the scene plays, and its \
                 answer isn't used: a list function, `in` or a \
                 statement can't wait for it. Use select(condition, a, \
                 b) to choose between two values"
            }
            Self::Loop => {
                "a loop can't depend on a value that changes while the \
                 scene plays: loop over a fixed range and use \
                 select(condition, a, b) inside it"
            }
            Self::Index => {
                "an index can't change while the scene plays: use \
                 select(condition, a, b) to choose between values"
            }
            Self::Text => {
                "a value that changes while the scene plays can't be \
                 turned into text, which would never change: use \
                 fmt(\"r = {:.2}\", r)"
            }
            Self::Operation => {
                "this can't be done to a value that changes while the \
                 scene plays: use + - * /, comparisons, select, and, \
                 or, lerp, sin, cos or fmt"
            }
        })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Count {
                function,
                expected,
                found,
            } => {
                let s = if *expected == 1 { "" } else { "s" };
                write!(
                    f,
                    "`{function}` takes {expected} argument{s}, but was \
                     given {found}"
                )
            }
            Self::Argument {
                function,
                parameter,
                expected,
                found,
            } => write!(
                f,
                "`{parameter}` of `{function}` takes {expected}, not \
                 {found}"
            ),
            Self::Follows {
                function,
                parameter,
            } => write!(
                f,
                "`{parameter}` of `{function}` must be fixed: it can't \
                 follow a value that changes while the scene plays"
            ),
            Self::Value { function, needs } => {
                write!(f, "`{function}` needs {needs}")
            }
            Self::Expression(error) => fmt::Display::fmt(error, f),
            Self::Unrecorded(error) => fmt::Display::fmt(error, f),
            Self::NotAnimatable => f.write_str(
                "only a signal, or a property of an object in the \
                 scene, can be animated; what is calculated from one \
                 follows it by itself",
            ),
            Self::Property { object, property } => {
                write!(f, "{object} has no `{property}`")
            }
            Self::NotAdded { object, property } => write!(
                f,
                "{object} has properties to animate or follow, such as \
                 `{property}`, only once it is in the scene: add it first \
                 with `scene.add(..)`"
            ),
            Self::AlreadyAdded(object) => write!(
                f,
                "{object} can't be set or added again once it is in \
                 the scene: set it before `scene.add(..)`, or animate \
                 a property, as dot.position.to([0, 10])"
            ),
            Self::NotDrawn(object) => {
                write!(f, "{object} can't be added to a scene")
            }
            // Only a wait is untimed here, and it has a duration.
            Self::Timing(TimingError::Untimed) => f.write_str(
                "a wait has only its own duration, as wait(s(2))",
            ),
            Self::Timing(TimingError::Spring) => f.write_str(
                "a spring sets its own duration and curve, so it can't \
                 be combined with over(..) or ease(..)",
            ),
            Self::Timing(error) => fmt::Display::fmt(error, f),
            Self::GroupSpring => f.write_str(
                "a group or a delayed animation can't spring: use \
                 spring(..) on each animation before that",
            ),
            Self::DiscreteSpring => f.write_str(
                "this changes all at once, with nothing between to \
                 spring through: use over(..)",
            ),
            Self::TooManyAnimations => {
                f.write_str("too many animations inside one another")
            }
            Self::TooDeep => f.write_str(
                "this calculation has over 1000 steps inside one \
                 another, all worked out on every frame: a loop may be \
                 adding to it without end",
            ),
            Self::SecondScene => {
                f.write_str("a script makes one scene, but this is the second")
            }
            Self::AlreadyCompiled => f.write_str(
                "the scene is already compiled: `scene.compile(..)` \
                 comes last, once",
            ),
            Self::NotCompiled => f.write_str(
                "the script made no animation: end it with \
                 `scene.compile([..])`",
            ),
            Self::Compile(error) => compile_error(error, f),
            Self::Language(error) => fmt::Display::fmt(error, f),
        }
    }
}

/// The error without the places in Rust it was found at, which mean nothing
/// in a script.
fn compile_error(
    error: &CompileError,
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    if let CompileError::Binding(BindingError::AnimatedDestination(
        _,
    )) = error
    {
        return f.write_str(
            "a property that follows a signal or another property is \
             also animated: animate what it follows, or give it a fixed \
             value to start from",
        );
    }
    let CompileError::Animation(errors) = error else {
        return fmt::Display::fmt(error, f);
    };
    let discrete =
        |kind| matches!(kind, &AnimationErrorKind::DiscreteSpring);
    if errors.iter().all(|error| discrete(&error.kind)) {
        return fmt::Display::fmt(&Error::DiscreteSpring, f);
    }
    let overlap =
        |kind| matches!(kind, &AnimationErrorKind::Overlap { .. });
    if errors.iter().all(|error| overlap(&error.kind)) {
        return f.write_str(
            "two animations change the same signal or property at the \
             same time: run them one after another with chain([..]), or \
             add .interrupt() to the later one to take over from the \
             earlier one",
        );
    }
    fmt::Display::fmt(error, f)
}

impl std::error::Error for Error {
    /// Only a language's error has more to show: the rest include theirs.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Language(error) => Some(&**error),
            _ => None,
        }
    }
}

impl From<ExprError> for Error {
    fn from(error: ExprError) -> Self {
        Self::Expression(error)
    }
}
impl From<Unrecorded> for Error {
    fn from(error: Unrecorded) -> Self {
        Self::Unrecorded(error)
    }
}
impl From<TimingError> for Error {
    fn from(error: TimingError) -> Self {
        Self::Timing(error)
    }
}

/// Something a script did that works, but likely isn't what its author
/// meant.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[non_exhaustive]
pub enum Warning {
    /// `over` on a group with no change left to use it.
    UnusedDuration,
    /// `ease` on a group with no change left to use it.
    UnusedEase,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnusedDuration => {
                "over(..) does nothing here: every change inside sets \
                 its own duration, as a spring does"
            }
            Self::UnusedEase => {
                "ease(..) does nothing here: every change inside sets \
                 its own ease, as a spring does"
            }
        })
    }
}

/// A mistake in a script, with where it is.
///
/// Shows as "scene.rhai:3:14: a circle has no \`font_size\`".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptError {
    /// The name the script was run under, usually its path.
    pub file: String,
    /// The line and column, from 1, if the mistake has a place.
    pub position: Option<(usize, usize)>,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_place(&self.file, self.position, f)?;
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for ScriptError {}

/// A [`Warning`] about a script, with where it is.
///
/// Shows as "scene.rhai:3:14: warning: over(..) does nothing here".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptWarning {
    /// The name the script was run under, usually its path.
    pub file: String,
    /// The line and column, from 1, if the warning has a place.
    pub position: Option<(usize, usize)>,
    /// What it is about.
    pub warning: Warning,
}

impl fmt::Display for ScriptWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_place(&self.file, self.position, f)?;
        write!(f, ": warning: {}", self.warning)
    }
}

fn write_place(
    file: &str,
    position: Option<(usize, usize)>,
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    f.write_str(file)?;
    match position {
        Some((line, column)) => write!(f, ":{line}:{column}"),
        None => Ok(()),
    }
}
