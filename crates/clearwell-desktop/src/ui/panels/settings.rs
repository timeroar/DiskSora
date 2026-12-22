use super::*;
use component::checkbox::Checkbox;

fn group(symbol: &str, key: &str, c: Colors) -> Div {
    col()
        .flex_none()
        .bg(c.bg)
        .border_1()
        .border_color(c.border)
        .rounded_lg()
        .px_4()
        .pt_3()
        .pb_3()
        .gap_2()
        .child(
            row()
                .flex_none()
                .pb_2()
                .border_b_1()
                .border_color(c.border)
                .child(icon(symbol, c.accent))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(t(key))),
        )
}

fn setting(key: &str, control: impl IntoElement, c: Colors) -> Div {
    row()
        .min_w_0()
        .flex_none()
        .min_h(px(28.))
        .child(
            div()
                .w(px(116.))
                .flex_none()
                .text_color(c.muted)
                .child(t(key)),
        )
        .child(control)
}

fn check(
    id: &'static str,
    key: &str,
    on: bool,
    cx: &Context<Desktop>,
    set: fn(&mut Desktop, bool),
) -> Checkbox {
    Checkbox::new(id)
        .label(t(key))
        .checked(on)
        .on_click(cx.listener(move |this, value: &bool, _, cx| {
            if !this.running() {
                set(this, *value);
                cx.notify();
            }
        }))
}

