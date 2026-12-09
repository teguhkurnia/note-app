use super::*;

impl Workspace {
    pub(super) fn render_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // Read the colors once, before the builders below borrow `cx` mutably.
        let colors = cx.theme();
        let background = colors.background;
        let muted = colors.muted_foreground;
        let foreground = colors.foreground;
        let trashed = self.scope == Scope::Trash;
        let has_more = self.has_more;

        // Rebuilt every render: the rows are what is on screen right now.
        self.row_hits.borrow_mut().clear();

        // Taken out while the rows are built, because `render_row` needs
        // `&mut self` and the cache lives there; it is put back below. Without
        // this the rows had to be cloned on every frame.
        let rows_data = std::mem::take(&mut self.rows);

        // Rows are grouped by age so a long list reads as a timeline.
        let now_unix = shared::Timestamp::now().unix();
        let mut rows = Vec::new();
        let mut current_bucket: Option<&'static str> = None;
        for (index, row) in rows_data.iter().enumerate() {
            let bucket = Self::age_bucket(row.updated, now_unix);
            if current_bucket != Some(bucket) {
                rows.push(Self::group_header(bucket, cx));
                current_bucket = Some(bucket);
            }
            rows.push(self.render_row(index, row, trashed, cx));
        }

        let empty = rows_data.is_empty();
        self.rows = rows_data;

