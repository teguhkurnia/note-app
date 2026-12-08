//! Middle column: the filterable, virtualized list of note rows.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, button::ButtonVariants as _, h_flex, v_flex,
    v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use note_core::{NoteStatus, NoteSummary};

use crate::state::{SidebarSelection, Workspace};
use crate::theme::{AppColors as _, status_color};

const ROW_HEIGHT: f32 = 84.0;
const HEADER_HEIGHT: f32 = 52.0;

/// Renders the note list column for the current filter.
pub fn render(
    workspace: &Workspace,
    _window: &mut Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let theme = cx.theme();
    let rows = crate::state::store(cx)
        .summaries(&workspace.filter())
        .unwrap_or_default();
    let title = workspace
        .selection
        .title(notebook_name_for(workspace, cx).as_deref());
    let total = rows.len();
    let selected = workspace.open.as_ref().map(|o| o.read(cx).note.id);
    let view = cx.entity();
    let empty = rows.is_empty();

    let item_sizes = Rc::new(
        rows.iter()
            .map(|_| size(px(0.), px(ROW_HEIGHT)))
            .collect::<Vec<_>>(),
    );
    let rows_for_list = rows;

    // No right border: the resizable group paints the 1px hairline on the seam.
    v_flex()
        .size_full()
        .bg(theme.panel_bg())
        .child(
            h_flex()
                .h(px(HEADER_HEIGHT))
                .px_3()
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(theme.line())
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text())
                        .child(title),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted())
                        .child(total.to_string()),
                )
                .child(
                    gpui_kit::component::button::Button::new("new-note")
                        .ghost()
                        .small()
                        .icon(IconName::Pencil)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.create_note(window, cx);
                        })),
                ),
        )
        .child(
            h_flex()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.line())
                .gap_2()
                .items_center()
                .child(
                    gpui_kit::component::input::Input::new(&workspace.filter_input)
                        .prefix(Icon::new(IconName::Search).small()),
                ),
        )
        .child(div().flex_1().min_h_0().child(v_virtual_list(
            view,
            "note-list",
            item_sizes,
            move |_this: &mut Workspace, range, _window, cx| {
                range
                    .filter_map(|ix| {
                        let row = rows_for_list.get(ix)?;
                        Some(render_row(row, selected == Some(row.id), cx).into_any_element())
                    })
                    .collect::<Vec<_>>()
            },
        )))
        .when(empty, |this| {
            this.child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .child(
                        Icon::new(IconName::StickyNote)
                            .size_8()
                            .text_color(theme.text_muted().opacity(0.5)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.text_muted())
                            .child("No notes here yet"),
                    ),
            )
        })
}

fn notebook_name_for(workspace: &Workspace, cx: &App) -> Option<String> {
    match &workspace.selection {
        SidebarSelection::Notebook(id) => Some(crate::state::notebook_name(cx, id)),
        _ => None,
    }
}

/// Builds one note row: title, then time + task progress + tags + excerpt.
fn render_row(row: &NoteSummary, selected: bool, cx: &mut Context<Workspace>) -> impl IntoElement {
    let theme = cx.theme();
    let active_bg = theme.list_active;
    let hover_bg = theme.list_hover;
    let id = row.id;
    let status = row.status;
    let progress = row.progress;
    let tags = row.tags.clone();
    let updated = row.updated.humanize();
    let title = row.title.clone();
    let excerpt = row.excerpt.clone();

    v_flex()
        .id(SharedString::from(format!("row-{id}")))
        // Without an explicit full width the row shrinks to its content, so the
        // selected/hover background stops short of the panel edge.
        .w_full()
        .h(px(ROW_HEIGHT))
        .px_3()
        .py_2()
        .gap_1()
        .overflow_hidden()
        .border_b_1()
        .border_color(theme.line().opacity(0.5))
        .cursor_pointer()
        .when(selected, |this| this.bg(active_bg))
        .when(!selected, |this| this.hover(move |s| s.bg(hover_bg)))
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .child(
                    Icon::new(status_icon(status))
                        .size_3p5()
                        .text_color(status_color(status)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .line_clamp(2)
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text())
                        .child(title),
                ),
        )
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .text_xs()
                .text_color(theme.text_muted())
                .child(div().child(updated))
                .when(progress.total > 0, |this| {
                    this.child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(Icon::new(IconName::ListChecks).size_3())
                            .child(progress.label()),
                    )
                })
                .children(tags.into_iter().take(3).map(|tag| {
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .size_1p5()
                                .rounded_full()
                                .bg(crate::theme::tag_color(&tag)),
                        )
                        .child(div().child(tag))
                })),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted().opacity(0.85))
                .truncate()
                .child(excerpt),
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_note(id, window, cx);
        }))
}

fn status_icon(status: NoteStatus) -> IconName {
    match status {
        NoteStatus::Active => IconName::FileText,
        NoteStatus::OnHold => IconName::Clock,
        NoteStatus::Completed => IconName::CircleCheck,
        NoteStatus::Dropped => IconName::CircleX,
    }
}
