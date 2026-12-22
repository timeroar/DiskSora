use super::*;
use crate::{chart::tint, disk::Stats};
mod lists;
mod settings;

fn date_cell(modified: u64, c: Colors) -> Div {
    let date = (modified > 0)
        .then(|| chrono::DateTime::from_timestamp(modified as i64, 0))
        .flatten()
        .map(|v| {
            v.with_timezone(&chrono::Local)
                .format("%Y/%m/%d")
                .to_string()
        })
        .unwrap_or_default();
    value(date, 86.).text_size(px(12.)).text_color(c.muted)
}
fn share_cell(ratio: f32, color: Hsla, c: Colors) -> Div {
    let label = if ratio >= 1. {
        "100%".into()
    } else if ratio > 0. && ratio < 0.001 {
        "<0.1%".into()
    } else {
        format!("{:.1}%", ratio * 100.)
    };
    row()
        .w(px(104.))
        .flex_none()
        .child(div().flex_1().child(bar(ratio, color, c)))
        .child(value(label, 52.))
}
impl Desktop {
    pub(super) fn space(&self, c: Colors, wide: bool, cx: &Context<Self>) -> AnyElement {
        let d = self.disk.as_ref().unwrap();
        let focus = d.focus;
        let n = d.node(focus);
        let current = d.path(focus);
        let location = if focus == 0 {
            if d.rows.is_empty() {
                t("task.preparing")
            } else {
                i18n::tf(
                    "space.locations",
                    &[("n", &d.rows.iter().filter(|r| r.1 == 0).count().to_string())],
                )
            }
        } else {
            current.display().to_string()
        };
        let mut head = row().px_3().h(px(38.)).flex_none().child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(t("label.disk_tree")),
        );
        if self.current() == Some(BigFiles) {
            head = head.child(action("back-list", t("space.list"), cx, |this, cx| {
                this.show_tree = false;
                this.filter();
                cx.notify()
            }));
        }
        if focus != d.root {
            head = head
                .child(action("root", "⌂", cx, |this, cx| {
                    if let Some(d) = &this.disk {
                        this.open_node(d.root, cx)
                    }
                }))
                .child(action("parent", "↑", cx, Self::up_directory));
        }
        head = head.child(grow());
        if !d.is_live() {
            head = head
                .child(
                    button("tree-favorites")
                        .label(t("menu.favorites"))
                        .on_click(cx.listener(|this, _, _, cx| this.library(false, cx))),
                )
                .child(
                    button("tree-shelf")
                        .label(t("menu.shelf"))
                        .on_click(cx.listener(|this, _, _, cx| this.library(true, cx))),
                );
        }
        if (!wide || d.is_live())
            && let Some(f) = &n.folder
        {
            head = head.child(div().text_size(px(12.)).text_color(c.muted).child(i18n::tf(
                "label.space_counts",
                &[("folders", &number(f.folders)), ("files", &number(f.files))],
            )));
        }
        head = head.child(
            value(bytes(n.size), 94.)
                .text_color(c.accent)
                .font_weight(FontWeight::SEMIBOLD),
        );
        let mut cols = row()
            .px_3()
            .gap_2()
            .bg(c.panel)
            .text_color(c.muted)
            .text_size(px(12.))
            .h(px(29.))
            .flex_none();
        for (i, (label, order, w)) in [
            ("col.name", Order::Name, 0.),
            ("space.logical", Order::Size, 94.),
            ("space.files", Order::Count, 54.),
            ("space.folders", Order::Folders, 64.),
            ("space.date", Order::Modified, 86.),
        ]
        .into_iter()
        .enumerate()
        {
            if order == Order::Modified {
                cols = cols.child(value(t("space.share"), 104.))
            }
            let suffix = if order == d.order {
                if d.reverse { " ↑" } else { " ↓" }
            } else {
                ""
            };
            let cell = if w == 0. {
                grow()
            } else {
                div().w(px(w)).text_right().flex_none()
            };
            cols = cols.child(
                cell.id(("sort", i))
                    .cursor_pointer()
                    .child(format!("{}{suffix}", t(label)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(d) = &mut this.disk {
                            d.sort(order);
                            cx.notify();
                        }
                    })),
            );
        }
        let table = uniform_list(
            "directories",
            d.rows.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range.map(|i| this.directory_row(i, c, cx)).collect()
            }),
        )
        .w_full()
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        let mut left = col()
            .flex_1()
            .bg(c.bg)
            .rounded_md()
            .border_1()
            .border_color(c.border)
            .overflow_hidden()
            .child(head)
            .child(cols);
        if focus != 0 {
            let Some(folder) = n.folder.as_ref() else {
                return div().child(t("space.no_data")).into_any_element();
            };
            let path = current.clone();
            left = left.child(
                row()
                    .id("tree-root")
                    .px_3()
                    .h(px(29.))
                    .text_size(px(13.))
                    .flex_none()
                    .bg(c.active)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon("chart-pie", c.accent))
                    .child(grow().child(location.clone()))
                    .child(value(bytes(n.size), 94.))
                    .child(value(number(folder.files), 54.))
                    .child(value(number(folder.folders), 64.))
                    .child(share_cell(1., c.accent, c))
                    .child(date_cell(n.modified, c))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.menu(path.clone(), Target::Directory, event.position, window, cx)
                        }),
                    ),
            );
        }
        left = left.child(table);
        if d.can_show_more() {
            left = left.child(action("show-more", t("space.more"), cx, |this, cx| {
                if let Some(d) = &mut this.disk {
                    d.show_more();
                    cx.notify()
                }
            }));
        }
        let mut right = col()
            .flex_none()
            .border_1()
            .bg(c.bg)
            .rounded_md()
            .overflow_hidden()
            .border_color(c.border);
        if wide {
            right = right.w(relative(0.40)).border_l_1()
        } else {
            right = right.h(relative(0.41)).border_t_1()
        }
        let switches = row()
            .px_3()
            .h(px(35.))
            .flex_none()
            .child(
                tab("tree", t("btn.treemap"), !self.sun && d.stats.is_none(), c).on_click(
                    cx.listener(|this, _, _, cx| {
                        if let Some(d) = &mut this.disk {
                            d.stats = None
                        }
                        this.sun = false;
                        cx.notify()
                    }),
                ),
            )
            .child(
                tab("sun", t("btn.sunburst"), self.sun && d.stats.is_none(), c).on_click(
                    cx.listener(|this, _, _, cx| {
                        if let Some(d) = &mut this.disk {
                            d.stats = None
                        }
                        this.sun = true;
                        cx.notify()
                    }),
                ),
            )
            .when(!d.is_live(), |tabs| {
                tabs.child(
                    tab("stats", t("space.stats"), d.stats.is_some(), c)
                        .on_click(cx.listener(|this, _, _, cx| this.file_stats(cx))),
                )
            })
            .child(
                grow()
                    .text_right()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .child(location.clone()),
            );
        right = right.child(switches);
        let chart = match &d.stats {
            Some(Stats::Loading(_)) => div().p_3().child(t("menu.loading")).into_any_element(),
            Some(Stats::Ready(files, types)) => {
                let mut stats = col()
                    .id("file-statistics")
                    .flex_1()
                    .overflow_y_scroll()
                    .px_3()
                    .gap_1()
                    .text_size(px(13.))
                    .child(div().text_color(c.muted).child(t("label.disk_types")));
                for item in types {
                    stats = stats.child(
                        row()
                            .flex_none()
                            .child(grow().child(t(item.kind.i18n_key())))
                            .child(value(item.count.to_string(), 58.))
                            .child(value(bytes(item.logical_size), 106.)),
                    )
                }
                stats = stats.child(
                    div()
                        .mt_2()
                        .text_color(c.muted)
                        .child(t("label.disk_largest")),
                );
                for (i, file) in files.iter().enumerate() {
                    let path = file.path.clone();
                    let menu_path = path.clone();
                    stats = stats.child(
                        row()
                            .flex_none()
                            .h(px(26.))
                            .id(("largest", i))
                            .cursor_pointer()
                            .hover(move |r| r.bg(c.active))
                            .child(icon("file", c.muted))
                            .child(grow().child(file.name.clone()))
                            .child(value(bytes(file.logical_size), 106.))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    this.menu(
                                        menu_path.clone(),
                                        Target::File,
                                        event.position,
                                        window,
                                        cx,
                                    )
                                }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(d) = &this.disk
                                    && let Some(id) = d.tree.subtree(d.focus, &path)
                                {
                                    this.open_node(id, cx)
                                }
                            })),
                    )
                }
                stats.into_any_element()
            }
            None => self.chart(c, wide, cx),
        };
        right = right.child(chart);
        col()
            .flex_1()
            .px_3()
            .pb_2()
            .bg(c.panel)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(!wide, |d| d.flex_col())
                    .flex_1()
                    .min_h_0()
                    .child(left)
                    .child(right),
            )
            .into_any_element()
    }

    fn file_stats(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.disk else { return };
        if d.is_live() || d.stats.is_some() {
            return;
        }
        let tree = d.tree.unfiltered();
        let focus = d.focus;
        let opts = self.preset.disk_usage.clone();
        let generation = std::sync::Arc::new(());
        d.stats = Some(Stats::Loading(generation.clone()));
        let task = cx
            .background_executor()
            .spawn(async move { tree.file_stats(focus, 12, &opts) });
        cx.spawn(async move |weak, cx| {
            let (files, types) = task.await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(d) = &mut this.disk
                    && let Some(Stats::Loading(pending)) = &d.stats
                    && std::sync::Arc::ptr_eq(&generation, pending)
                {
                    d.stats = Some(Stats::Ready(files, types));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify()
    }

    fn directory_row(&self, i: usize, c: Colors, cx: &Context<Self>) -> AnyElement {
        let d = self.disk.as_ref().unwrap();
        let (id, depth) = d.rows[i];
        if d.is_group(i) {
            let (count, size) = d.groups[&id];
            return row()
                .id(("file-group", id))
                .when(self.group_selected && self.selected == Some(id), |r| {
                    r.bg(c.active)
                })
                .text_size(px(13.))
                .text_color(c.accent)
                .w_full()
                .h(px(29.))
                .pl(px(14. + depth.min(12) as f32 * 14.))
                .pr_3()
                .cursor_pointer()
                .hover(move |e| e.bg(c.panel))
                .child(icon(
                    if d.expanded_files.contains(&id) {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    c.muted,
                ))
                .child(icon("copy", c.accent))
                .child(grow().child(i18n::tf(
                    if count == 1 {
                        "space.file_group_one"
                    } else {
                        "space.file_group"
                    },
                    &[("n", &count.to_string())],
                )))
                .child(value(bytes(size), 94.))
                .child(value(count.to_string(), 54.))
                .child(value("", 64.))
                .child(share_cell(d.share(i), c.accent, c))
                .child(value("", 86.))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        if let Some(d) = &this.disk
                            && id != 0
                        {
                            this.group_selected = true;
                            this.selected = Some(id);
                            this.menu(d.path(id), Target::Group, event.position, window, cx)
                        }
                    }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.group_selected = true;
                    this.selected = Some(id);
                    if let Some(d) = &mut this.disk {
                        if !d.expanded_files.remove(&id) {
                            d.expanded_files.insert(id);
                        }
                        d.rows_changed();
                        cx.notify()
                    }
                }))
                .into_any_element();
        }
        let node = d.node(id);
        let folder = node.folder.as_ref();
        let ratio = d.share(i);
        let color = tint(
            d.parts
                .iter()
                .take_while(|p| p.ring == 0)
                .find(|p| p.id == id)
                .map_or(usize::MAX, |p| p.color),
        );
        let mut name = row()
            .flex_1()
            .min_w_0()
            .gap_1()
            .pl(px((depth.min(12) * 14) as f32));
        if folder.is_some_and(|f| !f.children.is_empty()) {
            name = name.child(
                div()
                    .id(("expand", id))
                    .cursor_pointer()
                    .p_1()
                    .child(icon(
                        if d.open.contains(&id) {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        c.muted,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(d) = &mut this.disk {
                            d.toggle(id);
                            cx.notify()
                        }
                    })),
            );
        } else {
            name = name.child(div().w(px(24.)).flex_none());
        }
        name = name
            .child(icon(
                if d.active() == Some(id) {
                    "loader-circle"
                } else if folder.is_some() {
                    "folder"
                } else {
                    "file"
                },
                color,
            ))
            .child(grow().child(node.name.to_string_lossy().into_owned()));
        row()
            .w_full()
            .id(("node", id))
            .h(px(29.))
            .px_3()
            .text_size(px(13.))
            .cursor_pointer()
            .when(d.active() == Some(id), |el| {
                el.bg(c.active).text_color(c.accent)
            })
            .when(!self.group_selected && self.selected == Some(id), |el| {
                el.bg(c.active)
            })
            .hover(move |el| el.bg(c.active))
            .child(name)
            .child(value(bytes(node.size), 94.))
            .child(
                value(folder.map(|f| number(f.files)).unwrap_or_default(), 54.).text_color(c.muted),
            )
            .child(
                value(folder.map(|f| number(f.folders)).unwrap_or_default(), 64.)
                    .text_color(c.muted),
            )
            .child(share_cell(ratio, color, c))
            .child(date_cell(node.modified, c))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.keyboard.focus(window, cx);
                this.open_node(id, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if let Some(d) = &this.disk {
                        let path = d.path(id);
                        this.group_selected = false;
                        this.selected = Some(id);
                        this.menu(
                            path,
                            if d.node(id).folder.is_some() {
                                Target::Directory
                            } else {
                                Target::File
                            },
                            event.position,
                            window,
                            cx,
                        )
                    }
                }),
            )
            .into_any_element()
    }
}
