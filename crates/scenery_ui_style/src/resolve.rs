//! Resolving a [`Style`] for a node: its computed box style, and what it
//! passes on to the nodes in it.

use std::cell::Cell;
use std::sync::Arc;

use peniko::Color;

use super::animate::AnimatedValue;
use super::property::{Declaration, Properties, Property, Style};
use super::sheet::{Rule, State};
use super::transition::{Declared, Time};
use super::uses::{Noted, Uses};
use super::value::{
    ColorValue, Context, Keyword, Length, Specified, Value, Var,
    VarValue,
};
use super::{Anchoring, BoxStyle, Overflow, Presence, TextStyle};

/// What a node passes on to those in it. Shared: a node that changes
/// none of it has its parent's.
#[doc(hidden)]
#[derive(Clone, Debug, Default)]
pub struct Inherited {
    /// Its text style.
    pub text: Arc<TextStyle>,
    pub(super) vars: Arc<Vars>,
    /// Whether it shows, and how it meets the pointer.
    pub presence: Presence,
    /// Whether it ignores input, as all in it then do.
    pub disabled: bool,
}

impl PartialEq for Inherited {
    fn eq(&self, other: &Self) -> bool {
        // Nodes that override nothing share, so most comparisons end at
        // the pointer.
        self.disabled == other.disabled
            && self.presence == other.presence
            && (Arc::ptr_eq(&self.text, &other.text)
                || self.text == other.text)
            && (Arc::ptr_eq(&self.vars, &other.vars)
                || self.vars == other.vars)
    }
}

impl Inherited {
    /// Each variable that holds, and what it does.
    #[cfg(feature = "devtools")]
    pub fn variables(
        &self,
    ) -> impl Iterator<Item = (Var, VarValue)> + '_ {
        self.vars.0.iter().cloned()
    }

    /// The time `var` holds here, in seconds; `None` if it isn't set, or
    /// holds something else.
    #[must_use]
    pub fn time(&self, var: Var) -> Option<f64> {
        self.context().part::<Time>(&Value::Var(var, None))
    }

    /// The length `var` holds here, in logical pixels; `None` if it isn't
    /// set, or holds something else. Adds what that depends on to `uses`.
    #[must_use]
    pub fn length(&self, var: Var, uses: &mut Uses) -> Option<f64> {
        let cx = self.context();
        let length = cx.part::<Length>(&Value::Var(var, None));
        *uses |= cx.uses.get();
        length
    }

    /// The colour `var` holds here; `None` if it isn't set, or holds
    /// something else. Adds what that depends on to `uses`.
    #[must_use]
    pub fn color(&self, var: Var, uses: &mut Uses) -> Option<Color> {
        let cx = self.context();
        let color = cx.part::<ColorValue>(&Value::Var(var, None));
        *uses |= cx.uses.get();
        color
    }

    fn context(&self) -> Context<'_> {
        Context {
            font_size: self.text.font_size,
            color: self.text.color,
            vars: &self.vars,
            uses: Noted::new(),
            calculated: Cell::new(false),
        }
    }

    /// What differs in `after` for the nodes in this one.
    #[must_use]
    pub fn changes(&self, after: &Self) -> Uses {
        if self.disabled != after.disabled {
            return Uses::ALL;
        }
        let mut changes = Uses::NONE;
        if self.presence != after.presence {
            changes |= Uses::PRESENCE;
        }
        if !Arc::ptr_eq(&self.text, &after.text)
            && self.text != after.text
        {
            changes |= Uses::TEXT;
            if self.text.font_size != after.text.font_size {
                changes |= Uses::FONT_SIZE;
            }
            if self.text.color != after.text.color {
                changes |= Uses::COLOR;
            }
        }
        if !Arc::ptr_eq(&self.vars, &after.vars) {
            changes |= self.vars.changes(&after.vars);
        }
        changes
    }

    /// What a node passes on once its parent does `parent`, where the
    /// node uses nothing that changed and so needn't be resolved again:
    /// the parent's, but for what it sets itself.
    #[must_use]
    pub fn kept_in(&self, uses: Uses, parent: &Self) -> Self {
        let pick = |part| {
            if uses.intersects(part) { self } else { parent }
        };
        Self {
            text: Arc::clone(&pick(Uses::TEXT).text),
            vars: Arc::clone(&pick(Uses::VARS).vars),
            presence: pick(Uses::PRESENCE).presence,
            disabled: self.disabled,
        }
    }
}

