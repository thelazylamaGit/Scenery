//! The parts of a component that a stylesheet can reach.

use std::fmt;

/// A part of a component, which a stylesheet reaches by a class of the
/// component and the part's name: `.volume::slider-thumb`.
///
/// Those CSS has names for are here. The rest are
/// [`Named`](Self::Named), as a string [converts](From) to, and are
/// reached by `::part(name)`.
///
/// Those that are one of several have their number, from 1. A stylesheet
/// may name one, as in `::slider-thumb(2)`, or all of them, without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Part {
    /// `::slider-track`: what a slider's thumbs move along.
    SliderTrack,
    /// `::slider-fill`: what of the track is filled.
    SliderFill,
    /// `::slider-fill-over`: the rest of the track.
    SliderFillOver,
    /// `::slider-thumb`: what is dragged.
    SliderThumb(u16),
    /// `::slider-segment`: a stretch of the track between its ends and
    /// its thumbs, the first being from the start to the first thumb.
    SliderSegment(u16),
    /// `::slider-tick`: a mark along the track.
    SliderTick,
    /// `::slider-tick-label`: the text of one.
    SliderTickLabel,
    /// `::checkmark`: what shows in a checkbox that is ticked, or by the
    /// option of a select that is chosen.
    Checkmark,
    /// `::picker(select)`: what opens from a select, with its options.
    Picker,
    /// `::picker-icon`: what in a select's button says that it opens.
    PickerIcon,
    /// `::tooltip`: what shows while a control has interest, from its
    /// `tooltip`. Any node may have one, and it is in the node's parent.
    Tooltip,
    /// `::part(name)`: one of the component's own.
    Named(&'static str),
}

impl Part {
    /// Whether it is what a selector asks for, whose number is 0 if it is
    /// for all.
    #[doc(hidden)]
    #[must_use]
    pub fn is(self, asked: Self) -> bool {
        match (self, asked) {
            (Self::SliderThumb(_), Self::SliderThumb(0))
            | (Self::SliderSegment(_), Self::SliderSegment(0)) => {
                true
            }
            _ => self == asked,
        }
    }
}

impl From<&'static str> for Part {
    fn from(name: &'static str) -> Self {
        Self::Named(name)
    }
}

/// As a stylesheet names it.
impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SliderTrack => f.write_str("::slider-track"),
            Self::SliderFill => f.write_str("::slider-fill"),
            Self::SliderFillOver => f.write_str("::slider-fill-over"),
            Self::SliderThumb(n) => write!(f, "::slider-thumb({n})"),
            Self::SliderSegment(n) => {
                write!(f, "::slider-segment({n})")
            }
            Self::SliderTick => f.write_str("::slider-tick"),
            Self::SliderTickLabel => {
                f.write_str("::slider-tick-label")
            }
            Self::Checkmark => f.write_str("::checkmark"),
            Self::Picker => f.write_str("::picker(select)"),
            Self::PickerIcon => f.write_str("::picker-icon"),
            Self::Tooltip => f.write_str("::tooltip"),
            Self::Named(name) => write!(f, "::part({name})"),
        }
    }
}
