use super::*;

impl Desktop {
    pub(crate) fn remember_locations(&mut self) {
        let paths = &mut self.config.recent_paths;
        let times = &mut self.config.recent_scan_times;
        times.resize(paths.len(), String::new());
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        for p in self.preset.included.iter().rev() {
            if let Some(i) = paths.iter().position(|old| old == p) {
                paths.remove(i);
                times.remove(i);
            }
            paths.insert(0, p.clone());
            times.insert(0, now.clone());
        }
        paths.truncate(10);
        times.truncate(10);
    }

    pub(super) fn overview(&self, c: Colors, cx: &Context<Self>) -> AnyElement {
        let dark = cx.theme().is_dark();
        let card = |tool, key: &'static str, glyph: &'static str, light, night| {
            let tone: Hsla = rgb(if dark { night } else { light }).into();
            row()
                .id(("category", tool as usize))
                .flex_1()
                .min_w_0()
                .h(px(112.))
                .bg(c.bg)
                .border_1()
                .border_color(c.border)
                .rounded(px(14.))
                .px_4()
                .gap(px(14.))
                .cursor_pointer()
                .hover(move |el| el.border_color(tone))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(40.))
                        .rounded(px(12.))
                        .bg(tone.opacity(0.12))
                        .child(icon(glyph, tone).size(px(19.))),
                )
                .child(
                    col()
                        .flex_1()
                        .gap_1()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(17.))
                                .child(t(&format!("nav.{key}"))),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(c.muted)
                                .line_height(px(18.))
                                .max_h(px(36.))
                                .overflow_hidden()
                                .child(t(&format!("card.{key}.desc"))),
                        )
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tone)
                                .text_size(px(13.))
                                .child(title(tool)),
                        ),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.keyboard.focus(window, cx);
                    this.navigate(Page::Scan(tool), cx)
                }))
        };
        col()
            .id("overview-page")
            .flex_1()
            .bg(c.panel)
            .p_5()
            .gap(px(14.))
            .overflow_y_scroll()
            .child(
                div()
                    .text_size(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .child(t("app.start_title")),
            )
            .child(div().text_color(c.muted).child(t("app.start_sub")))
            .child(
                row()
                    .gap(px(14.))
                    .flex_none()
                    .child(card(Duplicates, "clean_dup", "copy", 0x007c78, 0x50cec0))
                    .child(card(
                        DiskUsage,
                        "free_space",
                        "chart-pie",
                        0x245bc3,
                        0x93c5fd,
                    )),
            )
            .child(
                row()
                    .gap(px(14.))
                    .flex_none()
                    .child(card(
                        BrokenFiles,
                        "repair",
                        "triangle-alert",
                        0xa14a0a,
                        0xfcd34d,
                    ))
                    .child(card(ExifRemover, "media", "inspector", 0x7441b8, 0xc4b5fd)),
            )
            .child(self.recent(c, cx))
            .into_any_element()
    }
    pub(super) fn recent(&self, c: Colors, cx: &Context<Self>) -> Div {
        let mut list = col().id("recent-list").overflow_y_scroll();
        if self.config.recent_paths.is_empty() {
            list = list.child(row().h(px(56.)).text_color(c.muted).child(t("task.recent")));
        }
        for (i, path) in self.config.recent_paths.iter().enumerate() {
            let path = path.clone();
            let stamp = self
                .config
                .recent_scan_times
                .get(i)
                .cloned()
                .unwrap_or_default();
            let reference = self.preset.reference.contains(&path);
            list = list.child(
                row()
                    .h(px(56.))
                    .flex_none()
                    .border_t_1()
                    .border_color(c.border)
                    .child(
                        col()
                            .flex_1()
                            .child(div().truncate().child(path.display().to_string()))
                            .when(!stamp.is_empty(), |el| {
                                el.child(div().text_color(c.muted).text_size(px(12.)).child(stamp))
                            }),
                    )
                    .child(
                        button(("rescan", i))
                            .label(t("btn.rescan"))
                            .disabled(self.running())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.running() {
                                    return;
                                }
                                let k = this.current().unwrap_or(this.last_tool);
                                this.navigate(Page::Scan(k), cx);
                                this.reset();
                                this.preset.included = vec![path.clone()];
                                this.start(cx)
                            })),
                    )
                    .child(
                        button(("ref", i))
                            .label(if reference {
                                format!("✓ {}", t("btn.set_ref"))
                            } else {
                                t("btn.set_ref")
                            })
                            .disabled(self.running() || reference)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(path) = this.config.recent_paths.get(i).cloned() {
                                    this.preset.reference = vec![path];
                                    this.reset();
                                    cx.notify()
                                }
                            })),
                    )
                    .child(
                        button(("forget", i))
                            .label(t("btn.remove_recent"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if i < this.config.recent_paths.len() {
                                    this.config.recent_paths.remove(i);
                                    if i < this.config.recent_scan_times.len() {
                                        this.config.recent_scan_times.remove(i);
                                    }
                                    if this.demo_dir.is_none() {
                                        this.save(cx)
                                    } else {
                                        cx.notify()
                                    }
                                }
                            })),
                    ),
            );
        }
        col()
            .bg(c.bg)
            .rounded(px(12.))
            .border_1()
            .border_color(c.border)
            .px_4()
            .pb_2()
            .min_h(px(110.))
            .child(
                row()
                    .flex_none()
                    .h(px(44.))
                    .child(
                        grow()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(15.))
                            .child(t("label.recent")),
                    )
                    .when(!self.config.recent_paths.is_empty(), |el| {
                        el.child(
                            div()
                                .text_color(c.muted)
                                .text_size(px(13.))
                                .child(t("label.actions")),
                        )
                    }),
            )
            .child(list)
    }
}