/// The custom properties that hold in some subtree.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Vars(Vec<(Var, VarValue)>);

impl Vars {
    pub(super) fn get(&self, var: Var) -> Option<&VarValue> {
        self.0.iter().find(|(v, _)| *v == var).map(|(_, v)| v)
    }

    /// Each variable that differs in `after`, if any does.
    fn changes(&self, after: &Self) -> Uses {
        // Set by the same declarations, so in the same order.
        let aligned = self.0.len() == after.0.len()
            && self.0.iter().zip(&after.0).all(|(a, b)| a.0 == b.0);
        let mut changes = Uses::NONE;
        if aligned {
            for (before, after) in self.0.iter().zip(&after.0) {
                if before.1 != after.1 {
                    changes |= Uses::VARS | Uses::var(before.0);
                }
            }
            return changes;
        }
        for (one, other) in [(self, after), (after, self)] {
            for (var, value) in &one.0 {
                if other.get(*var) != Some(value) {
                    changes |= Uses::VARS | Uses::var(*var);
                }
            }
        }
        changes
    }

    /// Replaces each that stands for others with what those hold, and
    /// drops those that end at nothing or go round in a circle.
    fn follow(&mut self) {
        let follows = |(_, value): &(Var, VarValue)| match value {
            VarValue::Var(_) => true,
            VarValue::Calc(calc) => calc.has_vars(),
            _ => false,
        };
        if !self.0.iter().any(follows) {
            return;
        }
        let held = self.clone();
        self.0.retain_mut(|(_, value)| {
            match held.settled(value, 0) {
                Some(settled) => {
                    *value = settled;
                    true
                }
                None => false,
            }
        });
    }

    /// What `value` is without other variables, `depth` variables from
    /// where it was asked; `None` if it is nothing.
    fn settled(
        &self,
        value: &VarValue,
        depth: usize,
    ) -> Option<VarValue> {
        // A chain longer than there are variables is a circle.
        if depth > self.0.len() {
            return None;
        }
        let held = |var| self.settled(self.get(var)?, depth + 1);
        match value {
            VarValue::Var(next) => held(*next),
            VarValue::Calc(calc) if calc.has_vars() => {
                Some(VarValue::from_calc(calc.with_vars(held)?))
            }
            value => Some(value.clone()),
        }
    }

    fn set(&mut self, var: Var, value: VarValue) {
        match self.0.iter_mut().find(|(v, _)| *v == var) {
            Some((_, held)) => *held = value,
            None => self.0.push((var, value)),
        }
    }
}

/// What a node's style comes to.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// Its own box.
    pub boxed: BoxStyle,
    /// What it passes on.
    pub inherited: Inherited,
    /// What it uses of what its parent passes on.
    pub uses: Uses,
}

/// Everything that styles a node: the rules it matches and its own style.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Cascade<'a> {
    /// The rules it matches, each over those before and after its place
    /// among them.
    pub rules: &'a [(u64, &'static Rule)],
    /// Its own style, over every rule.
    pub style: Option<&'a Style>,
    /// What holds of it.
    pub state: State,
    /// The values of properties that are moving, over all it is told, as
    /// CSS's transitions are.
    pub moving: &'a [(Property, AnimatedValue)],
}

