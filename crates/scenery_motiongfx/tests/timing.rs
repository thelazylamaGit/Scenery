//! The timing rules, each checked twice: the error the checked form
//! returns, and the panic the everyday form raises at the caller's line.
use std::panic::catch_unwind;
use std::sync::Mutex;

use motiongfx::prelude::{EaseFn, ease, ms};
use scenery_motiongfx::{
    Animate, Animation, Spring, TimingError, all, event, marker,
    signal, wait,
};

/// The message and line of the last panic.
static PANIC: Mutex<Option<(String, String, u32)>> = Mutex::new(None);

/// Runs `misuse` and checks that it panics with `error`'s message at
/// `line` of this file.
fn assert_panics(
    misuse: fn() -> Animation<()>,
    error: TimingError,
    line: u32,
) {
    let result = catch_unwind(misuse);
    assert!(result.is_err(), "line {line} should panic");
    let found = PANIC.lock().unwrap().take();
    let expected = (error.to_string(), file!().to_owned(), line);
    assert_eq!(found, Some(expected));
}

const EASE: EaseFn = ease::linear;

fn spring() -> Spring {
    Spring::physical(170.0).into()
}

fn change() -> Animation<()> {
    signal(0.0).to(1.0)
}

/// `.set(..)` is a change with a duration, zero.
fn instant() -> Animation<()> {
    signal(0.0).set(1.0)
}

fn sound() -> Animation<()> {
    event("beep", ms(10))
}

// One test: the panic hook is shared by the whole process.
#[test]
fn each_rule_is_an_error_or_the_same_panic() {
    std::panic::set_hook(Box::new(|info| {
        let message = info
            .payload()
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default();
        let place = info.location().expect("panics have a place");
        *PANIC.lock().unwrap() =
            Some((message, place.file().to_owned(), place.line()));
    }));

    // Each case on one line, so the panic's line is the case's.
    macro_rules! refuses {
        ($error:ident: $animation:expr, $method:ident / $checked:ident($timing:expr)) => {
            let error = $animation.$checked($timing).unwrap_err();
            assert_eq!(error, TimingError::$error);
            assert_panics(
                || $animation.$method($timing),
                error,
                line!(),
            );
        };
    }
    refuses!(Untimed: wait::<()>(ms(1)), over / try_over(ms(1)));
    refuses!(Untimed: wait::<()>(ms(1)), ease / try_ease(EASE));
    refuses!(Untimed: wait::<()>(ms(1)), spring / try_spring(spring()));
    refuses!(Untimed: marker::<()>("a"), over / try_over(ms(1)));
    refuses!(Untimed: marker::<()>("a"), ease / try_ease(EASE));
    refuses!(Untimed: marker::<()>("a"), spring / try_spring(spring()));
    refuses!(Untimed: all([change()]), spring / try_spring(spring()));
    refuses!(Untimed: all([change()]).over(ms(1)), spring / try_spring(spring()));
    refuses!(Event: sound(), ease / try_ease(EASE));
    refuses!(Event: sound(), spring / try_spring(spring()));
    refuses!(Spring: change().spring(spring()), over / try_over(ms(1)));
    refuses!(Spring: change().spring(spring()), ease / try_ease(EASE));
    refuses!(Spring: change().over(ms(1)), spring / try_spring(spring()));
    refuses!(Spring: change().ease(EASE), spring / try_spring(spring()));
    refuses!(Spring: instant(), spring / try_spring(spring()));
    refuses!(Spring: change().spring(spring()).interrupt(), over / try_over(ms(1)));
}

#[test]
fn what_takes_timing_is_timed() {
    let duration = |animation: Animation<()>| {
        scenery_motiongfx::Scene::<()>::new()
            .compile([animation])
            .duration()
    };
    for animation in
        [change(), all([change()]), sound(), change().interrupt()]
    {
        let timed = animation.try_over(ms(5)).unwrap();
        assert_eq!(duration(timed.clone()), ms(5));
        // A second duration replaces the first.
        assert_eq!(duration(timed.try_over(ms(7)).unwrap()), ms(7));
    }
    assert!(change().try_ease(EASE).is_ok());
    assert!(all([change()]).try_ease(EASE).is_ok());
    assert!(change().try_spring(spring()).is_ok());
    // The return of a `.back()` has a timing of its own.
    assert!(change().over(ms(5)).back().try_spring(spring()).is_ok());
}