        let body = if empty {
            div()
                .id("note-list-scope")
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .p_6()
                        .text_center()
                        .text_color(muted)
                        .child(match self.scope {
                            Scope::Trash => "Trash is empty",
                            Scope::Templates => "No templates yet",
                            _ => "No notes yet",
                        }),
                )
        } else {
            div()
                .id("note-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                // A horizontal pan belongs to the row under the finger. Without
                // this the list also consumed the gesture's y component and
                // scrolled while a row was being swiped open.
                .restrict_scroll_to_axis()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        // Room for the floating button so it never hides a row.
                        .pb(px(96.))
                        .children(rows)
                        .when(has_more, |column| {
                            column.child(
                                div().p_4().flex().justify_center().child(
                                    Button::new("load-more")
                                        .ghost()
                                        .label("Load more")
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.load_more(cx)
                                        })),
                                ),
                            )
                        }),
                )
        };

        let shown = self.summaries.len();
        let subtitle = if self.scope == Scope::All {
            format!("{shown} notes · {} active", self.counts.active)
        } else {
            format!("{shown} shown")
        };

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .child(
                // The header and the selection bar share one slot with the
                // same height, so switching between them neither lays a white
                // block over the rows nor moves the list under the finger.
                div()
                    .w_full()
                    .h(px(HEADER_HEIGHT))
                    .flex()
                    .flex_col()
                    .when(!self.selecting, |header| {
                        header
                            .child(
                                // The button and the spacer have the same width,
                                // so the title sits in the middle of the screen.
                                div()
                                    .flex_none()
                                    .h(px(HEADER_ROW))
                                    .flex()
                                    .items_center()
                                    .px_4()
                                    .child(
                                        div().w(px(48.)).flex().justify_start().child(
                                            Button::new("open-sidebar")
                                                .ghost()
                                                .icon(IconName::PanelLeft)
                                                .accessibility_label("Open sidebar")
                                                .on_click(cx.listener(
                                                    |this, _: &ClickEvent, _, cx| {
                                                        this.settle_drawer(1.0, cx)
                                                    },
                                                )),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_center()
                                            .text_xl()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(foreground)
                                            .child(self.scope_title()),
                                    )
                                    .child(div().w(px(48.))),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .h(px(HEADER_COUNT))
                                    .px_4()
                                    .text_center()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(subtitle),
                            )
                            .child(
                                // A filled pill: it reads as a field at a glance
                                // and sits between the title and the list.
                                div().flex_none().h(px(HEADER_SEARCH)).px_4().pb_3().child(
                                    div()
                                        .w_full()
                                        .h(px(38.))
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .px_3()
                                        .rounded_full()
                                        .bg(cx.theme().secondary)
                                        .child(
                                            Icon::new(IconName::Search)
                                                .size_4()
                                                .flex_none()
                                                .text_color(muted),
                                        )
                                        .child(div().flex_1().min_w_0().child(
                                            Input::new(&self.search).appearance(false).small(),
                                        )),
                                ),
                            )
                    })
                    .when(self.selecting, |header| {
                        let all_picked = !self.summaries.is_empty()
                            && self.selection.len() == self.summaries.len();
                        header.child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_1()
                                .pl_1()
                                .pr_2()
                                .pt_2()
                                .child(
                                    Button::new("cancel-selection")
                                        .ghost()
                                        .icon(IconName::X)
                                        .accessibility_label("Cancel selection")
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.clear_selection(cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(foreground)
                                                .child(format!(
                                                    "{} selected",
                                                    self.selection.len()
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(muted)
                                                .child("Tap a note to add or remove"),
                                        ),
                                )
                                .child(
                                    Button::new("select-all")
                                        .ghost()
                                        .icon(IconName::CheckCheck)
                                        .accessibility_label("Select all")
                                        .disabled(all_picked)
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.select_all(cx)
                                        })),
                                )
                                .when(trashed, |bar| {
                                    bar.child(
                                        Button::new("restore-selected")
                                            .ghost()
                                            .icon(IconName::Undo2)
                                            .accessibility_label("Restore selected notes")
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.restore_selected(cx)
                                                },
                                            )),
                                    )
                                    .child(
                                        Button::new("purge-selected")
                                            .ghost()
                                            .icon(IconName::Trash)
                                            .text_color(cx.theme().danger)
                                            .accessibility_label(
                                                "Delete selected notes permanently",
                                            )
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.purge_selected(cx)
                                                },
                                            )),
                                    )
                                })
                                .when(!trashed, |bar| {
                                    bar.child(
                                        Button::new("trash-selected")
                                            .ghost()
                                            .icon(IconName::Trash)
                                            .text_color(cx.theme().danger)
                                            .accessibility_label("Move selected notes to trash")
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.trash_selected(cx)
                                                },
                                            )),
                                    )
                                }),
                        )
                    }),
            )
            .child(body)
            // New note floats over the list, and `occlude` is what keeps it
            // from being a hole: without it the press goes through the button
            // and hits the row behind it. Hidden while picking.
            .when(!self.selecting, |root| {
                root.child(
                    div()
                        // `id` + `occlude`: a bare div has no hitbox of its own,
                        // so without the id the press fell through to the row
                        // painted underneath the button.
                        .id("new-note-fab")
                        .absolute()
                        .right(px(20.))
                        .bottom(px(24.))
                        // Sized explicitly: an absolute box with no size lays
                        // out to zero, and the button would paint outside its
                        // own hitbox — so every press landed on the row behind.
                        .w(px(56.))
                        .h(px(56.))
                        .occlude()
                        .child(
                            Button::new("new-note")
                                .primary()
                                .rounded_full()
                                .icon(IconName::Pencil)
                                .w(px(56.))
                                .h(px(56.))
                                .accessibility_label("New note")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.create_note(window, cx)
                                })),
                        ),
                )
            })
            .into_any_element()
    }

    /// Builds one row.
    ///
    /// Reads as a card rather than a line: the title carries the weight, the
    /// excerpt is a quiet second line, and the meta line (tags, tasks) sits
    /// below them. The separator is inset so rows do not butt against the pane
    /// edge.
    pub(super) fn render_row(
        &mut self,
        index: usize,
        row: &RowData,
        trashed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let id = row.id;
        let status = row.status;
        let has_progress = row.progress.is_some();
        let title = row.title.clone();
        let excerpt = row.excerpt.clone();
        let updated = row.updated_label.clone();

        let mut meta = div().mt_2().flex().items_center().gap_1p5().flex_wrap();
        for tag in &row.tags {
            let color = theme::tag_color(tag);
            meta = meta.child(
                div()
                    .px_2()
                    .rounded_full()
                    .bg(color.opacity(0.12))
                    .text_color(color)
                    .text_xs()
                    .child(tag.clone()),
            );
        }
        if let Some(progress) = &row.progress {
            meta = meta.child(
                div()
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .gap_1()
                    .bg(theme.secondary)
                    .text_color(theme.muted_foreground)
                    .text_xs()
                    .child(Icon::new(IconName::ListChecks).size_3())
                    .child(progress.clone()),
            );
        }

        let picked = self.selecting && self.selection.contains(&id);
        let swiped = if self.swipe_row == Some(id) {
            self.swipe_offset
        } else {
            0.0
        };

        // Slides in over the row's right edge rather than sitting behind a
        // shifted body: shifting the body pushed the title off the screen,
        // which made the row unreadable while the action was open.
        let delete_action = div()
            .id(("row-delete", index))
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(swiped - ROW_SWIPE_WIDTH))
            .w(px(ROW_SWIPE_WIDTH))
            // Opaque hitbox: without it the row body under the panel still
            // received the press and opened the note instead of deleting it.
            .occlude()
            .bg(theme.danger)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .child(
                Icon::new(IconName::Trash)
                    .size_4()
                    .text_color(theme.danger_foreground),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.danger_foreground)
                    .child(if trashed { "Delete" } else { "Trash" }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.delete_row(id, cx);
            }));

        div()
            .id(("row", index))
            .relative()
            .w_full()
            .overflow_hidden()
            .child(
                div()
                    .id(("row-body", index))
                    .w_full()
                    .px_4()
                    .py_3()
                    .when(picked, |row| row.bg(theme.list_hover))
                    .when(!picked, |row| {
                        row.hover(move |style| style.bg(theme.list_hover))
                    })
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_2p5()
                            .child(
                                // Status as a glyph, coloured per state: the same
                                // vocabulary the sidebar and the desktop list use.
                                Icon::new(Self::status_icon(status))
                                    .size_4()
                                    .flex_none()
                                    .text_color(theme::status_color(status)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .flex()
                                            .items_baseline()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.foreground)
                                                    .child(title),
                                            )
                                            .when(picked, |line| {
                                                line.child(
                                                    Icon::new(IconName::CircleCheck)
                                                        .size_4()
                                                        .flex_none()
                                                        .text_color(theme.primary),
                                                )
                                            })
                                            .when(!picked, |line| {
                                                line.child(
                                                    div()
                                                        .flex_none()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child(updated),
                                                )
                                            }),
                                    )
                                    .when(!excerpt.is_empty(), |column| {
                                        column.child(
                                            div()
                                                .mt_1()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .truncate()
                                                .child(excerpt),
                                        )
                                    })
                                    .when(!row.tags.is_empty() || has_progress, |column| {
                                        column.child(meta)
                                    }),
                            ),
                    )
                    // The tap target is the body, not the row: otherwise a press
                    // on the revealed action would also open the note.
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        // A hold that already picked the row must not also act on it.
                        if std::mem::take(&mut this.long_press_consumed) {
                            return;
                        }
                        // A tap first retracts an open swipe; it does not also act
                        // on the row that was under it.
                        if this.swipe_row.take().is_some() {
                            this.swipe_dragging = false;
                            this.swipe_anim += 1;
                            this.settle_swipe(0.0, cx);
                            return;
                        }
                        if this.selecting || trashed {
                            if !this.selecting {
                                this.selecting = true;
                            }
                            this.toggle_selection(id, cx);
                            return;
                        }
                        this.open_note(id, window, cx);
                    })),
            )
            // Last, so it paints over the body instead of under it: drawn
            // first, the timestamp showed through the red panel.
            .when(swiped > 0.0, |row| row.child(delete_action))
            .child(
                // Records where this row ended up, so a long press can be
                // mapped back to a note without geometry of its own.
                canvas(|bounds, _, _| bounds, {
                    let hits = self.row_hits.clone();
                    move |bounds, _, _, _| hits.borrow_mut().push((index, bounds))
                })
                // Anchored to the row's own box: an absolutely positioned child
                // with no insets is laid out after its siblings, which recorded
                // the *next* row's bounds and made a press select the row above.
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0(),
            )
            .child(
                // Inset hairline: the row owns its divider so two adjacent rows
                // never produce a doubled line.
                div()
                    .absolute()
                    .bottom_0()
                    .left(px(16.))
                    .right(px(16.))
                    .h(px(1.))
                    .bg(theme.border),
            )
            // One selection model for every scope. A trashed note cannot be
            // opened, so a plain tap picks it instead of doing nothing.
            .into_any_element()
    }
}
