//! Right column: the note header, formatting toolbar, and the source/preview
//! panes driven by [`EditorMode`].

use gpui_kit::assets::IconName;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputHitArea, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    resizable::{h_resizable, resizable_panel},
    text::markdown,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use note_core::NoteStatus;

use crate::prefs::{LANGUAGE_LIST_MAX_H, LANGUAGE_ROW_H};
use crate::state::{EditorMode, OpenNote, Workspace};
use crate::suggestion::SuggestionSpec;
use crate::theme::{AppColors as _, status_color};

/// Renders the whole editor column.
pub fn render(
    workspace: &mut Workspace,
    _window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let Some(open) = workspace.open.clone() else {
        return empty_state(cx);
    };

    let theme = cx.theme();
    let note = open.read(cx).note.clone();
    let mode = workspace.mode;
    let tag_open = workspace.tag_editor_visible;
    let trashed = workspace.open_is_trashed(cx);
    // Cloned here, before `cx` is borrowed for the tree: reading the workspace
    // entity during its own render would panic.
    let preview_scroll = workspace.preview_scroll.clone();

    v_flex()
        .size_full()
        .bg(theme.panel_bg())
        .child(header(
            &workspace.title_input,
            &workspace.tag_input,
            &note,
            tag_open,
            trashed,
            mode,
            cx,
        ))
        // The body owns all the remaining height: the formatting bar follows the
        // selection instead of sitting at the bottom, so nothing needs to be
        // reserved for it.
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .size_full()
                        .child(render_body(&open, mode, &preview_scroll, cx)),
                ),
        )
        .into_any_element()
}

fn empty_state(cx: &App) -> AnyElement {
    let theme = cx.theme();
    v_flex()
        .size_full()
        .bg(theme.panel_bg())
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            Icon::new(IconName::StickyNote)
                .size_10()
                .text_color(theme.text_muted().opacity(0.4)),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.text_muted())
                .child("Select a note, or create one with the pencil button"),
        )
        .into_any_element()
}

/// Title input, notebook breadcrumb, status pills, tags, and destructive action.
fn header(
    title_input: &Entity<InputState>,
    tag_input: &Entity<InputState>,
    note: &note_core::Note,
    tag_open: bool,
    trashed: bool,
    mode: EditorMode,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let theme = cx.theme();
    let line = theme.line();
    let muted_fg = theme.text_muted();
    let notebook = crate::state::notebook_name(cx, &note.notebook);
    let status = note.status;
    let tags = note.tags.clone();

    v_flex()
        .px_4()
        .pt_3()
        .gap_2()
        .border_b_1()
        .border_color(line)
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .text_sm()
                .child(notebook_dropdown(
                    notebook,
                    note.notebook.clone(),
                    muted_fg,
                    cx,
                ))
                .child(
                    Icon::new(IconName::ChevronRight)
                        .size_3()
                        .text_color(muted_fg),
                )
                .child(div().flex_1())
                // The view switch lives here, so the floating bar only holds
                // formatting actions.
                .child(mode_switch(mode, cx))
                .when(trashed, |this| {
                    this.child(
                        Button::new("restore-note")
                            .ghost()
                            .xsmall()
                            .label("Restore")
                            .icon(IconName::ArchiveRestore)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.restore_open(window, cx);
                            })),
                    )
                    .child(
                        Button::new("purge-note")
                            .ghost()
                            .xsmall()
                            .label("Delete Forever")
                            .text_color(cx.theme().danger)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.purge_open(window, cx);
                            })),
                    )
                })
                .when(!trashed, |this| {
                    this.child(
                        Button::new("delete-note")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Trash)
                            .tooltip("Move to trash")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.delete_open(window, cx);
                            })),
                    )
                }),
        )
        .child(
            // Status lives in a dropdown: one compact trigger instead of a row
            // of pills, and the menu is the single place statuses are chosen.
            h_flex()
                .gap_1()
                .items_center()
                .child(status_dropdown(status, cx)),
        )
        .child(Input::new(title_input).appearance(false).text_lg())
        .child(
            // Tags and the add-tag affordance share one row so the button sits
            // flush with the chips instead of living up in the breadcrumb.
            h_flex()
                .gap_1()
                .pb_2()
                .flex_wrap()
                .items_center()
                .children(
                    tags.into_iter()
                        .map(|tag| tag_chip(tag, cx))
                        .collect::<Vec<_>>(),
                )
                .when(tag_open, |this| {
                    this.child(
                        div()
                            .w(px(160.))
                            .child(Input::new(tag_input).small().appearance(false)),
                    )
                })
                .when(!tag_open, |this| this.child(add_tag_chip(cx))),
        )
}

