//! Which font a scene's text is drawn in. The application's fonts are the
//! process's, so this is one test, in a binary of its own.

use std::time::Duration;

use scenery_motiongfx::canvas::{
    FIRA_SANS_REGULAR, Object, PaintedScene, prelude::*,
};
use scenery_render::{DisplayList, Item, Movie, View};

/// A font named "Dots", with "A", "B" and "C".
const DOTS: &[u8] =
    include_bytes!("../../scenery_text/tests/dots.ttf");

/// The size of the file `text` is drawn from, in a scene set up by
/// `prepare`.
fn drawn_from(
    prepare: impl FnOnce(&mut Scene),
    text: Object<Text>,
) -> usize {
    let mut scene = Scene::new();
    prepare(&mut scene);
    scene.add(text);
    let mut movie = PaintedScene::new(scene.compile([]));
    let size = Size::new(200.0, 100.0);
    let view = View {
        viewport: size,
        canvas: size,
        scale_factor: 1.0,
    };
    let mut list = DisplayList::new();
    let _ = movie.update(Duration::ZERO);
    movie.paint(view, &mut list);
    list.items()
        .find_map(|item| match item {
            Item::Glyphs { run, .. } => Some(run.font.data.len()),
            _ => None,
        })
        .expect("the text is drawn")
}

#[test]
fn text_is_in_its_own_font_or_the_scenes_or_the_first_registered() {
    let (fira, dots) = (FIRA_SANS_REGULAR.len(), DOTS.len());
    let abc = || Text::new("ABC");
    assert_eq!(drawn_from(|_| (), abc()), fira, "it is built in");

    fonts::register(DOTS);
    assert_eq!(drawn_from(|_| (), abc()), dots);

    let in_fira = |scene: &mut Scene| scene.font_family("Fira Sans");
    assert_eq!(drawn_from(in_fira, abc()), fira);
    let own = abc().font_family(["Missing", "Dots"]);
    assert_eq!(drawn_from(in_fira, own), dots);
    let missing = abc().font_family("Missing");
    assert_eq!(drawn_from(in_fira, missing), fira);
}
