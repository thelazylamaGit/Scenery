//! Sorting algorithms: `BAR_COUNT` bars, coloured by height, are shuffled
//! and sorted by each algorithm in turn.
//!
//! The file reads top to bottom in four parts:
//!
//! 1. **Settings**, and the algorithms to show.
//! 2. **Layout:** where a bar stands and how tall it is.
//! 3. **The scene.** A sort plays as a list of steps, `STEP` apart, like
//!    Motion Canvas's `sequence` or Manim's `LaggedStart`. Each [`Bars`]
//!    method adds the step it shows: compared and read bars light up and
//!    play a note whose pitch follows their height, swapped bars slide to
//!    each other's slots, and moved bars drop into the buffer row below
//!    the main one, or back. A swap or move shows together with the
//!    comparison or read that decided it. Steps don't wait for slides or
//!    fades to finish; a bar that moves again mid-slide turns towards its
//!    new place from wherever it is.
//! 4. **The algorithms.** Ordinary Rust that sorts by calling those
//!    [`Bars`] methods. They know nothing about animation.
//!
//! The sorts run once, while the scene is built. Playback only samples the
//! finished timeline, which is why scrubbing backwards works. Sound plays
//! only while time moves forwards.
//!
//! To add an algorithm, write a `fn(&mut Bars)` at the end of the file and
//! add it to [`ALGORITHMS`].

use Loc::{Buffer, Main};
use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::Animate;
use scenery_motiongfx::audio::Instrument;
use scenery_motiongfx::audio::fundsp::prelude32::{
    adsr_live, sine_hz,
};
use scenery_motiongfx::canvas::{
    Animation, Color, CompiledScene, Handle, Point, Rectangle, Scene,
    Text, anchor,
    colors::{WHITE, hsl},
};
use scenery_motiongfx::{all, flow, wait};
use std::time::Duration;
use vello_winit_example::Window;

// region: Settings

/// Number of bars; any positive count works.
const BAR_COUNT: usize = 64;
/// Seed for the shuffles, so every run shows the same choreography.
const SEED: u64 = 0x5EED;

/// Width the bars spread across, in canvas units.
const SPREAD: f64 = 1200.0;
/// Distance between the centres of neighbouring bars.
const PITCH: f64 = SPREAD / BAR_COUNT as f64;
/// Width of one bar; the rest of the pitch is the gap between bars.
const BAR_WIDTH: f64 = PITCH * 0.75;
/// The bars' row while no buffer row is shown (y points up, 0 is the
/// window's centre).
const FULL_ROW: RowLayout = RowLayout {
    baseline: -310.0,
    max_height: 540.0,
};
/// The main row while the buffer row is shown below it.
const MAIN_ROW: RowLayout = RowLayout {
    baseline: -10.0,
    max_height: 260.0,
};
/// The buffer row, below the main one.
const BUFFER_ROW: RowLayout = RowLayout {
    baseline: -310.0,
    max_height: 260.0,
};

/// Time between the steps of a sort. A step is a comparison or read, with
/// the swap or move it decided, so this sets how long each sort takes.
const STEP: Duration = ms(20);
/// How long a swapped or moved bar takes to reach its new place. Slides run
/// alongside the steps, so this doesn't lengthen the sort.
const MOVE_TIME: Duration = ms(100);
/// How long a bar takes to turn white when it is compared or read.
const LIGHT_TIME: Duration = ms(40);
/// How long it then takes to fade back to its own colour, leaving a short
/// trail behind the comparisons.
const FADE_TIME: Duration = ms(100);
/// How long the rows take to make room for the buffer row, and to close
/// it again.
const SPLIT_TIME: Duration = ms(500);
/// How long the bars take to scatter before each sort.
const SHUFFLE_TIME: Duration = ms(800);
/// Pause before each sort starts.
const PAUSE_BEFORE: Duration = ms(500);
/// Time between flashes as the sorted bars light up left to right.
const SWEEP_STEP: Duration = ms(15);
/// Pause to admire the sorted bars before moving on.
const PAUSE_AFTER: Duration = ms(600);

