//! Box styles interned: each distinct style is stored once, and nodes
//! refer to it by a [`StyleId`]. A UI has many nodes and few distinct
//! styles, so this keeps a node's style to four bytes.
//!
//! What layout reads of a style is interned apart, by a [`LayoutId`],
//! with what layout derives from it once, as zgui's layout store does
//! (`zgui-layout`'s `tree/store`). Styles that differ only in paint share
//! it: a new colour derives nothing again, and layout sees that nothing
//! changed by comparing IDs.

use std::sync::Arc;

use cephal::compute::plan::StylePlan;
use cephal::tree::NodeKind;
use cephal::{Size as CSize, Style};
use hashbrown::HashTable;
use kurbo::{RoundedRectRadii, Size, Vec2};
use peniko::Color;

use crate::layout::{CalcOwner, Calculated, engine_style};
use crate::style::{
    Align, AnchorName, Anchoring, BackgroundClip, BoxGradient,
    BoxShadow, BoxStyle, BoxTransition, BoxTranslate, Calc,
    Dimension, Display, Edges, FlexDirection, FlexWrap, Justify,
    Overflow, Position, PositionAnchor, ScrollbarWidth, TextBoxTrim,
    TextOverflow,
};

/// An interned style, from [`StyleStore::intern`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct StyleId(u32);

/// What layout reads of some interned styles: equal IDs lay out alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LayoutId(u32);

/// Distinct values, each stored once, counted by who holds it and dropped
/// when no one does.
struct Table<K, V> {
    entries: Vec<Option<Entry<K, V>>>,
    /// Vacant entries, to fill before growing.
    free: Vec<u32>,
    /// Each live entry's index, found by its hash.
    index: HashTable<u32>,
}

struct Entry<K, V> {
    key: K,
    /// `key`'s hash, kept so the table never works it out again.
    hash: u64,
    value: V,
    holders: u32,
}

impl<K: PartialEq, V> Table<K, V> {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            free: Vec::new(),
            index: HashTable::new(),
        }
    }

    /// The live entry for `key`, held once more.
    fn find(&mut self, key: &K, hash: u64) -> Option<u32> {
        let entries = &self.entries;
        let at = *self.index.find(hash, |&at| {
            entries[at as usize]
                .as_ref()
                .is_some_and(|e| e.key == *key)
        })?;
        self.hold(at);
        Some(at)
    }

    /// Where the next new entry goes.
    fn next(&self) -> u32 {
        self.free.last().copied().unwrap_or_else(|| {
            u32::try_from(self.entries.len())
                .expect("fewer than 2^32 distinct styles")
        })
    }

    /// A new entry, held once.
    fn insert(&mut self, key: K, hash: u64, value: V) -> u32 {
        let entry = Some(Entry {
            key,
            hash,
            value,
            holders: 1,
        });
        let at = self.next();
        if self.free.pop().is_some() {
            self.entries[at as usize] = entry;
        } else {
            self.entries.push(entry);
        }
        let entries = &self.entries;
        self.index.insert_unique(hash, at, |&at| {
            entries[at as usize].as_ref().map_or(0, |e| e.hash)
        });
        at
    }

    fn get(&self, at: u32) -> &V {
        &self.entries[at as usize]
            .as_ref()
            .expect("a held style is live")
            .value
    }

    fn key(&self, at: u32) -> &K {
        &self.entries[at as usize]
            .as_ref()
            .expect("a held style is live")
            .key
    }

    fn hold(&mut self, at: u32) {
        self.entry_mut(at).holders += 1;
    }

    /// Lets go of an entry once. Returns its value if that was the last.
    fn release(&mut self, at: u32) -> Option<V> {
        let entry = self.entry_mut(at);
        entry.holders -= 1;
        if entry.holders > 0 {
            return None;
        }
        let entry = self.entries[at as usize]
            .take()
            .expect("checked live above");
        self.index
            .find_entry(entry.hash, |&other| other == at)
            .expect("a live entry is indexed")
            .remove();
        self.free.push(at);
        Some(entry.value)
    }

    fn entry_mut(&mut self, at: u32) -> &mut Entry<K, V> {
        self.entries[at as usize]
            .as_mut()
            .expect("a held style is live")
    }
}

/// One distinct style. Holds what layout reads of it.
struct Styled {
    style: BoxStyle,
    layout: LayoutId,
}

