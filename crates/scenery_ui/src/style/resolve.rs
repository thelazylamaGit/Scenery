//! Resolving a [`Style`] for a node: its computed box style, and what it
//! passes on to the nodes in it.

use std::sync::Arc;

use super::property::{Declaration, Style};
use super::value::{
    Context, Keyword, Specified, Value, Var, VarValue,
};
use super::{BoxStyle, TextStyle};
use crate::flags::Flags;

/// What a node passes on to those in it. Shared: a node that changes
/// none of it has its parent's.
#[derive(Clone, Debug, Default)]
pub(crate) struct Inherited {
    pub(crate) text: Arc<TextStyle>,
    pub(super) vars: Arc<Vars>,
    /// Whether it ignores input, as all in it then do.
    pub(crate) disabled: bool,
}

impl PartialEq for Inherited {
    fn eq(&self, other: &Self) -> bool {
        // Nodes that override nothing share, so most comparisons end at
        // the pointer.
        self.disabled == other.disabled
            && (Arc::ptr_eq(&self.text, &other.text)
                || self.text == other.text)
            && (Arc::ptr_eq(&self.vars, &other.vars)
                || self.vars == other.vars)
    }
}

/// The custom properties that hold in some subtree.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Vars(Vec<(Var, VarValue)>);

impl Vars {
    fn get(&self, var: Var) -> Option<VarValue> {
        self.0.iter().find(|(v, _)| *v == var).map(|&(_, v)| v)
    }

    fn set(&mut self, var: Var, value: VarValue) {
        match self.0.iter_mut().find(|(v, _)| *v == var) {
            Some((_, held)) => *held = value,
            None => self.0.push((var, value)),
        }
    }
}

impl Style {
    /// What this makes of a node in `state`, in a parent that passes on
    /// `parent` and whose own box is `parent_box`.
    pub(crate) fn resolve(
        &self,
        state: Flags,
        parent: &Inherited,
        parent_box: &BoxStyle,
    ) -> (BoxStyle, Inherited) {
        let vars = self.resolve_vars(state, &parent.vars);
        let mut to = Resolving {
            boxed: BoxStyle::INITIAL,
            text: None,
            parent_box,
            parent_text: &parent.text,
            vars: &vars,
            cx: Context {
                font_size: parent.text.font_size,
                color: parent.text.color,
            },
        };
        // The font size first, from the parent's, then the colour: what
        // the others' `em` and `currentcolor` mean.
        for declaration in self.holding(state) {
            if let Declaration::FontSize(_) = declaration {
                declaration.apply(&mut to);
            }
        }
        if let Some(text) = &to.text {
            to.cx.font_size = text.font_size;
        }
        for declaration in self.holding(state) {
            if let Declaration::Color(_) = declaration {
                declaration.apply(&mut to);
            }
        }
        if let Some(text) = &to.text {
            to.cx.color = text.color;
        }
        for declaration in self.holding(state) {
            match declaration {
                Declaration::FontSize(_) | Declaration::Color(_) => {}
                declaration => declaration.apply(&mut to),
            }
        }
        let Resolving {
            mut boxed,
            text,
            cx,
            ..
        } = to;
        // Only where it shows, so text colours don't make styles that
        // look alike differ.
        if boxed.border_color.is_none() && boxed.has_border() {
            boxed.border_color = Some(cx.color);
        }
        let text = match text {
            Some(text) if text != *parent.text => Arc::new(text),
            _ => Arc::clone(&parent.text),
        };
        let inherited = Inherited {
            text,
            vars,
            disabled: state.contains(Flags::DISABLED),
        };
        (boxed, inherited)
    }

    fn resolve_vars(
        &self,
        state: Flags,
        parent: &Arc<Vars>,
    ) -> Arc<Vars> {
        let mut own: Option<Vars> = None;
        for declaration in self.holding(state) {
            if let &Declaration::Var(var, value) = declaration {
                own.get_or_insert_with(|| Vars::clone(parent))
                    .set(var, value);
            }
        }
        match own {
            Some(own) if own != **parent => Arc::new(own),
            _ => Arc::clone(parent),
        }
    }
}

