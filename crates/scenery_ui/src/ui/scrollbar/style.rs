//! What scrollbars look like, unless CSS says otherwise.

use std::time::Duration;

use peniko::Color;

/// How scrollbars look and when they show, for a whole
/// [`Ui`](crate::Ui): set with
/// [`set_scrollbar_style`](crate::Ui::set_scrollbar_style).
///
/// The default is a slim bar that floats over the content, shows while
/// that moves and widens under the pointer.
///
/// CSS changes these for one box and all in it: `scrollbar-color`, and the
/// variables `--scrollbar-thumb-color-hover`,
/// `--scrollbar-track-color-hover`, `--scrollbar-thumb-width`,
/// `--scrollbar-thumb-width-hover`, `--scrollbar-margin`, `--scrollbar-radius` and `--scrollbar-idle`.
/// `scrollbar-width` picks between [`auto`](Self::auto),
/// [`thin`](Self::thin) and no bars, for one box alone.
///
/// # Examples
///
/// Bars that are always there, with a track and arrows while the pointer is
/// over them:
///
/// ```
/// use peniko::Color;
/// use scenery_ui::{
///     ScrollbarLook, ScrollbarStyle, ScrollbarVisibility, Ui,
/// };
///
/// let mut ui = Ui::new();
/// let style = ScrollbarStyle::default();
/// ui.set_scrollbar_style(ScrollbarStyle {
///     visibility: ScrollbarVisibility::Always,
///     hover: ScrollbarLook {
///         track: Color::from_rgba8(128, 128, 128, 48),
///         arrows: true,
///         ..style.hover
///     },
///     ..style
/// });
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarStyle {
    /// When bars show.
    pub visibility: ScrollbarVisibility,
    /// How round the thumb's corners are, in logical pixels. More than half
    /// its width makes it a capsule.
    pub radius: f64,
    /// The size where `scrollbar-width` is `auto`, as it is unless set.
    pub auto: ScrollbarSize,
    /// The size where `scrollbar-width` is `thin`.
    pub thin: ScrollbarSize,
    /// The look while the pointer is elsewhere.
    pub normal: ScrollbarLook,
    /// The look while the pointer is over the bar, or drags it.
    pub hover: ScrollbarLook,
}

impl Default for ScrollbarStyle {
    fn default() -> Self {
        let look = ScrollbarLook {
            // Grey, half seen, shows on a light background and a dark.
            thumb: Color::from_rgba8(128, 128, 128, 150),
            track: Color::TRANSPARENT,
            arrows: false,
        };
        Self {
            visibility: ScrollbarVisibility::default(),
            radius: 999.0,
            auto: ScrollbarSize {
                thumb: 6.0,
                hover_thumb: 8.0,
                margin: 3.0,
            },
            thin: ScrollbarSize {
                thumb: 4.0,
                hover_thumb: 6.0,
                margin: 2.0,
            },
            normal: look,
            hover: look,
        }
    }
}

/// How thick scrollbars are, in logical pixels.
///
/// A bar has room for its thumb at its thickest, with the margin on both
/// sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarSize {
    /// How thick the thumb is.
    pub thumb: f64,
    /// How thick it is while the pointer is over the bar. It grows toward
    /// the content, until it is in the middle of the bar.
    pub hover_thumb: f64,
    /// How far the thumb is from the edge of the box.
    pub margin: f64,
}

/// What scrollbars are drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarLook {
    /// The colour of the thumb, and of the arrows.
    pub thumb: Color,
    /// The colour of what the thumb moves over.
    pub track: Color,
    /// Whether there is an arrow at each end. If only one of a style's two
    /// looks has them, they fade in and out in room that is always kept.
    pub arrows: bool,
}

/// When scrollbars show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollbarVisibility {
    /// While the content moves, and then as long as the pointer is over the
    /// bar or drags it. Hidden, a bar lets the pointer through to the
    /// content.
    WhenScrolling {
        /// How long a bar stays after the content stops, or the
        /// pointer leaves the bar, at least 100 ms.
        idle: Duration,
        /// How long it takes to appear.
        fade_in: Duration,
        /// How long it takes to go.
        fade_out: Duration,
    },
    /// Always.
    Always,
}

impl Default for ScrollbarVisibility {
    fn default() -> Self {
        Self::WhenScrolling {
            idle: Duration::from_millis(800),
            fade_in: Duration::from_millis(100),
            fade_out: Duration::from_millis(250),
        }
    }
}
