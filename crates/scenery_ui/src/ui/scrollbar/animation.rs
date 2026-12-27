//! Only bars with a scroll range have a style. Input changes and
//! overflow changes enqueue owners. Tween frames touch just moving parts.

use super::super::{
    cascade::Matched,
    motion::Moves,
    pseudo::{Sample, Target},
    user_agent,
};
use super::{Axis, Instance, NodeId, ScrollbarWidth, Ui};
use crate::style::{
    AnimatedValue, BoxStyle, Dimension, Display, Property as P, Var,
    Visibility, var,
};
use hashbrown::HashMap;
use kurbo::{RoundedRectRadii, Vec2};
use peniko::Color;
use scenery_ui_style::{
    BoxTransition, Inherited, PartState as S, PseudoElement as Part,
};
use std::time::Duration;

/// How long after its content stops moving a box's bars still match
/// `:scrolling`, if it holds a time.
const IDLE: Var = var("scrollbar-idle");
/// As long as that is unless set.
const DEFAULT_IDLE: Duration = Duration::from_millis(800);
/// The shortest it can be: it keeps consecutive wheel or touchpad
/// updates in one scrolling state.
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
        self.fill(fallback)
            .multiply_alpha((opacity * self.opacity) as f32)
    }

    /// Its colour when nothing fades it.
    pub(super) fn fill(self, fallback: Color) -> Color {
        self.background.unwrap_or(fallback)
    }
}

impl From<&BoxStyle> for Paint {
    fn from(style: &BoxStyle) -> Self {
        Self {
            radius: style.border_radius,
            background: style.background_color,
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
            Part::Backdrop => return None,
        })
    }

    /// How thick `key` is, if that is its own to say.
    fn thickness(&mut self, key: Target) -> Option<&mut f64> {
        match key.part {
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
        if let (Some(thickness), Dimension::Px(px)) =
            (self.thickness(key), Across::of(key, style).size)
        {
            *thickness = *px;
        }
    }

    /// `key`'s style, as far as it paints it.
    fn style(&mut self, key: Target) -> BoxStyle {
        let mut style = BoxStyle::INITIAL;
        if let Some(paint) = self.paint(key) {
            style.opacity = paint.opacity;
            style.background_color = paint.background;
            style.border_radius = paint.radius;
        }
        if let Some(thickness) = self.thickness(key) {
            let size = Dimension::Px(*thickness);
            set_size(key, &mut style, size);
        }
        style
    }
}

/// What a style says of a part across its bar, which is how thick it is:
/// `width` for a vertical bar and `height` for a horizontal one, as for
/// `::-webkit-scrollbar`.
struct Across<'a> {
    property: P,
    size: &'a Dimension,
    /// The margins toward the content, and toward the edge.
    margins: [&'a Dimension; 2],
}

impl<'a> Across<'a> {
    fn of(key: Target, style: &'a BoxStyle) -> Self {
        let margin = &style.margin;
        match Instance::from(key.instance).axis {
            Axis::Across => Self {
                property: P::Height,
                size: &style.height,
                margins: [&margin.top, &margin.bottom],
            },
            Axis::Down => Self {
                property: P::Width,
                size: &style.width,
                margins: [&margin.left, &margin.right],
            },
        }
    }
}

fn set_size(key: Target, style: &mut BoxStyle, size: Dimension) {
    match Instance::from(key.instance).axis {
        Axis::Across => style.height = size,
        Axis::Down => style.width = size,
    }
}

/// Which end of its bar a button is at: 0 for the start.
fn end_of(key: Target) -> usize {
    usize::from(Instance::from(key.instance).after)
}

/// Whether `instance` of a part is of the bar along `axis`.
fn is_along(instance: u8, axis: Axis) -> bool {
    Instance::from(instance).axis == axis
}

#[derive(Debug)]
struct Animated {
    target: Appearance,
    shown: Appearance,
    /// Only a bar whose style shows them has any.
    buttons: Option<Box<Buttons>>,
}

impl Animated {
    /// A bar whose parts' styles aren't read yet.
    fn new() -> Self {
        let base = Paint::from(&BoxStyle::INITIAL);
        let bare = Appearance {
            bar: base,
            strip: 0.0,
            visible: true,
            thickness: 0.0,
            gap: Some(0.0),
            thumb: base,
            track: base,
        };
        Self {
            target: bare,
            shown: bare,
            buttons: None,
        }
    }

