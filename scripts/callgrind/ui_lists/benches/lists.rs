//! The messages example's list: 50,000 rows of differing heights, of
//! which those near the view are made. What a frame costs at rest, as it
//! scrolls with and without rows coming into view, as it goes far, and as
//! its items change. Its cost shouldn't depend on how many there are, but
//! when they change.
//!
//! Built with the example's own code, so `ab.sh` needs `scenery_ui_winit`
//! and all it is built from:
//!
//! ```sh
//! bash scripts/callgrind/ab.sh lists HEAD scripts/callgrind/ui_lists \
//!     scenery_ui scenery_ui_style scenery_ui_macros scenery_render \
//!     scenery_text scenery_ui_winit scenery_present scenery_atlas \
//!     scenery_render_vello_cpu scenery_render_vello_common \
//!     scenery_render_vello scenery_render_vello_gpu scenery_render_wgpu
//! ```
use std::hint::black_box;
use std::time::Duration;

use gungraun::{library_benchmark, library_benchmark_group, main};
use kurbo::{Size, Vec2};
use scenery_ui::scenery_text::{FIRA_SANS, FontSystem};
use scenery_ui::ui_events::keyboard::{
    Key, KeyState, KeyboardEvent, NamedKey,
};
use scenery_ui::{Input, NodeId, Ui, WindowId};

// From where `ab.sh` puts this harness.
#[path = "../../crates/scenery_ui_winit/examples/messages/app.rs"]
mod app;

struct List {
    ui: Box<Ui>,
    window: WindowId,
    list: NodeId,
}

impl List {
    fn frame(&mut self) {
        self.ui.frame(Duration::ZERO);
    }

    fn scroll_by(&mut self, by: f64) {
        let at = self.ui.scroll_offset(self.list).unwrap();
        self.ui.scroll_to(self.list, at + Vec2::new(0.0, by));
    }
}

/// `count` messages, scrolled a way down, with the keyboard on the button
/// that adds another.
fn framed(count: usize) -> List {
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(520.0, 640.0), 1.0);
    let root = ui.content(window);
    let app = ui.mount_view(root, || app::messages(count)).unwrap();
    ui.frame(Duration::ZERO);
    let bar = ui.children(app).next().unwrap();
    let list = ui.children(app).nth(1).unwrap();
    let add = ui.children(bar).nth(1).unwrap();
    ui.focus(add);
    let mut list = List {
        ui: Box::new(ui),
        window,
        list,
    };
    list.scroll_by(20_000.0);
    list.frame();
    list
}

// The first frame, items and all.
#[library_benchmark]
#[bench::thousand(1_000)]
#[bench::fifty_thousand(50_000)]
fn first_frame(count: usize) -> List {
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(520.0, 640.0), 1.0);
    let root = ui.content(window);
    let list = ui.mount_view(root, || app::messages(count)).unwrap();
    ui.frame(Duration::ZERO);
    black_box(List {
        ui: Box::new(ui),
        window,
        list,
    })
}

#[library_benchmark]
#[bench::fifty_thousand(framed(50_000))]
fn idle_frame(mut list: List) -> List {
    list.frame();
    black_box(list)
}

// Scrolled by what one frame of a fast flick does (60 px), ten times: a
// screenful, so that rows are made in some of them.
#[library_benchmark]
#[bench::thousand(framed(1_000))]
#[bench::fifty_thousand(framed(50_000))]
fn ten_scrolls(mut list: List) -> List {
    for _ in 0..10 {
        list.scroll_by(60.0);
        list.frame();
    }
    black_box(list)
}

// Scrolled by a pixel, which brings nothing into view.
#[library_benchmark]
#[bench::fifty_thousand(framed(50_000))]
fn small_scroll(mut list: List) -> List {
    list.scroll_by(1.0);
    list.frame();
    black_box(list)
}

// To where every row must be made.
#[library_benchmark]
#[bench::fifty_thousand(framed(50_000))]
fn far_scroll(mut list: List) -> List {
    list.scroll_by(1_000_000.0);
    list.frame();
    black_box(list)
}

// One message more at the top, out of view, through the example's filter.
#[library_benchmark]
#[bench::thousand(framed(1_000))]
#[bench::fifty_thousand(framed(50_000))]
fn add_above(mut list: List) -> List {
    let enter = KeyboardEvent {
        key: Key::Named(NamedKey::Enter),
        state: KeyState::Down,
        ..KeyboardEvent::default()
    };
    list.ui.input(list.window, &Input::Key(enter));
    list.frame();
    black_box(list)
}

library_benchmark_group!(
    name = lists;
    benchmarks = first_frame, idle_frame, small_scroll, ten_scrolls,
        far_scroll, add_above
);

main!(library_benchmark_groups = lists);
