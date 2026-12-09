use super::*;

impl Workspace {
    /// Brings every selected trashed note back.
    pub(super) fn restore_selected(&mut self, cx: &mut Context<Self>) {
        let ids = self.selection.clone();
        let mut failures = 0;
        for id in &ids {
            if self.store.restore(*id).is_err() {
                failures += 1;
            }
        }

        self.selecting = false;
        self.selection.clear();
        self.long_press_consumed = false;
        self.refresh(cx);
        self.report_bulk(ids.len(), failures, "restored", cx);
    }

    /// Deletes every selected trashed note for good.
    pub(super) fn purge_selected(&mut self, cx: &mut Context<Self>) {
        let ids = self.selection.clone();
        let mut failures = 0;
        for id in &ids {
            if self.store.purge(*id).is_err() {
                failures += 1;
            }
        }

        self.selecting = false;
        self.selection.clear();
        self.long_press_consumed = false;
        self.refresh(cx);
        self.report_bulk(ids.len(), failures, "deleted", cx);
    }

    /// One toast for a bulk action, naming the count it moved.
    pub(super) fn report_bulk(
        &mut self,
        total: usize,
        failures: usize,
        verb: &str,
        cx: &mut Context<Self>,
    ) {
        if failures > 0 {
            self.notify(&format!("{failures} of {total} could not be {verb}"), cx);
        } else {
            self.notify(&format!("{total} {verb}"), cx);
        }
    }

    /// Moves every selected note to the trash.
    pub(super) fn trash_selected(&mut self, cx: &mut Context<Self>) {
        let ids = self.selection.clone();
        let mut failures = 0;
        for id in &ids {
            if self.store.trash(*id).is_err() {
                failures += 1;
            }
        }

        self.selecting = false;
        self.selection.clear();
        self.long_press_consumed = false;
        self.refresh(cx);

        self.report_bulk(ids.len(), failures, "moved to trash", cx);
    }

    /// Toggles a row while in selection mode.
    pub(super) fn toggle_selection(&mut self, id: NoteId, cx: &mut Context<Self>) {
        if let Some(position) = self.selection.iter().position(|other| *other == id) {
            self.selection.remove(position);
        } else {
            self.selection.push(id);
        }
        if self.selection.is_empty() {
            self.selecting = false;
            self.long_press_consumed = false;
        }
        Self::haptic(gpui_mobile::packages::vibration::HapticFeedback::Selection);
        cx.notify();
    }

    pub(super) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        self.selection.clear();
        self.long_press_consumed = false;
        cx.notify();
    }

    /// Picks every row the list is currently showing.
    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection = self.summaries.iter().map(|summary| summary.id).collect();
        self.selecting = true;
        Self::haptic(gpui_mobile::packages::vibration::HapticFeedback::Selection);
        cx.notify();
    }

    /// Turns a held touch into a selection.
    ///
    /// The platform recognises the hold and reports where it happened; rows
    /// record their bounds while painting, so the position can be mapped back
    /// to a note. `on_mouse_down` cannot be used for this: for touch, GPUI only
    /// synthesises it when the tap completes, which is already too late.
    pub(super) fn on_long_press(&mut self, event: &LongPressEvent, cx: &mut Context<Self>) {
        use gpui::TouchPhase;

        if self.screen != Screen::List || self.selecting || event.phase != TouchPhase::Started {
            return;
        }

        let Some(id) = self.row_at(event.position) else {
            return;
        };

        self.selecting = true;
        self.selection = vec![id];
        // The release still produces a click; it must not toggle a second row
        // or open the note the hold just picked.
        self.long_press_consumed = true;
        // A heavier pulse than the per-row tick, so entering selection is felt
        // as a different event from adding to it.
        Self::haptic(gpui_mobile::packages::vibration::HapticFeedback::Heavy);
        cx.notify();
    }
}
