//! Input: sending events to nodes, and what pointers and drags are doing.
//! The keyboard is in [`focus`](super::focus).
//!
//! The tree doesn't change while an event travels: handlers borrow the
//! parts of the [`Ui`] they may read, and what they ask for is carried
//! out after. Between events any node may have gone, so everything kept
//! here that names one is let go of as it leaves the tree
//! ([`Ui::let_go`]).

use std::time::Duration;

use kurbo::{Point, Rect};
use ui_events::keyboard::Modifiers;
use ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerEvent, PointerId,
    PointerInfo, PointerScrollEvent, PointerState, PointerType,
};

use super::hit::Find;
use super::pseudo::Target;
use super::scroll::{Gesture, Step};
use super::scrollbar::{Axis, Part as BarPart};
use super::{Ui, WindowId, zoom};
use crate::event::{
    CaptureRequest, DragEvent, DragKind, EventCx, Handlers, Input,
    Outcome, Payload, Phase, Requests, ScrollPhase,
};
use crate::flags::Flags;
use crate::node::{Kind, NodeId};
use crate::style::{Cursor, CursorIcon, Display, Visibility};
use scenery_ui_style::State;

/// Which pointer: the adapters can give a touch the mouse's ID, so the
/// type is part of it.
pub(super) type PointerKey = (Option<PointerId>, PointerType);

pub(super) fn key_of(info: &PointerInfo) -> PointerKey {
    (info.pointer_id, info.pointer_type)
}

/// A pointer in a window.
pub(super) struct Pointer {
    pub(super) info: PointerInfo,
    /// The window it is in, by index.
    pub(super) window: usize,
    /// Where it is, in logical pixels.
    pub(super) point: Point,
    /// Whether a button is down, or a touch lasts.
    pub(super) down: bool,
    /// The node under it, when places were last [`tested`](Self::tested).
    under: Option<NodeId>,
    /// The [`Ui::places_changed`] that `under` was found at; zero when it
    /// must be found again.
    tested: u32,
    /// The deepest node it hovers: [`HOVER`](Flags::HOVER) is set on it
    /// and its ancestors.
    pub(super) hover: Option<NodeId>,
    pub(super) over_bar: Option<Target>,
    /// The node its primary button went down on:
    /// [`ACTIVE`](Flags::ACTIVE) is set on it and its ancestors.
    pressed: Option<NodeId>,
    /// The controls of the labels those two are in, which are in the same
    /// state.
    hover_labelled: Option<NodeId>,
    pressed_labelled: Option<NodeId>,
    /// The node its events go to, wherever it is.
    pub(super) captured: Option<NodeId>,
    /// Whether the capture is the one every touch makes, rather than
    /// asked for.
    pub(super) implicit: bool,
}

#[cfg(feature = "reactive")]
impl Pointer {
    /// The nodes it pressed or holds.
    pub(super) fn held(&self) -> [Option<NodeId>; 2] {
        [self.pressed, self.captured]
    }
}

/// A press on a scrollbar, kept until release or cancellation.
#[derive(Clone, Copy)]
pub(super) struct BarPress {
    key: PointerKey,
    container: NodeId,
    axis: Axis,
    /// What of the bar was pressed, and how far along the thumb.
    part: BarPart,
    /// When an arrow held down scrolls again.
    repeats: Option<Duration>,
}

/// How long an arrow is held before it scrolls again: long enough that a
/// click is one step.
const REPEATS_AFTER: Duration = Duration::from_millis(400);

/// How often it does from then on.
const REPEATS_EVERY: Duration = Duration::from_millis(100);

/// What is being dragged over a node.
struct Dragged {
    over: Option<NodeId>,
    accepted: bool,
}

/// What the input devices are doing.
#[derive(Default)]
pub(super) struct InputState {
    pub(super) pointers: Vec<Pointer>,
    pub(super) modifiers: Modifiers,
    /// Whether the last press was a key rather than a pointer: whether
    /// focus shows where a program puts it.
    pub(super) keyboard: bool,
    /// The focused node Space is held on, to be clicked on release.
    pub(super) armed: Option<NodeId>,
    dragged: Option<Dragged>,
    /// The scrollbar part being pressed, if any.
    bar: Option<BarPress>,
    /// The touchpad's gesture, if one is under way.
    pub(super) gesture: Gesture,
    /// An event's path, target first; kept for its allocation.
    path: Vec<NodeId>,
    /// The [`Ui::places_changed`] hover and focus were last checked at.
    settled: u32,
}

/// What an event did on its way.
#[derive(Clone, Copy, Default)]
pub(super) struct Reply {
    pub(super) default_prevented: bool,
    drop_accepted: bool,
}

/// An event on its way to `target`.
pub(super) struct Delivery<'a> {
    pub(super) target: NodeId,
    pub(super) payload: Payload<'a>,
    /// The pointer it is from, and where that is in the window.
    pub(super) pointer: Option<PointerKey>,
    pub(super) point: Option<Point>,
    /// What has captured that pointer.
    pub(super) captured: Option<NodeId>,
}