/// How long each lit bar's note is held. Several notes overlap; each rings
/// out on its own.
const NOTE_TIME: Duration = ms(80);
/// Notes of the major pentatonic scale, in semitones above the octave's
/// first note. Any two of them sound pleasant together.
const PENTATONIC: [u8; 5] = [0, 2, 4, 7, 9];
/// The shortest bar's note: C3, as a MIDI note number.
const LOWEST_NOTE: u8 = 48;
/// How many scale notes the bars span (three octaves).
const SCALE_NOTES: usize = 15;
/// Each note's peak level. Many notes overlap, so this stays low.
const VOLUME: f32 = 0.1;

/// The algorithms to show, in order: the name shown while each runs, the
/// function (written at the end of the file), and whether it moves values
/// to the scratch buffer.
const ALGORITHMS: &[(&str, Sort, Rows)] = &[
    ("Bubble sort", bubble_sort, Rows::One),
    ("Selection sort", selection_sort, Rows::One),
    ("Insertion sort", insertion_sort, Rows::One),
    ("Comb sort", comb_sort, Rows::One),
    ("Quick sort", quick_sort, Rows::One),
    ("Bitonic sort", bitonic_sort, Rows::One),
    ("Radix sort (MSD)", radix_msd_sort, Rows::One),
    ("Merge sort", merge_sort, Rows::WithBuffer),
    ("Counting sort", counting_sort, Rows::WithBuffer),
    ("Radix sort (LSD, base 4)", radix_lsd_sort, Rows::WithBuffer),
];

// endregion

// region: Algorithms

/// A small, seedable pseudo-random generator
struct SplitMix64(u64);

impl SplitMix64 {
    /// Fisher–Yates shuffle: every ordering is (almost exactly) equally
    /// likely.
    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            // The generator's next output.
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            // The result is at most `i`, so converting back to `usize`
            // can't truncate.
            let j = (z % (i as u64 + 1)) as usize;
            items.swap(i, j);
        }
    }
}

/// A sorting algorithm: it sorts the main row of [`Bars`].
type Sort = fn(&mut Bars);

/// Sweeps adjacent pairs, swapping those out of order; each sweep carries
/// the largest remaining value to the end. Stops after a sweep with no
/// swaps.
fn bubble_sort(a: &mut Bars) {
    for end in (1..a.len()).rev() {
        let mut swapped = false;
        for i in 0..end {
            if a.less(i + 1, i) {
                a.swap(i, i + 1);
                swapped = true;
            }
        }
        if !swapped {
            break;
        }
    }
}

/// Scans for the smallest remaining value and swaps it into the next slot.
fn selection_sort(a: &mut Bars) {
    for i in 0..a.len() {
        let mut smallest = i;
        for j in i + 1..a.len() {
            if a.less(j, smallest) {
                smallest = j;
            }
        }
        a.swap(i, smallest);
    }
}

/// Takes each value in turn and swaps it left past the larger values
/// before it.
fn insertion_sort(a: &mut Bars) {
    for i in 1..a.len() {
        let mut j = i;
        while j > 0 && a.less(j, j - 1) {
            a.swap(j, j - 1);
            j -= 1;
        }
    }
}

/// Bubble sort with a shrinking gap: compares values `gap` slots apart and
/// swaps those out of order, so small values near the end jump forward
/// instead of creeping one slot per sweep. The gap starts at the length and
/// shrinks by about 1.3 each sweep; at 1 it is a bubble sort, and it stops
/// after a sweep with no swaps.
fn comb_sort(a: &mut Bars) {
    let mut gap = a.len();
    let mut swapped = true;
    while gap > 1 || swapped {
        // Dividing by 1.3 works well in practice; integer maths avoids
        // rounding a float back to a slot count.
        gap = (gap * 10 / 13).max(1);
        swapped = false;
        // Saturating, so an empty array has no pairs instead of
        // underflowing.
        for i in 0..a.len().saturating_sub(gap) {
            if a.less(i + gap, i) {
                a.swap(i, i + gap);
                swapped = true;
            }
        }
    }
}

