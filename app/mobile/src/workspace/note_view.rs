use super::*;

impl Workspace {
    pub(super) fn render_note(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = self.open.as_ref() else {
            return div().into_any_element();
        };

        let status = open.note.status;
        let notebook = self
            .notebooks
            .iter()
            .find(|notebook| notebook.id == open.note.notebook)
            .map(|notebook| notebook.name.clone())
            .unwrap_or_else(|| open.note.notebook.to_string());
        let tags = open.note.tags.clone();
        // Cloned up front: the header below needs `&mut self` for its
        // listeners, which cannot overlap a borrow of the open note.
        let title_input = open.title.clone();
        let tag_input = open.tag_input.clone();
        let notebook_id = open.note.notebook.clone();
        let editing = self.mode == Mode::Edit;

        let content = if editing {
            div()
                .id("mobile-editor")
                .flex_1()
                .min_h_0()
                .px_4()
                .py_3()
                // The textarea scrolls itself (it owns the caret-following
                // scroll handle); wrapping it in a second scroller would fight
                // it. It also defaults to `h_auto()` in multi-line mode, which
                // shrank the editor to a few rows — `relative(1.)` is what
                // fills the pane.
                .child(
                    Textarea::new(&open.editor)
                        .appearance(false)
                        .bordered(false)
                        .h(relative(1.)),
                )
                .into_any_element()
        } else {
            div()
                .id("mobile-preview")
                .flex_1()
                .min_h_0()
                .px_5()
                .py_4()
                // Extra bottom room so the last line is not flush against the
                // edge when scrolled to the end, as on desktop.
                .pb_16()
                .overflow_y_scroll()
                // Cloned here, not above: in edit mode the body is never
                // needed, and copying a long note on every keystroke was pure
                // work on the typing path.
                .child(markdown(open.note.body.clone()).on_task_toggle({
                    let view = cx.entity();
                    move |event, window, cx| {
                        let range = event.marker_range();
                        let checked = event.checked();
                        view.update(cx, |this, cx| {
                            this.toggle_task_at(range, checked, window, cx);
                        });
                    }
                }))
                .into_any_element()
        };

        let switch = self.mode_switch(editing, cx);
        let status_menu = self.status_dropdown(status, cx);
        let notebook_menu = self.notebook_dropdown(notebook.clone(), notebook_id, cx);
        let theme = cx.theme();

        let mut meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .child(status_menu);

        for tag in &tags {
            let color = theme::tag_color(tag);
            let remove_tag = tag.clone();
            // The chip carries its own remove affordance, as on desktop: a
            // long press was invisible, and a chip that deletes on tap would
            // drop a tag by accident.
            meta = meta.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_2()
                    .pr_1()
                    .py_0p5()
                    .rounded_full()
                    .bg(color.opacity(0.12))
                    .text_color(color)
                    .text_xs()
                    .child(tag.clone())
                    .child(
                        div()
                            .id(SharedString::from(format!("tag-remove-{tag}")))
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(18.))
                            .h(px(18.))
                            .rounded_full()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.remove_tag(&remove_tag, cx);
                            }))
                            .child(Icon::new(IconName::X).size_3()),
                    ),
            );
        }

        meta = meta.child(if self.tag_editing {
            // A visible confirm button, not just the keyboard's Enter: on
            // Android the IME's action key does not arrive as `PressEnter`, so
            // a tag could be typed and never committed.
            div()
                .flex()
                .items_center()
                .gap_1()
                .px_1()
                .py_0p5()
                .rounded_full()
                .border_1()
                .border_color(theme.border)
                .child(
                    div()
                        .w(px(120.))
                        .child(Input::new(&tag_input).small().appearance(false)),
                )
                .child(
                    div()
                        .id("commit-tag")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(22.))
                        .h(px(22.))
                        .rounded_full()
                        .text_color(theme.foreground)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.commit_tag(window, cx);
                        }))
                        .child(Icon::new(IconName::Check).size_3()),
                )
                .child(
                    div()
                        .id("close-tag")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(22.))
                        .h(px(22.))
                        .rounded_full()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.tag_editing = false;
                            cx.notify();
                        }))
                        .child(
                            Icon::new(IconName::X)
                                .size_3()
                                .text_color(theme.muted_foreground),
                        ),
                )
                .into_any_element()
        } else {
            // Same height and rounding as a tag chip, so the row reads as one
            // set of pills rather than a button next to them.
            div()
                .id("add-tag")
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_0p5()
                .rounded_full()
                .border_1()
                .border_color(theme.border)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(Icon::new(IconName::Plus).size_3())
                .child("Add tag")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.toggle_tag_editor(window, cx);
                }))
                .into_any_element()
        });

        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_4()
                    .pt_1()
                    .pb_3()
                    .border_b_1()
                    .border_color(theme.border)
                    // The desktop header reads top-down: where the note lives,
                    // its title, then its state. Same order here, minus the
                    // room a phone does not have.
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("back")
                                    .ghost()
                                    .icon(IconName::ArrowLeft)
                                    .accessibility_label("Back")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.close_note(cx)
                                    })),
                            )
                            .child(div().flex_1().min_w_0().child(notebook_menu))
                            .child(switch)
                            .child(
                                Button::new("trash")
                                    .ghost()
                                    .icon(IconName::Trash)
                                    .text_color(theme.danger)
                                    .accessibility_label("Move to trash")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.trash_open(cx)
                                    })),
                            ),
                    )
                    // Always editable, as on desktop: the large type is what
                    // makes a note read as a note rather than a form. A
                    // textarea rather than an input so a long title wraps
                    // instead of scrolling sideways on a phone.
                    .child(meta)
                    .child(
                        div()
                            .id("title-field")
                            // Full width and allowed to shrink: a field measured
                            // at its content width never wraps, which is what
                            // made a long title scroll sideways.
                            .w_full()
                            .min_w_0()
                            // Enter is the "start writing" key here, not a line
                            // break: the title is one line in the frontmatter.
                            .capture_key_down({
                                let view = cx.entity();
                                move |event: &KeyDownEvent, window, cx| {
                                    if event.keystroke.key != "enter" || event.is_held {
                                        return;
                                    }
                                    cx.stop_propagation();
                                    window.prevent_default();
                                    view.update(cx, |this, cx| {
                                        if let Some(open) = this.open.as_ref() {
                                            open.editor.focus_handle(cx).focus(window, cx);
                                        }
                                    });
                                }
                            })
                            .child(
                                Textarea::new(&title_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full()
                                    .min_w_0(),
                            ),
                    ),
            )
            .child(content);

        if let Some((message, _)) = self.toast.clone() {
            root = root.child(
                div().flex_none().px_4().pb_4().child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(theme.secondary)
                        .text_sm()
                        .text_color(theme.foreground)
                        .child(message),
                ),
            );
        }

        root.into_any_element()
    }

    /// The notebook breadcrumb, now a menu: tapping it moves the note to
    /// another notebook, the same affordance the desktop header has.
    fn notebook_dropdown(
        &mut self,
        current_name: String,
        current: note_core::NotebookId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.entity();
        let muted = cx.theme().muted_foreground;
        let options: Vec<(note_core::NotebookId, String)> = self
            .notebooks
            .iter()
            .map(|notebook| (notebook.id.clone(), notebook.name.clone()))
            .collect();

        Button::new("notebook-menu")
            .ghost()
            .xsmall()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(muted)
                    .child(Icon::new(IconName::Folder).size_3p5().text_color(muted))
                    .child(div().min_w_0().truncate().child(current_name)),
            )
            .child(Icon::new(IconName::ChevronDown).size_3().text_color(muted))
            .dropdown_menu(move |menu, _window, _cx| {
                options.iter().fold(menu, |menu, (id, name)| {
                    let id = id.clone();
                    let selected = id == current;
                    let view = view.clone();
                    menu.item(
                        PopupMenuItem::new(name.clone())
                            .icon(IconName::Folder)
                            .checked(selected)
                            .on_click(move |_, window, cx| {
                                let id = id.clone();
                                let view = view.clone();
                                window.defer(cx, move |_window, cx| {
                                    view.update(cx, |this, cx| {
                                        this.move_to_notebook(id.clone(), cx);
                                    });
                                });
                            }),
                    )
                })
            })
            .into_any_element()
    }

    /// The status trigger: the same chip the desktop header shows, opening a
    /// menu instead of cycling through the four states on every tap.
    fn status_dropdown(&mut self, current: NoteStatus, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.entity();
        let muted = cx.theme().muted_foreground;

        Button::new("status-menu")
            .ghost()
            .xsmall()
            .child(status_chip_label(current))
            .child(Icon::new(IconName::ChevronDown).size_3().text_color(muted))
            .dropdown_menu(move |menu, _window, _cx| {
                // Each option is the same chip the trigger shows, with the
                // current one filled in a little stronger and checked.
                NoteStatus::ALL.into_iter().fold(menu, |menu, option| {
                    let selected = option == current;
                    let view = view.clone();
                    menu.item(
                        PopupMenuItem::element(move |_, _| status_chip_label(option))
                            .checked(selected)
                            .on_click(move |_, window, cx| {
                                // The menu tears down after this handler; defer
                                // the change so it lands afterwards.
                                let view = view.clone();
                                window.defer(cx, move |_window, cx| {
                                    view.update(cx, |this, cx| this.set_status(option, cx));
                                });
                            }),
                    )
                })
            })
            .into_any_element()
    }

    /// Edit / Preview switch, shaped like the desktop segmented control.
    ///
    /// Split is deliberately absent: a phone has one column, so the two modes
    /// are alternatives rather than panes.
    fn mode_switch(&mut self, editing: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;

        let segment = |label: &'static str, id: &'static str, active: bool| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded_full()
                .text_xs()
                .when(active, |segment| {
                    segment
                        .bg(theme.background)
                        .text_color(theme.foreground)
                        .font_weight(FontWeight::MEDIUM)
                })
                .when(!active, |segment| {
                    segment
                        .text_color(muted)
                        .hover(move |style| style.text_color(theme.foreground))
                })
                .child(label)
        };

        div()
            .flex()
            .items_center()
            .p_0p5()
            .rounded_full()
            .bg(theme.secondary)
            .child(segment("Edit", "mode-edit", editing).on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| {
                    if this.mode == Mode::Edit {
                        return;
                    }
                    this.mode = Mode::Edit;
                    // A phone has no cursor to place: entering edit must
                    // raise the keyboard, or the mode looks broken until
                    // the user taps the empty editor area.
                    if let Some(open) = this.open.as_ref() {
                        open.editor.focus_handle(cx).focus(window, cx);
                    }
                    cx.notify();
                },
            )))
            .child(
                segment("Preview", "mode-preview", !editing).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        if this.mode == Mode::Preview {
                            return;
                        }
                        this.mode = Mode::Preview;
                        // The textarea held focus; hand it back to the shell so
                        // the keyboard retracts instead of squeezing the
                        // preview.
                        this.refocus = true;
                        cx.notify();
                    },
                )),
            )
            .into_any_element()
    }
}

/// The status chip: coloured dot plus label, the same vocabulary the desktop
/// header and the note list use.
fn status_chip_label(status: NoteStatus) -> AnyElement {
    let color = theme::status_color(status);
    div()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(color.opacity(0.12))
        .text_color(color)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(color))
        .child(status.label())
        .into_any_element()
}
