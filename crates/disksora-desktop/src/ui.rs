use super::*;
use crate::disk::Order;
use crate::results::Row;
use disksora_engine::{CleanDestination, ToolKind::*, ToolResult, i18n::t, selection::KeepRule};
use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        input::Input,
    },
    prelude::FluentBuilder,
};
use std::path::Path;
mod overview;
mod panels;
mod saved;
mod toolbar;
use component::Disableable;
mod context;
mod extras;
pub(crate) mod icons;
mod options;
#[cfg(windows)]
mod shell_popup;
pub(crate) use context::{Popup, Prompt, Target};
use options::Section;
pub(crate) enum Sheet {
    Edit(options::Editor),
    Clean(disksora_engine::CleanPlan),
    Details(String, Vec<String>),
    Help,
    Preview(std::sync::Arc<()>, Vec<crate::media::Preview>),
    External(Entity<component::input::InputState>),
    Library(bool, Vec<PathBuf>),
}
#[cfg(windows)]
mod software_panel;

#[derive(Clone, Copy)]
pub(crate) struct Colors {
    pub bg: Hsla,
    pub panel: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub border: Hsla,
    pub active: Hsla,
}
#[derive(PartialEq, Clone, Copy)]
pub(crate) enum SettingsTab {
    Basic,
    Presets,
    Maintenance,
    Software,
}
const PALETTE: [(u32, u32, u32, u32); 6] = [
    (0x007c78, 0x50cec0, 0xdaf1ed, 0x204444),
    (0x2061bb, 0x83baff, 0xe2efff, 0x203c5c),
    (0x6346bb, 0xb9a3ff, 0xeee9ff, 0x3b3257),
    (0xa73668, 0xff9ec5, 0xfbe5ef, 0x532d43),
    (0xa14b13, 0xffb979, 0xffebdb, 0x513624),
    (0x337440, 0x8bda91, 0xe2f3e4, 0x263f31),
];
impl Colors {
    fn new(dark: bool, index: usize) -> Self {
        let (light, night, tint, shade) = PALETTE[index];
        let pick = |a, b| Hsla::from(rgb(if dark { b } else { a }));
        Self {
            bg: pick(0xffffff, 0x17252b),
            panel: pick(0xf2f6f7, 0x101c21),
            text: pick(0x18303b, 0xe4eef1),
            muted: pick(0x526b77, 0xa0b6c0),
            accent: pick(light, night),
            border: pick(0xdde6e9, 0x2b4049),
            active: pick(tint, shade),
        }
    }
}
pub(crate) fn number(n: u64) -> String {
    let s = n.to_string();
    let mut result = String::new();
    for (i, d) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            result.push(',')
        }
        result.push(d)
    }
    result
}
pub(crate) fn bytes(n: u64) -> String {
    humansize::format_size(n, humansize::BINARY)
}
pub(crate) fn tool_id(tool: ToolKind) -> &'static str {
    match tool {
        Duplicates => "duplicates",
        SimilarImages => "similar_images",
        SimilarVideos => "similar_videos",
        SameMusic => "same_music",
        DiskUsage => "disk_usage",
        BigFiles => "big_files",
        EmptyFiles => "empty_files",
        EmptyFolders => "empty_folders",
        Temporary => "temporary",
        BrokenFiles => "broken_files",
        BadExtensions => "bad_extensions",
        BadNames => "bad_names",
        InvalidSymlinks => "invalid_symlinks",
        ExifRemover => "exif_remover",
        VideoOptimizer => "video_optimizer",
    }
}
pub(crate) fn title(tool: ToolKind) -> String {
    t(&format!("tool.{}", tool_id(tool)))
}
pub(crate) fn scan_title(tool: ToolKind) -> String {
    if tool.is_free_space() {
        t("filter.shared")
    } else {
        title(tool)
    }
}
pub(crate) fn row() -> Div {
    div().flex().flex_row().items_center().gap_2()
}
fn col() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}
fn grow() -> Div {
    div().flex_1().min_w_0().truncate()
}
pub(crate) fn icon(name: &str, color: Hsla) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(16.))
        .flex_none()
        .text_color(color)
}
fn value(s: impl Into<SharedString>, width: f32) -> Div {
    div()
        .w(px(width))
        .flex_none()
        .text_right()
        .truncate()
        .child(s.into())
}
fn bar(ratio: f32, color: Hsla, c: Colors) -> Div {
    div()
        .w_full()
        .h(px(6.))
        .rounded_sm()
        .overflow_hidden()
        .bg(c.border)
        .child(div().h_full().bg(color).w(relative(ratio.clamp(0., 1.))))
}
// Keep emphasis independent of geometry, including dropdowns and destructive actions.
const CONTROL_HEIGHT: f32 = 30.;
fn field_input(input: &Entity<component::input::InputState>) -> Input {
    Input::new(input)
        .small()
        .min_h(px(CONTROL_HEIGHT))
        .max_h(px(CONTROL_HEIGHT))
}
fn button(id: impl Into<ElementId>) -> Button {
    Button::new(id)
        .small()
        .h(px(CONTROL_HEIGHT))
        .px_3()
        .flex_none()
}

