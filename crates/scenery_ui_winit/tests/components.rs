//! The components example, used without a window.

use std::time::Duration;

use kurbo::{Point, Size, Vec2};
use peniko::Color;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Part, Styled, px};
use scenery_ui::ui_events::keyboard::{Key, NamedKey};
use scenery_ui::{NodeBuilder, NodeId, ParentBuilder, Role, Tag, Ui};
use scenery_ui_components::{Radio, RadioGroup, theme};

#[path = "../examples/components/app.rs"]
mod app;
#[path = "../../scenery_ui/tests/support/pixels.rs"]
mod pixels;

struct Gallery {
    harness: Harness,
    app: NodeId,
}

impl Gallery {
    fn new() -> Self {
        let mut harness = Harness::new();
        // All of it, so that a pointer reaches everything.
        harness.resize(Size::new(860.0, 3_200.0));
        harness.ui_mut().add_stylesheet(&theme::STYLESHEET);
        harness.ui_mut().add_stylesheet(&app::css::STYLESHEET);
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

#[test]
fn a_thumbs_label_stays_with_it_at_the_sliders_end() {
    let mut gallery = Gallery::new();
    let label = gallery.ui().parent(gallery.find("7.5s")).unwrap();
    let slider = gallery.ui().part(label).unwrap().0;
    let last = Some((slider, Part::SliderThumb(2)));
    let mut parts = gallery.ui().descendants(slider);
    let thumb =
        parts.find(|&id| gallery.ui().part(id) == last).unwrap();
    drop(parts);
    let from = gallery.harness.rect(thumb).center();
    gallery.harness.move_to(from);
    gallery.harness.press();
    gallery.harness.move_to((from.x + 400.0, from.y));
    gallery.harness.settle();
    gallery.find("10.0s");
    let harness = &gallery.harness;
    let (label, thumb) = (harness.rect(label), harness.rect(thumb));
    assert!(
        label.x1 > harness.rect(slider).x1,
        "past the slider's end"
    );
    assert!((label.center().x - thumb.center().x).abs() <= 1.0);
}

#[test]
fn thumbs_side_by_side_meet_at_the_value_they_share() {
    let gallery = Gallery::new();
    let ui = gallery.ui();
    let words =
        "Two that push each other: drag between them for both";
    let case = ui.parent(gallery.find(words)).unwrap();
    // The second of the two sliders there.
    let parts = ui.descendants(case).filter_map(|id| ui.part(id));
    let thin = parts
        .filter(|part| part.1 == Part::SliderTrack)
        .last()
        .unwrap()
        .0;
    let thumb = |n| {
        let part = Some((thin, Part::SliderThumb(n)));
        let mut parts = ui.descendants(thin);
        gallery
            .harness
            .rect(parts.find(|&id| ui.part(id) == part).unwrap())
    };
    let middle = gallery.harness.rect(thin).center().x;
    assert_eq!(thumb(1).x1, thumb(2).x0);
    assert!((thumb(1).x1 - middle).abs() <= 1.0);
}

/// How far the middle of what is within `inner` of `middle` is from that of
/// the rest of `image`, in pixels, going by how dark each is.
fn off_centre(
    image: &pixels::Image,
    middle: Point,
    inner: f64,
) -> Vec2 {
    let mut sums = [(0.0, Vec2::ZERO); 2];
    for y in 0..image.height {
        for x in 0..image.width {
            let at = Point::new(x as f64 + 0.5, y as f64 + 0.5);
            let dark = 255.0 - f64::from(image.at(x, y)[0]);
            let sum =
                &mut sums[usize::from(at.distance(middle) < inner)];
            sum.0 += dark;
            sum.1 += at.to_vec2() * dark;
        }
    }
    let [rest, within] = sums.map(|(dark, sum)| sum / dark);
    within - rest
}

#[test]
fn a_radio_buttons_dot_is_in_its_middle_at_every_zoom() {
    for (radius, shape) in [(8.0, "round"), (2.0, "square")] {
        let (off, case) = worst_dot(radius);
        assert!(off < 0.1, "{shape}: off by {off:.2} px at {case}");
    }
}

/// How far a radio button's dot is off its middle, with corners of
/// `radius`, where it is the furthest, and where that is.
fn worst_dot(radius: f64) -> (f64, String) {
    let mut worst = (0.0, String::new());
    for zoom in [0.5, 2.0 / 3.0, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5]
    {
        for display in [1.0, 1.25, 1.5] {
            for step in 0..8 {
                let at = 5.0 + f64::from(step) / 8.0;
                let mut h = Harness::new();
                h.ui_mut().add_stylesheet(&theme::STYLESHEET);
                let group = RadioGroup::new(1)
                    .class(theme::light)
                    .padding(px(at))
                    .child(Radio::new(1).border_radius(px(radius)));
                let group = h.mount(group);
                let window = h.window();
                let ui = h.ui_mut();
                let size = Size::new(40.0, 40.0);
                ui.set_viewport(window, size, display);
                ui.set_zoom(window, zoom);
                h.settle();
                let radio = h.ui().children(group).next().unwrap();
                let scale = zoom * display;
                let middle = h.rect(radio).center().to_vec2() * scale;
                let off = off_centre(
                    &pixels::draw(&h),
                    middle.to_point(),
                    // The dot is 4 from the middle to its side, and the
                    // ring 7.
                    6.0 * scale,
                );
                let off = off.x.abs().max(off.y.abs());
                if off > worst.0 {
                    let case = format!("{zoom} on {display} at {at}");
                    worst = (off, case);
                }
            }
        }
    }
    worst
}

/// The tooltip there is, if any, and what it says.
fn tooltip(gallery: &Gallery) -> Option<(NodeId, String)> {
    let ui = gallery.ui();
    let mut nodes = ui.descendants(gallery.harness.root());
    let id = nodes.find(|&id| ui.tag(id) == Some(Tag::Tooltip))?;
    let words = ui.descendants(id).filter_map(|id| ui.text(id));
    Some((id, words.collect()))
}

/// The middle of the gallery's buttons to play, stop and loop.
fn transport(gallery: &Gallery) -> [Point; 3] {
    let about = gallery.find("One waits, and the next to it doesn't");
    let case = gallery.ui().parent(about).expect("it is in a case");
    let row = gallery.ui().children(case).nth(1).expect("its row");
    let buttons: Vec<_> = gallery.ui().children(row).collect();
    let [play, stop, repeat] = buttons[..] else {
        panic!("{} buttons", buttons.len());
    };
    [play, stop, repeat].map(|id| gallery.harness.rect(id).center())
}

#[test]
fn the_next_tooltip_of_a_row_shows_at_once() {
    let mut gallery = Gallery::new();
    let [play, stop, _] = transport(&gallery);
    let says = |g: &Gallery| tooltip(g).map(|(_, words)| words);
    let wait = |g: &mut Gallery, ms| {
        g.harness.wait(Duration::from_millis(ms));
    };
    gallery.harness.move_to(play);
    wait(&mut gallery, 0);
    assert_eq!(says(&gallery), None);
    wait(&mut gallery, 250);
    assert_eq!(says(&gallery).as_deref(), Some("Play"));
    gallery.harness.press();
    gallery.harness.release();
    wait(&mut gallery, 0);
    assert_eq!(says(&gallery).as_deref(), Some("Pause"));

    gallery.harness.move_to(stop);
    gallery.harness.settle();
    assert_eq!(says(&gallery).as_deref(), Some("Stop"));
}

#[test]
fn a_tooltip_has_the_themes_look_and_a_class_can_change_it() {
    let mut gallery = Gallery::new();
    for (words, theirs) in [
        ("Export", Color::from_rgb8(0x1a, 0x1d, 0x26)),
        ("Delete", Color::from_rgb8(0xe5, 0x48, 0x4d)),
    ] {
        let button = gallery.find(words);
        let at = gallery.harness.rect(button).center();
        gallery.harness.move_to(at);
        gallery.harness.settle();
        let (id, _) = tooltip(&gallery).expect("it shows");
        assert_eq!(gallery.background(id), Some(theirs), "{words}");
    }
}

/// The middle of the control assistive technology calls `name` and that is a
/// `role`.
fn labelled(gallery: &mut Gallery, role: Role, name: &str) -> Point {
    let window = gallery.harness.window();
    let ui = gallery.harness.ui_mut();
    ui.set_accessible(window, true);
    gallery.harness.frame();
    let ui = gallery.harness.ui_mut();
    let update = ui.take_access_update(window).unwrap();
    ui.set_accessible(window, false);
    let mut nodes = update.nodes.iter();
    let (_, node) = nodes
        .find(|(_, node)| {
            node.role() == role && node.label() == Some(name)
        })
        .unwrap_or_else(|| panic!("no {role:?} called {name}"));
    let place = node.bounds().unwrap();
    Point::new(
        f64::midpoint(place.x0, place.x1),
        f64::midpoint(place.y0, place.y1),
    )
}

fn click_at(gallery: &mut Gallery, at: Point) {
    gallery.harness.move_to(at);
    gallery.harness.press();
    gallery.harness.release();
    gallery.harness.settle();
}

#[test]
fn a_speed_is_set_by_steps_and_presets() {
    let mut gallery = Gallery::new();
    let button = gallery.find("1.00×");
    let at = gallery.harness.rect(button).center();
    click_at(&mut gallery, at);
    for _ in 0..3 {
        let slower = labelled(&mut gallery, Role::Button, "Slower");
        click_at(&mut gallery, slower);
    }
    gallery.find("0.85×");
    let preset = labelled(&mut gallery, Role::Button, "1.5");
    click_at(&mut gallery, preset);
    gallery.find("1.50×");
    let faster = labelled(&mut gallery, Role::Button, "Faster");
    click_at(&mut gallery, faster);
    gallery.find("1.55×");
}

#[test]
fn a_select_shows_and_sets_what_is_chosen() {
    let mut gallery = Gallery::new();
    gallery.find("Exports mp4");
    let format = labelled(&mut gallery, Role::ComboBox, "Format");
    click_at(&mut gallery, format);
    let webm = labelled(&mut gallery, Role::ListBoxOption, "WebM");
    click_at(&mut gallery, webm);
    gallery.find("Exports webm");
}

/// As [`draw_every_theme`], each thing that opens at a click, open:
/// `target/open-0.png` and on.
#[test]
#[ignore = "only to look at"]
fn draw_what_opens() {
    let mut gallery = Gallery::new();
    let speed = gallery.find("1.00×");
    let speed = gallery.harness.rect(speed).center();
    let mut all =
        vec![labelled(&mut gallery, Role::Button, "Volume"), speed];
    for name in ["Format", "Colour", "Poster", "Plain"] {
        all.push(labelled(&mut gallery, Role::ComboBox, name));
    }
    for (index, at) in all.into_iter().enumerate() {
        click_at(&mut gallery, at);
        let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .with_file_name(format!("open-{index}.png"));
        pixels::draw(&gallery.harness).save(path).unwrap();
        gallery.harness.key(Key::Named(NamedKey::Escape));
        gallery.harness.settle();
    }
}

/// For looking at the gallery without a window: writes it to
/// `target/gallery-dark.png` and the like.
///
/// ```sh
/// cargo test -p scenery_ui_winit --test components -- --ignored
/// ```
#[test]
#[ignore = "writes images to look at"]
fn draw_every_theme() {
    let mut gallery = Gallery::new();
    // As a label being pointed at shows.
    for theme in ["Dark", "Light", "Violet"] {
        let choice = gallery.find(theme);
        gallery.harness.click(choice);
        let words = gallery.find("Half");
        let words = gallery.harness.rect(words).center();
        gallery.harness.move_to(words);
        gallery.harness.settle();
        let name = theme.to_lowercase();
        let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .with_file_name(format!("gallery-{name}.png"));
        pixels::draw(&gallery.harness).save(path).unwrap();
    }
}

/// As [`draw_every_theme`], each of its tooltips: `target/tooltip-0.png`
/// and on.
#[test]
#[ignore = "only to look at"]
fn draw_tooltips() {
    let mut gallery = Gallery::new();
    let words = ["Export", "Delete"].map(|words| {
        gallery.harness.rect(gallery.find(words)).center()
    });
    let all = transport(&gallery).into_iter().chain(words);
    for (index, at) in all.enumerate() {
        gallery.harness.move_to(at);
        gallery.harness.settle();
        let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .with_file_name(format!("tooltip-{index}.png"));
        pixels::draw(&gallery.harness).save(path).unwrap();
    }
}