/// Picks the last value of a range as the pivot, moves everything no
/// larger than it to its left, puts it between the two groups, and sorts
/// each group the same way.
fn quick_sort(a: &mut Bars) {
    let len = a.len();
    quick_sort_range(a, 0, len);
}

/// Sorts main slots `lo..hi` and leaves the rest alone.
fn quick_sort_range(a: &mut Bars, lo: usize, hi: usize) {
    if hi - lo <= 1 {
        return;
    }
    let pivot = partition(a, lo, hi);
    quick_sort_range(a, lo, pivot);
    quick_sort_range(a, pivot + 1, hi);
}

/// Splits main slots `lo..hi` around the last one's value and returns the
/// pivot's final slot.
fn partition(a: &mut Bars, lo: usize, hi: usize) -> usize {
    let pivot = hi - 1;
    // The next slot for a value no larger than the pivot.
    let mut store = lo;
    for j in lo..pivot {
        if !a.less(pivot, j) {
            a.swap(store, j);
            store += 1;
        }
    }
    a.swap(store, pivot);
    store
}

/// Sorts the two halves in opposite directions, then merges them. A merge
/// compares pairs a fixed distance apart, so every comparison is chosen in
/// advance and never depends on the values. That is why it runs well on
/// parallel hardware. Splitting at the largest power of two below the
/// length lets it sort any length, not just powers of two.
fn bitonic_sort(a: &mut Bars) {
    let len = a.len();
    bitonic_sort_range(a, 0, len, true);
}

/// Sorts main slots `lo..hi` ascending or descending and leaves the rest
/// alone.
fn bitonic_sort_range(
    a: &mut Bars,
    lo: usize,
    hi: usize,
    ascending: bool,
) {
    if hi - lo <= 1 {
        return;
    }
    let mid = lo + (hi - lo) / 2;
    // Opposite directions make the whole range rise then fall (or fall
    // then rise), which is the shape a bitonic merge sorts.
    bitonic_sort_range(a, lo, mid, !ascending);
    bitonic_sort_range(a, mid, hi, ascending);
    bitonic_merge(a, lo, hi, ascending);
}

/// Sorts main slots `lo..hi`, which rise then fall (or the reverse), in
/// the given direction.
fn bitonic_merge(
    a: &mut Bars,
    lo: usize,
    hi: usize,
    ascending: bool,
) {
    let len = hi - lo;
    if len <= 1 {
        return;
    }
    // The largest power of two below `len`: half of it when `len` is
    // itself a power of two.
    let gap = 1 << (len - 1).ilog2();
    for i in lo..hi - gap {
        let j = i + gap;
        let out_of_order = if ascending {
            a.less(j, i)
        } else {
            a.less(i, j)
        };
        if out_of_order {
            a.swap(i, j);
        }
    }
    bitonic_merge(a, lo, lo + gap, ascending);
    bitonic_merge(a, lo + gap, hi, ascending);
}

/// Sorts by binary digit, starting from the highest bit any value uses:
/// values with that bit clear go left, values with it set go right, and
/// each side is then sorted by the next bit down. It never compares two
/// values, only reads their bits.
fn radix_msd_sort(a: &mut Bars) {
    // Read every value to find the largest: bits above its highest set
    // bit are clear everywhere.
    let len = a.len();
    let largest = (0..len).map(|slot| a.read(Main(slot))).max();
    let Some(top_bit) = largest.and_then(usize::checked_ilog2) else {
        return; // Empty, or all zeros: already sorted.
    };
    radix_msd_range(a, 0, len, top_bit);
}

