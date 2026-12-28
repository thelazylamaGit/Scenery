//! The application's fonts, which are the process's: so one test, in a
//! binary of its own.

use scenery_text::{
    FIRA_SANS_BOLD, FontFamily, FontSystem, LayoutStyle, fonts,
};

const DOTS: &[u8] = include_bytes!("dots.ttf");

/// The sizes of the files `text` is drawn from, in `family`.
fn files(
    fonts: &mut FontSystem,
    family: impl Into<FontFamily>,
    text: &str,
) -> Vec<usize> {
    let style = LayoutStyle {
        family: family.into(),
        ..LayoutStyle::default()
    };
    let runs = fonts.layout(text.into(), &style).runs;
    runs.iter().map(|run| run.font.data.len()).collect()
}

#[test]
fn registered_fonts_are_everyones_and_the_first_is_the_default() {
    let mut before = fonts::snapshot();
    let built_in = files(&mut before, "", "A");
    assert_eq!(built_in.is_empty(), fonts::BUILT_IN.is_none());
    assert_eq!(before.has_fonts(), fonts::BUILT_IN.is_some());

    fonts::register(DOTS);
    let revision = fonts::snapshot().revision();
    fonts::register(DOTS.to_vec());
    assert_eq!(
        fonts::snapshot().revision(),
        revision,
        "a file registered again is the one it has"
    );
    fonts::register(FIRA_SANS_BOLD);

    let mut all = fonts::snapshot();
    let dots = [DOTS.len()];
    assert_eq!(files(&mut all, "", "A"), dots);
    // A letter the default lacks is in the built-in font, if there is one.
    if let Some(name) = fonts::BUILT_IN {
        assert_eq!(files(&mut all, name, "A"), built_in);
        assert_eq!(files(&mut all, "", "x"), built_in);
    }
    // Naming the system's font isn't using it.
    assert_eq!(files(&mut all, "system-ui", "A"), dots);
    assert_eq!(files(&mut all, ["Missing", "Dots"], "A"), dots);

    // The default of one snapshot, which the text's own goes before.
    all.set_family("Fira Sans");
    assert_ne!(files(&mut all, "", "A"), dots);
    assert_eq!(files(&mut all, "Dots", "A"), dots);

    // Made before, so without them.
    assert_eq!(files(&mut before, "Dots", "A"), built_in);

    let unreadable =
        std::panic::catch_unwind(|| fonts::register(b"not a font"));
    assert!(unreadable.is_err());
    assert!(fonts::snapshot().has_fonts(), "and the rest are kept");

    #[cfg(feature = "system-fonts")]
    {
        fonts::use_system_fonts();
        let mut all = fonts::snapshot();
        assert_eq!(files(&mut all, "", "A"), dots);
        let system = files(
            &mut FontSystem::with_system_fonts(),
            "system-ui",
            "A",
        );
        // A computer without fonts has nothing to use.
        if !system.is_empty() {
            assert_eq!(files(&mut all, "system-ui", "A"), system);
        }
    }
}
