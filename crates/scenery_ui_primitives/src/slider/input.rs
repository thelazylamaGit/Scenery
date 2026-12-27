//! What people do to a slider: by a pointer, by keys, and through assistive
//! technology. It is all on events any node can hear.

use scenery_ui::accesskit::{Action, ActionData};
use scenery_ui::ui_events::keyboard::{
    Key, KeyboardEvent, Modifiers, NamedKey,
};
use scenery_ui::ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerEvent, PointerId,
    PointerType,
};
use scenery_ui::{AccessEvent, EventCx};

use super::place::Pointer;
use super::value::{SliderValue, Span, Stride};
use super::{Drag, Held, Model, note};

impl<V: SliderValue> Model<V> {
    /// Sets number `at` to what it can be that is nearest `to`. Returns
    /// whether that is something else than it was.
    fn set(&self, cx: &mut EventCx<'_>, at: usize, to: f64) -> bool {
        let was = self.settings.value.get();
        let room = self.reach(&was, at);
        let Some(to) =
            self.settings.step.nearest(to, self.span(), room)
        else {
            return false;
        };
        self.change(cx, was.with(at, to), at, at)
    }

    /// Moves thumb `at` and the next by `by` from where they were in
    /// `from`, or as near as they can go as far apart. Returns whether that
    /// is somewhere else than they were.
    fn shift(
        &self,
        cx: &mut EventCx<'_>,
        at: usize,
        from: &V,
        by: f64,
    ) -> bool {
        let was = self.settings.value.get();
        let room = Span {
            min: self.reach(&was, at).min,
            max: self.reach(&was, at + 1).max,
        };
        let ends = (from.number(at), from.number(at + 1));
        let Some((start, end)) =
            self.settings.step.shift(ends, by, self.span(), room)
        else {
            return false;
        };
        let is = was.with(at, start).with(at + 1, end);
        self.change(cx, is, at, at + 1)
    }

    /// Sets it to `is`, in which thumbs `first` to `last` were moved, with
    /// those they push. Returns whether they are somewhere else than before.
    fn change(
        &self,
        cx: &mut EventCx<'_>,
        is: V,
        first: usize,
        last: usize,
    ) -> bool {
        let was = self.settings.value.get();
        if (first..=last).all(|at| is.number(at) == was.number(at)) {
            return false;
        }
        let Some(is) = self.push(is, first, last) else {
            return false;
        };
        self.tell(cx, is);
        true
    }

    /// Sets it to `is`, as a person did.
    fn tell(&self, cx: &mut EventCx<'_>, is: V) {
        self.settings.value.set(is);
        for f in self.settings.on_change.borrow_mut().iter_mut() {
            f(cx, is);
        }
    }

    fn commit(&self, cx: &mut EventCx<'_>) {
        let value = self.settings.value.get();
        for f in self.settings.on_commit.borrow_mut().iter_mut() {
            f(cx, value);
        }
    }

    /// Hears a pointer at thumb `at`, before the slider does.
    pub(super) fn point_at(&self, at: usize, event: &PointerEvent) {
        match event {
            PointerEvent::Enter(_) => {
                let drags = self.drag.get().is_some();
                note(self.active, |a| {
                    a.hovered = Some(at);
                    // After a drag this comes once the slider has heard
                    // of the release, when it took the pointer to be on
                    // the track, and no move need follow.
                    if !drags {
                        a.aimed = None;
                        a.target = Some(Held::Thumb(at));
                    }
                });
            }
            PointerEvent::Leave(_) => note(self.active, |a| {
                a.hovered.take_if(|hovered| *hovered == at);
            }),
            PointerEvent::Down(_) => self.pressed.set(Some(at)),
            _ => {}
        }
    }

    /// Hears a pointer anywhere in the slider.
    pub(super) fn point(
        &self,
        cx: &mut EventCx<'_>,
        event: &PointerEvent,
    ) {
        match event {
            PointerEvent::Down(press) => {
                let pressed = self.pressed.take();
                if press.button == Some(PointerButton::Primary)
                    && self.drag.get().is_none()
                {
                    self.take(cx, press.pointer.pointer_id, pressed);
                }
            }
            PointerEvent::Leave(_) => self.aim(None),
            PointerEvent::Move(update) => {
                let Some(drag) = self.drag.get() else {
                    // A finger that isn't pressing points at nothing.
                    if update.pointer.pointer_type
                        != PointerType::Touch
                    {
                        self.aim(self.along(cx));
                    }
                    return;
                };
                if drag.pointer == update.pointer.pointer_id
                    && let Some(along) = self.along(cx)
                {
                    self.drag_to(cx, drag, along);
                }
            }
            PointerEvent::Up(release)
                if release.button == Some(PointerButton::Primary) =>
            {
                self.let_go(cx, release.pointer.pointer_id);
                self.aim(self.points(cx, release));
            }
            PointerEvent::Cancel(pointer) => {
                self.let_go(cx, pointer.pointer_id);
            }
            _ => {}
        }
    }

