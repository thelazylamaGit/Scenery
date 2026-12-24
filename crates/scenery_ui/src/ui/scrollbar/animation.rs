//! Only bars with a scroll range have a style. Input changes and
//! overflow changes enqueue owners. Tween frames touch just moving parts.

use super::super::{
    cascade::Matched,
    motion::Moves,
    pseudo::{Sample, Target},
    user_agent,
};
use super::{Axis, NodeId, ScrollbarWidth, Ui, WIDEST};
use crate::style::{
    AnimatedValue, BoxStyle, Dimension, Display, Property as P,
    Visibility,
};
use kurbo::{RoundedRectRadii, Vec2};
use peniko::Color;
use scenery_ui_style::{PartState as S, PseudoElement as Part};
use std::collections::HashMap;
use std::time::Duration;

/// The shortest `scrollbar-idle` can be: it keeps consecutive wheel or
/// touchpad updates in one scrolling state.
const QUIET: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Paint {
    pub radius: RoundedRectRadii,
    background: Option<Color>,
    pub opacity: f64,
}

impl Paint {
    pub(super) fn color(
        self,
        fallback: Color,
        opacity: f64,
    ) -> Color {
        self.background
            .unwrap_or(fallback)
            .multiply_alpha((opacity * self.opacity) as f32)
    }
}

impl From<&BoxStyle> for Paint {
    fn from(style: &BoxStyle) -> Self {
        Self {
            radius: style.border_radius,
            background: style.background,
            opacity: style.opacity,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Appearance {
    /// What is behind all of it. Its opacity is over the other parts'.
    pub bar: Paint,
    /// How wide the strip that catches the pointer is.
    strip: f64,
    /// Whether it is there, to be seen or hovered.
    pub visible: bool,
    pub thickness: f64,
    /// How far the thumb is from the edge; `None` centres it.
    pub gap: Option<f64>,
    pub thumb: Paint,
    pub track: Paint,
}

impl Appearance {
    /// How far in from the edge it goes: a thumb wider than the strip
    /// widens that.
    pub(super) fn reach(&self) -> f64 {
        self.strip.max(self.gap.unwrap_or(0.0) + self.thickness)
    }
}

/// The arrow at an end of a bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Button {
    pub paint: Paint,
    /// The arrow's own colour.
    pub color: Color,
}

/// A bar's arrows, at its start and its end.
#[derive(Debug)]
struct Buttons {
    target: [Button; 2],
    shown: [Button; 2],
}

/// What the styles of a bar's parts come to, or show on the way there.
struct Parts<'a> {
    look: &'a mut Appearance,
    buttons: Option<&'a mut [Button; 2]>,
}

impl Parts<'_> {
    fn paint(&mut self, key: Target) -> Option<&mut Paint> {
        Some(match key.part {
            Part::Scrollbar => &mut self.look.bar,
            Part::ScrollbarThumb => &mut self.look.thumb,
            Part::ScrollbarTrack => &mut self.look.track,
            Part::ScrollbarButton => {
                let buttons = self.buttons.as_deref_mut()?;
                &mut buttons[end_of(key)].paint
            }
        })
    }

    fn width(&mut self, part: Part) -> Option<&mut f64> {
        match part {
            Part::Scrollbar => Some(&mut self.look.strip),
            Part::ScrollbarThumb => Some(&mut self.look.thickness),
            _ => None,
        }
    }

    /// Takes what `key` paints from its `style`.
    fn read(&mut self, key: Target, style: &BoxStyle) {
        if let Some(paint) = self.paint(key) {
            *paint = style.into();
        }
        if let (Some(width), Dimension::Px(px)) =
            (self.width(key.part), style.width)
        {
            *width = px;
        }
    }

    /// `key`'s style, as far as it paints it.
    fn style(&mut self, key: Target) -> BoxStyle {
        let mut style = BoxStyle::INITIAL;
        if let Some(paint) = self.paint(key) {
            style.opacity = paint.opacity;
            style.background = paint.background;
            style.border_radius = paint.radius;
        }
        if let Some(width) = self.width(key.part) {
            style.width = Dimension::Px(*width);
        }
        style
    }
}

/// Which end of its bar a button is at: 0 for the start.
fn end_of(key: Target) -> usize {
    usize::from(key.instance >> 1)
}

/// Whether `instance` of a part is of the bar along `axis`.
fn is_along(instance: u8, axis: Axis) -> bool {
    instance & 1 == axis as u8
}

#[derive(Debug)]
struct Animated {
    target: Appearance,
    shown: Appearance,
    /// Only a bar whose style shows them has any.
    buttons: Option<Box<Buttons>>,
}

