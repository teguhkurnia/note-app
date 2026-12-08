//! The root view: title bar plus the three resizable columns.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Icon, h_flex, h_resizable, resizable::resizable_panel, v_flex,
};
use gpui_kit::*;

use crate::prefs::{KEY_CONTEXT, actions};
use crate::state::Workspace;
use crate::theme::AppColors as _;
use crate::views;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Read every theme value up front: the view builders below take
        // `&mut Context`, which cannot coexist with a live `&Theme` borrow.
        let theme = cx.theme();
        let page_bg = theme.page_bg();
        let text = theme.text();
        let radius = theme.radius_lg;
        let popover = theme.popover;
        let border = theme.line();
        let info = theme.info;
        let toast = self.toast_message();

        self.window_height = window.viewport_size().height;
        let sidebar_width = px(self.sidebar_width);
        let list_width = px(self.list_width);
        let sidebar_visible = !self.sidebar_collapsed;
        let view = cx.entity();
        let view_for_resize = view.clone();

        let columns = h_resizable("main-columns")
            .on_resize(move |state, _window, cx| {
                // Panels are [sidebar, list, editor]; remember the first two.
                let sizes = state.read(cx).sizes().clone();
                if let (Some(sidebar), Some(list)) = (sizes.first(), sizes.get(1)) {
                    view_for_resize.update(cx, |this, cx| {
                        this.set_panel_widths(f32::from(*sidebar), f32::from(*list), cx);
                    });
                }
            })
            .child(
                resizable_panel()
                    .visible(sidebar_visible)
                    .size(sidebar_width)
                    .size_range(
                        px(shared::constants::SIDEBAR_MIN_WIDTH)
                            ..px(shared::constants::SIDEBAR_MAX_WIDTH),
                    )
                    .fixed()
                    .child(views::sidebar::render(self, cx)),
            )
            .child(
                resizable_panel()
                    .size(list_width)
                    .size_range(
                        px(shared::constants::NOTE_LIST_MIN_WIDTH)
                            ..px(shared::constants::NOTE_LIST_MAX_WIDTH),
                    )
                    .fixed()
                    .child(views::note_list::render(self, window, cx)),
            )
            .child(resizable_panel().child(views::editor_pane::render(self, window, cx)));

        let mut root = v_flex()
            .size_full()
            .bg(page_bg)
            .text_color(text)
            .track_focus(&self.focus_handle)
            .key_context(KEY_CONTEXT)
            // The bindings are registered on the window; these handlers receive
            // them because the workspace root sits on the dispatch path.
            .on_action(
                window.listener_for(&view, |this, _: &actions::NewNote, window, cx| {
                    this.new_note_shortcut(window, cx);
                }),
            )
            .on_action(
                window.listener_for(&view, |this, _: &actions::SaveNote, _window, cx| {
                    this.flush_open(cx);
                    this.show_toast("Saved".to_string(), cx);
                }),
            )
            .on_action(
                window.listener_for(&view, |this, _: &actions::FocusFilter, window, cx| {
                    this.focus_filter(window, cx);
                }),
            )
            .on_action(window.listener_for(
                &view,
                |this, _: &actions::ToggleSidebar, _window, cx| {
                    this.toggle_sidebar(cx);
                },
            ))
            .on_action(window.listener_for(
                &view,
                |this, _: &actions::ToggleEditorMode, _window, cx| {
                    let next = this.mode.next();
                    this.set_mode(next, cx);
                },
            ))
            .child(views::titlebar::render(self, window, cx))
            .child(columns)
            // One suggestion popup for both menus. It is placed from window
            // coordinates, so it lives at the root: any deeper, `left`/`top`
            // would be relative to an ancestor and it would drift from the
            // caret.
            .child(match &self.active_menu {
                Some(menu) => views::editor_pane::suggestion_menu(self, menu.spec(), cx),
                None => div().into_any_element(),
            })
            // Placed from window coordinates, like the slash menu, so it lands
            // above the selection rather than an arbitrary ancestor's origin.
            .child(match self.selection_anchor {
                Some(anchor) => {
                    views::editor_pane::floating_toolbar(anchor, self.window_height, cx)
                }
                None => div().into_any_element(),
            });

        if let Some(message) = toast {
            root = root.child(
                h_flex()
                    .absolute()
                    .bottom_4()
                    .left_0()
                    .right_0()
                    .justify_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .px_3()
                            .py_2()
                            .rounded(radius)
                            .bg(popover)
                            .border_1()
                            .border_color(border)
                            .child(Icon::new(IconName::Info).size_4().text_color(info))
                            .child(div().text_sm().child(message)),
                    ),
            );
        }

        root
    }
}

impl Workspace {
    pub fn toast_message(&self) -> Option<String> {
        self.toast.as_ref().map(|t| t.message.clone())
    }
}