/// A node's style being worked out.
pub(super) struct Resolving<'a> {
    pub(super) boxed: BoxStyle,
    /// Its text style, if it sets any of it.
    text: Option<TextStyle>,
    pub(super) parent_box: &'a BoxStyle,
    pub(super) parent_text: &'a TextStyle,
    vars: &'a Vars,
    pub(super) cx: Context,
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
    /// Its own text style, from the parent's.
    pub(super) fn text_mut(&mut self) -> &mut TextStyle {
        self.text.get_or_insert_with(|| self.parent_text.clone())
    }

    /// Looks up variables, and what `unset` means for the property.
    pub(super) fn pick<T: Specified + Clone>(
        &self,
        value: &Value<T>,
        inherits: Inherits,
    ) -> Picked<T> {
        let keyword = match value {
            Value::Is(value) => return Picked::Is(value.clone()),
            Value::Keyword(keyword) => *keyword,
            Value::Var(var) => {
                let held = self.vars.get(*var).and_then(T::from_var);
                match held {
                    Some(value) => return Picked::Is(value),
                    None => Keyword::Unset,
                }
            }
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
        Dimension, Edges, Styled, current_color, em, pct, px, rem,
        var,
    };
    use super::*;

    const RED: Color = Color::from_rgb8(255, 0, 0);
    const BLUE: Color = Color::from_rgb8(0, 0, 255);

    fn resolve(
        style: &Style,
        state: Flags,
        parent: &Inherited,
    ) -> (BoxStyle, Inherited) {
        style.resolve(state, parent, &BoxStyle::INITIAL)
    }

    fn plain(style: &Style) -> BoxStyle {
        resolve(style, Flags::NONE, &Inherited::default()).0
    }

    #[test]
    fn sides_follow_css() {
        let style = Style::new()
            .padding((px(1.0), px(2.0)))
            .margin((px(1.0), px(2.0), px(3.0)))
            .border_width((px(1.0), px(2.0), px(3.0), px(4.0)));
        let style = plain(&style);
        assert_eq!(style.padding, Edges::symmetric(1.0, 2.0));
        let margin = style.margin;
        assert_eq!((margin.top, margin.bottom), (1.0, 3.0));
        assert_eq!((margin.left, margin.right), (2.0, 2.0));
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
            resolve(&style, state, &Inherited::default()).0.background
        };
        assert_eq!(background(Flags::NONE), Some(Color::WHITE));
        assert_eq!(background(Flags::ACTIVE), Some(BLUE));
        // As specific as each other, so the later wins.
        assert_eq!(
            background(Flags::ACTIVE | Flags::HOVER),
            Some(RED)
        );
        // Both at once is more specific than either.
        let both = style
            .clone()
            .hover(|s| s.active(|s| s.background(Color::BLACK)))
            .hover(|s| s.background(BLUE));
        let (both, _) = resolve(
            &both,
            Flags::ACTIVE | Flags::HOVER,
            &Inherited::default(),
        );
        assert_eq!(both.background, Some(Color::BLACK));
    }

    #[test]
    fn lengths_count_in_the_right_font_size() {
        let (_, parent) = resolve(
            &Style::new().font_size(px(10.0)),
            Flags::NONE,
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
            resolve(&style, Flags::NONE, &parent);
        assert_eq!(inherited.text.font_size, 20.0);
        assert_eq!(style.width, Dimension::Px(60.0));
        assert_eq!(style.height, Dimension::Px(16.0));
        assert_eq!(style.min_width, Dimension::Percent(0.5));
    }

    #[test]
    fn what_changes_nothing_inherited_shares_it() {
        let parent = Inherited::default();
        let style = Style::new().width(px(1.0)).color(Color::BLACK);
        let (_, inherited) = resolve(&style, Flags::NONE, &parent);
        assert!(Arc::ptr_eq(&inherited.text, &parent.text));
        assert!(Arc::ptr_eq(&inherited.vars, &parent.vars));
    }

    #[test]
    fn variables_reach_down_and_can_be_overridden() {
        let surface = var("surface");
        let (_, outer) = resolve(
            &Style::new().set_var(surface, RED),
            Flags::NONE,
            &Inherited::default(),
        );
        let style = Style::new().background(surface);
        let (own, _) = resolve(&style, Flags::NONE, &outer);
        assert_eq!(own.background, Some(RED));
        let style = style.set_var(surface, BLUE);
        let (own, _) = resolve(&style, Flags::NONE, &outer);
        assert_eq!(own.background, Some(BLUE), "its own counts");
    }

    #[test]
    fn a_variable_that_means_nothing_unsets() {
        let (_, parent) = resolve(
            &Style::new().color(RED).set_var(var("gap"), px(4.0)),
            Flags::NONE,
            &Inherited::default(),
        );
        let style = Style::new()
            .color(var("missing"))
            .background(var("gap"))
            .width(var("gap"));
        let (own, inherited) = resolve(&style, Flags::NONE, &parent);
        assert_eq!(inherited.text.color, RED, "colour inherits");
        assert_eq!(own.background, None, "background doesn't");
        assert_eq!(own.width, Dimension::Px(4.0));
    }

    #[test]
    fn keywords_work_on_any_property() {
        let (_, parent) = resolve(
            &Style::new().color(RED),
            Flags::NONE,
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
            style.resolve(Flags::NONE, &parent, &parent_box);
        assert_eq!(own.width, Dimension::Px(7.0));
        assert_eq!(inherited.text.color, Color::BLACK);
    }

    #[test]
    fn borders_are_the_texts_colour_unless_set() {
        let style = Style::new().color(RED).border_width(px(1.0));
        assert_eq!(plain(&style).border_color, Some(RED));
        let style = style.border_color(BLUE);
        assert_eq!(plain(&style).border_color, Some(BLUE));
        let filled =
            Style::new().background(current_color()).color(RED);
        assert_eq!(plain(&filled).background, Some(RED));
    }
}
