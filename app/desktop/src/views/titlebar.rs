//! The window title bar.

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, TitleBar,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit::*;

use crate::state::Workspace;
use crate::theme::AppColors as _;

/// App chrome: brand on the left, window actions on the right.
pub fn render(
    workspace: &Workspace,
    _window: &mut Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let theme = cx.theme();
    let focus_mode = workspace.focus_mode;

    TitleBar::new()
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .pl_1()
                .child(
                    Button::new("toggle-sidebar")
                        .ghost()
                        .xsmall()
                        .icon(IconName::PanelLeft)
                        .tooltip("Toggle sidebar")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_sidebar(cx);
                        })),
                )
                .child(
                    // Focus mode hides both side columns so only the editor
                    // remains. The icon flips to reflect leaving it.
                    Button::new("toggle-focus")
                        .ghost()
                        .xsmall()
                        .icon(if focus_mode {
                            IconName::Minimize
                        } else {
                            IconName::Focus
                        })
                        .tooltip(if focus_mode {
                            "Exit focus mode"
                        } else {
                            "Focus mode"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_focus_mode(cx);
                        })),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text())
                        .child("Notes"),
                ),
        )
        .child(
            h_flex()
                .gap_1()
                .items_center()
                .child(
                    Button::new("settings")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Settings),
                )
                .child(
                    Button::new("more")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Ellipsis),
                ),
        )
}