    /// Makes how thick `style` has `key` a length, so that it can move
    /// from and to any. A thumb's is of its strip, which it fills if
    /// `auto`, as in CSS. The strip's own is of nothing: unless it is a
    /// length, it is as wide as its thumb needs.
    fn settle_size(&self, key: Target, style: &mut BoxStyle) {
        let Across { size, margins, .. } = Across::of(key, style);
        let strip = self.target.strip;
        let px = match (key.part, size) {
            (_, Dimension::Px(px)) => *px,
            (Part::ScrollbarThumb, size) => {
                size.at(strip).unwrap_or_else(|| {
                    margins
                        .iter()
                        .filter_map(|margin| margin.at(strip))
                        .fold(strip, |left, margin| left - margin)
                })
            }
            _ => 0.0,
        };
        set_size(key, style, Dimension::Px(px.max(0.0)));
    }

    /// Takes what only `key`'s kind of part has from its `style` and what
    /// it `inherited`.
    fn read_own(
        &mut self,
        key: Target,
        style: &BoxStyle,
        inherited: &Inherited,
    ) {
        match key.part {
            Part::Scrollbar => {
                self.target.visible = inherited.presence.visibility
                    == Visibility::Visible;
                self.shown.visible = self.target.visible;
            }
            Part::ScrollbarThumb => {
                let [_, edge] = Across::of(key, style).margins;
                self.target.gap =
                    edge.at(self.target.strip).map(|px| px.max(0.0));
                self.shown.gap = self.target.gap;
            }
            Part::ScrollbarButton => {
                let color = inherited.text.color;
                let paint = Paint::from(&BoxStyle::INITIAL);
                let bare = [Button { paint, color }; 2];
                let buttons = self.buttons.get_or_insert_with(|| {
                    Box::new(Buttons {
                        target: bare,
                        shown: bare,
                    })
                });
                buttons.target[end_of(key)].color = color;
                buttons.shown[end_of(key)].color = color;
            }
            Part::ScrollbarTrack | Part::Backdrop => {}
        }
    }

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
    /// Whether one, or its arrows, started or stopped showing, so a
    /// still pointer may now be over it.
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

    /// Whether a bar, or its arrows, started or stopped showing since
    /// this was asked.
    pub(in crate::ui) fn take_turned(&mut self) -> bool {
        std::mem::take(&mut self.turned)
    }

