//! The kinds of object a world holds, and how each is stored.

mod camera;
mod chevron;
mod circle;
mod group;
mod line;
mod path;
mod rectangle;
mod text;
mod tip;
mod triangle;

pub use camera::Camera;
pub(crate) use camera::view_transform;
pub use chevron::Chevron;
pub use circle::Circle;
pub use group::Group;
pub use line::Line;
pub use path::{Path, Trim};
pub use rectangle::{Rectangle, anchor};
pub(crate) use text::world_fonts;
pub use text::{Selection, Text};
pub use tip::{Tip, TipShape};
pub use triangle::Triangle;

use crate::storage::Table;

/// A kind of object a [`World`](crate::World) can hold, such as
/// [`Rectangle`]. Implemented by this crate's kinds only, for now.
pub trait Kind: sealed::Stored {}

/// Declares every drawable kind once: which table holds it and what a node
/// drawing it records, with the bookkeeping across all tables.
macro_rules! kinds {
    ($($kind:ident in $table:ident),* $(,)?) => {
        /// Which table, and which row of it, draws a node.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Draws {
            /// A group: nothing of its own, only its children.
            Nothing,
            /// A camera: a view, nothing drawn.
            Camera,
            $($kind(u32),)*
        }

        /// Every kind's table.
        #[derive(Debug, Default, Clone)]
        pub struct Kinds {
            $(pub $table: Table<$kind>,)*
        }

        impl Draws {
            /// Whether the node paints anything itself.
            pub fn paints(self) -> bool {
                !matches!(self, Self::Nothing | Self::Camera)
            }
        }

        impl Kinds {
            /// Removes the row `draws` names. Returns the node slot whose
            /// row moved into its place, and that row, so the node can be
            /// told.
            pub fn remove(&mut self, draws: Draws) -> Option<(u32, Draws)> {
                match draws {
                    Draws::Nothing | Draws::Camera => None,
                    $(Draws::$kind(row) => {
                        let (_, moved) = self.$table.swap_remove(row);
                        moved.map(|node| (node, Draws::$kind(row)))
                    })*
                }
            }

            pub fn any_changed(&self) -> bool {
                false $(|| self.$table.is_changed())*
            }

            pub fn clear_changes(&mut self) {
                $(self.$table.clear_changes();)*
            }
        }
    };
}

kinds!(
    Rectangle in rectangles,
    Circle in circles,
    Triangle in triangles,
    Chevron in chevrons,
    Path in paths,
    Line in lines,
    Text in texts,
);

mod sealed {
    use super::{Draws, Kinds};

    /// How a kind is kept in [`Kinds`]. Sealed: outside crates can name
    /// [`Kind`](super::Kind) but not implement it.
    pub trait Stored: Sized + 'static {
        /// Whether objects of this kind are laid out by
        /// `World::update`, so writing one must schedule it.
        #[doc(hidden)]
        const SHAPED: bool = false;
        /// Stores `value` for node slot `node`.
        #[doc(hidden)]
        fn store(kinds: &mut Kinds, node: u32, value: Self) -> Draws;
        /// The value a node drawing `draws` holds, if it is of this kind.
        #[doc(hidden)]
        fn get(kinds: &Kinds, draws: Draws) -> Option<&Self>;
        /// The same, mutably, marked changed.
        #[doc(hidden)]
        fn get_mut(
            kinds: &mut Kinds,
            draws: Draws,
        ) -> Option<&mut Self>;
    }
}

/// Implements [`Kind`] for a type stored in one of [`Kinds`]' tables.
macro_rules! stored_in {
    ($kind:ident, $table:ident, shaped) => {
        crate::kinds::stored_in!($kind, $table, true);
    };
    ($kind:ident, $table:ident) => {
        crate::kinds::stored_in!($kind, $table, false);
    };
    ($kind:ident, $table:ident, $shaped:literal) => {
        impl crate::kinds::sealed::Stored for $kind {
            const SHAPED: bool = $shaped;
            fn store(
                kinds: &mut crate::kinds::Kinds,
                node: u32,
                value: Self,
            ) -> crate::kinds::Draws {
                crate::kinds::Draws::$kind(
                    kinds.$table.push(node, value),
                )
            }
            // Inlined: every sampled write of a kind's field goes
            // through `get_mut`.
            #[inline]
            fn get(
                kinds: &crate::kinds::Kinds,
                draws: crate::kinds::Draws,
            ) -> Option<&Self> {
                match draws {
                    crate::kinds::Draws::$kind(row) => {
                        Some(kinds.$table.get(row))
                    }
                    _ => None,
                }
            }
            #[inline]
            fn get_mut(
                kinds: &mut crate::kinds::Kinds,
                draws: crate::kinds::Draws,
            ) -> Option<&mut Self> {
                match draws {
                    crate::kinds::Draws::$kind(row) => {
                        Some(kinds.$table.get_mut(row))
                    }
                    _ => None,
                }
            }
        }
        impl crate::kinds::Kind for $kind {}
        crate::insert::placement!($kind);
    };
}
pub(crate) use stored_in;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_stay_small() {
        // Paint only some shapes have, such as gradients, lives in the
        // world's node sets rather than here; tips, which only lines and
        // paths have, are boxed. A rectangle's four corner radii are 24
        // bytes more than one radius.
        assert_eq!(
            [
                size_of::<Rectangle>(),
                size_of::<Circle>(),
                size_of::<Triangle>(),
                size_of::<Path>(),
                size_of::<Line>(),
            ],
            [112, 48, 72, 88, 128]
        );
    }
}