impl Cascade<'_> {
    /// The declarations that hold, each over those before.
    fn holding(&self) -> impl Iterator<Item = &Declaration> {
        let own = self.style.into_iter();
        self.rules
            .iter()
            .flat_map(|(_, rule)| rule.declarations)
            .chain(own.flat_map(|style| style.holding(self.state)))
    }

    /// What this makes of a node in a parent that passes on `parent` and
    /// whose own box is `parent_box`.
    #[must_use]
    pub fn resolve(
        &self,
        parent: &Inherited,
        parent_box: &BoxStyle,
    ) -> Resolved {
        let uses = Noted::new();
        let vars = self.resolve_vars(&parent.vars, &uses);
        let mut to = Resolving {
            boxed: BoxStyle::INITIAL,
            text: None,
            presence: parent.presence,
            parent_box,
            parent_presence: parent.presence,
            parent_text: &parent.text,
            text_before: &parent.text,
            transition: Declared::default(),
            cx: Context {
                font_size: parent.text.font_size,
                color: parent.text.color,
                vars: &vars,
                uses,
                calculated: Cell::new(false),
            },
        };
        // The font size first, from the parent's, then the colour: what
        // the others' `em` and `currentcolor` mean.
        for declaration in self.holding() {
            if let Declaration::FontSize(_) = declaration {
                declaration.apply(&mut to);
            }
        }
        to.move_text(self.moving, |p| p == Property::FontSize);
        if let Some(text) = &to.text {
            to.cx.font_size = text.font_size;
        }
        for declaration in self.holding() {
            if let Declaration::Color(_) = declaration {
                declaration.apply(&mut to);
            }
        }
        to.move_text(self.moving, |p| p == Property::Color);
        if let Some(text) = &to.text {
            to.cx.color = text.color;
        }
        for declaration in self.holding() {
            match declaration {
                Declaration::FontSize(_) | Declaration::Color(_) => {}
                declaration => declaration.apply(&mut to),
            }
        }
        to.move_text(self.moving, |p| {
            !matches!(p, Property::FontSize | Property::Color)
        });
        for (property, value) in self.moving {
            let color = to.cx.color;
            property.write_box(value.clone(), &mut to.boxed, color);
        }
        let Resolving {
            mut boxed,
            text,
            presence,
            cx,
            transition,
            ..
        } = to;
        boxed.transition =
            transition.compute(parent_box.transition.as_deref(), &cx);
        finish(&mut boxed, &cx);
        let uses = cx.uses.get();
        let text = match text {
            Some(text) if text != *parent.text => Arc::new(text),
            _ => Arc::clone(&parent.text),
        };
        let inherited = Inherited {
            text,
            vars,
            presence,
            disabled: self.state.contains(State::DISABLED),
        };
        Resolved {
            boxed,
            inherited,
            uses,
        }
    }

    /// What this makes of a node that [`resolve`](Self::resolve) made
    /// `boxed` and `inherited` of, after its own style changed only in
    /// what it sets `changed` to, as
    /// [`Difference::Values`](super::Difference) says.
    ///
    /// Its rules don't matter, as its own style is over them all. What
    /// it uses is only what `changed` does.
    #[must_use]
    pub fn resolve_only(
        &self,
        changed: Properties,
        (boxed, inherited): (&BoxStyle, &Inherited),
        parent: &Inherited,
        parent_box: &BoxStyle,
    ) -> Resolved {
        let mut to = Resolving {
            boxed: boxed.clone(),
            text: None,
            presence: inherited.presence,
            parent_box,
            parent_presence: parent.presence,
            parent_text: &parent.text,
            text_before: &inherited.text,
            transition: Declared::default(),
            cx: Context {
                font_size: inherited.text.font_size,
                color: inherited.text.color,
                vars: &inherited.vars,
                uses: Noted::new(),
                calculated: Cell::new(false),
            },
        };
        let own = self.style.into_iter();
        for declaration in
            own.flat_map(|style| style.holding(self.state))
        {
            if changed.has(declaration) {
                declaration.apply(&mut to);
            }
        }
        let Resolving {
            mut boxed,
            text,
            presence,
            cx,
            ..
        } = to;
        finish(&mut boxed, &cx);
        let uses = cx.uses.get();
        let text = match text {
            Some(text) if text == *parent.text => {
                Arc::clone(&parent.text)
            }
            Some(text) if text != *inherited.text => Arc::new(text),
            _ => Arc::clone(&inherited.text),
        };
        let inherited = Inherited {
            text,
            vars: Arc::clone(&inherited.vars),
            presence,
            disabled: inherited.disabled,
        };
        Resolved {
            boxed,
            inherited,
            uses,
        }
    }

    fn resolve_vars(
        &self,
        parent: &Arc<Vars>,
        uses: &Noted,
    ) -> Arc<Vars> {
        let mut own: Option<Vars> = None;
        for declaration in self.holding() {
            if let Declaration::Var(var, value) = declaration {
                own.get_or_insert_with(|| Vars::clone(parent))
                    .set(*var, value.clone());
            }
        }
        if own.is_some() {
            uses.add(Uses::VARS);
        }
        match own {
            Some(mut own) if own != **parent => {
                own.follow();
                Arc::new(own)
            }
            _ => Arc::clone(parent),
        }
    }
}

