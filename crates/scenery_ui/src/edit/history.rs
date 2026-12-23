//! Undo and redo, in steps a person would take back at once.

use std::collections::VecDeque;

use super::editor::Selection;

/// How many steps can be undone. Each is about as large as the text it
/// changed, so this bounds what a long session holds.
const MOST_STEPS: usize = 1_000;

/// What made a change, which decides if the next can join it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Typed,
    DeletedBack,
    DeletedForward,
    /// A step of its own, such as a paste.
    Alone,
}

/// One text put in place of another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) at: usize,
    pub(super) removed: String,
    pub(super) inserted: String,
    /// What was selected before it, and after.
    pub(super) before: Selection,
    pub(super) after: Selection,
    pub(super) kind: Kind,
}

impl Change {
    /// Takes `next` into this change, if someone would undo both at once:
    /// more of the same, where this one ended. Gives it back if not.
    fn join(&mut self, next: Self) -> Result<(), Self> {
        let joins = self.kind == next.kind
            && match next.kind {
                Kind::Typed => {
                    next.removed.is_empty()
                        && next.at == self.at + self.inserted.len()
                }
                Kind::DeletedBack => {
                    next.at + next.removed.len() == self.at
                }
                Kind::DeletedForward => next.at == self.at,
                Kind::Alone => false,
            };
        if !joins {
            return Err(next);
        }
        match next.kind {
            Kind::DeletedBack => {
                self.at = next.at;
                self.removed.insert_str(0, &next.removed);
            }
            _ => {
                self.removed.push_str(&next.removed);
                self.inserted.push_str(&next.inserted);
            }
        }
        self.after = next.after;
        Ok(())
    }
}

/// The changes made, and those undone.
#[derive(Debug, Default)]
pub(super) struct History {
    done: VecDeque<Change>,
    /// The next to redo is last.
    undone: Vec<Change>,
    /// Whether the next change starts a step of its own.
    sealed: bool,
}

impl History {
    /// Has the next change start a step of its own.
    pub(super) fn seal(&mut self) {
        self.sealed = true;
    }

    /// Takes in a change just made, joining it to the last if it goes on
    /// from it. One with a line break in it is always a step of its own.
    pub(super) fn record(&mut self, mut change: Change) {
        self.undone.clear();
        if change.removed.contains('\n')
            || change.inserted.contains('\n')
        {
            change.kind = Kind::Alone;
        }
        let sealed = std::mem::replace(&mut self.sealed, false);
        let change = match self.done.back_mut() {
            Some(last) if !sealed => match last.join(change) {
                Ok(()) => return,
                Err(change) => change,
            },
            _ => change,
        };
        if self.done.len() == MOST_STEPS {
            self.done.pop_front();
        }
        self.done.push_back(change);
    }

    /// The change to take back, if there is one.
    pub(super) fn undo(&mut self) -> Option<&Change> {
        self.seal();
        self.undone.push(self.done.pop_back()?);
        self.undone.last()
    }

    /// The change to make again, if there is one.
    pub(super) fn redo(&mut self) -> Option<&Change> {
        self.seal();
        self.done.push_back(self.undone.pop()?);
        self.done.back()
    }

    /// How many steps can be undone.
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.done.len()
    }
}
