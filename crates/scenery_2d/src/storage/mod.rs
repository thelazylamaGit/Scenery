//! The storage machinery a world is built from, with nothing 2D in it:
//! typed handles, slots over dense rows, per-kind tables, the hierarchy
//! and the set of rows `update` must recompute. A future 3D world shares this module (see
//! `docs/scenery-2d.md`).

mod id;
mod row_set;
mod slots;
mod table;
mod tree;

pub use id::Id;
pub(crate) use row_set::RowSet;
pub(crate) use slots::Slots;
pub(crate) use table::Table;
pub(crate) use tree::Tree;
