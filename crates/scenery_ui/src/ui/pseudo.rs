//! Painted parts share the owner's selector ancestry and inherited values.
//! Each instance has its own state, cascade and motion keys. Only the
//! owner knows which properties it paints and where to report damage.

use super::cascade::Matched;
use super::motion::Moves;
use super::transition::{timing_for, tween};
use super::{NodeId, Ui};
use crate::style::{
    AnimatedValue, BoxStyle, BoxTransition, Class, Property,
};
use scenery_ui_style::{
    Cascade, Inherited, PartState, PseudoElement, State,
};
use std::time::Duration;

/// One painted part on an owner. Instances distinguish peers, such as
/// the two axes' thumbs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    ) -> (BoxStyle, Inherited) {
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
            return (BoxStyle::INITIAL, inherited.clone());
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
        (resolved.boxed, resolved.inherited)
    }

    /// The style it appears from, if `@starting-style` has one for it and
    /// its owner wasn't there before.
    pub(super) fn starting(
        self,
        ui: &Ui,
        matched: &mut Vec<Matched>,
    ) -> Option<BoxStyle> {
        let slot = self.node.slot();
        let inherited = &ui.inherited[slot];
        let owner = ui.state(self.node, inherited.disabled);
        let part = Some((self.part, PartState::default()));
        if !ui.uses_starting
            || !ui.match_starting(self.node, (owner, part), matched)
        {
            return None;
        }
        let resolved = Cascade {
            rules: matched,
            style: None,
            state: State::NONE,
            moving: &[],
        }
        .resolve(inherited, ui.shown_box(slot));
        Some(resolved.boxed)
    }

    fn movement(self, property: Property) -> Moves {
        Moves::Pseudo {
            part: self.part,
            instance: self.instance,
            property,
        }
    }

    /// Starts, turns or stops the transition of `property`, whose value
    /// was `from` and is now `to`, as `transitions` say. Returns what it
    /// shows at the frame's time, if it moves.
    pub(super) fn transition(
        self,
        ui: &mut Ui,
        property: Property,
        (from, to): (Option<AnimatedValue>, Option<AnimatedValue>),
        transitions: &[BoxTransition],
    ) -> Option<AnimatedValue> {
        let what = self.movement(property);
        let at = ui.motions.find(self.node, what);
        if at.is_none() && from == to {
            return None;
        }
        let transitions = ui.motions.allowed(transitions);
        let tracks = &mut ui.motions.running;
        let Some(timing) = timing_for(transitions, property) else {
            if let Some(at) = at {
                tracks.swap_remove(at);
            }
            return None;
        };
        let now = ui.clock.motion();
        let what = (self.node, what);
        let at = tween(tracks, what, now, at, timing, to, || from)?;
        tracks[at].value(now)
    }
}

/// The final sample lets an owner resume following inherited values.
pub(super) enum Sample {
    Moving(AnimatedValue),
    Finished(AnimatedValue),
}

impl Ui {
    /// Sample painted parts after layout, when their interaction states
    /// are known. Each owner writes the value and marks its own damage.
    pub(super) fn sample_parts(&mut self, now: Duration) {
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
            let node = track.node;
            if !self.contains(node) || !self.showed(node) {
                self.motions.running.swap_remove(i);
                continue;
            }
            if track.waits(now).is_some() {
                i += 1;
                continue;
            }
            let blend = track
                .blend
                .as_ref()
                .expect("a part moves between style values");
            let over = track.is_over(now);
            let value = if over {
                Sample::Finished(blend.to.clone())
            } else {
                Sample::Moving(blend.at(track.progress(now)))
            };
            let target = Target {
                node,
                part,
                instance,
            };
            self.write_part(target, property, value);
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
        value: Sample,
    ) {
        match target.part {
            PseudoElement::Scrollbar
            | PseudoElement::ScrollbarThumb
            | PseudoElement::ScrollbarTrack
            | PseudoElement::ScrollbarButton => {
                self.write_bar(target, property, value);
            }
            PseudoElement::Backdrop => {
                let (Sample::Moving(value) | Sample::Finished(value)) =
                    value;
                self.write_backdrop(target.node, property, value);
            }
        }
    }
}
