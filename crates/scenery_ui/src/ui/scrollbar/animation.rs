//! When bars show, and how far each is on its way there. A bar moves two
//! numbers: how much of it shows, and how far it is from its look to the
//! one it has under the pointer.
//!
//! Only bars with something to scroll have a state. Of those, only the ones
//! that move, or wait to, are looked at each frame.

use std::time::Duration;

use hashbrown::HashMap;
use kurbo::Vec2;
use peniko::Color;

use super::{
    Axis, NodeId, Over, ScrollbarSize, ScrollbarStyle,
    ScrollbarVisibility, ScrollbarWidth, Ui,
};
use crate::style::{Easing, Var, Visibility, var};
use scenery_ui_style::Uses;

const THUMB_WIDTH: Var = var("scrollbar-thumb-width");
const THUMB_WIDTH_HOVER: Var = var("scrollbar-thumb-width-hover");
const THUMB_COLOR_HOVER: Var = var("scrollbar-thumb-color-hover");
const TRACK_COLOR_HOVER: Var = var("scrollbar-track-color-hover");
const MARGIN: Var = var("scrollbar-margin");
const RADIUS: Var = var("scrollbar-radius");
const IDLE: Var = var("scrollbar-idle");

/// The shortest a bar stays once its content stops: it keeps consecutive
/// wheel or touchpad updates in one stretch of scrolling.
const QUIET: Duration = Duration::from_millis(100);

/// How long a bar takes to its look under the pointer, and back.
const HOVER: Duration = Duration::from_millis(150);

/// How much of the thumb's colour is behind an arrow under the pointer,
/// and behind one that is pressed.
const ARROW_HOVERED: f32 = 0.25;
const ARROW_PRESSED: f32 = 0.45;

/// A number on its way between 0 and 1.
#[derive(Clone, Copy, Debug)]
struct Fade {
    from: f64,
    to: f64,
    start: Duration,
    length: Duration,
}

impl Fade {
    /// One that is there already.
    fn at_rest(to: f64) -> Self {
        Self {
            from: to,
            to,
            start: Duration::ZERO,
            length: Duration::ZERO,
        }
    }

    fn is_over(self, now: Duration) -> bool {
        now.saturating_sub(self.start) >= self.length
    }

    fn value(self, now: Duration) -> f64 {
        if self.is_over(now) {
            return self.to;
        }
        let time = now.saturating_sub(self.start).as_secs_f64();
        let eased =
            Easing::EASE_OUT.sample(time / self.length.as_secs_f64());
        self.from + (self.to - self.from) * eased
    }

    /// Goes to `to` from where it is, unless it does already. All of the
    /// way takes `length`, and a part of it that part.
    fn toward(
        self,
        to: f64,
        length: Duration,
        now: Duration,
    ) -> Self {
        if length.is_zero() {
            return Self::at_rest(to);
        }
        if to == self.to {
            return self;
        }
        let from = self.value(now);
        Self {
            from,
            to,
            start: now,
            length: length.mul_f64((to - from).abs()),
        }
    }
}

/// What a bar shows now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shown {
    size: ScrollbarSize,
    pub radius: f64,
    /// The colours of the thumb and the track under the pointer, where CSS
    /// sets them.
    pub hover_colors: [Option<Color>; 2],
    /// How much of it shows, of 1.
    pub opacity: f64,
    /// How far it is to its look under the pointer, of 1.
    pub hover: f64,
    /// Whether it is there, to be seen or hovered.
    pub visible: bool,
    /// How much of the thumb's colour is behind each arrow.
    pub behind_arrows: [f32; 2],
}

impl Shown {
    /// How thick the bar is, whatever its thumb is now.
    pub(super) fn breadth(&self) -> f64 {
        let ScrollbarSize {
            thumb,
            hover_thumb,
            margin,
        } = self.size;
        thumb.max(hover_thumb) + 2.0 * margin
    }

    pub(super) fn margin(&self) -> f64 {
        self.size.margin
    }

    pub(super) fn thickness(&self) -> f64 {
        let ScrollbarSize {
            thumb, hover_thumb, ..
        } = self.size;
        thumb + (hover_thumb - thumb) * self.hover
    }
}

#[derive(Clone, Copy, Debug)]
struct State {
    shown: Shown,
    opacity: Fade,
    hover: Fade,
    /// Until when it stays, since its content moved or it was let go of.
    stays_until: Duration,
}

impl State {
    /// When it next changes by itself.
    fn next(&self, now: Duration) -> Option<Duration> {
        if !self.opacity.is_over(now) || !self.hover.is_over(now) {
            return Some(now);
        }
        (self.stays_until > now).then_some(self.stays_until)
    }
}

#[derive(Debug, Default)]
pub(in crate::ui) struct Bars {
    live: HashMap<(NodeId, Axis), State>,
    /// Those that something changed for, or that change by themselves.
    awake: Vec<(NodeId, Axis)>,
    dirty: Vec<NodeId>,
    moved: Vec<(NodeId, Axis)>,
    /// Whether one started or stopped showing, so a still pointer may now
    /// be over it.
    turned: bool,
}

