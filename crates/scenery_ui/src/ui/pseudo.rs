//! Painted parts share the owner's selector ancestry and inherited values.
//! Each instance has its own state, cascade and motion keys. Only the
//! owner knows which properties it paints and where to report damage.

use super::cascade::Matched;
use super::motion::Moves;
use super::transition::tween;
use super::{NodeId, Ui};
use crate::style::{AnimatedValue, BoxStyle, Class, Property};
use scenery_ui_style::{Cascade, PartState, PseudoElement, State};
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub node: NodeId,
    pub part: PseudoElement,
    pub instance: u8,
}

impl Target {
    pub(super) fn resolve(
        self,
        ui: &mut Ui,
        state: PartState,
        defaults: &[Class],
        matched: &mut Vec<Matched>,
    ) -> BoxStyle {
        let slot = self.node.slot();
        let inherited = &ui.inherited[slot];
        let owner = ui.state(self.node, inherited.disabled);
        ui.match_target(
            self.node,
            (owner, Some((self.part, state))),
            matched,
        );
        // Default rules precede even a less specific author rule.
        let authors = matched.len();
        for class in defaults {
            for &index in class.info().rules {
                let rule = &class.sheet().rules()[usize::from(index)];
                if let Some((part, conditions)) = rule.pseudo
                    && part == self.part
                    && conditions.matches(state)
                    && rule.media.matches(ui.viewing(self.node, rule))
                {
                    matched.push((0, rule));
                }
            }
        }
        if matched.is_empty() {
            return BoxStyle::INITIAL;
        }
        matched.rotate_left(authors);
        let resolved = Cascade {
            rules: matched,
            style: None,
            state: State::NONE,
            moving: &[],
        }
        .resolve(inherited, ui.shown_box(slot));
        ui.uses[slot] |= resolved.uses;
        resolved.boxed
    }

    /// Retarget only the fields this part paints. A width change here
    /// never invalidates the originating node's layout.
    pub(super) fn transition(
        self,
        ui: &mut Ui,
        was: &BoxStyle,
        to: &BoxStyle,
        properties: &[Property],
    ) {
        let text = &ui.inherited[self.node.slot()].text;
        let tracks = &mut ui.motions.running;
        let now = ui.clock.motion();
        for &property in properties {
            let what = Moves::Pseudo {
                part: self.part,
                instance: self.instance,
                property,
            };
            let at = tracks
                .iter()
                .position(|t| t.node == self.node && t.what == what);
            let timing = to
                .transition
                .iter()
                .flat_map(|ts| ts.iter())
                .rfind(|t| t.properties.contains(property));
            if let Some(timing) =
                timing.filter(|_| !ui.skips_transitions)
            {
                if at.is_some()
                    || property.differs((was, text), (to, text))
                {
                    tween(
                        tracks,
                        (self.node, what),
                        now,
                        at,
                        timing,
                        property.value(to, text),
                        || property.value(was, text),
                    );
                }
            } else if let Some(at) = at {
                tracks.swap_remove(at);
            }
        }
    }
}

impl Ui {
    /// Sample painted parts after layout, when their interaction states
    /// are known. Each owner writes the value and marks its own damage.
    pub(super) fn sample_parts(
        &mut self,
        now: Duration,
        refreshed: bool,
    ) {
        let mut i = 0;
        while i < self.motions.running.len() {
            let track = &self.motions.running[i];
            let Moves::Pseudo {
                part,
                instance,
                property,
            } = track.what
            else {
                i += 1;
                continue;
            };
            // A refreshed part starts from its target. Otherwise the
            // previous frame already holds the start value during a delay.
            if !refreshed
                && self.contains(track.node)
                && track.waits(now).is_some()
            {
                i += 1;
                continue;
            }
            let node = track.node;
            if !self.contains(node) || !self.showed(node) {
                self.motions.running.swap_remove(i);
                continue;
            }
            let blend = track
                .blend
                .as_ref()
                .expect("a part moves between style values");
            let over = track.is_over(now);
            let value = if over {
                blend.to.clone()
            } else {
                blend.at(track.progress(now))
            };
            let target = Target {
                node,
                part,
                instance,
            };
            self.write_part(target, property, value, over);
            if over {
                self.motions.running.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn write_part(
        &mut self,
        target: Target,
        property: Property,
        value: AnimatedValue,
        over: bool,
    ) {
        match target.part {
            PseudoElement::Scrollbar
            | PseudoElement::ScrollbarThumb
            | PseudoElement::ScrollbarTrack => {
                self.write_bar(target, property, value, over);
            }
        }
    }
}
