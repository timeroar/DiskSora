use super::*;
use crate::{chart::tint, disk::Stats};
use component::{InteractiveElementExt as _, scroll::ScrollableElement};
mod lists;
mod settings;

const MIN_NAME: f32 = 164.;
const MAX_NAME: f32 = 900.;
const SIZE: f32 = 84.;
const FILES: f32 = 70.;
const FOLDERS: f32 = 66.;
const SHARE: f32 = 94.;
const DATE: f32 = 76.;
pub(in crate::ui) const PAD: f32 = 12.;
const GAP: f32 = 6.;
pub(in crate::ui) const FIXED: f32 = SIZE + FILES + FOLDERS + SHARE + DATE + 2. * PAD + 5. * GAP;

fn indent(depth: usize) -> Div {
    div()
        .flex_none()
        .w(px((depth.min(12) * 14) as f32))
        .max_w(relative(0.48))
}

fn tree_row() -> Div {
    row().w_full().px(px(PAD)).gap(px(GAP)).h(px(29.))
}

#[derive(Clone)]
struct ResizeName;
impl Render for ResizeName {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

struct NameTip {
    name: String,
    path: String,
    colors: Colors,
}
impl Render for NameTip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let width = f32::from(window.viewport_size().width).min(480.) - 32.;
        let lines = |s: &str| {
            wrap_path(s, (width / 9.) as usize)
                .map(|part| div().flex_none().child(part))
                .collect::<Vec<_>>()
        };
        col()
            .id("tree-tip")
            .overflow_y_scroll()
            .w(px(width))
            .max_h(window.viewport_size().height * 0.65)
            .p_3()
            .gap_1()
            .bg(c.bg)
            .border_1()
            .border_color(c.border)
            .rounded_md()
            .shadow_md()
            .text_size(px(13.))
            .text_color(c.text)
            .child(
                col()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .children(lines(&self.name)),
            )
            .when(self.path != self.name, |tip| {
                tip.child(
                    col()
                        .flex_none()
                        .text_color(c.muted)
                        .children(lines(&self.path)),
                )
            })
    }
}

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
    value(date, DATE).text_size(px(12.)).text_color(c.muted)
}
impl Desktop {
    // Only the share bar absorbs unused space when the user fixes the name width.
    fn share_column(&self, cell: Div) -> Div {
        cell.w(px(SHARE))
            .flex_none()
            .when(self.config.tree_name_width.is_some(), |el| el.flex_grow_1())
    }
    fn share_cell(&self, ratio: f32, color: Hsla, c: Colors) -> Div {
        let label = if ratio >= 1. {
            "100%".into()
        } else if ratio > 0. && ratio < 0.001 {
            "<0.1%".into()
        } else {
            format!("{:.1}%", ratio * 100.)
        };
        self.share_column(row())
            .child(div().flex_1().child(bar(ratio, color, c)))
            .child(value(label, 52.))
    }
    fn tree_name_cell(&self) -> Div {
        let cell = row().gap_1().min_w_0().overflow_hidden();
        match self.config.tree_name_width {
            Some(width) => cell.flex_none().w(px(width.clamp(MIN_NAME, MAX_NAME))),
            None => cell.flex_1(),
        }
    }