impl Animated {
    fn target(&mut self) -> Parts<'_> {
        Parts {
            look: &mut self.target,
            buttons: self.buttons.as_mut().map(|b| &mut b.target),
        }
    }

    fn shown(&mut self) -> Parts<'_> {
        Parts {
            look: &mut self.shown,
            buttons: self.buttons.as_mut().map(|b| &mut b.shown),
        }
    }
}

#[derive(Debug, Default)]
pub(in crate::ui) struct Bars {
    live: HashMap<(NodeId, Axis), Animated>,
    dirty: Vec<NodeId>,
    moved: Vec<(NodeId, Axis)>,
    // Deadlines are sparse so idle frames never walk inactive bars.
    active: Vec<((NodeId, Axis), Duration)>,
    /// Whether one started or stopped showing, so a still pointer may
    /// now be over it.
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
        self.active.retain(|((node, _), _)| *node != id);
        for axis in [Axis::Across, Axis::Down] {
            self.live.remove(&(id, axis));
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

    /// The arrows of `id`'s bar along `axis`, if its style shows them.
    pub(super) fn buttons(
        &self,
        id: NodeId,
        axis: Axis,
    ) -> Option<&[Button; 2]> {
        let bar = self.live.get(&(id, axis))?;
        bar.buttons.as_ref().map(|b| &b.shown)
    }

    pub(super) fn shown(
        &self,
        id: NodeId,
        axis: Axis,
    ) -> Option<&Appearance> {
        self.live.get(&(id, axis)).map(|a| &a.shown)
    }
}

struct BarState {
    flags: u8,
    hovered: Option<Target>,
    pressed: Option<Target>,
}

impl BarState {
    /// The states of a part: its own, and those of the bar it is in. The
    /// bar's own are any part's.
    fn for_part(&self, key: Target) -> S {
        let mut flags = self.flags;
        let whole = key.part == Part::Scrollbar;
        for (hit, own, bar) in [
            (self.hovered, S::HOVER, S::BAR_HOVER),
            (self.pressed, S::ACTIVE, S::BAR_ACTIVE),
        ] {
            if hit.is_some() {
                flags |= bar;
            }
            if hit.is_some_and(|hit| whole || hit == key) {
                flags |= own;
            }
        }
        S(flags)
    }
}

const PAINT: &[P] = &[
    P::Opacity,
    P::Background,
    P::BorderTopLeftRadius,
    P::BorderTopRightRadius,
    P::BorderBottomLeftRadius,
    P::BorderBottomRightRadius,
];

impl Ui {
    pub(in crate::ui) fn next_bar_change(&self) -> Option<Duration> {
        self.clock.due(
            self.bars.active.iter().map(|(_, until)| *until).min()?,
        )
    }

    pub(in crate::ui) fn update_bars(
        &mut self,
        matched: &mut Vec<Matched>,
    ) {
        let now = self.clock.motion();
        let mut moved = std::mem::take(&mut self.bars.moved);
        for key in moved.drain(..) {
            if !self.contains(key.0) {
                continue;
            }
            let idle = self.shown_box(key.0.slot()).scrollbar_idle;
            // As long as a duration holds, if a program asks for more.
            let idle = Duration::try_from_secs_f64(idle.max(0.0))
                .unwrap_or(Duration::from_secs(u64::from(u32::MAX)));
            let ends = now + idle.max(QUIET);
            let bars = &mut self.bars;
            if let Some((_, until)) =
                bars.active.iter_mut().find(|(k, _)| *k == key)
            {
                *until = ends;
            } else {
                bars.active.push((key, ends));
                bars.dirty.push(key.0);
            }
        }
        self.bars.moved = moved;
        let bars = &mut self.bars;
        bars.active.retain(|&((id, _), until)| {
            if until <= now {
                bars.dirty.push(id);
            }
            until > now
        });
        while let Some(id) = self.bars.dirty.pop() {
            if !self.contains(id) {
                continue;
            }
            let geometry = self.scrollbars(id);
            for axis in [Axis::Across, Axis::Down] {
                if geometry[axis as usize].is_some()
                    && self.showed(id)
                {
                    self.resolve_bar(id, axis, matched);
                } else if let Some(old) =
                    self.bars.live.remove(&(id, axis))
                {
                    self.bars
                        .active
                        .retain(|&(key, _)| key != (id, axis));
                    self.bars.turned |= old.shown.visible;
                    self.stop_parts(id, axis, |_| true);
                    self.damage_bar_change(
                        id,
                        axis,
                        Some(old.shown.reach()),
                        None,
                    );
                }
            }
        }
    }

