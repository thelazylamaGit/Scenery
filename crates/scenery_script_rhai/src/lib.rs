//! Scenes written as [Rhai](https://rhai.rs) scripts.
//!
//! [`run`] a script to get its scene. The functions a script can call are
//! those of [`scenery_script`], also as methods of their first argument,
//! and arithmetic and comparisons work on signals.
//!
//! ```
//! let scene = scenery_script_rhai::run("grow.rhai", r#"
//!     let scene = scene();
//!     let radius = signal(100);
//!     scene.add(circle(radius).fill(rgb(225, 50, 56)));
//!     scene.compile([radius.to(200).over(s(2))])
//! "#)?;
//! assert_eq!(scene.duration().as_secs(), 2);
//! # Ok::<(), scenery_script_rhai::ScriptError>(())
//! ```
#![warn(missing_docs)]

mod convert;
mod engine;
mod error;

use std::sync::Arc;
use std::thread;

use scenery_motiongfx::canvas::CompiledScene;
use scenery_script::Script;

pub use scenery_script::{ScriptError, ScriptWarning};

use crate::error::{Log, Mistake};

/// The stack a script runs on, in bytes. Rhai drops nested lists and
/// closures by recursion and has no limit on how deep closures nest, so a
/// usual stack would overflow and end the process. The deepest script found
/// that the engine's limits allow needs about 150 MB; the rest is margin.
/// Only what a script reaches is used.
const STACK: usize = 512 * 1024 * 1024;

/// Run the script `source` and give the scene it compiles. `file` names it
/// in errors.
///
/// The script runs once, on a thread of its own that has ended when this
/// returns. It can't read files or import other scripts, and one that never
/// ends is stopped.
///
/// What likely isn't meant is ignored; see [`run_with_warnings`].
///
/// # Errors
///
/// The script's first mistake, with its line where it has one.
pub fn run(
    file: &str,
    source: &str,
) -> Result<CompiledScene, ScriptError> {
    run_with_warnings(file, source).map(|(scene, _)| scene)
}

/// [`run`] a script, and also say what in it works but likely isn't meant,
/// for showing to its author.
///
/// ```
/// let source = "let scene = scene();
/// let dot = scene.add(circle(5));
/// let grow = dot.radius.to(9).spring(presets::SNAPPY);
/// scene.compile([all([grow]).over(s(2))]);";
/// let (_, warnings) =
///     scenery_script_rhai::run_with_warnings("grow.rhai", source)?;
/// // A spring sets its own duration.
/// assert_eq!(warnings[0].position.map(|(line, _)| line), Some(4));
/// # Ok::<(), scenery_script_rhai::ScriptError>(())
/// ```
///
/// # Errors
///
/// As [`run`].
pub fn run_with_warnings(
    file: &str,
    source: &str,
) -> Result<(CompiledScene, Vec<ScriptWarning>), ScriptError> {
    let source = source.to_owned();
    let log = Arc::new(Log::default());
    let script_log = Arc::clone(&log);
    let result = thread::Builder::new()
        .name("script".into())
        .stack_size(STACK)
        .spawn(move || evaluate(&source, &script_log))
        .map_err(|error| {
            Mistake::new(format!("the script can't start: {error}"))
        })
        .and_then(|script| {
            script.join().unwrap_or_else(|_| {
                Err(Mistake::new(
                    "the script made Scenery panic, which is a bug in \
                     Scenery",
                ))
            })
        });
    match result {
        Ok(scene) => Ok((scene, log.warnings(file))),
        Err(mistake) => Err(mistake.in_file(file)),
    }
}

/// Everything of Rhai's is dropped before this returns, on its thread.
fn evaluate(
    source: &str,
    log: &Arc<Log>,
) -> Result<CompiledScene, Mistake> {
    let script = Arc::new(Script::new());
    let engine = engine::new(&script, log);
    let ast = engine
        .compile(source)
        .map_err(|error| Mistake::parsing(&error))?;

    let mut scope = rhai::Scope::new();
    let result =
        engine.eval_ast_with_scope::<rhai::Dynamic>(&mut scope, &ast);
    // Before `scope` drops the comparisons its variables hold, which are
    // merely unused.
    let logged = log.first();
    match (result, logged) {
        (Ok(_), None) => {}
        (Ok(_), Some(mistake)) => return Err(mistake),
        (Err(error), logged) => {
            let mistake = Mistake::running(&error);
            // What went wrong earlier without stopping the script is
            // likely why it stopped here, unless this says it better.
            return Err(match logged {
                Some(earlier) if !mistake.is_unrecorded() => earlier,
                _ => mistake,
            });
        }
    }
    script
        .finish()
        .map_err(|error| Mistake::new(error.to_string()))
}
