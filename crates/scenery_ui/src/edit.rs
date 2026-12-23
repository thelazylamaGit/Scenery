//! Text being edited: the model behind a text field, which knows nothing
//! of nodes, keys or windows.
//!
//! An [`Editor`] keeps its text as paragraphs, each shaped on its own, so
//! a letter typed costs its paragraph and not the text. Every edit reports
//! the paragraphs it touched as a [`Splice`].
//!
//! Offsets are bytes of the whole text, in which a line break is one byte
//! between two paragraphs.

mod buffer;
mod editor;
mod history;
mod keys;
#[cfg(test)]
mod tests;
mod words;

pub(crate) use buffer::{Lines, Splice};
pub(crate) use editor::{
    Command, Direction, Editor, Move, Reach, Reply, Selection, Shown,
};
pub(crate) use keys::{Action, Keymap, action};
pub(crate) use words::{Unit, WordStop, word_starts};