/// The add-tag chip: same height, padding and rounding as a tag chip, so the
/// row reads as one set of pills.
///
/// Built as a plain interactive element rather than a `Button`: a Button pins
/// its own height, which clips the chip's top and bottom border.
fn add_tag_chip(cx: &mut Context<Workspace>) -> AnyElement {
    let theme = cx.theme();
    let muted_fg = theme.text_muted();
    let line = theme.line();
    let hover_bg = theme.list_hover;
    let radius_full = px(9999.);

    h_flex()
        .id("add-tag")
        .gap_1()
        .items_center()
        .px_2()
        .py_0p5()
        .rounded(radius_full)
        .border_1()
        .border_color(line)
        .text_color(muted_fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(Icon::new(IconName::Plus).size_3())
        .child(div().text_xs().child("Add Tags"))
        .on_click(cx.listener(|this, _, window, cx| {
            this.toggle_tag_editor(cx);
            // Move the caret into the tag field so the user can type at once.
            let tag_input = this.tag_input.clone();
            window.defer(cx, move |window, cx| {
                tag_input.update(cx, |input, cx| input.focus(window, cx));
            });
        }))
        .into_any_element()
}

/// The notebook breadcrumb: a menu that moves the note to another notebook.
fn notebook_dropdown(
    current_name: String,
    current_id: note_core::NotebookId,
    muted_fg: Hsla,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let view = cx.entity();
    let options: Vec<(note_core::NotebookId, String)> = crate::state::notebooks(cx)
        .iter()
        .map(|nb| (nb.id.clone(), nb.name.clone()))
        .collect();

    let trigger = Button::new("notebook-menu").ghost().xsmall().child(
        h_flex()
            .gap_1()
            .items_center()
            .text_color(muted_fg)
            .child(Icon::new(IconName::Folder).size_3p5())
            .child(current_name)
            .child(Icon::new(IconName::ChevronDown).size_3()),
    );

    trigger
        .dropdown_menu(move |menu, _window, _cx| {
            options.iter().fold(menu, |menu, (id, name)| {
                let id = id.clone();
                let selected = id == current_id;
                let view = view.clone();
                menu.item(
                    PopupMenuItem::new(name.clone())
                        .icon(IconName::Folder)
                        .checked(selected)
                        .on_click(move |_, window, cx| {
                            let id = id.clone();
                            let view = view.clone();
                            window.defer(cx, move |_window, cx| {
                                view.update(cx, |this, cx| this.move_note_to(id.clone(), cx));
                            });
                        }),
                )
            })
        })
        .into_any_element()
}

/// The active status shown as a chip that opens a menu of all statuses.
fn status_dropdown(current: NoteStatus, cx: &mut Context<Workspace>) -> AnyElement {
    let color = status_color(current);
    let muted_fg = cx.theme().text_muted();
    let view = cx.entity();

    let trigger = Button::new("status-menu")
        .ghost()
        .xsmall()
        .child(status_chip_label(current, color, false))
        .child(
            Icon::new(IconName::ChevronDown)
                .size_3()
                .text_color(muted_fg),
        );

    trigger
        .dropdown_menu(move |menu, _window, _cx| {
            // Each option renders as the same chip the trigger uses, with a
            // check on the one that is currently set.
            NoteStatus::ALL.into_iter().fold(menu, |menu, option| {
                let option_color = status_color(option);
                let selected = option == current;
                let view = view.clone();
                menu.item(
                    PopupMenuItem::element(move |_, _| {
                        status_chip_label(option, option_color, selected)
                    })
                    .on_click(move |_, window, cx| {
                        // The menu dismisses after this handler; defer the state
                        // change so it lands after the popup teardown.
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

/// The chip visual shared by the trigger and each menu option.
fn status_chip_label(status: NoteStatus, color: Hsla, selected: bool) -> AnyElement {
    let check = selected.then(|| Icon::new(IconName::Check).size_3().text_color(color));

    h_flex()
        .gap_1()
        .items_center()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(color.opacity(if selected { 0.18 } else { 0.12 }))
        .child(div().size_1p5().rounded_full().bg(color))
        .child(
            div()
                .text_xs()
                .text_color(color)
                .child(status.label().to_string()),
        )
        .children(check)
        .into_any_element()
}

/// A tag chip whose delete affordance removes the tag.
fn tag_chip(tag: String, cx: &mut Context<Workspace>) -> AnyElement {
    let color = crate::theme::tag_color(&tag);
    let owned = tag.clone();

    h_flex()
        .id(SharedString::from(format!("tag-{tag}")))
        .gap_1()
        .items_center()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(color.opacity(0.12))
        .cursor_pointer()
        .hover(|s| s.bg(color.opacity(0.2)))
        .child(div().size_1p5().rounded_full().bg(color))
        .child(div().text_xs().text_color(color).child(tag))
        .child(
            Icon::new(IconName::X)
                .size_3()
                .text_color(color.opacity(0.7)),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.remove_tag(&owned, cx);
        }))
        .into_any_element()
}

pub fn suggestion_menu(
    workspace: &Workspace,
    spec: SuggestionSpec,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let theme = cx.theme();
    let line_color = theme.line();
    let popover = theme.popover;
    let radius = theme.radius_lg;
    let radius_sm = theme.radius;
    let active_bg = theme.list_active;
    let fg = theme.foreground;
    let muted_fg = theme.text_muted();
    let accent = theme.primary;

    let selected = spec.selected;
    let row_count = spec.rows.len();
    let rows = spec.rows;
    let view = cx.entity();

    let line = workspace_row_line(workspace, cx, spec.row);

    let list_max_h = match &line {
        Some(l) => {
            let below = l.viewport_bottom - l.bottom;
            let above = l.top - l.viewport_top;
            // sisakan ruang untuk header (~28px), padding panel (8px) dan margin
            let room = below.max(above) - px(48.);
            room.min(px(LANGUAGE_LIST_MAX_H)).max(px(104.)) // minimal 4 baris
        }
        None => px(LANGUAGE_LIST_MAX_H),
    };

    // The scrollable part is the list only. The frame, radius and shadow stay on
    // the outer panel, so scrolling moves rows inside the border instead of
    // moving the border itself.
    // `overflow_y_scrollbar` wraps the element in a `Scrollable` that creates
    // its own scroll handle, so `scroll_to_item` on ours would be ignored.
    // Adding the scrollbar to a plain scroll container instead keeps the handle
    // the keyboard navigation moves.
    //
    // Every child of this container is a suggestion row, so the child index
    // equals the row index and the scroll maths can work from the index alone.
    let mut list = v_flex()
        .id("suggestion-menu")
        .max_h(list_max_h)
        .track_scroll(&workspace.suggestion_scroll)
        .overflow_y_scroll();

    for (ix, item) in rows.into_iter().enumerate() {
        let is_selected = ix == selected;
        let row_view = view.clone();

        list = list.child(
            h_flex()
                .id(SharedString::from(format!("suggestion-{ix}")))
                .gap_3()
                .items_center()
                .px_2()
                .py_1()
                .rounded(radius_sm)
                .h(px(LANGUAGE_ROW_H))
                .cursor_pointer()
                .text_sm()
                .when(is_selected, |this| this.bg(active_bg))
                // Emoji rows show the glyph before the shortcode, because a
                // shortcode alone does not tell you what it looks like.
                .children(
                    item.glyph
                        .map(|glyph| div().w(px(20.)).flex_none().text_base().child(glyph)),
                )
                // Link-paste rows carry a small icon before the label.
                .children(item.icon.map(|icon| {
                    Icon::new(icon)
                        .size_4()
                        .flex_none()
                        .text_color(if is_selected { accent } else { muted_fg })
                }))
                .child(
                    div()
                        .w(px(spec.lead_w))
                        .min_w_0()
                        .truncate()
                        .text_color(if is_selected { accent } else { fg })
                        .child(item.lead.clone()),
                )
                // The preview column: right-aligned monospace Markdown shape for
                // link formats, plain muted text for everything else.
                .child(if item.preview {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_right()
                        .font_family(theme.mono_font_family.clone())
                        .text_color(muted_fg)
                        .child(item.detail.clone())
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(muted_fg)
                        .child(item.detail.clone())
                        .into_any_element()
                })
                .on_mouse_move({
                    let row_view = view.clone();
                    move |_, _, cx| {
                        row_view.update(cx, |this, cx| {
                            if this.active_menu.as_ref().map(|m| m.selected()) != Some(ix) {
                                if let Some(menu) = &mut this.active_menu {
                                    menu.select(ix);
                                }
                                cx.notify();
                            }
                        });
                    }
                })
                .on_click(move |_, window, cx| {
                    row_view.update(cx, |this, cx| {
                        // Point the menu at this row before applying it.
                        if let Some(menu) = &mut this.active_menu {
                            menu.select(ix);
                        }
                        this.confirm_suggestion(window, cx);
                    });
                }),
        );
    }

    let list = div().relative().child(list).child(
        div()
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .w(px(10.))
            .child(Scrollbar::vertical(&workspace.suggestion_scroll)),
    );

    let panel = v_flex()
        .w(px(spec.width))
        .rounded(radius)
        .bg(popover)
        .border_1()
        .border_color(line_color)
        .shadow_lg()
        .overflow_hidden()
        .p_1()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .px_2()
                .py_1()
                .text_xs()
                .text_color(muted_fg)
                .child(spec.header.clone()),
        )
        .child(list);

    let visible_rows = row_count.min(10) as f32;
    place_popup(panel, line, px(LANGUAGE_ROW_H) * (visible_rows + 2.))
}

/// Puts a popup below the given line, or above it when the window has no room.
///
/// Anchoring by `top` below and by `bottom` above keeps the popup flush against
/// the line at either side without depending on its real height.
fn place_popup(
    panel: impl IntoElement,
    line: Option<RowLine>,
    estimated_height: gpui_kit::Pixels,
) -> AnyElement {
    let panel = panel.into_any_element();

    let Some(line) = line else {
        // The row is not laid out (scrolled away): keep it visible near the top.
        return div()
            .absolute()
            .left(px(360.))
            .top(px(160.))
            .child(panel)
            .into_any_element();
    };

    let space_below = line.viewport_bottom - line.bottom;
    let space_above = line.top - line.viewport_top;
    let open_below = space_below >= estimated_height || space_above < estimated_height;

    let popup = div().absolute().left(line.left).child(panel);
    if open_below {
        popup.top(line.bottom)
    } else {
        popup.bottom(line.viewport_bottom - line.top)
    }
    .into_any_element()
}

/// Geometry of one editor row, in window coordinates.
struct RowLine {
    left: gpui_kit::Pixels,
    top: gpui_kit::Pixels,
    bottom: gpui_kit::Pixels,
    /// Visible vertical range of the window, for the flip decision.
    viewport_top: gpui_kit::Pixels,
    viewport_bottom: gpui_kit::Pixels,
}

/// Looks up where `row` sits on screen, clipped to the window.
fn workspace_row_line(workspace: &Workspace, cx: &gpui_kit::App, row: usize) -> Option<RowLine> {
    let bounds = workspace
        .open
        .as_ref()
        .and_then(|open| open.read(cx).editor.read(cx).row_bounds(row))?;

    Some(RowLine {
        left: bounds.origin.x,
        top: bounds.origin.y,
        bottom: bounds.bottom(),
        viewport_top: px(0.),
        viewport_bottom: workspace.window_height,
    })
}

/// The formatting bar, floating at the bottom centre of the body.
///
/// Explicitly positioned so it overlaps the text rather than occupying a
/// layout row; `bottom` + `left_0`/`right_0` + `justify_center` keeps it
/// centred however the pane is resized.
/// The formatting bar, shown above a text selection.
///
/// It only exists while something is selected, and is anchored to the first
/// line of that selection: `left` from the row's left edge, and `bottom` from
/// the window so the bar sits directly above the text rather than over it.
pub fn floating_toolbar(
    anchor: gpui_kit::Point<gpui_kit::Pixels>,
    window_height: gpui_kit::Pixels,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let theme = cx.theme();
    let line = theme.line();
    let popover = theme.popover;
    let radius = theme.radius_lg;

    // Leave a small gap between the bar and the first selected line.
    let gap = px(8.);

    h_flex()
        .absolute()
        .left(anchor.x)
        // `bottom` is measured from the window edge, so the bar hugs the line
        // above the selection without needing to know its own height.
        .bottom(window_height - anchor.y + gap)
        .gap_1()
        .items_center()
        .px_2()
        .py_1()
        .rounded(radius)
        .bg(popover)
        .border_1()
        .border_color(line)
        .shadow_lg()
        .child(format_button("bold", Format::Bold, cx))
        .child(format_button("italic", Format::Italic, cx))
        .child(format_button("strike", Format::Strike, cx))
        .child(div().mx_1().w_px().h_5().bg(line))
        .child(format_button("code", Format::Code, cx))
        .child(format_button("link", Format::Link, cx))
        .child(format_button("list", Format::BulletList, cx))
        .child(format_button("check", Format::TaskList, cx))
        .child(format_button("quote", Format::Quote, cx))
        .into_any_element()
}

/// The image size toolbar, floating above the image the caret is inside.
///
/// Mirrors the Inkdrop reference: Auto / Small / Half / Full presets, with the
/// current one highlighted. Clicking a preset rewrites the image's alt text.
pub fn image_size_toolbar(
    toolbar: crate::state::ImageToolbar,
    window_height: gpui_kit::Pixels,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    use note_core::markdown::ImagePreset;

    let theme = cx.theme();
    let line = theme.line();
    let popover = theme.popover;
    let radius = theme.radius_lg;
    let muted = theme.muted;
    let gap = px(8.);

    let mut bar = h_flex()
        .absolute()
        .left(toolbar.anchor.x)
        .bottom(window_height - toolbar.anchor.y + gap)
        .gap_0p5()
        .items_center()
        .p_0p5()
        .rounded(radius)
        .bg(popover)
        .border_1()
        .border_color(line)
        .shadow_lg()
        // Keep the caret where it is: clicking the bar must not move it into the
        // toolbar or blur the editor.
        .child(
            div()
                .px_2()
                .text_xs()
                .text_color(theme.text_muted())
                .child("Size"),
        );

    for preset in ImagePreset::ALL {
        let active = preset == toolbar.current;
        bar = bar.child(
            Button::new(SharedString::from(format!("img-size-{:?}", preset)))
                .ghost()
                .xsmall()
                .label(preset.label())
                .when(active, |this| this.bg(muted))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.apply_image_preset(preset, window, cx);
                })),
        );
    }

    bar.into_any_element()
}

/// The Edit / Split / Preview switch, shown in the header.
fn mode_switch(mode: EditorMode, cx: &mut Context<Workspace>) -> AnyElement {
    let theme = cx.theme();
    let radius = theme.radius;
    let muted_bg = theme.muted;

    h_flex()
        .gap_0p5()
        .p_0p5()
        .rounded(radius)
        .bg(muted_bg)
        .child(mode_button(
            "mode-edit",
            IconName::Pencil,
            mode,
            EditorMode::Edit,
            cx,
        ))
        .child(mode_button(
            "mode-split",
            IconName::Columns2,
            mode,
            EditorMode::Split,
            cx,
        ))
        .child(mode_button(
            "mode-preview",
            IconName::Eye,
            mode,
            EditorMode::Preview,
            cx,
        ))
        .into_any_element()
}

fn mode_button(
    id: &'static str,
    icon: IconName,
    current: EditorMode,
    target: EditorMode,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let active = current == target;
    let active_bg = cx.theme().panel_bg();
    Button::new(id)
        .ghost()
        .small()
        .icon(icon)
        .when(active, |this| this.bg(active_bg))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_mode(target, cx);
        }))
}