impl Bars {
    pub(in crate::ui) fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    pub(in crate::ui) fn pending(&self) -> bool {
        !self.dirty.is_empty() || !self.moved.is_empty()
    }

    pub(in crate::ui) fn refresh(&mut self, id: NodeId) {
        if self.dirty.last() != Some(&id) {
            self.dirty.push(id);
        }
    }

    pub(in crate::ui) fn refresh_all(&mut self) {
        self.dirty.extend(self.live.keys().map(|k| k.0));
    }

    pub(in crate::ui) fn remove(&mut self, id: NodeId) {
        for axis in [Axis::Across, Axis::Down] {
            self.take((id, axis));
        }
    }

    fn take(&mut self, key: (NodeId, Axis)) -> Option<State> {
        let state = self.live.remove(&key)?;
        self.awake.retain(|other| *other != key);
        Some(state)
    }

    fn wake(&mut self, key: (NodeId, Axis)) {
        if !self.awake.contains(&key) {
            self.awake.push(key);
        }
    }

    pub(in crate::ui) fn moved(&mut self, id: NodeId, by: Vec2) {
        for (axis, delta) in
            [(Axis::Across, by.x), (Axis::Down, by.y)]
        {
            if delta != 0.0 && self.live.contains_key(&(id, axis)) {
                self.moved.push((id, axis));
            }
        }
    }

    /// Whether a bar started or stopped showing since this was asked.
    pub(in crate::ui) fn take_turned(&mut self) -> bool {
        std::mem::take(&mut self.turned)
    }

    /// Whether `id` has a bar that shows, even if faded out.
    pub(in crate::ui) fn any_visible(&self, id: NodeId) -> bool {
        [Axis::Across, Axis::Down].into_iter().any(|axis| {
            self.shown(id, axis).is_some_and(|s| s.visible)
        })
    }

    /// How thick `id`'s bar along `axis` is.
    pub(super) fn breadth(
        &self,
        id: NodeId,
        axis: Axis,
    ) -> Option<f64> {
        self.shown(id, axis).map(Shown::breadth)
    }

    pub(super) fn shown(
        &self,
        id: NodeId,
        axis: Axis,
    ) -> Option<&Shown> {
        self.live.get(&(id, axis)).map(|bar| &bar.shown)
    }
}

impl Ui {
    /// Sets how scrollbars look and when they show, where CSS doesn't say
    /// otherwise.
    pub fn set_scrollbar_style(&mut self, style: ScrollbarStyle) {
        if self.scrollbar_style == style {
            return;
        }
        self.scrollbar_style = style;
        self.bars.refresh_all();
        // Rare, so all is drawn again rather than each bar.
        if !self.bars.is_empty() {
            for window in &mut self.windows {
                window.pending.add(window.size.to_rect());
            }
        }
        // Arrows may have come or gone under the pointer.
        self.bars.turned = true;
    }

    pub(in crate::ui) fn next_bar_change(&self) -> Option<Duration> {
        let now = self.clock.motion();
        let bars = &self.bars;
        let next = bars
            .awake
            .iter()
            .filter_map(|key| bars.live.get(key)?.next(now))
            .min()?;
        self.clock.due(next)
    }

    pub(in crate::ui) fn update_bars(&mut self) {
        let now = self.clock.motion();
        let mut moved = std::mem::take(&mut self.bars.moved);
        for key in moved.drain(..) {
            if !self.contains(key.0) {
                continue;
            }
            let until = now.saturating_add(self.bar_idle(key.0));
            if let Some(bar) = self.bars.live.get_mut(&key) {
                bar.stays_until = until;
                self.bars.wake(key);
            }
        }
        self.bars.moved = moved;
        while let Some(id) = self.bars.dirty.pop() {
            if !self.contains(id) {
                continue;
            }
            let geometry = self.scrollbars(id);
            for axis in [Axis::Across, Axis::Down] {
                let key = (id, axis);
                if geometry[axis as usize].is_some()
                    && self.showed(id)
                {
                    self.bars.wake(key);
                } else if let Some(old) = self.bars.take(key) {
                    self.bars.turned |= old.shown.visible;
                    let breadth = Some(old.shown.breadth());
                    self.damage_bar_change(id, axis, breadth, None);
                }
            }
        }
        let mut awake = std::mem::take(&mut self.bars.awake);
        awake.retain(|&(id, axis)| self.update_bar(id, axis, now));
        self.bars.awake = awake;
    }

    /// How long `id`'s bars stay after its content stops.
    fn bar_idle(&self, id: NodeId) -> Duration {
        let ScrollbarVisibility::WhenScrolling { idle, .. } =
            self.scrollbar_style.visibility
        else {
            return Duration::ZERO;
        };
        let set = self.inherited[id.slot()].time(IDLE);
        // For good, if a program asks for more than a duration holds.
        set.map_or(idle, |idle| {
            Duration::try_from_secs_f64(idle.max(0.0))
                .unwrap_or(Duration::MAX)
        })
        .max(QUIET)
    }

