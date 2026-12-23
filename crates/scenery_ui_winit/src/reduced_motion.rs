//! Whether the user asked their system for less motion, for stylesheets'
//! `prefers-reduced-motion`.
//!
//! | System | Setting | Told of changes by |
//! |---|---|---|
//! | Windows | Animation effects, off | `WM_SETTINGCHANGE` |
//! | macOS | Reduce motion | `NSWorkspace`'s notification |
//! | Linux and the like | the settings portal's `reduced-motion`, or GNOME's `enable-animations`, off | the portal |
//!
//! The portal is asked over D-Bus, from a thread, so the first frames may
//! come before its answer. It needs the `a11y` feature, which already
//! speaks D-Bus. Elsewhere, no one is taken to ask for less.

pub(crate) use platform::{now, watch};

#[cfg(windows)]
mod platform {
    use std::ptr;

    use windows_sys::Win32::Foundation::{
        HWND, LPARAM, LRESULT, WPARAM,
    };
    use windows_sys::Win32::UI::Shell::{
        DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        WM_NCDESTROY, WM_SETTINGCHANGE,
    };
    use winit::event_loop::EventLoopProxy;
    use winit::raw_window_handle::{
        HasWindowHandle, RawWindowHandle,
    };
    use winit::window::Window;

    use crate::host::Wake;

    /// Tells this subclass of the window from others with its procedure.
    const ID: usize = 1;

    /// Whether the user asks for less motion now.
    pub(crate) fn now() -> bool {
        // A Win32 `BOOL`.
        let mut animates = 1_i32;
        // SAFETY: this parameter writes one `BOOL`, which `animates` is.
        let read = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                ptr::from_mut(&mut animates).cast(),
                0,
            )
        };
        read != 0 && animates == 0
    }

    /// Wakes the event loop each time that may have changed, for as long
    /// as `window` lives. winit hands on no message of a setting's.
    pub(crate) fn watch(window: &Window, wake: EventLoopProxy<Wake>) {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        let wake = Box::into_raw(Box::new(wake));
        // SAFETY: the window is live and this thread's, as winit makes
        // and hands it out here. `procedure` gets `wake` for as long as it
        // is installed, and frees it when the window goes.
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

    /// Sees the window's messages before winit, and hands all of them on.
    unsafe extern "system" fn procedure(
        window: HWND,
        message: u32,
        wide: WPARAM,
        long: LPARAM,
        _: usize,
        wake: usize,
    ) -> LRESULT {
        let wake = wake as *mut EventLoopProxy<Wake>;
        match message {
            WM_SETTINGCHANGE => {
                // SAFETY: `watch` gave it, and only the window's last
                // message, below, frees it.
                let wake = unsafe { &*wake };
                // Fails only once the event loop is gone.
                let _ = wake.send_event(Wake::ReducedMotion(now()));
            }
            WM_NCDESTROY => {
                // SAFETY: the subclass is the one `watch` installed. With
                // it gone nothing else has `wake`, which is a box's.
                unsafe {
                    RemoveWindowSubclass(window, Some(procedure), ID);
                    drop(Box::from_raw(wake));
                }
            }
            _ => {}
        }
        // SAFETY: a subclass procedure hands on what it was given.
        unsafe { DefSubclassProc(window, message, wide, long) }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{
        NSWorkspace,
        NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
    };
    use objc2_foundation::NSNotification;
    use winit::event_loop::EventLoopProxy;
    use winit::window::Window;

    use crate::host::Wake;

    /// Whether the user asks for less motion now.
    pub(crate) fn now() -> bool {
        NSWorkspace::sharedWorkspace()
            .accessibilityDisplayShouldReduceMotion()
    }

    /// Wakes the event loop each time that may have changed.
    pub(crate) fn watch(_: &Window, wake: EventLoopProxy<Wake>) {
        let told = RcBlock::new(move |_: NonNull<NSNotification>| {
            // Fails only once the event loop is gone.
            let _ = wake.send_event(Wake::ReducedMotion(now()));
        });
        let center =
            NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: with no queue the block runs where the notification is
        // posted, which AppKit does on the main thread, this one.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
                None,
                &told,
            )
        };
        // It stands for the life of the application.
        std::mem::forget(observer);
    }
}

#[cfg(all(unix, not(target_os = "macos"), feature = "a11y"))]
mod platform {
    use std::thread;

    use winit::event_loop::EventLoopProxy;
    use winit::window::Window;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedValue, Value};

    use crate::host::Wake;

    /// Whether the user asks for less motion now: not known until the
    /// portal answers.
    pub(crate) fn now() -> bool {
        false
    }

    /// Wakes the event loop with what the portal says, and each time that
    /// changes.
    pub(crate) fn watch(_: &Window, wake: EventLoopProxy<Wake>) {
        // Without a portal, or a thread, the user is taken not to ask.
        let _ = thread::Builder::new()
            .name("reduced-motion".into())
            .spawn(move || follow(&wake));
    }

    fn follow(wake: &EventLoopProxy<Wake>) -> zbus::Result<()> {
        let bus = Connection::session()?;
        let settings = Proxy::new(
            &bus,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )?;
        // Before the first reading, so that no change falls between.
        let changes = settings.receive_signal("SettingChanged")?;
        let mut told = false;
        let mut tell = || {
            let reduced = read(&settings);
            // Fails only once the event loop is gone.
            let heard = reduced == told
                || wake
                    .send_event(Wake::ReducedMotion(reduced))
                    .is_ok();
            told = reduced;
            heard
        };
        if tell() {
            // Of every setting; they change seldom.
            for _ in changes {
                if !tell() {
                    break;
                }
            }
        }
        Ok(())
    }

    fn read(settings: &Proxy<'_>) -> bool {
        // `ReadOne` replaces it, but older portals have only this.
        let get = |namespace: &str, key: &str| {
            settings
                .call::<_, _, OwnedValue>("Read", &(namespace, key))
                .ok()
        };
        let asks =
            get("org.freedesktop.appearance", "reduced-motion");
        if let Some(asks) = asks {
            return *innermost(&asks) == Value::U32(1);
        }
        // From before the portal had a key for it.
        get("org.gnome.desktop.interface", "enable-animations")
            .is_some_and(|animates| {
                *innermost(&animates) == Value::Bool(false)
            })
    }

    /// What is in `value`, which `Read` puts in one variant more than it
    /// should.
    fn innermost<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
        match value {
            Value::Value(inner) => innermost(inner),
            value => value,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn what_read_returns_is_unwrapped() {
            let twice = Value::Value(Box::new(Value::Value(
                Box::new(Value::U32(1)),
            )));
            assert_eq!(*innermost(&twice), Value::U32(1));
        }
    }
}

#[cfg(not(any(
    windows,
    target_os = "macos",
    all(unix, feature = "a11y")
)))]
mod platform {
    use winit::event_loop::EventLoopProxy;
    use winit::window::Window;

    use crate::host::Wake;

    /// Whether the user asks for less motion now: not known here.
    pub(crate) fn now() -> bool {
        false
    }

    /// Nothing tells of changes here.
    pub(crate) fn watch(_: &Window, _: EventLoopProxy<Wake>) {}
}
