use super::*;
mod progress;
mod restore;
use crate::software::{Dialog, Reply};
use crate::software::{Prefs, field};
use component::button::ButtonVariants;
use disksora_software::{Entry, PromptKind, page, preferences, t as tr};

fn source_badge(source: &str) -> Div {
    let (color, glyph) = match source {
        "npm" => (0xc43f3b, "npm"),
        "pip" => (0x306a9b, "pip"),
        "WinGet" => (0x126bc5, "win"),
        "Cargo" => (0x99502c, "box"),
        ".NET Tool" => (0x6343b8, "net"),
        "Chocolatey" => (0x825333, "choco"),
        "Scoop" => (0x247f7e, "scoop"),
        _ => (0x486479, "cpp"),
    };
    div()
        .size(px(23.))
        .rounded_md()
        .bg(rgb(color))
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .path(format!("menu/{glyph}.svg"))
                .size(px(17.))
                .text_color(gpui_kit::white()),
        )
}

fn software_icon(symbol: &str, color: Hsla) -> Svg {
    if symbol == "sync" {
        svg()
            .path("menu/sync.svg")
            .size(px(16.))
            .flex_none()
            .text_color(color)
    } else {
        icon(symbol, color)
    }
}

const PROGRAMS: &[&str] = &["apps", "system", "hidden", "store", "packages", "recent"];
impl Desktop {
    pub(super) fn software_toolbar(&self, mut top: Div, cx: &Context<Self>) -> Div {
        let apps = &self.apps;
        let id = apps.id();
        top = top.child(grow());
        if apps.progress.is_some() || apps.dialog.is_some() {
            return top;
        }
        if let Some((_, key)) = &apps.cancel
            && apps.dialog.is_none()
        {
            return top.child(action("cancel-operation", tr(key), cx, |this, cx| {
                if let Some((signal, _)) = this.apps.cancel.take() {
                    signal.store(true, std::sync::atomic::Ordering::Relaxed);
                    this.status = tr("stopping");
                    cx.notify();
                }
            }));
        }
        if self.running() && apps.dialog.is_none() {
            return top;
        }
        if apps.associating() {
            return top;
        }
        top.child(
            action(
                "refresh",
                tr(match id {
                    "updates" => "updates.check",
                    "leftovers" => "leftovers.scan",
                    _ => "refresh",
                }),
                cx,
                move |this, cx| this.software_action(id, "refresh", cx),
            )
            .when(matches!(id, "updates" | "leftovers"), |b| b.primary()),
        )
    }

