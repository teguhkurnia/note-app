use super::*;

impl Workspace {
    /// Drives the drawer from a horizontal pan.
    ///
    /// A drag that starts at the very left edge is not usable here: Android
    /// claims the leading edge for the system back gesture, so the app never
    /// sees those touches. The gesture is therefore read from the pan GPUI
    /// recognises anywhere on the list.
    pub(super) fn on_horizontal_swipe(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui::{ScrollDelta, TouchPhase};

        if self.screen != Screen::List {
            return;
        }

        // Release and cancel carry no useful delta, so they are handled before
        // the direction test: otherwise a slow swipe released mid-way never
        // settles and the drawer stays half open.
        if matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            if self.swipe_dragging {
                self.swipe_dragging = false;
                let open = self.swipe_offset >= ROW_SWIPE_WIDTH * ROW_SWIPE_THRESHOLD;
                if open {
                    Self::haptic(gpui_mobile::packages::vibration::HapticFeedback::Light);
                }
                self.settle_swipe(if open { ROW_SWIPE_WIDTH } else { 0.0 }, cx);
                return;
            }
            if self.dragging_drawer {
                self.dragging_drawer = false;
                let target = if self.drawer >= DRAWER_OPEN_THRESHOLD {
                    1.0
                } else {
                    0.0
                };
                self.settle_drawer(target, cx);
            }
            return;
        }

        let ScrollDelta::Pixels(delta) = event.delta else {
            return;
        };
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));

        match event.touch_phase {
            TouchPhase::Started => {
                // Mostly horizontal, and in a direction something can move.
                if dx.abs() <= dy.abs() * 1.5 {
                    return;
                }
                // An open row is what a pan acts on first: right closes it and
                // left widens it. Without this the same rightward pan would be
                // read as opening the drawer.
                if self.swipe_row.is_some() {
                    self.swipe_anim += 1;
                    self.swipe_dragging = true;
                    window.prevent_default();
                    return;
                }
                // A leftward pan over a row reveals its delete action. The
                // drawer only ever travels the other way, so the two gestures
                // never compete.
                if dx < 0.0
                    && self.drawer <= 0.0
                    && !self.selecting
                    && let Some(id) = self.row_at(event.position)
                {
                    self.swipe_anim += 1;
                    self.swipe_dragging = true;
                    self.swipe_row = Some(id);
                    self.swipe_offset = 0.0;
                    window.prevent_default();
                    return;
                }
                let wants_open = dx > 0.0 && self.drawer <= 0.0;
                let wants_close = dx < 0.0 && self.drawer >= 1.0;
                if !wants_open && !wants_close {
                    return;
                }
                // Interrupt any settle animation still running.
                self.drawer_anim += 1;
                self.dragging_drawer = true;
                self.drag_origin = self.drawer * DRAWER_WIDTH;
                self.drag_travel = 0.0;
            }
            TouchPhase::Moved => {
                if self.swipe_dragging {
                    // The finger's leftward travel is `-dx`; the row follows it.
                    self.swipe_offset = (self.swipe_offset - dx).clamp(0.0, ROW_SWIPE_WIDTH);
                    window.prevent_default();
                    cx.notify();
                    return;
                }
                if !self.dragging_drawer {
                    return;
                }
                self.drag_travel += dx;
                self.drawer =
                    ((self.drag_origin + self.drag_travel) / DRAWER_WIDTH).clamp(0.0, 1.0);
                cx.notify();
            }
            _ => {}
        }
    }

    /// The note whose row is under `position`, from the bounds rows record
    /// while painting.
    pub(super) fn row_at(&self, position: gpui::Point<Pixels>) -> Option<NoteId> {
        let hits = self.row_hits.borrow();
        hits.iter()
            .find(|(_, bounds)| bounds.contains(&position))
            .and_then(|(index, _)| self.summaries.get(*index))
            .map(|summary| summary.id)
    }

    /// Animates a swiped row to `target` pixels of reveal.
    pub(super) fn settle_swipe(&mut self, target: f32, cx: &mut Context<Self>) {
        self.swipe_anim += 1;
        let generation = self.swipe_anim;
        let from = self.swipe_offset;

        if (from - target).abs() < 0.5 {
            self.swipe_offset = target;
            if target <= 0.0 {
                self.swipe_row = None;
            }
            cx.notify();
            return;
        }

        cx.spawn(async move |this, cx| {
            // Snappier than the drawer: a row is a small surface and a long
            // slide reads as lag.
            let start = std::time::Instant::now();
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                let (eased, done) = Self::animation_progress(start, SWIPE_MS);
                let value = from + (target - from) * eased;
                let still_running = this
                    .update(cx, |this, cx| {
                        if this.swipe_anim != generation {
                            return false;
                        }
                        this.swipe_offset = if done { target } else { value };
                        if done && target <= 0.0 {
                            this.swipe_row = None;
                        }
                        cx.notify();
                        !done
                    })
                    .unwrap_or(false);
                if !still_running {
                    return;
                }
            }
        })
        .detach();
    }

    /// Trashes a note, or deletes it for good when the list is already Trash.
    pub(super) fn delete_row(&mut self, id: NoteId, cx: &mut Context<Self>) {
        let trashed = self.scope == Scope::Trash;

        self.swipe_anim += 1;
        self.swipe_dragging = false;
        self.swipe_offset = 0.0;
        self.swipe_row = None;

        let result = if trashed {
            self.store.purge(id)
        } else {
            self.store.trash(id)
        };

        match result {
            Ok(()) => {
                // A full pulse: this one moved a note, unlike a row tick.
                Self::haptic(gpui_mobile::packages::vibration::HapticFeedback::Medium);
                self.refresh(cx);
                self.notify(if trashed { "deleted" } else { "moved to trash" }, cx);
            }
            Err(err) => self.notify(&format!("cannot delete: {err}"), cx),
        }
    }

    /// Animates the drawer to `target` (0 closed, 1 open).
    pub(super) fn settle_drawer(&mut self, target: f32, cx: &mut Context<Self>) {
        self.drawer_anim += 1;
        let generation = self.drawer_anim;
        let from = self.drawer;

        if (from - target).abs() < 0.01 {
            self.drawer = target;
            cx.notify();
            return;
        }

        cx.spawn(async move |this, cx| {
            let start = std::time::Instant::now();
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                let (eased, done) = Self::animation_progress(start, DRAWER_MS);
                let value = from + (target - from) * eased;
                let still_running = this
                    .update(cx, |this, cx| {
                        if this.drawer_anim != generation {
                            return false;
                        }
                        this.drawer = if done { target } else { value };
                        cx.notify();
                        !done
                    })
                    .unwrap_or(false);
                if !still_running {
                    return;
                }
            }
        })
        .detach();
    }

    /// Closes the drawer without animating.
    pub(super) fn close_drawer(&mut self, cx: &mut Context<Self>) {
        self.drag_origin = 0.0;
        self.drag_travel = 0.0;
        self.dragging_drawer = false;
        // Animated, not immediate: snapping to 0 is what made a tap-outside
        // look like a jump cut instead of the panel sliding away.
        self.settle_drawer(0.0, cx);
    }
}