    /// Where the pointer is along the slider.
    fn along(&self, cx: &EventCx<'_>) -> Option<Pointer> {
        let (point, size) = (cx.point()?, cx.size());
        let track =
            self.track.and_then(|track| track.get_untracked());
        // What thumbs leave of it.
        let free = track.and_then(|track| cx.content_box_size(track));
        let free = free.unwrap_or(size);
        let (at, length, free) = if self.is_vertical() {
            (size.height - point.y, size.height, free.height)
        } else {
            (point.x, size.width, free.width)
        };
        Pointer::new(at, length, free, V::COUNT)
    }

    /// Where along the slider a mouse or pen just let go is, if it is still
    /// over it.
    fn points(
        &self,
        cx: &EventCx<'_>,
        release: &PointerButtonEvent,
    ) -> Option<Pointer> {
        let hovers =
            release.pointer.pointer_type != PointerType::Touch;
        let over = cx.size().to_rect().contains(cx.point()?);
        self.along(cx).filter(|_| hovers && over)
    }

    /// The segment `pointer` is in: how many thumbs are before it.
    fn segment_at(&self, pointer: Pointer) -> usize {
        (0..V::COUNT)
            .filter(|&at| self.fraction(at) < pointer.fraction(at))
            .count()
    }

    /// What a press in segment `at` takes: what is between two thumbs, or
    /// else the only thumb next to it.
    fn held_in(at: usize) -> Held {
        match at {
            0 => Held::Thumb(0),
            _ if at < V::COUNT => Held::Interval(at - 1),
            _ => Held::Thumb(V::COUNT - 1),
        }
    }

    /// Notes what a press at `pointer` would take; `None` if it isn't over
    /// the slider.
    fn aim(&self, pointer: Option<Pointer>) {
        if self.drag.get().is_some() {
            return;
        }
        note(self.active, |a| {
            a.aimed = pointer
                .filter(|_| a.hovered.is_none())
                .map(|pointer| self.segment_at(pointer));
            a.target = match (pointer, a.aimed) {
                (None, _) => None,
                (_, Some(at)) => Some(Self::held_in(at)),
                _ => a.hovered.map(Held::Thumb),
            };
        });
    }

    /// Starts to drag what is there: the thumb that was `pressed`, the
    /// interval between two, or else the nearest thumb, which it brings to
    /// the pointer first.
    fn take(
        &self,
        cx: &mut EventCx<'_>,
        pointer: Option<PointerId>,
        pressed: Option<usize>,
    ) {
        let Some(along) = self.along(cx) else {
            return;
        };
        let from = self.settings.value.get();
        let held = pressed.map_or_else(
            || Self::held_in(self.segment_at(along)),
            Held::Thumb,
        );
        cx.capture_pointer();
        let (base, focus) = match held {
            // It doesn't jump to have its middle under the pointer.
            Held::Thumb(at) if pressed.is_some() => {
                (self.fraction(at), at)
            }
            Held::Thumb(at) => (along.fraction(at), at),
            // The nearer, for the keys to go on from.
            Held::Interval(at) => {
                let start = along.fraction(at) - self.fraction(at);
                let end =
                    self.fraction(at + 1) - along.fraction(at + 1);
                (0.0, at + usize::from(start > end))
            }
        };
        let drag = Drag {
            pointer,
            held,
            start: along.way,
            base,
            from,
            moved: false,
        };
        self.hold(cx, drag, focus);
        if pressed.is_none() {
            self.drag_to(cx, drag, along);
        }
    }

    /// Notes what is dragged, and gives thumb `focus` the keyboard's.
    fn hold(
        &self,
        cx: &mut EventCx<'_>,
        drag: Drag<V>,
        focus: usize,
    ) {
        self.drag.set(Some(drag));
        note(self.active, |a| {
            (a.target, a.aimed) = (None, None);
            a.dragged = Some(drag.held);
        });
        // One thumb has the slider's, which it is given for being pressed.
        if Self::SEVERAL
            && let Some(thumb) = self.thumbs[focus].get_untracked()
        {
            cx.prevent_default();
            cx.focus(thumb);
        }
    }