/// Sorts main slots `lo..hi` by `bit` and the bits below it, and leaves the
/// rest alone.
fn radix_msd_range(a: &mut Bars, lo: usize, hi: usize, bit: u32) {
    if hi - lo <= 1 {
        return;
    }
    let mask = 1 << bit;
    // `lo..zeros` holds values with the bit clear and `ones..hi` values
    // with it set. Each read shrinks the unread middle by one slot.
    let mut zeros = lo;
    let mut ones = hi;
    while zeros < ones {
        if a.read(Main(zeros)) & mask == 0 {
            zeros += 1;
        } else {
            ones -= 1;
            // The unread value from `ones` now waits at `zeros`, to be
            // read next.
            a.swap(zeros, ones);
        }
    }
    if bit > 0 {
        radix_msd_range(a, lo, zeros, bit - 1);
        radix_msd_range(a, zeros, hi, bit - 1);
    }
}

/// Sorts each half, then merges the two sorted halves: it repeatedly moves
/// the smaller of their first values into the buffer, then moves the
/// merged run back. Equal values keep their order, so the sort is stable.
fn merge_sort(a: &mut Bars) {
    let len = a.len();
    merge_sort_range(a, 0, len);
}

/// Sorts main slots `lo..hi` and leaves the rest alone.
fn merge_sort_range(a: &mut Bars, lo: usize, hi: usize) {
    if hi - lo <= 1 {
        return;
    }
    let mid = lo + (hi - lo) / 2;
    merge_sort_range(a, lo, mid);
    merge_sort_range(a, mid, hi);
    // The first value not yet merged from each half.
    let mut left = lo;
    let mut right = mid;
    for slot in lo..hi {
        // Taking the left value on a tie keeps the sort stable.
        let take_left =
            right == hi || (left < mid && !a.less(right, left));
        let from = if take_left { &mut left } else { &mut right };
        a.move_value(Main(*from), Buffer(slot));
        *from += 1;
    }
    for slot in lo..hi {
        a.move_value(Buffer(slot), Main(slot));
    }
}

/// Counts how many times each value appears, which gives each value's
/// first slot in the sorted order, then moves every value, in order, into
/// the next free slot for it. It never compares two values; it needs one
/// counter per value up to the largest.
fn counting_sort(a: &mut Bars) {
    sort_by_key_counts(a, |value| value);
}

/// Counting sort on one base-4 digit at a time, from the lowest. Each pass
/// fills four buckets, one per digit, side by side in the row.
/// Because each pass is stable, values with the same digit stay in the
/// order the lower digits set, so after the highest digit's pass the row
/// is sorted.
fn radix_lsd_sort(a: &mut Bars) {
    const RADIX: usize = 4;
    // The place value of the digit this pass sorts by: 1, 4, 16, ...
    let mut place = 1;
    loop {
        // Each pass reads every value anyway, so it also finds the largest
        // instead of a separate sweep before the first pass.
        let max =
            sort_by_key_counts(a, |value| value / place % RADIX);
        match place.checked_mul(RADIX) {
            Some(next) if next <= max => place = next,
            // `max` has no digit above this one.
            _ => break,
        }
    }
}

/// Rearranges the main row so keys ascend, keeping values with equal keys
/// in their current order, and returns the largest value (0 if there are
/// none).
///
/// Counts each key while moving every value into the buffer, which gives
/// each key's first slot. Then it moves every value back, in order, into
/// its key's next free slot.
fn sort_by_key_counts(
    a: &mut Bars,
    key: impl Fn(usize) -> usize,
) -> usize {
    // One counter per key up to the largest seen so far, so the counting
    // sweep needs no earlier sweep to find the largest key.
    let mut next_slot = Vec::new();
    let mut max = 0;
    for slot in 0..a.len() {
        let value = a.read(Main(slot));
        max = max.max(value);
        let value_key = key(value);
        if value_key >= next_slot.len() {
            next_slot.resize(value_key + 1, 0);
        }
        next_slot[value_key] += 1;
        a.move_value(Main(slot), Buffer(slot));
    }
    // Each key's first slot comes after every smaller key's values.
    let mut start = 0;
    for count in &mut next_slot {
        let key_total = *count;
        *count = start;
        start += key_total;
    }
    for slot in 0..a.len() {
        let bucket = &mut next_slot[key(a.read(Buffer(slot)))];
        a.move_value(Buffer(slot), Main(*bucket));
        *bucket += 1;
    }
    max
}