fn action(
    id: &'static str,
    label: impl Into<SharedString>,
    cx: &Context<Desktop>,
    f: impl Fn(&mut Desktop, &mut Context<Desktop>) + 'static,
) -> Button {
    button(id)
        .label(label)
        .on_click(cx.listener(move |this, _, _, cx| f(this, cx)))
}
fn repository_links(c: Colors, cx: &Context<Desktop>) -> Div {
    let Some(url) = disksora_engine::app_update::repository_url() else {
        return row().child(t("update.github_pending"));
    };
    let link = |id: &'static str, label: String, url: String| {
        row()
            .id(id)
            .cursor_pointer()
            .text_color(c.accent)
            .when(id == "repository", |d| d.child(icon("github", c.accent)))
            .child(label)
            .child(icon("external-link", c.muted))
            .hover(|d| d.underline())
            .on_click(cx.listener(move |this, _, _, cx| {
                if open::that(&url).is_err() {
                    this.status = t("update.open_error");
                    cx.notify();
                }
            }))
    };
    row()
        .flex_wrap()
        .gap_4()
        .child(link("repository", url.clone(), url.clone()))
        .child(link(
            "releases",
            t("update.releases"),
            format!("{url}/releases"),
        ))
}

fn primary(
    id: &'static str,
    label: String,
    cx: &Context<Desktop>,
    f: impl Fn(&mut Desktop, &mut Context<Desktop>) + 'static,
) -> Button {
    action(id, label, cx, f).primary()
}

fn segments(c: Colors) -> Div {
    row()
        .min_w_0()
        .flex_wrap()
        .gap_0()
        .p(px(2.))
        .bg(c.panel)
        .border_1()
        .border_color(c.border)
        .rounded_md()
}

