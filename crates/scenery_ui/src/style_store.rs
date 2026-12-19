//! Box styles interned: each distinct style is stored once, with what
//! layout derives from it, and nodes refer to it by a [`StyleId`]. A UI
//! has many nodes and few distinct styles, so this keeps a node's style
//! to four bytes and converts each style to cephal's form once, as
//! zgui's layout store does (`zgui-layout`'s `tree/store`).

use cephal::compute::plan::StylePlan;
use cephal::tree::NodeKind;
use cephal::{Size as CSize, Style};
use hashbrown::HashTable;
use kurbo::RoundedRectRadii;
use peniko::Color;

use crate::layout::engine_style;
use crate::style::{
    Align, BoxStyle, Dimension, Display, Edges, FlexDirection,
    FlexWrap, Justify, Overflow, PointerEvents,
};

/// An interned style, from [`StyleStore::intern`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct StyleId(u32);

/// One distinct style, and what layout derives from it once.
struct Entry {
    style: BoxStyle,
    key: Key,
    /// `key`'s hash, kept so the table never works it out again.
    hash: u64,
    /// The style as cephal reads it.
    engine: Style,
    /// What cephal derives from `engine` for each question.
    dependency: CSize<bool>,
    /// `engine`'s lengths resolved once, when none is a percentage.
    plan: Option<StylePlan>,
    /// The algorithm a container with this style runs.
    container: NodeKind,
    /// How many nodes hold it.
    holders: u32,
}

/// Every style a live node holds, each once.
pub(crate) struct StyleStore {
    entries: Vec<Option<Entry>>,
    /// Vacant entries, to fill before growing.
    free: Vec<u32>,
    /// Each live entry's index, found by its hash.
    index: HashTable<u32>,
    initial: StyleId,
}

impl StyleStore {
    pub(crate) fn new() -> Self {
        let mut store = Self {
            entries: Vec::new(),
            free: Vec::new(),
            index: HashTable::new(),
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
        let key = Key::of(style);
        let hash = key.hash();
        let entries = &self.entries;
        let live = |at: &u32| entries[*at as usize].as_ref();
        if let Some(&at) = self
            .index
            .find(hash, |at| live(at).is_some_and(|e| e.key == key))
        {
            let id = StyleId(at);
            self.hold(id);
            return id;
        }
        let engine = engine_style(style);
        let entry = Entry {
            style: style.clone(),
            key,
            hash,
            dependency: engine.parent_size_dependency(),
            plan: StylePlan::from_style(&engine),
            container: NodeKind::of_container(&engine),
            engine,
            holders: 1,
        };
        let at = match self.free.pop() {
            Some(at) => {
                self.entries[at as usize] = Some(entry);
                at
            }
            None => {
                self.entries.push(Some(entry));
                u32::try_from(self.entries.len() - 1)
                    .expect("fewer than 2^32 distinct styles")
            }
        };
        let entries = &self.entries;
        self.index.insert_unique(hash, at, |at| {
            entries[*at as usize].as_ref().map_or(0, |e| e.hash)
        });
        StyleId(at)
    }

    /// Holds `id` once more.
    pub(crate) fn hold(&mut self, id: StyleId) {
        self.entry_mut(id).holders += 1;
    }

    /// Lets go of `id` once; the last holder frees it.
    pub(crate) fn release(&mut self, id: StyleId) {
        let entry = self.entry_mut(id);
        entry.holders -= 1;
        if entry.holders == 0 {
            let entry = self.entries[id.0 as usize]
                .take()
                .expect("checked live above");
            self.index
                .find_entry(entry.hash, |&at| at == id.0)
                .expect("a live entry is indexed")
                .remove();
            self.free.push(id.0);
        }
    }

    fn entry(&self, id: StyleId) -> &Entry {
        self.entries[id.0 as usize]
            .as_ref()
            .expect("a held style is live")
    }

    fn entry_mut(&mut self, id: StyleId) -> &mut Entry {
        self.entries[id.0 as usize]
            .as_mut()
            .expect("a held style is live")
    }

    pub(crate) fn get(&self, id: StyleId) -> &BoxStyle {
        &self.entry(id).style
    }

    pub(crate) fn engine(&self, id: StyleId) -> &Style {
        &self.entry(id).engine
    }

    pub(crate) fn dependency(&self, id: StyleId) -> CSize<bool> {
        self.entry(id).dependency
    }

    pub(crate) fn plan(&self, id: StyleId) -> Option<&StylePlan> {
        self.entry(id).plan.as_ref()
    }

    pub(crate) fn container(&self, id: StyleId) -> NodeKind {
        self.entry(id).container
    }

    /// How many distinct styles are held.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.index.len()
    }
}

/// A style's identity: every field as bits, with `-0.0` as `0.0`, so
/// equal keys are equal styles and hash alike.
#[derive(PartialEq, Eq)]
struct Key([u64; Key::LEN]);

impl Key {
    /// The words a style takes: its enums packed in one, then 4 numbers,
    /// 7 dimensions of 2, 3 edges of 4, 2 colours of 2 and 4 radii.
    const LEN: usize = 1 + 4 + 7 * 2 + 3 * 4 + 2 * 2 + 4;

