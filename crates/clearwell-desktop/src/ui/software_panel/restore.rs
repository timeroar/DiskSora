use super::*;
use crate::software::RestorePicker;
use clearwell_uninstall::ops::ItemKind;

fn kind_label(kind: ItemKind) -> (&'static str, &'static str) {
    match kind {
        ItemKind::Path => ("folder", "batch.path"),
        ItemKind::RegistryKey => ("library", "batch.key"),
        ItemKind::RegistryValue => ("documents", "batch.value"),
        ItemKind::Service => ("applications", "batch.service"),
        ItemKind::Task => ("history", "batch.task"),
    }
}

impl Desktop {
    fn change_picker(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut RestorePicker)) {
        if let Some(p) = self.apps.dialog.as_mut().and_then(|d| d.picker.as_mut()) {
            change(p);
            cx.notify();
        }
    }

    fn mark_restore(&mut self, i: usize, cx: &mut Context<Self>) {
        self.change_picker(cx, |p| {
            if !p.review && !p.selected.remove(&i) {
                p.selected.insert(i);
            }
        });
    }

    pub(super) fn restore_dialog(
        &self,
        label: &str,
        p: &RestorePicker,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let review = p.review;
        let count = p.items.len();
        let selected = p.selected.len();
        let all = count == selected;
        let subset = review.then(|| p.selected.iter().copied().collect::<Vec<_>>());
        let list = uniform_list(
            if review {
                "restore-review"
            } else {
                "restore-items"
            },
            if review { selected } else { count },
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(p) = this.apps.dialog.as_ref().and_then(|d| d.picker.as_ref()) else {
                    return vec![];
                };
                range
                    .filter_map(|pos| {
                        let i = match &subset {
                            Some(ids) => *ids.get(pos)?,
                            None => pos,
                        };
                        let (kind, path) = p.items.get(i)?;
                        let (glyph, key) = kind_label(*kind);
                        let name = path
                            .rsplit(['\\', '/'])
                            .next()
                            .filter(|n| !n.is_empty())
                            .unwrap_or(path);
                        let tip = path.clone();
                        let copy = path.clone();
                        let checked = p.selected.contains(&i);
                        let mut line = row()
                            .id(("restore-item", i))
                            .w_full()
                            .h(px(52.))
                            .px_4()
                            .border_b_1()
                            .border_color(c.border)
                            .tooltip(move |_, cx| cx.new(|_| FileTip(tip.clone(), c)).into());
                        if !review {
                            line = line
                                .cursor_pointer()
                                .when(checked, |d| d.bg(c.active))
                                .hover(move |d| d.bg(c.active))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.mark_restore(i, cx)),
                                )
                                .child(
                                    component::checkbox::Checkbox::new(("restore-check", i))
                                        .checked(checked)
                                        .on_click(cx.listener(move |this, _: &bool, _, cx| {
                                            cx.stop_propagation();
                                            this.mark_restore(i, cx);
                                        })),
                                );
                        }
                        Some(
                            line.child(
                                svg()
                                    .path(format!("menu/{glyph}.svg"))
                                    .size(px(17.))
                                    .flex_none()
                                    .text_color(c.accent),
                            )
                            .child(
                                col()
                                    .flex_1()
                                    .child(
                                        div()
                                            .truncate()
                                            .line_height(px(20.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(name.to_owned()),
                                    )
                                    .when(name != path, |d| {
                                        d.child(
                                            div()
                                                .text_size(px(12.))
                                                .truncate()
                                                .line_height(px(18.))
                                                .text_color(c.muted)
                                                .child(path.clone()),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_color(c.muted)
                                    .text_size(px(12.))
                                    .flex_none()
                                    .child(tr(key)),
                            )
                            .child(
                                button(("restore-copy", i))
                                    .ghost()
                                    .child(icon("copy", c.muted))
                                    .tooltip(tr("batch.copy"))
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy.clone(),
                                        ));
                                    }),
                            ),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .w_full()
        .flex_1()
        .min_h_0();
        let title = tr(if review {
            "batch.confirm_selected"
        } else {
            "batch.inspect"
        });
        let label_tip = label.to_string();
        let header = col()
            .flex_none()
            .px_4()
            .h(px(80.))
            .justify_center()
            .gap_1()
            .child(
                row()
                    .child(
                        svg()
                            .path("menu/archive.svg")
                            .size(px(19.))
                            .text_color(c.accent),
                    )
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(grow())
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(format!("#{}", p.batch_id)),
                    ),
            )
            .child(
                div()
                    .truncate()
                    .id("batch-label")
                    .text_color(c.muted)
                    .child(label.to_string())
                    .tooltip(move |_, cx| cx.new(|_| FileTip(label_tip.clone(), c)).into()),
            );
        let mut bar = row()
            .px_4()
            .h(px(44.))
            .flex_none()
            .bg(c.panel)
            .border_y_1()
            .border_color(c.border);
        if !review {
            bar = bar.child(
                component::checkbox::Checkbox::new("restore-all")
                    .checked(all)
                    .label(tr(if all { "clear" } else { "all" }))
                    .on_click(cx.listener(move |this, _: &bool, _, cx| {
                        this.change_picker(cx, |p| {
                            p.selected.clear();
                            if !all {
                                p.selected.extend(0..count);
                            }
                        })
                    })),
            );
        } else {
            bar = bar
                .child(icon("triangle-alert", rgb(0xd99130).into()))
                .child(grow().child(tr("batch.conflict")));
        }
        bar = bar
            .child(div().flex_1())
            .child(div().text_color(c.accent).flex_none().child(format!(
                "{}{} / {}{}",
                tr("selected"),
                selected,
                count,
                tr("items")
            )));
        let mut footer = row()
            .bg(c.panel)
            .border_t_1()
            .border_color(c.border)
            .flex_none()
            .px_4()
            .h(px(56.));
        if review {
            footer = footer
                .child(grow())
                .child(action("back-restore", tr("batch.back"), cx, |this, cx| {
                    this.change_picker(cx, |p| p.review = false)
                }))
                .child(primary(
                    "confirm-restore",
                    format!("{} ({selected})", tr("batch.confirm_selected")),
                    cx,
                    |this, cx| this.answer_software(true, cx),
                ));
        } else {
            footer = footer
                .child(
                    grow()
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .child(tr("batch.conflict")),
                )
                .child(action("close-restore", t("btn.close"), cx, |this, cx| {
                    this.answer_software(false, cx)
                }))
                .child(
                    primary(
                        "review-restore",
                        tr("batch.restore_selected"),
                        cx,
                        |this, cx| this.change_picker(cx, |p| p.review = true),
                    )
                    .disabled(selected == 0),
                );
        }
        let rows = if review { selected } else { count };
        let available = window.viewport_size().height - px(48.);
        let visible = (1..=rows.clamp(1, 8))
            .rev()
            .find(|n| px(182. + 52. * *n as f32) <= available)
            .unwrap_or(1);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(black().opacity(0.32))
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                col()
                    .w((window.viewport_size().width - px(56.)).min(px(790.)))
                    .h(available.min(px(182. + 52. * visible as f32)))
                    .bg(c.bg)
                    .rounded_lg()
                    .shadow_lg()
                    .overflow_hidden()
                    .border_1()
                    .border_color(c.border)
                    .child(header)
                    .child(bar)
                    .child(list)
                    .child(footer),
            )
    }
}