/// What layout reads of a style, and derives from it once.
pub(crate) struct Laid {
    /// The style as cephal reads it.
    pub(crate) engine: Style,
    /// What cephal derives from `engine` for each question.
    pub(crate) dependency: CSize<bool>,
    /// `engine`'s lengths resolved once, when none is a percentage.
    pub(crate) plan: Option<StylePlan>,
    /// The algorithm a container with this style runs.
    pub(crate) container: NodeKind,
    /// The calculations `engine` names, by `owner`.
    pub(crate) calcs: Vec<Calculated>,
    pub(crate) owner: CalcOwner,
}

impl Laid {
    /// What layout reads of `style`, whose calculations are `owner`'s.
    pub(crate) fn new(style: &BoxStyle, owner: CalcOwner) -> Self {
        let (engine, calcs) = engine_style(style, owner);
        Self {
            dependency: engine.parent_size_dependency(),
            plan: StylePlan::from_style(&engine),
            container: NodeKind::of_container(&engine),
            engine,
            calcs,
            owner,
        }
    }
}

/// Every style a live node holds, each once.
pub(crate) struct StyleStore {
    styles: Table<(LayoutId, PaintKey), Styled>,
    layouts: Table<LayoutKey, Laid>,
    initial: StyleId,
}

impl StyleStore {
    pub(crate) fn new() -> Self {
        let mut store = Self {
            styles: Table::new(),
            layouts: Table::new(),
            initial: StyleId(0),
        };
        // Held by the store itself, so it is never freed: most nodes
        // hold it.
        store.initial = store.intern(&BoxStyle::INITIAL);
        store
    }

    /// CSS's initial values, held by the store; [`hold`](Self::hold) it
    /// for a node.
    pub(crate) fn initial(&self) -> StyleId {
        self.initial
    }

    /// The entry for `style`, made if it's new, held once more.
    pub(crate) fn intern(&mut self, style: &BoxStyle) -> StyleId {
        let (layout, paint) = keys(style);
        let layout = self.intern_key(layout, style);
        let hash = paint.hash(u64::from(layout.0));
        let key = (layout, paint);
        if let Some(at) = self.styles.find(&key, hash) {
            // It holds the layout already.
            self.release_layout(layout);
            return StyleId(at);
        }
        let style = Styled {
            style: style.clone(),
            layout,
        };
        StyleId(self.styles.insert(key, hash, style))
    }

    /// What layout reads of `style`, held once more, without keeping the
    /// rest of it.
    pub(crate) fn intern_layout(
        &mut self,
        style: &BoxStyle,
    ) -> LayoutId {
        self.intern_key(keys(style).0, style)
    }

    fn intern_key(
        &mut self,
        key: LayoutKey,
        style: &BoxStyle,
    ) -> LayoutId {
        let hash = fold(0, &key.words);
        if let Some(at) = self.layouts.find(&key, hash) {
            return LayoutId(at);
        }
        let owner = CalcOwner::layout(self.layouts.next());
        let laid = Laid::new(style, owner);
        LayoutId(self.layouts.insert(key, hash, laid))
    }

    /// Whether layout reads the same of `style` as of `id`.
    pub(crate) fn lays_out_as(
        &self,
        style: &BoxStyle,
        id: StyleId,
    ) -> bool {
        let layout = self.styles.get(id.0).layout;
        self.layouts.key(layout.0) == &keys(style).0
    }

    /// Holds `id` once more.
    pub(crate) fn hold(&mut self, id: StyleId) {
        self.styles.hold(id.0);
    }

    /// Lets go of `id` once; the last holder frees it.
    pub(crate) fn release(&mut self, id: StyleId) {
        if let Some(style) = self.styles.release(id.0) {
            self.release_layout(style.layout);
        }
    }

    /// What layout reads of `id`, held once more.
    pub(crate) fn hold_layout_of(&mut self, id: StyleId) -> LayoutId {
        let layout = self.styles.get(id.0).layout;
        self.layouts.hold(layout.0);
        layout
    }

    /// Lets go of `id` once; the last holder frees it.
    pub(crate) fn release_layout(&mut self, id: LayoutId) {
        self.layouts.release(id.0);
    }

    pub(crate) fn get(&self, id: StyleId) -> &BoxStyle {
        &self.styles.get(id.0).style
    }

    pub(crate) fn layout(&self, id: LayoutId) -> &Laid {
        self.layouts.get(id.0)
    }

    /// The layout whose ID's bits are `index`.
    pub(crate) fn layout_at(&self, index: u32) -> &Laid {
        self.layouts.get(index)
    }