    /// A multiply-rotate hash, as rustc's `FxHasher`: the words are
    /// already well spread bits, and the table needs speed, not
    /// resistance to chosen keys.
    fn hash(&self) -> u64 {
        const SEED: u64 = 0xf135_7aea_2e62_a9c5;
        self.0.iter().fold(0, |hash: u64, &word| {
            (hash ^ word).wrapping_mul(SEED).rotate_left(26)
        })
    }

    fn of(style: &BoxStyle) -> Self {
        // Every field by name, so a field added to `BoxStyle` can't be
        // left out of its identity.
        let BoxStyle {
            display,
            flex_direction,
            flex_wrap,
            align_items,
            align_self,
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
            overflow,
            pointer_events,
            background,
            border_color,
            border_radius,
        } = style;
        let mut out = Words {
            words: [0; Self::LEN],
            at: 0,
        };
        // Four bits each: none has more than 15 values.
        let enums = [
            display_bits(*display),
            direction_bits(*flex_direction),
            wrap_bits(*flex_wrap),
            align_items.map_or(0, align_bits),
            align_self.map_or(0, align_bits),
            justify_content.map_or(0, justify_bits),
            overflow_bits(*overflow),
            u64::from(background.is_some())
                | (u64::from(border_color.is_some()) << 1),
            pointer_events.map_or(0, pointer_events_bits),
        ];
        out.push(
            enums
                .iter()
                .enumerate()
                .fold(0, |bits, (at, &v)| bits | v << (at * 4)),
        );
        for value in [*flex_grow, *flex_shrink, *column_gap, *row_gap]
        {
            out.number(value);
        }
        for dimension in [
            flex_basis, width, height, min_width, min_height,
            max_width, max_height,
        ] {
            out.dimension(*dimension);
        }
        for edges in [margin, padding, border_width] {
            let Edges {
                top,
                right,
                bottom,
                left,
            } = *edges;
            for value in [top, right, bottom, left] {
                out.number(value);
            }
        }
        out.color(background.unwrap_or(Color::TRANSPARENT));
        out.color(border_color.unwrap_or(Color::TRANSPARENT));
        let RoundedRectRadii {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        } = *border_radius;
        for radius in [top_left, top_right, bottom_right, bottom_left]
        {
            out.number(radius);
        }
        debug_assert_eq!(
            out.at,
            Self::LEN,
            "Key::LEN counts every word"
        );
        Self(out.words)
    }
}

/// A key being written.
struct Words {
    words: [u64; Key::LEN],
    at: usize,
}

impl Words {
    fn push(&mut self, word: u64) {
        self.words[self.at] = word;
        self.at += 1;
    }

    /// `value`'s bits, with both zeros alike.
    fn number(&mut self, value: f64) {
        self.push(if value == 0.0 { 0 } else { value.to_bits() });
    }

    fn dimension(&mut self, value: Dimension) {
        let (tag, value) = match value {
            Dimension::Auto => (0, 0.0),
            Dimension::Px(px) => (1, px),
            Dimension::Percent(fraction) => (2, fraction),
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

fn display_bits(value: Display) -> u64 {
    match value {
        Display::Block => 1,
        Display::Flex => 2,
        Display::None => 3,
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
    }
}

fn overflow_bits(value: Overflow) -> u64 {
    match value {
        Overflow::Visible => 1,
        Overflow::Hidden => 2,
    }
}

fn pointer_events_bits(value: PointerEvents) -> u64 {
    match value {
        PointerEvents::Auto => 1,
        PointerEvents::None => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red() -> BoxStyle {
        BoxStyle {
            background: Some(Color::from_rgb8(255, 0, 0)),
            ..BoxStyle::INITIAL
        }
    }

    #[test]
    fn equal_styles_share_one_entry_until_the_last_lets_go() {
        let mut store = StyleStore::new();
        let a = store.intern(&red());
        let b = store.intern(&red());
        assert_eq!(a, b);
        assert_eq!(store.len(), 2, "the initial style and red");
        store.release(a);
        assert_eq!(store.len(), 2, "still held once");
        store.release(b);
        assert_eq!(store.len(), 1);
        // Its slot is reused.
        let c = store.intern(&BoxStyle {
            width: Dimension::Px(3.0),
            ..BoxStyle::INITIAL
        });
        assert_eq!(c, a);
    }

    #[test]
    fn styles_that_differ_anywhere_are_different() {
        let mut store = StyleStore::new();
        let initial = store.intern(&BoxStyle::INITIAL);
        assert_eq!(initial, store.initial());
        let changes: [fn(&mut BoxStyle); 7] = [
            |s| s.flex_grow = 1.0,
            |s| s.width = Dimension::Percent(1.0),
            |s| s.margin.left = 2.0,
            |s| s.align_self = Some(Align::Center),
            |s| s.pointer_events = Some(PointerEvents::None),
            |s| s.border_radius.bottom_left = 4.0,
            |s| s.border_color = Some(Color::from_rgb8(0, 0, 1)),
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
        assert!(store.plan(fixed).is_some());
        assert!(store.plan(relative).is_none());
    }
}
