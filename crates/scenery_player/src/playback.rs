//! The player's clock and controls. Movies are painted at
//! [`PlaybackState::time`], so seeking works as long as what they draw
//! depends only on the time.

use std::sync::Arc;
use std::time::Duration;

use kurbo::{
    Affine, BezPath, Circle, Line, Point, Rect, Size, Stroke,
};
use peniko::Color;
use scenery_render::{
    DisplayList, Glyph, GlyphMethod, GlyphRun, GlyphStyle, Paint,
    RoundedBox, Sink, StrokePaint,
};
use scenery_text::{LayoutCache, LayoutStyle, PreparedText};
use scenery_ui::accesskit::{self, Action, ActionData, Node};
use scenery_ui::ui_events::keyboard::{
    Code, KeyState, KeyboardEvent,
};
use scenery_ui::ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerEvent, PointerType,
};
use scenery_ui::{
    AccessCx, AccessEvent, EventCx, PaintCx, Role, Widget,
};

/// What playback does when it reaches the end.
#[derive(Clone, Copy, Debug, Default)]
pub enum PlaybackMode {
    /// Stop at the end.
    #[default]
    Once,
    /// Start again from the beginning.
    Loop,
    /// Play backwards to the start, then forwards again.
    PingPong,
    /// Play the introduction once, then repeat from this time to the end.
    LoopFrom(Duration),
}

/// How long the preview runs and what happens at the end.
#[derive(Clone, Copy, Debug)]
pub struct PlaybackConfig {
    duration: Duration,
    mode: PlaybackMode,
}

impl PlaybackConfig {
    /// Play `duration` once.
    ///
    /// # Panics
    ///
    /// If `duration` is zero.
    pub fn new(duration: Duration) -> Self {
        assert!(
            !duration.is_zero(),
            "preview duration must be positive"
        );
        Self {
            duration,
            mode: PlaybackMode::Once,
        }
    }

    /// Use `mode` at the end.
    ///
    /// # Panics
    ///
    /// If a [`PlaybackMode::LoopFrom`] start isn't before the end.
    pub fn with_mode(mut self, mode: PlaybackMode) -> Self {
        if let PlaybackMode::LoopFrom(start) = mode {
            assert!(
                start < self.duration,
                "loop start must precede the end"
            );
        }
        self.mode = mode;
        self
    }
}

/// Everything the playback controls draw. The host redraws when it changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackState {
    /// The time to show.
    pub time: Duration,
    /// The total duration.
    pub duration: Duration,
    /// Whether time is moving.
    pub playing: bool,
    /// Whether ping-pong playback is on its way back.
    pub reversing: bool,
}

/// The preview clock. It doesn't read the system clock: the caller
/// advances it, which keeps it testable.
#[derive(Debug)]
pub struct Playback {
    config: PlaybackConfig,
    phase: f64,
    playing: bool,
}

impl Playback {
    /// A clock at time zero, playing.
    pub fn new(config: PlaybackConfig) -> Self {
        Self {
            config,
            phase: 0.0,
            playing: true,
        }
    }

    /// Move time on by `delta` if playing, applying the playback mode at
    /// the end.
    pub fn advance(&mut self, delta: Duration) {
        if !self.playing {
            return;
        }
        self.phase += delta.as_secs_f64();
        let end = self.config.duration.as_secs_f64();
        match self.config.mode {
            PlaybackMode::Once => {
                if self.phase >= end {
                    self.phase = end;
                    self.playing = false;
                }
            }
            PlaybackMode::Loop => self.phase %= end,
            PlaybackMode::PingPong => self.phase %= 2.0 * end,
            PlaybackMode::LoopFrom(start) if self.phase >= end => {
                let start = start.as_secs_f64();
                self.phase =
                    start + (self.phase - end) % (end - start);
            }
            PlaybackMode::LoopFrom(_) => {}
        }
    }

    /// The current time and play state.
    pub fn state(&self) -> PlaybackState {
        let end = self.config.duration.as_secs_f64();
        let reversing =
            matches!(self.config.mode, PlaybackMode::PingPong)
                && self.phase > end;
        let seconds = if reversing {
            2.0 * end - self.phase
        } else {
            self.phase
        };
        PlaybackState {
            time: Duration::from_secs_f64(seconds)
                .min(self.config.duration),
            duration: self.config.duration,
            playing: self.playing,
            reversing,
        }
    }

    /// Jump to `time` (clamped to the duration) and pause. Resuming plays
    /// forwards.
    pub fn seek(&mut self, time: Duration) {
        self.phase = time.min(self.config.duration).as_secs_f64();
        self.pause();
    }