    /// How many distinct styles are held, and distinct layouts.
    #[cfg(test)]
    pub(crate) fn len(&self) -> (usize, usize) {
        (self.styles.index.len(), self.layouts.index.len())
    }
}

/// What layout reads of a style, as bits, with `-0.0` as `0.0`, so equal
/// keys are equal styles and hash alike. Its enums are packed in one
/// word, then 4 numbers, 7 dimensions of 2, 2 edges of 4 dimensions and
/// 2 of 4 numbers; and its calculations, which few have.
#[derive(PartialEq)]
struct LayoutKey {
    words: [u64; 1 + 4 + 7 * 2 + 2 * 4 * 2 + 2 * 4],
    /// In the order of the dimensions they are.
    calcs: Vec<Arc<Calc>>,
}

/// The rest of a style, as bits: its enums packed in one word, then its
/// `z-index`, 6 colours of 2, 4 radii and 5 numbers; and its gradients,
/// shadows, transitions and anchors, which few have.
#[derive(PartialEq)]
struct PaintKey {
    words: [u64; 1 + 1 + 6 * 2 + 4 + 5],
    gradients: Option<Arc<[BoxGradient]>>,
    shadows: Option<Arc<[BoxShadow]>>,
    transitions: Option<Arc<[BoxTransition]>>,
    translate: Option<Arc<BoxTranslate>>,
    /// Layout is given what comes of it, rather than read it.
    anchoring: Option<Arc<Anchoring>>,
}

impl PaintKey {
    fn hash(&self, start: u64) -> u64 {
        let Self {
            words,
            gradients,
            shadows,
            transitions,
            translate,
            anchoring,
        } = self;
        let mut hash = fold(start, words);
        // What it comes to for some size, as calculations have no bits.
        if let Some(translate) = translate {
            let Vec2 { x, y } = translate.of(Size::new(100.0, 100.0));
            hash = fold(hash, &[x, y].map(f64::to_bits));
        }
        // Nor of these: the rest differs less than the names do.
        if let Some(anchoring) = anchoring {
            hash = fold(hash, &[anchor_word(anchoring)]);
        }
        // Not all there is to them: few styles have the same times and
        // differ in the rest.
        for transition in transitions.iter().flat_map(|all| &**all) {
            let times = [transition.duration, transition.delay];
            hash = fold(hash, &times.map(f64::to_bits));
        }
        // Nor of these: those alike in their colours differ in where they
        // go, as a few in a program do.
        for gradient in gradients.iter().flat_map(|all| &**all) {
            for word in gradient.words() {
                hash = fold(hash, &[word]);
            }
        }
        let shadows = shadows.as_deref().unwrap_or_default();
        shadows.iter().fold(hash, |hash, shadow| {
            let BoxShadow {
                x,
                y,
                blur,
                spread,
                color,
                inset,
            } = *shadow;
            let mut words = Words::<{ 4 + 2 + 1 }>::new();
            for value in [x, y, blur, spread] {
                words.number(value);
            }
            words.color(color);
            words.push(inset.into());
            fold(hash, &words.finish())
        })
    }
}

/// A multiply-rotate hash, as rustc's `FxHasher`: the words are already
/// well spread bits, and the table needs speed, not resistance to chosen
/// keys.
fn fold(start: u64, words: &[u64]) -> u64 {
    const SEED: u64 = 0xf135_7aea_2e62_a9c5;
    words.iter().fold(start, |hash: u64, &word| {
        (hash ^ word).wrapping_mul(SEED).rotate_left(26)
    })
}

/// Some of what tells `anchoring` apart: the names in it.
fn anchor_word(anchoring: &Anchoring) -> u64 {
    let spell = |word: u64, name: AnchorName| {
        name.name().bytes().fold(word, |word, byte| {
            word.rotate_left(5) ^ u64::from(byte)
        })
    };
    let placed_by = match anchoring.anchor {
        PositionAnchor::Name(name) => spell(1, name),
        PositionAnchor::Node(bits) => bits,
        _ => 0,
    };
    let names = anchoring.names.iter();
    names.fold(placed_by, |word, &name| spell(word, name))
}

/// Four bits each: none has more than 15 values.
fn pack(enums: &[u64]) -> u64 {
    enums
        .iter()
        .enumerate()
        .fold(0, |bits, (at, &v)| bits | v << (at * 4))
}

