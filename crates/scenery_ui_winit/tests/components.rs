//! The components example, used without a window.

use kurbo::Size;
use peniko::Color;
use scenery_ui::harness::Harness;
use scenery_ui::style::Part;
use scenery_ui::{NodeId, Ui};
use scenery_ui_components::theme;

#[path = "../examples/components/app.rs"]
mod app;

struct Gallery {
    harness: Harness,
    app: NodeId,
}

impl Gallery {
    fn new() -> Self {
        let mut harness = Harness::new();
        // All of it, so that a pointer reaches everything.
        harness.resize(Size::new(860.0, 1_400.0));
        harness.ui_mut().add_stylesheet(&theme::STYLESHEET);
        let root = harness.root();
        let app = harness
            .ui_mut()
            .mount_view(root, app::components_app)
            .unwrap();
        harness.frame();
        Self { harness, app }
    }

    fn ui(&self) -> &Ui {
        self.harness.ui()
    }

    /// The node with the words `words` in it.
    fn find(&self, words: &str) -> NodeId {
        let root = self.harness.root();
        let mut nodes = self.ui().descendants(root);
        nodes
            .find(|&id| self.ui().text(id) == Some(words))
            .unwrap_or_else(|| panic!("nothing says {words}"))
    }

    fn background(&self, id: NodeId) -> Option<Color> {
        self.ui().style(id).unwrap().background_color
    }
}

#[test]
fn every_theme_colours_the_window() {
    let mut gallery = Gallery::new();
    let mut seen = Vec::new();
    for theme in ["Dark", "Light", "Violet"] {
        let choice = gallery.find(theme);
        gallery.harness.click(choice);
        gallery.harness.settle();
        let window = gallery.background(gallery.app).unwrap();
        assert!(!seen.contains(&window), "{theme}");
        seen.push(window);
        for color in ["primary", "destructive", "muted"] {
            let swatch = gallery.find(color);
            assert!(gallery.background(swatch).is_some(), "{color}");
        }
    }
}

#[test]
fn buttons_and_sliders_do_what_they_say() {
    let mut gallery = Gallery::new();
    for name in ["Secondary", "Ghost"] {
        let button = gallery.find(name);
        gallery.harness.click(button);
    }
    gallery.harness.frame();
    gallery.find("Clicked 2");

    let said = gallery.find("Now 60, let go at 60");
    let ui = gallery.ui();
    let case = ui.parent(said).unwrap();
    let slider = ui.children(case).nth(1).unwrap();
    let track = gallery.harness.rect(slider);
    let at = |part: f64| {
        (track.x0 + part * track.width(), track.center().y)
    };
    gallery.harness.move_to(at(0.2));
    gallery.harness.press();
    gallery.harness.move_to(at(0.33));
    gallery.harness.frame();
    gallery.find("Now 35, let go at 60");
    gallery.harness.release();
    gallery.harness.frame();
    gallery.find("Now 35, let go at 35");
}

#[test]
fn a_thumbs_label_is_beside_it() {
    let gallery = Gallery::new();
    let place = |words: &str| {
        let label = gallery.ui().parent(gallery.find(words)).unwrap();
        let ui = gallery.ui();
        let slider = ui.part(label).unwrap().0;
        let first = Some((slider, Part::SliderThumb(1)));
        let mut parts = ui.descendants(slider);
        let thumb = parts.find(|&id| ui.part(id) == first).unwrap();
        let thumb = gallery.harness.rect(thumb);
        (gallery.harness.rect(label), thumb)
    };
    let (label, thumb) = place("2.0s");
    assert_eq!(label.y1, thumb.y0 - 8.0, "above");
    assert!((label.center().x - thumb.center().x).abs() <= 1.0);
    let (label, thumb) = place("55");
    assert_eq!(label.x1, thumb.x0 - 8.0, "to the left, going up");
    assert!((label.center().y - thumb.center().y).abs() <= 1.0);
}
