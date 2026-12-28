//! [`Player`]: a movie above its playback controls, as an app that a
//! window or a headless capture shows, drawing exactly the same frames.

use std::task::Waker;
use std::time::Duration;

use kurbo::Size;
use peniko::Color;
use scenery_render::{Changes, Movie, Sink, View};
use scenery_text::{FontFamily, fonts};
use scenery_ui::style::{Styled, Tailwind};
use scenery_ui::{
    Flags, NodeBuilder, NodeId, Role, SurfaceSlot, Ui, WindowId,
    surface,
};
use scenery_ui_components::theme;
use scenery_ui_winit::{App, Next};

#[cfg(feature = "audio")]
use crate::PlaybackState;
#[cfg(feature = "audio")]
use crate::audio::AudioSync;
use crate::controls::Controls;
#[cfg(feature = "audio")]
use crate::controls::{Device, Volume};
use crate::next::{NextMovie, Replacement};
use crate::{Playback, PlaybackConfig, PlaybackMode, Theme, Track};
#[cfg(feature = "audio")]
use scenery_audio::Score;
#[cfg(feature = "audio")]
use scenery_ui::Effect;

/// How long a movie that has no length, a still, is shown for.
const STILL: Duration = Duration::from_secs(1);

/// Plays `movie`, scaled from its canvas to fit the window, with controls
/// below it.
pub(crate) struct Player<M> {
    movie: M,
    /// Where another may come from while it plays.
    next: Option<NextMovie<M>>,
    /// The size the movie is made for, centred on the origin.
    canvas: Size,
    mode: PlaybackMode,
    track: Track,
    theme: Theme,
    /// What the controls are set in.
    font: FontFamily,
    /// What it has in its window, once built.
    built: Option<Built>,
    /// The time the movie is at, once it is at one.
    shown: Option<Duration>,
    /// The movie's sound, if it has any.
    #[cfg(feature = "audio")]
    sound: Option<Sound>,
}

#[derive(Clone, Copy)]
struct Built {
    /// Where the movie is painted.
    screen: NodeId,
    /// They hold the clock.
    controls: Controls,
}

/// A movie's sound.
#[cfg(feature = "audio")]
pub(crate) enum Sound {
    /// Driven by the clock.
    Playing(Box<AudioSync>),
    /// No device would play it.
    NoDevice,
}

#[cfg(feature = "audio")]
impl Sound {
    /// Follows `controls`, whose clock went from `before` to where it is.
    fn follow(&mut self, controls: Controls, before: PlaybackState) {
        let Self::Playing(sync) = self else {
            return;
        };
        let clock = controls.clock.get_untracked();
        // Part of how far the sound goes in this frame, as the time is.
        sync.set_speed(clock.speed());
        sync.update(before, clock.state());
    }
}

impl<M: Movie> Player<M> {
    pub(crate) fn new(
        movie: M,
        canvas: Size,
        mode: PlaybackMode,
        track: Track,
        theme: Theme,
        font: FontFamily,
    ) -> Self {
        Self {
            movie,
            next: None,
            canvas,
            mode,
            track,
            theme,
            font,
            built: None,
            shown: None,
            #[cfg(feature = "audio")]
            sound: None,
        }
    }

    /// Has `next` replace the movie, before the player is built.
    pub(crate) fn follow(&mut self, next: NextMovie<M>) {
        self.next = Some(next);
    }

    /// Plays `next` instead, from the time it is at.
    fn replace(
        &mut self,
        ui: &mut Ui,
        built: Built,
        next: Replacement<M>,
    ) {
        self.movie = next.movie;
        self.shown = None;
        built.controls.set_duration(self.duration());
        // The new one may say that nothing changed since it was made.
        ui.mark_dirty(built.screen, Flags::PAINT);
        #[cfg(feature = "audio")]
        if let Some(Sound::Playing(sync)) = &mut self.sound {
            let silence = || Score::new(Duration::ZERO, []);
            sync.set_score(next.score.unwrap_or_else(silence));
        }
    }

    /// How long the movie is shown for.
    fn duration(&self) -> Duration {
        match self.movie.duration() {
            Duration::ZERO => STILL,
            duration => duration,
        }
    }

    /// Gives the movie its sound, before the player is built.
    #[cfg(feature = "audio")]
    pub(crate) fn set_sound(&mut self, sound: Sound) {
        self.sound = Some(sound);
    }

    /// Pauses at `time`.
    #[cfg(feature = "capture")]
    pub(crate) fn seek(&self, time: Duration) {
        if let Some(Built { controls, .. }) = self.built {
            controls.clock.update(|clock| clock.seek(time));
        }
    }