/// `style`'s identity, in two parts.
fn keys(style: &BoxStyle) -> (LayoutKey, PaintKey) {
    // Every field by name, so a field added to `BoxStyle` can't be
    // left out of its identity.
    let BoxStyle {
        display,
        position,
        inset,
        z_index,
        flex_direction,
        flex_wrap,
        align_items,
        align_self,
        justify_self,
        justify_content,
        flex_grow,
        flex_shrink,
        flex_basis,
        width,
        height,
        min_width,
        min_height,
        max_width,
        max_height,
        margin,
        padding,
        border_width,
        column_gap,
        row_gap,
        overflow_x,
        overflow_y,
        text_overflow,
        text_box_trim,
        scrollbar_width,
        translate,
        opacity,
        box_shadow,
        outline_width,
        outline_color,
        outline_offset,
        background_color,
        background_image,
        background_clip,
        border_color,
        border_radius,
        transition,
        anchoring,
        interest_delay_start,
        interest_delay_end,
    } = style;
    let mut calcs = Vec::new();
    let mut layout = Words::new();
    layout.push(pack(&[
        display_bits(*display),
        direction_bits(*flex_direction),
        wrap_bits(*flex_wrap),
        align_items.map_or(0, align_bits),
        align_self.map_or(0, align_bits),
        justify_content.map_or(0, justify_bits),
        overflow_bits(*overflow_x),
        overflow_bits(*overflow_y),
        position_bits(*position, translate.is_some()),
        justify_self.map_or(0, align_bits),
    ]));
    for value in [*flex_grow, *flex_shrink, *column_gap, *row_gap] {
        layout.number(value);
    }
    for dimension in [
        flex_basis, width, height, min_width, min_height, max_width,
        max_height,
    ] {
        layout.dimension(dimension, &mut calcs);
    }
    for edges in [inset, margin] {
        for value in edges.each_ref() {
            layout.dimension(value, &mut calcs);
        }
    }
    for edges in [padding, border_width] {
        for value in edges.sides() {
            layout.number(value);
        }
    }

    let border_bits = border_bits(border_color);
    let mut paint = Words::new();
    paint.push(pack(&[
        background_color.is_some().into(),
        border_bits,
        z_index.is_some().into(),
        outline_color.is_some().into(),
        (*text_overflow == TextOverflow::Ellipsis).into(),
        match scrollbar_width {
            ScrollbarWidth::Auto => 0,
            ScrollbarWidth::Thin => 1,
            ScrollbarWidth::None => 2,
        },
        interest_delay_start.is_some().into(),
        interest_delay_end.is_some().into(),
        match text_box_trim {
            TextBoxTrim::None => 0,
            TextBoxTrim::TrimStart => 1,
            TextBoxTrim::TrimEnd => 2,
            TextBoxTrim::TrimBoth => 3,
        },
        (*background_clip == BackgroundClip::PaddingBox).into(),
    ]));
    paint.push(z_index.unwrap_or(0).cast_unsigned().into());
    paint.color(background_color.unwrap_or(Color::TRANSPARENT));
    if border_bits == 0 {
        // As most are, and their words are already zero.
        paint.at += 4 * 2;
    } else {
        for color in border_color.sides() {
            paint.color(color.unwrap_or(Color::TRANSPARENT));
        }
    }
    paint.color(outline_color.unwrap_or(Color::TRANSPARENT));
    let RoundedRectRadii {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    } = *border_radius;
    for radius in [top_left, top_right, bottom_right, bottom_left] {
        paint.number(radius);
    }
    for value in [
        *opacity,
        *outline_width,
        *outline_offset,
        interest_delay_start.unwrap_or_default(),
        interest_delay_end.unwrap_or_default(),
    ] {
        paint.number(value);
    }
    let paint = PaintKey {
        words: paint.finish(),
        gradients: background_image.clone(),
        shadows: box_shadow.clone(),
        transitions: transition.clone(),
        translate: translate.clone(),
        anchoring: anchoring.clone(),
    };
    let layout = LayoutKey {
        words: layout.finish(),
        calcs,
    };
    (layout, paint)
}

/// Which sides have a colour, a bit each.
fn border_bits(colors: &Edges<Option<Color>>) -> u64 {
    colors
        .sides()
        .iter()
        .fold(0, |bits, color| bits << 1 | u64::from(color.is_some()))
}

/// A key being written.
struct Words<const LEN: usize> {
    words: [u64; LEN],
    at: usize,
}

impl<const LEN: usize> Words<LEN> {
    fn new() -> Self {
        Self {
            words: [0; LEN],
            at: 0,
        }
    }

