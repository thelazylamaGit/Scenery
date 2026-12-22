//! The momentum phase of a scroll on macOS.
//!
//! AppKit reports two phases on a scroll event: the fingers' on the
//! touchpad, and the momentum's the window server scrolls on with after
//! they lift. winit folds the two into one, so momentum arrives as a
//! second gesture. A monitor reads both phases of each scroll event before
//! winit sees it, and the host reads them back for the same event (as
//! zgui's `zgui-platform-winit` does).

use std::cell::Cell;
use std::ptr::NonNull;
use std::sync::Once;

use block2::RcBlock;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventPhase};
use scenery_ui::ScrollPhase;
use winit::event::MouseScrollDelta;

/// The phases and deltas of one scroll event, as AppKit reported them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reading {
    /// The fingers' phase.
    phase: NSEventPhase,
    /// The momentum's phase, after the fingers lift.
    momentum: NSEventPhase,
    /// The delta across, in points.
    x: f64,
    /// The delta down, in points.
    y: f64,
}

thread_local! {
    /// The last scroll event AppKit dispatched on this thread.
    static LAST: Cell<Option<Reading>> = const { Cell::new(None) };
}

/// How far apart two deltas may be and be the same, in points: winit
/// gives them in physical pixels, and converting back isn't exact.
const SAME: f64 = 0.01;

/// Starts reading the phases of scroll events, once for the application.
///
/// The monitor runs as AppKit receives a scroll event, before the view
/// does, and hands the event on unchanged.
pub(crate) fn install() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let handler =
            RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
                // SAFETY: AppKit hands the monitor a live event for the
                // length of the call.
                let held = unsafe { event.as_ref() };
                LAST.set(Some(Reading {
                    phase: held.phase(),
                    momentum: held.momentumPhase(),
                    x: held.scrollingDeltaX(),
                    y: held.scrollingDeltaY(),
                }));
                event.as_ptr()
            });
        // SAFETY: the handler returns the event it was given, as a local
        // monitor must.
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::ScrollWheel,
                &handler,
            )
        };
        // It stands for the life of the application.
        std::mem::forget(monitor);
    });
}

/// Where in a gesture a scroll winit reported as `delta`, in a window of
/// `scale`, is, by what AppKit reported for the same event; `None` for a
/// notch, or when the last reading was of another event.
pub(crate) fn phase(
    delta: MouseScrollDelta,
    scale: f64,
) -> Option<ScrollPhase> {
    let MouseScrollDelta::PixelDelta(pixels) = delta else {
        return None;
    };
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let reading = LAST.get()?;
    let same = (pixels.x / scale - reading.x).abs() < SAME
        && (pixels.y / scale - reading.y).abs() < SAME;
    same.then(|| translate(reading.phase, reading.momentum))
        .flatten()
}

/// The phase of a scroll AppKit reported with the fingers' `phase` and
/// the `momentum`'s, or `None` when neither says.
fn translate(
    phase: NSEventPhase,
    momentum: NSEventPhase,
) -> Option<ScrollPhase> {
    let ends = NSEventPhase::Ended | NSEventPhase::Cancelled;
    let moves = NSEventPhase::Changed | NSEventPhase::Stationary;
    if momentum.intersects(ends) {
        Some(ScrollPhase::Ended)
    } else if momentum.intersects(NSEventPhase::Began | moves) {
        Some(ScrollPhase::Momentum)
    } else if phase
        .intersects(NSEventPhase::MayBegin | NSEventPhase::Began)
    {
        Some(ScrollPhase::Started)
    } else if phase.intersects(moves) {
        Some(ScrollPhase::Moved)
    } else if phase.intersects(ends) {
        Some(ScrollPhase::Ended)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use winit::dpi::PhysicalPosition;

    use super::*;

    #[test]
    fn the_fingers_start_a_gesture_and_the_system_coasts_it() {
        let none = NSEventPhase::None;
        let fingers = [
            (NSEventPhase::MayBegin, ScrollPhase::Started),
            (NSEventPhase::Began, ScrollPhase::Started),
            (NSEventPhase::Changed, ScrollPhase::Moved),
            (NSEventPhase::Ended, ScrollPhase::Ended),
        ];
        for (phase, ours) in fingers {
            assert_eq!(translate(phase, none), Some(ours));
        }
        let momentum = [
            (NSEventPhase::Began, ScrollPhase::Momentum),
            (NSEventPhase::Changed, ScrollPhase::Momentum),
            (NSEventPhase::Ended, ScrollPhase::Ended),
        ];
        for (phase, ours) in momentum {
            assert_eq!(translate(none, phase), Some(ours));
        }
        assert_eq!(translate(none, none), None);
    }

    #[test]
    fn a_reading_of_another_event_is_not_used() {
        let pixels = MouseScrollDelta::PixelDelta(
            PhysicalPosition::new(0.0, 20.0),
        );
        LAST.set(Some(Reading {
            phase: NSEventPhase::None,
            momentum: NSEventPhase::Changed,
            x: 0.0,
            y: 10.0,
        }));
        assert_eq!(phase(pixels, 2.0), Some(ScrollPhase::Momentum));
        assert_eq!(phase(pixels, 1.0), None, "20 points is another");
        let notch = MouseScrollDelta::LineDelta(0.0, 1.0);
        assert_eq!(phase(notch, 2.0), None);
    }
}
