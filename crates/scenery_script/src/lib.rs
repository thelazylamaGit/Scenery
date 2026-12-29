//! The scripting API for scenes, described once for every language.
//!
//! [`functions`] lists every function a script can call. A language crate
//! registers them all, converts its own values to and from [`Value`], and
//! passes each call to [`Script::call`]. [`Script::finish`] then gives the
//! compiled scene, which doesn't need the script any more.
//!
//! What follows a signal is an expression, worked out in Rust each time the
//! scene is sampled. Misuse is an [`Error`] with a message for the script's
//! author; nothing here panics on it.
//!
//! ```
//! use scenery_script::{
//!     Callback, Error, Language, Script, Value, Warning, function,
//! };
//!
//! /// This test calls functions itself, so it has no closures.
//! struct None;
//! impl Language for None {
//!     fn call(&self, _: &Callback, _: Vec<Value>) -> Result<Value, Error> {
//!         Ok(Value::Nothing)
//!     }
//!     fn warn(&self, warning: Warning) {
//!         eprintln!("{warning}");
//!     }
//!     fn fine(&self, _: Warning) {}
//! }
//!
//! let script = Script::new();
//! let call = |name, arguments| {
//!     let function = function(name).expect("a function of the API");
//!     script.call(function, arguments, &None)
//! };
//! // scene = scene(); x = signal(1); scene.add(circle(x * 20))
//! let scene = call("scene", vec![])?;
//! let x = call("signal", vec![Value::Number(1.0)])?;
//! let radius = call("mul", vec![x.clone(), Value::Number(20.0)])?;
//! let circle = call("circle", vec![radius])?;
//! call("add", vec![scene.clone(), circle])?;
//! // scene.compile([x.to(2)])
//! let grow = call("to", vec![x, Value::Number(2.0)])?;
//! call("compile", vec![scene, Value::List(vec![grow])])?;
//! let mut compiled = script.finish()?;
//! compiled.sample(compiled.duration());
//! # Ok::<(), scenery_script::Error>(())
//! ```
#![warn(missing_docs)]

mod animation;
mod error;
mod function;
mod functions;
mod object;
mod script;
mod value;

pub use animation::{Animation, Ease, Preset, eases, presets};
pub use error::{
    Error, ScriptError, ScriptWarning, Unrecorded, Warning,
};
pub use function::{Function, Parameter, Signature, Type};
pub use functions::{function, functions};
pub use object::{Object, ObjectProperty, ObjectType};
pub use script::{Language, Script};
pub use value::{Callback, Value};