    fn finish(self) -> [u64; LEN] {
        debug_assert_eq!(
            self.at, LEN,
            "a key's length counts every word"
        );
        self.words
    }

    fn push(&mut self, word: u64) {
        self.words[self.at] = word;
        self.at += 1;
    }

    /// `value`'s bits, with both zeros alike.
    fn number(&mut self, value: f64) {
        self.push(if value == 0.0 { 0 } else { value.to_bits() });
    }

    /// `value`, adding it to `calcs` if it is a calculation.
    #[inline]
    fn dimension(
        &mut self,
        value: &Dimension,
        calcs: &mut Vec<Arc<Calc>>,
    ) {
        let (tag, value) = match value {
            Dimension::Auto => (0, 0.0),
            Dimension::Px(px) => (1, *px),
            Dimension::Percent(fraction) => (2, *fraction),
            Dimension::Calc(calc) => (3, calculated(calc, calcs)),
            Dimension::Content(size) => (4, f64::from(*size as u8)),
        };
        self.push(tag);
        self.number(value);
    }

    fn color(&mut self, color: Color) {
        let [r, g, b, a] = color.components.map(|c| {
            u64::from(if c == 0.0 { 0 } else { c.to_bits() })
        });
        self.push(r | g << 32);
        self.push(b | a << 32);
    }
}

/// Adds `calc` to `calcs`, which tell it apart. Returns what it comes to of
/// 100 pixels, for the hash. Out of line, as few styles have one and every
/// style asks about each of its lengths.
#[cold]
fn calculated(calc: &Arc<Calc>, calcs: &mut Vec<Arc<Calc>>) -> f64 {
    calcs.push(calc.clone());
    calc.at(100.0)
}

fn display_bits(value: Display) -> u64 {
    match value {
        Display::Block => 1,
        Display::Flex => 2,
        Display::None => 3,
    }
}

/// One that is `moved` is what its `absolute` boxes are placed against.
fn position_bits(value: Position, moved: bool) -> u64 {
    match value {
        Position::Static if moved => 5,
        Position::Static => 1,
        Position::Relative => 2,
        Position::Absolute => 3,
        Position::Fixed => 4,
    }
}

fn direction_bits(value: FlexDirection) -> u64 {
    match value {
        FlexDirection::Row => 1,
        FlexDirection::Column => 2,
        FlexDirection::RowReverse => 3,
        FlexDirection::ColumnReverse => 4,
    }
}

fn wrap_bits(value: FlexWrap) -> u64 {
    match value {
        FlexWrap::NoWrap => 1,
        FlexWrap::Wrap => 2,
    }
}

fn align_bits(value: Align) -> u64 {
    match value {
        Align::Start => 1,
        Align::Center => 2,
        Align::End => 3,
        Align::Stretch => 4,
        Align::Baseline => 5,
        Align::FlexStart => 6,
        Align::FlexEnd => 7,
        Align::AnchorCenter => 8,
    }
}

fn justify_bits(value: Justify) -> u64 {
    match value {
        Justify::Start => 1,
        Justify::Center => 2,
        Justify::End => 3,
        Justify::SpaceBetween => 4,
        Justify::SpaceAround => 5,
        Justify::SpaceEvenly => 6,
        Justify::FlexStart => 7,
        Justify::FlexEnd => 8,
    }
}

