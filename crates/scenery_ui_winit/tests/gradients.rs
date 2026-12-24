//! The gradients example, used without a window.

use kurbo::{Point, Size};
use peniko::Color;
use peniko::color::Srgb;
use scenery_ui::harness::Harness;
use scenery_ui::style::BoxStyle;
use scenery_ui::{NodeId, Ui};

#[path = "../examples/gradients/app.rs"]
mod app;

struct Gallery {
    harness: Harness,
    app: NodeId,
}

impl Gallery {
    fn new() -> Self {
        let mut harness = Harness::new();
        // Tall enough to show it all, so nothing needs scrolling to.
        harness.resize(Size::new(780.0, 1040.0));
        let root = harness.root();
        let app = harness
            .ui_mut()
            .mount_view(root, app::gradients_app)
            .unwrap();
        harness.frame();
        Self { harness, app }
    }

    fn ui(&self) -> &Ui {
        self.harness.ui()
    }

    fn child(&self, of: NodeId, at: usize) -> NodeId {
        self.ui().children(of).nth(at).unwrap()
    }

    /// The box of a section's card, both counted from 0.
    fn swatch(&self, section: usize, card: usize) -> NodeId {
        // Each comes after a heading.
        let section = self.child(self.app, section + 1);
        self.child(self.child(section, card + 1), 0)
    }

    fn style(&self, id: NodeId) -> &BoxStyle {
        self.ui().style(id).unwrap()
    }

    /// Moves the pointer to `(x, y)` in `id`.
    fn move_in(&mut self, id: NodeId, x: f64, y: f64) {
        let corner = self.harness.rect(id).origin();
        let point = Point::new(corner.x + x, corner.y + y);
        self.harness.move_to(point);
        self.harness.frame();
    }
}

#[test]
fn every_card_has_its_gradients() {
    let gallery = Gallery::new();
    for section in 0..4 {
        for card in 0..4 {
            let swatch = gallery.swatch(section, card);
            let style = gallery.style(swatch);
            assert!(
                style.background_image.is_some(),
                "section {section}, card {card}"
            );
        }
    }
    let height = gallery.harness.rect(gallery.app).height();
    let last = gallery.harness.rect(gallery.swatch(4, 2));
    assert!(last.y1 < height, "the test's window shows it all");
}

#[test]
fn the_light_and_the_dial_follow_the_pointer() {
    let mut gallery = Gallery::new();
    for card in 0..2 {
        let swatch = gallery.swatch(4, card);
        gallery.move_in(swatch, 20.0, 20.0);
        let before = gallery.style(swatch).background_image.clone();
        gallery.move_in(swatch, 90.0, 60.0);
        let after = &gallery.style(swatch).background_image;
        assert_ne!(&before, after, "card {card}");
    }
}

#[test]
fn a_hue_is_dragged_to_and_past_the_end() {
    let mut gallery = Gallery::new();
    let hues = gallery.swatch(4, 2);
    let (shades, strip) =
        (gallery.child(hues, 0), gallery.child(hues, 1));
    let width = gallery.harness.rect(strip).width();
    let hue = |gallery: &Gallery| {
        let images = &gallery.style(shades).background_image;
        let to_the_hue = images.as_deref().unwrap().last().unwrap();
        let area = gallery.harness.rect(shades);
        let (gradient, _) = to_the_hue.place(area);
        let hue = gradient.stops.last().unwrap().color;
        hue.to_alpha_color::<Srgb>().to_rgba8()
    };

    // Only passing over it changes nothing.
    let before = hue(&gallery);
    gallery.move_in(strip, 100.0, 5.0);
    assert_eq!(hue(&gallery), before);

    gallery.harness.press();
    gallery.harness.frame();
    gallery.move_in(strip, -50.0, 5.0);
    assert_eq!(hue(&gallery), Color::from_rgb8(255, 0, 0).to_rgba8());
    gallery.move_in(strip, width / 3.0, 5.0);
    assert_eq!(hue(&gallery), Color::from_rgb8(0, 255, 0).to_rgba8());
    let thumb = gallery.harness.rect(gallery.child(strip, 0));
    let middle = gallery.harness.rect(strip).x0 + width / 3.0;
    assert!((thumb.center().x - middle).abs() < 1.0);

    gallery.move_in(strip, width + 50.0, 90.0);
    let thumb = gallery.harness.rect(gallery.child(strip, 0));
    let end = gallery.harness.rect(strip).x1;
    assert!((thumb.center().x - end).abs() < 1.0);
    gallery.harness.release();
    gallery.harness.frame();
}
