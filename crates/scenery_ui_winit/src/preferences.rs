//! What the user asked their system for that stylesheets ask about: less
//! motion, by `prefers-reduced-motion`, and light colours or dark ones, by
//! `prefers-color-scheme`.
//!
//! Colours are winit's to tell of on Windows and macOS. Elsewhere they come
//! from the settings portal's `color-scheme`, as motion does:
//!
//! | System | Setting for less motion | Told of changes by |
//! |---|---|---|
//! | Windows | Animation effects, off | `WM_SETTINGCHANGE` |
//! | macOS | Reduce motion | `NSWorkspace`'s notification |
//! | Linux and the like | the settings portal's `reduced-motion`, or GNOME's `enable-animations`, off | the portal |
//!
//! The portal is asked over D-Bus, from a thread, so the first frames may
//! come before its answer. It needs the `a11y` feature, which already
//! speaks D-Bus. Elsewhere, no one is taken to ask for less.

pub(crate) use platform::{reduced_motion, watch};

#[cfg(windows)]
mod platform {
    use std::ptr;

    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };

    pub(crate) use crate::windows::watch;

    /// Whether the user asks for less motion now.
    pub(crate) fn reduced_motion() -> bool {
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
    pub(crate) fn reduced_motion() -> bool {
        NSWorkspace::sharedWorkspace()
            .accessibilityDisplayShouldReduceMotion()
    }

    /// Wakes the event loop each time that may have changed.
    pub(crate) fn watch(_: &Window, wake: EventLoopProxy<Wake>) {
        let told = RcBlock::new(move |_: NonNull<NSNotification>| {
            // Fails only once the event loop is gone.
            let _ = wake
                .send_event(Wake::ReducedMotion(reduced_motion()));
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
    use std::{mem, thread};

    use scenery_ui::style::ColorScheme;
    use winit::event_loop::EventLoopProxy;
    use winit::window::Window;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedValue, Value};

    use crate::host::Wake;

    /// Where the portal has the user's preferences for looks.
    const APPEARANCE: &str = "org.freedesktop.appearance";

    /// Whether the user asks for less motion now: not known until the
    /// portal answers.
    pub(crate) fn reduced_motion() -> bool {
        false
    }

    /// Wakes the event loop with what the portal says, and each time that
    /// changes.
    pub(crate) fn watch(_: &Window, wake: EventLoopProxy<Wake>) {
        // Without a portal, or a thread, the user is taken not to ask.
        let _ = thread::Builder::new()
            .name("preferences".into())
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
        let mut told = (false, ColorScheme::default());
        let mut tell = || {
            let (reduced, scheme) =
                (reduces_motion(&settings), color_scheme(&settings));
            let was = mem::replace(&mut told, (reduced, scheme));
            // Fails only once the event loop is gone.
            (reduced == was.0
                || wake
                    .send_event(Wake::ReducedMotion(reduced))
                    .is_ok())
                && (scheme == was.1
                    || wake
                        .send_event(Wake::ColorScheme(scheme))
                        .is_ok())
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

    fn reduces_motion(settings: &Proxy<'_>) -> bool {
        if let Some(asks) =
            read(settings, APPEARANCE, "reduced-motion")
        {
            return *innermost(&asks) == Value::U32(1);
        }
        // From before the portal had a key for it.
        read(
            settings,
            "org.gnome.desktop.interface",
            "enable-animations",
        )
        .is_some_and(|animates| {
            *innermost(&animates) == Value::Bool(false)
        })
    }

    fn color_scheme(settings: &Proxy<'_>) -> ColorScheme {
        // 2 is light, and 0 no preference.
        match read(settings, APPEARANCE, "color-scheme") {
            Some(asks) if *innermost(&asks) == Value::U32(1) => {
                ColorScheme::Dark
            }
            _ => ColorScheme::Light,
        }
    }

    fn read(
        settings: &Proxy<'_>,
        namespace: &str,
        key: &str,
    ) -> Option<OwnedValue> {
        // `ReadOne` replaces it, but older portals have only this.
        settings.call("Read", &(namespace, key)).ok()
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
    pub(crate) fn reduced_motion() -> bool {
        false
    }

    /// Nothing tells of changes here.
    pub(crate) fn watch(_: &Window, _: EventLoopProxy<Wake>) {}
}
