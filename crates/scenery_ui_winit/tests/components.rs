//! The components example, used without a window.

use kurbo::Size;
use peniko::Color;
use scenery_ui::harness::Harness;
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
        harness.resize(Size::new(860.0, 700.0));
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