/// Settles what a box's declarations leave open.
fn finish(boxed: &mut BoxStyle, cx: &Context<'_>) {
    // Only where they show, so text colours don't make styles that look
    // alike differ.
    boxed.color_border(|| cx.color());
    if boxed.has_outline() {
        boxed.outline_color.get_or_insert_with(|| cx.color());
    }
    // Told only what it is anyway, so that it is as those told nothing.
    if boxed.anchoring.as_deref() == Some(&Anchoring::INITIAL) {
        boxed.anchoring = None;
    }
    boxed.opacity = boxed.opacity.clamp(0.0, 1.0);
    // As CSS computes them: an axis that can't scroll beside one that
    // can is made to.
    let (x, y) = (boxed.overflow_x, boxed.overflow_y);
    if x.scrolls() != y.scrolls() {
        let scrolling = |axis: Overflow| match axis {
            Overflow::Visible => Overflow::Auto,
            Overflow::Clip => Overflow::Hidden,
            axis => axis,
        };
        boxed.overflow_x = scrolling(x);
        boxed.overflow_y = scrolling(y);
    }
}

/// A node's style being worked out.
pub(super) struct Resolving<'a> {
    pub(super) boxed: BoxStyle,
    /// Its text style, if it sets any of it.
    text: Option<TextStyle>,
    pub(super) presence: Presence,
    pub(super) parent_box: &'a BoxStyle,
    pub(super) parent_presence: Presence,
    pub(super) parent_text: &'a TextStyle,
    /// What its own text style starts as.
    text_before: &'a TextStyle,
    /// What is said of its transitions.
    pub(super) transition: Declared<'a>,
    pub(super) cx: Context<'a>,
}

/// Whether a property takes its parent's value when unset.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Inherits {
    Yes,
    No,
}

/// Where a property's value comes from.
pub(super) enum Picked<T> {
    Is(T),
    Inherit,
    Initial,
}

impl Resolving<'_> {
    /// Its own text style.
    pub(super) fn text_mut(&mut self) -> &mut TextStyle {
        self.cx.uses.add(Uses::TEXT);
        self.text.get_or_insert_with(|| self.text_before.clone())
    }

    /// Puts the values that are moving, of the text's properties that
    /// `which` picks, over what is declared.
    fn move_text(
        &mut self,
        moving: &[(Property, AnimatedValue)],
        which: impl Fn(Property) -> bool,
    ) {
        for (property, value) in moving {
            if property.is_text() && which(*property) {
                property.write_text(value.clone(), self.text_mut());
            }
        }
    }

    /// Keeps `property`'s value, which was calculated, to what the
    /// property takes, as CSS does.
    pub(super) fn keep_in_range(&mut self, property: Property) {
        let text = self.text.as_ref().unwrap_or(self.text_before);
        let Some(value) = property.get(&self.boxed, text) else {
            return;
        };
        let value = property.limit(value);
        if !property.is_text() {
            property.set_box(value, &mut self.boxed);
        } else if let Some(text) = &mut self.text {
            property.set_text(value, text);
        }
    }

    /// Looks up variables, and what `unset` means for the property.
    pub(super) fn pick<T: Specified>(
        &self,
        value: &Value<T>,
        inherits: Inherits,
    ) -> Picked<T::Computed> {
        let keyword = match value {
            Value::Keyword(keyword) => *keyword,
            value => match self.cx.part(value) {
                Some(value) => return Picked::Is(value),
                None => Keyword::Unset,
            },
        };
        match (keyword, inherits) {
            (Keyword::Inherit, _)
            | (Keyword::Unset, Inherits::Yes) => Picked::Inherit,
            (Keyword::Initial, _)
            | (Keyword::Unset, Inherits::No) => Picked::Initial,
        }
    }
}

