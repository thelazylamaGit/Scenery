//! `::backdrop`: what is painted right under a node in the top layer, over
//! the whole window.

use std::sync::Arc;

use peniko::Color;
use scenery_render::{DisplayList, Mask, Sink};
use scenery_ui_style::{PartState, PseudoElement};

use kurbo::Affine;

use super::Ui;
use super::cascade::Matched;
use super::frame::Painting;
use super::motion::Moves;
use super::pseudo::Target;
use crate::node::NodeId;
use crate::paint::{record_box, replay_at};
use crate::style::{
    AnimatedValue, BoxGradient, BoxStyle, Display, Property,
    TextStyle,
};

/// The properties of a backdrop that a transition moves.
const MOVES: [Property; 2] =
    [Property::BackgroundColor, Property::Opacity];

/// What a node's backdrop looks like: nothing, until its style is worked
/// out.
#[derive(Default)]
pub(super) struct Backdrop {
    /// As its style has it; `None` before there is one.
    target: Option<Look>,
    /// As it shows, on its way there.
    shown: Look,
    /// Whether its node was there when it was last looked at, and not in
    /// something hidden.
    there: bool,
}

/// What a backdrop paints.
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    color: Option<Color>,
    gradients: Option<Arc<[BoxGradient]>>,
    opacity: f64,
}

impl Look {
    fn of(style: &BoxStyle) -> Self {
        if style.display == Display::None {
            return Self::default();
        }
        Self {
            color: style.background_color,
            gradients: style.background_image.clone(),
            opacity: style.opacity,
        }
    }

    fn draws(&self) -> bool {
        self.opacity > 0.0
            && (self.gradients.is_some()
                || self.color.is_some_and(|c| c.components[3] > 0.0))
    }

    /// Itself, as a box that has no more to it.
    fn style(&self) -> BoxStyle {
        BoxStyle {
            background_color: self.color,
            background_image: self.gradients.clone(),
            opacity: self.opacity,
            ..BoxStyle::INITIAL
        }
    }

    fn value(&self, property: Property) -> Option<AnimatedValue> {
        property.value(&self.style(), &TextStyle::default())
    }

    fn set(&mut self, property: Property, value: AnimatedValue) {
        let mut style = self.style();
        property.write_box(value, &mut style, Color::TRANSPARENT);
        self.color = style.background_color;
        self.opacity = style.opacity;
    }
}

impl Backdrop {
    pub(super) fn draws(&self) -> bool {
        self.there && self.shown.draws()
    }
}

/// What names the backdrop of `id`.
const fn key(id: NodeId) -> Target {
    Target {
        node: id,
        part: PseudoElement::Backdrop,
        instance: 0,
    }
}

impl Ui {
    /// Works out the backdrops of the nodes in the top layer whose own
    /// styles were, and starts and stops their transitions.
    pub(super) fn update_backdrops(
        &mut self,
        matched: &mut Vec<Matched>,
    ) {
        for id in std::mem::take(&mut self.top.restyled) {
            if self.backdrop_mut(id).is_none() {
                continue;
            }
            let key = key(id);
            let state = PartState::default();
            let (style, _) = key.resolve(self, state, &[], matched);
            let target = Look::of(&style);
            let before = self
                .backdrop_mut(id)
                .and_then(|backdrop| backdrop.target.clone())
                .or_else(|| {
                    let style = key.starting(self, matched)?;
                    Some(Look::of(&style))
                });
            let mut shown = target.clone();
            let transitions =
                style.transition.as_deref().unwrap_or_default();
            if let Some(before) = before {
                for property in MOVES {
                    let values = (
                        before.value(property),
                        target.value(property),
                    );
                    if let Some(value) = key.transition(
                        self,
                        property,
                        values,
                        transitions,
                    ) {
                        shown.set(property, value);
                    }
                }
            }
            if let Some(backdrop) = self.backdrop_mut(id) {
                backdrop.target = Some(target);
            }
            self.show_backdrop(id, shown);
        }
        self.find_backdrops();
    }

    /// Notes which backdrops are there. What their nodes are in can hide
    /// them without the nodes changing.
    fn find_backdrops(&mut self) {
        for window in 0..self.windows.len() {
            for at in 0..self.windows[window].top.len() {
                let id = self.windows[window].top[at].node;
                let there = self.showed(id);
                let state = &mut self.windows[window];
                let backdrop = &mut state.top[at].backdrop;
                if backdrop.there != there {
                    backdrop.there = there;
                    if backdrop.shown.draws() {
                        state.damage.add(state.size.to_rect());
                    }
                }
            }
        }
    }

    /// Has the backdrop of `id` show `property` as `value`.
    pub(super) fn write_backdrop(
        &mut self,
        id: NodeId,
        property: Property,
        value: AnimatedValue,
    ) {
        if let Some(backdrop) = self.backdrop_mut(id) {
            let mut shown = backdrop.shown.clone();
            shown.set(property, value);
            self.show_backdrop(id, shown);
        }
    }

    /// Stops what moves the backdrop of `id`.
    pub(super) fn stop_backdrop(&mut self, id: NodeId) {
        self.motions.running.retain(|track| {
            track.node != id
                || !matches!(
                    track.what,
                    Moves::Pseudo {
                        part: PseudoElement::Backdrop,
                        ..
                    }
                )
        });
    }

    fn show_backdrop(&mut self, id: NodeId, shown: Look) {
        for window in &mut self.windows {
            for entry in &mut window.top {
                if entry.node != id || entry.backdrop.shown == shown {
                    continue;
                }
                if entry.backdrop.draws() || shown.draws() {
                    window.damage.add(window.size.to_rect());
                }
                entry.backdrop.shown = shown.clone();
            }
        }
    }

    fn backdrop_mut(&mut self, id: NodeId) -> Option<&mut Backdrop> {
        self.windows
            .iter_mut()
            .flat_map(|window| &mut window.top)
            .find(|entry| entry.node == id)
            .map(|entry| &mut entry.backdrop)
    }

    /// Paints `backdrop` over the whole window.
    pub(super) fn paint_backdrop<S: Sink>(
        backdrop: &Backdrop,
        to: &mut Painting<'_, S>,
    ) {
        let look = &backdrop.shown;
        let area = to.window;
        if !backdrop.draws() || !to.wants(area) {
            return;
        }
        let mut style = look.style();
        // A colour alone fades by itself, without a picture to fade.
        let fades = look.opacity < 1.0 && look.gradients.is_some();
        if fades {
            to.sink.push_mask(
                Affine::IDENTITY,
                Mask::rect(area.scale_from_origin(to.scale))
                    .opacity(look.opacity),
            );
        } else if let Some(color) = &mut style.background_color {
            *color = color.multiply_alpha(look.opacity as f32);
        }
        let mut list = DisplayList::default();
        record_box(&style, area.size(), &mut list);
        replay_at(&list, area, to.scale, to.sink);
        if fades {
            to.sink.pop_mask();
        }
    }
}