    fn drag_to(
        &self,
        cx: &mut EventCx<'_>,
        mut drag: Drag<V>,
        along: Pointer,
    ) {
        let span = self.span();
        let by = (along.way - drag.start) * span.length();
        let mut thumb = match drag.held {
            Held::Thumb(at) => at,
            Held::Interval(at) => {
                self.shift(cx, at, &drag.from, by);
                return;
            }
        };
        let to = span.min + drag.base * span.length() + by;
        let from = self.settings.value.get().number(thumb);
        if Self::SEVERAL && !drag.moved && to != from {
            // Of thumbs that cover each other only the topmost can be
            // pressed, so it is the one that can go that way.
            let middle = |at| along.fraction(at) - self.fraction(at);
            let mut there = (0..V::COUNT)
                .filter(|&at| middle(at) == middle(thumb));
            let meant = if to < from {
                there.next()
            } else {
                there.next_back()
            };
            if let Some(meant) = meant.filter(|&at| at != thumb) {
                thumb = meant;
                drag.held = Held::Thumb(thumb);
                self.hold(cx, drag, thumb);
            }
        }
        if self.set(cx, thumb, to) {
            drag.moved = true;
            self.drag.set(Some(drag));
        }
    }

    fn let_go(
        &self,
        cx: &mut EventCx<'_>,
        pointer: Option<PointerId>,
    ) {
        let Some(drag) = self.drag.get() else {
            return;
        };
        if drag.pointer != pointer {
            return;
        }
        self.drag.set(None);
        note(self.active, |a| a.dragged = None);
        let is = self.settings.value.get();
        if (0..V::COUNT)
            .any(|at| is.number(at) != drag.from.number(at))
        {
            self.commit(cx);
        }
    }

    /// Does what `event` does to number `at`, if it is a key a slider has.
    pub(super) fn key(
        &self,
        cx: &mut EventCx<'_>,
        at: usize,
        event: &KeyboardEvent,
    ) {
        let others =
            Modifiers::CONTROL | Modifiers::ALT | Modifiers::META;
        if !event.state.is_down()
            || event.modifiers.intersects(others)
        {
            return;
        }
        let span = self.span();
        let to = match event.key {
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => {
                Err((true, Stride::One))
            }
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => {
                Err((false, Stride::One))
            }
            Key::Named(NamedKey::PageUp) => Err((true, Stride::Page)),
            Key::Named(NamedKey::PageDown) => {
                Err((false, Stride::Page))
            }
            Key::Named(NamedKey::Home) => Ok(span.min),
            Key::Named(NamedKey::End) => Ok(span.max),
            _ => return,
        };
        // Else what it is in would scroll.
        cx.prevent_default();
        let changed = match to {
            Ok(end) => self.set(cx, at, end),
            Err((up, stride)) => {
                let value = self.settings.value.get();
                let along = |at| {
                    let from = value.number(at);
                    let from = from.clamp(span.min, span.max);
                    self.settings.step.along(from, up, stride, span)
                };
                let shifts =
                    event.modifiers.contains(Modifiers::SHIFT);
                match Self::interval_of(at, up).filter(|_| shifts) {
                    Some(first) => {
                        let by = along(first) - value.number(first);
                        self.shift(cx, first, &value, by)
                    }
                    None => self.set(cx, at, along(at)),
                }
            }
        };
        if changed {
            self.commit(cx);
        }
    }

    /// The first thumb of the interval thumb `at` is an end of: the one on
    /// the way `up` or down, or else the other.
    fn interval_of(at: usize, up: bool) -> Option<usize> {
        let on = (at + 1 < V::COUNT).then_some(at);
        let back = at.checked_sub(1);
        if up { on.or(back) } else { back.or(on) }
    }

    /// Does what assistive technology asks of number `at`.
    pub(super) fn asked(
        &self,
        cx: &mut EventCx<'_>,
        at: usize,
        asked: &AccessEvent,
    ) {
        let span = self.span();
        let from = self.settings.value.get().number(at);
        let along = |up| {
            self.settings.step.along(from, up, Stride::One, span)
        };
        let to = match (asked.action, &asked.data) {
            (Action::Increment, _) => along(true),
            (Action::Decrement, _) => along(false),
            (
                Action::SetValue,
                Some(ActionData::NumericValue(to)),
            ) => *to,
            (Action::SetValue, Some(ActionData::Value(to))) => {
                match to.trim().parse() {
                    Ok(to) => to,
                    Err(_) => return,
                }
            }
            _ => return,
        };
        if self.set(cx, at, to) {
            self.commit(cx);
        }
    }
}