    /// Stop time moving.
    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// Play if paused, pause if playing. Playing from the end of a
    /// [`PlaybackMode::Once`] preview restarts it.
    pub fn toggle(&mut self) {
        if !self.playing
            && self.phase >= self.config.duration.as_secs_f64()
            && matches!(self.config.mode, PlaybackMode::Once)
        {
            self.phase = 0.0;
        }
        self.playing = !self.playing;
    }
}

/// Something for the clock to do.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Command {
    /// Let this much time pass, if playing.
    Advance(Duration),
    /// Play if paused, pause if playing.
    Toggle,
    Pause,
    /// Jump here, or to the end if it's later, and pause.
    Seek(Duration),
    /// Step this far back, and pause.
    Back(Duration),
    /// Step this far on, and pause.
    Forward(Duration),
}

impl Command {
    /// How far the arrow keys step.
    const STEP: Duration = Duration::from_millis(250);

    /// What `key` asks for, if anything: by where it is on the keyboard.
    pub(crate) fn of(key: &KeyboardEvent) -> Option<Self> {
        if key.state != KeyState::Down {
            return None;
        }
        Some(match key.code {
            // Held, it would flicker between the two.
            Code::Space if key.repeat => return None,
            Code::Space => Self::Toggle,
            Code::ArrowLeft => Self::Back(Self::STEP),
            Code::ArrowRight => Self::Forward(Self::STEP),
            Code::Home => Self::Seek(Duration::ZERO),
            Code::End => Self::Seek(Duration::MAX),
            _ => return None,
        })
    }
}

/// The control strip below the movie: a button that plays and pauses, the
/// time, and a bar to seek with. It holds the clock.
pub(crate) struct PlaybackControls {
    clock: Playback,
    /// Whether the bar is held.
    dragging: bool,
    /// The label's style: small, with digits of equal width so the time
    /// doesn't jitter as it changes.
    style: LayoutStyle,
    /// The time readout, laid out again only when its text changes.
    readout: LayoutCache,
    /// The key hints after it, laid out once.
    hints: LayoutCache,
    /// The hints' text, made once so the cache sees the same `Arc`.
    hints_text: Arc<str>,
}

impl PlaybackControls {
    /// How tall the strip is, in logical pixels.
    pub(crate) const HEIGHT: f64 = 56.0;

    /// How far across the button reaches.
    const BUTTON: f64 = 48.0;

    /// The button and the bar, as assistive technology's requests name
    /// them.
    const PLAY: u64 = 0;
    const TIME: u64 = 1;

    /// The key hints shown after the time, when they fit.
    const HINTS: &str =
        "Drag to seek · Space play/pause · Arrows step · Home/End";

    /// Controls for a clock at time zero, playing.
    pub(crate) fn new(config: PlaybackConfig) -> Self {
        Self {
            clock: Playback::new(config),
            dragging: false,
            style: LayoutStyle {
                family: "Fira Sans".into(),
                size: 13.0,
                tabular_numbers: true,
                ..LayoutStyle::default()
            },
            readout: LayoutCache::default(),
            hints: LayoutCache::default(),
            hints_text: Self::HINTS.into(),
        }
    }

    /// Where the clock is.
    pub(crate) fn state(&self) -> PlaybackState {
        self.clock.state()
    }

    /// Carries out `command`.
    pub(crate) fn run(&mut self, command: Command) {
        let now = self.clock.state().time;
        match command {
            Command::Advance(delta) => self.clock.advance(delta),
            // Held, the bar says where playback is.
            Command::Toggle if self.dragging => {}
            Command::Toggle => self.clock.toggle(),
            Command::Pause => self.clock.pause(),
            Command::Seek(time) => self.clock.seek(time),
            Command::Back(step) => {
                self.clock.seek(now.saturating_sub(step));
            }
            Command::Forward(step) => {
                self.clock.seek(now.saturating_add(step));
            }
        }
    }

    /// The bar in controls of `size`, in their own space.
    fn bar(size: Size) -> Line {
        let y = (size.height - 17.0).max(0.0);
        Line::new((60.0, y), ((size.width - 24.0).max(61.0), y))
    }

    /// Jumps to the time at `x` along the bar.
    fn seek_x(&mut self, x: f64, size: Size) {
        let bar = Self::bar(size);
        let fraction =
            ((x - bar.p0.x) / (bar.p1.x - bar.p0.x)).clamp(0.0, 1.0);
        let end = self.clock.state().duration;
        self.clock.seek(end.mul_f64(fraction));
    }
}

/// Whether `press` is of the mouse's main button, or a touch.
fn is_primary(press: &PointerButtonEvent) -> bool {
    match press.button {
        Some(button) => button == PointerButton::Primary,
        None => press.pointer.pointer_type == PointerType::Touch,
    }
}

