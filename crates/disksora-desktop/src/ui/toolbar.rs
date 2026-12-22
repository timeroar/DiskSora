use super::*;
use component::menu::{DropdownMenu, PopupMenuItem};
use disksora_engine::config::SUPPORTED_LANGS;

pub(super) fn item(
    owner: &WeakEntity<Desktop>,
    label: String,
    f: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> PopupMenuItem {
    let weak = owner.clone();
    PopupMenuItem::new(label).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| {
            f(this, window, cx);
            cx.notify()
        });
    })
}

impl Desktop {
    pub(super) fn language_menu(&self, id: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let code = self.config.language.clone();
        button(id)
            .label(i18n::lang_display_name(&code))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, window, _| {
                menu = menu
                    .scrollable(true)
                    .max_h(window.viewport_size().height - px(60.));
                for &lang in SUPPORTED_LANGS {
                    menu = menu.item(
                        item(
                            &owner,
                            i18n::lang_display_name(lang).to_string(),
                            move |this, _, cx| {
                                this.config.language = lang.into();
                                i18n::set_language(lang);
                                this.save(cx);
                            },
                        )
                        .checked(lang == code),
                    );
                }
                menu
            })
    }
    pub(in crate::ui) fn select_menu(
        &self,
        tool: ToolKind,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let owner = cx.weak_entity();
        button("select-menu")
            .label(t("btn.select_menu"))
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, _| {
                menu.min_w(px(200.))
                    .item(item(&owner, t("menu.select_invert"), move |this, _, _| {
                        if let Some(r) = this.results.get_mut(&tool) {
                            for i in 0..r.rows.len() {
                                r.toggle(i)
                            }
                        }
                    }))
                    .item(item(
                        &owner,
                        t("menu.select_cleanable"),
                        move |this, _, _| {
                            if let Some(r) = this.results.get_mut(&tool) {
                                r.suggest(KeepRule::Suggested);
                                if matches!(r.data.as_deref(), Some(ToolResult::Flat { .. })) {
                                    for i in 0..r.rows.len() {
                                        r.toggle(i)
                                    }
                                }
                            }
                        },
                    ))
                    .item(item(&owner, t("menu.select_clear"), move |this, _, _| {
                        if let Some(r) = this.results.get_mut(&tool) {
                            r.clear()
                        }
                    }))
            })
    }
    pub(in crate::ui) fn sort_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let selected = self.sort;
        button("sort-menu")
            .label(t("btn.sort_menu"))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(180.));
                for (key, order) in [
                    ("menu.sort_name", Order::Name),
                    ("menu.sort_size", Order::Size),
                    ("menu.sort_date", Order::Modified),
                ] {
                    menu = menu.item(
                        item(&owner, t(key), move |this, _, _| {
                            this.sort = (this.sort != Some(order)).then_some(order);
                            this.filter()
                        })
                        .checked(selected == Some(order)),
                    )
                }
                menu
            })
    }
    pub(in crate::ui) fn rule_menu(
        &self,
        tool: ToolKind,
        grouped: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let owner = cx.weak_entity();
        let label = t(disksora_engine::selection::keep_rule_label_key(self.keep));
        button("rule-menu")
            .label(t("btn.rule_menu"))
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, _| {
                menu.min_w(px(220.))
                    .label(label.clone())
                    .item(
                        item(&owner, t("menu.cycle_rule"), |this, _, _| {
                            this.keep = disksora_engine::selection::next_keep_rule(this.keep);
                            this.status =
                                t(disksora_engine::selection::keep_rule_label_key(this.keep))
                        })
                        .disabled(!grouped),
                    )
                    .item(
                        item(&owner, t("menu.apply_rule"), move |this, _, _| {
                            if let Some(r) = this.results.get_mut(&tool) {
                                r.suggest(this.keep)
                            }
                        })
                        .disabled(!grouped),
                    )
                    .item(item(&owner, t("menu.custom_select"), |this, window, cx| {
                        this.edit(Section::Select, window, cx)
                    }))
            })
    }
    fn presets_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let names: Vec<_> = self
            .config
            .presets
            .iter()
            .map(|p| (p.name.clone(), p.included.is_empty()))
            .collect();
        let selected = self.active_preset();
        button("presets")
            .label(t("btn.presets_menu"))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, window, _| {
                menu = menu
                    .min_w(px(235.))
                    .max_h(window.viewport_size().height - px(72.))
                    .scrollable(true);
                for (index, (name, empty)) in names.iter().enumerate() {
                    menu = menu.item(
                        item(&owner, name.clone(), move |this, _, _| {
                            if let Some(p) = this.config.presets.get(index) {
                                this.activate_preset(p.clone());
                            }
                        })
                        .checked(Some(index) == selected)
                        .disabled(*empty),
                    );
                }
                if !names.is_empty() {
                    menu = menu.separator();
                }
                menu.item(item(&owner, t("prefs.new"), |this, window, cx| {
                    this.edit(Section::Preset(None), window, cx)
                }))
                .item(item(&owner, t("prefs.manage"), |this, window, cx| {
                    this.navigate(Page::Settings, cx);
                    this.select_settings("presets", window, cx);
                }))
                .item(item(&owner, t("prefs.reset_scope"), |this, _, _| {
                    this.activate_preset(Preset::default());
                }))
            })
    }
    fn drive_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let volumes = self.volumes.clone();
        button("drives")
            .label(t("space.drive"))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, window, _| {
                menu = menu
                    .min_w(px(230.))
                    .scrollable(true)
                    .max_h(window.viewport_size().height - px(90.));
                for (path, name, total, _) in &volumes {
                    let p = path.clone();
                    menu = menu.item(item(
                        &owner,
                        format!("{}  {name}   {}", p.display(), bytes(*total)),
                        move |this, _, cx| this.location(p.clone(), cx),
                    ))
                }
                menu.separator()
                    .item(item(&owner, t("space.choose"), |this, _, cx| {
                        this.browse(cx)
                    }))
            })
    }
    fn disk_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let has_parent = self.disk.as_ref().is_some_and(|d| d.root != d.focus);
        button("disk-more")
            .label(t("btn.more_actions"))
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, _| {
                menu.min_w(px(220.))
                    .item(
                        item(&owner, t("opt.zoom_out"), |this, _, cx| {
                            this.up_directory(cx)
                        })
                        .disabled(!has_parent),
                    )
                    .item(item(&owner, t("btn.save_snap"), |this, _, cx| {
                        this.snapshot(false, cx)
                    }))
                    .item(item(&owner, t("btn.compare_snap"), |this, _, cx| {
                        this.snapshot(true, cx)
                    }))
                    .item(item(&owner, t("btn.find_duplicates"), |this, _, cx| {
                        if let Some(d) = &this.disk {
                            let path = (d.focus != 0).then(|| d.path(d.focus));
                            this.navigate(Page::Scan(Duplicates), cx);
                            if let Some(path) = path {
                                this.location(path, cx)
                            }
                            this.start(cx)
                        }
                    }))
            })
    }
    pub(in crate::ui) fn up_directory(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = &self.disk
            && d.focus != d.root
        {
            self.open_node(d.node(d.focus).parent, cx)
        }
    }
    pub(super) fn scan_bar(&self, tool: ToolKind, c: Colors, cx: &Context<Self>) -> Div {
        let disk = matches!(tool, DiskUsage | BigFiles);
        let tree = tool == DiskUsage || (tool == BigFiles && self.show_tree);
        let path = self
            .preset
            .included
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("   ");
        let mut first = row().flex_none().h(px(39.));
        if disk && !self.running() {
            first = first.child(self.drive_menu(cx));
        }
        first = first.child(
            row()
                .id("location")
                .flex_1()
                .min_w_0()
                .px_2()
                .h(px(CONTROL_HEIGHT))
                .rounded_md()
                .bg(c.bg)
                .border_1()
                .border_color(c.border)
                .when(!self.running(), |d| {
                    d.cursor_pointer().hover(move |d| d.border_color(c.accent))
                })
                .child(icon("folder", c.muted))
                .child(
                    grow()
                        .when(path.is_empty(), |d| d.text_color(c.muted))
                        .child(if path.is_empty() {
                            t("scan.placeholder")
                        } else {
                            path
                        }),
                )
                .when(tool == BigFiles && !tree, |d| {
                    let summary = {
                        let p = &self.preset;
                        let mut info = vec![format!(
                            "{} · {}",
                            t(if p.big_mode.eq_ignore_ascii_case("smallest") {
                                "mark.big_smallest"
                            } else {
                                "mark.big_biggest"
                            }),
                            p.big_count
                        )];
                        if p.min_size > 1 {
                            info.push(format!("≥ {}", bytes(p.min_size)));
                        }
                        if p.max_size < u64::MAX {
                            info.push(format!("≤ {}", bytes(p.max_size)));
                        }
                        for (label, values) in [
                            ("label.allow_ext", &p.allowed_extensions),
                            ("label.deny_ext", &p.excluded_extensions),
                        ] {
                            if !values.is_empty() {
                                info.push(format!("{} {}", t(label), values.join(", ")));
                            }
                        }
                        info.join("    ·    ")
                    };
                    d.child(
                        div()
                            .max_w(relative(0.48))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .child(summary),
                    )
                })
                .on_click(
                    cx.listener(|this, _, window, cx| this.edit(Section::Filters, window, cx)),
                ),
        );
        if !self.running() {
            let icons = self.config.toolbar_icons_only;
            let label = if icons {
                "…".into()
            } else {
                t("scan.folder")
            };
            let scan_label = t(if disk {
                "space.analyze"
            } else {
                "btn.start_scan"
            });
            first = first
                .child(
                    action("browse", label, cx, Self::browse)
                        .when(icons, |d| d.tooltip(t("scan.folder"))),
                )
                .child(
                    button("scan")
                        .disabled(self.needs_ffmpeg() && !self.ffmpeg.available)
                        .primary()
                        .child(
                            row()
                                .child(icon("play", rgb(0xffffff).into()))
                                .when(!icons, |d| d.child(scan_label.clone())),
                        )
                        .when(icons, |d| d.tooltip(scan_label))
                        .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
                );
        }
        let mut bar = col()
            .flex_none()
            .px_4()
            .py_1()
            .bg(c.panel)
            .border_b_1()
            .border_color(c.border)
            .child(first);
        if let Some(job) = &self.job
            && tree
            && job.tool.is_free_space()
        {
            bar = bar.child(
                row()
                    .flex_none()
                    .h(px(28.))
                    .child(grow().text_size(px(12.)).text_color(c.muted).child(t(
                        if job.mft_denied {
                            "stage.mft-denied"
                        } else {
                            "space.help"
                        },
                    )))
                    .when_some(job.progress.as_ref().filter(|e| e.total > 0), |el, e| {
                        el.child(div().w(px(160.)).child(super::bar(
                            e.processed as f32 / e.total as f32,
                            c.accent,
                            c,
                        )))
                    }),
            );
        }
        bar
    }

    pub(super) fn scan_header(&self, top: Div, tool: ToolKind, cx: &Context<Self>) -> Div {
        if self.running() {
            return top;
        }
        let tree = tool == DiskUsage || (tool == BigFiles && self.show_tree);
        top.child(grow())
            .child(self.option_button("filters", Section::Filters, "scan.filter", cx))
            .when(
                !matches!(tool, EmptyFolders | BadExtensions | InvalidSymlinks),
                |d| {
                    d.child(self.option_button("options", Section::Tool(tool), "btn.tool_opts", cx))
                },
            )
            .child(self.presets_menu(cx))
            .when(tree && self.disk.is_some(), |d| d.child(self.disk_menu(cx)))
            .when(self.results.contains_key(&tool), |d| {
                d.child(action("export", t("btn.export"), cx, Self::export))
            })
    }
}