    /// Stops what moves in `id`'s bar along `axis`, of the parts asked
    /// for.
    fn stop_parts(
        &mut self,
        id: NodeId,
        axis: Axis,
        of: impl Fn(Part) -> bool,
    ) {
        self.motions.running.retain(|track| {
            let Moves::Pseudo { part, instance, .. } = track.what
            else {
                return true;
            };
            track.node != id || !is_along(instance, axis) || !of(part)
        });
    }

    pub(in crate::ui) fn write_bar(
        &mut self,
        key: Target,
        property: P,
        sample: Sample,
    ) {
        let node = key.node;
        let axis = if is_along(key.instance, Axis::Across) {
            Axis::Across
        } else {
            Axis::Down
        };
        let Some(bar) = self.bars.live.get_mut(&(node, axis)) else {
            return;
        };
        let restore_background = property == P::Background
            && matches!(sample, Sample::Finished(_));
        let value = match sample {
            Sample::Moving(value) | Sample::Finished(value) => value,
        };
        let before = bar.shown.reach();
        let mut parts = bar.shown();
        let changed = match (property, value) {
            // A fade only changes one scalar. Avoid rebuilding a box
            // style and comparing the paint for each opacity sample.
            (P::Opacity, AnimatedValue::Number(alpha)) => {
                let alpha = alpha.clamp(0.0, 1.0);
                parts.paint(key).is_some_and(|paint| {
                    std::mem::replace(&mut paint.opacity, alpha)
                        != alpha
                })
            }
            (P::Visibility, AnimatedValue::Visibility(value)) => {
                let shows = value == Visibility::Visible;
                let was =
                    std::mem::replace(&mut parts.look.visible, shows);
                self.bars.turned |= was != shows;
                was != shows
            }
            (P::Color, AnimatedValue::Color(color)) => {
                parts.buttons.is_some_and(|buttons| {
                    let shown = &mut buttons[end_of(key)].color;
                    std::mem::replace(shown, color) != color
                })
            }
            (_, value) => {
                let was = parts.style(key);
                let mut style = was.clone();
                property.write_box(value, &mut style, Color::BLACK);
                parts.read(key, &style);
                if restore_background {
                    // When the override ends, follow the inherited
                    // colour again.
                    style.background =
                        bar.target().style(key).background;
                    bar.shown().read(key, &style);
                }
                was != style
            }
        };
        if changed {
            let reach = self
                .bars
                .shown(node, axis)
                .map(|shown| shown.reach());
            self.damage_bar_change(node, axis, Some(before), reach);
        }
    }

    fn bar_state(&self, id: NodeId, axis: Axis) -> BarState {
        let mut flags = match axis {
            Axis::Across => S::HORIZONTAL,
            Axis::Down => S::VERTICAL,
        };
        if self.bars.active.iter().any(|&(key, _)| key == (id, axis))
        {
            flags |= S::SCROLLING;
        }
        let hovered = self
            .input
            .pointers
            .iter()
            .filter_map(|p| p.over_bar)
            .find(|hit| {
                hit.node == id && is_along(hit.instance, axis)
            });
        BarState {
            flags,
            hovered,
            pressed: self.pressed_part(id, axis),
        }
    }