#[cfg(test)]
mod tests {
    use peniko::Color;

    use super::super::{
        BoxShadow, BoxTransition, Cursor, CursorIcon, Difference,
        Dimension, Easing, Edges, Property, Shadow, Styled,
        Transition, current_color, em, ms, pct, px, rem, var,
    };
    use super::*;

    const RED: Color = Color::from_rgb8(255, 0, 0);
    const BLUE: Color = Color::from_rgb8(0, 0, 255);

    fn resolve(
        style: &Style,
        state: State,
        parent: &Inherited,
    ) -> (BoxStyle, Inherited) {
        resolve_in(style, state, parent, &BoxStyle::INITIAL)
    }

    fn resolve_in(
        style: &Style,
        state: State,
        parent: &Inherited,
        parent_box: &BoxStyle,
    ) -> (BoxStyle, Inherited) {
        let cascade = Cascade {
            rules: &[],
            style: Some(style),
            state,
            moving: &[],
        };
        let Resolved {
            boxed, inherited, ..
        } = cascade.resolve(parent, parent_box);
        (boxed, inherited)
    }

    fn plain(style: &Style) -> BoxStyle {
        resolve(style, State::NONE, &Inherited::default()).0
    }

    fn in_px(edges: Edges) -> Edges<Dimension> {
        Edges {
            top: Dimension::Px(edges.top),
            right: Dimension::Px(edges.right),
            bottom: Dimension::Px(edges.bottom),
            left: Dimension::Px(edges.left),
        }
    }

    #[test]
    fn sides_follow_css() {
        let style = Style::new()
            .padding((px(1.0), px(2.0)))
            .margin((px(1.0), px(2.0), px(3.0)))
            .border_width((px(1.0), px(2.0), px(3.0), px(4.0)));
        let style = plain(&style);
        assert_eq!(style.padding, Edges::symmetric(1.0, 2.0));
        let margin = Edges {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 2.0,
        };
        assert_eq!(style.margin, in_px(margin));
        assert_eq!(style.border_width.left, 4.0);
    }

    #[test]
    fn a_property_set_again_is_replaced() {
        let once = Style::new().width(px(2.0));
        assert_eq!(Style::new().width(px(1.0)).width(px(2.0)), once);
    }

    #[test]
    fn states_beat_the_base_whatever_the_order() {
        let style = Style::new()
            .active(|s| s.background(BLUE))
            .hover(|s| s.background(RED))
            .background(Color::WHITE);
        let background = |state| {
            resolve(&style, state, &Inherited::default())
                .0
                .background_color
        };
        assert_eq!(background(State::NONE), Some(Color::WHITE));
        assert_eq!(background(State::ACTIVE), Some(BLUE));
        // As specific as each other, so the later wins.
        assert_eq!(
            background(State::ACTIVE | State::HOVER),
            Some(RED)
        );
        // Both at once is more specific than either.
        let both = style
            .clone()
            .hover(|s| s.active(|s| s.background(Color::BLACK)))
            .hover(|s| s.background(BLUE));
        let (both, _) = resolve(
            &both,
            State::ACTIVE | State::HOVER,
            &Inherited::default(),
        );
        assert_eq!(both.background_color, Some(Color::BLACK));
    }

    #[test]
    fn lengths_count_in_the_right_font_size() {
        let (_, parent) = resolve(
            &Style::new().font_size(px(10.0)),
            State::NONE,
            &Inherited::default(),
        );
        // `em` in the font size is the parent's, elsewhere its own,
        // whichever is set first.
        let style = Style::new()
            .width(em(3.0))
            .height(rem(1.0))
            .min_width(pct(50.0))
            .font_size(em(2.0));
        let (style, inherited) =
            resolve(&style, State::NONE, &parent);
        assert_eq!(inherited.text.font_size, 20.0);
        assert_eq!(style.width, Dimension::Px(60.0));
        assert_eq!(style.height, Dimension::Px(16.0));
        assert_eq!(style.min_width, Dimension::Percent(0.5));
    }

