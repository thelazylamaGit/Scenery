//! Storage whose values never move, named by small checked keys.
//!
//! An [`Arena`] keeps its values in fixed-size chunks, each allocated once
//! and never resized, so a value stays at the same address for as long as
//! it lives: growing the arena moves only the chunks' box pointers. That
//! is what lets a later pass hand node references to worker threads while
//! the tree it reads keeps its shape.
//!
//! A [`Key`] is 8 bytes: a slot index, the slot's generation and the
//! arena's identity. A key to a removed value, or from another arena,
//! resolves to nothing rather than to whatever took its place.
//!
//! Removal is deferred: [`Arena::remove`] takes a value out of the live
//! set at once, but it is dropped, and its slot offered again, only at
//! [`Arena::recycle`], called once at the end of a frame. Until then
//! [`Arena::get_removed`] and [`Arena::removed`] still read it, so passes
//! later in the frame can learn what went (the area to repaint, the
//! accessibility nodes to drop), and within a frame a key never comes to
//! name a different value. The design follows zgui's
//! `zgui-arena`; the storage is safe Rust.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::num::{NonZeroU16, NonZeroU64};
use std::sync::atomic::{AtomicU32, Ordering};

/// Values per chunk. Large enough that a UI's nodes sit in a handful of
/// chunks, small enough that an arena for a few nodes stays small.
const CHUNK_LEN: usize = 256;

/// The key to a value of type `T` in an [`Arena`]: 8 bytes, and 8 as an
/// `Option` too.
pub struct Key<T> {
    /// The slot index (bits 0–31), its generation (32–47, never zero) and
    /// the arena's identity (48–63).
    raw: NonZeroU64,
    marker: PhantomData<fn() -> T>,
}

impl<T> Key<T> {
    fn new(arena: u16, index: u32, generation: NonZeroU16) -> Self {
        let raw = u64::from(index)
            | u64::from(generation.get()) << 32
            | u64::from(arena) << 48;
        Self {
            raw: NonZeroU64::new(raw)
                .expect("the generation is nonzero"),
            marker: PhantomData,
        }
    }

    /// The slot the key names: an index for tables kept beside the
    /// arena, one entry per slot.
    #[must_use]
    pub fn index(self) -> u32 {
        self.raw.get() as u32
    }

    /// The key as 64 bits, for a layout engine or other code that names
    /// things by an opaque integer.
    #[must_use]
    pub fn to_bits(self) -> u64 {
        self.raw.get()
    }

    /// The key [`to_bits`](Self::to_bits) gave; `None` for bits no key
    /// has (a zero generation).
    #[must_use]
    pub fn from_bits(bits: u64) -> Option<Self> {
        let key = Self {
            raw: NonZeroU64::new(bits)?,
            marker: PhantomData,
        };
        (key.generation() != 0).then_some(key)
    }

    pub(crate) fn generation(self) -> u16 {
        (self.raw.get() >> 32) as u16
    }

    fn arena(self) -> u16 {
        (self.raw.get() >> 48) as u16
    }
}

// Implemented by hand: deriving would require `T` to implement each.
impl<T> Clone for Key<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Key<T> {}
impl<T> PartialEq for Key<T> {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}
impl<T> Eq for Key<T> {}
impl<T> Hash for Key<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.raw.hash(state);
    }
}
impl<T> fmt::Debug for Key<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Key({}v{}@{})",
            self.index(),
            self.generation(),
            self.arena()
        )
    }
}

/// One place for a value.
struct Slot<T> {
    /// The generation a key must carry to reach this slot's value.
    generation: NonZeroU16,
    state: State<T>,
}

enum State<T> {
    /// Never used, or recycled: free to take.
    Vacant,
    Occupied(T),
    /// Removed this frame: no longer live, still readable, dropped at the
    /// next recycle.
    Removed(T),
    /// Every generation used up; never handed out again, so no old key
    /// can come to name a new value.
    Retired,
}

/// Values of type `T` that stay where they are put, each named by a
/// [`Key`]. See the [module](self) for how removal and keys work.
pub struct Arena<T> {
    chunks: Vec<Box<[Slot<T>]>>,
    /// Vacant slots to fill before growing, most recently freed last.
    free: Vec<u32>,
    /// Slots removed since the last recycle.
    removed: Vec<u32>,
    /// Slots handed out so far, vacant ones included.
    used: u32,
    /// Live values.
    len: u32,
    /// This arena's identity, in every key it makes.
    id: u16,
}

/// Arena identities, handed out in turn. Two arenas share one only after
/// 65,536 have been made, and only then could a key from one resolve in
/// the other.
static NEXT_ID: AtomicU32 = AtomicU32::new(0);

