//! Labels: which control one is for, and a click on one using it.

use super::Ui;
use crate::flags::Flags;
use crate::node::NodeId;

impl Ui {
    /// The control `label` names: the one it says, or else the first in it
    /// that can have focus.
    pub(super) fn labelled(&self, label: NodeId) -> Option<NodeId> {
        let said = self.access[label.slot()]
            .as_deref()
            .and_then(|access| access.related().labels);
        match said {
            Some(control) => {
                self.contains(control).then_some(control)
            }
            None => self
                .descendants(label)
                .skip(1)
                .find(|&id| self.has(id, Flags::FOCUSABLE)),
        }
    }

    /// The label that is for `id`, if any.
    pub(super) fn label_of(&self, id: NodeId) -> Option<NodeId> {
        self.labels_naming(id).or_else(|| {
            let around = |&id: &NodeId| self.parent(id);
            let label =
                std::iter::successors(self.parent(id), around)
                    .find(|&id| self.has(id, Flags::LABEL))?;
            (self.labelled(label) == Some(id)).then_some(label)
        })
    }

    /// Has the control that `id` says it is the label of told of anew, if
    /// it is one, as that is about to be or was changed.
    pub(super) fn label_changed(&self, id: NodeId) {
        let access = self.access[id.slot()].as_deref();
        if let Some(control) = access.and_then(|a| a.related().labels)
            && self.contains(control)
        {
            self.mark(control, Flags::ACCESSIBILITY);
        }
    }

    /// The control of the label that `at` is in, or is, if any: it is
    /// `:hover` and `:active` with its label, as in HTML.
    pub(super) fn labelled_around(
        &self,
        at: Option<NodeId>,
    ) -> Option<NodeId> {
        if !self.uses_labels {
            return None;
        }
        let label = std::iter::successors(at, |&id| self.parent(id))
            .find(|&id| self.has(id, Flags::LABEL))?;
        self.labelled(label)
    }

    /// Uses the control of the label that `target`, which was clicked, is
    /// in, as HTML does: gives it focus and clicks it. A click on
    /// something in the label that can have focus itself is for that.
    pub(super) fn click_labelled(&mut self, target: NodeId) {
        let around = |&id: &NodeId| self.parent(id);
        let nearest = std::iter::successors(Some(target), around)
            .find(|&id| self.has(id, Flags::LABEL | Flags::FOCUSABLE))
            .filter(|&id| self.has(id, Flags::LABEL));
        // One of several parts, such as a slider with two thumbs, can't
        // have focus itself.
        let control = nearest
            .and_then(|label| self.labelled(label))
            .and_then(|control| {
                self.descendants(control)
                    .find(|&id| self.has(id, Flags::FOCUSABLE))
            });
        if let Some(control) = control
            && self.focus(control)
            // What heard that it has focus may have taken it out.
            && self.contains(control)
        {
            self.click(control);
        }
    }

    /// Whether `id` has any of `flags`.
    fn has(&self, id: NodeId, flags: Flags) -> bool {
        self.flags(id).is_some_and(|f| f.intersects(flags))
    }
}