impl Desktop {
    pub(crate) fn advanced_open(&self) -> bool {
        self.page == Page::Settings
            && matches!(
                &self.sheet,
                Some(Sheet::Edit(options::Editor {
                    section: Section::General,
                    ..
                }))
            )
    }
    pub(crate) fn select_settings(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == "advanced" && self.running() {
            return;
        }
        self.sheet = None;
        self.settings_tab = match id {
            "advanced" => {
                self.edit(Section::General, window, cx);
                SettingsTab::Basic
            }
            "presets" => SettingsTab::Presets,
            "cache" => SettingsTab::Maintenance,
            #[cfg(windows)]
            "software" => {
                if self.apps.prefs.is_none() {
                    self.open_software_preferences(window, cx);
                }
                if self.apps.prefs.is_some() {
                    SettingsTab::Software
                } else {
                    SettingsTab::Basic
                }
            }
            _ => SettingsTab::Basic,
        };
        cx.notify()
    }
    pub(in crate::ui) fn settings(&self, c: Colors, wide: bool, cx: &Context<Self>) -> AnyElement {
        let mut tabs = row()
            .flex_none()
            .flex_wrap()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(c.border);
        let active = if self.advanced_open() {
            "advanced"
        } else {
            match self.settings_tab {
                SettingsTab::Basic => "basic",
                SettingsTab::Presets => "presets",
                SettingsTab::Maintenance => "cache",
                SettingsTab::Software => "software",
            }
        };
        for (i, (id, key)) in [
            ("basic", "prefs.basic"),
            ("advanced", "dash.advanced"),
            ("presets", "prefs.presets"),
            ("cache", "prefs.maintenance"),
            #[cfg(windows)]
            ("software", "prefs.software"),
        ]
        .into_iter()
        .enumerate()
        {
            tabs = tabs.child(
                tab(("settings-tab", i), t(key), active == id, c)
                    .when(id == "advanced" && self.running(), |d| d.opacity(0.45))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if active != id {
                            this.select_settings(id, window, cx);
                        }
                    })),
            );
        }
        let page = col().flex_1().min_h_0().child(tabs);
        if self.advanced_open()
            && let Some(Sheet::Edit(editor)) = &self.sheet
        {
            return page.child(self.editor(editor, c, cx)).into_any_element();
        }
        #[cfg(windows)]
        if self.settings_tab == SettingsTab::Software
            && let Some(p) = &self.apps.prefs
        {
            return page
                .child(self.software_preferences(p, c, cx))
                .into_any_element();
        }
        let mut content = col().w_full().max_w(px(920.)).flex_none().gap_3();
        match self.settings_tab {
            SettingsTab::Presets if self.running() => content = content.child(t("prefs.wait")),
            SettingsTab::Presets => {
                let column = || {
                    col()
                        .min_w_0()
                        .gap_3()
                        .when(wide, |d| d.flex_1())
                        .when(!wide, |d| d.flex_none())
                };
                let left = column().child(self.scan_settings(c, cx));
                let mut right = column();
                right = right.child(self.match_settings(c, cx)).child(
                    group("play", "nav.media", c)
                        .child(setting(
                            "tool.similar_images",
                            check(
                                "ignore-size",
                                "opt.ignore_same_size",
                                self.preset.similar_images.exclude_same_size,
                                cx,
                                |this, v| {
                                    this.preset.similar_images.exclude_same_size = v;
                                    this.reset();
                                },
                            ),
                            c,
                        ))
                        .child(setting(
                            "tool.exif_remover",
                            check(
                                "overwrite-exif",
                                "opt.override_file",
                                self.preset.exif.overwrite,
                                cx,
                                |this, v| this.preset.exif.overwrite = v,
                            ),
                            c,
                        ))
                        .child(setting(
                            "tool.video_optimizer",
                            check(
                                "overwrite-video",
                                "opt.override_file",
                                self.preset.video_optimizer.overwrite,
                                cx,
                                |this, v| this.preset.video_optimizer.overwrite = v,
                            ),
                            c,
                        )),
                );
                content = content
                    .max_w(px(1280.))
                    .child(self.preset_settings(c, cx))
                    .child(
                        col()
                            .gap_3()
                            .when(wide, |d| d.flex_row().items_start())
                            .child(left)
                            .child(right),
                    );
            }
            SettingsTab::Maintenance => content = content.child(self.maintenance(c, cx)),
            _ => content = content.child(self.basic_settings(c, cx)),
        }
        page.child(
            col()
                .id(("preferences", self.settings_tab as usize))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .bg(c.panel)
                .p_4()
                .child(content),
        )
        .into_any_element()
    }
    fn basic_settings(&self, c: Colors, cx: &Context<Self>) -> Div {
        let mut modes = segments(c);
        for (i, (mode, key)) in [
            (None, "prefs.system"),
            (Some(false), "prefs.light"),
            (Some(true), "prefs.dark"),
        ]
        .into_iter()
        .enumerate()
        {
            modes = modes.child(tab(("mode", i), t(key), self.dark == mode, c).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.dark = mode;
                    this.config.dark_theme = mode.unwrap_or(false);
                    this.save(cx);
                    cx.notify()
                }),
            ));
        }
        let interface = group("settings", "prefs.interface", c)
            .child(setting(
                "label.language",
                self.language_menu("settings-language", cx),
                c,
            ))
            .child(setting("prefs.theme", modes, c));

        let mut palette = row().flex_wrap();
        for (i, (color, _, _, _)) in PALETTE.iter().copied().enumerate() {
            palette = palette.child(
                row()
                    .id(("accent", i))
                    .size(px(26.))
                    .justify_center()
                    .rounded_full()
                    .bg(rgb(color))
                    .cursor_pointer()
                    .hover(|d| d.opacity(0.82))
                    .when(self.config.accent_index.min(PALETTE.len() - 1) == i, |d| {
                        d.child(icon("circle-check", rgb(0xffffff).into()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.config.accent_index = i;
                        this.save(cx)
                    })),
            );
        }
        col()
            .flex_none()
            .gap_3()
            .child(interface.child(setting("prefs.accent", palette, c)))
            .child(
                group("info", "prefs.about", c)
                    .child(
                        row()
                            .flex_wrap()
                            .child(grow().child(format!(
                                "{}  ·  {}",
                                dupclean_engine::product_info(),
                                t(if self.config.portable_root.is_some() {
                                    "update.portable"
                                } else {
                                    "update.installed"
                                })
                            )))
                            .child(action("help", t("nav.help"), cx, |this, cx| {
                                this.sheet = Some(Sheet::Help);
                                cx.notify()
                            }))
                            .child(
                                primary("update", t("update.check"), cx, Self::check_update)
                                    .disabled(self.running()),
                            ),
                    )
                    .child(repository_links(c, cx)),
            )
    }

    fn change_cache(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        let mut cfg = self.config.clone();
        cfg.cache_override = path;
        let dir = cfg.cache_dir();
        let result = (|| -> anyhow::Result<()> {
            std::fs::create_dir_all(&dir)?;
            tempfile::tempfile_in(&dir)?;
            crate::preferences::save(&cfg, self.dark)
        })();
        match result {
            Ok(()) => {
                self.config = cfg;
                dupclean_engine::set_cache_override(dir.clone());
                self.status = format!("✓  {}", dir.display());
            }
            Err(e) => self.status = format!("{}  {e}", dir.display()),
        }
        cx.notify();
    }
    fn maintenance(&self, c: Colors, cx: &Context<Self>) -> Div {
        let dir = self.config.cache_dir().display().to_string();
        col()
            .flex_none()
            .gap_3()
            .child(
                group("hard-drive", "prefs.cache", c)
                    .child(
                        row()
                            .flex_wrap()
                            .child(
                                grow()
                                    .id("cache-dir")
                                    .tooltip({
                                        let tip = dir.clone();
                                        move |_, cx| cx.new(|_| FileTip(tip.clone(), c)).into()
                                    })
                                    .child(dir),
                            )
                            .child(action("open-cache", t("btn.open_cache"), cx, |this, cx| {
                                this.open_folder(&this.config.cache_dir(), cx)
                            }))
                            .child(
                                action("cache-default", t("prefs.default"), cx, |this, cx| {
                                    this.change_cache(None, cx)
                                })
                                .disabled(self.running() || self.config.cache_override.is_none()),
                            )
                            .child(
                                primary("cache-browse", t("prefs.choose"), cx, |this, cx| {
                                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                        this.change_cache(Some(dir), cx);
                                    }
                                })
                                .disabled(self.running()),
                            ),
                    )
                    .child(div().text_color(c.muted).child(t("prefs.cache_hint"))),
            )
            .child(
                group("settings", "prefs.maintenance", c)
                    .child(
                        row()
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(c.muted)
                                    .child(t("prefs.config_hint")),
                            )
                            .child(action(
                                "open-config",
                                t("btn.open_config"),
                                cx,
                                |this, cx| this.open_folder(&this.config.config_dir(), cx),
                            )),
                    )
                    .child(self.services(c, cx)),
            )
    }
    fn scan_settings(&self, c: Colors, cx: &Context<Self>) -> Div {
        let mut panel = group("folder", "prefs.scope", c)
            .child(div().text_color(c.muted).child(t("prefs.scope_hint")));
        for (key, paths) in [
            ("label.scan_path", &self.preset.included),
            ("label.exclude", &self.preset.excluded),
            ("label.reference", &self.preset.reference),
        ] {
            let mut line = row()
                .id(key)
                .flex_1()
                .min_w_0()
                .cursor_pointer()
                .rounded_md()
                .px_2()
                .h(px(28.))
                .bg(c.panel)
                .hover(move |d| d.bg(c.active))
                .on_click(
                    cx.listener(|this, _, window, cx| this.edit(Section::Filters, window, cx)),
                );
            line = match paths.first() {
                Some(path) => line
                    .child(grow().child(path.display().to_string()))
                    .when(paths.len() > 1, |d| {
                        d.child(format!("+{}", paths.len() - 1))
                    }),
                None => line.child(grow().text_color(c.muted).child(t("prefs.empty"))),
            };
            panel = panel.child(setting(key, line.child(icon("chevron-right", c.muted)), c));
        }
        panel
            .child(row().flex_wrap().gap_3().py_1().child(check(
                "recursive",
                "filter.recursive",
                self.preset.recursive,
                cx,
                |this, v| {
                    this.preset.recursive = v;
                    this.reset()
                },
            )))
            .child(
                row()
                    .flex_wrap()
                    .child(self.option_button("edit-paths", Section::Filters, "prefs.edit", cx))
                    .child(action(
                        "reset-scope",
                        t("prefs.reset_scope"),
                        cx,
                        |this, cx| {
                            this.activate_preset(Preset::default());
                            cx.notify()
                        },
                    )),
            )
    }

    fn match_settings(&self, c: Colors, cx: &Context<Self>) -> Div {
        use dupclean_engine::{DuplicateMethod as Method, HashAlgorithm as Hash};
        let mut methods = segments(c);
        for (i, (method, key)) in [
            (Method::Hash, "hash"),
            (Method::Name, "name"),
            (Method::Size, "size"),
            (Method::SizeAndName, "size_and_name"),
        ]
        .into_iter()
        .enumerate()
        {
            methods = methods.child(
                tab(
                    ("method", i),
                    t(&format!("combo.dup_method.{key}")),
                    self.preset.duplicate.method == method,
                    c,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.preset.duplicate.method = method;
                    this.reset();
                    cx.notify();
                })),
            );
        }
        let mut hashes = segments(c);
        for (i, (hash, name)) in [
            (Hash::Blake3, "BLAKE3"),
            (Hash::Xxh3, "XXH3"),
            (Hash::Crc32, "CRC32"),
        ]
        .into_iter()
        .enumerate()
        {
            hashes = hashes.child(
                tab(
                    ("hash", i),
                    name,
                    self.preset.duplicate.hash_algo == hash,
                    c,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.preset.duplicate.hash_algo = hash;
                    this.reset();
                    cx.notify();
                })),
            );
        }
        group("copy", "tool.duplicates", c)
            .child(setting("label.dup_method", methods, c))
            .child(setting("label.dup_hash", hashes, c))
            .child(setting(
                "col.name",
                check(
                    "case-sensitive",
                    "label.name_case",
                    self.preset.duplicate.case_sensitive_name,
                    cx,
                    |this, v| {
                        this.preset.duplicate.case_sensitive_name = v;
                        this.reset()
                    },
                ),
                c,
            ))
    }
    fn preset_settings(&self, c: Colors, cx: &Context<Self>) -> Div {
        let active = self.active_preset();
        let mut panel = group("file-text", "prefs.saved", c)
            .child(
                row()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_color(c.muted)
                            .child(t("prefs.presets_hint")),
                    )
                    .child(
                        self.option_button("save-preset", Section::Preset(None), "prefs.new", cx)
                            .primary(),
                    ),
            )
            .when(self.config.presets.is_empty(), |d| {
                d.child(div().py_2().text_color(c.muted).child(t("prefs.none")))
            });
        for (i, p) in self.config.presets.iter().enumerate() {
            let mut summary = vec![t(if p.recursive {
                "filter.recursive"
            } else {
                "prefs.top_only"
            })];
            if !p.allowed_extensions.is_empty() {
                summary.push(p.allowed_extensions.join(", "));
            }
            if p.min_size > 1 {
                summary.push(format!("≥ {}", bytes(p.min_size)));
            }
            if p.max_size != u64::MAX {
                summary.push(format!("≤ {}", bytes(p.max_size)));
            }
            for (key, n) in [
                ("label.exclude", p.excluded.len()),
                ("label.reference", p.reference.len()),
                ("filter.pattern", p.excluded_globs.len()),
                ("label.deny_ext", p.excluded_extensions.len()),
            ] {
                if n > 0 {
                    summary.push(format!("{} {n}", t(key)));
                }
            }
            let paths = p
                .included
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join("; ");
            let summary = summary.join("  ·  ");
            let tip = format!("{paths}\n{summary}");
            panel = panel.child(
                row()
                    .flex_none()
                    .pt_2()
                    .border_t_1()
                    .border_color(c.border)
                    .child(
                        col()
                            .id(("preset-summary", i))
                            .flex_1()
                            .min_w_0()
                            .tooltip(move |_, cx| cx.new(|_| FileTip(tip.clone(), c)).into())
                            .child(
                                row()
                                    .when(active == Some(i), |r| {
                                        r.child(icon("circle-check", c.accent))
                                    })
                                    .child(
                                        grow()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(p.name.clone()),
                                    ),
                            )
                            .child(div().truncate().child(if paths.is_empty() {
                                t("prefs.need_path")
                            } else {
                                paths
                            }))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(c.muted)
                                    .child(summary),
                            ),
                    )
                    .child(
                        button(("load", i))
                            .label(t(if active == Some(i) {
                                "prefs.active"
                            } else {
                                "btn.preset_load"
                            }))
                            .disabled(active == Some(i) || p.included.is_empty())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.activate_preset(this.config.presets[i].clone());
                                cx.notify()
                            })),
                    )
                    .child(
                        button(("edit", i))
                            .label(t("prefs.edit_preset"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.edit(Section::Preset(Some(i)), window, cx)
                            })),
                    )
                    .child(
                        button(("delete", i))
                            .label(t("btn.preset_delete"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !operations::confirm(
                                    &t("btn.preset_delete"),
                                    &this.config.presets[i].name,
                                ) {
                                    return;
                                }
                                let mut config = this.config.clone();
                                let removed = config.presets.remove(i);
                                if let Err(e) = crate::preferences::save(&config, this.dark) {
                                    this.status = e.to_string();
                                } else {
                                    this.config = config;
                                    if removed.name == this.preset.name {
                                        this.preset.name.clear();
                                    }
                                    this.status =
                                        format!("{} · {}", t("btn.preset_delete"), removed.name);
                                }
                                cx.notify()
                            })),
                    ),
            );
        }
        panel
    }
}
