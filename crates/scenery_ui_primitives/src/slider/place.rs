//! Where things are along a slider.
//!
//! Thumbs may take room of the track, so that all of them fit on it however
//! close their values are. How much is a stylesheet's to say, in
//! `--slider-thumb-room`. Everything follows from one rule: of a track `L`
//! long with `N` thumbs taking `r` each, what is a fraction `p` of the way
//! is at `p * (L - N * r)`, and past the room of the thumbs before it.

use scenery_ui::style::{Calc, Extent, IntoValue, Value, pct, var};

/// The room of one thumb.
fn room() -> Calc {
    var("slider-thumb-room").into()
}

/// What the track has on each side of its content, which is what is left
/// for values to go along.
pub(super) fn track_padding(thumbs: usize) -> Calc {
    room() * (thumbs as f64 / 2.0)
}

/// A place along a slider, whatever its length.
#[derive(Clone, Copy)]
pub(super) struct Place {
    /// How much of the whole length.
    whole: f64,
    /// And how many thumbs' room from there; `None` if it never has any.
    rooms: Option<f64>,
}

impl Place {
    pub(super) const START: Self = Self::plain(0.0);
    pub(super) const END: Self = Self::plain(1.0);

    const fn plain(whole: f64) -> Self {
        Self { whole, rooms: None }
    }

    /// The middle of thumb `at` of `thumbs`, a `fraction` of the way.
    pub(super) fn thumb(
        fraction: f64,
        at: usize,
        thumbs: usize,
    ) -> Self {
        Self::among(fraction, at as f64 + 0.5, thumbs)
    }

    /// What isn't a thumb: between those before and after it.
    pub(super) fn mark(fraction: f64, thumbs: usize) -> Self {
        Self::among(fraction, thumbs as f64 / 2.0, thumbs)
    }

    /// That `fraction` of the way, past the room of `before` thumbs. One
    /// alone takes none.
    fn among(fraction: f64, before: f64, thumbs: usize) -> Self {
        let rooms = before - thumbs as f64 * fraction;
        Self {
            whole: fraction,
            rooms: (thumbs > 1).then_some(rooms),
        }
    }

    /// How far it is from the slider's start.
    pub(super) fn start_inset(self) -> Value<Extent> {
        let whole = pct(self.whole * 100.0);
        match self.rooms {
            Some(rooms) => (whole + room() * rooms).into_value(),
            None => whole.into_value(),
        }
    }

    /// How far it is from the slider's end.
    pub(super) fn end_inset(self) -> Value<Extent> {
        Self {
            whole: 1.0 - self.whole,
            rooms: self.rooms.map(|rooms| -rooms),
        }
        .start_inset()
    }
}

/// A pointer along a slider.
#[derive(Clone, Copy)]
pub(super) struct Pointer {
    /// How far along, as part of the length values go along.
    pub(super) way: f64,
    /// The room of one thumb, as part of that.
    room: f64,
}

impl Pointer {
    /// One that far along a slider that is `length` long, with `thumbs`
    /// and `free` of it left for values. `None` if none is.
    pub(super) fn new(
        at: f64,
        length: f64,
        free: f64,
        thumbs: usize,
    ) -> Option<Self> {
        // Less than a pixel is only one of them having been rounded.
        let taken = length - free;
        let (taken, free) = match taken < 1.0 {
            true => (0.0, length),
            false => (taken, free),
        };
        let room = taken / thumbs as f64;
        let is = Self {
            way: at / free,
            room: room / free,
        };
        is.way.is_finite().then_some(is)
    }

    /// Whether thumbs take room, and so never cover each other.
    pub(super) fn has_room(self) -> bool {
        self.room > 0.0
    }

    /// The fraction at which thumb `at` would have its middle here; past
    /// the ends less than 0, or more than 1.
    pub(super) fn fraction(self, at: usize) -> f64 {
        self.way - (at as f64 + 0.5) * self.room
    }
}