fn overflow_bits(value: Overflow) -> u64 {
    match value {
        Overflow::Visible => 1,
        Overflow::Hidden => 2,
        Overflow::Clip => 3,
        // Laid out as `hidden`, but they are part of the style's
        // identity, which this key is.
        Overflow::Scroll => 4,
        Overflow::Auto => 5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{pct, px};

    fn calculated(calc: Calc) -> Dimension {
        Dimension::Calc(Arc::new(calc))
    }

    fn red() -> BoxStyle {
        BoxStyle {
            background_color: Some(Color::from_rgb8(255, 0, 0)),
            ..BoxStyle::INITIAL
        }
    }

    #[test]
    fn equal_styles_share_one_entry_until_the_last_lets_go() {
        let mut store = StyleStore::new();
        let a = store.intern(&red());
        let b = store.intern(&red());
        assert_eq!(a, b);
        assert_eq!(
            store.len(),
            (2, 1),
            "red lays out as the initial style does"
        );
        store.release(a);
        assert_eq!(store.len(), (2, 1), "still held once");
        store.release(b);
        assert_eq!(store.len(), (1, 1));
        // Its slot is reused.
        let c = store.intern(&BoxStyle {
            width: Dimension::Px(3.0),
            ..BoxStyle::INITIAL
        });
        assert_eq!(c, a);
        assert_eq!(store.len(), (2, 2));
        store.release(c);
        assert_eq!(store.len(), (1, 1), "its layout goes with it");
    }

    #[test]
    fn a_layout_outlives_the_style_it_came_from() {
        let mut store = StyleStore::new();
        let wide = BoxStyle {
            width: Dimension::Px(3.0),
            ..red()
        };
        let style = store.intern(&wide);
        let layout = store.hold_layout_of(style);
        store.release(style);
        assert_eq!(store.len(), (1, 2));
        assert_eq!(store.intern_layout(&wide), layout);
        store.release_layout(layout);
        store.release_layout(layout);
        assert_eq!(store.len(), (1, 1));
    }

    #[test]
    fn styles_that_differ_anywhere_are_different() {
        let mut store = StyleStore::new();
        let initial = store.intern(&BoxStyle::INITIAL);
        assert_eq!(initial, store.initial());
        let changes: [fn(&mut BoxStyle); 25] = [
            |s| s.flex_grow = 1.0,
            |s| s.width = Dimension::Percent(1.0),
            |s| s.margin.left = Dimension::Px(2.0),
            |s| s.margin.left = Dimension::Auto,
            |s| s.width = calculated(pct(50.0) + px(50.0)),
            // As much of 100 pixels, so hashed alike.
            |s| s.width = calculated(pct(40.0) + px(60.0)),
            |s| s.inset.left = Dimension::Px(2.0),
            |s| s.position = Position::Fixed,
            |s| s.z_index = Some(0),
            |s| s.align_self = Some(Align::Center),
            |s| s.justify_self = Some(Align::Center),
            |s| s.justify_self = Some(Align::AnchorCenter),
            |s| s.interest_delay_start = Some(0.0),
            |s| {
                s.anchoring = Some(Arc::new(Anchoring {
                    names: "a".into(),
                    ..Anchoring::INITIAL
                }));
            },
            |s| s.border_radius.bottom_left = 4.0,
            |s| s.opacity = 0.5,
            |s| {
                s.translate = Some(Arc::new(BoxTranslate {
                    x: Dimension::Px(50.0),
                    y: Dimension::Px(0.0),
                }));
            },
            // As much of 100 pixels, so hashed alike.
            |s| {
                s.translate = Some(Arc::new(BoxTranslate {
                    x: Dimension::Percent(0.5),
                    y: Dimension::Px(0.0),
                }));
            },
            |s| s.text_overflow = TextOverflow::Ellipsis,
            |s| s.background_clip = BackgroundClip::PaddingBox,
            |s| s.text_box_trim = TextBoxTrim::TrimBoth,
            |s| s.outline_offset = 0.5,
            |s| {
                s.box_shadow = Some(Arc::new([BoxShadow {
                    x: 0.0,
                    y: 0.0,
                    blur: 1.0,
                    spread: 0.0,
                    color: Color::BLACK,
                    inset: true,
                }]));
            },
            |s| s.border_color.top = Some(Color::from_rgb8(0, 0, 1)),
            |s| s.border_color.left = Some(Color::from_rgb8(0, 0, 1)),
        ];
        let mut seen = vec![initial];
        for change in changes {
            let mut style = BoxStyle::INITIAL;
            change(&mut style);
            let id = store.intern(&style);
            assert!(!seen.contains(&id), "{style:?}");
            seen.push(id);
        }
    }

    #[test]
    fn both_zeros_are_one_style() {
        let mut store = StyleStore::new();
        let negative = store.intern(&BoxStyle {
            flex_grow: -0.0,
            ..BoxStyle::INITIAL
        });
        assert_eq!(negative, store.initial());
    }

    #[test]
    fn plans_are_made_only_without_percentages() {
        let mut store = StyleStore::new();
        let fixed = store.intern(&BoxStyle {
            width: Dimension::Px(10.0),
            ..BoxStyle::INITIAL
        });
        let relative = store.intern(&BoxStyle {
            width: Dimension::Percent(0.5),
            ..BoxStyle::INITIAL
        });
        let fixed = store.hold_layout_of(fixed);
        let relative = store.hold_layout_of(relative);
        assert!(store.layout(fixed).plan.is_some());
        assert!(store.layout(relative).plan.is_none());
    }
}