    #[test]
    fn what_changes_nothing_inherited_shares_it() {
        let parent = Inherited::default();
        let style = Style::new().width(px(1.0)).color(Color::BLACK);
        let (_, inherited) = resolve(&style, State::NONE, &parent);
        assert!(Arc::ptr_eq(&inherited.text, &parent.text));
        assert!(Arc::ptr_eq(&inherited.vars, &parent.vars));
    }

    #[test]
    fn variables_reach_down_and_can_be_overridden() {
        let surface = var("surface");
        let (_, outer) = resolve(
            &Style::new().set_var(surface, RED),
            State::NONE,
            &Inherited::default(),
        );
        let style = Style::new().background(surface);
        let (own, _) = resolve(&style, State::NONE, &outer);
        assert_eq!(own.background_color, Some(RED));
        let style = style.set_var(surface, BLUE);
        let (own, _) = resolve(&style, State::NONE, &outer);
        assert_eq!(
            own.background_color,
            Some(BLUE),
            "its own counts"
        );
    }

    #[test]
    fn a_variable_that_means_nothing_unsets() {
        let (_, parent) = resolve(
            &Style::new().color(RED).set_var(var("gap"), px(4.0)),
            State::NONE,
            &Inherited::default(),
        );
        let style = Style::new()
            .color(var("missing"))
            .background(var("gap"))
            .width(var("gap"))
            .z_index(var("gap"));
        let (own, inherited) = resolve(&style, State::NONE, &parent);
        assert_eq!(inherited.text.color, RED, "colour inherits");
        assert_eq!(own.background_color, None, "background doesn't");
        assert_eq!(own.width, Dimension::Px(4.0));
        assert_eq!(own.z_index, None, "a length isn't a level");
    }

    #[test]
    fn levels_are_whole_numbers() {
        let style = Style::new().z_index(var("level"));
        let level = |number: f64| {
            plain(&style.clone().set_var(var("level"), number))
                .z_index
        };
        assert_eq!(level(3.0), Some(3));
        assert_eq!(level(1.5), None);
        assert_eq!(level(1e12), None);
    }

    #[test]
    fn variables_can_stand_for_others() {
        let style = Style::new()
            .set_var(var("a"), var("b"))
            .set_var(var("b"), var("c"))
            .set_var(var("c"), RED)
            .set_var(var("round"), var("again"))
            .set_var(var("again"), var("round"))
            .background(var("a"))
            .border_width(px(1.0))
            .border_color(var("round"));
        let own = plain(&style);
        assert_eq!(own.background_color, Some(RED));
        assert_eq!(own.border_color, Edges::all(Some(Color::BLACK)));
    }

    #[test]
    fn keywords_work_on_any_property() {
        let (_, parent) = resolve(
            &Style::new().color(RED),
            State::NONE,
            &Inherited::default(),
        );
        let parent_box = BoxStyle {
            width: Dimension::Px(7.0),
            ..BoxStyle::INITIAL
        };
        let style = Style::new()
            .width(Keyword::Inherit)
            .color(Keyword::Initial);
        let (own, inherited) =
            resolve_in(&style, State::NONE, &parent, &parent_box);
        assert_eq!(own.width, Dimension::Px(7.0));
        assert_eq!(inherited.text.color, Color::BLACK);
    }

    #[test]
    fn shadows_count_in_the_nodes_font_and_variables() {
        let shadow = Shadow::new(px(0.0), em(0.5))
            .blur(var("soft"))
            .color(var("shade"));
        let style = Style::new()
            .font_size(px(20.0))
            .set_var(var("soft"), px(6.0))
            .box_shadow([shadow.clone().inset(), shadow]);
        assert_eq!(plain(&style).box_shadow, None, "no such colour");
        let own = plain(&style.set_var(var("shade"), BLUE));
        let outer = BoxShadow {
            x: 0.0,
            y: 10.0,
            blur: 6.0,
            spread: 0.0,
            color: BLUE,
            inset: false,
        };
        let inner = BoxShadow {
            inset: true,
            ..outer
        };
        assert_eq!(
            own.box_shadow.as_deref(),
            Some(&[inner, outer][..])
        );
    }

