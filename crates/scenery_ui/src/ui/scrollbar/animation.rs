//! Only bars with a scroll range have a style. Input changes and
//! overflow changes enqueue owners. Tween frames touch just moving parts.

use super::super::{
    cascade::Matched, motion::Moves, pseudo::Target, user_agent,
};
use super::{Axis, NodeId, ScrollbarWidth, Ui};
use crate::style::{BoxStyle, Dimension, Property as P};
use kurbo::{RoundedRectRadii, Vec2};
use peniko::Color;
use scenery_ui_style::{PartState as S, PseudoElement as Part};
use std::collections::HashMap;
use std::time::Duration;

/// Keep consecutive wheel or touchpad updates in one scrolling state.
/// The visual delay after this state is controlled by the stylesheet.
const QUIET: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Paint {
    pub radius: RoundedRectRadii,
    background: Option<Color>,
    opacity: f64,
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
    pub opacity: f64,
    pub thickness: f64,
    pub gap: f64,
    pub thumb: Paint,
    pub track: Paint,
}

impl Appearance {
    pub(super) fn reach(&self) -> f64 {
        self.gap + self.thickness
    }

    fn read(&mut self, part: Part, style: &BoxStyle) {
        match part {
            Part::Scrollbar => self.opacity = style.opacity,
            Part::ScrollbarThumb => {
                self.thumb = style.into();
                if let Dimension::Px(px) = style.width {
                    self.thickness = px;
                }
            }
            Part::ScrollbarTrack => self.track = style.into(),
        }
    }

    fn style(self, part: Part) -> BoxStyle {
        let mut style = BoxStyle::INITIAL;
        let paint = match part {
            Part::Scrollbar => {
                style.opacity = self.opacity;
                return style;
            }
            Part::ScrollbarThumb => {
                style.width = Dimension::Px(self.thickness);
                self.thumb
            }
            Part::ScrollbarTrack => self.track,
        };
        style.opacity = paint.opacity;
        style.background = paint.background;
        style.border_radius = paint.radius;
        style
    }
}

#[derive(Debug)]
struct Animated {
    target: Appearance,
    shown: Appearance,
}

#[derive(Debug, Default)]
pub(in crate::ui) struct Bars {
    live: HashMap<(NodeId, Axis), Animated>,
    dirty: Vec<NodeId>,
    moved: Vec<(NodeId, Axis)>,
    // Deadlines are sparse so idle frames never walk inactive bars.
    active: Vec<((NodeId, Axis), Duration)>,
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

