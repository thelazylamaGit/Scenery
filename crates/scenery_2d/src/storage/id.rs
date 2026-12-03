//! [`Id`]: a typed, generational handle to an object.

use core::fmt;
use core::hash::{Hash, Hasher};
use core::marker::PhantomData;

/// Names one object of kind `K` in a [`World`](crate::World), such as an
/// `Id<Rectangle>`. Cheap to copy (8 bytes) and checked: once its object
/// is removed, the world answers `None` for it rather than reaching
/// whichever object reuses the slot.
pub struct Id<K> {
    pub(crate) index: u32,
    pub(crate) generation: u32,
    kind: PhantomData<fn() -> K>,
}

impl<K> Id<K> {
    pub(crate) const fn new(index: u32, generation: u32) -> Self {
        Self {
            index,
            generation,
            kind: PhantomData,
        }
    }

    /// The same object as another kind, for conversions the world checks.
    pub(crate) const fn cast<L>(self) -> Id<L> {
        Id::new(self.index, self.generation)
    }
}

// Written by hand: derives would require `K` itself to implement each
// trait, which kinds such as `Rectangle` don't need to for their IDs.
impl<K> Clone for Id<K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K> Copy for Id<K> {}
impl<K> PartialEq for Id<K> {
    fn eq(&self, other: &Self) -> bool {
        (self.index, self.generation)
            == (other.index, other.generation)
    }
}
impl<K> Eq for Id<K> {}
impl<K> PartialOrd for Id<K> {
    fn partial_cmp(
        &self,
        other: &Self,
    ) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<K> Ord for Id<K> {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        (self.index, self.generation)
            .cmp(&(other.index, other.generation))
    }
}
impl<K> Hash for Id<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.index, self.generation).hash(state);
    }
}
impl<K> fmt::Debug for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = core::any::type_name::<K>();
        let kind = kind.rsplit("::").next().unwrap_or(kind);
        write!(f, "Id<{kind}>({}v{})", self.index, self.generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Thing;

    #[test]
    fn is_eight_bytes() {
        assert_eq!(size_of::<Id<Thing>>(), 8);
        assert_eq!(size_of::<Option<Id<Thing>>>(), 12);
    }

    #[test]
    fn compares_by_slot_and_generation() {
        assert_eq!(Id::<Thing>::new(3, 1), Id::new(3, 1));
        assert_ne!(Id::<Thing>::new(3, 1), Id::new(3, 2));
        assert_eq!(
            format!("{:?}", Id::<Thing>::new(3, 1)),
            "Id<Thing>(3v1)"
        );
    }
}
