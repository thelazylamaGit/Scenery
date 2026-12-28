//! Another movie, while the window shows one.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Wake;

use super::*;

const SECOND: Duration = Duration::from_secs(1);

/// A player on ten seconds, and what replaces them.
fn live(track: Track) -> (Test, NextMovie<Blank>) {
    let canvas = Size::new(400.0, 200.0);
    let mode = PlaybackMode::Once;
    let theme = Theme::default();
    let mut player = Player::new(
        TEN_SECONDS,
        canvas,
        mode,
        track,
        theme,
        FONT.into(),
    );
    let next = NextMovie::new();
    player.follow(next.clone());
    (Test::with(player), next)
}

#[test]
fn another_movie_goes_on_from_the_same_time() {
    for &track in TRACKS {
        for playing in [true, false] {
            let (mut test, next) = live(track);
            test.frame(6000);
            if !playing {
                test.key(Code::Space);
            }
            next.set(Blank(20 * SECOND));
            test.frame(0);
            assert_eq!(test.at(), (6000, playing), "{track:?}");
            assert!(test.says("/ 0:20.000"));
            let time = test.control("Time").1;
            assert_eq!(time.max_numeric_value(), Some(20.0));
            let said = time.value().unwrap();
            assert!(said.ends_with("of 20.00 seconds"), "{said}");

            next.set(Blank(3 * SECOND));
            test.frame(0);
            assert_eq!(test.at(), (3000, playing));
            // It is over, so nothing moves from here.
            assert_eq!(test.frame(16), Next::Change);
            assert_eq!(test.at(), (3000, false));
        }
    }
}

#[test]
fn another_movie_is_drawn_while_paused() {
    let (mut test, next) = live(Track::Slider);
    // It says nothing changes from here on.
    test.frame(6000);
    test.key(Code::Space);
    assert!(!test.draws_movie(0));
    next.set(TEN_SECONDS);
    assert!(test.draws_movie(0));
}

#[test]
fn only_the_last_movie_that_waits_is_shown() {
    let (mut test, next) = live(Track::Slider);
    next.set(Blank(20 * SECOND));
    next.set(Blank(30 * SECOND));
    test.frame(0);
    assert_eq!(test.clock().state().duration, 30 * SECOND);
    assert!(next.take().is_none());
}

#[test]
fn a_still_is_shown_for_a_while() {
    let (mut test, next) = live(Track::default());
    next.set(Blank(Duration::ZERO));
    test.frame(0);
    assert!(!test.clock().state().duration.is_zero());
    Test::with(Player::new(
        Blank(Duration::ZERO),
        Size::new(400.0, 200.0),
        PlaybackMode::LoopFrom(5 * SECOND),
        Track::default(),
        Theme::default(),
        FONT.into(),
    ));
}

#[test]
fn a_movie_wakes_the_window_once_it_has_one() {
    struct Woken(AtomicUsize);
    impl Wake for Woken {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let (mut test, next) = live(Track::Slider);
    next.set(TEN_SECONDS);
    let woken = Arc::new(Woken(AtomicUsize::new(0)));
    test.player.set_waker(Arc::clone(&woken).into());
    assert_eq!(woken.0.load(Ordering::Relaxed), 0);
    std::thread::spawn(move || next.set(TEN_SECONDS))
        .join()
        .unwrap();
    assert_eq!(woken.0.load(Ordering::Relaxed), 1);
}
