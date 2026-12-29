//! Plays a Rhai script, and shows it anew each time the file is saved.
//!
//! ```sh
//! cargo run -p scenery_examples --features rhai,hot-reload --example live_script -- scene.rhai
//! ```
//!
//! Without a file it opens `radius_area.rhai`, next to this one.
//! `orbit.rhai`, also there, shows more of what a script can do.

use std::env;
use std::path::PathBuf;

use scenery::{RunFileError, Window};

/// The script to open unless another is named.
const RADIUS_AREA: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/examples/radius_area.rhai");

fn main() -> Result<(), RunFileError> {
    let file = env::args_os()
        .nth(1)
        .map_or_else(|| RADIUS_AREA.into(), PathBuf::from);
    Window::new("Scenery | Live script", (1280.0, 1000.0)).run_file(
        file,
        |file, source| {
            let (scene, warnings) =
                scenery_script_rhai::run_with_warnings(file, source)?;
            for warning in warnings {
                eprintln!("{warning}");
            }
            Ok::<_, scenery_script_rhai::ScriptError>(scene)
        },
    )
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn the_script_builds_and_samples_headlessly() {
    let script = std::fs::read_to_string(RADIUS_AREA)
        .expect("it is next to this file");
    let scene = scenery_script_rhai::run(RADIUS_AREA, &script)
        .unwrap_or_else(|error| panic!("{error}"));
    headless::check(scene);
}

#[test]
fn orbit_builds_and_samples_headlessly() {
    let script = include_str!("orbit.rhai");
    let scene = scenery_script_rhai::run("orbit.rhai", script)
        .unwrap_or_else(|error| panic!("{error}"));
    headless::check(scene);
}

/// A first draft may add objects and animate none.
#[test]
fn a_script_with_no_animation_is_a_still() {
    let script = "let scene = scene(); scene.add(circle(50));
        scene.compile([]);";
    let scene = scenery_script_rhai::run("still.rhai", script)
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(scene.duration().is_zero());
}