impl<T> Arena<T> {
    /// An empty arena; it allocates when the first value goes in.
    #[must_use]
    pub fn new() -> Self {
        Self {
            chunks: Vec::new(),
            free: Vec::new(),
            removed: Vec::new(),
            used: 0,
            len: 0,
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed) as u16,
        }
    }

    /// How many values are live.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len as usize
    }

    /// Whether no values are live.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Puts `value` in, and returns its key.
    ///
    /// # Panics
    ///
    /// If the arena already has 2³² slots.
    pub fn insert(&mut self, value: T) -> Key<T> {
        let index = match self.free.pop() {
            Some(index) => index,
            None => self.grow(),
        };
        let slot = self.slot_mut(index);
        debug_assert!(matches!(slot.state, State::Vacant));
        slot.state = State::Occupied(value);
        let generation = slot.generation;
        self.len += 1;
        Key::new(self.id, index, generation)
    }

    /// Takes a never-used slot, adding a chunk when the last is full.
    fn grow(&mut self) -> u32 {
        let index = self.used;
        self.used =
            index.checked_add(1).expect("an arena holds 2^32 slots");
        if index as usize == self.chunks.len() * CHUNK_LEN {
            let chunk = (0..CHUNK_LEN)
                .map(|_| Slot {
                    generation: NonZeroU16::MIN,
                    state: State::Vacant,
                })
                .collect();
            self.chunks.push(chunk);
        }
        index
    }

    fn slot(&self, index: u32) -> Option<&Slot<T>> {
        let index = index as usize;
        self.chunks
            .get(index / CHUNK_LEN)
            .map(|chunk| &chunk[index % CHUNK_LEN])
    }

    fn slot_mut(&mut self, index: u32) -> &mut Slot<T> {
        let index = index as usize;
        &mut self.chunks[index / CHUNK_LEN][index % CHUNK_LEN]
    }

    /// The slot `key` names, if it is from this arena and of the slot's
    /// current generation.
    fn find(&self, key: Key<T>) -> Option<&Slot<T>> {
        if key.arena() != self.id {
            return None;
        }
        self.slot(key.index())
            .filter(|slot| slot.generation.get() == key.generation())
    }

    /// The live value `key` names.
    #[must_use]
    pub fn get(&self, key: Key<T>) -> Option<&T> {
        match &self.find(key)?.state {
            State::Occupied(value) => Some(value),
            _ => None,
        }
    }

    /// The live value `key` names, to change.
    pub fn get_mut(&mut self, key: Key<T>) -> Option<&mut T> {
        self.find(key)?;
        match &mut self.slot_mut(key.index()).state {
            State::Occupied(value) => Some(value),
            _ => None,
        }
    }

    /// Whether `key` names a live value.
    #[must_use]
    pub fn contains(&self, key: Key<T>) -> bool {
        self.get(key).is_some()
    }

    /// The value `key` names if it was removed since the last
    /// [`recycle`](Self::recycle).
    #[must_use]
    pub fn get_removed(&self, key: Key<T>) -> Option<&T> {
        match &self.find(key)?.state {
            State::Removed(value) => Some(value),
            _ => None,
        }
    }

    /// Every value removed since the last [`recycle`](Self::recycle) and
    /// its key, in the order they were removed.
    pub fn removed(&self) -> impl Iterator<Item = (Key<T>, &T)> {
        self.removed.iter().map(|&index| {
            let slot = self.slot(index).expect("removed slots exist");
            let State::Removed(value) = &slot.state else {
                unreachable!(
                    "listed slots stay removed until recycle"
                );
            };
            (Key::new(self.id, index, slot.generation), value)
        })
    }

    /// Takes the value `key` names out of the live set. It stays readable
    /// through [`get_removed`](Self::get_removed) until the next
    /// [`recycle`](Self::recycle), which drops it and reuses its slot.
    /// Returns whether there was a live value.
    pub fn remove(&mut self, key: Key<T>) -> bool {
        if !self.contains(key) {
            return false;
        }
        let slot = self.slot_mut(key.index());
        let State::Occupied(value) =
            std::mem::replace(&mut slot.state, State::Vacant)
        else {
            unreachable!("checked live above");
        };
        slot.state = State::Removed(value);
        self.removed.push(key.index());
        self.len -= 1;
        true
    }

    /// Drops the values removed since the last call and offers their slots
    /// again, each under a new generation so old keys stay dead. Call once
    /// a frame, after every pass has run.
    pub fn recycle(&mut self) {
        let mut removed = std::mem::take(&mut self.removed);
        for index in removed.drain(..) {
            let slot = self.slot_mut(index);
            match slot.generation.checked_add(1) {
                Some(next) => {
                    slot.generation = next;
                    slot.state = State::Vacant;
                    self.free.push(index);
                }
                None => slot.state = State::Retired,
            }
        }
        // Keeps the list's memory for the next frame.
        self.removed = removed;
    }

    /// Every live value and its key, in slot order.
    pub fn iter(&self) -> impl Iterator<Item = (Key<T>, &T)> {
        let id = self.id;
        self.chunks
            .iter()
            .flat_map(|chunk| chunk.iter())
            .take(self.used as usize)
            .enumerate()
            .filter_map(move |(index, slot)| match &slot.state {
                State::Occupied(value) => Some((
                    Key::new(id, index as u32, slot.generation),
                    value,
                )),
                _ => None,
            })
    }
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> fmt::Debug for Arena<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Arena")
            .field("len", &self.len)
            .field("slots", &self.used)
            .field("removed", &self.removed.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn keys_are_eight_bytes_as_options_too() {
        assert_eq!(size_of::<Key<String>>(), 8);
        assert_eq!(size_of::<Option<Key<String>>>(), 8);
    }

    #[test]
    fn a_removed_value_lives_until_recycled_and_its_key_stays_dead() {
        let mut arena = Arena::new();
        let a = arena.insert("a");
        assert!(arena.remove(a));
        assert!(!arena.remove(a), "already removed");
        assert_eq!(arena.get(a), None);
        assert_eq!(
            arena.get_removed(a),
            Some(&"a"),
            "readable this frame"
        );
        // Not reused within the frame: a new value gets a new slot.
        let b = arena.insert("b");
        assert_ne!(a.index(), b.index());
        assert_eq!(arena.removed().collect::<Vec<_>>(), [(a, &"a")]);
        assert_eq!(arena.get_removed(b), None, "b is live");
        arena.recycle();
        assert_eq!(arena.get_removed(a), None);
        assert_eq!(arena.removed().count(), 0);
        let c = arena.insert("c");
        assert_eq!(
            c.index(),
            a.index(),
            "the recycled slot is reused"
        );
        assert_eq!(
            arena.get(a),
            None,
            "the old key doesn't reach it"
        );
        assert_eq!(arena.get(c), Some(&"c"));
    }

    #[test]
    fn keys_from_another_arena_resolve_to_nothing() {
        let mut one = Arena::new();
        let mut two = Arena::new();
        let key = one.insert(1);
        two.insert(2);
        assert_eq!(two.get(key), None);
    }

    #[test]
    fn values_keep_their_address_as_the_arena_grows() {
        let mut arena = Arena::new();
        let first = arena.insert(7_u64);
        let address = std::ptr::from_ref(arena.get(first).unwrap());
        for value in 0..CHUNK_LEN as u64 * 4 {
            arena.insert(value);
        }
        assert_eq!(
            std::ptr::from_ref(arena.get(first).unwrap()),
            address
        );
    }

    #[test]
    fn a_slot_out_of_generations_is_retired() {
        let mut arena = Arena::new();
        let mut key = arena.insert(());
        for _ in 1..u16::MAX {
            arena.remove(key);
            arena.recycle();
            key = arena.insert(());
            assert_eq!(key.index(), 0);
        }
        assert_eq!(key.generation(), u16::MAX);
        arena.remove(key);
        arena.recycle();
        let next = arena.insert(());
        assert_eq!(next.index(), 1, "slot 0 is retired");
    }

    #[test]
    fn removed_values_are_dropped_at_recycle() {
        use std::rc::Rc;
        let value = Rc::new(());
        let mut arena = Arena::new();
        let key = arena.insert(Rc::clone(&value));
        arena.remove(key);
        assert_eq!(Rc::strong_count(&value), 2, "kept until recycle");
        arena.recycle();
        assert_eq!(Rc::strong_count(&value), 1);
    }

    /// Random inserts, removals and recycles agree with a map.
    #[test]
    fn agrees_with_a_map() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut arena = Arena::new();
        let mut model = HashMap::new();
        let mut dead = Vec::new();
        for step in 0..20_000_u32 {
            match next() % 8 {
                0..=3 => {
                    let key = arena.insert(step);
                    assert!(model.insert(key, step).is_none());
                }
                4 | 5 if !model.is_empty() => {
                    let keys: Vec<_> =
                        model.keys().copied().collect();
                    let key = keys[next() as usize % keys.len()];
                    assert!(arena.remove(key));
                    model.remove(&key);
                    dead.push(key);
                }
                6 => arena.recycle(),
                _ => {
                    if let Some((&key, &value)) = model.iter().next()
                    {
                        *arena.get_mut(key).unwrap() += 1;
                        model.insert(key, value + 1);
                    }
                }
            }
            assert_eq!(arena.len(), model.len());
        }
        for (key, value) in &model {
            assert_eq!(arena.get(*key), Some(value));
        }
        for key in dead {
            assert_eq!(arena.get(key), None);
        }
        // What was removed since the last recycle reads back as removed.
        for (key, value) in arena.removed() {
            assert_eq!(arena.get_removed(key), Some(value));
            assert!(!model.contains_key(&key));
        }
        let listed: HashMap<_, _> =
            arena.iter().map(|(key, value)| (key, *value)).collect();
        assert_eq!(listed, model);
    }
}