    fn tree_name_header(&self, label: String, c: Colors, cx: &Context<Self>) -> impl IntoElement {
        self.tree_name_cell()
            .h_full()
            .gap_0()
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<ResizeName>, _, cx| {
                let width = f32::from(e.event.position.x - e.bounds.origin.x) + 6.;
                this.config.tree_name_width = Some(width.clamp(MIN_NAME, MAX_NAME));
                cx.notify();
            }))
            .child(
                grow()
                    .id("sort-name")
                    .cursor_pointer()
                    .child(label)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(d) = &mut this.disk {
                            d.sort(Order::Name);
                            cx.notify();
                        }
                    })),
            )
            .child(
                div()
                    .id("tree-name-resize")
                    .h_full()
                    .w(px(12.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_col_resize()
                    .hover(move |s| s.bg(c.active))
                    .child(
                        div()
                            .w(px(2.))
                            .h(px(16.))
                            .rounded_sm()
                            .bg(c.muted.opacity(0.55)),
                    )
                    .on_drag(ResizeName, |_, _, _, cx| cx.new(|_| ResizeName))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            if event.click_count == 2 {
                                this.config.tree_name_width = None;
                                this.tree_scroll.set_offset(point(px(0.), px(0.)));
                                cx.notify();
                            }
                        }),
                    ),
            )
    }

    fn name_tip(&self, id: usize, cell: Div, c: Colors, cx: &Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        cell.id(("tree-name", id)).hoverable_tooltip(move |_, cx| {
            let (name, path) = weak
                .upgrade()
                .and_then(|view| {
                    let d = view.read(cx).disk.as_ref()?;
                    Some((
                        d.get(id)?.name.to_string_lossy().into_owned(),
                        d.path(id).display().to_string(),
                    ))
                })
                .unwrap_or_default();
            cx.new(|_| NameTip {
                name,
                path,
                colors: c,
            })
            .into()
        })
    }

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
        if d.picked.len() > 1 {
            head = head.child(div().text_color(c.accent).child(i18n::tf(
                "menu.selection",
                &[("n", &d.picked.len().to_string())],
            )));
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
            value(bytes(n.size), SIZE)
                .text_color(c.accent)
                .font_weight(FontWeight::SEMIBOLD),
        );
        let mut cols = tree_row()
            .bg(c.panel)
            .text_color(c.muted)
            .text_size(px(12.))
            .flex_none();
        for (i, (label, order, w)) in [
            ("col.name", Order::Name, 0.),
            ("space.logical", Order::Size, SIZE),
            ("space.files", Order::Count, FILES),
            ("space.folders", Order::Folders, FOLDERS),
            ("space.date", Order::Modified, DATE),
        ]
        .into_iter()
        .enumerate()
        {
            if order == Order::Modified {
                cols = cols
                    .child(self.share_column(div().text_right().truncate().child(t("space.share"))))
            }
            let suffix = if order == d.order {
                if d.reverse { " ↑" } else { " ↓" }
            } else {
                ""
            };
            if order == Order::Name {
                cols = cols.child(self.tree_name_header(format!("{}{suffix}", t(label)), c, cx));
                continue;
            }
            let cell = div().w(px(w)).text_right().flex_none();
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
            .child(head);
        let width = self
            .config
            .tree_name_width
            .unwrap_or(MIN_NAME)
            .clamp(MIN_NAME, MAX_NAME);
        let mut grid = col()
            .w_full()
            .min_w(px(width + FIXED))
            .h_full()
            .flex_none()
            .child(cols);
        if focus != 0 {
            let Some(folder) = n.folder.as_ref() else {
                return div().child(t("space.no_data")).into_any_element();
            };
            let path = current.clone();
            grid = grid.child(
                tree_row()
                    .id("tree-root")
                    .text_size(px(13.))
                    .flex_none()
                    .bg(c.active)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        self.name_tip(
                            focus,
                            self.tree_name_cell()
                                .child(icon("chart-pie", c.accent))
                                .child(grow().child(location.clone())),
                            c,
                            cx,
                        ),
                    )
                    .child(value(bytes(n.size), SIZE))
                    .child(value(number(folder.files), FILES))
                    .child(value(number(folder.folders), FOLDERS))
                    .child(self.share_cell(1., c.accent, c))
                    .child(date_cell(n.modified, c))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.menu(path.clone(), Target::Directory, event.position, window, cx)
                        }),
                    ),
            );
        }
        left = left.child(
            col()
                .flex_1()
                .child(
                    div()
                        .id("tree-columns")
                        .size_full()
                        .overflow_x_scroll()
                        .lock_scroll_axis()
                        .track_scroll(&self.tree_scroll)
                        .child(grid.child(table)),
                )
                .horizontal_scrollbar(&self.tree_scroll),
        );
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
            return tree_row()
                .id(("file-group", id))
                .when(self.group_selected && self.selected == Some(id), |r| {
                    r.bg(c.active)
                })
                .text_size(px(13.))
                .text_color(c.accent)
                .cursor_pointer()
                .hover(move |e| e.bg(c.panel))
                .child(
                    self.tree_name_cell()
                        .child(indent(depth))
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
                        ))),
                )
                .child(value(bytes(size), SIZE))
                .child(value(count.to_string(), FILES))
                .child(value("", FOLDERS))
                .child(self.share_cell(d.share(i), c.accent, c))
                .child(value("", DATE))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        if let Some(d) = &mut this.disk
                            && id != 0
                        {
                            d.picked.clear();
                            this.group_selected = true;
                            this.selected = Some(id);
                            let path = d.path(id);
                            this.menu(path, Target::Group, event.position, window, cx)
                        }
                    }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.group_selected = true;
                    this.selected = Some(id);
                    if let Some(d) = &mut this.disk {
                        d.picked.clear();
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
        let mut name = self.tree_name_cell().child(indent(depth));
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
        tree_row()
            .id(("node", id))
            .text_size(px(13.))
            .cursor_pointer()
            .when(d.active() == Some(id), |el| {
                el.bg(c.active).text_color(c.accent)
            })
            .when(d.picked.contains(&id), |el| el.bg(c.active))
            .hover(move |el| el.bg(c.active))
            .child(self.name_tip(id, name, c, cx))
            .child(value(bytes(node.size), SIZE))
            .child(
                value(folder.map(|f| number(f.files)).unwrap_or_default(), FILES)
                    .text_color(c.muted),
            )
            .child(
                value(
                    folder.map(|f| number(f.folders)).unwrap_or_default(),
                    FOLDERS,
                )
                .text_color(c.muted),
            )
            .child(self.share_cell(ratio, color, c))
            .child(date_cell(node.modified, c))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.keyboard.focus(window, cx);
                let ctrl = event.modifiers().control;
                if let Some(d) = &mut this.disk {
                    this.group_selected = false;
                    let double = !ctrl
                        && event.click_count() == 2
                        && this.selected == Some(id)
                        && d.picked.contains(&id);
                    this.selected = d.pick(id, ctrl, false);
                    if double && d.node(id).folder.is_some() {
                        this.open_node(id, cx)
                    } else {
                        cx.notify()
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if let Some(d) = &mut this.disk {
                        this.group_selected = false;
                        this.selected = d.pick(id, event.modifiers.control, true);
                        this.tree_menu(event.position, window, cx);
                    }
                }),
            )
            .into_any_element()
    }
}
