use super::*;

impl Workspace {
    /// The drawer panel: the same rows as the desktop sidebar.
    pub(super) fn render_drawer(
        &mut self,
        insets: (f32, f32, f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (top, right, bottom, left) = insets;
        let line = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let background = cx.theme().background;
        let border = cx.theme().border;

        let notebooks = self.notebooks.clone();
        let notebook_counts = self.notebook_counts.clone();
        let tags = self.tag_counts.clone();
        let scope = self.scope.clone();
        let counts = self.counts;

        let mut body = v_flex()
            .size_full()
            .gap_0p5()
            .py_2()
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Notes"),
            )
            .child(Self::sidebar_row(
                SidebarRow::new(("side-all", 0), "All Notes", scope == Scope::All)
                    .count(counts.total)
                    .icon(IconName::FileText),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.set_scope(Scope::All, cx);
                    this.close_drawer(cx);
                }),
                cx,
            ))
            .child(Self::sidebar_row(
                SidebarRow::new(
                    ("side-templates", 0),
                    "Note Templates",
                    scope == Scope::Templates,
                )
                .icon(IconName::LayoutTemplate),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.set_scope(Scope::Templates, cx);
                    this.close_drawer(cx);
                }),
                cx,
            ))
            .child(div().mx_3().my_1().h_px().bg(line))
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(muted)
                    .child("Notebooks"),
            );

        for (index, notebook) in notebooks.iter().enumerate() {
            let count = notebook_counts
                .iter()
                .find(|(id, _)| *id == notebook.id)
                .map(|(_, count)| *count);
            let icon = if notebook.id.as_str() == "inbox" {
                IconName::Inbox
            } else {
                IconName::Folder
            };
            body = body.child(Self::sidebar_row(
                SidebarRow::new(
                    ("side-notebook", index),
                    notebook.name.clone(),
                    scope == Scope::Notebook(index),
                )
                .count(count)
                .icon(icon),
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_scope(Scope::Notebook(index), cx);
                    this.close_drawer(cx);
                }),
                cx,
            ));
        }

        body = body.child(div().mx_3().my_1().h_px().bg(line)).child(
            div()
                .px_3()
                .py_1()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(muted)
                .child("Status"),
        );

        for (index, status) in NoteStatus::ALL.into_iter().enumerate() {
            body = body.child(Self::sidebar_row(
                SidebarRow::new(
                    ("side-status", index),
                    status.label(),
                    scope == Scope::Status(status),
                )
                .count(counts.of(status))
                .dot(theme::status_color(status)),
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_scope(Scope::Status(status), cx);
                    this.close_drawer(cx);
                }),
                cx,
            ));
        }

        // Tags come straight from the index; the count beside each is how many
        // live notes carry it, exactly like the desktop column.
        if !tags.is_empty() {
            body = body.child(div().mx_3().my_1().h_px().bg(line)).child(
                div()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(muted)
                    .child("Tags"),
            );
            for (index, (tag, count)) in tags.iter().take(12).enumerate() {
                let target = tag.clone();
                body = body.child(Self::sidebar_row(
                    SidebarRow::new(
                        ("side-tag", index),
                        tag.clone(),
                        matches!(&scope, Scope::Tag(current) if current == tag),
                    )
                    .count(*count)
                    .dot(theme::tag_color(tag)),
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_scope(Scope::Tag(target.clone()), cx);
                        this.close_drawer(cx);
                    }),
                    cx,
                ));
            }
        }

        body = body.child(div().flex_1()).child(Self::sidebar_row(
            SidebarRow::new(("side-trash", 0), "Trash", scope == Scope::Trash)
                .count(counts.trashed)
                .icon(IconName::Trash),
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.set_scope(Scope::Trash, cx);
                this.close_drawer(cx);
            }),
            cx,
        ));

        // The panel paints full height so its background covers the status-bar
        // strip; only the contents are inset.
        v_flex()
            .size_full()
            .bg(background)
            .border_r_1()
            .border_color(border)
            .pt(px(top))
            .pr(px(right))
            .pb(px(bottom))
            .pl(px(left))
            .child(body)
            .into_any_element()
    }

    /// One navigation row: leading icon or status dot, label, trailing count.
    pub(super) fn sidebar_row(
        spec: SidebarRow,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme();
        let radius = theme.radius;
        let muted = theme.muted_foreground;

        div()
            .id(spec.id)
            .mx_2()
            .px_2()
            .py_2()
            .gap_2()
            .rounded(radius)
            .flex()
            .items_center()
            .text_sm()
            .text_color(theme.foreground)
            .when(spec.active, |row| {
                row.bg(theme.list_active).font_weight(FontWeight::MEDIUM)
            })
            .when(!spec.active, |row| {
                row.hover(move |style| style.bg(theme.list_hover))
            })
            .when_some(spec.dot, |row, color| {
                row.child(
                    div()
                        .w(px(8.))
                        .h(px(8.))
                        .flex_none()
                        .rounded_full()
                        .bg(color),
                )
            })
            .when_some(spec.icon, |row, icon| {
                row.child(Icon::new(icon).size_3p5().text_color(theme.foreground))
            })
            .child(div().flex_1().min_w_0().truncate().child(spec.label))
            .when_some(spec.count, |row, count| {
                row.child(div().text_xs().text_color(muted).child(count.to_string()))
            })
            .on_click(on_click)
            .into_any_element()
    }
}