impl Widget for PlaybackControls {
    fn pointer(
        &mut self,
        cx: &mut EventCx<'_>,
        event: &PointerEvent,
    ) {
        let Some(point) = cx.point() else {
            return;
        };
        match event {
            PointerEvent::Down(press) if is_primary(press) => {
                if point.x < Self::BUTTON {
                    self.clock.toggle();
                } else {
                    self.dragging = true;
                    self.seek_x(point.x, cx.size());
                    // The bar follows it past the controls' edges.
                    cx.capture_pointer();
                }
            }
            PointerEvent::Move(_) if self.dragging => {
                self.seek_x(point.x, cx.size());
            }
            PointerEvent::Up(press) if is_primary(press) => {
                self.dragging = false;
                return;
            }
            PointerEvent::Cancel(_) => {
                self.dragging = false;
                return;
            }
            _ => return,
        }
        cx.request_paint();
    }

    fn accessibility(&self, cx: &mut AccessCx<'_>) {
        let state = self.clock.state();
        let size = cx.size();
        cx.node().set_role(Role::Toolbar);
        cx.node().set_label("Playback");

        let mut play = Node::new(Role::Button);
        play.set_label(if state.playing { "Pause" } else { "Play" });
        play.set_bounds(accesskit::Rect::new(
            0.0,
            0.0,
            Self::BUTTON,
            size.height,
        ));
        play.add_action(Action::Click);
        cx.item(Self::PLAY, play);

        let mut time = Node::new(Role::Slider);
        time.set_label("Time");
        let bar = Self::bar(size);
        time.set_bounds(accesskit::Rect::new(
            bar.p0.x,
            bar.p0.y - 6.0,
            bar.p1.x,
            bar.p0.y + 6.0,
        ));
        let (now, end) =
            (state.time.as_secs_f64(), state.duration.as_secs_f64());
        // Once a second, not each frame.
        let now = if state.playing { now.floor() } else { now };
        time.set_min_numeric_value(0.0);
        time.set_max_numeric_value(end);
        time.set_numeric_value(now);
        time.set_numeric_value_step(Command::STEP.as_secs_f64());
        time.set_value(format!("{now:.2} of {end:.2} seconds"));
        time.add_action(Action::SetValue);
        time.add_action(Action::Decrement);
        time.add_action(Action::Increment);
        cx.item(Self::TIME, time);
    }

    fn access(&mut self, cx: &mut EventCx<'_>, event: &AccessEvent) {
        let command = match (event.item, event.action, &event.data) {
            (Some(Self::PLAY), Action::Click, _) => Command::Toggle,
            (Some(Self::TIME), Action::Decrement, _) => {
                Command::Back(Command::STEP)
            }
            (Some(Self::TIME), Action::Increment, _) => {
                Command::Forward(Command::STEP)
            }
            (
                Some(Self::TIME),
                Action::SetValue,
                Some(ActionData::NumericValue(to)),
            ) => {
                // Below nothing is the start; past counting, the end.
                let to = Duration::try_from_secs_f64(to.max(0.0));
                Command::Seek(to.unwrap_or(Duration::MAX))
            }
            _ => return,
        };
        self.run(command);
        cx.request_paint();
    }

    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        sink: &mut DisplayList,
    ) {
        let size = cx.size();
        let xf = Affine::IDENTITY;
        let ink = Color::from_rgb8(146, 157, 184);
        let accent = Color::from_rgb8(72, 222, 194);
        let fill = |color: Color| Paint {
            fill: Some(color.into()),
            stroke: None,
        };
        sink.rect(
            xf,
            RoundedBox::sharp(size.to_rect()),
            fill(Color::from_rgb8(17, 21, 34)),
        );
        let state = self.clock.state();
        let readout: Arc<str> = format!(
            "{:.2} / {:.2} s{}",
            state.time.as_secs_f64(),
            state.duration.as_secs_f64(),
            if state.reversing { " · reversing" } else { "" }
        )
        .into();
        let origin = Point::new(60.0, 6.0);
        let readout =
            self.readout.get(cx.fonts(), &readout, &self.style);
        paint_text(sink, xf, origin, readout, ink);
        let hints_x = origin.x + readout.size.width + 20.0;
        let hints =
            self.hints.get(cx.fonts(), &self.hints_text, &self.style);
        if hints_x + hints.size.width <= Self::bar(size).p1.x {
            paint_text(
                sink,
                xf,
                Point::new(hints_x, origin.y),
                hints,
                ink.multiply_alpha(0.7),
            );
        }

        if state.playing {
            for x in [19.0, 28.0] {
                sink.rect(
                    xf,
                    RoundedBox::sharp(Rect::new(
                        x,
                        18.0,
                        x + 5.0,
                        36.0,
                    )),
                    fill(accent),
                );
            }
        } else {
            let mut triangle = BezPath::new();
            triangle.move_to((20.0, 17.0));
            triangle.line_to((20.0, 37.0));
            triangle.line_to((35.0, 27.0));
            triangle.close_path();
            sink.outline(xf, triangle.elements(), fill(accent));
        }
        let bar = Self::bar(size);
        let progress =
            state.time.as_secs_f64() / state.duration.as_secs_f64();
        let handle = bar.p0 + (bar.p1 - bar.p0) * progress;
        let line = Stroke::new(3.0);
        sink.segment(
            xf,
            bar,
            StrokePaint {
                style: &line,
                color: ink,
            },
        );
        sink.segment(
            xf,
            Line::new(bar.p0, handle),
            StrokePaint {
                style: &line,
                color: accent,
            },
        );
        sink.circle(xf, Circle::new(handle, 6.0), fill(accent));
    }
}