// endregion

// region: Layout

/// A row of bars: where their bottom edge sits and how tall the tallest is.
#[derive(Clone, Copy)]
struct RowLayout {
    baseline: f64,
    max_height: f64,
}

impl RowLayout {
    /// The middle of `slot`'s bottom edge, where its bar is anchored. The
    /// middle slot sits at x = 0.
    fn base(self, slot: usize) -> Point {
        let x =
            (slot as f64 - (BAR_COUNT as f64 - 1.0) / 2.0) * PITCH;
        Point::new(x, self.baseline)
    }

    /// Height of the bar for `value` (`0..BAR_COUNT`); the smallest is
    /// still visible.
    fn height(self, value: usize) -> f64 {
        (value + 1) as f64 / BAR_COUNT as f64 * self.max_height
    }
}

/// Which rows a sort shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rows {
    /// Only the main row, at full height.
    One,
    /// The main row, shrunk to make room for the scratch buffer's row
    /// below it.
    WithBuffer,
}

impl Rows {
    /// The main row's layout.
    fn main_row(self) -> RowLayout {
        match self {
            Rows::One => FULL_ROW,
            Rows::WithBuffer => MAIN_ROW,
        }
    }
}

/// Note for `value`: taller bars play higher notes of the pentatonic
/// scale. With more bars than scale notes, neighbouring values share one.
fn bar_note(value: usize) -> u8 {
    let degree = value * SCALE_NOTES / BAR_COUNT;
    // `degree` is below `SCALE_NOTES`, so the octave fits in a `u8`.
    let octave = (degree / PENTATONIC.len()) as u8;
    LOWEST_NOTE + 12 * octave + PENTATONIC[degree % PENTATONIC.len()]
}

// endregion

// region: Scene

/// A place that holds one value: a slot of the main row, or of the scratch
/// buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loc {
    Main(usize),
    Buffer(usize),
}

/// The values being sorted and the bars that show them. Sorts call
/// [`less`](Self::less), [`read`](Self::read), [`swap`](Self::swap) and
/// [`move_value`](Self::move_value), and each call adds the step that
/// shows it.
struct Bars {
    instrument: Instrument,
    /// Bar `v` shows value `v`: 0 is the shortest, `BAR_COUNT - 1` the
    /// tallest. So a value also names its bar.
    bars: Vec<Handle<Rectangle>>,
    /// The value in each main-row slot; `None` while it is in the buffer.
    main: Vec<Option<usize>>,
    /// The scratch buffer, as long as the main row and empty between sorts.
    buffer: Vec<Option<usize>>,
    /// Whether the buffer row is shown.
    rows: Rows,
    /// The current sort's steps, played `STEP` apart.
    steps: Vec<Animation>,
    /// The last comparison or read, held back until the next step: the swap
    /// or move it decides joins it.
    deciding: Option<Animation>,
}

impl Bars {
    /// Adds the bars to `scene`, sorted, playing their notes on
    /// `instrument`.
    fn new(scene: &mut Scene, instrument: Instrument) -> Self {
        let bars = (0..BAR_COUNT)
            .map(|value| {
                // Hue follows height, so sorted bars form a rainbow.
                let color = hsl(
                    360.0 * value as f32 / BAR_COUNT as f32,
                    1.0,
                    0.5,
                );
                // Anchored at the bottom, so a bar's position depends only
                // on its slot and its height grows up from the baseline.
                scene.add(
                    Rectangle::new(BAR_WIDTH, FULL_ROW.height(value))
                        .anchor(anchor::BOTTOM)
                        .position(FULL_ROW.base(value))
                        .fill(color),
                )
            })
            .collect();
        Self {
            instrument,
            bars,
            main: (0..BAR_COUNT).map(Some).collect(),
            buffer: vec![None; BAR_COUNT],
            rows: Rows::One,
            steps: Vec::new(),
            deciding: None,
        }
    }