/// One markdown formatting command. Inline kinds wrap the selection; line kinds
/// toggle a prefix on the selected lines.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    BulletList,
    TaskList,
    Quote,
}

impl Format {
    fn icon(self) -> IconName {
        match self {
            Self::Bold => IconName::Bold,
            Self::Italic => IconName::Italic,
            Self::Strike => IconName::Strikethrough,
            Self::Code => IconName::Code,
            Self::Link => IconName::Link,
            Self::BulletList => IconName::List,
            Self::TaskList => IconName::ListChecks,
            Self::Quote => IconName::TextQuote,
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Self::Bold => "Bold",
            Self::Italic => "Italic",
            Self::Strike => "Strikethrough",
            Self::Code => "Inline code",
            Self::Link => "Link",
            Self::BulletList => "Bullet list",
            Self::TaskList => "Task list",
            Self::Quote => "Quote",
        }
    }
}

fn format_button(
    id: &'static str,
    format: Format,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    Button::new(SharedString::from(format!("fmt-{id}")))
        .ghost()
        .small()
        .icon(format.icon())
        .tooltip(format.tooltip())
        .on_click(cx.listener(move |this, _, window, cx| {
            this.apply_format(format, window, cx);
        }))
}

/// Whether a dropped path looks like an image the app can store.
///
/// Checked by extension only: it gates which dropped files we read, and the
/// actual format check happens when the bytes are saved.
fn is_image_path(path: &std::path::Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg")
    )
}