    /// The controls, for the component they are made in.
    fn controls(&self) -> Controls {
        let config =
            PlaybackConfig::new(self.duration()).with_mode(self.mode);
        #[cfg_attr(
            not(feature = "audio"),
            expect(unused_mut, reason = "given its volume")
        )]
        let mut controls = Controls::new(config, self.track);
        #[cfg(feature = "audio")]
        if let Some(sound) = &self.sound {
            controls.volume = Some(match sound {
                Sound::Playing(sync) => {
                    let volume = Volume::new(Device::Open);
                    let master = sync.master_gain();
                    // Runs when it changes, whatever changed it.
                    Effect::new(move || master.set(volume.gain()));
                    volume
                }
                Sound::NoDevice => Volume::new(Device::Missing),
            });
        }
        controls
    }
}

/// The starting size of a window on a movie made for `canvas`: that, with
/// room below it for the controls with `track`.
pub(crate) fn window_size(canvas: Size, track: Track) -> Size {
    canvas + Size::new(0.0, track.controls_height())
}

/// The least a window that starts `window` big can be resized to: enough to
/// use the controls with `track` and still see the movie, unless it starts
/// smaller.
pub(crate) fn min_window_size(window: Size, track: Track) -> Size {
    window.min(Size::new(320.0, 3.0 * track.controls_height()))
}

impl<M: Movie> App for Player<M> {
    fn set_waker(&mut self, waker: Waker) {
        if let Some(next) = &self.next {
            next.set_waker(waker);
        }
    }

    fn build(&mut self, ui: &mut Ui, window: WindowId) {
        // The same in captures as in windows, whatever fonts those start
        // with.
        *ui.fonts_mut() = fonts::snapshot();
        ui.add_stylesheet(&theme::STYLESHEET);
        // Video players' controls keep their size, and here the keys and
        // the wheel are the timeline's, for a zoom of its own.
        ui.set_user_zoom(window, false);
        let root = ui.content(window);
        let font = self.font.as_str();
        ui.set_style(root, |style| {
            style.flex_col().font_family(font)
        });
        ui.set_class(root, theme::light, self.theme == Theme::Light);
        ui.set_class(
            root,
            theme::system,
            self.theme == Theme::System,
        );
        let screen = ui
            .mount(
                root,
                surface()
                    .flex_grow(1.0)
                    .role(Role::Video)
                    .aria_label("Movie"),
            )
            .expect("the root holds children");
        let mut made = None;
        ui.mount_view(root, || made.insert(self.controls()).view())
            .expect("the root holds children");
        let controls = made.expect("the view was just made");
        // On the root, which hears keys whatever has focus.
        ui.add_handlers(root, controls.keys());
        self.built = Some(Built { screen, controls });
    }

    fn frame(&mut self, ui: &mut Ui, elapsed: Duration) -> Next {
        let Some(built) = self.built else {
            return Next::Change;
        };
        let next = self.next.as_ref().and_then(NextMovie::take);
        if let Some(next) = next {
            self.replace(ui, built, next);
        }
        let Built { screen, controls } = built;
        let clock = controls.clock;
        let before = clock.with_untracked(Playback::state);
        if before.playing && !elapsed.is_zero() {
            clock.update(|clock| clock.advance(elapsed));
        }
        #[cfg(feature = "timeline")]
        let scrolls = controls
            .timeline()
            .is_some_and(|timeline| timeline.frame(ui, elapsed));
        #[cfg(not(feature = "timeline"))]
        let scrolls = false;
        let now = clock.with_untracked(Playback::state);
        #[cfg(feature = "audio")]
        if let Some(sound) = &mut self.sound {
            sound.follow(controls, before);
        }
        if self.shown.replace(now.time) != Some(now.time)
            && self.movie.update(now.time) != Changes::Nothing
        {
            ui.mark_dirty(screen, Flags::PAINT);
        }
        if now.playing || scrolls {
            Next::Frame
        } else {
            Next::Change
        }
    }

    fn paint(&mut self, slot: SurfaceSlot, sink: &mut impl Sink) {
        let view = View {
            viewport: slot.viewport(),
            canvas: self.canvas,
            scale_factor: slot.scale_factor,
        };
        // As the frame before it left it.
        self.movie.paint(view, sink);
    }

    fn background(&self) -> Color {
        self.movie.background()
    }

    fn window_focus(&mut self, _: &mut Ui, focused: bool) {
        let Some(Built { controls, .. }) = self.built else {
            return;
        };
        if !focused {
            controls.let_go();
        }
    }
}

#[cfg(test)]
mod tests;