    /// The place `at`, to change what it holds.
    fn slot(&mut self, at: Loc) -> &mut Option<usize> {
        match at {
            Main(slot) => &mut self.main[slot],
            Buffer(slot) => &mut self.buffer[slot],
        }
    }

    /// The value at `at`.
    ///
    /// # Panics
    ///
    /// If `at` is empty because its value was moved away.
    #[track_caller]
    fn value(&self, at: Loc) -> usize {
        let value = match at {
            Main(slot) => self.main[slot],
            Buffer(slot) => self.buffer[slot],
        };
        // Not `unwrap_or_else`: a closure would report its own line
        // instead of the sort's.
        let Some(value) = value else {
            panic!("{at:?} is empty");
        };
        value
    }

    /// Lights bar `value` and plays its note. A bar lit again mid-fade
    /// lights up from there and still fades back to its colour; notes
    /// always ring out.
    fn flash(&self, value: usize) -> Animation {
        all([
            self.bars[value]
                .fill()
                .to(WHITE)
                .over(LIGHT_TIME)
                .back()
                .over(FADE_TIME)
                .interrupt(),
            self.instrument.note(bar_note(value)).over(NOTE_TIME),
        ])
    }

    /// Slides bar `value` to `to`. A bar moved again mid-slide turns
    /// towards its new place from wherever it is.
    fn slide(&self, value: usize, to: Loc) -> Animation {
        let base = match to {
            Main(slot) => self.rows.main_row().base(slot),
            Buffer(slot) => BUFFER_ROW.base(slot),
        };
        self.bars[value].position().to(base).interrupt()
    }

    /// Moves every bar to its slot and height in the current rows, over
    /// `duration`. Only between sorts, while the buffer is empty.
    fn relayout(&self, duration: Duration) -> Animation {
        let row = self.rows.main_row();
        all(self.main.iter().enumerate().map(|(slot, &value)| {
            let value =
                value.expect("the buffer is empty between sorts");
            let rect = &self.bars[value];
            all([
                rect.position().to(row.base(slot)).over(duration),
                rect.height().to(row.height(value)).over(duration),
            ])
        }))
    }

    /// Adds a comparison or read. It waits for the next step, in case that
    /// is the swap or move it decides.
    fn look(&mut self, animation: Animation) {
        self.steps.extend(self.deciding.replace(animation));
    }

    /// Adds a swap or move, in the same step as the comparison or read
    /// that decided it, if any.
    fn act(&mut self, animation: Animation) {
        let step = match self.deciding.take() {
            Some(look) => all([look, animation]),
            None => animation,
        };
        self.steps.push(step);
    }
}

/// Sorts call these, and each call adds the step that shows it. The
/// scratch buffer is as long as the main row and empty between sorts.
impl Bars {
    /// Number of slots in the main row, and in the buffer.
    fn len(&self) -> usize {
        self.main.len()
    }

    /// Whether the value in main slot `i` is smaller than the one in `j`.
    /// Lights both.
    #[track_caller]
    fn less(&mut self, i: usize, j: usize) -> bool {
        let (a, b) = (self.value(Main(i)), self.value(Main(j)));
        self.look(all([self.flash(a), self.flash(b)]));
        a < b
    }

    /// The value at `at`, to use as a key: its digits, or which counter it
    /// adds to. Lights it.
    #[track_caller]
    fn read(&mut self, at: Loc) -> usize {
        let value = self.value(at);
        self.look(self.flash(value));
        value
    }

    /// Swaps main slots `i` and `j`: their bars slide to each other's
    /// slots.
    #[track_caller]
    fn swap(&mut self, i: usize, j: usize) {
        // Nothing moves, and a bar can't slide to two places at once.
        if i == j {
            return;
        }
        self.main.swap(i, j);
        let (a, b) = (self.value(Main(i)), self.value(Main(j)));
        self.act(all([
            self.slide(a, Main(i)),
            self.slide(b, Main(j)),
        ]));
    }

