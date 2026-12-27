//! What Windows tells a window that winit doesn't hand on: that a setting
//! changed, and that time passes in a loop of its own.
//!
//! Moving or sizing a window by its frame, or opening its menu, keeps the
//! thread in a loop inside `DefWindowProc` until that ends. winit waits for
//! when something is due in its own loop, so nothing is meanwhile, and what
//! moves stops. That loop does hand out timers' messages, so one runs
//! around whatever starts it (as in zgui's `zgui-platform-winit`).

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    KillTimer, SetTimer, WM_NCDESTROY, WM_NCLBUTTONDOWN,
    WM_NCRBUTTONDOWN, WM_SETTINGCHANGE, WM_SYSCOMMAND, WM_TIMER,
};
use winit::event_loop::EventLoopProxy;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::host::Wake;
use crate::preferences;

/// Tells this subclass of the window from others with its procedure.
const ID: usize = 1;

/// Tells the timer from others of the window's.
const TIMER: usize = 0x5ce0;

/// How often it runs, in milliseconds: as often as there is, since Windows
/// makes 10 of anything less.
const INTERVAL: u32 = 1;

/// Wakes the event loop each time the user may have come to ask for less
/// motion, and often while Windows has the thread, for as long as `window`
/// lives.
pub(crate) fn watch(window: &Window, wake: EventLoopProxy<Wake>) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let wake = Box::into_raw(Box::new(wake));
    // SAFETY: the window is live and this thread's, as winit makes and
    // hands it out here. `procedure` gets `wake` for as long as it is
    // installed, and frees it when the window goes.
    let installed = unsafe {
        SetWindowSubclass(
            handle.hwnd.get() as HWND,
            Some(procedure),
            ID,
            wake as usize,
        )
    };
    if installed == 0 {
        // SAFETY: made by `Box::into_raw` above, and given to no one.
        drop(unsafe { Box::from_raw(wake) });
    }
}

/// Sees the window's messages before winit, and hands all but its timer's
/// on.
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
    _: usize,
    wake: usize,
) -> LRESULT {
    let wake = wake as *mut EventLoopProxy<Wake>;
    // Fails only once the event loop is gone.
    let tell = |what| {
        // SAFETY: `watch` gave it, and only the window's last message,
        // below, frees it.
        let _ = unsafe { &*wake }.send_event(what);
    };
    // SAFETY: a subclass procedure hands on what it was given.
    let hand_on =
        || unsafe { DefSubclassProc(window, message, wide, long) };
    match message {
        WM_SETTINGCHANGE => {
            tell(Wake::ReducedMotion(preferences::reduced_motion()));
            hand_on()
        }
        // These return when the loop they may start ends.
        WM_SYSCOMMAND | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => {
            // SAFETY: as in `tell`. A copy, as the window could go
            // meanwhile, and `wake` with it.
            let after = unsafe { &*wake }.clone();
            // SAFETY: the window is live and this thread's, whose message
            // this is.
            unsafe { SetTimer(window, TIMER, INTERVAL, None) };
            let result = hand_on();
            // SAFETY: as above; one that is gone has no timer to stop.
            unsafe { KillTimer(window, TIMER) };
            // A redraw asked for in there doesn't end winit's wait.
            let _ = after.send_event(Wake::Held);
            result
        }
        WM_TIMER if wide == TIMER => {
            tell(Wake::Held);
            0
        }
        WM_NCDESTROY => {
            // SAFETY: the subclass is the one `watch` installed. With it
            // gone nothing else has `wake`, which is a box's.
            unsafe {
                RemoveWindowSubclass(window, Some(procedure), ID);
                drop(Box::from_raw(wake));
            }
            hand_on()
        }
        _ => hand_on(),
    }
}