impl Ui {
    /// Sends `input` to `window`'s nodes: finds its target, runs the
    /// handlers on its way, then does what the event does by itself
    /// (focuses what was pressed, clicks, moves focus on Tab,
    /// [zooms](Self::set_zoom)) unless a handler [prevented](EventCx::prevent_default) it.
    ///
    /// Pointer events go to the node under the pointer, or the one that
    /// [captured](EventCx::capture_pointer) it; keys and text to the
    /// focused node, or for keys the content root if nothing has focus.
    /// From there they go up the tree to the content root, whose handlers
    /// so see every event. A [disabled](Self::set_disabled) node gets none:
    /// the first ancestor that isn't is the target instead.
    ///
    /// Nodes are found where the last [`frame`](Self::frame) put them.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn input(
        &mut self,
        window: WindowId,
        input: &Input,
    ) -> Outcome {
        let window = self.window_index(window);
        let (target, reply) = match input {
            Input::Pointer(event) => {
                let touched = touch_button(event);
                let event = touched.as_ref().unwrap_or(event);
                self.pointer_input(window, event)
            }
            Input::Scroll(scroll, phase) => {
                let event = &PointerEvent::Scroll(scroll.clone());
                self.scroll_input(window, event, scroll, *phase)
            }
            Input::Key(event) => self.key_input(window, event),
            Input::Text(event) => {
                let target = self.windows[window].focus;
                (target, self.send_to(target, Payload::Text(event)))
            }
            Input::Drag(event) => self.drag_input(window, event),
            Input::WindowFocus(gained) => {
                self.window_focus_input(window, *gained);
                (None, Reply::default())
            }
            Input::Access(request) => {
                self.access_input(window, request)
            }
        };
        Outcome {
            target,
            default_prevented: reply.default_prevented,
            drop_accepted: reply.drop_accepted,
        }
    }

    /// Adds `handlers` to those `id` has. Returns whether `id` is live.
    /// The builders' own methods are simpler for nodes they make; this is
    /// for a window's roots, and nodes made elsewhere.
    pub fn add_handlers(
        &mut self,
        id: NodeId,
        handlers: Handlers,
    ) -> bool {
        if !self.contains(id) {
            return false;
        }
        let role = self.role(id);
        self.handlers[id.slot()]
            .get_or_insert_default()
            .append(handlers);
        self.mark(id, Flags::ACCESSIBILITY);
        self.role_changed(id, role);
        true
    }

    /// Makes `id`, and everything in it, ignore input or not. Nothing
    /// disabled gets events, has focus or is reached with Tab, and what
    /// had focus or the pointer loses it. It is still found by
    /// [`hit_test`](Self::hit_test), covering what is behind, as a
    /// disabled button does. Returns whether `id` is live.
    pub fn set_disabled(
        &mut self,
        id: NodeId,
        disabled: bool,
    ) -> bool {
        let Some(node) = self.nodes.get(id.0) else {
            return false;
        };
        let before = if disabled {
            node.insert_flags(Flags::DISABLED)
        } else {
            node.remove_flags(Flags::DISABLED)
        };
        if before.contains(Flags::DISABLED) == disabled {
            return true;
        }
        self.inside_changed(self.parent(id), Some(State::DISABLED));
        // All in it inherits being disabled.
        self.mark(id, Flags::STYLE | Flags::ACCESSIBILITY);
        if disabled {
            self.drop_unreachable();
        }
        true
    }

    // The path events take.

    /// Whether `id` is `top`, or an event at `id` goes through it.
    pub(super) fn is_below(
        &self,
        id: Option<NodeId>,
        top: NodeId,
    ) -> bool {
        let mut at = id;
        while let Some(id) = at {
            if id == top {
                return true;
            }
            at = self.parent(id);
        }
        false
    }

    /// The nearest of `id` and its ancestors that isn't disabled, itself
    /// or by what it is in.
    pub(super) fn enabled(&self, id: NodeId) -> Option<NodeId> {
        let (mut nearest, mut at) = (Some(id), Some(id));
        while let Some(id) = at {
            at = self.parent(id);
            let flags = self.flags(id)?;
            if flags.contains(Flags::DISABLED) {
                nearest = at;
            }
        }
        nearest
    }

    /// What `window`'s pointer should look like, from the
    /// [`cursor`](crate::style::Styled::cursor) of the node under it, or
    /// the one that [captured](EventCx::capture_pointer) it: `None` for
    /// nothing. Selecting text doesn't change it. Ask after each [`input`](Self::input) and
    /// [`frame`](Self::frame), and tell the window when it changes.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    #[must_use]
    pub fn cursor(&mut self, window: WindowId) -> Option<CursorIcon> {
        let window = self.window_index(window);
        let over = self
            .input
            .pointers
            .iter()
            .filter(|p| {
                p.window == window
                    && p.info.pointer_type != PointerType::Touch
            })
            .find_map(|p| {
                Some((p.captured.or(p.hover)?, key_of(&p.info)))
            });
        // Selecting captures the pointer, but CSS goes by what it is over.
        #[cfg(feature = "text-input")]
        let over = match over {
            Some((_, key)) if self.selecting(key) => {
                self.under(key).map(|id| (id, key))
            }
            over => over,
        };
        let over = over.filter(|&(id, _)| self.contains(id));
        let cursor = over.map_or(Cursor::Auto, |(id, _)| {
            self.inherited[id.slot()].presence.cursor
        });
        match cursor {
            // As CSS's `auto` is.
            #[cfg(feature = "text-input")]
            Cursor::Auto
                if over.is_some_and(|(id, key)| {
                    self.over_text(key, id)
                }) =>
            {
                Some(CursorIcon::Text)
            }
            Cursor::Auto => Some(CursorIcon::Default),
            Cursor::None => None,
            Cursor::Icon(icon) => Some(icon),
        }
    }

    /// Whether `id` is live, enabled, and showing: not
    /// `visibility: hidden`, nor in a `display: none`, nor behind an open
    /// dialog.
    pub(super) fn reachable(&self, id: NodeId) -> bool {
        if self.contains(id)
            && self.inherited[id.slot()].presence.visibility
                == Visibility::Hidden
        {
            return false;
        }
        if self.is_inert(id) {
            return false;
        }
        let mut at = Some(id);
        while let Some(id) = at {
            let Some(flags) = self.flags(id) else {
                return false;
            };
            let style = self.store.get(self.styles[id.slot()]);
            if flags.intersects(Flags::DISABLED | Flags::FORCE_HIDDEN)
                || style.display == Display::None
            {
                return false;
            }
            at = self.parent(id);
        }
        true
    }

    /// The window `id` is in, by index.
    pub(super) fn window_of(&self, id: NodeId) -> Option<usize> {
        let mut root = id;
        while let Some(parent) = self.parent(root) {
            root = parent;
        }
        self.windows.iter().position(|w| w.content == root)
    }

    // Delivery.

    /// Sends an event down to its target and back up, then carries out
    /// what handlers asked for.
    fn dispatch(&mut self, delivery: &Delivery<'_>) -> Reply {
        let mut path = std::mem::take(&mut self.input.path);
        path.clear();
        let mut at = Some(delivery.target);
        while let Some(id) = at {
            path.push(id);
            at = self.parent(id);
        }
        let mut requests = Requests::default();
        let above = path.iter().skip(1);
        for &id in above.clone().rev() {
            if requests.stopped {
                break;
            }
            self.deliver(id, Phase::Capture, delivery, &mut requests);
        }
        if !requests.stopped {
            let target = delivery.target;
            self.deliver(
                target,
                Phase::Target,
                delivery,
                &mut requests,
            );
        }
        // Before it goes on up, so that what is typed isn't also a
        // shortcut of what the field is in.
        #[cfg(feature = "text-input")]
        if !requests.default_prevented
            && self.type_in(delivery, &mut requests)
        {
            requests.stopped = true;
            requests.default_prevented = true;
        }
        for &id in above {
            if requests.stopped {
                break;
            }
            self.deliver(id, Phase::Bubble, delivery, &mut requests);
        }
        self.input.path = path;
        let is_click = matches!(delivery.payload, Payload::Click)
            && !requests.default_prevented;
        if is_click {
            requests.toggle = self.popover_toggled(delivery.target);
        }
        let reply = self.carry_out(requests, delivery);
        if is_click && self.contains(delivery.target) {
            self.click_labelled(delivery.target);
        }
        reply
    }

    /// Clicks `id`, as no pointer did.
    pub(super) fn click(&mut self, id: NodeId) {
        self.send_to(Some(id), Payload::Click);
    }

    /// Sends an event to its target alone.
    pub(super) fn dispatch_alone(
        &mut self,
        delivery: &Delivery<'_>,
    ) -> Reply {
        let mut requests = Requests::default();
        self.deliver(
            delivery.target,
            Phase::Target,
            delivery,
            &mut requests,
        );
        self.carry_out(requests, delivery)
    }

    /// Sends `payload` to `target` alone, from no pointer.
    pub(super) fn dispatch_alone_to(
        &mut self,
        target: NodeId,
        payload: Payload<'_>,
    ) -> Reply {
        if !self.contains(target) {
            return Reply::default();
        }
        self.dispatch_alone(&Delivery {
            target,
            payload,
            pointer: None,
            point: None,
            captured: None,
        })
    }

    /// Runs what `id` has for an event in `phase`: its handlers, and at
    /// the target its widget's own method, after handlers that run on
    /// the way down and before the rest.
    pub(super) fn deliver(
        &mut self,
        id: NodeId,
        phase: Phase,
        delivery: &Delivery<'_>,
        requests: &mut Requests,
    ) {
        let widget = match self.nodes.get(id.0).map(|n| n.kind) {
            Some(Kind::Custom(key)) if phase == Phase::Target => {
                Some(key)
            }
            _ => None,
        };
        if self.handlers[id.slot()].is_none() && widget.is_none() {
            return;
        }
        #[cfg(feature = "reactive")]
        let owner = self.owner_of(id);
        let mut handlers = self.handlers[id.slot()].as_deref_mut();
        let widget = widget.and_then(|key| self.widgets.get_mut(key));
        let payload = delivery.payload;
        let mut cx = EventCx {
            nodes: &self.nodes,
            places: &self.places,
            spaces: &self.spaces,
            layout: &self.layout,
            partial: &mut self.partial,
            requests,
            node: id,
            target: delivery.target,
            phase,
            point: delivery.point,
            captured: delivery.captured,
            modifiers: self.input.modifiers,
        };
        let call = || {
            if phase != Phase::Bubble
                && let Some(handlers) = &mut handlers
            {
                handlers.call(true, &mut cx, payload);
            }
            if let Some(widget) = widget {
                match payload {
                    Payload::Pointer(e) => widget.pointer(&mut cx, e),
                    Payload::Key(e) => widget.key(&mut cx, e),
                    Payload::Text(e) => widget.text(&mut cx, e),
                    Payload::Drag(e) => widget.drag(&mut cx, e),
                    Payload::Focus(e) => widget.focus(&mut cx, &e),
                    Payload::Access(e) => widget.access(&mut cx, e),
                    _ => {}
                }
            }
            if phase != Phase::Capture
                && let Some(handlers) = &mut handlers
            {
                handlers.call(false, &mut cx, payload);
            }
        };
        // So that what they make goes with the nodes they are on.
        #[cfg(feature = "reactive")]
        owner.with(call);
        #[cfg(not(feature = "reactive"))]
        call();
    }

    fn carry_out(
        &mut self,
        requests: Requests,
        delivery: &Delivery<'_>,
    ) -> Reply {
        if let (Some(request), Some(key)) =
            (requests.pointer, delivery.pointer)
        {
            self.change_capture(key, request);
        }
        match requests.focus {
            Some(Some(id)) => {
                self.focus(id);
            }
            Some(None) => {
                if let Some(window) = self.window_of(delivery.target)
                {
                    self.set_focus(window, None, false);
                }
            }
            None => {}
        }
        if let Some((popup, source)) = requests.toggle {
            self.toggle_popup(popup, source);
        }
        for change in requests.deferred {
            change(self);
        }
        Reply {
            default_prevented: requests.default_prevented,
            drop_accepted: requests.drop_accepted,
        }
    }

    /// Sends an event that isn't a pointer's to `target`, if there is one.
    pub(super) fn send_to(
        &mut self,
        target: Option<NodeId>,
        payload: Payload<'_>,
    ) -> Reply {
        match target {
            Some(target) => self.dispatch(&Delivery {
                target,
                payload,
                pointer: None,
                point: None,
                captured: None,
            }),
            None => Reply::default(),
        }
    }

    /// Sends one of pointer `key`'s events to `target`, if there is one.
    fn send_pointer(
        &mut self,
        key: PointerKey,
        target: Option<NodeId>,
        payload: Payload<'_>,
    ) -> Reply {
        match target {
            Some(target) => {
                let delivery =
                    self.pointer_delivery(key, target, payload);
                self.dispatch(&delivery)
            }
            None => Reply::default(),
        }
    }

    /// One of pointer `key`'s events, for `target`.
    fn pointer_delivery<'a>(
        &self,
        key: PointerKey,
        target: NodeId,
        payload: Payload<'a>,
    ) -> Delivery<'a> {
        let pointer = self.pointer(key);
        Delivery {
            target,
            payload,
            pointer: Some(key),
            point: pointer.map(|p| p.point),
            captured: pointer.and_then(|p| p.captured),
        }
    }

    // Pointers.

    pub(super) fn pointer(
        &self,
        key: PointerKey,
    ) -> Option<&Pointer> {
        self.input.pointers.iter().find(|p| key_of(&p.info) == key)
    }

    pub(super) fn pointer_mut(
        &mut self,
        key: PointerKey,
    ) -> Option<&mut Pointer> {
        self.input
            .pointers
            .iter_mut()
            .find(|p| key_of(&p.info) == key)
    }

    /// Notes that the pointer of an event is where `state` says.
    fn locate(
        &mut self,
        window: usize,
        info: &PointerInfo,
        state: &PointerState,
    ) -> PointerKey {
        let key = key_of(info);
        self.input.modifiers = state.modifiers;
        // Not the event's scale factor, which adapters get wrong.
        let scale = self.windows[window].scale;
        let point = Point::new(
            state.position.x / scale,
            state.position.y / scale,
        );
        if self.pointer(key).is_some_and(|p| p.window != window) {
            self.cancel_pointer(key);
            self.set_hover(key, None);
        }
        match self.pointer_mut(key) {
            Some(pointer) => {
                if pointer.point != point {
                    pointer.tested = 0;
                }
                pointer.point = point;
                pointer.window = window;
            }
            None => self.input.pointers.push(Pointer {
                info: *info,
                window,
                point,
                down: false,
                under: None,
                tested: 0,
                hover: None,
                over_bar: None,
                pressed: None,
                hover_labelled: None,
                pressed_labelled: None,
                captured: None,
                implicit: false,
            }),
        }
        key
    }

    /// Has the pointers in `window` be where they are on the display, its
    /// logical pixels being `by` times as many.
    pub(super) fn rescale_pointers(
        &mut self,
        window: usize,
        by: f64,
    ) {
        for pointer in &mut self.input.pointers {
            if pointer.window == window {
                pointer.point =
                    (pointer.point.to_vec2() * by).to_point();
                pointer.tested = 0;
            }
        }
    }

    /// The node under pointer `key`, tested again only if it or any node
    /// moved. Inside the window that is at least the content root.
    fn under(&mut self, key: PointerKey) -> Option<NodeId> {
        let changed = self.places_changed;
        let pointer = self.pointer(key)?;
        if pointer.tested == changed
            && pointer.under.is_none_or(|id| self.contains(id))
        {
            return pointer.under;
        }
        let (window, point) = (pointer.window, pointer.point);
        let state = &self.windows[window];
        let under = self
            .hit_window(Find::Target, window, point)
            .or_else(|| {
                Rect::from_origin_size(Point::ZERO, state.size)
                    .contains(point)
                    .then_some(state.content)
            });
        let pointer = self.pointer_mut(key)?;
        pointer.under = under;
        pointer.tested = changed;
        under
    }

    /// Where pointer `key`'s events go: the node that captured it, or the
    /// one under it.
    fn aim(&mut self, key: PointerKey) -> Option<NodeId> {
        let captured = self.pointer(key)?.captured;
        captured.or_else(|| self.under(key))
    }

    fn pointer_input(
        &mut self,
        window: usize,
        event: &PointerEvent,
    ) -> (Option<NodeId>, Reply) {
        let payload = Payload::Pointer(event);
        match event {
            // The move that follows says where it is.
            PointerEvent::Enter(_) => (None, Reply::default()),
            PointerEvent::Leave(info) => {
                let key = key_of(info);
                // While captured it is still over the node that has it;
                // moves, or the release, say where it goes.
                if let Some(pointer) = self.pointer(key)
                    && pointer.captured.is_none()
                {
                    let down = pointer.down;
                    self.set_hover(key, None);
                    // What it pressed stays so until the release, which
                    // still arrives.
                    if !down {
                        self.forget_pointer(key);
                    }
                }
                (None, Reply::default())
            }
            PointerEvent::Cancel(info) => {
                let key = key_of(info);
                let target = self.aim(key);
                self.cancel_pointer(key);
                self.set_hover(key, None);
                self.forget_pointer(key);
                (target, Reply::default())
            }
            PointerEvent::Move(update) => {
                let key = self.locate(
                    window,
                    &update.pointer,
                    &update.current,
                );
                if self.drag_bar(key) {
                    return (None, Reply::default());
                }
                self.move_long_press(key);
                self.hover_again(key);
                let target = self.aim(key);
                let target = target.and_then(|id| self.enabled(id));
                let reply = self.send_pointer(key, target, payload);
                #[cfg(feature = "text-input")]
                if !reply.default_prevented {
                    self.drag_text(key);
                }
                (target, reply)
            }
            PointerEvent::Scroll(scroll) => self.scroll_input(
                window,
                event,
                scroll,
                ScrollPhase::of(&scroll.delta),
            ),
            PointerEvent::Gesture(gesture) => {
                let key = self.locate(
                    window,
                    &gesture.pointer,
                    &gesture.state,
                );
                let target = self.under(key);
                let target = target.and_then(|id| self.enabled(id));
                (target, self.send_pointer(key, target, payload))
            }
            PointerEvent::Down(press) => {
                let key =
                    self.locate(window, &press.pointer, &press.state);
                let primary =
                    press.button == Some(PointerButton::Primary);
                self.press(window, key, primary, payload)
            }
            PointerEvent::Up(release) => {
                let key = self.locate(
                    window,
                    &release.pointer,
                    &release.state,
                );
                let primary =
                    release.button == Some(PointerButton::Primary);
                let last = release.state.buttons.is_empty();
                let end = self.aim(key);
                if let Some(point) =
                    self.pointer(key).map(|p| p.point)
                {
                    self.release_outside(window, end, point);
                }
                if primary
                    && let Some(drag) = self.input.bar
                    && drag.key == key
                {
                    self.input.bar = None;
                    self.bars.refresh(drag.container);
                    self.hover_again(key);
                    if last
                        && let Some(pointer) = self.pointer_mut(key)
                    {
                        pointer.down = false;
                    }
                    return (None, Reply::default());
                }
                self.release(key, primary, last, payload)
            }
        }
    }

    /// A press of `key` on a scrollbar, if it is on one: what the press
    /// then did.
    fn press_on_bar(
        &mut self,
        key: PointerKey,
    ) -> Option<(Option<NodeId>, Reply)> {
        let point = self.pointer(key)?.point;
        let under = self.under(key);
        let (id, bar, part) = self.bar_at(under, point)?;
        self.press_bar(id, bar.axis, part);
        self.input.bar = Some(BarPress {
            key,
            container: id,
            axis: bar.axis,
            part,
            repeats: matches!(part, BarPart::Button { .. })
                .then(|| self.clock.now() + REPEATS_AFTER),
        });
        self.bars.refresh(id);
        if let Some(pointer) = self.pointer_mut(key) {
            pointer.down = true;
        }
        Some((None, Reply::default()))
    }

    /// Moves the thumb `key` drags, if it drags one, to where it is.
    /// Returns whether it does.
    fn drag_bar(&mut self, key: PointerKey) -> bool {
        let Some(drag) = self.input.bar.filter(|d| d.key == key)
        else {
            return false;
        };
        let BarPart::Thumb(grab) = drag.part else {
            return false;
        };
        let Some(point) = self.pointer(key).map(|p| p.point) else {
            return true;
        };
        let id = drag.container;
        let bars = self.scrollbars(id);
        let Some(bar) =
            bars.into_iter().flatten().find(|b| b.axis == drag.axis)
        else {
            return true;
        };
        let space = self.places[id.slot()].space;
        let inside = point - self.spaces.to_window(space);
        let along = bar.offset_at(bar.start_for(inside, grab));
        let mut to = self.scroll_offset(id).unwrap_or_default();
        match drag.axis {
            Axis::Across => to.x = along,
            Axis::Down => to.y = along,
        }
        self.scroll_to(id, to);
        true
    }

    /// The part held by the pointer on this axis.
    pub(super) fn pressed_part(
        &self,
        id: NodeId,
        axis: Axis,
    ) -> Option<Target> {
        self.input
            .bar
            .filter(|p| p.container == id && p.axis == axis)
            .map(|p| p.part.target(id, axis))
    }

    /// The scrollbar arrow held down, while the pointer is over it, and
    /// when it scrolls again.
    ///
    /// Looked for where the bar is now rather than in what is hovered: a
    /// touch hovers nothing, and a style can take the arrow away.
    fn held_arrow(&self) -> Option<(BarPress, Duration)> {
        let press = self.input.bar?;
        let at = press.repeats?;
        let point = self.pointer(press.key)?.point;
        let (id, bar, part) =
            self.bar_at(Some(press.container), point)?;
        let held = (press.container, press.axis, press.part);
        ((id, bar.axis, part) == held).then_some((press, at))
    }

    /// When a scrollbar's arrow held down scrolls again.
    pub(super) fn next_bar_press(&self) -> Option<Duration> {
        self.held_arrow().map(|(_, at)| at)
    }

    /// Scrolls by a scrollbar's arrow held down, if it is time to.
    pub(super) fn repeat_bar_press(&mut self) {
        let now = self.clock.now();
        let Some((press, _)) =
            self.held_arrow().filter(|&(_, at)| at <= now)
        else {
            return;
        };
        self.press_bar(press.container, press.axis, press.part);
        if let Some(bar) = &mut self.input.bar {
            bar.repeats = Some(now + REPEATS_EVERY);
        }
    }

    /// Has the pointers hover the bars that started or stopped showing
    /// under them, or none. Returns whether any does.
    pub(super) fn hover_turned_bars(&mut self) -> bool {
        if !self.bars.take_turned() {
            return false;
        }
        let mut changed = false;
        for at in 0..self.input.pointers.len() {
            let pointer = &self.input.pointers[at];
            let (key, over) = (key_of(&pointer.info), pointer.hover);
            if key.1 != PointerType::Touch {
                changed |= self.hover_bar(key, over);
            }
        }
        changed
    }

    /// Makes the bar pointer `key` hovers the one it is over, if any, of
    /// `over` or what that is in. Returns whether that changed.
    fn hover_bar(
        &mut self,
        key: PointerKey,
        over: Option<NodeId>,
    ) -> bool {
        let Some(pointer) = self.pointer(key) else {
            return false;
        };
        let previous = pointer.over_bar;
        if self.bars.is_empty() && previous.is_none() {
            return false;
        }
        let next = self
            .bar_at(over, pointer.point)
            .map(|(id, bar, part)| part.target(id, bar.axis));
        if previous == next {
            return false;
        }
        for target in previous.into_iter().chain(next) {
            self.bars.refresh(target.node);
        }
        if let Some(pointer) = self.pointer_mut(key) {
            pointer.over_bar = next;
        }
        true
    }

    /// Sends a scroll, `event` and its `scroll`, to what is under the
    /// pointer, then scrolls what it is in, in `phase` of a gesture.
    fn scroll_input(
        &mut self,
        window: usize,
        event: &PointerEvent,
        scroll: &PointerScrollEvent,
        phase: ScrollPhase,
    ) -> (Option<NodeId>, Reply) {
        let key = self.locate(window, &scroll.pointer, &scroll.state);
        // To what is under the pointer even while captured, as the
        // W3C's wheel events, which capture leaves alone.
        let under = self.under(key);
        let target = under.and_then(|id| self.enabled(id));
        let reply =
            self.send_pointer(key, target, Payload::Pointer(event));
        // Its end still ends a gesture that began as a scroll.
        if zoom::zooms(scroll.state.modifiers)
            && phase != ScrollPhase::Ended
        {
            if !reply.default_prevented {
                self.zoom_by_wheel(window, &scroll.delta, phase);
            }
            return (target, reply);
        }
        // What is disabled still scrolls what it is in.
        if !reply.default_prevented
            && let Some(from) = under.filter(|&id| self.contains(id))
        {
            let shift =
                scroll.state.modifiers.contains(Modifiers::SHIFT);
            let scale = self.windows[window].scale;
            let step = Step::of_wheel(&scroll.delta, shift, scale);
            let at =
                std::time::Duration::from_nanos(scroll.state.time);
            self.scroll_by_wheel(from, step, phase, at);
        }
        (target, reply)
    }

    fn press(
        &mut self,
        window: usize,
        key: PointerKey,
        primary: bool,
        payload: Payload<'_>,
    ) -> (Option<NodeId>, Reply) {
        self.input.keyboard = false;
        self.hover_again(key);
        let start = self.aim(key);
        if let Some(point) = self.pointer(key).map(|p| p.point) {
            self.press_outside(window, start, point);
        }
        // A press catches what coasts under it.
        if let Some(under) = self.under(key) {
            self.stop_coasting(under);
        }
        // Over what is in the container, so before it is told.
        if primary && let Some(bar) = self.press_on_bar(key) {
            return bar;
        }
        let target = self.aim(key);
        self.start_long_press(key, target);
        let target = target.and_then(|id| self.enabled(id));
        self.windows[window].navigate_from = target;
        let touch = key.1 == PointerType::Touch;
        if let Some(pointer) = self.pointer_mut(key) {
            pointer.down = true;
            // As the W3C's: a touch belongs to what it started on.
            if touch && pointer.captured.is_none() {
                pointer.captured = target;
                pointer.implicit = true;
            }
        }
        if primary {
            self.set_pressed(key, target);
        }
        let reply = self.send_pointer(key, target, payload);
        if !reply.default_prevented {
            let mut at = target.filter(|&id| self.contains(id));
            while let Some(id) = at {
                if self.focus_allowed(id) {
                    break;
                }
                at = self.parent(id);
            }
            self.set_focus(window, at, false);
            #[cfg(feature = "text-input")]
            if primary {
                self.press_text(key, target, payload);
            }
        }
        (target, reply)
    }

    fn release(
        &mut self,
        key: PointerKey,
        primary: bool,
        last: bool,
        payload: Payload<'_>,
    ) -> (Option<NodeId>, Reply) {
        let aimed = self.aim(key);
        // A finger that slid off what it pressed doesn't click it,
        // though the touch is still its own.
        let end = if self.pointer(key).is_some_and(|p| p.implicit) {
            self.under(key)
        } else {
            aimed
        };
        let target = aimed.and_then(|id| self.enabled(id));
        let reply = self.send_pointer(key, target, payload);
        let mut clicked = None;
        #[cfg(feature = "text-input")]
        if primary {
            self.typing.drag.take_if(|drag| drag.key == key);
        }
        if primary {
            let pressed = self.pointer(key).and_then(|p| p.pressed);
            self.set_pressed(key, None);
            // As the W3C's: what both the press and the release were in.
            clicked = pressed;
            while let Some(id) = clicked
                && !self.is_below(end, id)
            {
                clicked = self.parent(id);
            }
        }
        if last && let Some(pointer) = self.pointer_mut(key) {
            pointer.down = false;
            pointer.captured = None;
            pointer.implicit = false;
        }
        let clicked = clicked.and_then(|id| self.enabled(id));
        // Held long enough to show interest, it wasn't a tap.
        if !self.end_long_press(key) {
            self.send_pointer(key, clicked, Payload::Click);
        }
        if key.1 == PointerType::Touch {
            self.forget_pointer(key);
        } else {
            self.hover_again(key);
        }
        (target, reply)
    }

    /// Takes the pointer from what has it or is pressed by it, telling it
    /// with a [`Cancel`](PointerEvent::Cancel).
    pub(super) fn cancel_pointer(&mut self, key: PointerKey) {
        if let Some(press) = self.input.bar.take_if(|p| p.key == key)
        {
            self.bars.refresh(press.container);
        }
        self.end_long_press(key);
        let Some(pointer) = self.pointer_mut(key) else {
            return;
        };
        pointer.down = false;
        pointer.implicit = false;
        #[cfg(feature = "text-input")]
        self.typing.drag.take_if(|drag| drag.key == key);
        let Some(pointer) = self.pointer_mut(key) else {
            return;
        };
        let captured = pointer.captured.take();
        let target = captured.or(pointer.pressed);
        let cancel = PointerEvent::Cancel(pointer.info);
        self.set_pressed(key, None);
        let target = target.filter(|&id| self.contains(id));
        self.send_pointer(key, target, Payload::Pointer(&cancel));
    }

    fn forget_pointer(&mut self, key: PointerKey) {
        self.input.pointers.retain(|p| key_of(&p.info) != key);
    }

    fn change_capture(
        &mut self,
        key: PointerKey,
        request: CaptureRequest,
    ) {
        let Some(pointer) = self.pointer_mut(key) else {
            return;
        };
        match request {
            CaptureRequest::Take(id) => {
                if !pointer.down {
                    return;
                }
                pointer.implicit = false;
                let before = pointer.captured.replace(id);
                if let Some(before) = before
                    && before != id
                {
                    let cancel = PointerEvent::Cancel(pointer.info);
                    self.send_pointer(
                        key,
                        Some(before),
                        Payload::Pointer(&cancel),
                    );
                }
            }
            CaptureRequest::Release(id) => {
                if pointer.captured != Some(id) {
                    return;
                }
                pointer.captured = None;
                pointer.implicit = false;
            }
        }
        self.hover_again(key);
    }

    /// Brings what pointer `key` hovers up to date. A touch hovers
    /// nothing.
    pub(super) fn hover_again(&mut self, key: PointerKey) {
        if key.1 != PointerType::Touch {
            let over = self.aim(key);
            self.set_hover(key, over);
        }
    }

    /// Makes `over` the deepest node pointer `key` hovers, and tells each
    /// node it left and entered.
    fn set_hover(&mut self, key: PointerKey, over: Option<NodeId>) {
        self.hover_bar(key, over);
        let labelled = self.labelled_around(over);
        let Some(pointer) = self.pointer_mut(key) else {
            return;
        };
        let before = std::mem::replace(&mut pointer.hover, over);
        if before == over {
            return;
        }
        let was_labelled =
            std::mem::replace(&mut pointer.hover_labelled, labelled);
        let info = pointer.info;
        self.interests.attention_moved();
        self.move_state(Flags::HOVER, before, over);
        self.move_state(Flags::HOVER, was_labelled, labelled);
        // Children leave before their parents, and enter after them, as
        // the W3C's.
        let mut left = Vec::new();
        self.list_below(before, over, &mut left);
        let mut entered = Vec::new();
        self.list_below(over, before, &mut entered);
        for (nodes, event) in [
            (left, PointerEvent::Leave(info)),
            (
                entered.into_iter().rev().collect(),
                PointerEvent::Enter(info),
            ),
        ] {
            for target in nodes {
                if self.enabled(target) != Some(target) {
                    continue;
                }
                let payload = Payload::Pointer(&event);
                let delivery =
                    self.pointer_delivery(key, target, payload);
                self.dispatch_alone(&delivery);
            }
        }
    }

    /// Lists `from` and its ancestors up to the first `other` is in.
    fn list_below(
        &self,
        from: Option<NodeId>,
        other: Option<NodeId>,
        out: &mut Vec<NodeId>,
    ) {
        let mut at = from;
        while let Some(id) = at
            && !self.is_below(other, id)
        {
            out.push(id);
            at = self.parent(id);
        }
    }

    fn set_pressed(&mut self, key: PointerKey, id: Option<NodeId>) {
        let labelled = self.labelled_around(id);
        let Some(pointer) = self.pointer_mut(key) else {
            return;
        };
        let before = std::mem::replace(&mut pointer.pressed, id);
        let was_labelled = std::mem::replace(
            &mut pointer.pressed_labelled,
            labelled,
        );
        self.move_state(Flags::ACTIVE, before, id);
        self.move_state(Flags::ACTIVE, was_labelled, labelled);
    }

    /// Makes `id`, if any, the focused node Space is held on.
    pub(super) fn arm(&mut self, id: Option<NodeId>) {
        let before = std::mem::replace(&mut self.input.armed, id);
        self.move_state(Flags::ACTIVE, before, id);
    }

    /// Moves a state bit from `before` and its ancestors to `after` and
    /// its, touching only the nodes that differ, and leaving those
    /// another pointer keeps in that state. What holds it is updated
    /// before this is called.
    ///
    /// Only nodes whose style depends on the state need styling again.
    fn move_state(
        &self,
        flag: Flags,
        before: Option<NodeId>,
        after: Option<NodeId>,
    ) {
        let mut at = after;
        while let Some(id) = at
            && let Some(node) = self.nodes.get(id.0)
            && !node.insert_flags(flag).contains(flag)
        {
            self.states_changed(id, flag);
            at = self.parent(id);
        }
        let mut at = before;
        while let Some(id) = at
            && let Some(node) = self.nodes.get(id.0)
            && !self.holds_state(flag, id)
        {
            node.remove_flags(flag);
            self.states_changed(id, flag);
            at = self.parent(id);
        }
    }

    /// Whether a pointer, or the Space key, keeps `id` in a state.
    fn holds_state(&self, flag: Flags, id: NodeId) -> bool {
        let hover = flag == Flags::HOVER;
        self.input.pointers.iter().any(|p| {
            let (at, labelled) = if hover {
                (p.hover, p.hover_labelled)
            } else {
                (p.pressed, p.pressed_labelled)
            };
            self.is_below(at, id) || self.is_below(labelled, id)
        }) || (!hover && self.is_below(self.input.armed, id))
    }

    // Drags.

    fn drag_input(
        &mut self,
        window: usize,
        event: &DragEvent,
    ) -> (Option<NodeId>, Reply) {
        let over = match event.kind {
            DragKind::Leave => None,
            DragKind::Enter | DragKind::Over | DragKind::Drop => self
                .hit_window(Find::Target, window, event.position)
                .and_then(|id| self.enabled(id)),
        };
        let before = self
            .input
            .dragged
            .as_ref()
            .and_then(|dragged| dragged.over);
        if before != over {
            self.send_drag(before, DragKind::Leave, event);
            self.send_drag(over, DragKind::Enter, event);
        }
        let reply = self.send_drag(over, DragKind::Over, event);
        self.input.dragged = Some(Dragged {
            over: over.filter(|&id| self.contains(id)),
            accepted: reply.drop_accepted,
        });
        match event.kind {
            DragKind::Enter | DragKind::Over => {}
            DragKind::Leave => self.input.dragged = None,
            DragKind::Drop => {
                if let Some(dragged) = self.input.dragged.take() {
                    let kind = if dragged.accepted {
                        DragKind::Drop
                    } else {
                        DragKind::Leave
                    };
                    self.send_drag(dragged.over, kind, event);
                }
            }
        }
        (over, reply)
    }

    fn send_drag(
        &mut self,
        target: Option<NodeId>,
        kind: DragKind,
        event: &DragEvent,
    ) -> Reply {
        let Some(target) = target.filter(|&id| self.contains(id))
        else {
            return Reply::default();
        };
        let event = DragEvent {
            kind,
            ..event.clone()
        };
        self.dispatch(&Delivery {
            target,
            payload: Payload::Drag(&event),
            pointer: None,
            point: Some(event.position),
            captured: None,
        })
    }

    // Keeping up with the tree.

    /// Brings hover up to date with where the frame just put things, and
    /// takes the pointer and focus from what was hidden. Does nothing if
    /// no place changed since the last time.
    pub(super) fn settle_input(&mut self) {
        if self.input.settled == self.places_changed {
            return;
        }
        self.input.settled = self.places_changed;
        self.drop_unreachable();
        let keys: Vec<PointerKey> = self
            .input
            .pointers
            .iter()
            .map(|p| key_of(&p.info))
            .collect();
        for key in keys {
            self.hover_again(key);
        }
    }

    /// Takes the pointer and focus from nodes that were hidden or
    /// disabled, or that a dialog opened over.
    pub(super) fn drop_unreachable(&mut self) {
        for window in 0..self.windows.len() {
            if let Some(id) = self.windows[window].focus
                && !self.reachable(id)
            {
                self.set_focus(window, None, false);
            }
        }
        let lost: Vec<PointerKey> = self
            .input
            .pointers
            .iter()
            .filter(|p| {
                p.captured
                    .or(p.pressed)
                    .is_some_and(|id| !self.reachable(id))
            })
            .map(|p| key_of(&p.info))
            .collect();
        for key in lost {
            self.cancel_pointer(key);
        }
    }

    /// Lets go of `top` and what is in it, about to leave its parent, so
    /// nothing kept names a node that went, and no ancestor left behind
    /// keeps a state for one. A subtree only `moving` keeps the pointer
    /// and focus; hover follows in the next frame.
    pub(super) fn let_go(&mut self, top: NodeId, moving: bool) {
        let parent = self.parent(top);
        for at in 0..self.input.pointers.len() {
            let pointer = &self.input.pointers[at];
            let (hover, pressed, captured) =
                (pointer.hover, pointer.pressed, pointer.captured);
            if self.is_below(hover, top) {
                self.input.pointers[at].hover = parent;
                self.move_state(Flags::HOVER, hover, parent);
            }
            if self.is_below(pressed, top) {
                self.input.pointers[at].pressed = None;
                self.move_state(Flags::ACTIVE, pressed, None);
            }
            let pointer = &mut self.input.pointers[at];
            let hover = pointer.hover_labelled;
            let pressed = pointer.pressed_labelled;
            if self.is_below(hover, top) {
                self.input.pointers[at].hover_labelled = None;
                self.move_state(Flags::HOVER, hover, None);
            }
            if self.is_below(pressed, top) {
                self.input.pointers[at].pressed_labelled = None;
                self.move_state(Flags::ACTIVE, pressed, None);
            }
            if !moving && self.is_below(captured, top) {
                self.input.pointers[at].captured = None;
            }
            self.input.pointers[at].tested = 0;
        }
        if self.is_below(self.input.armed, top) {
            self.arm(None);
        }
        if let Some(dragged) = &self.input.dragged
            && self.is_below(dragged.over, top)
        {
            self.input.dragged = None;
        }
        if let Some(drag) = self.input.bar
            && !moving
            && self.is_below(Some(drag.container), top)
        {
            self.input.bar = None;
        }
        #[cfg(feature = "text-input")]
        if !moving {
            self.let_go_of_text(top);
        }
        for at in 0..self.windows.len() {
            if moving {
                break;
            }
            if self.is_below(self.windows[at].focus, top) {
                self.windows[at].focus = None;
            }
            if self.is_below(self.windows[at].navigate_from, top) {
                self.windows[at].navigate_from = parent;
            }
        }
    }

    /// Hands focus over to the window the moved `top` is in now, if it
    /// left the one that had it.
    pub(super) fn follow_focus(&mut self, top: NodeId) {
        let Some(from) = self
            .windows
            .iter()
            .position(|w| self.is_below(w.focus, top))
        else {
            return;
        };
        let Some(to) = self.window_of(top) else {
            return;
        };
        if from != to {
            let focus = self.windows[from].focus.take();
            self.set_focus(to, None, false);
            self.windows[to].focus = focus;
            self.windows[to].navigate_from = focus;
        }
    }
}

/// `event`, if it is a finger coming down or going up, with the button the
/// W3C has for that: the primary one. Adapters give it none.
fn touch_button(event: &PointerEvent) -> Option<PointerEvent> {
    let with = |event: &PointerButtonEvent| {
        let touch = event.pointer.pointer_type == PointerType::Touch;
        (touch && event.button.is_none()).then(|| {
            PointerButtonEvent {
                button: Some(PointerButton::Primary),
                ..event.clone()
            }
        })
    };
    match event {
        PointerEvent::Down(press) => {
            with(press).map(PointerEvent::Down)
        }
        PointerEvent::Up(release) => {
            with(release).map(PointerEvent::Up)
        }
        _ => None,
    }
}
