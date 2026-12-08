//! Left navigation column: All Notes, Templates, Notebooks, Status, Tags, Trash.

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use note_core::NoteStatus;

use crate::state::{SidebarSelection, Workspace};
use crate::theme::{AppColors as _, status_color};

/// A sidebar group header with a chevron.
fn group_header(label: &str, cx: &App) -> impl IntoElement {
    h_flex()
        .px_3()
        .py_1()
        .gap_1()
        .items_center()
        .child(
            div()
                .flex_1()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().text_muted())
                .child(label.to_string()),
        )
        .child(
            Icon::new(IconName::ChevronDown)
                .size_3()
                .text_color(cx.theme().text_muted()),
        )
}

/// The Notebooks header with a "new notebook" affordance.
fn notebooks_header(cx: &mut Context<Workspace>) -> AnyElement {
    let muted = cx.theme().text_muted();
    let view = cx.entity();

    h_flex()
        .px_3()
        .py_1()
        .gap_1()
        .items_center()
        .child(
            div()
                .flex_1()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(muted)
                .child("Notebooks"),
        )
        .child(
            h_flex()
                .id("new-notebook")
                .p_0p5()
                .rounded(cx.theme().radius)
                .cursor_pointer()
                .hover(|s| s.bg(cx.theme().list_hover))
                .child(Icon::new(IconName::Plus).size_3p5().text_color(muted))
                .on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| this.create_notebook(window, cx));
                }),
        )
        .into_any_element()
}

/// Everything needed to draw and wire one navigation row.
struct NavRowSpec {
    id: String,
    label: String,
    icon: Option<IconName>,
    dot: Option<Hsla>,
    count: Option<String>,
    active: bool,
    muted: bool,
}

impl NavRowSpec {
    fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            dot: None,
            count: None,
            active: false,
            muted: false,
        }
    }

    fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    fn dot(mut self, color: Hsla) -> Self {
        self.dot = Some(color);
        self
    }

    fn count(mut self, count: impl ToString) -> Self {
        self.count = Some(count.to_string());
        self
    }

    fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// Renders the row and wires its click to select the given filter.
    fn render(self, target: SidebarSelection, view: Entity<Workspace>, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let hover_bg = theme.list_hover;
        let active_bg = theme.list_active;
        let fg = theme.sidebar_foreground;
        let muted_fg = theme.text_muted();
        let radius = theme.radius;

        let mut row = h_flex()
            .id(SharedString::from(self.id.clone()))
            .mx_2()
            .px_2()
            .py_1()
            .gap_2()
            .rounded(radius)
            .items_center()
            .text_sm()
            .text_color(fg)
            .cursor_pointer()
            .when(self.active, |this| {
                this.bg(active_bg).font_weight(FontWeight::MEDIUM)
            })
            .when(!self.active, |this| this.hover(move |s| s.bg(hover_bg)));

        if let Some(color) = self.dot {
            row = row.child(div().size_2().rounded_full().flex_shrink_0().bg(color));
        } else if let Some(icon) = self.icon {
            row = row.child(Icon::new(icon).size_3p5().text_color(if self.muted {
                muted_fg
            } else {
                fg
            }));
        }

        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(self.label.clone()),
        );

        if let Some(count) = self.count {
            row = row.child(div().text_xs().text_color(muted_fg).child(count));
        }

        row.on_click(move |_, window, cx| {
            view.update(cx, |this, cx| this.select(target.clone(), window, cx));
        })
        .into_any_element()
    }
}

/// One notebook nav row, with a right-click menu to rename or delete it.
///
/// The Inbox row has no delete item: it is the fallback every other deletion
/// moves notes into, so it must always exist.
fn notebook_row(
    id: note_core::NotebookId,
    name: String,
    icon: IconName,
    active: bool,
    target: SidebarSelection,
    view: Entity<Workspace>,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};

    let row = NavRowSpec::new(format!("nav-nb-{}", id), name)
        .icon(icon)
        .active(active)
        .render(target, view.clone(), cx)
        .into_any_element();

    let deletable = id.as_str() != "inbox";
    let menu_view = view.clone();

    div()
        .child(row)
        .context_menu(move |menu, _window, _cx| {
            let rename_view = menu_view.clone();
            let rename_id = id.clone();
            let mut menu = menu.item(
                PopupMenuItem::new("Rename")
                    .icon(IconName::Pencil)
                    .on_click(move |_, window, cx| {
                        let view = rename_view.clone();
                        let rename_id = rename_id.clone();
                        window.defer(cx, move |window, cx| {
                            view.update(cx, |this, cx| {
                                this.begin_notebook_rename(rename_id.clone(), window, cx);
                            });
                        });
                    }),
            );
            if deletable {
                let delete_view = menu_view.clone();
                let delete_id = id.clone();
                menu = menu.item(PopupMenuItem::new("Delete").icon(IconName::Trash).on_click(
                    move |_, window, cx| {
                        let view = delete_view.clone();
                        let delete_id = delete_id.clone();
                        window.defer(cx, move |_window, cx| {
                            view.update(cx, |this, cx| {
                                this.delete_notebook(delete_id.clone(), cx);
                            });
                        });
                    },
                ));
            }
            menu
        })
        .into_any_element()
}

