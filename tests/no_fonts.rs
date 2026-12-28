//! Without the built-in font, text needs one registered. Run with
//! `cargo test -p scenery --no-default-features --test no_fonts`.
#![cfg(not(feature = "fira-sans"))]

use scenery::authoring::CompileError;
use scenery::canvas::FIRA_SANS_REGULAR;
use scenery::prelude::*;

/// One test, as the fonts are the process's.
#[test]
fn a_scene_with_text_needs_a_font() {
    let compile = |text: bool| {
        let mut scene = Scene::new();
        scene.add(Circle::new(10.0));
        if text {
            scene.add(Text::new("Hello"));
        }
        scene.try_compile([])
    };
    assert!(compile(false).is_ok(), "shapes need none");
    let error = compile(true).expect_err("there are no fonts");
    assert!(matches!(error, CompileError::NoFonts(_)));
    assert!(error.to_string().contains("fonts::register"));

    fonts::register(FIRA_SANS_REGULAR);
    assert!(compile(true).is_ok());
}