    /// Every kind of change: to a box, to what is inherited, to values
    /// that depend on others, and in and out of a state.
    #[test]
    fn resolving_what_changed_is_as_resolving_it_all() {
        let (parent_box, parent) = resolve(
            &Style::new()
                .font_size(px(20.0))
                .width(px(7.0))
                .set_var(var("gap"), px(3.0)),
            State::NONE,
            &Inherited::default(),
        );
        let base = Style::new()
            .font_size(em(2.0))
            .color(RED)
            .width(px(1.0))
            .background(RED)
            .border_width(px(1.0))
            .border_color(BLUE)
            .font_weight(700.0)
            .opacity(0.5)
            .cursor(Cursor::Auto)
            .hover(|s| s.height(px(1.0)).background(BLUE));
        let changes: [fn(Style) -> Style; 11] = [
            |s| s.width(em(1.0)),
            |s| s.width(var("gap")),
            |s| s.width(var("missing")),
            |s| s.width(Keyword::Inherit),
            |s| s.background(current_color()).opacity(4.0),
            |s| s.border_color(current_color()),
            |s| s.border_color(Keyword::Unset),
            |s| s.font_weight(400.0),
            |s| s.font_weight(Keyword::Inherit).width(px(2.0)),
            |s| s.cursor(CursorIcon::Text),
            |s| s.hover(|s| s.height(em(2.0))),
        ];
        for state in [State::NONE, State::HOVER] {
            let (boxed, inherited) =
                resolve_in(&base, state, &parent, &parent_box);
            for (at, change) in changes.iter().enumerate() {
                let after = change(base.clone());
                let Difference::Values(changed) =
                    base.difference(&after)
                else {
                    panic!("change {at} is only of values");
                };
                let cascade = Cascade {
                    rules: &[],
                    style: Some(&after),
                    state,
                    moving: &[],
                };
                let only = cascade.resolve_only(
                    changed,
                    (&boxed, &inherited),
                    &parent,
                    &parent_box,
                );
                assert_eq!(
                    (only.boxed, only.inherited),
                    resolve_in(&after, state, &parent, &parent_box),
                    "change {at} in {state:?}"
                );
            }
        }
    }

    #[test]
    fn what_others_depend_on_changes_the_whole_style() {
        let base = Style::new()
            .width(px(1.0))
            .color(RED)
            .font_size(px(10.0))
            .border_width(px(1.0))
            .set_var(var("gap"), px(1.0));
        let changes: [fn(Style) -> Style; 6] = [
            |s| s.color(BLUE),
            |s| s.font_size(px(12.0)),
            |s| s.border_width(px(0.0)),
            |s| s.set_var(var("gap"), px(2.0)),
            |s| s.height(px(1.0)),
            |_| Style::new().width(px(2.0)),
        ];
        for (at, change) in changes.iter().enumerate() {
            let after = change(base.clone());
            assert_eq!(
                base.difference(&after),
                Difference::Whole,
                "change {at}"
            );
        }
        let same = base.clone().width(px(1.0));
        assert_eq!(base.difference(&same), Difference::None);
    }

    #[test]
    fn an_axis_beside_one_that_scrolls_scrolls_too() {
        let axes = |style: Style| {
            let boxed = plain(&style);
            (boxed.overflow_x, boxed.overflow_y)
        };
        let scrolls = Style::new().overflow_y(Overflow::Scroll);
        assert_eq!(axes(scrolls), (Overflow::Auto, Overflow::Scroll));
        let clips = Style::new()
            .overflow_x(Overflow::Clip)
            .overflow_y(Overflow::Hidden);
        assert_eq!(axes(clips), (Overflow::Hidden, Overflow::Hidden));
        let neither = Style::new().overflow_x(Overflow::Clip);
        assert_eq!(
            axes(neither),
            (Overflow::Clip, Overflow::Visible)
        );
    }

    #[test]
    fn opacity_stays_within_what_it_can_be() {
        assert_eq!(plain(&Style::new().opacity(1.5)).opacity, 1.0);
        assert_eq!(plain(&Style::new().opacity(-1.0)).opacity, 0.0);
    }

