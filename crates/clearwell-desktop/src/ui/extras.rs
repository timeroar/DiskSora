use super::*;
use component::input::InputState;
use dupclean_engine::{
    VERSION,
    app_update::{self, Check, Error},
    cache,
    external_tools::{self as ext, ExternalTool::Ffmpeg},
};

impl Desktop {
    pub(crate) fn launch_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ms) = arg("--auto-quit-ms=")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&x| x > 0)
        {
            cx.spawn(async move |weak, cx| {
                async_io::Timer::after(Duration::from_millis(ms)).await;
                let _ = weak.update(cx, |this, cx| {
                    if !this.busy
                        || (cfg!(debug_assertions)
                            && flag("--portable")
                            && arg("--ui-software-demo=").is_some())
                    {
                        cx.quit()
                    }
                });
            })
            .detach()
        }
        #[cfg(debug_assertions)]
        if flag("--portable") {
            #[cfg(windows)]
            if let Some(mode) = arg("--ui-software-demo=") {
                self.software_fixture(&mode, window, cx);
                return;
            }
            if flag("--ui-no-ffmpeg") || flag("--ui-ffmpeg-test") {
                self.ffmpeg.available = false;
                if flag("--ui-ffmpeg-test") {
                    self.test_ffmpeg(window, cx);
                }
            }
            if flag("--ui-external") {
                self.open_external(window, cx);
                return;
            }
            if flag("--ui-preset-new") || flag("--ui-preset-test") {
                self.edit(Section::Preset(None), window, cx);
                if flag("--ui-preset-test") {
                    self.test_preset(window, cx);
                }
                return;
            }
            if flag("--ui-preset-edit") && !self.config.presets.is_empty() {
                self.edit(Section::Preset(Some(0)), window, cx);
                return;
            }
        }
        if flag("--ui-help") || flag("--ui-help-bottom") {
            self.sheet = Some(Sheet::Help)
        } else if flag("--ui-filters") {
            self.edit(Section::Filters, window, cx)
        } else if flag("--ui-opts")
            && let Some(k) = self.current()
        {
            self.edit(Section::Tool(k), window, cx)
        }
    }
    pub(super) fn option_button(
        &self,
        id: &'static str,
        section: Section,
        key: &'static str,
        cx: &Context<Self>,
    ) -> Button {
        let label = if self.config.toolbar_icons_only && key == "scan.filter" {
            "≡".into()
        } else if self.config.toolbar_icons_only && key == "btn.tool_opts" {
            "⚙".into()
        } else {
            t(key)
        };
        button(id)
            .label(label)
            .on_click(cx.listener(move |this, _, window, cx| this.edit(section, window, cx)))
    }
    pub(super) fn sheet_header(&self, label: String, c: Colors, cx: &Context<Self>) -> Div {
        row()
            .h(px(53.))
            .flex_none()
            .px_4()
            .border_b_1()
            .border_color(c.border)
            .child(
                grow()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(17.))
                    .child(label),
            )
            .child(
                button("dismiss")
                    .label(t("btn.close"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.sheet = None;
                        this.keyboard.focus(window, cx);
                        cx.notify()
                    })),
            )
    }
    pub(super) fn show_sheet(&self, sheet: &Sheet, c: Colors, cx: &Context<Self>) -> AnyElement {
        let wrap = |name: String, content: AnyElement| {
            col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(self.sheet_header(name, c, cx))
                .child(content)
                .into_any_element()
        };
        match sheet {
            Sheet::Clean(plan) => self.clean_dialog(plan, c, cx),
            Sheet::Edit(e) => self.editor(e, c, cx),
            Sheet::Details(name, lines) => {
                let list = uniform_list(
                    "report",
                    lines.len(),
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let Some(Sheet::Details(_, lines)) = &this.sheet else {
                            return vec![];
                        };
                        range
                            .map(|i| {
                                row()
                                    .w_full()
                                    .h(px(34.))
                                    .px_3()
                                    .id(("line", i))
                                    .tooltip({
                                        let tip = lines[i].clone();
                                        move |_, cx| cx.new(|_| FileTip(tip.clone(), c)).into()
                                    })
                                    .hover(move |d| d.bg(c.panel))
                                    .cursor_pointer()
                                    .child(grow().child(lines[i].clone()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(Sheet::Details(_, lines)) = &this.sheet {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                lines[i].clone(),
                                            ))
                                        }
                                    }))
                            })
                            .collect()
                    }),
                )
                .flex_1()
                .min_h_0()
                .w_full();
                wrap(name.clone(), list.into_any_element())
            }
            Sheet::Library(shelf, paths) => wrap(
                t(if *shelf {
                    "menu.shelf"
                } else {
                    "menu.favorites"
                }),
                self.saved_panel(*shelf, paths, c, cx),
            ),

            Sheet::External(input) => wrap(t("ext.setup"), self.external(input, c, cx)),
            Sheet::Preview(_, items) => {
                let mut strip = row().flex_1().min_h_0().p_3().gap_3();
                if items.is_empty() {
                    strip = strip.child(t("menu.loading"))
                }
                for item in items {
                    let view = if let Some(pic) = &item.image {
                        img(pic.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain)
                            .into_any_element()
                    } else {
                        div().child(t("label.no_preview")).into_any_element()
                    };
                    strip = strip.child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap_2()
                            .child(div().flex_1().min_h_0().child(view))
                            .child(div().flex_none().child(item.path.display().to_string())),
                    );
                }
                wrap(
                    t(if items.len() > 1 {
                        "label.compare_title"
                    } else {
                        "label.preview"
                    }),
                    strip.into_any_element(),
                )
            }
            Sheet::Help => {
                let mut body = col()
                    .id("help-scroll")
                    .p_4()
                    .gap_3()
                    .flex_1()
                    .overflow_y_scroll();
                let mut tools = ToolKind::all().to_vec();
                tools.sort_by_key(|k| Some(*k) != self.current());
                body = body
                    .child(row().child(format!("Clearwell  {VERSION}")).when_some(
                        app_update::repository_url(),
                        |r, url| {
                            r.child(action("github", "GitHub", cx, move |_, _| {
                                let _ = open::that(&url);
                            }))
                        },
                    ))
                    .child(div().flex_none().child(t("help.common")));
                for k in tools {
                    body = body
                        .child(
                            div()
                                .flex_none()
                                .text_color(c.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title(k)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .child(t(&format!("help.tool.{}", tool_id(k)))),
                        );
                }
                wrap(t("nav.help"), body.into_any_element())
            }
        }
    }
    pub(super) fn services(&self, c: Colors, cx: &Context<Self>) -> Div {
        let service = |key: &str| {
            row()
                .min_h(px(40.))
                .border_t_1()
                .border_color(c.border)
                .child(div().flex_1().text_color(c.muted).child(t(key)))
        };
        col()
            .child(
                service("prefs.ffmpeg_hint").child(
                    button("external").label(t("ext.setup")).on_click(
                        cx.listener(|this, _, window, cx| this.open_external(window, cx)),
                    ),
                ),
            )
            .child(service("prefs.stats_hint").child(action(
                "stats",
                t("prefs.stats"),
                cx,
                |this, cx| {
                    let path = this.config.cache_dir();
                    this.run(cx, move || {
                        let lines = cache::cache_category_stats(&path)
                            .into_iter()
                            .map(|s| {
                                format!(
                                    "{}    {}    {}",
                                    t(s.category.i18n_key()),
                                    s.files,
                                    bytes(s.bytes)
                                )
                            })
                            .collect();
                        Ok(Outcome::Details(path.display().to_string(), lines))
                    })
                },
            )))
            .child(service("prefs.clear_hint").child(action(
                "clear-cache",
                t("btn.clear_cache"),
                cx,
                |this, cx| {
                    let path = this.config.cache_dir();
                    this.run(cx, move || {
                        let mut data = cache::HashCache::load(&path);
                        let n = data.clear_outdated();
                        data.save(&path)?;
                        Ok(Outcome::Info(i18n::tf(
                            "status.cache_cleared",
                            &[("n", &n.to_string())],
                        )))
                    })
                },
            )))
    }
    pub(super) fn needs_ffmpeg(&self) -> bool {
        let broken = &self.preset.broken_files;
        matches!(self.current(), Some(SimilarVideos | VideoOptimizer))
            || (self.current() == Some(BrokenFiles)
                && (broken.video_ffprobe || broken.video_ffmpeg))
    }

    pub(super) fn ffmpeg_footer(&self, c: Colors, cx: &Context<Self>) -> Div {
        row()
            .flex_none()
            .px_3()
            .h(px(46.))
            .bg(c.panel)
            .border_t_1()
            .border_color(c.border)
            .child(icon("triangle-alert", rgb(0xd99130).into()))
            .child(grow().text_size(px(13.)).child(t("ext.unavailable")))
            .child(
                button("ffmpeg-path")
                    .label(t("ext.choose_path"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_external(window, cx))),
            )
            .child(
                button("ffmpeg-install")
                    .label(t("ext.install"))
                    .primary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !this.running() && this.confirm_external("ext.install") {
                            this.external_sheet(window, cx);
                            this.external_action("ext.install", cx);
                        }
                    })),
            )
    }

    fn external_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.ffmpeg.configured.clone();
        self.sheet = Some(Sheet::External(
            cx.new(|cx| InputState::new(window, cx).default_value(path)),
        ));
    }

    fn open_external(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        self.external_sheet(window, cx);
        self.external_action("ext.recheck", cx);
    }

    fn confirm_external(&self, key: &str) -> bool {
        let path = self.ffmpeg.install_dir.display().to_string();
        let body = if key == "ext.remove" {
            path
        } else {
            format!("{}\n\n{}", package_source(), path)
        };
        operations::confirm(&t(key), &body)
    }

    fn external(&self, input: &Entity<InputState>, c: Colors, cx: &Context<Self>) -> AnyElement {
        let cmd = |key: &'static str| {
            button(key)
                .label(t(key))
                .disabled(self.running())
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.running() {
                        return;
                    }
                    let Some(Sheet::External(input)) = &this.sheet else {
                        return;
                    };
                    if key.starts_with("ext.browse") {
                        let dialog = rfd::FileDialog::new();
                        let picked = if key == "ext.browse_file" {
                            dialog.pick_file()
                        } else {
                            dialog.pick_folder()
                        };
                        if let Some(path) = picked {
                            input.update(cx, |s, cx| {
                                s.set_value(path.display().to_string(), window, cx)
                            });
                        }
                        return;
                    }
                    if key == "ext.auto" {
                        input.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    if !matches!(key, "ext.remove" | "ext.install" | "ext.update")
                        || this.confirm_external(key)
                    {
                        this.external_action(key, cx);
                    }
                }))
        };
        let installed = self.ffmpeg.installed.is_some();
        let tool = &self.ffmpeg;
        let status = if tool.configured_invalid {
            "ext.status.configured_invalid"
        } else if tool.available {
            "ext.status.ok"
        } else {
            "ext.status.missing"
        };
        let warning = !tool.available || tool.configured_invalid;
        let mut body =
            col()
                .id("ffmpeg-options")
                .flex_1()
                .p_4()
                .gap_3()
                .overflow_y_scroll()
                .child(
                    row()
                        .flex_none()
                        .child(icon(
                            if warning {
                                "triangle-alert"
                            } else {
                                "circle-check"
                            },
                            if warning {
                                rgb(0xd99130).into()
                            } else {
                                c.accent
                            },
                        ))
                        .child(grow().font_weight(FontWeight::MEDIUM).child(t(status)))
                        .child(cmd("ext.recheck")),
                )
                .child(
                    col()
                        .flex_none()
                        .gap_2()
                        .child(t("ext.path_label"))
                        .child(
                            row()
                                .child(div().min_w_0().flex_1().child(
                                    field_input(input).cleanable(true).disabled(self.running()),
                                ))
                                .child(cmd("ext.browse_file"))
                                .child(cmd("ext.browse_dir")),
                        )
                        .child(
                            div()
                                .text_color(c.muted)
                                .text_size(px(12.))
                                .child(t("ext.path_hint")),
                        )
                        .child(
                            row()
                                .child(cmd("ext.save").primary())
                                .child(cmd("ext.auto")),
                        ),
                )
                .child(
                    col()
                        .flex_none()
                        .border_t_1()
                        .border_color(c.border)
                        .pt_3()
                        .gap_2()
                        .child(
                            row()
                                .flex_wrap()
                                .child(
                                    cmd(if installed {
                                        "ext.update"
                                    } else {
                                        "ext.install"
                                    })
                                    .primary(),
                                )
                                .when(installed, |r| {
                                    r.child(cmd("ext.check")).child(cmd("ext.remove"))
                                }),
                        )
                        .child(
                            div()
                                .text_color(c.muted)
                                .text_size(px(12.))
                                .child(package_source()),
                        ),
                );
        let dir = tool.install_dir.display().to_string();
        let info = i18n::tf("ext.detail.install_dir", &[("dir", &dir)]);
        let feedback = if self.download_timer.is_some() {
            download_message()
        } else {
            self.status.clone()
        };
        body = body.child(
            div()
                .id("install-destination")
                .flex_none()
                .truncate()
                .text_size(px(12.))
                .text_color(c.muted)
                .child(info.clone())
                .tooltip(move |_, cx| cx.new(|_| FileTip(info.clone(), c)).into()),
        );
        if feedback != t(status) {
            let mut block = col().flex_none().text_size(px(12.)).text_color(c.muted);
            for part in feedback.lines().flat_map(|l| wrap_path(l, 95)) {
                block = block.child(div().child(part));
            }
            body = body.child(block);
        }
        body.into_any_element()
    }

    fn external_action(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let Some(Sheet::External(input)) = &self.sheet else {
            return;
        };
        let path = input.read(cx).value().to_string();
        self.run(cx, move || {
            let err =
                |e: ext::ToolError| anyhow::anyhow!("{}", i18n::tf(e.key, &[("d", &e.detail)]));
            let status = match key {
                "ext.check" => {
                    let check = ext::check_update(Ffmpeg).map_err(err)?;
                    let key = if !check.installed {
                        "ext.no_download"
                    } else if check.update_available {
                        "ext.update_available"
                    } else {
                        "ext.up_to_date"
                    };
                    return Ok(Outcome::Info(i18n::tf(
                        key,
                        &[("ver", &check.installed_version)],
                    )));
                }
                "ext.remove" => ext::remove_downloaded(Ffmpeg).map_err(err)?,
                "ext.install" | "ext.update" => {
                    ext::install_or_update(Ffmpeg, key == "ext.update").map_err(err)?;
                    ext::apply(Ffmpeg)
                }
                "ext.save" | "ext.auto" => ext::set_configured_path(Ffmpeg, &path).map_err(err)?,
                _ => ext::status(Ffmpeg),
            };
            let message = if let Some(dir) = &status.dir {
                let src = t(match status.source {
                    Some(ext::ToolSource::Configured) => "ext.src.configured",
                    Some(ext::ToolSource::Downloaded) => "ext.src.downloaded",
                    Some(ext::ToolSource::ProgramDir) => "ext.src.program",
                    _ => "ext.src.system",
                });
                i18n::tf(
                    "ext.detail",
                    &[
                        ("src", &src),
                        ("dir", &dir.display().to_string()),
                        ("ver", &status.version),
                    ],
                )
            } else {
                t("ext.status.missing")
            };
            Ok(Outcome::External(Box::new(status), message))
        });
        self.status = t(if key == "ext.check" {
            "ext.checking"
        } else {
            "ext.probing"
        });
        if matches!(key, "ext.install" | "ext.update") {
            self.download_timer = Some(cx.spawn(async move |weak, cx| {
                loop {
                    async_io::Timer::after(Duration::from_millis(250)).await;
                    if weak
                        .update(cx, |this, cx| {
                            this.status = download_message();
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
    }
    pub(super) fn check_update(&mut self, cx: &mut Context<Self>) {
        let portable = self.config.portable_root.is_some();
        self.run(cx, move || {
            let err = |e| {
                anyhow::anyhow!(
                    "{}",
                    t(match e {
                        Error::NoAddress => "update.no_address",
                        Error::NoCurl => "update.no_curl",
                        Error::AuthRequired => "update.auth_required",
                        Error::Network => "update.network",
                        Error::InvalidRelease => "update.invalid_release",
                        Error::MissingPackage => "update.missing_package",
                        Error::MissingChecksum => "update.missing_checksum",
                        Error::Mismatch => "update.mismatch",
                        Error::File => "update.file_error",
                    })
                )
            };
            match app_update::check(portable).map_err(err)? {
                Check::Current => Ok(Outcome::Info(i18n::tf(
                    "update.current",
                    &[("version", VERSION)],
                ))),
                Check::Available(update) => {
                    if !operations::confirm(
                        &t("update.download"),
                        &i18n::tf("update.offer", &[("file", update.filename())]),
                    ) {
                        return Ok(Outcome::Info(t("btn.cancel")));
                    }
                    let path = update.download().map_err(err)?;
                    let message = i18n::tf(
                        if path.extension().is_some_and(|e| e == "zip") {
                            "update.unpack"
                        } else {
                            "update.install"
                        },
                        &[("path", &path.display().to_string())],
                    );
                    if operations::confirm(&t("update.folder"), &message)
                        && let Some(dir) = path.parent()
                    {
                        open::that(dir)?
                    }
                    Ok(Outcome::Info(message))
                }
            }
        })
    }
}

impl Desktop {
    fn clean_dialog(
        &self,
        plan: &dupclean_engine::CleanPlan,
        c: Colors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let paths = uniform_list(
            "clean-review",
            plan.paths.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, _| {
                let Some(Sheet::Clean(plan)) = &this.sheet else {
                    return vec![];
                };
                range
                    .map(|i| {
                        row()
                            .h(px(30.))
                            .px_2()
                            .w_full()
                            .child(icon("file", c.muted))
                            .child(grow().child(plan.paths[i].display().to_string()))
                    })
                    .collect()
            }),
        )
        .min_h_0()
        .flex_1()
        .w_full();
        let permanent = matches!(plan.destination, CleanDestination::PermanentDelete);
        let mut controls = row().flex_none().child(t("label.confirm_method"));
        for (index, key) in ["btn.trash", "btn.move", "btn.copy_dest", "btn.permanent"]
            .into_iter()
            .enumerate()
        {
            let active = matches!(
                (&plan.destination, index),
                (CleanDestination::RecycleBin, 0)
                    | (CleanDestination::Move(_), 1)
                    | (CleanDestination::Copy(_), 2)
                    | (CleanDestination::PermanentDelete, 3)
            );
            controls = controls.child(tab(("destination", index), t(key), active, c).on_click(
                cx.listener(move |this, _, _, cx| {
                    let Some(Sheet::Clean(plan)) = &mut this.sheet else {
                        return;
                    };
                    plan.destination = match index {
                        0 => CleanDestination::RecycleBin,
                        3 => CleanDestination::PermanentDelete,
                        _ => {
                            let Some(dir) = rfd::FileDialog::new().pick_folder() else {
                                return;
                            };
                            if index == 1 {
                                CleanDestination::Move(dir)
                            } else {
                                CleanDestination::Copy(dir)
                            }
                        }
                    };
                    cx.notify()
                }),
            ))
        }
        let mut body = col()
            .flex_1()
            .gap_3()
            .p_4()
            .child(div().flex_none().child(i18n::tf(
                "label.confirm_body",
                &[
                    ("n", &plan.paths.len().to_string()),
                    ("size", &bytes(plan.estimated_reclaimable)),
                ],
            )))
            .child(controls);
        if let CleanDestination::Move(path) | CleanDestination::Copy(path) = &plan.destination {
            body = body.child(
                row()
                    .flex_none()
                    .child(grow().child(path.display().to_string()))
                    .child(
                        component::checkbox::Checkbox::new("structure")
                            .label(t("label.confirm_preserve_structure"))
                            .checked(plan.preserve_structure)
                            .on_click(cx.listener(|this, value: &bool, _, cx| {
                                if let Some(Sheet::Clean(plan)) = &mut this.sheet {
                                    plan.preserve_structure = *value;
                                    cx.notify()
                                }
                            })),
                    ),
            );
        }
        if permanent {
            body = body.child(
                div()
                    .text_color(rgb(0xe14a45))
                    .child(t("label.confirm_dest_perm_hint")),
            )
        }
        col()
            .flex_1()
            .child(self.sheet_header(t("label.confirm_title"), c, cx))
            .child(
                body.child(t("label.confirm_files")).child(paths).child(
                    row()
                        .justify_end()
                        .child(action("cancel-clean", t("btn.cancel"), cx, |this, cx| {
                            this.sheet = None;
                            cx.notify()
                        }))
                        .child(
                            action("confirm-clean", t("btn.confirm"), cx, Self::accept_clean)
                                .when(permanent, |b| b.text_color(rgb(0xd13c39))),
                        ),
                ),
            )
            .into_any_element()
    }
}

fn download_message() -> String {
    let (bytes, _) = ext::download_progress();
    i18n::tf(
        "ext.downloading",
        &[("mb", &format!("{:.1}", bytes as f64 / 1_048_576.))],
    )
}

fn package_source() -> String {
    match ext::download_spec(Ffmpeg) {
        Ok(spec) => i18n::tf("ext.package", &[("source", &spec.source_label)]),
        Err(_) => i18n::tf("ext.err.unsupported", &[("d", "")]),
    }
}
