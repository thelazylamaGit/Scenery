//! Telling assistive technology what is in a window, and doing what it
//! asks.
//!
//! What it is told is a tree of AccessKit's, with a node for each of
//! ours, sent whole once and then as the nodes that changed. The passes
//! list those as they go, only while something is listening. AccessKit
//! panics on an update that names a node it wasn't sent, so updates are
//! made at the end of a frame, when every node linked has been through
//! the passes and so has been sent.

#[cfg(feature = "text-input")]
mod typed;

use accesskit::{
    Action, ActionData, ActionRequest, Affine, Live, Node, Rect,
    Role, TreeId, TreeInfo, TreeUpdate,
};
use hashbrown::HashMap;
use kurbo::Vec2;

use super::input::{Delivery, Reply};
use super::{Ui, WindowId};
use crate::Tag;
use crate::access::{
    Access, AccessCx, AccessEvent, Range, named_by_content,
};
use crate::arena::Key;
#[cfg(feature = "text-input")]
use crate::event::TextEvent;
use crate::event::{Handlers, Payload};
use crate::flags::Flags;
use crate::node::{Kind, NodeId};
use crate::style::{Display, Visibility};

/// What changed since the windows were last described.
#[derive(Default)]
pub(super) struct Changes {
    /// Whether any window is described: whether to list anything.
    pub(super) wanted: bool,
    /// Nodes something said of may have changed, some more than once.
    pub(super) marked: Vec<NodeId>,
    /// Widgets and fields painted again, which may now describe
    /// themselves differently.
    painted: Vec<NodeId>,
    /// What each widget and field last said.
    widgets: HashMap<NodeId, Described>,
    /// The ID the last item made was given.
    last_item: u32,
}

/// What was said of a widget and its items, or of a field and the runs of
/// its text.
#[derive(PartialEq)]
struct Described {
    node: Node,
    items: Vec<Item>,
}

#[derive(PartialEq)]
struct Item {
    /// The widget's name for it, or the run's place among the others.
    key: u64,
    /// AccessKit's.
    id: accesskit::NodeId,
    node: Node,
}

/// A window that is described.
pub(super) struct Listening {
    /// Whether all of it is to be sent, not only what changed.
    whole: bool,
    /// The focus last sent.
    focus: accesskit::NodeId,
    /// What is still to be taken.
    update: Option<TreeUpdate>,
}

fn name(id: NodeId) -> accesskit::NodeId {
    accesskit::NodeId(id.to_bits())
}

fn rect(rect: kurbo::Rect) -> Rect {
    Rect::new(rect.x0, rect.y0, rect.x1, rect.y1)
}

/// Tells `node` the number it is for.
fn say_range(range: &Range, node: &mut Node) {
    let Range {
        now,
        min,
        max,
        text,
        orientation,
    } = range;
    if let Some(now) = *now {
        node.set_numeric_value(now);
    }
    if let Some(min) = *min {
        node.set_min_numeric_value(min);
    }
    if let Some(max) = *max {
        node.set_max_numeric_value(max);
    }
    if let Some(text) = text {
        node.set_value(&**text);
    }
    if let Some(orientation) = *orientation {
        node.set_orientation(orientation);
    }
}

/// What a node that is the element `tag` is, as HTML has it, unless what
/// it does says more.
fn role_of(tag: Tag) -> Option<Role> {
    Some(match tag {
        Tag::Button => Role::Button,
        Tag::H1 | Tag::H2 | Tag::H3 | Tag::H4 | Tag::H5 | Tag::H6 => {
            Role::Heading
        }
        Tag::Hr => Role::Splitter,
        Tag::Label => Role::Label,
        Tag::Li => Role::ListItem,
        Tag::Option => Role::ListBoxOption,
        Tag::P => Role::Paragraph,
        Tag::Select => Role::ComboBox,
        Tag::Ul => Role::List,
        // What makes a dialog or a field one says so.
        _ => return None,
    })
}

/// Which level of heading `tag` is, AccessKit's first being 0.
fn level_of(tag: Tag) -> Option<usize> {
    let headings =
        [Tag::H1, Tag::H2, Tag::H3, Tag::H4, Tag::H5, Tag::H6];
    headings.iter().position(|heading| *heading == tag)
}