    /// Whether `id` has a bar that shows, even if faded out.
    pub(in crate::ui) fn any_visible(&self, id: NodeId) -> bool {
        [Axis::Across, Axis::Down].into_iter().any(|axis| {
            self.shown(id, axis).is_some_and(|s| s.visible)
        })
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

    /// How far in from the edge `id`'s bar along `axis` goes.
    pub(super) fn reach(
        &self,
        id: NodeId,
        axis: Axis,
    ) -> Option<f64> {
        self.shown(id, axis).map(Appearance::reach)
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
    P::BackgroundColor,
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
            let idle = self.inherited[key.0.slot()].time(IDLE);
            // For good, if a program asks for more than a duration holds.
            let idle = idle.map_or(DEFAULT_IDLE, |idle| {
                Duration::try_from_secs_f64(idle.max(0.0))
                    .unwrap_or(Duration::MAX)
            });
            let ends = now.saturating_add(idle.max(QUIET));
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
        let axis = Instance::from(key.instance).axis;
        // Where it draws, if that can change.
        let before = match property {
            P::Opacity | P::Visibility | P::Color => None,
            _ => self.bar_area(node, axis),
        };
        let Some(bar) = self.bars.live.get_mut(&(node, axis)) else {
            return;
        };
        let restore_background = property == P::BackgroundColor
            && matches!(sample, Sample::Finished(_));
        let value = match sample {
            Sample::Moving(value) | Sample::Finished(value) => value,
        };
        let reach = bar.shown.reach();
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
                    style.background_color =
                        bar.target().style(key).background_color;
                    bar.shown().read(key, &style);
                }
                was != style
            }
        };
        if changed {
            self.damage_bar_look(node, axis, before, Some(reach));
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
        let mut next = Animated::new();
        let state = self.bar_state(id, axis);
        let thin = self.shown_box(id.slot()).scrollbar_width
            == ScrollbarWidth::Thin;
        let defaults = if thin {
            &[user_agent::overlay, user_agent::thin][..]
        } else {
            &[user_agent::overlay][..]
        };
        for (part, after) in [
            (Part::Scrollbar, false),
            (Part::ScrollbarThumb, false),
            (Part::ScrollbarTrack, false),
            (Part::ScrollbarButton, false),
            (Part::ScrollbarButton, true),
        ] {
            let key = Target {
                node: id,
                part,
                instance: Instance { axis, after }.into(),
            };
            let flags = state.for_part(key);
            let (mut style, mut inherited) =
                key.resolve(self, flags, defaults, matched);
            if part == Part::ScrollbarButton
                && style.display == Display::None
            {
                // Without one, it has neither.
                next.buttons = None;
                if previous
                    .as_ref()
                    .is_some_and(|p| p.buttons.is_some())
                {
                    self.stop_parts(id, axis, |of| of == part);
                }
                break;
            }
            // A hidden box's bar is hidden with it, whatever its own
            // style says.
            let owner = self.inherited[id.slot()].presence;
            if owner.visibility == Visibility::Hidden {
                inherited.presence.visibility = Visibility::Hidden;
            }
            next.settle_size(key, &mut style);
            next.read_own(key, &style, &inherited);
            next.target().read(key, &style);
            if let Some(previous) = &mut previous {
                self.transition_part(
                    key, previous, &mut next, &mut style,
                );
            }
            next.shown().read(key, &style);
        }
        self.replace_bar(id, axis, previous, next);
    }

    /// Has `next` show as `id`'s bar along `axis`, where `previous` did.
    fn replace_bar(
        &mut self,
        id: NodeId,
        axis: Axis,
        previous: Option<Animated>,
        next: Animated,
    ) {
        let shows = |bar: &Animated| {
            (bar.shown, bar.buttons.as_ref().map(|b| b.shown))
        };
        // What a still pointer may now be over, or no longer.
        let found = |bar: &Animated| {
            (bar.shown.visible, bar.buttons.is_some())
        };
        let previous_shows = previous.as_ref().map(shows);
        let changed = previous_shows != Some(shows(&next));
        self.bars.turned |=
            previous.as_ref().map_or((false, false), found)
                != found(&next);
        if !changed {
            self.bars.live.insert((id, axis), next);
            return;
        }
        let reach = previous.as_ref().map(|p| p.shown.reach());
        let before = previous.and_then(|previous| {
            self.bars.live.insert((id, axis), previous);
            self.bar_area(id, axis)
        });
        self.bars.live.insert((id, axis), next);
        self.damage_bar_look(id, axis, before, reach);
    }

    /// Has the arrow `key` go to its colour in `next` from the one it had
    /// in `previous`.
    fn transition_color(
        &mut self,
        key: Target,
        previous: &Animated,
        next: &mut Animated,
        transitions: &[BoxTransition],
    ) {
        let (Some(was), Some(is)) =
            (&previous.buttons, &mut next.buttons)
        else {
            return;
        };
        let end = end_of(key);
        let color = |button: &Button| {
            Some(AnimatedValue::Color(button.color))
        };
        let values =
            (color(&was.target[end]), color(&is.target[end]));
        if let Some(AnimatedValue::Color(color)) =
            key.transition(self, P::Color, values, transitions)
        {
            is.shown[end].color = color;
        }
    }

    /// Has the bar `key` start or stop showing in `next` as it does in
    /// `previous`, or on the way between them.
    fn transition_visibility(
        &mut self,
        key: Target,
        previous: &Animated,
        next: &mut Animated,
        transitions: &[BoxTransition],
    ) {
        let value = |bar: &Animated| {
            Some(AnimatedValue::Visibility(if bar.target.visible {
                Visibility::Visible
            } else {
                Visibility::Hidden
            }))
        };
        let values = (value(previous), value(next));
        if let Some(AnimatedValue::Visibility(value)) =
            key.transition(self, P::Visibility, values, transitions)
        {
            next.shown.visible = value == Visibility::Visible;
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
        match key.part {
            // There were none, so there is nothing to move from.
            Part::ScrollbarButton if previous.buttons.is_none() => {
                return;
            }
            Part::ScrollbarButton => {
                self.transition_color(
                    key,
                    previous,
                    next,
                    transitions,
                );
            }
            Part::Scrollbar => self.transition_visibility(
                key,
                previous,
                next,
                transitions,
            ),
            Part::ScrollbarThumb
            | Part::ScrollbarTrack
            | Part::Backdrop => {}
        }
        let mut before = previous.target();
        let mut from = before.style(key);
        // Interpolate from/to the inherited colour without making it a
        // permanent override when the transition ends.
        let background = style.background_color;
        if from.background_color.is_some() || background.is_some() {
            let look = self
                .look(key.node)
                .expect("a visible bar has a look");
            let fallback = match key.part {
                Part::ScrollbarThumb => look.thumb,
                Part::ScrollbarTrack => look.track,
                Part::Scrollbar
                | Part::ScrollbarButton
                | Part::Backdrop => Color::TRANSPARENT,
            };
            from.background_color.get_or_insert(fallback);
            style.background_color.get_or_insert(fallback);
        }
        let thickness = before
            .thickness(key)
            .map(|_| Across::of(key, style).property);
        for property in PAINT.iter().copied().chain(thickness) {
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
            } else if property == P::BackgroundColor {
                style.background_color = background;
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