    /// Moves the value at `from` to the empty place `to`, and its bar with
    /// it.
    ///
    /// # Panics
    ///
    /// If `from` is empty or `to` isn't, or if `to` is in the buffer and
    /// the sort isn't listed in [`ALGORITHMS`] with `Rows::WithBuffer`.
    #[track_caller]
    fn move_value(&mut self, from: Loc, to: Loc) {
        assert!(
            self.rows == Rows::WithBuffer || matches!(to, Main(_)),
            "this sort uses the buffer; list it with `Rows::WithBuffer`"
        );
        let Some(value) = self.slot(from).take() else {
            panic!("{from:?} is empty");
        };
        let slot = self.slot(to);
        assert!(slot.is_none(), "{to:?} is not empty");
        *slot = Some(value);
        let slide = self.slide(value, to);
        // A comparison or read that decided this move already lit the bar.
        if self.deciding.is_some() {
            self.act(slide);
        } else {
            self.act(all([slide, self.flash(value)]));
        }
    }
}

/// Builds the scene, playing each lit bar's note on `instrument`.
pub fn build_animation(instrument: &Instrument) -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(Color::from_rgb8(12, 15, 23));
    // Every move uses these unless it says otherwise. Ease-out starts at
    // full speed: an interrupted slide restarts its curve, so with an
    // ease-in curve a bar that keeps moving would barely move until its
    // last step, then rush the whole way.
    scene.defaults(MOVE_TIME, ease::cubic::ease_out);

    let title = scene.add(
        Text::new("Shuffling")
            .position((-SPREAD / 2.0, 320.0))
            .font_size(28.0)
            .fill(WHITE),
    );
    scene.add(
        Text::new(format!("{BAR_COUNT} bars"))
            .position((-SPREAD / 2.0, 288.0))
            .font_size(14.0)
            .fill(WHITE),
    );

    let mut rng = SplitMix64(SEED);
    let mut bars = Bars::new(&mut scene, instrument.clone());
    let mut steps = Vec::new();
    for &(name, sort, rows) in ALGORITHMS {
        // Scatter the bars into a new order.
        rng.shuffle(&mut bars.main);
        steps.push(title.set_content("Shuffling"));
        steps.push(bars.relayout(SHUFFLE_TIME));
        steps.push(title.set_content(name));

        // Sorts that use the scratch buffer show it as a row below the
        // main one while they run.
        let split = rows == Rows::WithBuffer;
        if split {
            bars.rows = Rows::WithBuffer;
            steps.push(bars.relayout(SPLIT_TIME));
        }
        steps.push(wait(PAUSE_BEFORE));

        sort(&mut bars);
        // The last comparison may still be waiting for a swap.
        bars.steps.extend(bars.deciding.take());
        steps.push(flow(STEP, std::mem::take(&mut bars.steps)));
        debug_assert!(
            bars.main.iter().copied().eq((0..BAR_COUNT).map(Some)),
            "{name} left the bars unsorted"
        );

        if split {
            bars.rows = Rows::One;
            steps.push(bars.relayout(SPLIT_TIME));
        }

        // Light the sorted bars left to right: a climb up the scale.
        steps.push(wait(ms(200)));
        let sweep = (0..BAR_COUNT).map(|value| bars.flash(value));
        steps.push(flow(SWEEP_STEP, sweep));
        steps.push(wait(PAUSE_AFTER));
    }
    scene.compile(steps)
}

// endregion

/// A soft sine: a quick attack, then it settles to 40% while held and
/// fades over 100 ms once released. Scaled down because many notes
/// overlap.
pub fn sine_instrument() -> Instrument {
    Instrument::synth(|hz| {
        VOLUME * (sine_hz(hz) * adsr_live(0.005, 0.05, 0.4, 0.1))
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    Window::new("MotionGfx | Sorting", (1280.0, 720.0))
        .audio()
        .run(build_animation(&sine_instrument()))?;
    Ok(())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation(&sine_instrument()));
}