fn tab(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    c: Colors,
) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .px_2()
        .h(px(CONTROL_HEIGHT))
        .rounded_md()
        .text_size(px(13.))
        .cursor_pointer()
        .when(active, |d| {
            d.bg(c.active)
                .text_color(c.accent)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(move |d| d.bg(c.active).text_color(c.accent))
        .child(label.into())
}

impl Desktop {
    fn nav_item(
        &self,
        page: Page,
        key: &'static str,
        label: String,
        symbol: &str,
        c: Colors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let item = row()
            .id(key)
            .rounded_md()
            .px_3()
            .gap_3()
            .h(px(27.))
            .flex_none();
        if page.available_or_disk(&self.results) != page {
            return item
                .text_color(c.muted)
                .opacity(0.5)
                .child(icon(symbol, c.muted))
                .child(grow().child(label));
        }
        let active = self.page == page;
        let count = match page {
            Page::Scan(tool)
                if tool != DiskUsage && !self.job.as_ref().is_some_and(|j| j.covers(tool)) =>
            {
                self.results.get(&tool).map(|r| number(r.files as u64))
            }
            _ => None,
        };
        item.cursor_pointer()
            .when(active, |d| {
                d.bg(c.active)
                    .text_color(c.accent)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .hover(move |d| d.bg(c.active))
            .child(icon(symbol, if active { c.accent } else { c.muted }))
            .child(grow().child(label))
            .when_some(count, |el, n| {
                el.child(
                    div()
                        .text_size(px(12.))
                        .text_color(if active { c.accent } else { c.muted })
                        .child(n),
                )
            })
            .when(
                self.job
                    .as_ref()
                    .is_some_and(|j| page == Page::Scan(j.tool).available_or_disk(&self.results)),
                |d| d.child(icon("loader", c.accent)),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.keyboard.focus(window, cx);
                this.navigate(page, cx)
            }))
    }
    fn sidebar(&self, c: Colors, cx: &Context<Self>) -> Div {
        let mut items = col().id("navigation").overflow_y_scroll().flex_1().px_2();
        for (key, tools) in [
            (
                "nav.clean_dup",
                vec![
                    (Duplicates, "copy"),
                    (SimilarImages, "frame"),
                    (SimilarVideos, "play"),
                    (SameMusic, "mic"),
                ],
            ),
            (
                "nav.free_space",
                vec![
                    (DiskUsage, "chart-pie"),
                    (BigFiles, "hard-drive"),
                    (EmptyFiles, "file"),
                    (EmptyFolders, "folder"),
                    (Temporary, "delete"),
                ],
            ),
            (
                "nav.repair",
                vec![
                    (BrokenFiles, "triangle-alert"),
                    (BadExtensions, "file-text"),
                    (BadNames, "case-sensitive"),
                    (InvalidSymlinks, "network"),
                ],
            ),
            (
                "nav.media",
                vec![(ExifRemover, "inspector"), (VideoOptimizer, "cpu")],
            ),
        ] {
            items = items.child(
                div()
                    .pt_1()
                    .pb_1()
                    .px_3()
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .child(t(key)),
            );
            for (tool, symbol) in tools {
                items = items.child(self.nav_item(
                    Page::Scan(tool),
                    tool_id(tool),
                    title(tool),
                    symbol,
                    c,
                    cx,
                ));
            }
            if key == "nav.free_space" {
                items = items.child(self.nav_item(
                    Page::Software,
                    "software",
                    t("software.group"),
                    "layout-dashboard",
                    c,
                    cx,
                ));
            }
        }
        col()
            .w(px(174.))
            .flex_none()
            .bg(c.panel)
            .border_r_1()
            .border_color(c.border)
            .child(
                row()
                    .px_4()
                    .h(px(56.))
                    .flex_none()
                    .gap_2()
                    .child(
                        img(if cx.theme().is_dark() {
                            "brand/disksora-dark.png"
                        } else {
                            "brand/disksora.png"
                        })
                        .size(px(36.))
                        .flex_none(),
                    )
                    .child(
                        col()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .line_height(px(22.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(disksora_engine::PRODUCT_NAME),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .line_height(px(15.))
                                    .text_color(c.muted)
                                    .child(format!("v{}", disksora_engine::VERSION)),
                            ),
                    ),
            )
            .child(div().px_2().flex_none().child(self.nav_item(
                Page::Overview,
                "overview",
                t("nav.overview"),
                "layout-dashboard",
                c,
                cx,
            )))
            .child(items)
            .child(
                col()
                    .m_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(c.border)
                    .child(self.nav_item(
                        Page::Settings,
                        "settings",
                        t("nav.settings"),
                        "settings",
                        c,
                        cx,
                    )),
            )
    }
    fn toolbar(&self, c: Colors, cx: &Context<Self>) -> Div {
        let title = match self.page {
            Page::Overview => t("nav.overview"),
            Page::Scan(tool) => title(tool),
            Page::Settings => t("nav.settings"),
            Page::Software => t("software.group"),
        };
        let mut top = row()
            .px_4()
            .h(px(47.))
            .border_b_1()
            .border_color(c.border)
            .flex_none()
            .gap_2()
            .child(
                div()
                    .truncate()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            );
        if let Some(tool) = self.current() {
            top = self.scan_header(top, tool, cx);
        }
        #[cfg(windows)]
        if self.page == Page::Software {
            top = self.software_toolbar(top, cx);
        }
        top
    }
    fn home(&self, c: Colors, cx: &Context<Self>) -> AnyElement {
        let mut content = col()
            .id("locations")
            .overflow_y_scroll()
            .flex_1()
            .px_4()
            .py_3()
            .gap_1()
            .child(
                row()
                    .flex_none()
                    .h(px(34.))
                    .child(icon("hard-drive", c.accent))
                    .child(
                        grow()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("label.scan_location")),
                    )
                    .child(action("favorites", t("menu.favorites"), cx, |this, cx| {
                        this.library(false, cx)
                    }))
                    .child(action("shelf", t("menu.shelf"), cx, |this, cx| {
                        this.library(true, cx)
                    })),
            );
        for (i, (path, label, total, free)) in self.volumes.iter().enumerate() {
            let p = path.clone();
            let used = total.saturating_sub(*free);
            let ratio = used as f32 / (*total).max(1) as f32;
            content = content.child(
                row()
                    .id(("volume", i))
                    .h(px(62.))
                    .flex_none()
                    .cursor_pointer()
                    .px_4()
                    .gap_4()
                    .border_b_1()
                    .border_color(c.border)
                    .hover(move |d| d.bg(c.panel))
                    .child(icon("hard-drive", c.accent))
                    .child(
                        col()
                            .flex_1()
                            .gap_2()
                            .child(
                                row()
                                    .child(
                                        grow()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(format!("{}    {label}", path.display())),
                                    )
                                    .child(value(
                                        format!("{} / {}", bytes(used), bytes(*total)),
                                        210.,
                                    )),
                            )
                            .child(bar(
                                ratio,
                                if ratio > 0.9 {
                                    rgb(0xc17434).into()
                                } else {
                                    c.accent
                                },
                                c,
                            )),
                    )
                    .child(value(format!("{:.0}%", ratio * 100.), 50.).text_color(c.muted))
                    .child(icon("chevron-right", c.muted))
                    .on_click(cx.listener(move |this, _, _, cx| this.location(p.clone(), cx))),
            );
        }
        if !self.config.recent_paths.is_empty() {
            content = content.child(self.recent(c, cx).mt_2());
        }
        content.into_any_element()
    }
    fn scan_controls(parent: Div, job: &Job, cx: &Context<Self>) -> Div {
        let paused = job.control.state() == ScanState::Paused;
        parent
            .child(
                action(
                    "pause",
                    t(if paused { "btn.resume" } else { "btn.pause" }),
                    cx,
                    Self::pause,
                )
                .disabled(job.control.is_stop_requested()),
            )
            .child(
                action("stop", t("btn.stop"), cx, Self::stop_scan)
                    .disabled(job.control.is_stop_requested()),
            )
    }
    fn preview_progress(&self, job: &Job, c: Colors, cx: &Context<Self>) -> AnyElement {
        let event = job.progress.as_ref();
        let count = job.progress_count();
        let total = event.map_or(0, |e| e.total);
        let path = event
            .and_then(|e| e.current_path.as_ref())
            .or_else(|| self.preset.included.first())
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let amount = if total > 0 {
            format!("{} / {}", number(count), number(total))
        } else {
            number(count)
        };
        let panel = col()
            .w_full()
            .max_w(px(540.))
            .p_5()
            .gap_3()
            .rounded_lg()
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .child(
                row()
                    .child(icon("loader-circle", c.accent))
                    .child(
                        grow()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(job.stage_label()),
                    )
                    .child(div().text_color(c.accent).child(amount))
                    .child(div().text_color(c.muted).child(job.elapsed_label())),
            )
            .when(total > 0, |d| {
                d.child(bar(count as f32 / total as f32, c.accent, c))
            })
            .child(
                div()
                    .id("preview-scan-path")
                    .text_color(c.muted)
                    .truncate()
                    .child(path.clone())
                    .tooltip(move |_, cx| cx.new(|_| FileTip(path.clone(), c)).into()),
            )
            .child(Self::scan_controls(row().justify_end(), job, cx));
        col()
            .flex_1()
            .p_4()
            .items_center()
            .justify_center()
            .child(panel)
            .into_any_element()
    }
    fn footer(&self, c: Colors, cx: &Context<Self>) -> Div {
        #[cfg(windows)]
        if self.page == Page::Software
            && let Some(footer) = self.software_footer(c, cx)
        {
            return footer;
        }
        if !self.running() && self.needs_ffmpeg() && !self.ffmpeg.available {
            return self.ffmpeg_footer(c, cx);
        }
        let summary = if self.page == Page::Settings && self.status == t("label.scan_location") {
            t("nav.settings")
        } else {
            self.status
                .lines()
                .next()
                .unwrap_or_default()
                .replace('\r', " ")
        };
        let multiline = self.status.lines().count() > 1;
        let mut foot = row()
            .flex_none()
            .bg(c.panel)
            .px_3()
            .h(px(38.))
            .overflow_hidden()
            .border_t_1()
            .border_color(c.border)
            .text_size(px(12.))
            .text_color(c.muted)
            .child(icon(
                if self.running() {
                    "loader-circle"
                } else if multiline {
                    "triangle-alert"
                } else {
                    "circle-check"
                },
                if multiline {
                    rgb(0xd99130).into()
                } else {
                    c.accent
                },
            ))
            .child(grow().child(summary));
        if !self.running()
            && (multiline || (self.page == Page::Software && self.status.chars().count() > 38))
        {
            foot = foot.child(action(
                "messages",
                t("software.messages"),
                cx,
                |this, cx| {
                    this.sheet = Some(Sheet::Details(
                        t("software.messages"),
                        this.status.lines().map(String::from).collect(),
                    ));
                    cx.notify();
                },
            ));
        }
        if let Some(job) = self.job.as_ref() {
            foot = Self::scan_controls(foot, job, cx);
        }
        if let Some(progress) = &self.batch {
            foot = foot
                .child(format!(
                    "{}/{}",
                    progress.count.load(std::sync::atomic::Ordering::Relaxed),
                    progress.total
                ))
                .child(action("stop-batch", t("btn.stop"), cx, |this, _| {
                    if let Some(p) = &this.batch {
                        p.stop.store(true, std::sync::atomic::Ordering::Relaxed)
                    }
                }));
        }
        if self.page != Page::Software && !self.warnings.is_empty() {
            foot = foot.child(action(
                "warnings",
                format!("⚠ {}", self.warnings.len()),
                cx,
                |this, cx| {
                    this.sheet = Some(Sheet::Details(
                        i18n::tf(
                            "label.scan_errors",
                            &[("n", &this.warnings.len().to_string())],
                        ),
                        this.warnings
                            .iter()
                            .map(|s| crate::labels::localize_scan_error(s))
                            .collect(),
                    ));
                    cx.notify()
                },
            ));
        }
        foot
    }
}

// Windows paths can be one long word, so normal word wrapping may never break.
fn wrap_path(mut text: &str, width: usize) -> impl Iterator<Item = String> + '_ {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let mut used = 0;
        let end = text
            .char_indices()
            .find_map(|(i, ch)| {
                used += if ch.is_ascii() { 1 } else { 2 };
                (used > width && i != 0).then_some(i)
            })
            .unwrap_or(text.len());
        let part = text[..end].to_owned();
        text = &text[end..];
        Some(part)
    })
}
struct FileTip(String, Colors);
impl Render for FileTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.body()
    }
}
impl FileTip {
    fn body(&self) -> Div {
        let c = self.1;
        let mut body = col()
            .w(px(430.))
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(c.border)
            .bg(c.bg)
            .text_color(c.text)
            .text_size(px(13.))
            .shadow_md();
        for line in self.0.lines().take(12) {
            for part in wrap_path(line, 50).take(10) {
                body = body.child(div().child(part));
            }
        }
        body
    }
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.pending_context)
            && let Some(k) = self.current()
        {
            if k == DiskUsage
                && let Some(d) = &mut self.disk
            {
                d.expanded_files.insert(d.focus);
                d.rebuild()
            }
            #[cfg(debug_assertions)]
            if k == BrokenFiles && flag("--ui-result-test") && flag("--portable") {
                self.test_file_tip(window, cx);
            } else if self.demo_dir.is_some() && flag("--ui-options-test") {
                self.test_disk_options(window, cx);
            } else if self.demo_dir.is_some() && flag("--ui-space-test") {
                self.test_space_tabs(window, cx);
            } else if k == DiskUsage && self.demo_dir.is_some() && flag("--ui-tree-test") {
                self.test_tree_columns(window, cx);
            } else if self.demo_dir.is_some() && flag("--ui-menu-test") {
                self.test_menu_input(window, cx);
            } else {
                self.open_demo_menu(k, window, cx);
            }
            #[cfg(not(debug_assertions))]
            self.open_demo_menu(k, window, cx);
        }
        let dark = self.dark.unwrap_or_else(|| {
            matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            )
        });
        if cx.theme().is_dark() != dark {
            component::Theme::change(
                if dark {
                    component::ThemeMode::Dark
                } else {
                    component::ThemeMode::Light
                },
                Some(window),
                cx,
            );
        }
        let index = self.config.accent_index.min(PALETTE.len() - 1);
        let c = Colors::new(dark, index);
        if cx.theme().primary != c.accent {
            component::Theme::update(cx, |theme| {
                theme.primary = c.accent;
                theme.primary_foreground = c.bg;
                theme.button_primary = rgb(PALETTE[index].0).into();
                theme.button_primary_hover = theme.button_primary;
                theme.button_primary_hover.l *= 0.86;
                theme.button_primary_active = theme.button_primary;
                theme.button_primary_active.l *= 0.74;
                theme.button_primary_foreground = rgb(0xffffff).into();
            });
        }
        if self.config.remember_window_size {
            self.config.window_width = window.viewport_size().width.into();
            self.config.window_height = window.viewport_size().height.into();
        }
        let scale = self.config.ui_scale.clamp(0.75, 1.6);
        window.set_rem_size(px(16. * scale));
        let wide = window.viewport_size().width >= px(1180.);
        #[cfg(debug_assertions)]
        if self.cli_pending
            && self.current() == Some(BrokenFiles)
            && self.job.as_ref().is_some_and(|j| {
                j.progress
                    .as_ref()
                    .is_some_and(|p| p.stage == "checking_broken")
            })
            && flag("--ui-stop-test")
            && flag("--portable")
        {
            self.cli_pending = false;
            self.test_stop(window, cx);
        }
        let preview_progress = self
            .job
            .as_ref()
            .is_some_and(|j| j.waiting_for_preview(self.current()));
        let page = match self.page {
            Page::Scan(_) if preview_progress => {
                self.preview_progress(self.job.as_ref().unwrap(), c, cx)
            }
            Page::Overview => self.overview(c, cx),
            Page::Scan(DiskUsage) if self.disk.is_some() => self.space(c, wide, cx),
            Page::Scan(BigFiles) if self.show_tree && self.disk.is_some() => {
                self.space(c, wide, cx)
            }
            Page::Settings => self.settings(c, wide, cx),
            #[cfg(windows)]
            Page::Software => self.software(c, window, cx),
            #[cfg(not(windows))]
            Page::Software => div()
                .p_4()
                .child(t("software.platform.hint"))
                .into_any_element(),
            Page::Scan(k) if self.job.as_ref().is_some_and(|job| job.covers(k)) => {
                let job = self.job.as_ref().unwrap();
                let mut view = col()
                    .id("preview")
                    .flex_1()
                    .p_4()
                    .gap_1()
                    .overflow_y_scroll()
                    .child(
                        row()
                            .when(k == BigFiles && self.disk.is_some(), |el| {
                                el.child(action(
                                    "live-big-tree",
                                    t("label.disk_tree"),
                                    cx,
                                    |this, cx| {
                                        this.show_tree = true;
                                        this.filter();
                                        cx.notify()
                                    },
                                ))
                            })
                            .child(grow().text_color(c.muted).child(t("prefs.live")))
                            .when(k == BrokenFiles, |r| {
                                r.child(
                                    div()
                                        .w(relative(0.28))
                                        .pl_3()
                                        .text_color(c.muted)
                                        .child(t("prefs.reason")),
                                )
                            }),
                    );
                for (i, (path, amount, reason)) in job.preview.iter().enumerate() {
                    let tip = format!("{}\n{}\n{reason}", path.display(), bytes(*amount));
                    view = view.child(
                        row()
                            .id(("live-file", i))
                            .h(px(29.))
                            .flex_none()
                            .hover(move |s| s.bg(c.active))
                            .tooltip(FileTip(tip, c).for_row(k, path))
                            .child(grow().child(path.display().to_string()))
                            .child(value(bytes(*amount), 95.))
                            .when(!reason.is_empty(), |r| {
                                r.child(
                                    div()
                                        .w(relative(0.28))
                                        .pl_3()
                                        .text_color(c.muted)
                                        .truncate()
                                        .child(reason.clone()),
                                )
                            }),
                    );
                }
                view.into_any_element()
            }

            Page::Scan(k) if self.results.contains_key(&k) => self.files(k, c, window, cx),
            _ => self.home(c, cx),
        };
        let workspace = div()
            .size_full()
            .flex()
            .flex_row()
            .bg(c.bg)
            .text_color(c.text)
            .text_size(px(14. * scale))
            .font_family("Segoe UI")
            .relative()
            .id("workspace")
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if this.running()
                    || this.sheet.is_some()
                    || this.prompt.is_some()
                    || this.popup.is_some()
                    || this.current().is_none()
                {
                    return;
                }
                let mut included = Vec::new();
                for p in paths.paths() {
                    if let Some(dir) = if p.is_dir() {
                        Some(p.as_path())
                    } else {
                        p.parent()
                    } && !included.contains(&dir.to_owned())
                    {
                        included.push(dir.to_owned())
                    }
                }
                if !included.is_empty() {
                    this.reset();
                    this.preset.included = included;
                    this.start(cx)
                }
            }))
            .track_focus(&self.keyboard)
            .on_key_down(cx.listener(Self::key))
            .child(self.sidebar(c, cx))
            .child(
                col()
                    .flex_1()
                    .when(self.page != Page::Overview, |el| {
                        el.child(self.toolbar(c, cx))
                    })
                    .when_some(self.current(), |d, k| d.child(self.scan_bar(k, c, cx)))
                    .child(page)
                    .when(!preview_progress, |d| d.child(self.footer(c, cx))),
            )
            .when_some(
                self.sheet.as_ref().filter(|_| !self.advanced_open()),
                |base, sheet| {
                    let medium = matches!(
                        sheet,
                        Sheet::Edit(options::Editor {
                            section: Section::Filters
                                | Section::Preset(_)
                                | Section::Tool(DiskUsage),
                            ..
                        })
                    );
                    let compact = matches!(sheet, Sheet::Library(..));
                    let layer = div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .bg(black().opacity(0.24))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .child(
                            col()
                                .w((window.viewport_size().width - px(52.)).min(px(if medium {
                                    704.
                                } else if matches!(sheet, Sheet::External(_)) {
                                    720.
                                } else if compact {
                                    590.
                                } else {
                                    900.
                                })))
                                .h(
                                    (window.viewport_size().height - px(64.)).min(px(
                                        match sheet {
                                            Sheet::Edit(editor) => editor.height(scale),
                                            Sheet::Library(..) => 410.,
                                            Sheet::Details(_, lines) => {
                                                60. + 34. * lines.len().clamp(2, 16) as f32
                                            }
                                            Sheet::External(..) => 440.,
                                            _ => 690.,
                                        },
                                    )),
                                )
                                .bg(c.bg)
                                .rounded_lg()
                                .shadow_lg()
                                .overflow_hidden()
                                .border_1()
                                .border_color(c.border)
                                .child(self.show_sheet(sheet, c, cx)),
                        );
                    base.child(layer)
                },
            )
            .when_some(self.popup.as_ref(), |base, popup| {
                base.child(deferred(self.popup_view(popup, dark, c, cx)).with_priority(2))
            })
            .when_some(self.prompt.as_ref(), |base, prompt| {
                base.child(deferred(self.prompt_dialog(prompt, c, cx)).with_priority(3))
            });
        #[cfg(windows)]
        if self.apps.dialog.is_some() {
            self.keyboard.focus(window, cx);
            return workspace.child(self.software_dialog(c, window, cx));
        }
        workspace
    }
}