    fn resolve_bar(
        &mut self,
        id: NodeId,
        axis: Axis,
        matched: &mut Vec<Matched>,
    ) {
        let mut previous = self.bars.live.remove(&(id, axis));
        let base = Paint::from(&BoxStyle::INITIAL);
        let bare = Appearance {
            bar: base,
            strip: WIDEST,
            visible: true,
            thickness: 0.0,
            gap: Some(0.0),
            thumb: base,
            track: base,
        };
        let mut next = Animated {
            target: bare,
            shown: bare,
            buttons: None,
        };
        let state = self.bar_state(id, axis);
        let thin = self.shown_box(id.slot()).scrollbar_width
            == ScrollbarWidth::Thin;
        let defaults = if thin {
            &[user_agent::OVERLAY, user_agent::THIN][..]
        } else {
            &[user_agent::OVERLAY][..]
        };
        for (part, end) in [
            (Part::Scrollbar, 0),
            (Part::ScrollbarThumb, 0),
            (Part::ScrollbarTrack, 0),
            (Part::ScrollbarButton, 0),
            (Part::ScrollbarButton, 1),
        ] {
            let key = Target {
                node: id,
                part,
                instance: axis as u8 | end << 1,
            };
            let flags = state.for_part(key);
            let (mut style, inherited) =
                key.resolve(self, flags, defaults, matched);
            let color = inherited.text.color;
            match part {
                Part::Scrollbar => {
                    // A hidden box's bar is hidden with it, whatever its
                    // own style says.
                    let owner = self.inherited[id.slot()].presence;
                    next.target.visible = [owner, inherited.presence]
                        .iter()
                        .all(|p| p.visibility == Visibility::Visible);
                    next.shown.visible = next.target.visible;
                }
                Part::ScrollbarThumb => {
                    let margin = match axis {
                        Axis::Down => style.margin.right,
                        Axis::Across => style.margin.bottom,
                    };
                    next.target.gap = match margin {
                        Dimension::Auto => None,
                        Dimension::Px(px) => Some(px.max(0.0)),
                        Dimension::Percent(_) => Some(0.0),
                    };
                    next.shown.gap = next.target.gap;
                }
                Part::ScrollbarButton => {
                    if style.display == Display::None {
                        if previous
                            .as_ref()
                            .is_some_and(|p| p.buttons.is_some())
                        {
                            self.stop_parts(id, axis, |part| {
                                part == Part::ScrollbarButton
                            });
                        }
                        next.buttons = None;
                        break;
                    }
                    let bare = Button { paint: base, color };
                    let buttons =
                        next.buttons.get_or_insert_with(|| {
                            Box::new(Buttons {
                                target: [bare; 2],
                                shown: [bare; 2],
                            })
                        });
                    buttons.target[usize::from(end)].color = color;
                    buttons.shown[usize::from(end)].color = color;
                }
                Part::ScrollbarTrack => {}
            }
            next.target().read(key, &style);
            if let Some(previous) = &mut previous {
                self.transition_part(
                    key, previous, &mut next, &mut style,
                );
            }
            next.shown().read(key, &style);
        }
        let shows = |bar: &Animated| {
            (bar.shown, bar.buttons.as_ref().map(|b| b.shown))
        };
        let changed =
            previous.as_ref().map(shows) != Some(shows(&next));
        let reach = previous.as_ref().map(|p| p.shown.reach());
        self.bars.turned |= previous.is_some_and(|p| p.shown.visible)
            != next.shown.visible;
        let shown = next.shown.reach();
        self.bars.live.insert((id, axis), next);
        if changed {
            self.damage_bar_change(id, axis, reach, Some(shown));
        }
    }

    /// Has `key` go to its `style` in `next` from the one it had in
    /// `previous`, as its transitions say, and makes `style` what it
    /// shows on the way.
    fn transition_part(
        &mut self,
        key: Target,
        previous: &mut Animated,
        next: &mut Animated,
        style: &mut BoxStyle,
    ) {
        let transitions = style.transition.clone();
        let transitions = transitions.as_deref().unwrap_or_default();
        let was_target = previous.target.visible;
        let mut before = previous.target();
        if key.part == Part::ScrollbarButton {
            let Some(was) = before.buttons.as_deref() else {
                // There were none, so there is nothing to move from.
                return;
            };
            let end = end_of(key);
            let from = was[end].color;
            if let Some(buttons) = &mut next.buttons {
                let to = buttons.target[end].color;
                let values = [from, to]
                    .map(|color| Some(AnimatedValue::Color(color)));
                if let Some(AnimatedValue::Color(color)) = key
                    .transition(
                        self,
                        P::Color,
                        values.into(),
                        transitions,
                    )
                {
                    buttons.shown[end].color = color;
                }
            }
        }
        if key.part == Part::Scrollbar {
            let values =
                [was_target, next.target.visible].map(|shows| {
                    Some(AnimatedValue::Visibility(if shows {
                        Visibility::Visible
                    } else {
                        Visibility::Hidden
                    }))
                });
            if let Some(AnimatedValue::Visibility(value)) = key
                .transition(
                    self,
                    P::Visibility,
                    values.into(),
                    transitions,
                )
            {
                next.shown.visible = value == Visibility::Visible;
            }
        }
        let mut from = before.style(key);
        // Interpolate from/to the inherited colour without making it a
        // permanent override when the transition ends.
        let background = style.background;
        if from.background.is_some() || background.is_some() {
            let look = self
                .look(key.node)
                .expect("a visible bar has a look");
            let fallback = match key.part {
                Part::ScrollbarThumb => look.thumb,
                Part::ScrollbarTrack => look.track,
                Part::Scrollbar | Part::ScrollbarButton => {
                    Color::TRANSPARENT
                }
            };
            from.background.get_or_insert(fallback);
            style.background.get_or_insert(fallback);
        }
        let wide = before.width(key.part).is_some();
        for property in
            PAINT.iter().copied().chain(wide.then_some(P::Width))
        {
            // None of these is of the text.
            let text = &self.inherited[key.node.slot()].text;
            let values = (
                property.value(&from, text),
                property.value(style, text),
            );
            if let Some(value) =
                key.transition(self, property, values, transitions)
            {
                property.write_box(value, style, Color::BLACK);
            } else if property == P::Background {
                style.background = background;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_keeps_only_its_painted_fields() {
        assert!(size_of::<Animated>() < size_of::<BoxStyle>());
    }
}
