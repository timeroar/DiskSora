use super::*;
use crate::software::Activity;
use disksora_software::OperationReport;
use std::sync::atomic::Ordering;

fn groups(report: &OperationReport) -> [(&'static str, &[String]); 3] {
    [
        (
            if report.updates {
                "updates.ok"
            } else if report.quarantine {
                "move.ok"
            } else {
                "uninstall.ok"
            },
            &report.verified,
        ),
        (
            if report.updates {
                "updates.failed"
            } else if report.quarantine {
                "move.failed"
            } else {
                "uninstall.problem"
            },
            &report.issues,
        ),
        ("uninstall.skip", &report.skipped),
    ]
}

fn report_lines(report: &OperationReport) -> Vec<String> {
    let mut lines = Vec::new();
    for (key, items) in groups(report) {
        let label = tr(key);
        for item in items {
            lines.push(format!("{label}   ·   {item}"));
        }
    }
    if report.restart {
        lines.push(tr("uninstall.restart"));
    }
    lines
}

impl Desktop {
    fn disclosure(&self, label: String, c: Colors, cx: &Context<Self>) -> impl IntoElement {
        row()
            .flex_1()
            .min_w_0()
            .h_full()
            .id("software-activity")
            .cursor_pointer()
            .rounded_sm()
            .px_1()
            .hover(move |el| el.bg(c.active))
            .child(grow().font_weight(FontWeight::MEDIUM).child(label.clone()))
            .child(div().text_color(c.accent).child(if self.apps.expanded {
                tr("uninstall.fold")
            } else {
                tr("details")
            }))
            .child(icon(
                if self.apps.expanded {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                c.accent,
            ))
            .tooltip(move |_, cx| cx.new(|_| FileTip(label.clone(), c)).into())
            .on_click(cx.listener(|this, _, _, cx| this.toggle_activity(cx)))
    }

    fn toggle_activity(&mut self, cx: &mut Context<Self>) {
        self.apps.expanded = !self.apps.expanded;
        if self.apps.expanded
            && let Some(a) = &self.apps.progress
            && let Some((done, _)) = a.position
        {
            a.scroll.scroll_to_item(done, ScrollStrategy::Center);
        }
        cx.notify();
    }

    pub(in crate::ui) fn software_footer(&self, c: Colors, cx: &Context<Self>) -> Option<Div> {
        let base = col()
            .flex_none()
            .bg(c.panel)
            .border_t_1()
            .border_color(c.border);
        let line = row()
            .h(px(40.))
            .px_3()
            .py_1()
            .text_size(px(13.))
            .flex_none();
        if let Some(a) = &self.apps.progress {
            return Some(self.activity_panel(base, line, a, c, cx));
        }
        if self.apps.loading.is_some() {
            // The initial placeholder already has its own status above the rows.
            return Some(if self.apps.show_placeholders() {
                div()
            } else {
                self.list_loading_status(c)
                    .h(px(38.))
                    .border_t_1()
                    .border_color(c.border)
            });
        }
        if self.busy {
            return None;
        }
        let report = self.apps.report.as_ref()?;
        let attention = !report.issues.is_empty() || !report.skipped.is_empty() || report.restart;
        let mut label = tr(if report.updates {
            "updates.report"
        } else if report.quarantine {
            "move.report"
        } else {
            "uninstall.report"
        });
        for (key, items) in groups(report) {
            if !items.is_empty() {
                label.push_str(&format!("    {} {}", tr(key), items.len()));
            }
        }
        if report.restart {
            label.push_str(&format!("    {}", tr("uninstall.restart")));
        }
        let line = line
            .child(icon(
                if attention {
                    "triangle-alert"
                } else {
                    "circle-check"
                },
                if attention {
                    rgb(0xe39436).into()
                } else {
                    c.accent
                },
            ))
            .child(self.disclosure(label, c, cx))
            .child(action("batch-dismiss", t("btn.close"), cx, |this, cx| {
                this.apps.report = None;
                this.apps.expanded = false;
                cx.notify();
            }));
        let mut footer = base;
        if self.apps.expanded {
            let mut tools = row().px_3().py_1().flex_none().flex_wrap().child(
                grow()
                    .text_color(c.muted)
                    .text_size(px(12.))
                    .child(tr("uninstall.copy_hint")),
            );
            if report.updates {
                tools = tools.child(action(
                    "recheck-updates",
                    tr("updates.recheck"),
                    cx,
                    |this, cx| this.software_action("updates", "refresh", cx),
                ));
            } else if !report.quarantine
                && (!report.issues.is_empty() || !report.skipped.is_empty())
            {
                tools = tools.child(action(
                    "recheck",
                    tr("uninstall.recheck"),
                    cx,
                    |this, cx| this.software_action(this.apps.id(), "recheck", cx),
                ));
            }
            tools = tools.child(action("batch-save", tr("uninstall.save"), cx, |this, _| {
                if let Some(report) = &this.apps.report
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name(if report.updates {
                            "DiskSora-updates.txt"
                        } else if report.quarantine {
                            "DiskSora-quarantine.txt"
                        } else {
                            "DiskSora-uninstall.txt"
                        })
                        .add_filter("Text", &["txt"])
                        .save_file()
                    && let Err(e) = std::fs::write(path, report_lines(report).join("\r\n"))
                {
                    operations::info(&tr("failed"), &e.to_string());
                }
            }));
            let count = groups(report)
                .iter()
                .map(|(_, items)| items.len())
                .sum::<usize>();
            let list = uniform_list(
                "software-log",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    let Some(report) = &this.apps.report else {
                        return vec![];
                    };
                    range
                        .filter_map(|i| {
                            let mut index = i;
                            for (key, items) in groups(report) {
                                if let Some(item) = items.get(index) {
                                    let tip = item.clone();
                                    let text = tip.clone();
                                    return Some(
                                        row()
                                            .id(("software-log", i))
                                            .h(px(30.))
                                            .px_4()
                                            .w_full()
                                            .cursor_pointer()
                                            .hover(move |d| d.bg(c.active))
                                            .child(
                                                div()
                                                    .text_color(match key {
                                                        "updates.ok" => c.accent,
                                                        "updates.failed" => rgb(0xd85c38).into(),
                                                        _ => c.muted,
                                                    })
                                                    .child(tr(key)),
                                            )
                                            .child(grow().child(
                                                item.lines().next().unwrap_or_default().to_owned(),
                                            ))
                                            .tooltip(move |_, cx| {
                                                cx.new(|_| FileTip(tip.clone(), c)).into()
                                            })
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    text.clone(),
                                                ))
                                            })),
                                    );
                                }
                                index -= items.len();
                            }
                            None
                        })
                        .collect()
                }),
            )
            .w_full()
            .h(px(count.min(5) as f32 * 30.))
            .bg(c.bg);
            footer = footer.child(tools).child(list);
        }
        Some(footer.child(line))
    }

    fn activity_panel(
        &self,
        mut base: Div,
        line: Div,
        a: &Activity,
        c: Colors,
        cx: &Context<Self>,
    ) -> Div {
        let elapsed = a.start.elapsed();
        let seconds = elapsed.as_secs();
        let stopping = self
            .apps
            .cancel
            .as_ref()
            .is_some_and(|(signal, _)| signal.load(Ordering::Relaxed))
            && (a.position.is_some() || a.lookup.is_some());
        let mut label = tr(if stopping {
            "uninstall.stopping_short"
        } else {
            a.stage
        });
        if !a.item.is_empty() {
            label.push_str(&format!("   ·   {}", a.item));
        }
        if let Some((done, total)) = a.position
            && total > 1
        {
            label = format!("{} / {total}    {label}", done + 1);
        }
        let mut line = line
            .child(
                div()
                    .id("software-elapsed")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_activity(cx)))
                    .text_color(c.muted)
                    .child(format!(
                        "{:02}:{:02}:{:02}",
                        seconds / 3600,
                        seconds / 60 % 60,
                        seconds % 60
                    )),
            )
            .child(self.disclosure(label, c, cx));
        if let Some(key) = a.stop
            && !stopping
            && self.apps.cancel.is_some()
        {
            line = line.child(action("stop-batch", tr(key), cx, |this, cx| {
                if let Some((signal, _)) = &this.apps.cancel {
                    signal.store(true, Ordering::Relaxed);
                    this.status = tr(
                        if this
                            .apps
                            .progress
                            .as_ref()
                            .is_some_and(|a| a.lookup.is_some())
                        {
                            "uninstall.stopping_short"
                        } else if this.apps.id() == "updates" {
                            "updates.stopping"
                        } else {
                            "uninstall.stopping"
                        },
                    );
                    cx.notify();
                }
            }));
        }
        // Solid = processed queue entries. Moving segment = waiting, never an estimated %.
        let fraction = a
            .position
            .map_or(0., |(done, total)| done as f32 / total.max(1) as f32);
        let span = a.position.map_or(1., |(_, total)| 1. / total.max(1) as f32);
        let wave = 0.5 - 0.5 * (elapsed.as_secs_f32() * 3.2).cos();
        let track = div()
            .id("software-progress-track")
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_activity(cx)))
            .relative()
            .w_full()
            .h(px(4.))
            .bg(c.border)
            .rounded_sm()
            .overflow_hidden()
            .child(div().absolute().h_full().w(relative(fraction)).bg(c.accent))
            .child(
                div()
                    .absolute()
                    .h_full()
                    .left(relative(fraction + span * 0.78 * wave))
                    .w(relative(span * 0.22))
                    .bg(c.accent.opacity(0.58)),
            );
        if self.apps.expanded {
            let message = if stopping {
                tr(if self.apps.id() == "updates" {
                    "updates.stopping"
                } else {
                    "uninstall.stopping"
                })
            } else if !a.output.is_empty() {
                format!("{}   ·   {}", tr("updates.output"), a.output)
            } else {
                tr(a.hint)
            };
            base = base.child(
                div()
                    .id("activity-hint")
                    .px_4()
                    .py_2()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .truncate()
                    .child(message.clone())
                    .tooltip(move |_, cx| cx.new(|_| FileTip(message.clone(), c)).into()),
            );
            if a.position.is_some() && !a.queue.is_empty() {
                base = base.child(
                    col()
                        .bg(c.bg)
                        .h(px(a.queue.len().min(4) as f32 * 50.))
                        .overflow_hidden()
                        .child(self.software_list(c, true, true, cx)),
                );
            }
        }
        base.child(track).child(line)
    }
}

#[cfg(test)]
mod tests {
    use super::{OperationReport, report_lines, tr};

    #[test]
    fn logs_include_all_outcomes_and_only_user_visible_data() {
        let report = OperationReport {
            verified: vec!["A".into()],
            issues: vec!["B 1603".into()],
            skipped: vec!["C".into()],
            restart: true,
            ..Default::default()
        };
        let lines = report_lines(&report);
        assert_eq!(lines.len(), 4);
        assert!(lines[0].ends_with("A") && lines[1].ends_with("B 1603") && lines[2].ends_with("C"));
        assert_eq!(lines[3], tr("uninstall.restart"));
        let quarantine = OperationReport {
            quarantine: true,
            verified: vec!["A".into()],
            ..Default::default()
        };
        assert!(report_lines(&quarantine)[0].starts_with(&tr("move.ok")));
        let update = OperationReport {
            updates: true,
            ..report
        };
        let lines = report_lines(&update);
        assert!(lines[0].starts_with(&tr("updates.ok")));
        assert!(lines[1].starts_with(&tr("updates.failed")));
    }
}