/// The inline rename field shown in place of a notebook label.
fn notebook_rename_row(
    icon: IconName,
    input: &Entity<gpui_kit::component::input::InputState>,
    cx: &App,
) -> AnyElement {
    h_flex()
        .mx_2()
        .px_2()
        .py_1()
        .gap_2()
        .rounded(cx.theme().radius)
        .items_center()
        .child(
            Icon::new(icon)
                .size_3p5()
                .text_color(cx.theme().sidebar_foreground),
        )
        .child(
            div().flex_1().min_w_0().child(
                gpui_kit::component::input::Input::new(input)
                    .small()
                    .appearance(false),
            ),
        )
        .into_any_element()
}

/// Renders the sidebar from the current store state.
pub fn render(workspace: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    // Copy the theme values the tree needs; the builders below take
    // `&mut Context`, which cannot coexist with a live `&Theme` borrow.
    let theme = cx.theme();
    let line = theme.line();
    let sidebar_bg = theme.sidebar_bg();
    let counts = crate::state::store(cx).counts().unwrap_or_default();
    let tags = crate::state::store(cx)
        .tags_with_counts()
        .unwrap_or_default();
    let notebooks = crate::state::notebooks(cx).to_vec();
    let selection = workspace.selection.clone();
    let view = cx.entity();

    // No right border: the resizable group paints the 1px hairline on the seam,
    // so adding one here would render a 2px double line.
    let mut sidebar =
        v_flex()
            .size_full()
            .bg(sidebar_bg)
            .child(
                v_flex()
                    .py_2()
                    .gap_0p5()
                    .child(
                        NavRowSpec::new("nav-all", "All Notes")
                            .icon(IconName::FileText)
                            .count(counts.total)
                            .active(matches!(selection, SidebarSelection::AllNotes))
                            .render(SidebarSelection::AllNotes, view.clone(), cx),
                    )
                    .child(
                        NavRowSpec::new("nav-templates", "Note Templates")
                            .icon(IconName::LayoutTemplate)
                            .active(matches!(selection, SidebarSelection::Templates))
                            .render(SidebarSelection::Templates, view.clone(), cx),
                    ),
            )
            .child(div().mx_3().my_1().h_px().bg(line))
            .child(v_flex().gap_0p5().child(notebooks_header(cx)).children(
                notebooks.into_iter().map(|notebook| {
                    let is_active = matches!(
                        &selection,
                        SidebarSelection::Notebook(id) if id == &notebook.id
                    );
                    let renaming = workspace
                        .renaming_notebook
                        .as_ref()
                        .is_some_and(|id| id == &notebook.id);
                    let icon = match notebook.id.as_str() {
                        "inbox" => IconName::Inbox,
                        _ => IconName::Folder,
                    };
                    if renaming {
                        return notebook_rename_row(icon, &workspace.notebook_input, cx);
                    }
                    let target = SidebarSelection::Notebook(notebook.id.clone());
                    notebook_row(
                        notebook.id.clone(),
                        notebook.name.clone(),
                        icon,
                        is_active,
                        target,
                        view.clone(),
                        cx,
                    )
                }),
            ))
            .child(div().mx_3().my_1().h_px().bg(line))
            .child(
                v_flex()
                    .gap_0p5()
                    .child(group_header("Status", cx))
                    .children(NoteStatus::ALL.into_iter().map(|status| {
                        let is_active =
                            matches!(&selection, SidebarSelection::Status(s) if *s == status);
                        NavRowSpec::new(format!("nav-status-{}", status.as_str()), status.label())
                            .dot(status_color(status))
                            .count(counts.of(status))
                            .active(is_active)
                            .render(SidebarSelection::Status(status), view.clone(), cx)
                    })),
            )
            .child(div().mx_3().my_1().h_px().bg(line))
            .child(v_flex().gap_0p5().child(group_header("Tags", cx)).children(
                tags.into_iter().take(12).map(|(tag, count)| {
                    let is_active = matches!(&selection, SidebarSelection::Tag(t) if t == &tag);
                    let target = SidebarSelection::Tag(tag.clone());
                    NavRowSpec::new(format!("nav-tag-{tag}"), tag.clone())
                        .dot(crate::theme::tag_color(&tag))
                        .count(count)
                        .active(is_active)
                        .render(target, view.clone(), cx)
                }),
            ))
            .child(div().flex_1())
            .child(
                v_flex().pb_2().child(
                    NavRowSpec::new("nav-trash", "Trash")
                        .icon(IconName::Trash)
                        .muted(true)
                        .count(counts.trashed)
                        .active(matches!(selection, SidebarSelection::Trash))
                        .render(SidebarSelection::Trash, view.clone(), cx),
                ),
            );

    // Mark the assembled tree as a full-size element.
    sidebar = sidebar.size_full();
    sidebar.into_any_element()
}
