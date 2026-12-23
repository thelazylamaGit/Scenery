//! What each way of keeping an editable text takes: its type's size, and
//! the allocations it makes when it is made, laid out and typed into.
use std::alloc::{GlobalAlloc, Layout as Block, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use std::time::Duration;

use callgrind_text_input::*;
use kurbo::Size;
use scenery_ui::{Ui, div};

struct Counting;
static BLOCKS: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);

// SAFETY: passes everything on to `System`, only counting.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, block: Block) -> *mut u8 {
        BLOCKS.fetch_add(1, Relaxed);
        LIVE.fetch_add(1, Relaxed);
        LIVE_BYTES.fetch_add(block.size(), Relaxed);
        // SAFETY: the caller's own promise.
        unsafe { System.alloc(block) }
    }
    unsafe fn dealloc(&self, at: *mut u8, block: Block) {
        LIVE.fetch_sub(1, Relaxed);
        LIVE_BYTES.fetch_sub(block.size(), Relaxed);
        // SAFETY: the caller's own promise.
        unsafe { System.dealloc(at, block) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Runs `f`, and says what it allocated and what of that is still held.
fn count<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let before =
        [&BLOCKS, &LIVE, &LIVE_BYTES].map(|a| a.load(Relaxed));
    let made = f();
    let after =
        [&BLOCKS, &LIVE, &LIVE_BYTES].map(|a| a.load(Relaxed));
    println!(
        "{name}: {} allocations, holds {:+} more, {:+} bytes",
        after[0] - before[0],
        after[1] as isize - before[1] as isize,
        after[2] as isize - before[2] as isize,
    );
    made
}

fn paragraphs<P: Paragraphs>(name: &str, fonts: &mut Fonts) {
    println!("{name}: {} bytes", size_of::<Editor<P>>());
    let mut editor =
        count("  made", || Editor::<P>::new(SHORT, None));
    count("  laid out", || editor.lay_out_all(fonts));
    editor.caret = SHORT.len();
    for typed in ["  first letter", "  second", "  third"] {
        count(typed, || {
            let touched = editor.insert("s");
            editor.lay_out(fonts, touched);
        });
    }
}

fn main() {
    println!("a layout: {} bytes", size_of::<parley::Layout<()>>());
    let mut fonts = Fonts::default();
    drop(shape(&mut fonts, SHORT, None));
    paragraphs::<Listed>("listed", &mut fonts);
    paragraphs::<FirstInline>("first inline", &mut fonts);

    println!(
        "parley's: {} bytes",
        size_of::<parley::PlainEditor<()>>()
    );
    let mut editor = count("  made", || plain(SHORT, None));
    count("  laid out", || {
        editor.refresh_layout(&mut fonts.fonts, &mut fonts.layouts);
    });
    let mut driver =
        editor.driver(&mut fonts.fonts, &mut fonts.layouts);
    driver.move_to_text_end();
    for typed in ["  first letter", "  second", "  third"] {
        count(typed, || driver.insert_or_replace_selection("s"));
    }

    let mut system = scenery_text::FontSystem::default();
    drop(whole(&mut system, SHORT, None));
    println!(
        "scenery_text's layout: {} bytes",
        size_of::<scenery_text::PreparedText>()
    );
    count("  laid out", || whole(&mut system, SHORT, None));

    text_nodes("1,000 short labels", |at| format!("Item {at}"));
    text_nodes("1,000 texts wrapped to three lines", |at| {
        format!("{at} {}", "the quick brown fox ".repeat(5))
    });
}

/// What a `Ui` holds for a thousand `Text` nodes, laid out and recorded.
fn text_nodes(name: &str, text: impl Fn(usize) -> String) {
    let mut ui = Ui::new();
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(300.0, 800.0), 1.0);
    let root = ui.content(window);
    ui.frame(Duration::ZERO);
    count(name, || {
        let texts = div().children((0..1_000).map(text));
        ui.mount(root, texts).expect("the root is there");
        ui.frame(Duration::ZERO);
    });
}