/// The Markdown source editor, with task checkboxes toggled by clicking a line.
///
/// The click is handled in the capture phase so it runs before the editor
/// places the caret; toggling a checkbox must not also move the cursor. A
/// click that lands on a task line is consumed, and every other click falls
/// through to the editor untouched.
///
/// `bordered(false)`: the pane already owns its edges, and in Split the
/// divider paints the seam, so an editor border would double the line.
fn source_editor(
    editor: &Entity<gpui_kit::component::input::EditorState>,
    open: &Entity<OpenNote>,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let view = cx.entity();
    let open = open.clone();
    let state = editor.clone();

    // Separate handles: each closure below takes ownership.
    let mouse_open = open.clone();
    let mouse_view = view.clone();
    let confirm_view = view.clone();
    let up_view = view.clone();
    let down_view = view.clone();
    let dismiss_view = view.clone();
    let indent_open = open.clone();
    let outdent_open = open.clone();
    let paste_view = view.clone();
    let drop_view = view.clone();

    div()
        .size_full()
        .capture_any_mouse_down(move |event, window, cx| {
            let Some(hit) = state.read(cx).hit_test(event.position) else {
                return;
            };
            let InputHitArea::Text { offset, .. } = hit.area else {
                return;
            };

            let body = state.read(cx).value().to_string();
            let Some((range, checked)) = note_core::markdown::task_toggle_at_offset(&body, offset)
            else {
                return;
            };

            // Consume the click so the caret does not jump to it.
            window.prevent_default();
            let open = mouse_open.clone();
            mouse_view.update(cx, |_this, cx| {
                open.update(cx, |note, cx| {
                    note.toggle_task_at(range, !checked, window, cx);
                });
            });
        })
        // Intercept paste to store images and offer link formats for a bare URL.
        // Anything else propagates, so ordinary text pastes unchanged.
        .capture_action({
            let view = paste_view.clone();
            move |_: &gpui_kit::component::input::Paste, window, cx| {
                let handled = view.update(cx, |this, cx| this.paste_rich(window, cx));
                if handled {
                    cx.stop_propagation();
                }
            }
        })
        // Dropping image files onto the editor stores and inserts them. A drop
        // with no insertable images falls through to the default behavior.
        .on_drop({
            let view = drop_view.clone();
            move |paths: &gpui_kit::ExternalPaths, window, cx| {
                let paths = paths.paths().to_vec();
                view.update(cx, |this, cx| {
                    for path in &paths {
                        if is_image_path(path) {
                            this.insert_image_file(path, window, cx);
                        }
                    }
                });
            }
        })
        // The editor handles Enter and the arrows as *actions*, dispatched from
        // the root down to the focused node. A capture listener on an ancestor
        // therefore runs first, which is the one place from which the menu can
        // take those keys away from the editor while it is open.
        .capture_action({
            let view = confirm_view.clone();
            let enter_open = open.clone();
            move |action: &gpui_kit::component::input::Enter, window, cx| {
                // The language menu takes priority: a fence line cannot also be
                // a `/` trigger, so at most one of them is open.
                let handled = view.update(cx, |this, cx| this.confirm_suggestion(window, cx));
                if handled {
                    // Capture dispatch propagates unless told otherwise, so a
                    // consumed action has to stop explicitly.
                    cx.stop_propagation();
                    return;
                }
                // Shift+Enter keeps the editor's plain newline, and Cmd/Ctrl+Enter
                // is a submit gesture. Otherwise a list/quote item continues
                // itself before the editor sees Enter.
                if action.shift || action.secondary {
                    return;
                }
                let handled = enter_open.update(cx, |note, cx| note.continue_list(window, cx));
                if handled {
                    cx.stop_propagation();
                }
            }
        })
        // Tab / Shift+Tab move a list item one level of nesting. When the caret
        // is not on a list item the action propagates to the editor unchanged, so
        // Tab still inserts an indent in ordinary text.
        .capture_action({
            let open = indent_open.clone();
            move |_: &gpui_kit::component::input::IndentInline, window, cx| {
                // Inside a table, Tab walks to the next cell (growing the table
                // past the last one) before it means "indent a list item".
                let handled = open.update(cx, |note, cx| {
                    note.table_tab(1, window, cx) || note.indent_list_item(1, window, cx)
                });
                if handled {
                    cx.stop_propagation();
                }
            }
        })
        .capture_action({
            let open = outdent_open.clone();
            move |_: &gpui_kit::component::input::OutdentInline, window, cx| {
                let handled = open.update(cx, |note, cx| {
                    note.table_tab(-1, window, cx) || note.indent_list_item(-1, window, cx)
                });
                if handled {
                    cx.stop_propagation();
                }
            }
        })
        .capture_action({
            let view = up_view.clone();
            move |_: &gpui_kit::component::input::MoveUp, _, cx| {
                let handled = view.update(cx, |this, cx| this.move_suggestion(-1, cx));
                if handled {
                    cx.stop_propagation();
                }
            }
        })
        .capture_action({
            let view = down_view.clone();
            move |_: &gpui_kit::component::input::MoveDown, _, cx| {
                let handled = view.update(cx, |this, cx| this.move_suggestion(1, cx));
                if handled {
                    cx.stop_propagation();
                }
            }
        })
        .capture_action({
            let view = dismiss_view.clone();
            move |_: &gpui_kit::component::input::Escape, _, cx| {
                let handled = view.update(cx, |this, cx| this.dismiss_suggestion(cx));
                if handled {
                    cx.stop_propagation();
                }
            }
        })
        .child(
            gpui_kit::component::input::Editor::new(editor)
                .bordered(false)
                .h_full(),
        )
        .into_any_element()
}