    pub(in crate::ui) fn open_software_preferences(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match preferences::profile() {
            Ok(profile) => {
                self.apps.prefs = Some(Prefs {
                    url: field(window, cx, "ai.url", profile.base_url.clone()),
                    model: field(window, cx, "ai.model_hint", profile.model.clone()),
                    key: cx.new(|cx| {
                        component::input::InputState::new(window, cx)
                            .masked(true)
                            .placeholder(tr(if profile.has_key {
                                "ai.reuse"
                            } else {
                                "ai.key_hint"
                            }))
                    }),
                    profile,
                    clear: false,
                });
            }
            Err(e) => self.apps.dialog = Some(Dialog::notice(tr("failed"), e.to_string())),
        }
        cx.notify();
    }
    pub(in crate::ui) fn software_preferences(
        &self,
        p: &Prefs,
        c: Colors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let page = col()
            .id("software-preferences")
            .flex_1()
            .p_4()
            .bg(c.panel)
            .overflow_y_scroll();
        let mut form = col()
            .max_w(px(920.))
            .flex_none()
            .gap_3()
            .p_4()
            .bg(c.bg)
            .border_1()
            .border_color(c.border)
            .rounded_lg()
            .child(
                row()
                    .child(icon("folder", c.accent))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("menu"))),
            )
            .child(div().text_color(c.muted).child(tr("menu.hint")))
            .child(row().child(action(
                "menu",
                tr(if p.profile.menu {
                    "menu.off"
                } else {
                    "menu.on"
                }),
                cx,
                |this, cx| {
                    let result = preferences::toggle_menu();
                    if let Some(p) = this.apps.prefs.as_mut() {
                        p.profile.menu = disksora_uninstall::shell::has_menu_entries();
                    }
                    if let Err(e) = result {
                        this.apps.dialog = Some(Dialog::notice(tr("failed"), e.to_string()));
                    }
                    cx.notify();
                },
            )))
            .child(
                row()
                    .mt_2()
                    .border_t_1()
                    .border_color(c.border)
                    .pt_3()
                    .child(icon("cpu", c.accent))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t("prefs.ai"))),
            )
            .child(
                row().child(
                    component::checkbox::Checkbox::new("ai")
                        .label(tr("ai.enable"))
                        .checked(p.profile.enabled)
                        .on_click(cx.listener(|this, _: &bool, _, cx| {
                            if let Some(p) = this.apps.prefs.as_mut() {
                                p.profile.enabled = !p.profile.enabled;
                            }
                            cx.notify();
                        })),
                ),
            )
            .child(div().text_color(c.muted).child(tr("ai.hint")));
        if p.profile.env {
            form = form.child(tr("ai.env"));
        }
        for (label, input) in [
            ("ai.url", &p.url),
            ("ai.model", &p.model),
            ("ai.key", &p.key),
        ] {
            form = form.child(
                row()
                    .child(div().w(px(115.)).child(tr(label)))
                    .child(div().flex_1().child(field_input(input))),
            );
        }
        page.child(
            form.child(
                row()
                    .when(p.profile.has_key, |r| {
                        r.child(
                            component::checkbox::Checkbox::new("forget-key")
                                .label(tr("ai.clear"))
                                .checked(p.clear)
                                .on_click(cx.listener(|this, _: &bool, _, cx| {
                                    if let Some(p) = this.apps.prefs.as_mut() {
                                        p.clear = !p.clear;
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        button("save-provider")
                            .primary()
                            .label(tr("ai.save"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                let Some(p) = &this.apps.prefs else { return };
                                let settings = disksora_uninstall::online::Settings {
                                    enabled: p.profile.enabled,
                                    base_url: p.url.read(cx).value().trim().to_owned(),
                                    model: p.model.read(cx).value().trim().to_owned(),
                                    api_key: p.key.read(cx).value().trim().to_owned(),
                                };
                                match preferences::save(settings, p.clear) {
                                    Ok(()) => {
                                        this.status = tr("ai.saved");
                                        this.open_software_preferences(window, cx);
                                    }
                                    Err(e) => {
                                        this.apps.dialog =
                                            Some(Dialog::notice(tr("failed"), e.to_string()))
                                    }
                                }
                                cx.notify();
                            })),
                    ),
            ),
        )
        .into_any_element()
    }

    fn software_tabs(&self, c: Colors, cx: &Context<Self>) -> Div {
        let mut tabs = row()
            .px_4()
            .pt_1()
            .gap_2()
            .flex_none()
            .flex_wrap()
            .border_b_1()
            .border_color(c.border);
        let selected = self
            .apps
            .loading
            .map_or_else(|| self.apps.id(), |target| target.id);
        for (id, symbol) in [
            ("apps", "layout-dashboard"),
            ("updates", "sync"),
            ("startup", "play"),
            ("leftovers", "delete"),
            ("trace", "inspector"),
            ("quarantine", "folder"),
        ] {
            let active = selected == id || id == "apps" && PROGRAMS.contains(&selected);
            let color = if active { c.accent } else { c.muted };
            tabs = tabs.child(
                row()
                    .id(id)
                    .px_2()
                    .h(px(37.))
                    .flex_none()
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if active { c.accent } else { c.bg })
                    .text_color(color)
                    .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .hover(move |d| d.bg(c.panel).text_color(c.accent))
                    .child(software_icon(symbol, color))
                    .child(if id == "apps" {
                        t("prefs.programs")
                    } else {
                        page(id).unwrap().label("title")
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !active {
                            this.software_action(id, "load", cx)
                        }
                    })),
            );
        }
        tabs
    }

    fn program_filter(&self, cx: &Context<Self>) -> impl IntoElement {
        use component::menu::DropdownMenu;
        let owner = cx.weak_entity();
        let selected = self.apps.id();
        let label = |id: &str| {
            page(id)
                .unwrap()
                .label(if id == "store" { "short" } else { "title" })
        };
        button("program-source")
            .label(label(selected))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for &id in PROGRAMS {
                    menu = menu.item(
                        toolbar::item(&owner, label(id), move |this, _, cx| {
                            this.software_action(id, "load", cx)
                        })
                        .checked(id == selected),
                    );
                }
                menu
            })
    }

    // Page-wide controls stay above the list. Actions affecting the selection stay below it.
    fn software_commands(&self, selection: bool, c: Colors, cx: &Context<Self>) -> Div {
        let p = &self.apps;
        let v = p.view.as_ref().unwrap();
        let id = v.page.id;
        let marked = &p.selection.marked;
        let n = marked.len();
        let single = n == 1;
        let cmd = |verb: &'static str, key: &'static str| {
            let button = action(verb, tr(key), cx, move |this, cx| {
                this.software_action(id, verb, cx)
            });
            if matches!(verb, "purge" | "expire" | "uninstall") {
                button.danger()
            } else {
                button
            }
        };
        let mut bar = row().flex_none().flex_wrap().px_3().py_2().bg(c.panel);
        let quiet = |key: &str| {
            component::checkbox::Checkbox::new("quiet")
                .label(tr(key))
                .checked(p.quiet)
                .on_click(cx.listener(|this, value: &bool, _, cx| {
                    this.apps.quiet = *value;
                    cx.notify();
                }))
        };
        if selection && single {
            if v.page.program() || matches!(id, "leftovers" | "startup") {
                bar = bar.child(cmd("folder", "folder"));
            }
            if id != "associate" {
                bar = bar.child(cmd("ai", "ask"));
            }
        }
        if selection && v.page.program() && n > 0 {
            bar = bar
                .child(cmd("force", "force.review"))
                .child(grow())
                .child(
                    component::checkbox::Checkbox::new("scan-after")
                        .label(tr("uninstall.scan_after"))
                        .checked(!p.skip_scan)
                        .on_click(cx.listener(|this, value: &bool, _, cx| {
                            this.apps.skip_scan = !*value;
                            cx.notify();
                        })),
                )
                .child(quiet("quiet"))
                .child(cmd("uninstall", "uninstall"));
        }
        match id {
            "updates" if n > 0 => bar = bar.child(cmd("upgrade", "upgrade").primary()),
            "startup" if selection => {
                let toggle = marked.iter().all(|&i| v.rows[i].can_toggle);
                let remove = marked.iter().all(|&i| v.rows[i].can_remove);
                if !toggle && !remove && !single {
                    bar = bar.child(div().text_color(c.muted).child(tr("startup.mixed")));
                }
                if toggle {
                    bar = bar
                        .child(cmd("enable", "enable"))
                        .child(cmd("disable", "disable"));
                }
                if remove {
                    bar = bar.child(cmd("remove-startup", "move"));
                }
            }
            "startup" => {
                bar = bar.child(action(
                    "show-add",
                    tr(if p.adding { "cancel" } else { "startup.add" }),
                    cx,
                    |this, cx| {
                        this.apps.adding = !this.apps.adding;
                        cx.notify();
                    },
                ));
            }
            "leftovers" if n > 0 => {
                bar = bar.child(cmd(
                    "quarantine",
                    if v.shortcut_review {
                        "shortcut.remove"
                    } else {
                        "move"
                    },
                ))
            }
            "quarantine" if selection => {
                bar = bar
                    .child(grow())
                    .child(cmd("restore", "restore"))
                    .child(cmd("purge", "purge"));
            }
            "quarantine" => {
                bar = bar
                    .child(tr("keep"))
                    .child(div().w(px(68.)).child(field_input(&p.inputs[0])))
                    .child(tr("days"))
                    .child(cmd("save-days", "save"));
                if p.selection.visible.len() == v.rows.len() && !v.rows.is_empty() {
                    bar = bar.child(grow()).child(cmd("expire", "expire"));
                }
            }
            "trace" if selection => {
                bar = bar
                    .child(cmd("append", "trace.append"))
                    .child(cmd("review-record", "trace.review"));
            }
            "trace" => {
                bar = bar
                    .child(quiet("trace.quiet"))
                    .child(
                        component::checkbox::Checkbox::new("manual")
                            .label(tr("trace.manual"))
                            .checked(p.manual)
                            .on_click(cx.listener(|this, value: &bool, _, cx| {
                                this.apps.manual = *value;
                                cx.notify();
                            })),
                    )
                    .child(cmd("install", "trace.choose").primary());
            }
            "associate" => {
                if let Some(main) = p.primary {
                    bar = bar
                        .child(div().max_w(px(250.)).truncate().child(format!(
                            "{}{}",
                            tr("trace.main"),
                            v.rows[main].title
                        )))
                        .child(action(
                            "independent",
                            tr("trace.independent"),
                            cx,
                            |this, cx| {
                                this.apps.primary = None;
                                cx.notify();
                            },
                        ));
                } else {
                    bar = bar.child(div().w(px(184.)).child(field_input(&p.inputs[0])));
                }
                bar = bar
                    .child(cmd("save-record", "trace.save").primary())
                    .child(cmd("discard", "trace.discard"));
            }
            _ => {}
        }
        bar
    }

    fn startup_form(&self, c: Colors, cx: &Context<Self>) -> Div {
        let mut line = segments(c);
        for (i, key) in [
            "to.user",
            "to.machine",
            "to.folder",
            "to.common",
            "to.task",
            "to.highest",
        ]
        .into_iter()
        .enumerate()
        {
            line = line.child(
                tab(("target", i), tr(key), self.apps.target == i as i32, c).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.apps.target = i as i32;
                        cx.notify();
                    },
                )),
            );
        }
        col()
            .flex_none()
            .px_3()
            .pb_2()
            .bg(c.panel)
            .gap_2()
            .child(line)
            .child(
                row()
                    .children(
                        self.apps
                            .inputs
                            .iter()
                            .map(|input| div().flex_1().min_w_0().child(field_input(input))),
                    )
                    .child(action("add", tr("startup.choose"), cx, |this, cx| {
                        this.software_action("startup", "add", cx)
                    })),
            )
    }

    fn toggle_software_row(&mut self, pos: usize, i: usize, cx: &mut Context<Self>) {
        if !self.running()
            && self.apps.dialog.is_none()
            && self.apps.selection.visible.get(pos) == Some(&i)
            && self.apps.primary != Some(i)
        {
            if self.apps.id() == "trace" && !self.apps.selection.marked.contains(&i) {
                self.apps.selection.marked.clear();
            }
            self.apps.selection.toggle(pos as i32);
            cx.notify();
        }
    }

    fn software_list(&self, c: Colors, dialog: bool, wide: bool, cx: &Context<Self>) -> AnyElement {
        let len = if dialog {
            self.apps
                .dialog
                .as_ref()
                .map(|d| d.rows.len())
                .unwrap_or_else(|| self.apps.progress.as_ref().unwrap().queue.len())
        } else {
            self.apps.selection.visible.len()
        };
        let list = uniform_list(
            if dialog && self.apps.progress.is_some() {
                "software-queue"
            } else if dialog {
                "software-confirm"
            } else {
                "software-list"
            },
            len,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|pos| {
                        let p = &mut this.apps;
                        let (i, entry) = if dialog {
                            let rows = if let Some(d) = &p.dialog {
                                &d.rows
                            } else {
                                &p.progress.as_ref()?.queue
                            };
                            (pos, rows.get(pos)?)
                        } else {
                            let &i = p.selection.visible.get(pos)?;
                            (i, p.view.as_ref()?.rows.get(i)?)
                        };
                        let Entry {
                            title,
                            subtitle,
                            meta,
                            tag,
                            caution,
                            icon_key,
                            ..
                        } = entry.clone();
                        let active = p.progress.as_ref().filter(|_| dialog);
                        let current = active.and_then(|a| a.position.map(|(done, _)| done));
                        let source = tag;
                        let tag =
                            if let (Some(a), Some(done)) = (active, current) {
                                tr(if let Some(&ok) = a.outcomes.get(pos) {
                                    if ok { "updates.ok" } else { "updates.failed" }
                                } else if pos < done {
                                    "uninstall.handled"
                                } else if pos == done {
                                    a.stage
                                } else if p.cancel.as_ref().is_some_and(|(s, _)| {
                                    s.load(std::sync::atomic::Ordering::Relaxed)
                                }) {
                                    "uninstall.skip"
                                } else if p.id() == "updates" {
                                    "updates.queued"
                                } else {
                                    "uninstall.queued"
                                })
                            } else {
                                source.clone()
                            };
                        let failed = active.and_then(|a| a.outcomes.get(pos)) == Some(&false);
                        let selected = if dialog {
                            current == Some(pos)
                        } else {
                            p.selection.marked.contains(&i)
                        };
                        let primary = !dialog && p.primary == Some(i);
                        let selectable = !dialog && !this.busy && !primary;
                        let tip = format!("{title}\n{subtitle}\n{tag}  {meta}");
                        let mut line = row()
                            .w_full()
                            .h(px(50.))
                            .px_3()
                            .border_b_1()
                            .border_color(c.border)
                            .id((if dialog { "dialog-row" } else { "software-row" }, i))
                            .tooltip(move |_, cx| cx.new(|_| FileTip(tip.clone(), c)).into())
                            .when(selected || primary, |d| d.bg(c.active))
                            .when(selectable, |d| {
                                d.cursor_pointer()
                                    .hover(move |el| el.bg(c.active))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_software_row(pos, i, cx);
                                    }))
                            });
                        if !dialog {
                            line = if primary {
                                line.child(icon("circle-check", c.accent))
                            } else {
                                // Consume checkbox activation so it cannot also toggle the row.
                                line.child(
                                    component::checkbox::Checkbox::new(("marked", i))
                                        .checked(selected)
                                        .disabled(!selectable && p.dialog.is_none())
                                        .on_click(cx.listener(move |this, _: &bool, _, cx| {
                                            cx.stop_propagation();
                                            this.toggle_software_row(pos, i, cx);
                                        })),
                                )
                            };
                        }
                        line = line
                            .child(
                                div()
                                    .size(px(25.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(match p.icon(&icon_key, cx) {
                                        Some(icon) => img(icon).size(px(24.)).into_any_element(),
                                        None if p.id() == "updates" => {
                                            source_badge(&source).into_any_element()
                                        }
                                        None if p.id() == "quarantine" => svg()
                                            .path("menu/archive.svg")
                                            .size(px(19.))
                                            .text_color(c.accent)
                                            .into_any_element(),
                                        None => icon(
                                            if caution {
                                                "triangle-alert"
                                            } else {
                                                "layout-dashboard"
                                            },
                                            c.muted,
                                        )
                                        .into_any_element(),
                                    }),
                            )
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .line_height(px(21.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(12.))
                                            .line_height(px(18.))
                                            .text_color(c.muted)
                                            .child(subtitle),
                                    ),
                            )
                            .child(
                                col()
                                    .w(px(if dialog {
                                        if wide { 204. } else { 125. }
                                    } else if wide {
                                        302.
                                    } else {
                                        181.
                                    }))
                                    .flex_none()
                                    .text_right()
                                    .text_size(px(12.))
                                    .child(
                                        div()
                                            .truncate()
                                            .line_height(px(19.))
                                            .text_color(if failed {
                                                rgb(0xd85c38).into()
                                            } else if caution {
                                                c.text
                                            } else {
                                                c.accent
                                            })
                                            .child(tag),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .line_height(px(18.))
                                            .text_color(c.muted)
                                            .child(meta),
                                    ),
                            );
                        if !dialog && p.associating() && !primary && !this.busy {
                            line = line.child(
                                button(("main", i)).label(tr("trace.primary")).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if !this.running()
                                            && this.apps.associating()
                                            && this.apps.selection.visible.get(pos) == Some(&i)
                                        {
                                            this.apps.primary = Some(i);
                                            this.apps.selection.marked.remove(&i);
                                            cx.notify();
                                        }
                                    }),
                                ),
                            );
                        }
                        if !dialog && (!this.busy || p.dialog.is_some()) {
                            line =
                                line.child(button(("details", i)).label(tr("details")).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.software_details(i, cx);
                                    }),
                                ));
                        }
                        Some(line)
                    })
                    .collect()
            }),
        )
        .w_full()
        .min_h_0()
        .flex_1();
        if dialog && let Some(a) = &self.apps.progress {
            list.track_scroll(&a.scroll).into_any_element()
        } else if dialog {
            list.into_any_element()
        } else {
            list.track_scroll(&self.scroll).into_any_element()
        }
    }

    pub(crate) fn answer_software(&mut self, accepted: bool, cx: &mut Context<Self>) {
        if let Some(dialog) = self.apps.dialog.take() {
            if accepted && dialog.confirming && dialog.title.is_none() {
                let mut activity = crate::software::Activity::new(cx);
                (activity.stage, activity.hint) =
                    if !self.apps.shortcut_active && self.apps.id() == "updates" {
                        if dialog.rows.is_empty() {
                            ("progress.update", "updates.hint")
                        } else {
                            ("updates.installing", "updates.hint_install")
                        }
                    } else {
                        ("progress.uninstall", "uninstall.check_hint")
                    };
                self.status = tr(activity.stage);
                activity.queue = dialog.rows;
                self.apps.expanded = false;
                self.apps.progress = Some(activity);
                self.apps.report = None;
            }
            let reply = if let Some(picker) = dialog.picker {
                if accepted && picker.review && !picker.selected.is_empty() {
                    self.status = tr("batch.restoring");
                    self.apps.report = None;
                    Reply::Restore(picker.selected.into_iter().collect())
                } else {
                    Reply::Dismiss
                }
            } else if accepted && dialog.confirming {
                Reply::Confirm
            } else {
                Reply::Dismiss
            };
            if let Some(answer) = dialog.answer {
                let _ = answer.try_send(reply);
            } else if self.page == Page::Software && self.apps.view.is_none() && !self.running() {
                self.enter_software(cx);
            }
            cx.notify();
        }
    }

    pub(super) fn software_dialog(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Div {
        let dialog = self.apps.dialog.as_ref().unwrap();
        if let Some(picker) = &dialog.picker {
            return self.restore_dialog(&dialog.text, picker, c, window, cx);
        }
        let confirming = dialog.confirming;
        let plain = dialog.title.is_some();
        let shortcut = matches!(dialog.title, Some((_, PromptKind::ReviewShortcut { .. })));
        let update =
            !self.apps.shortcut_active && !plain && confirming && self.apps.id() == "updates";
        let checking = update && dialog.rows.is_empty();
        let wide = window.viewport_size().width >= px(840.);
        let mut body = col().min_h_0().p_4().gap_3();
        let mut footer = row()
            .flex_none()
            .justify_end()
            .px_4()
            .py_3()
            .bg(c.panel)
            .border_t_1()
            .border_color(c.border)
            .child(action(
                "dismiss-software",
                if confirming {
                    tr("cancel")
                } else {
                    t("btn.close")
                },
                cx,
                |this, cx| this.answer_software(false, cx),
            ));
        if let Some((_, PromptKind::ReviewShortcut { folder })) = &dialog.title {
            if let Some(folder) = folder.clone() {
                footer = footer.child(
                    action(
                        "show-uninstaller",
                        tr("shortcut.open"),
                        cx,
                        move |this, cx| {
                            let result = if folder.is_dir() {
                                open::that(&folder)
                            } else {
                                Err(std::io::Error::other(tr("changed")))
                            };
                            if let Err(error) = result {
                                if let Some(dialog) = this.apps.dialog.as_mut() {
                                    dialog.text.push_str(&format!("\n{error}"));
                                }
                                cx.notify();
                            }
                        },
                    )
                    .primary(),
                );
            }
            let scan = action("review-shortcut", tr("shortcut.scan"), cx, |this, cx| {
                this.answer_software(true, cx)
            });
            footer = footer.child(if folder.is_none() {
                scan.primary()
            } else {
                scan
            });
        } else if plain && confirming {
            footer = footer.child(
                action("confirm-software", tr("proceed"), cx, |this, cx| {
                    this.answer_software(true, cx)
                })
                .primary(),
            );
        } else if update {
            footer = footer.child(
                action(
                    "confirm-updates",
                    tr(if checking {
                        "updates.check"
                    } else {
                        "updates.start"
                    }),
                    cx,
                    |this, cx| this.answer_software(true, cx),
                )
                .primary(),
            );
        } else if confirming {
            body = body
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .child(tr("uninstall.warning")),
                )
                .when(!self.apps.shortcut_active && self.apps.quiet, |b| {
                    b.child(div().text_color(c.muted).child(tr("quiet.hint")))
                });
            footer = footer.child(
                action(
                    "confirm-uninstall",
                    tr("uninstall.title"),
                    cx,
                    |this, cx| this.answer_software(true, cx),
                )
                .danger(),
            );
        }
        let rows = dialog.rows.len().min(7) as f32;
        if !checking && !plain {
            body = body.child(
                col()
                    .border_1()
                    .rounded_md()
                    .border_color(c.border)
                    .h(px(rows * 50. + 2.))
                    .min_h(px(52.))
                    .overflow_hidden()
                    .child(self.software_list(c, true, wide, cx)),
            );
        }
        if update {
            body = body.child(
                div()
                    .flex_none()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(if checking { c.text } else { c.muted })
                    .child(dialog.text.clone()),
            );
        }
        if !confirming || plain {
            let mut info = col()
                .id("software-info")
                .min_h_0()
                .overflow_y_scroll()
                .gap_1();
            for line in dialog.text.lines() {
                for part in wrap_path(line, if wide && (!plain || shortcut) { 78 } else { 54 }) {
                    info = info.child(div().flex_none().child(part));
                }
            }
            body = body.child(info);
        }
        let heading = if let Some((title, _)) = &dialog.title {
            title.clone()
        } else if checking {
            tr("updates.check")
        } else if update {
            tr("updates.heading").replace("{}", &dialog.rows.len().to_string())
        } else if confirming {
            dialog.text.clone()
        } else {
            tr("details")
        };
        let content = col()
            .max_h(window.viewport_size().height - px(50.))
            .child(
                row()
                    .px_4()
                    .h(px(52.))
                    .flex_none()
                    .border_b_1()
                    .border_color(c.border)
                    .child(software_icon(
                        if update {
                            "sync"
                        } else if confirming {
                            "triangle-alert"
                        } else {
                            "layout-dashboard"
                        },
                        if confirming && !update {
                            rgb(0xd85c38).into()
                        } else {
                            c.accent
                        },
                    ))
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading),
                    ),
            )
            .child(body)
            .child(footer);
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
                    .w(
                        (window.viewport_size().width - px(48.)).min(px(if shortcut && wide {
                            640.
                        } else if checking || plain {
                            480.
                        } else if update {
                            670.
                        } else {
                            780.
                        })),
                    )
                    .max_h(window.viewport_size().height - px(48.))
                    .bg(c.bg)
                    .rounded_lg()
                    .shadow_lg()
                    .overflow_hidden()
                    .border_1()
                    .border_color(c.border)
                    .child(content),
            )
    }

    fn list_loading_status(&self, c: Colors) -> Div {
        row()
            .px_3()
            .flex_none()
            .bg(c.panel)
            .child(
                component::spinner::Spinner::new()
                    .with_size(px(16.))
                    .color(c.accent),
            )
            .child(
                grow()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.status.clone()),
            )
    }

    fn software_placeholders(&self, c: Colors) -> Div {
        // Match the height and columns of the virtual list. Animate the group once,
        // without spawning a repaint timer per row or adding selectable dummy entries.
        let bar = |width: f32, height: f32| {
            div()
                .rounded_sm()
                .w(px(width))
                .max_w_full()
                .h(px(height))
                .bg(c.border)
        };
        let mut rows = col().overflow_hidden();
        for (i, width) in [144., 104., 176., 122., 156., 94., 164., 116., 136., 106.]
            .into_iter()
            .enumerate()
        {
            rows = rows.child(
                row()
                    .h(px(50.))
                    .flex_none()
                    .px_3()
                    .opacity(1. - (i as f32 * 0.085))
                    .border_b_1()
                    .border_color(c.border.opacity(0.52))
                    .child(
                        div()
                            .size(px(16.))
                            .rounded_sm()
                            .border_1()
                            .border_color(c.border),
                    )
                    .child(div().size(px(25.)).rounded_md().bg(c.border))
                    .child(
                        col()
                            .flex_1()
                            .gap_2()
                            .child(bar(width, 9.))
                            .child(bar(96. + width * 0.95, 6.).opacity(0.68)),
                    )
                    .child(
                        col()
                            .items_end()
                            .gap_2()
                            .child(bar(45., 7.))
                            .child(bar(width * 0.75, 6.).opacity(0.68)),
                    )
                    .child(div().ml_2().w(px(50.)).h(px(22.)).rounded_md().bg(c.panel)),
            );
        }
        col()
            .flex_1()
            .overflow_hidden()
            .child(
                self.list_loading_status(c)
                    .h(px(48.))
                    .border_b_1()
                    .border_color(c.border),
            )
            .child(
                rows.with_animation(
                    "software-placeholders",
                    Animation::new(Duration::from_millis(1800))
                        .repeat()
                        .with_easing(bounce(ease_in_out)),
                    |rows, t| rows.opacity(1. - 0.35 * t),
                ),
            )
    }

    pub(super) fn software(
        &mut self,
        c: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wide = window.viewport_size().width >= px(1060.);
        self.apps.init_fields(window, cx);
        let p = &self.apps;
        let mut body = col().flex_1();
        if let Some(a) = &p.progress
            && let Some(step) = a.lookup
        {
            let reviewing = step >= disksora_uninstall::scan::ShortcutStage::Files as usize;
            let mut steps = col()
                .px_4()
                .py_3()
                .gap_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr(if reviewing {
                            "shortcut.analyzing"
                        } else {
                            "shortcut.finding"
                        })),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .truncate()
                        .child(a.item.clone()),
                );
            for (i, key) in crate::software::SHORTCUT_STEPS
                .iter()
                .enumerate()
                .take(step + 1)
                .skip(if reviewing {
                    disksora_uninstall::scan::ShortcutStage::Files as usize
                } else {
                    0
                })
            {
                let current = i == step;
                steps = steps.child(
                    row()
                        .gap_2()
                        .when(current, |r| {
                            r.child(
                                component::spinner::Spinner::new()
                                    .with_size(px(16.))
                                    .color(c.accent),
                            )
                        })
                        .when(!current, |r| r.child(icon("circle-check", c.accent)))
                        .child(
                            div()
                                .text_color(if current { c.text } else { c.muted })
                                .child(tr(key)),
                        ),
                );
            }
            return body.child(steps).into_any_element();
        }
        if p.shortcut_active && p.dialog.is_some() {
            return body.into_any_element();
        }
        if p.shortcut_active {
            return body
                .child(div().p_4().child(self.status.clone()))
                .into_any_element();
        }
        if !p.associating() {
            body = body.child(self.software_tabs(c, cx));
        }
        if p.show_placeholders() {
            return body.child(self.software_placeholders(c)).into_any_element();
        }
        let Some(v) = &p.view else {
            if p.progress.is_some() {
                return body.into_any_element();
            }
            return body
                .child(div().p_4().child(self.status.clone()))
                .into_any_element();
        };
        let mut tools = row()
            .flex_wrap()
            .flex_none()
            .px_3()
            .py_2()
            .bg(c.panel)
            .when(PROGRAMS.contains(&p.id()), |r| {
                r.child(self.program_filter(cx))
            })
            .when(!v.rows.is_empty(), |r| {
                r.child(
                    div()
                        .w(px(if wide { 300. } else { 212. }))
                        .child(field_input(p.search.as_ref().unwrap()).cleanable(true)),
                )
                .child(div().text_size(px(12.)).text_color(c.muted).child(format!(
                    "{}/{}{}   ·   {}{}",
                    p.selection.visible.len(),
                    v.rows.len(),
                    tr("items"),
                    tr("selected"),
                    p.selection.marked.len()
                )))
            });
        if (!self.running() || p.dialog.is_some()) && !v.rows.is_empty() {
            if !p.selection.visible.is_empty() && !matches!(p.id(), "associate" | "trace") {
                tools = tools.child(action(
                    "select-all",
                    tr(if p.id() == "leftovers" && !v.shortcut_review {
                        "suggestions"
                    } else {
                        "all"
                    }),
                    cx,
                    |this, cx| {
                        let p = &mut this.apps;
                        if let Some(v) = &p.view {
                            p.selection
                                .select(&v.rows, v.page.id == "leftovers" && !v.shortcut_review);
                        }
                        cx.notify();
                    },
                ));
            }
            if !p.selection.marked.is_empty() {
                tools = tools.child(action("clear", tr("clear"), cx, |this, cx| {
                    this.apps.selection.marked.clear();
                    cx.notify();
                }));
            }
        }
        if v.shortcut_review {
            body = body.child(
                row()
                    .px_3()
                    .py_2()
                    .bg(c.active)
                    .child(icon("triangle-alert", c.accent))
                    .child(div().text_size(px(13.)).child(tr("shortcut.review"))),
            );
        }
        if !v.rows.is_empty() || v.page.program() {
            body = body.child(tools);
        }
        let editable = !self.running() || p.dialog.is_some();
        let has_form = matches!(p.id(), "trace" | "associate" | "startup" | "quarantine");
        if editable && has_form {
            body = body.child(self.software_commands(false, c, cx));
            if p.id() == "startup" && p.adding {
                body = body.child(self.startup_form(c, cx));
            }
        }
        body = body.child(div().h(px(1.)).bg(c.border).flex_none());
        if p.selection.visible.is_empty() {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(c.muted)
                    .child(if p.progress.is_some() {
                        String::new()
                    } else if self.running() && p.dialog.is_none() && p.loading.is_none() {
                        self.status.clone()
                    } else if v.rows.is_empty() {
                        v.empty.clone()
                    } else {
                        tr("no_match")
                    }),
            );
        } else {
            body = body.child(self.software_list(c, false, wide, cx));
        }
        // Keep the row under the pointer stationary when the first selection is made.
        if editable
            && !p.associating()
            && !p.selection.marked.is_empty()
            && !(p.id() == "startup" && p.adding)
        {
            body = body.child(
                self.software_commands(true, c, cx)
                    .border_t_1()
                    .border_color(c.border),
            );
        }
        if p.progress.is_some()
            || (p.report.is_some() && p.expanded)
            || (p.id() == "updates" && !v.rows.is_empty())
        {
            return body.into_any_element();
        }
        body.child(
            div()
                .px_3()
                .py_2()
                .text_size(px(12.))
                .text_color(c.muted)
                .flex_none()
                .child(v.page.label("hint")),
        )
        .into_any_element()
    }
}
