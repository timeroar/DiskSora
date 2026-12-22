use super::*;
impl Desktop {
    pub(super) fn saved_panel(
        &self,
        shelf: bool,
        paths: &[PathBuf],
        c: Colors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut body = col()
            .flex_1()
            .id("library")
            .overflow_y_scroll()
            .p_4()
            .gap_2();
        if paths.is_empty() {
            body = body.child(t("menu.empty"))
        }
        for (i, p) in paths.iter().enumerate() {
            let item = p.clone();
            let remove = p.clone();
            body =
                body.child(
                    row()
                        .flex_none()
                        .py_1()
                        .border_b_1()
                        .border_color(c.border)
                        .child(
                            col()
                                .flex_1()
                                .child(
                                    div().truncate().font_weight(FontWeight::SEMIBOLD).child(
                                        p.file_name()
                                            .unwrap_or(p.as_os_str())
                                            .to_string_lossy()
                                            .into_owned(),
                                    ),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_color(c.muted)
                                        .text_size(px(12.))
                                        .child(p.display().to_string()),
                                ),
                        )
                        .child(button(("open-saved", i)).label(t("space.open")).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.sheet = None;
                                this.context_action(
                                    item.clone(),
                                    Target::File,
                                    "space.open",
                                    String::new(),
                                    cx,
                                )
                            }),
                        ))
                        .child(
                            button(("remove-saved", i))
                                .label(t("menu.remove"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.save_location(remove.clone(), shelf, true, cx)
                                })),
                        ),
                );
        }
        body.into_any_element()
    }
}