    #[test]
    fn borders_are_the_texts_colour_unless_set() {
        let style = Style::new().color(RED).border_width(px(1.0));
        assert_eq!(plain(&style).border_color, Edges::all(Some(RED)));
        let style = style.border_color(BLUE);
        assert_eq!(
            plain(&style).border_color,
            Edges::all(Some(BLUE))
        );
        // A side that isn't there has no colour to keep.
        let style = Style::new().color(RED).border_top_width(px(1.0));
        let color = plain(&style).border_color;
        assert_eq!((color.top, color.left), (Some(RED), None));
        let filled =
            Style::new().background(current_color()).color(RED);
        assert_eq!(plain(&filled).background_color, Some(RED));
    }

    fn transitions(
        style: &Style,
        parent: &Inherited,
        parent_box: &BoxStyle,
    ) -> Vec<BoxTransition> {
        let (boxed, _) =
            resolve_in(style, State::NONE, parent, parent_box);
        boxed.transition.as_deref().unwrap_or_default().to_vec()
    }

    #[test]
    fn a_short_list_starts_again() {
        let style = Style::new()
            .transition_property([
                Property::Opacity,
                Property::Color,
                Property::Width,
            ])
            .transition_duration([ms(100.0), ms(200.0)])
            .transition_delay(ms(50.0));
        let root = Inherited::default();
        let all = transitions(&style, &root, &BoxStyle::INITIAL);
        let times: Vec<_> = all
            .iter()
            .map(|t| (t.properties, t.duration, t.delay))
            .collect();
        assert_eq!(
            times,
            [
                (Property::Opacity.into(), 0.1, 0.05),
                (Property::Color.into(), 0.2, 0.05),
                (Property::Width.into(), 0.1, 0.05),
            ]
        );
        assert_eq!(all[0].easing, Easing::EASE);
    }

    #[test]
    fn a_node_has_no_transitions_unless_some_take_time() {
        let root = Inherited::default();
        let none = |style: Style| {
            transitions(&style, &root, &BoxStyle::INITIAL).is_empty()
        };
        let property = Style::new().transition_property([
            Property::Opacity,
            Property::Color,
        ]);
        assert!(none(property.clone()));
        assert!(none(property.clone().transition_duration(ms(0.0))));
        assert!(none(
            property
                .clone()
                .transition_duration(ms(5.0))
                .transition_delay(ms(-5.0))
        ));
        assert!(!none(
            property.transition_duration([ms(0.0), ms(5.0)])
        ));
        assert!(none(Style::new().transition([])));
    }

    #[test]
    fn transitions_take_their_times_from_variables() {
        let theme = Style::new()
            .set_var(var("fast"), ms(100.0))
            .set_var(var("out"), Easing::EASE_OUT);
        let (_, theme) =
            resolve(&theme, State::NONE, &Inherited::default());
        let style = Style::new().transition([Transition::new(
            Property::Opacity,
            var("fast"),
        )
        .easing(var("out"))]);
        let [fade] =
            transitions(&style, &theme, &BoxStyle::INITIAL)[..]
        else {
            panic!("one transition");
        };
        assert_eq!(
            (fade.duration, fade.easing),
            (0.1, Easing::EASE_OUT)
        );
        // Without them, or if they hold something else, there is none.
        let root = Inherited::default();
        let without = transitions(&style, &root, &BoxStyle::INITIAL);
        assert_eq!(without, []);
        let swapped = Style::new().transition([Transition::new(
            Property::Opacity,
            var("out"),
        )]);
        let swapped =
            transitions(&swapped, &theme, &BoxStyle::INITIAL);
        assert_eq!(swapped, []);
    }

    #[test]
    fn a_nodes_transitions_are_not_passed_on_unless_asked_for() {
        let root = Inherited::default();
        let fades = Style::new().transition([Transition::new(
            Property::Opacity,
            ms(100.0),
        )]);
        let (parent, _) = resolve(&fades, State::NONE, &root);
        assert_eq!(transitions(&Style::new(), &root, &parent), []);
        let inherits = Style::new()
            .transition_property(Keyword::Inherit)
            .transition_duration(Keyword::Inherit);
        assert_eq!(
            transitions(&inherits, &root, &parent),
            parent.transition.as_deref().expect("it has one")
        );
    }
}