    pub(super) fn shown(
        &self,
        id: NodeId,
        axis: Axis,
    ) -> Option<&Appearance> {
        self.live.get(&(id, axis)).map(|a| &a.shown)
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
    ) -> bool {
        let now = self.clock.motion();
        let bars = &mut self.bars;
        for key in bars.moved.drain(..) {
            if let Some((_, until)) =
                bars.active.iter_mut().find(|(k, _)| *k == key)
            {
                *until = now + QUIET;
            } else {
                bars.active.push((key, now + QUIET));
                bars.dirty.push(key.0);
            }
        }
        bars.active.retain(|&((id, _), until)| {
            if until <= now {
                bars.dirty.push(id);
            }
            until > now
        });
        let refreshed = !bars.dirty.is_empty();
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
                    self.motions.running.retain(|track| {
                        let Moves::Pseudo { part, instance, .. } =
                            track.what
                        else {
                            return true;
                        };
                        let bar = matches!(
                            part,
                            Part::Scrollbar
                                | Part::ScrollbarThumb
                                | Part::ScrollbarTrack
                        );
                        track.node != id
                            || !bar
                            || instance != axis as u8
                    });
                    self.damage_bar_change(
                        id,
                        axis,
                        Some(old.shown.reach()),
                        None,
                    );
                }
            }
        }
        refreshed
    }

    pub(in crate::ui) fn write_bar(
        &mut self,
        target: Target,
        property: P,
        value: crate::style::AnimatedValue,
        over: bool,
    ) {
        let Target {
            node,
            part,
            instance,
        } = target;
        let axis = if instance == 0 {
            Axis::Across
        } else {
            Axis::Down
        };
        let Some(bar) = self.bars.live.get_mut(&(node, axis)) else {
            return;
        };
        // A fade only changes one scalar. Avoid rebuilding a box style
        // and comparing both paints for each opacity sample.
        if let (
            P::Opacity,
            crate::style::AnimatedValue::Number(alpha),
        ) = (property, &value)
        {
            let opacity = match part {
                Part::Scrollbar => &mut bar.shown.opacity,
                Part::ScrollbarThumb => &mut bar.shown.thumb.opacity,
                Part::ScrollbarTrack => &mut bar.shown.track.opacity,
            };
            let alpha = alpha.clamp(0.0, 1.0);
            if *opacity != alpha {
                *opacity = alpha;
                let reach = Some(bar.shown.reach());
                self.damage_bar_change(node, axis, reach, reach);
            }
            return;
        }
        let before = bar.shown;
        let mut style = before.style(part);
        property.write_box(value, &mut style, Color::BLACK);
        if over && property == P::Background {
            // When the override ends, follow the inherited colour again.
            style.background = bar.target.style(part).background;
        }
        bar.shown.read(part, &style);
        if before != bar.shown {
            let reach = bar.shown.reach();
            self.damage_bar_change(
                node,
                axis,
                Some(before.reach()),
                Some(reach),
            );
        }
    }

    fn resolve_bar(
        &mut self,
        id: NodeId,
        axis: Axis,
        matched: &mut Vec<Matched>,
    ) {
        let previous = self.bars.live.get(&(id, axis));
        let old = previous.map(|a| a.target);
        let shown = previous.map(|a| a.shown);
        let base = Paint::from(&BoxStyle::INITIAL);
        let mut target = Appearance {
            opacity: 1.0,
            thickness: 0.0,
            gap: 0.0,
            thumb: base,
            track: base,
        };
        let mut state = match axis {
            Axis::Across => S::HORIZONTAL,
            Axis::Down => S::VERTICAL,
        };
        if self.bars.active.iter().any(|&(key, _)| key == (id, axis))
        {
            state |= S::SCROLLING;
        }
        let pressed = self.pressed_part(id, axis);
        let hovered = self
            .input
            .pointers
            .iter()
            .filter_map(|p| p.over_bar)
            .find(|&(node, a, _)| node == id && a == axis);
        let interrupted = previous.is_some_and(|bar| {
            bar.shown.opacity < bar.target.opacity
        }) && hovered.is_none()
            && pressed.is_none()
            && state & S::SCROLLING == 0;
        let defaults = if self.shown_box(id.slot()).scrollbar_width
            == ScrollbarWidth::Thin
        {
            &[user_agent::OVERLAY, user_agent::THIN][..]
        } else {
            &[user_agent::OVERLAY][..]
        };
        for part in [
            Part::Scrollbar,
            Part::ScrollbarThumb,
            Part::ScrollbarTrack,
        ] {
            let mut flags = state;
            if pressed.is_some_and(|held| {
                part == Part::Scrollbar || held == part
            }) {
                flags |= S::ACTIVE;
            }
            if hovered.is_some_and(|(_, _, thumb)| match part {
                Part::Scrollbar => true,
                Part::ScrollbarThumb => thumb,
                Part::ScrollbarTrack => !thumb,
            }) {
                flags |= S::HOVER;
            }
            let key = Target {
                node: id,
                part,
                instance: axis as u8,
            };
            let classes = if part == Part::Scrollbar && interrupted {
                &[user_agent::OVERLAY, user_agent::INTERRUPTED][..]
            } else {
                defaults
            };
            let style = key.resolve(self, S(flags), classes, matched);
            target.read(part, &style);
            if part == Part::ScrollbarThumb {
                let margin = match axis {
                    Axis::Down => style.margin.right,
                    Axis::Across => style.margin.bottom,
                };
                if let Dimension::Px(px) = margin {
                    target.gap = px.max(0.0);
                }
            }
            if let Some(was) = old {
                let mut from = was.style(part);
                let mut to = style;
                // The inherited colour is live until a rule overrides it.
                if part != Part::Scrollbar
                    && (from.background.is_some()
                        || to.background.is_some())
                {
                    let look = self
                        .look(id)
                        .expect("a visible bar has a look");
                    let fallback = if part == Part::ScrollbarThumb {
                        look.thumb
                    } else {
                        look.track
                    };
                    from.background.get_or_insert(fallback);
                    to.background.get_or_insert(fallback);
                }
                let props = match part {
                    Part::Scrollbar => &[P::Opacity][..],
                    _ => PAINT,
                };
                key.transition(self, &from, &to, props);
                if part == Part::ScrollbarThumb {
                    key.transition(self, &from, &to, &[P::Width]);
                }
            } else if part == Part::Scrollbar
                && style.opacity == 0.0
                && style.transition.as_ref().is_some_and(|ts| {
                    ts.iter().any(|t| {
                        t.delay > 0.0
                            && t.properties.contains(P::Opacity)
                    })
                })
            {
                // On first overflow, give the user a glimpse before the delayed fade.
                key.transition(
                    self,
                    &BoxStyle::INITIAL,
                    &style,
                    &[P::Opacity],
                );
            }
        }
        self.bars.live.insert(
            (id, axis),
            Animated {
                target,
                shown: target,
            },
        );
        if shown != Some(target) {
            self.damage_bar_change(
                id,
                axis,
                shown.map(|s| s.reach()),
                Some(target.reach()),
            );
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
