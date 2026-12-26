//! The types that are one of a few words, and CSS's words for them: what
//! reads stylesheets and what writes values to be read share them.

use super::{
    Align, BackgroundClip, Display, FlexDirection, FlexWrap,
    FontStyle, FontVariantNumeric, Jump, Justify, Overflow,
    PointerEvents, Position, PositionTryOrder, ScrollbarWidth,
    TextAlign, TextBoxEdge, TextBoxTrim, TextOverflow,
    TransitionBehavior, UserSelect, Visibility, WhiteSpace,
};

/// A type that is one of a few words.
pub(crate) trait Word: Copy + PartialEq + 'static {
    /// Each word and what it means. Of those that mean the same, the
    /// first is what it is written as.
    const WORDS: &'static [(&'static str, Self)];

    /// The word for this.
    #[cfg(feature = "devtools")]
    fn word(self) -> &'static str {
        Self::WORDS
            .iter()
            .find(|(_, meant)| *meant == self)
            .map_or("", |(word, _)| word)
    }
}

macro_rules! words {
    ($($ty:ident { $($word:literal => $variant:ident),+ $(,)? })+) => {$(
        impl Word for $ty {
            const WORDS: &'static [(&'static str, Self)] =
                &[$(($word, Self::$variant)),+];
        }

        #[cfg(feature = "parse")]
        crate::parse::reads_words!($ty);
    )+};
}

/// Two words, the second of which can be left out: read by
/// [`parse`](super::parse) itself.
impl Word for TextBoxEdge {
    const WORDS: &'static [(&'static str, Self)] = &[
        ("auto", Self::Auto),
        ("text alphabetic", Self::TextAlphabetic),
        ("cap", Self::Cap),
        ("cap alphabetic", Self::CapAlphabetic),
        ("ex", Self::Ex),
        ("ex alphabetic", Self::ExAlphabetic),
    ];
}

words! {
    Display { "block" => Block, "flex" => Flex, "none" => None }
    Position {
        "static" => Static,
        "relative" => Relative,
        "absolute" => Absolute,
        "fixed" => Fixed,
    }
    FlexDirection {
        "row" => Row,
        "column" => Column,
        "row-reverse" => RowReverse,
        "column-reverse" => ColumnReverse,
    }
    FlexWrap { "nowrap" => NoWrap, "wrap" => Wrap }
    Align {
        "start" => Start,
        "flex-start" => FlexStart,
        "center" => Center,
        "end" => End,
        "flex-end" => FlexEnd,
        "stretch" => Stretch,
        "baseline" => Baseline,
        "anchor-center" => AnchorCenter,
    }
    Justify {
        "start" => Start,
        "flex-start" => FlexStart,
        "center" => Center,
        "end" => End,
        "flex-end" => FlexEnd,
        "space-between" => SpaceBetween,
        "space-around" => SpaceAround,
        "space-evenly" => SpaceEvenly,
    }
    Overflow {
        "visible" => Visible,
        "hidden" => Hidden,
        "clip" => Clip,
        "scroll" => Scroll,
        "auto" => Auto,
    }
    PositionTryOrder {
        "normal" => Normal,
        "most-width" => MostWidth,
        "most-inline-size" => MostWidth,
        "most-height" => MostHeight,
        "most-block-size" => MostHeight,
    }
    BackgroundClip {
        "border-box" => BorderBox,
        "padding-box" => PaddingBox,
    }
    TextOverflow { "clip" => Clip, "ellipsis" => Ellipsis }
    TextBoxTrim {
        "none" => None,
        "trim-start" => TrimStart,
        "trim-end" => TrimEnd,
        "trim-both" => TrimBoth,
    }
    ScrollbarWidth { "auto" => Auto, "thin" => Thin, "none" => None }
    Visibility { "visible" => Visible, "hidden" => Hidden }
    UserSelect { "text" => Text, "none" => None }
    PointerEvents { "auto" => Auto, "none" => None }
    WhiteSpace { "normal" => Normal, "nowrap" => NoWrap }
    TextAlign {
        "start" => Start,
        "left" => Start,
        "center" => Center,
        "end" => End,
        "right" => End,
    }
    FontStyle { "normal" => Normal, "italic" => Italic }
    FontVariantNumeric {
        "normal" => Normal,
        "tabular-nums" => TabularNums,
    }
    TransitionBehavior {
        "normal" => Normal,
        "allow-discrete" => AllowDiscrete,
    }
    Jump {
        "jump-start" => Start,
        "start" => Start,
        "jump-end" => End,
        "end" => End,
        "jump-none" => None,
        "jump-both" => Both,
    }
}