    /// The size and radius of `id`'s bars, and the colours CSS gives the
    /// thumb and the track under the pointer.
    fn bar_look(
        &mut self,
        id: NodeId,
    ) -> (ScrollbarSize, f64, [Option<Color>; 2]) {
        let slot = id.slot();
        let style = &self.scrollbar_style;
        let width = self.shown_box(slot).scrollbar_width;
        let base = if width == ScrollbarWidth::Thin {
            style.thin
        } else {
            style.auto
        };
        let inherited = &self.inherited[slot];
        let mut uses = Uses::NONE;
        let mut length = |var| inherited.length(var, &mut uses);
        let thumb = length(THUMB_WIDTH).unwrap_or(base.thumb);
        let size = ScrollbarSize {
            thumb: thumb.max(0.0),
            // A thumb set without this grows as much as it would have.
            hover_thumb: length(THUMB_WIDTH_HOVER)
                .unwrap_or(thumb + base.hover_thumb - base.thumb)
                .max(0.0),
            margin: length(MARGIN).unwrap_or(base.margin).max(0.0),
        };
        let radius = length(RADIUS).unwrap_or(style.radius).max(0.0);
        let hover_colors = [THUMB_COLOR_HOVER, TRACK_COLOR_HOVER]
            .map(|var| inherited.color(var, &mut uses));
        // Has it styled again, and so its bars, when those change.
        self.uses[slot] |= uses;
        (size, radius, hover_colors)
    }

    /// Has `id`'s bar along `axis` show what it does at `now`. Returns
    /// whether it goes on to change by itself.
    fn update_bar(
        &mut self,
        id: NodeId,
        axis: Axis,
        now: Duration,
    ) -> bool {
        if !self.contains(id) || !self.showed(id) {
            return false;
        }
        let (size, radius, hover_colors) = self.bar_look(id);
        let previous = self.bars.live.get(&(id, axis)).copied();
        let mut stays_until =
            previous.map_or(Duration::ZERO, |bar| bar.stays_until);
        let of_it =
            |over: &Over| over.node == id && over.axis == axis;
        let pointers = self.input.pointers.iter();
        let hovered = pointers.filter_map(|p| p.over_bar).find(of_it);
        let pressed = self.pressed_bar().filter(of_it);
        let is_used = hovered.is_some() || pressed.is_some();
        let was_used = previous.is_some_and(|bar| bar.hover.to > 0.0);
        if was_used && !is_used {
            stays_until = now.saturating_add(self.bar_idle(id));
        }

        let (always, fade_in, fade_out) =
            match self.scrollbar_style.visibility {
                ScrollbarVisibility::Always => {
                    (true, Duration::ZERO, Duration::ZERO)
                }
                ScrollbarVisibility::WhenScrolling {
                    fade_in,
                    fade_out,
                    ..
                } => (false, fade_in, fade_out),
            };
        // A hidden box's bar is hidden with it.
        let hidden = self.inherited[id.slot()].presence.visibility
            == Visibility::Hidden;
        let shows =
            !hidden && (always || is_used || stays_until > now);
        let at_once =
            hidden || self.reduced_motion || self.motions.skips();
        let go = |was: Option<Fade>, on: bool, length: Duration| {
            let to = f64::from(u8::from(on));
            match was {
                Some(was) if !at_once => was.toward(to, length, now),
                _ => Fade::at_rest(to),
            }
        };
        let fade = if shows { fade_in } else { fade_out };
        let opacity = go(previous.map(|p| p.opacity), shows, fade);
        let hover = go(previous.map(|p| p.hover), is_used, HOVER);

        let behind = |after| {
            let is_it = |over: Over| over.arrow == Some(after);
            if pressed.is_some_and(is_it) {
                ARROW_PRESSED
            } else if hovered.is_some_and(is_it) {
                ARROW_HOVERED
            } else {
                0.0
            }
        };
        let shown = Shown {
            size,
            radius,
            hover_colors,
            opacity: opacity.value(now),
            hover: hover.value(now),
            // All through a fade the pointer can catch it.
            visible: shows || !opacity.is_over(now),
            behind_arrows: [behind(false), behind(true)],
        };
        let next = State {
            shown,
            opacity,
            hover,
            stays_until,
        };
        self.show_bar(id, axis, previous.map(|p| p.shown), next);
        next.next(now).is_some()
    }

    /// Has `id`'s bar along `axis` be `next`, where it showed `previous`.
    fn show_bar(
        &mut self,
        id: NodeId,
        axis: Axis,
        previous: Option<Shown>,
        next: State,
    ) {
        let shown = next.shown;
        self.bars.turned |=
            previous.is_some_and(|p| p.visible) != shown.visible;
        // Where it drew, unless only how much of it shows changes.
        let before = previous
            .filter(|p| {
                let Shown {
                    opacity, visible, ..
                } = shown;
                *p != shown
                    && Shown {
                        opacity,
                        visible,
                        ..*p
                    } != shown
            })
            .and_then(|_| self.bar_area(id, axis));
        self.bars.live.insert((id, axis), next);
        if previous != Some(shown) {
            let breadth = previous.map(|p| p.breadth());
            self.damage_bar_look(id, axis, before, breadth);
        }
    }
}