/// Renders the Markdown preview.
///
/// Task-list checkboxes are clickable through `on_task_toggle`; the label is
/// not a click target. `TextSelectionLayer` must be a sibling of the text view:
/// the view registers its hitbox with the window selection engine, and without
/// the layer the checkbox click never wins over text selection.
fn preview(
    open: &Entity<OpenNote>,
    scroll: &gpui_kit::ScrollHandle,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let view = cx.entity();
    let open = open.clone();
    let source = open.read(cx).note.body.clone();
    let root = crate::state::store(cx).paths().root.clone();
    // Split view syncs to this handle; in Preview-only mode nothing drives it.
    let scroll = scroll.clone();

    // A hand-built scroll area (rather than `overflow_y_scrollbar`) so the
    // scroll position lives on a handle the workspace can drive from the
    // editor's scroll, keeping the two Split panes in step.
    let sync_view = view.clone();
    let area = div()
        .id("preview-scroll")
        .size_full()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        // Scrolling the preview pushes the same position onto the editor. The
        // listener runs before gpui applies this event's delta to the handle, so
        // defer to read the settled offset.
        .on_scroll(move |_event, window, cx| {
            let sync_view = sync_view.clone();
            window.defer(cx, move |_window, cx| {
                sync_view.update(cx, |this, cx| this.sync_editor_scroll(cx));
            });
        })
        .child(
            div()
                .id("preview-surface")
                // A flex child defaults to `flex_shrink: 1`, which would squeeze
                // the surface to the viewport height and clip the overflow
                // instead of scrolling it. `flex_none` lets it keep its natural
                // height so the scroll area actually scrolls.
                .flex_none()
                .p_6()
                // Extra bottom breathing room so the last line is not flush
                // against the edge when scrolled to the end.
                .pb_24()
                .child(gpui_kit::base::TextSelectionLayer)
                .child(
                    markdown(source)
                        // Sizes `w:`/`h:` images and resolves `assets/…` refs.
                        .plugin(crate::views::image_plugin::ImageSizePlugin::new(
                            root.clone(),
                        ))
                        // Everything else (plain images) resolves through this:
                        // map `assets/…` to the data dir, leave URLs alone.
                        .image_source(move |uri| {
                            let url = uri.to_string();
                            match note_core::assets::resolve_asset_at(&root, &url) {
                                Some(path) => path.into(),
                                None => gpui_kit::ImageSource::from(url),
                            }
                        })
                        .on_task_toggle(move |event, window, cx| {
                            let marker_range = event.marker_range();
                            let checked = event.checked();
                            let open = open.clone();
                            view.update(cx, |_this, cx| {
                                open.update(cx, |note, cx| {
                                    note.toggle_task_at(marker_range, checked, window, cx);
                                });
                            });
                        }),
                ),
        );

    div()
        .size_full()
        .relative()
        .child(area)
        // A right-edge overlay, matching the scrollbars elsewhere. Its own
        // layout bounds are the viewport, so the thumb sizes correctly without
        // reading the handle's (possibly stale) bounds.
        .child(
            div()
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .w(px(10.))
                .child(Scrollbar::vertical(&scroll).viewport_from_layout()),
        )
        .into_any_element()
}

/// Renders the body according to the selected mode.
fn render_body(
    open: &Entity<OpenNote>,
    mode: EditorMode,
    preview_scroll: &gpui_kit::ScrollHandle,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    match mode {
        EditorMode::Edit => {
            let editor = open.read(cx).editor.clone();
            div()
                .size_full()
                .child(source_editor(&editor, open, cx))
                .into_any_element()
        }
        EditorMode::Preview => preview(open, preview_scroll, cx),
        EditorMode::Split => {
            let editor = open.read(cx).editor.clone();
            h_resizable("editor-split")
                .child(
                    resizable_panel()
                        .child(div().size_full().child(source_editor(&editor, open, cx))),
                )
                .child(resizable_panel().child(preview(open, preview_scroll, cx)))
                .into_any_element()
        }
    }
}