/// Paints laid-out `text` with its top-left corner at `origin`, in `color`.
fn paint_text(
    sink: &mut impl Sink,
    xf: Affine,
    origin: Point,
    text: &PreparedText,
    color: Color,
) {
    let transform = xf * Affine::translate(origin.to_vec2());
    for run in &text.runs {
        sink.glyphs(
            GlyphRun {
                transform,
                font: &run.font,
                font_size: run.font_size,
                normalized_coords: &run.normalized_coords,
                style: GlyphStyle::Fill,
                method: GlyphMethod::Vector,
            },
            run.glyphs.iter().map(|glyph| {
                Glyph::new(glyph.id, glyph.x, glyph.y, color)
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seconds(t: f64) -> Duration {
        Duration::from_secs_f64(t)
    }

    #[test]
    fn pause_seek_and_pingpong() {
        let mut clock = Playback::new(
            PlaybackConfig::new(seconds(10.0))
                .with_mode(PlaybackMode::PingPong),
        );
        clock.advance(seconds(5.0));
        assert_eq!(clock.state().time, seconds(5.0));
        clock.seek(seconds(3.0));
        clock.advance(seconds(100.0));
        assert_eq!(clock.state().time, seconds(3.0));
        clock.toggle();
        clock.advance(seconds(8.0));
        assert_eq!(clock.state().time, seconds(9.0));
        assert!(clock.state().reversing);
        clock.seek(seconds(100.0));
        assert_eq!(clock.state().time, seconds(10.0));
        assert!(!clock.state().reversing);
    }

    #[test]
    fn once_stops_and_can_restart() {
        let mut clock =
            Playback::new(PlaybackConfig::new(seconds(2.0)));
        clock.advance(seconds(5.0));
        assert_eq!(clock.state().time, seconds(2.0));
        assert!(!clock.state().playing);
        clock.toggle();
        assert_eq!(clock.state().time, Duration::ZERO);
        assert!(clock.state().playing);
    }

    #[test]
    fn whole_range_loop_wraps() {
        let mut clock = Playback::new(
            PlaybackConfig::new(seconds(10.0))
                .with_mode(PlaybackMode::Loop),
        );
        clock.advance(seconds(25.0));
        assert_eq!(clock.state().time, seconds(5.0));
        assert!(clock.state().playing);
    }

    #[test]
    fn loop_preserves_an_intro_and_handles_large_steps() {
        let mut clock = Playback::new(
            PlaybackConfig::new(seconds(10.0))
                .with_mode(PlaybackMode::LoopFrom(seconds(3.0))),
        );
        clock.advance(seconds(2.0));
        assert_eq!(clock.state().time, seconds(2.0));
        clock.advance(seconds(24.0));
        assert_eq!(clock.state().time, seconds(5.0));
        clock.seek(seconds(1.0));
        assert_eq!(clock.state().time, seconds(1.0));
    }

    #[test]
    fn controls_map_resized_bar_to_time() {
        let mut controls =
            PlaybackControls::new(PlaybackConfig::new(seconds(10.0)));
        for size in
            [Size::new(1120.0, 856.0), Size::new(560.0, 456.0)]
        {
            let bar = PlaybackControls::bar(size);
            controls.seek_x(bar.p0.x, size);
            assert_eq!(controls.clock.state().time, Duration::ZERO);
            controls.seek_x((bar.p0.x + bar.p1.x) / 2.0, size);
            assert_eq!(controls.clock.state().time, seconds(5.0));
            controls.seek_x(bar.p1.x + 100.0, size);
            assert_eq!(controls.clock.state().time, seconds(10.0));
        }
    }

    #[test]
    fn zero_duration_is_rejected() {
        assert!(
            std::panic::catch_unwind(|| PlaybackConfig::new(
                Duration::ZERO
            ))
            .is_err()
        );
    }
}