impl Ui {
    /// Starts or stops describing `window` to assistive technology. Each
    /// [`frame`](Self::frame) then leaves what changed for
    /// [`take_access_update`](Self::take_access_update), the next one
    /// everything; starting again also does. Costs nothing while stopped,
    /// as it is at first.
    ///
    /// The host calls this when something such as a screen reader starts
    /// to listen.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn set_accessible(&mut self, window: WindowId, on: bool) {
        let focus = name(window.0);
        self.window_mut(window).listening = on.then(|| {
            Box::new(Listening {
                whole: true,
                focus,
                update: None,
            })
        });
        let changes = &mut self.access_changes;
        changes.wanted =
            self.windows.iter().any(|w| w.listening.is_some());
        if !changes.wanted {
            // IDs aren't used again, as something may still ask for one.
            *changes = Changes {
                last_item: changes.last_item,
                ..Changes::default()
            };
        }
    }

    /// What to tell assistive technology changed in `window` since this
    /// was last called, if anything, while it is
    /// [described](Self::set_accessible). Send it after each
    /// [`frame`](Self::frame). If one isn't taken, the next is of the
    /// whole window.
    ///
    /// Nodes are described in the window's logical pixels, scaled to
    /// physical ones by its root.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn take_access_update(
        &mut self,
        window: WindowId,
    ) -> Option<TreeUpdate> {
        self.window_mut(window).listening.as_mut()?.update.take()
    }

    /// Changes what `id` says of itself to assistive technology, by
    /// `change` from what it was. Returns whether `id` is live.
    pub fn set_access(
        &mut self,
        id: NodeId,
        change: impl FnOnce(Access) -> Access,
    ) -> bool {
        if !self.contains(id) {
            return false;
        }
        let slot = id.slot();
        let role = self.role(id);
        let before =
            self.access[slot].as_deref().cloned().unwrap_or_default();
        let after = change(before.clone());
        if before == after {
            return true;
        }
        if after.related().nodes().next().is_some() {
            self.relate(id);
        }
        let interest = after.related().interest;
        let interest_changed = before.related().interest != interest;
        let had_interest_for = self.has_interest_for(id);
        if before.is_checked() != after.is_checked() {
            self.set_state_of(id, Flags::CHECKED, after.is_checked());
        }
        if before.is_indeterminate() != after.is_indeterminate() {
            self.set_state_of(
                id,
                Flags::INDETERMINATE,
                after.is_indeterminate(),
            );
        }
        self.label_changed(id);
        self.access[slot] =
            (!after.is_empty()).then(|| Box::new(after));
        if interest_changed {
            self.interests.sources_changed();
            if self.has_interest_for(id) != had_interest_for {
                self.interest_for_changed(id);
            }
        }
        self.mark(id, Flags::ACCESSIBILITY);
        self.role_changed(id, role);
        true
    }

    /// Puts `id` in the state `flag`, or takes it out.
    pub(super) fn set_state_of(
        &self,
        id: NodeId,
        flag: Flags,
        on: bool,
    ) {
        let Some(node) = self.nodes.get(id.0) else {
            return;
        };
        if on {
            node.insert_flags(flag);
        } else {
            node.remove_flags(flag);
        }
        self.states_changed(id, flag);
    }

    /// Marks what `id`'s role no longer being `before` changes: text in
    /// it may now be its name, or no longer.
    pub(super) fn role_changed(&mut self, id: NodeId, before: Role) {
        if self.role(id) != before {
            self.mark_subtree(id, Flags::ACCESSIBILITY);
        }
    }

    // What is said.

    fn declared_access(&self, id: NodeId) -> Option<&Access> {
        self.access[id.slot()].as_deref()
    }

    /// Whether `id` does something when clicked.
    pub(super) fn is_clickable(&self, id: NodeId) -> bool {
        self.handlers[id.slot()]
            .as_deref()
            .is_some_and(Handlers::clickable)
            || self.popover_of(id).is_some()
    }

    /// What live `id` is to assistive technology: see [`Access`].
    pub(super) fn role(&self, id: NodeId) -> Role {
        let Some(node) = self.nodes.get(id.0) else {
            return Role::GenericContainer;
        };
        if node.is_root {
            return Role::Window;
        }
        let declared = self.declared_access(id);
        if let Some(role) = declared.and_then(|access| access.role) {
            return role;
        }
        #[cfg(feature = "text-input")]
        if let Some(field) = self.field(id) {
            return typed::role(field);
        }
        if node.flags().contains(Flags::DIALOG) {
            return Role::Dialog;
        }
        if self.is_hint(id) {
            return Role::Tooltip;
        }
        if let Some(role) = node.tag.and_then(role_of) {
            return role;
        }
        if node.flags().contains(Flags::FOCUSABLE)
            && self.is_clickable(id)
        {
            return Role::Button;
        }
        let labelled = declared.is_some_and(|a| a.label.is_some());
        match node.kind {
            Kind::Text(_) => Role::Label,
            Kind::Div if labelled => Role::Group,
            Kind::Custom(_) | Kind::Surface if labelled => {
                Role::Image
            }
            _ => Role::GenericContainer,
        }
    }

    /// The node that text in `id`'s place is the name of, or for a select
    /// the value, if any: the nearest that says anything, if that goes by
    /// its content.
    fn named_around(&self, id: NodeId) -> Option<NodeId> {
        let mut at = self.outer(id);
        while let Some(id) = at {
            match self.role(id) {
                Role::GenericContainer => at = self.outer(id),
                role => {
                    let is_told = named_by_content(role)
                        || self.tag(id) == Some(Tag::Select);
                    return is_told.then_some(id);
                }
            }
        }
        None
    }

    /// What `id`, which is a `role`, is called.
    pub(super) fn access_name(
        &self,
        id: NodeId,
        role: Role,
    ) -> Option<String> {
        let label = self
            .declared_access(id)
            .and_then(|access| access.label.as_deref())
            .or_else(|| self.text(id));
        #[cfg(feature = "text-input")]
        if label.is_none()
            && let Some(field) = self.field(id)
        {
            return field.placeholder();
        }
        let mut name = String::new();
        if let Some(label) = label {
            name.push_str(label);
        } else if named_by_content(role) {
            self.gather_name(id, &mut name);
        }
        Some(name).filter(|name| !name.is_empty())
    }

    /// The words in `id`.
    fn words_in(&self, id: NodeId) -> String {
        let mut words = String::new();
        if let Some(text) = self.text(id) {
            words.push_str(text);
        } else {
            self.gather_name(id, &mut words);
        }
        words
    }

    /// Whether there is nothing in `id` but words and pictures, to be
    /// told all at once: Open UI's "plain hint".
    fn is_plain(&self, id: NodeId) -> bool {
        self.descendants(id).skip(1).all(|id| {
            matches!(
                self.role(id),
                Role::Label | Role::Image | Role::GenericContainer
            )
        })
    }

    /// Adds the words in `id` to `name`.
    fn gather_name(&self, id: NodeId, name: &mut String) {
        for child in self.children(id) {
            let slot = child.slot();
            let style = self.store.get(self.styles[slot]);
            if style.display == Display::None || self.places[slot].top
            {
                continue;
            }
            let role = self.role(child);
            if role == Role::GenericContainer {
                self.gather_name(child, name);
                continue;
            }
            let labelled = self
                .declared_access(child)
                .is_some_and(|access| access.label.is_some());
            let visibility = self.inherited[slot].presence.visibility;
            if visibility == Visibility::Visible
                && (labelled || role == Role::Label)
                && let Some(words) = self.access_name(child, role)
            {
                if !name.is_empty() {
                    name.push(' ');
                }
                name.push_str(&words);
            }
        }
    }

    /// Describes live `id`, apart from what its widget adds.
    fn describe(&self, id: NodeId) -> Node {
        let slot = id.slot();
        let style = self.store.get(self.styles[slot]);
        let place = &self.places[slot];
        let inherited = &self.inherited[slot];
        let window = &self.windows[self.spaces.window(place.space)];

        let mut role = self.role(id);
        let clickable = self.is_clickable(id);
        let focusable = self
            .flags(id)
            .is_some_and(|flags| flags.contains(Flags::FOCUSABLE));
        // It says nothing, but what is in it may show.
        let unseen =
            inherited.presence.visibility == Visibility::Hidden;
        let only_a_name = role == Role::Label
            && !clickable
            && !focusable
            && self.text(id).is_some()
            && self.named_around(id).is_some();
        let says_nothing = unseen || only_a_name;
        if says_nothing {
            role = Role::GenericContainer;
        }

        let mut node = Node::new(role);
        if role == Role::Heading
            && let Some(level) = self.tag(id).and_then(level_of)
        {
            node.set_level(level);
        }
        // Every space is its window's, moved only by scrolling, and a
        // container that scrolls moves what is in it by its transform:
        // scrolling then changes one node, not every one in it. Its
        // transform moves its own bounds too, so they are moved back.
        let shift = if place.scrolls {
            self.shift_within(id)
        } else {
            Vec2::ZERO
        };
        node.set_bounds(rect(place.rect - shift));
        // What is in the top layer is the window's, as it is painted.
        let on_top = |id: NodeId| self.places[id.slot()].top;
        node.set_children(
            self.children(id)
                .filter(|&id| !on_top(id))
                .map(name)
                .collect::<Vec<_>>(),
        );
        let mut transform = Affine::IDENTITY;
        if id == window.content {
            for entry in &window.top {
                if on_top(entry.node) {
                    node.push_child(name(entry.node));
                }
            }
            transform = Affine::scale(window.scale);
        }
        if shift != Vec2::ZERO {
            transform *= Affine::translate((shift.x, shift.y));
        }
        if transform != Affine::IDENTITY {
            node.set_transform(transform);
        }
        let axes = (
            style.overflow_x.user_scrolls(),
            style.overflow_y.user_scrolls(),
        );
        if axes != (false, false) {
            let offset = self.scroll_offset(id).unwrap_or_default();
            let range = self.scroll_range(id);
            if axes.0 {
                node.set_scroll_x(offset.x);
                node.set_scroll_x_min(0.0);
                node.set_scroll_x_max(range.x);
            }
            if axes.1 {
                node.set_scroll_y(offset.y);
                node.set_scroll_y_min(0.0);
                node.set_scroll_y_max(range.y);
            }
            node.add_action(Action::SetScrollOffset);
        }
        let on_top = on_top(id);
        if style.display == Display::None
            || self
                .flags(id)
                .is_some_and(|f| f.contains(Flags::FORCE_HIDDEN))
            || (on_top && !self.showed(id))
            // All of the window but the open dialog.
            || ((on_top || self.parent(id) == Some(window.content))
                && self.is_inert(id))
        {
            node.set_hidden();
        }
        if style.clips() {
            node.set_clips_children();
        }
        if says_nothing {
            return node;
        }

        let mut tip = match self.interest_of(id) {
            Some(target) => {
                self.is_plain(target).then(|| self.words_in(target))
            }
            None => self.tooltip_text(id).map(String::from),
        }
        .filter(|words| !words.is_empty());
        // What went isn't told of, nor what another window has.
        let near = |&id: &NodeId| {
            self.contains(id) && {
                let space = self.places[id.slot()].space;
                self.spaces.window(space)
                    == self.spaces.window(place.space)
            }
        };
        let declared = self.declared_access(id);
        let labelled_by = declared
            .and_then(|access| access.related().labelled_by)
            .filter(near)
            .or_else(|| {
                let named =
                    declared.is_some_and(|a| a.label.is_some());
                let label = (!named).then(|| self.label_of(id));
                label.flatten().filter(near)
            });
        if let Some(by) = labelled_by {
            // Instead of any words of its own.
            node.set_labelled_by([name(by)]);
        } else if let Some(name) =
            // One with no name of its own, such as an icon, has its
            // tooltip's.
            self
                .access_name(id, role)
                .or_else(|| tip.take())
        {
            tip.take_if(|tip| *tip == name);
            // Where AccessKit looks for a label's text.
            if role == Role::Label {
                node.set_value(name);
            } else {
                node.set_label(name);
            }
        }
        if let Some(tip) = tip {
            node.set_description(tip);
        }
        if self.tag(id) == Some(Tag::Select) {
            // What its button shows. Its options are in the top layer or
            // hidden.
            node.set_value(self.words_in(id));
        }
        if let Some(access) = declared {
            if let Some(toggled) = access.toggled {
                node.set_toggled(toggled);
            }
            if let Some(selected) = access.selected {
                node.set_selected(selected);
            }
            if let Some(range) = access.range() {
                let hears = self.handlers[slot]
                    .as_deref()
                    .is_some_and(Handlers::hears_access);
                say_range(range, &mut node);
                if range.now.is_some() && hears && !inherited.disabled
                {
                    node.add_action(Action::Increment);
                    node.add_action(Action::Decrement);
                    node.add_action(Action::SetValue);
                }
            }
            let related = access.related();
            // What a tooltip says is told above. What has more in it is
            // somewhere to go.
            let shows = related.interest.filter(near).filter(|&to| {
                self.is_popover(to) && !self.is_plain(to)
            });
            let popover = related.popover.filter(near);
            // A button in it that closes it isn't what it opens from.
            if let Some(popover) = popover
                .or(shows)
                .filter(|&popover| !self.is_below(Some(id), popover))
            {
                node.set_expanded(self.is_open(popover));
            }
            if let Some(shows) = shows.filter(|&to| self.is_open(to))
            {
                node.push_detail(name(shows));
            }
            let controls = [related.controls, related.popover];
            for id in controls.into_iter().flatten().filter(near) {
                node.push_controlled(name(id));
            }
        }
        #[cfg(feature = "reactive")]
        if !self.bindings.lists.is_empty() {
            if let Some(place) = self.row_place(id) {
                node.set_position_in_set(place);
            }
            if let Some(count) = self.row_count(id) {
                node.set_size_of_set(count);
            }
        }
        if self
            .flags(id)
            .is_some_and(|f| f.contains(Flags::DIALOG | Flags::OPEN))
        {
            node.set_modal();
        }
        // As ARIA's roles of these names are.
        match role {
            Role::Alert => node.set_live(Live::Assertive),
            Role::Log | Role::Status => node.set_live(Live::Polite),
            _ => {}
        }
        if inherited.disabled {
            node.set_disabled();
        } else {
            if clickable {
                node.add_action(Action::Click);
            }
            if focusable {
                node.add_action(Action::Focus);
            }
        }
        node
    }

    /// Adds live `id` to `nodes`, with its items if it is a widget or a
    /// field: unless it `may_be_same` as it was, and is.
    fn describe_into(
        &mut self,
        id: NodeId,
        may_be_same: bool,
        nodes: &mut Vec<(accesskit::NodeId, Node)>,
    ) {
        let mut node = self.describe(id);
        // In the space of what is in it, as its children's are.
        let place = self.places[id.slot()].rect;
        let mut said = Vec::new();
        let presence = self.inherited[id.slot()].presence;
        let shows = presence.visibility == Visibility::Visible;
        match self.nodes.get(id.0).map(|n| n.kind) {
            Some(Kind::Custom(key)) => {
                if shows && let Some(held) = self.widgets.get(key) {
                    held.widget.accessibility(&mut AccessCx {
                        size: place.size(),
                        node: &mut node,
                        items: &mut said,
                    });
                }
            }
            #[cfg(feature = "text-input")]
            Some(Kind::Field(_)) => {
                if shows && let Some(field) = self.field(id) {
                    let origin = self.text_origin(id, field);
                    said = typed::describe(
                        field,
                        origin.to_vec2(),
                        &mut node,
                    );
                }
            }
            _ => {
                nodes.push((name(id), node));
                return;
            }
        }
        #[cfg(feature = "text-input")]
        let selection = self
            .field(id)
            .filter(|_| shows)
            .map(|field| field.editor.selection());
        let changes = &mut self.access_changes;
        let before = changes.widgets.get(&id);
        let mut items = Vec::with_capacity(said.len());
        for (at, (key, mut item)) in said.into_iter().enumerate() {
            // Most are where they were.
            let known = before.and_then(|before| {
                let same = |item: &&Item| item.key == key;
                let items = &before.items;
                items
                    .get(at)
                    .filter(same)
                    .or_else(|| items.iter().find(same))
            });
            let item_id = match known {
                Some(item) => item.id,
                None => {
                    changes.last_item += 1;
                    // No node's: those have a generation, in the bits
                    // above these 32.
                    accesskit::NodeId(changes.last_item.into())
                }
            };
            if let Some(bounds) = item.bounds() {
                let (x, y) = (place.x0, place.y0);
                item.set_bounds(Rect::new(
                    bounds.x0 + x,
                    bounds.y0 + y,
                    bounds.x1 + x,
                    bounds.y1 + y,
                ));
            }
            if node.is_disabled() {
                item.set_disabled();
            }
            node.push_child(item_id);
            items.push(Item {
                key,
                id: item_id,
                node: item,
            });
        }
        #[cfg(feature = "text-input")]
        if let Some(selection) = selection {
            typed::connect(&mut node, &mut items, selection);
        }
        let now = Described { node, items };
        if may_be_same && before == Some(&now) {
            return;
        }
        nodes.push((name(id), now.node.clone()));
        nodes
            .extend(now.items.iter().map(|i| (i.id, i.node.clone())));
        changes.widgets.insert(id, now);
    }

    // When.

    /// Lists those of `dirty`, a frame's passes' nodes and what they
    /// needed, that may be described differently now.
    pub(super) fn list_access(&mut self, dirty: &[(NodeId, Flags)]) {
        for &(id, flags) in dirty {
            let Some(node) = self.nodes.get(id.0) else {
                continue;
            };
            if flags.contains(Flags::ACCESSIBILITY) {
                let named = self.named_around(id);
                // What is in it may have changed, and so which it is for.
                let labelled = node
                    .flags()
                    .contains(Flags::LABEL)
                    .then(|| self.labelled(id))
                    .flatten();
                let marked = &mut self.access_changes.marked;
                marked.push(id);
                marked.extend(named);
                marked.extend(labelled);
                self.list_shown_by(id);
                continue;
            }
            // A part of a field is its caret, or an edit, which says so.
            let says_more = match node.kind {
                Kind::Custom(_) => Flags::PAINT | Flags::PAINT_PART,
                #[cfg(feature = "text-input")]
                Kind::Field(_) => Flags::PAINT,
                _ => continue,
            };
            if flags.intersects(says_more) {
                self.access_changes.painted.push(id);
            }
        }
    }

    /// The node to say has focus in a window: its root if none does.
    fn access_focus(&self, window: usize) -> accesskit::NodeId {
        let window = &self.windows[window];
        name(window.focus.unwrap_or(window.content))
    }

    /// Whether a described window has something to say that no node is
    /// dirty for.
    pub(super) fn access_waiting(&self) -> bool {
        self.access_changes.wanted
            && (0..self.windows.len()).any(|at| {
                self.windows[at].listening.as_ref().is_some_and(|l| {
                    l.whole || l.focus != self.access_focus(at)
                })
            })
    }

    /// Makes each described window's update from what the passes listed.
    pub(super) fn update_access(&mut self) {
        let mut marked =
            std::mem::take(&mut self.access_changes.marked);
        if self.nodes.removed().next().is_some() {
            self.list_unrelated(&mut marked);
        }
        marked.sort_unstable_by_key(|id| id.to_bits());
        marked.dedup();
        marked.retain(|&id| self.contains(id));
        let mut painted =
            std::mem::take(&mut self.access_changes.painted);
        painted.sort_unstable_by_key(|id| id.to_bits());
        painted.dedup();
        painted.retain(|&id| {
            let in_marked = marked
                .binary_search_by_key(&id.to_bits(), |m| m.to_bits());
            self.contains(id) && in_marked.is_err()
        });
        if self.nodes.removed().next().is_some() {
            let live = &self.nodes;
            self.access_changes
                .widgets
                .retain(|id, _| live.contains(id.0));
        }
        for at in 0..self.windows.len() {
            if let Some(mut to) = self.windows[at].listening.take() {
                self.update_window(at, &mut to, &marked, &painted);
                self.windows[at].listening = Some(to);
            }
        }
        // Kept for their allocations.
        marked.clear();
        painted.clear();
        self.access_changes.marked = marked;
        self.access_changes.painted = painted;
    }

    fn update_window(
        &mut self,
        at: usize,
        to: &mut Listening,
        marked: &[NodeId],
        painted: &[NodeId],
    ) {
        let focus = self.access_focus(at);
        let mut nodes = Vec::new();
        if !to.whole {
            for (ids, may_be_same) in
                [(marked, false), (painted, true)]
            {
                for &id in ids {
                    let space = self.places[id.slot()].space;
                    if self.spaces.window(space) == at {
                        self.describe_into(
                            id,
                            may_be_same,
                            &mut nodes,
                        );
                    }
                }
            }
            if nodes.is_empty() && focus == to.focus {
                return;
            }
        }
        let root = self.windows[at].content;
        // One not taken may name nodes that went since, so the two can't
        // be put together.
        let whole = to.whole || to.update.is_some();
        if whole {
            nodes.clear();
            let all: Vec<_> = self.descendants(root).collect();
            for id in all {
                self.describe_into(id, false, &mut nodes);
            }
        }
        to.whole = false;
        to.focus = focus;
        to.update = Some(TreeUpdate {
            nodes,
            tree: whole.then(|| TreeInfo {
                toolkit_name: Some("Scenery".to_owned()),
                ..TreeInfo::new(name(root))
            }),
            tree_id: TreeId::ROOT,
            focus,
        });
    }

    // What is asked.

    /// Does what assistive technology asks of a node in `window`, or of
    /// an item of a widget in it.
    pub(super) fn access_input(
        &mut self,
        window: usize,
        request: &ActionRequest,
    ) -> (Option<NodeId>, Reply) {
        let Some((id, item)) = self.asked(request.target_node) else {
            return (None, Reply::default());
        };
        // It may have changed since it was last described.
        if self.window_of(id) != Some(window) || !self.reachable(id) {
            return (None, Reply::default());
        }
        #[cfg(feature = "text-input")]
        if item.is_none()
            && let Some(reply) = self.ask_field(id, request)
        {
            return (Some(id), reply);
        }
        let own = item.is_none();
        let reply = match request.action {
            Action::Click if own && self.is_clickable(id) => {
                self.send_to(Some(id), Payload::Click)
            }
            Action::Focus if own && self.focus_allowed(id) => {
                self.set_focus(window, Some(id), true);
                Reply::default()
            }
            Action::ScrollIntoView if own => {
                self.scroll_into_view(id);
                Reply::default()
            }
            Action::SetScrollOffset
                if own
                    && let Some(ActionData::SetScrollOffset(to)) =
                        request.data =>
            {
                self.scroll_to(id, Vec2::new(to.x, to.y));
                Reply::default()
            }
            action => self.dispatch_alone(&Delivery {
                target: id,
                payload: Payload::Access(&AccessEvent {
                    action,
                    data: request.data.clone(),
                    item,
                }),
                pointer: None,
                point: None,
                captured: None,
            }),
        };
        (Some(id), reply)
    }

    /// Does what is asked of the text in `id`, if it is a field and that is
    /// something it does: edits it as typing does, so that it can be
    /// undone and is heard of.
    #[cfg(feature = "text-input")]
    fn ask_field(
        &mut self,
        id: NodeId,
        request: &ActionRequest,
    ) -> Option<Reply> {
        self.field(id)?;
        if self.inherited[id.slot()].disabled {
            return None;
        }
        match (request.action, &request.data) {
            (
                Action::SetTextSelection,
                Some(ActionData::SetTextSelection(asked)),
            ) => {
                let said = self.access_changes.widgets.get(&id)?;
                let selection = typed::selection(&said.items, asked)?;
                self.select_in_field(id, selection);
                self.reveal_later(id);
                Some(Reply::default())
            }
            (
                Action::SetValue | Action::ReplaceSelectedText,
                Some(ActionData::Value(text)),
            ) => {
                if request.action == Action::SetValue {
                    self.select_all_in(id);
                }
                let text = TextEvent::Paste(String::from(&**text));
                Some(self.send_to(Some(id), Payload::Text(&text)))
            }
            _ => None,
        }
    }

    /// The live node AccessKit names `target`; or the one it is an item
    /// of, and its key.
    fn asked(
        &self,
        target: accesskit::NodeId,
    ) -> Option<(NodeId, Option<u64>)> {
        if let Some(key) = Key::from_bits(target.0) {
            return self
                .contains(NodeId(key))
                .then_some((NodeId(key), None));
        }
        self.access_changes.widgets.iter().find_map(|(&id, said)| {
            let item = said.items.iter().find(|i| i.id == target)?;
            self.contains(id).then_some((id, Some(item.key)))
        })
    }
}
