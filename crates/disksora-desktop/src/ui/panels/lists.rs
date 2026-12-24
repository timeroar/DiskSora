use super::*;
use disksora_engine::thumb;
use std::sync::Arc;

impl FileTip {
    pub(in crate::ui) fn for_row(
        self,
        tool: ToolKind,
        path: &Path,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let image = ImageTip::path_for(tool, path);
        move |_, cx| {
            let details = FileTip(self.0.clone(), self.1);
            if let Some(path) = &image {
                cx.new(|cx| ImageTip::new(path.clone(), details, cx)).into()
            } else {
                cx.new(|_| details).into()
            }
        }
    }
}

struct ImageTip {
    details: FileTip,
    image: Option<Arc<RenderImage>>,
}

impl ImageTip {
    const SIDE: u32 = 192;

    fn path_for(tool: ToolKind, path: &Path) -> Option<PathBuf> {
        (tool == SimilarImages && thumb::is_image_path(path)).then(|| path.to_owned())
    }

    fn load(path: &Path) -> Option<Arc<RenderImage>> {
        let thumb = thumb::load_thumb(path, Self::SIDE).ok()?;
        crate::media::render(thumb.width, thumb.height, thumb.rgba)
    }

    fn new(path: PathBuf, details: FileTip, cx: &mut Context<Self>) -> Self {
        let work = cx
            .background_executor()
            .spawn(async move { Self::load(&path) });
        cx.spawn(async move |weak, cx| {
            if let Some(image) = work.await {
                let _ = weak.update(cx, |tip, cx| {
                    tip.image = Some(image);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.on_release(|tip, cx| {
            if let Some(image) = tip.image.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Self {
            details,
            image: None,
        }
    }
}

impl Render for ImageTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.details
            .body()
            .when_some(self.image.as_ref(), |body, image| {
                body.child(
                    img(image.clone())
                        .mt_2()
                        .w_full()
                        .h(px(Self::SIDE as f32))
                        .object_fit(ObjectFit::Contain),
                )
            })
    }
}

impl Desktop {
    fn index(&self, i: usize) -> usize {
        if self.query.is_empty() && self.sort.is_none() {
            i
        } else {
            self.visible.get(i).copied().unwrap_or(usize::MAX)
        }
    }
    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let search = self.search.get_or_insert_with(|| {
            let input = cx.new(|cx| {
                component::input::InputState::new(window, cx).placeholder(t("label.search"))
            });
            cx.subscribe(
                &input,
                |this, source, event: &component::input::InputEvent, cx| {
                    if matches!(event, component::input::InputEvent::Change)
                        && this.search.as_ref() == Some(&source)
                    {
                        this.query = source.read(cx).value().to_lowercase();
                        this.filter();
                        cx.notify();
                    }
                },
            )
            .detach();
            input
        });
        div().w(px(185.)).child(field_input(search).cleanable(true))
    }
    pub(in crate::ui) fn files(
        &mut self,
        tool: ToolKind,
        c: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let search = self.search(window, cx);
        let r = &self.results[&tool];
        let count = if self.query.is_empty() && self.sort.is_none() {
            r.rows.len()
        } else {
            self.visible.len()
        };
        let grouped = matches!(r.data.as_deref(), Some(ToolResult::Duplicates { .. }));
        let mut controls = row()
            .flex_wrap()
            .min_h(px(41.))
            .px_3()
            .flex_none()
            .bg(c.panel)
            .child(self.select_menu(tool, cx))
            .child(self.sort_menu(cx))
            .child(self.rule_menu(tool, grouped, cx))
            .child(search);
        if tool == BigFiles && self.disk.is_some() {
            controls = controls.child(action("big-tree", t("label.disk_tree"), cx, |this, cx| {
                this.show_tree = true;
                this.filter();
                cx.notify()
            }))
        }
        if let Some(i) = self.selected
            && let Some(e) = r.entry(self.index(i))
            && crate::media::supported(e.path)
        {
            let idx = self.index(i);
            let path = e.path.to_owned();
            controls = controls.child(action(
                "preview",
                t("label.preview"),
                cx,
                move |this, cx| this.previews(vec![path.clone()], cx),
            ));
            if let Row::File(g, f) = r.rows[idx]
                && let Some(ToolResult::Duplicates { groups, .. }) = r.data.as_deref()
            {
                let files = &groups[g].files;
                if let Some(other) = files
                    .iter()
                    .enumerate()
                    .find(|(j, item)| *j != f && crate::media::supported(&item.path))
                {
                    let pair = vec![e.path.to_owned(), other.1.path.clone()];
                    controls =
                        controls.child(action("compare", t("btn.compare"), cx, move |this, cx| {
                            this.previews(pair.clone(), cx)
                        }));
                }
            }
        }
        let matches = if self.query.is_empty() {
            r.files
        } else {
            self.visible
                .iter()
                .filter(|&&i| !matches!(r.rows[i], Row::Header(_)))
                .count()
        };
        controls = controls.child(
            grow()
                .text_right()
                .text_color(c.muted)
                .child(format!("{}   /   {}", matches, r.files)),
        );
        // The engine stores the ranking in size order in either direction.
        // Sorting/searching changes only visible indices, not these endpoints.
        let peak = if tool == BigFiles {
            [0, r.rows.len().saturating_sub(1)]
                .into_iter()
                .filter_map(|i| r.entry(i))
                .map(|e| e.bytes)
                .max()
                .unwrap_or(1)
                .max(1)
        } else {
            1
        };
        let list = uniform_list(
            ("files", tool as usize),
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let index = this.index(i);
                        let r = &this.results[&tool];
                        if let Row::Header(g) = r.rows[index]
                            && let Some(ToolResult::Duplicates { groups, .. }) = r.data.as_deref()
                        {
                            let group = &groups[g];
                            return row()
                                .w_full()
                                .h(px(42.))
                                .px_3()
                                .bg(c.panel)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(icon("copy", c.accent))
                                .child(format!(
                                    "#{}    × {}     {}",
                                    g + 1,
                                    group.files.len(),
                                    bytes(group.reclaimable)
                                ))
                                .into_any_element();
                        }
                        let entry = r.entry(index).unwrap();
                        let mut name = entry
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        if let (Row::Flat(n), Some(ToolResult::Flat { items, .. })) =
                            (r.rows[index], r.data.as_deref())
                            && let Some(new) = &items[n].suggested_name
                        {
                            name = format!("{name}  →  {new}");
                        }
                        let dir = entry
                            .path
                            .parent()
                            .unwrap_or(Path::new(""))
                            .display()
                            .to_string();
                        let checked = r.checked.contains(&index);
                        let modified = chrono::DateTime::from_timestamp(entry.modified as i64, 0)
                            .filter(|_| entry.modified != 0)
                            .map(|d| {
                                d.with_timezone(&chrono::Local)
                                    .format("%Y-%m-%d")
                                    .to_string()
                            })
                            .unwrap_or_default();
                        let check = div()
                            .id(("check", i))
                            .flex_none()
                            .p_1()
                            .cursor_pointer()
                            .child(icon(
                                if entry.reference {
                                    "star"
                                } else if checked {
                                    "circle-check"
                                } else {
                                    "square"
                                },
                                if checked { c.accent } else { c.muted },
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(r) = this.results.get_mut(&tool) {
                                    r.toggle(index);
                                    cx.notify()
                                }
                            }));
                        let tip = format!(
                            "{}\n{}   {}\n{}",
                            entry.path.display(),
                            bytes(entry.bytes),
                            modified,
                            crate::labels::localize_tool_extra(entry.detail)
                        );
                        row()
                            .w_full()
                            .h(px(42.))
                            .id(("file", i))
                            .tooltip(FileTip(tip, c).for_row(tool, entry.path))
                            .px_3()
                            .border_b_1()
                            .border_color(c.border)
                            .when(this.selected == Some(i), |d| d.bg(c.active))
                            .hover(move |d| d.bg(c.panel))
                            .child(check)
                            .child(
                                col()
                                    .w(px(this.config.col_name_width))
                                    .flex_grow(1.)
                                    .min_w_0()
                                    .child(div().truncate().line_height(px(19.)).child(name))
                                    .child(
                                        div()
                                            .truncate()
                                            .line_height(px(16.))
                                            .text_size(px(12.))
                                            .text_color(c.muted)
                                            .child(dir),
                                    ),
                            )
                            .child(if tool == BigFiles {
                                div().w(px(this.config.col_meta_width)).child(bar(
                                    entry.bytes as f32 / peak as f32,
                                    c.accent,
                                    c,
                                ))
                            } else {
                                value(
                                    crate::labels::localize_tool_extra(entry.detail),
                                    this.config.col_meta_width,
                                )
                                .text_color(c.accent)
                            })
                            .child(value(bytes(entry.bytes), 94.))
                            .child(value(modified, 94.).text_color(c.muted).text_size(px(12.)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.keyboard.focus(window, cx);
                                this.selected = Some(i);
                                cx.notify()
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    if let Some(e) =
                                        this.results.get(&tool).and_then(|r| r.entry(index))
                                    {
                                        let p = e.path.to_owned();
                                        this.selected = Some(i);
                                        this.menu(p, Target::Result, event.position, window, cx);
                                    }
                                }),
                            )
                            .into_any_element()
                    })
                    .collect()
            }),
        )
        .w_full()
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        let mut commands = row()
            .px_3()
            .flex_wrap()
            .min_h(px(46.))
            .flex_none()
            .border_t_1()
            .border_color(c.border)
            .child(grow().text_color(c.accent).child(i18n::tf(
                "label.selected",
                &[
                    ("n", &r.checked.len().to_string()),
                    ("size", &bytes(r.bytes)),
                ],
            )));
        if !self.running() && !r.partial && !r.checked.is_empty() {
            use crate::batch::Action;
            let commands_for_tool: &[(&str, Action)] = match tool {
                Duplicates => &[
                    ("btn.hardlink", Action::Hard),
                    ("btn.symlink", Action::Soft),
                ],
                BadExtensions | BadNames => &[("btn.rename", Action::Rename)],
                ExifRemover => &[("btn.exif", Action::Exif)],
                VideoOptimizer => &[("tool.video_optimizer", Action::Video)],
                _ => &[],
            };
            for &(key, op) in commands_for_tool {
                commands = commands.child(action(key, t(key), cx, move |this, cx| {
                    this.special(op, cx)
                }));
            }
            if !matches!(tool, ExifRemover | VideoOptimizer) {
                commands = commands
                    .child(action("copy", t("btn.copy_dest"), cx, |this, cx| {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            this.clean(CleanDestination::Copy(p), cx)
                        }
                    }))
                    .child(action("move", t("btn.move"), cx, |this, cx| {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            this.clean(CleanDestination::Move(p), cx)
                        }
                    }))
                    .child(action("clean", t("btn.clean"), cx, |this, cx| {
                        this.clean(CleanDestination::RecycleBin, cx)
                    }));
            }
        }
        col()
            .flex_1()
            .when(r.partial, |d| {
                d.child(div().px_3().text_color(c.muted).child(t("label.stopped")))
            })
            .child(controls)
            .when(count == 0 && !r.partial, |d| {
                let message = if r.files > 0 {
                    "filter.no_search"
                } else if tool == BigFiles {
                    "filter.no_big"
                } else {
                    "label.no_results"
                };
                d.child(
                    row()
                        .p_4()
                        .flex_wrap()
                        .text_color(c.muted)
                        .child(t(message))
                        .when(r.files == 0 && !self.running(), |row| {
                            row.child(self.option_button(
                                "empty-filters",
                                Section::Filters,
                                "btn.filters",
                                cx,
                            ))
                        }),
                )
            })
            .child(list)
            .when(tool == BrokenFiles, |d| {
                let Some(entry) = self.selected.and_then(|i| r.entry(self.index(i))) else {
                    return d;
                };
                let path = entry.path.display().to_string();
                let width = (f32::from(window.viewport_size().width) - 340.).max(250.);
                let mut details = col()
                    .id("broken-details")
                    .min_w_0()
                    .flex_1()
                    .max_h(px(132.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .text_color(c.accent)
                            .child(crate::labels::localize_tool_extra(entry.detail)),
                    );
                for part in wrap_path(&path, (width / 9.) as usize) {
                    details = details.child(div().flex_none().child(part));
                }
                d.child(
                    row()
                        .flex_none()
                        .border_t_1()
                        .border_color(c.border)
                        .bg(c.panel)
                        .px_3()
                        .py_2()
                        .child(details)
                        .child(action(
                            "copy-path",
                            t("prefs.copy_path"),
                            cx,
                            move |_, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))
                            },
                        )),
                )
            })
            .child(commands)
            .into_any_element()
    }

    pub(in crate::ui) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(windows)]
        if self.page == Page::Software
            && self.apps.expanded
            && self.sheet.is_none()
            && self.apps.dialog.is_none()
            && event.keystroke.key == "escape"
        {
            self.apps.expanded = false;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        #[cfg(windows)]
        if self.apps.dialog.is_some() {
            if event.keystroke.key == "escape" {
                self.answer_software(false, cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.popup.is_some() {
            return self.menu_key(event, window, cx);
        }
        if self.prompt.is_some() {
            match event.keystroke.key.as_str() {
                "escape" => {
                    self.prompt = None;
                    self.keyboard.focus(window, cx);
                    cx.notify()
                }
                "enter" => self.accept_prompt(window, cx),
                _ => {}
            }
            return;
        }
        if self.sheet.is_some() {
            if event.keystroke.key == "escape" {
                self.sheet = None;
                self.keyboard.focus(window, cx);
                cx.notify()
            }
            return;
        }
        if event.keystroke.key == "escape" && self.job.is_some() {
            self.stop_scan(cx);
            return;
        }
        if !self.keyboard.is_focused(window) {
            return;
        }
        let Some(tool) = self.current() else { return };
        let key = event.keystroke.key.as_str();
        if tool == DiskUsage || self.show_tree {
            let Some(d) = &mut self.disk else { return };
            if key == "backspace" {
                self.up_directory(cx);
                return;
            }
            let pos = self.selected.and_then(|id| {
                d.rows
                    .iter()
                    .enumerate()
                    .position(|(i, r)| r.0 == id && self.group_selected == d.is_group(i))
            });
            if matches!(key, "up" | "down") && !d.rows.is_empty() {
                let i = if key == "down" {
                    pos.map_or(0, |i| (i + 1).min(d.rows.len() - 1))
                } else {
                    pos.map_or(d.rows.len() - 1, |i| i.saturating_sub(1))
                };
                d.picked.clear();
                if !d.is_group(i) {
                    d.picked.insert(d.rows[i].0);
                }
                self.selected = Some(d.rows[i].0);
                self.group_selected = d.is_group(i);
                self.scroll.scroll_to_item(i, ScrollStrategy::Center);
                cx.notify();
                return;
            }
            if key == "escape" {
                d.picked.clear();
                self.selected = None;
                cx.notify();
                return;
            }
            if key == "delete" && !d.picked.is_empty() && !d.is_live() {
                cx.stop_propagation();
                self.tree_delete(event.keystroke.modifiers.shift, cx);
                return;
            }
            if key == "f10" && event.keystroke.modifiers.shift && !d.picked.is_empty() {
                self.tree_menu(point(px(335.), px(245.)), window, cx);
                return;
            }
            let Some(i) = pos else { return };
            let id = d.rows[i].0;
            let group = d.is_group(i);
            let dir = d.node(id).folder.is_some();
            match key {
                "enter" | "left" | "right" if group => {
                    if key == "left" || (key == "enter" && d.expanded_files.contains(&id)) {
                        d.expanded_files.remove(&id);
                    } else {
                        d.expanded_files.insert(id);
                    }
                    d.rows_changed();
                }
                "right" if dir && !d.open.contains(&id) => d.toggle(id),
                "left" if dir && d.open.contains(&id) => d.toggle(id),
                "enter" if dir => self.open_node(id, cx),
                "enter" if !d.is_live() => {
                    let path = d.path(id);
                    self.context_action(path, Target::File, "space.open", String::new(), cx)
                }

                "f10" if event.keystroke.modifiers.shift => {
                    let target = if group {
                        Target::Group
                    } else if dir {
                        Target::Directory
                    } else {
                        Target::File
                    };
                    let path = d.path(id);
                    self.menu(path, target, point(px(335.), px(245.)), window, cx);
                }
                _ => return,
            }
            cx.notify();
            return;
        }
        let Some(r) = self.results.get(&tool) else {
            return;
        };
        let n = if self.query.is_empty() && self.sort.is_none() {
            r.rows.len()
        } else {
            self.visible.len()
        };
        if n == 0 {
            return;
        }
        match key {
            "up" | "down" => {
                let i = self.selected.map_or(0, |i| {
                    if key == "up" {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(n - 1)
                    }
                });
                self.selected = Some(i);
                self.scroll.scroll_to_item(i, ScrollStrategy::Center);
            }
            "space" => {
                if let Some(i) = self.selected {
                    let index = self.index(i);
                    self.results.get_mut(&tool).unwrap().toggle(index)
                }
            }
            "f10" if event.keystroke.modifiers.shift => {
                if let Some(entry) = self.selected.and_then(|i| r.entry(self.index(i))) {
                    self.menu(
                        entry.path.to_owned(),
                        Target::Result,
                        point(px(335.), px(245.)),
                        window,
                        cx,
                    );
                }
            }
            "delete" => self.clean(CleanDestination::RecycleBin, cx),
            "escape" => self.selected = None,
            "enter" => {
                if let Some(p) = self
                    .selected
                    .and_then(|i| r.entry(self.index(i)))
                    .map(|e| e.path.to_owned())
                {
                    self.open_folder(&p, cx)
                }
            }
            _ => return,
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{ImageTip, SimilarImages, ToolKind};
    use gpui_kit::size;
    use std::path::Path;

    #[test]
    fn only_similar_image_files_get_a_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.PNG");
        for &tool in ToolKind::all() {
            assert_eq!(
                ImageTip::path_for(tool, &path).is_some(),
                tool == SimilarImages
            );
        }
        assert!(ImageTip::path_for(SimilarImages, Path::new("clip.mp4")).is_none());
        assert!(ImageTip::load(&path).is_none());
        std::fs::write(&path, b"invalid").unwrap();
        assert!(ImageTip::load(&path).is_none());
        image::RgbImage::new(640, 320).save(&path).unwrap();
        let image = ImageTip::load(&path).unwrap();
        assert_eq!(
            image.size(0),
            size(ImageTip::SIDE.into(), (ImageTip::SIDE / 2).into())
        );
    }
}
