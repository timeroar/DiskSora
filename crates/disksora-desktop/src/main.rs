#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod batch;
mod broken_worker;
mod chart;
mod disk;
mod labels;
mod launch;
mod media;
mod operations;
mod preferences;
mod results;
mod scan;
#[cfg(windows)]
mod shortcut_ipc;
mod software;
mod space_menu;
#[cfg(windows)]
mod space_shell;
mod ui;
mod updater;

use disk::Disk;
use disksora_engine::{
    ScanState, ToolKind,
    config::{AppConfig, Preset},
    i18n,
};
use gpui_kit::*;
use operations::Outcome;
use results::Results;
use scan::Job;
use std::{collections::HashMap, path::PathBuf, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Scan(ToolKind),
    Software,
    Settings,
}

impl Page {
    fn available_or_disk(self, results: &HashMap<ToolKind, Results>) -> Self {
        // Starting a space scan removes all four lists. Only the final batch restores
        // them, including empty lists and partial lists from a stopped scan.
        // Removing files may invalidate only the disk tree, leaving these lists usable.
        if let Self::Scan(tool) = self
            && tool.is_free_space()
            && tool != ToolKind::DiskUsage
            && !matches!(
                results.get(&tool).and_then(|r| r.data.as_deref()),
                Some(disksora_engine::ToolResult::Flat { .. })
            )
        {
            return Self::Scan(ToolKind::DiskUsage);
        }
        self
    }
    fn startup(tool: Option<&str>, has_paths: bool) -> Self {
        match tool {
            None if has_paths => Self::Scan(ToolKind::DiskUsage),
            None | Some("overview") => Self::Overview,
            Some(id) => ToolKind::all()
                .iter()
                .copied()
                .find(|&k| ui::tool_id(k) == id)
                .map_or(Self::Overview, Self::Scan),
        }
    }
}

struct Desktop {
    page: Page,
    last_tool: ToolKind,
    sheet: Option<ui::Sheet>,
    settings_tab: ui::SettingsTab,
    popup: Option<ui::Popup>,
    prompt: Option<ui::Prompt>,
    demo_dir: Option<tempfile::TempDir>,
    cli_pending: bool,
    pending_context: bool,
    show_tree: bool,
    preserve_structure: bool,
    config: AppConfig,
    preset: Preset,
    results: HashMap<ToolKind, Results>,
    disk: Option<Disk>,
    volumes: Vec<(PathBuf, String, u64, u64)>,
    job: Option<Job>,
    busy: bool,
    ffmpeg: disksora_engine::external_tools::ToolStatus,
    download_timer: Option<Task<()>>,
    status: String,
    warnings: Vec<String>,
    sun: bool,
    selected: Option<usize>,
    group_selected: bool,
    dark: Option<bool>,
    #[cfg(windows)]
    apps: software::Panel,
    search: Option<Entity<component::input::InputState>>,
    query: String,
    visible: Vec<usize>,
    keyboard: FocusHandle,
    keep: disksora_engine::selection::KeepRule,
    batch: Option<batch::Progress>,
    sort: Option<disk::Order>,
    tree_scroll: ScrollHandle,
    scroll: UniformListScrollHandle,
}

impl Desktop {
    fn new(
        config: AppConfig,
        ffmpeg: disksora_engine::external_tools::ToolStatus,
        theme: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |this, cx| {
                #[cfg(windows)]
                if this.apps.dialog.is_some() {
                    this.answer_software(false, cx);
                    return false;
                }
                #[cfg(windows)]
                if this.apps.associating()
                    && !this.busy
                    && !operations::confirm(
                        &disksora_software::t("trace.discard"),
                        &disksora_software::t("trace.discard_confirm"),
                    )
                {
                    return false;
                }
                if this.busy {
                    this.status = "任务进行中，请等待当前操作结束后再关闭。".into();
                    cx.notify();
                    return false;
                }
                if let Some(job) = &this.job {
                    job.control.request_stop()
                }
                if this.demo_dir.is_none()
                    && !flag("--ui-dark")
                    && !flag("--ui-light")
                    && arg("--ui-size=").is_none()
                {
                    let _ = preferences::save(&this.config, this.dark);
                }
                true
            })
            .unwrap_or(true)
        });
        let include = arg("--include=");
        let mut view = Self {
            sheet: None,
            settings_tab: ui::SettingsTab::Basic,
            popup: None,
            prompt: None,
            demo_dir: None,
            cli_pending: true,
            pending_context: false,
            show_tree: false,
            preserve_structure: true,
            page: Page::startup(arg("--tool=").as_deref(), include.is_some()),
            last_tool: ToolKind::DiskUsage,
            config,
            preset: Preset::default(),
            results: HashMap::new(),
            disk: None,
            volumes: vec![],
            job: None,
            busy: false,
            ffmpeg,
            download_timer: None,
            status: i18n::t("label.scan_location"),
            warnings: vec![],
            sun: false,
            selected: None,
            group_selected: false,
            dark: None,
            #[cfg(windows)]
            apps: software::Panel::default(),
            search: None,
            query: String::new(),
            visible: vec![],
            keyboard: cx.focus_handle(),
            keep: disksora_engine::selection::KeepRule::Suggested,
            batch: None,
            sort: None,
            tree_scroll: ScrollHandle::new(),
            scroll: UniformListScrollHandle::new(),
        };
        view.keyboard.focus(window, cx);
        if flag("--ui-settings") {
            view.page = Page::Settings;
            if let Some(tab) = arg("--prefs=") {
                view.select_settings(&tab, window, cx);
            }
        }
        #[cfg(windows)]
        view.software_launch(cx);
        view.sun = flag("--ui-sunburst");
        if let Some(name) = arg("--demo=") {
            view.demo(&name, cx)
        } else if let Some(paths) = include {
            view.preset.included = launch::parse_paths(&paths);
            if flag("--auto-scan") && !view.preset.included.is_empty() {
                view.start(cx)
            }
        }
        let worker = cx.background_executor().spawn(async {
            sysinfo::Disks::new_with_refreshed_list()
                .iter()
                .map(|d| {
                    (
                        d.mount_point().to_owned(),
                        d.name().to_string_lossy().into_owned(),
                        d.total_space(),
                        d.available_space(),
                    )
                })
                .collect()
        });
        cx.spawn(async move |weak, cx| {
            let volumes = worker.await;
            let _ = weak.update(cx, |this, cx| {
                this.volumes = volumes;
                cx.notify()
            });
        })
        .detach();
        view.dark = if flag("--ui-light") {
            Some(false)
        } else {
            if flag("--ui-dark") { Some(true) } else { theme }
        };
        view.page = view.page.available_or_disk(&view.results);
        view.launch_options(window, cx);
        view
    }
    fn current(&self) -> Option<ToolKind> {
        if let Page::Scan(tool) = self.page {
            Some(tool)
        } else {
            None
        }
    }
    fn running(&self) -> bool {
        self.job.is_some() || self.busy
    }
    fn clear_search(&mut self) {
        self.search = None;
        self.query.clear();
        self.sort = None;
        self.visible.clear();
    }
    fn filter(&mut self) {
        self.selected = None;
        if let Some(d) = &mut self.disk {
            d.picked.clear();
        }
        self.scroll = UniformListScrollHandle::new();
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        self.visible.clear();
        if let Some(tool) = self.current()
            && let Some(r) = self.results.get(&tool)
            && (!self.query.is_empty() || self.sort.is_some())
        {
            let mut header = None;
            for (i, row) in r.rows.iter().enumerate() {
                if matches!(row, results::Row::Header(_)) {
                    header = Some(i);
                } else if r.entry(i).is_some_and(|e| {
                    self.query.is_empty()
                        || e.path
                            .to_string_lossy()
                            .to_lowercase()
                            .contains(&self.query)
                }) {
                    self.visible.extend(header.take());
                    self.visible.push(i);
                }
            }
            if let Some(order) = self.sort {
                r.sort_indices(&mut self.visible, order);
            }
        }
    }
    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        self.switch_page(page, cx, true);
    }
    fn switch_page(&mut self, page: Page, cx: &mut Context<Self>, load: bool) {
        let page = page.available_or_disk(&self.results);
        #[cfg(windows)]
        if (self.page == Page::Software || page == Page::Software) && self.busy {
            return;
        }
        #[cfg(windows)]
        if page != Page::Settings {
            self.apps.prefs = None;
        }
        if page != self.page
            && let Some(j) = self.job.as_mut()
        {
            j.on_page_change();
        }
        self.settings_tab = ui::SettingsTab::Basic;
        self.sheet = None;
        self.popup = None;
        self.prompt = None;
        self.show_tree = false;
        if let Some(k) = self.current() {
            self.last_tool = k;
        }
        if page != self.page {
            self.clear_search();
        }
        self.page = page;
        self.filter();
        #[cfg(windows)]
        if load && page == Page::Software {
            self.enter_software(cx);
        }
        cx.notify();
    }
    fn reset(&mut self) {
        self.clear_search();
        self.status = i18n::t("label.scan_location");
        self.warnings.clear();
        self.selected = None;
        self.show_tree = false;
        self.visible.clear();
        self.scroll = UniformListScrollHandle::new();
        let stale = (self.disk.take(), std::mem::take(&mut self.results));
        self.page = self.page.available_or_disk(&self.results);
        std::thread::spawn(move || drop(stale));
    }
    fn location(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        self.sheet = None;
        let auto_scan = matches!(
            self.current(),
            Some(ToolKind::DiskUsage | ToolKind::BigFiles)
        );
        self.reset();
        self.preset.included = vec![path];
        if auto_scan {
            self.start(cx)
        }
        cx.notify();
    }
    fn browse(&mut self, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        if let Some(paths) = rfd::FileDialog::new().pick_folders()
            && !paths.is_empty()
        {
            self.sheet = None;
            let auto_scan = matches!(
                self.current(),
                Some(ToolKind::DiskUsage | ToolKind::BigFiles)
            );
            self.reset();
            self.preset.included = paths;
            if auto_scan {
                self.start(cx)
            }
            cx.notify();
        }
    }
    fn start(&mut self, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        let Some(tool) = self.current() else { return };
        if self.preset.included.is_empty() {
            let Some(p) = rfd::FileDialog::new().pick_folder() else {
                return;
            };
            self.preset.included = vec![p];
        }
        self.clear_search();
        self.warnings.clear();
        self.status = i18n::t("btn.start_scan");
        if tool.is_free_space() {
            let stale = self.disk.replace(Disk::live(&self.preset.disk_usage));
            self.selected = None;
            self.scroll = UniformListScrollHandle::new();
            let old: Vec<_> = ToolKind::all()
                .iter()
                .filter(|k| k.is_free_space())
                .filter_map(|k| self.results.remove(k))
                .collect();
            self.page = self.page.available_or_disk(&self.results);
            self.show_tree = false;
            std::thread::spawn(move || drop((stale, old)));
        }
        self.job = Some(Job::start(scan::request(tool, &self.preset, &self.config)));
        cx.spawn(async move |weak, cx| {
            loop {
                async_io::Timer::after(Duration::from_millis(110)).await;
                if !weak.update(cx, |this, cx| this.tick(cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let tool = self.current();
        let Some(job) = self.job.as_mut() else {
            return false;
        };
        if matches!(tool, Some(ToolKind::DiskUsage))
            || (tool == Some(ToolKind::BigFiles) && self.show_tree)
        {
            if let Some(d) = &mut self.disk
                && d.is_live()
                && job.refresh_disk(d, &mut self.selected)
            {
                #[cfg(debug_assertions)]
                if self.cli_pending
                    && !d.parts.is_empty()
                    && flag("--ui-pause-live")
                    && flag("--portable")
                {
                    self.cli_pending = false;
                    job.control.request_pause();
                    eprintln!(
                        "live disk verified: {} rows, {} chart parts",
                        d.rows.len(),
                        d.parts.len()
                    );
                }
                cx.notify();
            }
        } else if let Some(tool) = tool
            && job.preview(tool)
        {
            cx.notify();
        }
        for e in job.events.try_iter() {
            match e.stage.as_str() {
                "mft-denied" => job.mft_denied = true,
                "start" if job.tool != ToolKind::SimilarImages => {}
                "done" => {}
                _ => job.progress = Some(e),
            }
        }
        if let Some(e) = &job.progress {
            let stage = job.stage_label();
            let total = if e.total > 0 {
                format!(" / {}", ui::number(e.total))
            } else {
                String::new()
            };
            let total = if e.bytes_total > 0
                && matches!(job.tool, ToolKind::BrokenFiles | ToolKind::SimilarImages)
            {
                format!(
                    "{}   ·   {} / {}",
                    total,
                    ui::bytes(e.bytes_done),
                    ui::bytes(e.bytes_total)
                )
            } else {
                total
            };
            let path = e
                .current_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let status = format!(
                "{}   ·   {stage}   {}{total}   ·   {}     {path}",
                ui::scan_title(job.tool),
                ui::number(job.progress_count()),
                job.elapsed_label()
            );
            if self.status != status {
                self.status = status;
                cx.notify();
            }
        }
        let batch = match job.done.try_recv() {
            Ok(out) => out,
            Err(crossbeam_channel::TryRecvError::Empty) => return true,
            Err(_) => Err(anyhow::anyhow!("扫描线程提前退出")),
        };
        let job = self.job.take().unwrap();
        self.warnings = job.control.error_log().snapshot();
        let tool = job.tool;
        let stale: Vec<_> = ToolKind::all()
            .iter()
            .filter(|&&k| k == tool || (tool.is_free_space() && k.is_free_space()))
            .filter_map(|k| self.results.remove(k))
            .collect();
        let mut old_disk = if tool.is_free_space() {
            self.disk.take()
        } else {
            None
        };
        match batch {
            Ok(mut b) => {
                let stopped = job.control.is_stop_requested() || b.results[&tool].partial;
                #[cfg(debug_assertions)]
                if flag("--ui-stop-test") && tool == ToolKind::BrokenFiles && flag("--portable") {
                    assert!(stopped && b.results[&tool].partial);
                    eprintln!("partial results verified");
                }
                if tool.is_free_space() {
                    if let (Some(d), Some(old)) = (&mut b.disk, &mut old_disk) {
                        d.finish(old, &mut self.selected);
                    }
                    self.disk = b.disk;
                }
                self.results.extend(b.results);
                if job.return_to_list && !stopped && self.current() == Some(ToolKind::DiskUsage) {
                    self.page = Page::Scan(tool).available_or_disk(&self.results);
                }
                self.status = format!(
                    "{}   {}   {:.1} s",
                    ui::scan_title(tool),
                    if stopped {
                        i18n::t("label.stopped")
                    } else {
                        "✓".into()
                    },
                    job.control.active_elapsed_ms() as f64 / 1000.
                );
                if job.mft_denied {
                    self.status.push_str("   ·   ");
                    self.status.push_str(&i18n::t("stage.mft-denied"));
                }
                let notify = self.config.notify_on_complete;
                let sound = self.config.play_sound_on_complete;
                #[cfg(windows)]
                if (notify || sound) && !stopped {
                    let msg = self.status.clone();
                    std::thread::spawn(move || {
                        if notify {
                            let _ = notify_rust::Notification::new()
                                .summary(disksora_engine::PRODUCT_NAME)
                                .body(&msg)
                                .show();
                        }
                        if sound {
                            unsafe {
                                windows::Win32::System::Diagnostics::Debug::MessageBeep(
                                    windows::Win32::UI::WindowsAndMessaging::MB_OK,
                                )
                                .ok();
                            }
                        }
                    });
                }
                if self.demo_dir.is_none() {
                    self.remember_locations();
                }
            }
            Err(e) => {
                self.status = e.to_string();
                if self.status.contains(&i18n::t("label.ffmpeg")) {
                    self.ffmpeg.available = false;
                }
            }
        }
        std::thread::spawn(move || drop((stale, old_disk)));
        if !matches!(self.current(), Some(ToolKind::DiskUsage)) && !self.show_tree {
            self.filter();
        }
        self.after_scan(cx);
        #[cfg(windows)]
        if self.page == Page::Software {
            self.enter_software(cx);
        }
        cx.notify();
        false
    }
    fn stop_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.job {
            job.control.request_stop();
            self.status = i18n::t("task.stopping");
            cx.notify();
        }
    }
    fn pause(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.job {
            if job.control.is_stop_requested() {
                return;
            }
            if job.control.state() == ScanState::Paused {
                job.control.request_resume()
            } else {
                job.control.request_pause()
            }
            cx.notify();
        }
    }
    fn run(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> anyhow::Result<Outcome> + Send + 'static,
    ) {
        if self.running() {
            return;
        }
        self.busy = true;
        self.status = "…".into();
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn(async move |weak, cx| {
            let outcome = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy = false;
                this.download_timer = None;
                this.batch = None;
                match outcome {
                    Ok(Outcome::Disk(d)) => {
                        this.disk = Some(*d);
                        this.filter();
                        this.status = i18n::t("menu.done")
                    }
                    Ok(Outcome::Details(title, lines)) => {
                        this.status = title.clone();
                        this.sheet = Some(ui::Sheet::Details(title, lines))
                    }
                    Ok(Outcome::External(status, message)) => {
                        this.ffmpeg = *status;
                        this.status = message;
                    }
                    Ok(Outcome::Info(s)) => this.status = s,
                    Ok(Outcome::Archive(s)) => {
                        this.status = s;
                        if this.current() == Some(ToolKind::DiskUsage) || this.show_tree {
                            this.start(cx)
                        }
                    }
                    Ok(Outcome::Removed(s, paths, failed)) => {
                        if !paths.is_empty() {
                            let removed = paths.into_iter().collect();
                            let refresh = this.disk.is_some()
                                && (this.current() == Some(ToolKind::DiskUsage) || this.show_tree);
                            this.disk = None;
                            this.results.remove(&ToolKind::DiskUsage);
                            for r in this.results.values_mut() {
                                r.remove(&removed)
                            }
                            this.filter();
                            if refresh && failed.is_empty() {
                                this.start(cx)
                            }
                        }
                        this.warnings = failed;
                        this.status = s;
                    }
                    Err(e) => this.status = format!("{e:#}"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn flag(value: &str) -> bool {
    std::env::args().any(|s| s == value)
}
fn arg(prefix: &str) -> Option<String> {
    std::env::args().find_map(|s| s.strip_prefix(prefix).map(String::from))
}
#[cfg(debug_assertions)]
fn check_broken_stop(path: PathBuf) {
    let mut req = scan::request(
        ToolKind::BrokenFiles,
        &Preset::default(),
        &AppConfig::default(),
    );
    req.included = vec![path];
    req.use_cache = false;
    let j = Job::start(req);
    loop {
        let e = j.events.recv_timeout(Duration::from_secs(5)).unwrap();
        if e.stage == "checking_broken" {
            break;
        }
        assert_ne!(e.stage, "done", "check phase missed");
    }
    std::thread::sleep(Duration::from_millis(150));
    let start = std::time::Instant::now();
    j.control.request_pause();
    j.control.request_stop();
    let batch = j
        .done
        .recv_timeout(Duration::from_secs(2))
        .expect("broken scan still running after Stop")
        .unwrap();
    assert!(batch.results[&ToolKind::BrokenFiles].partial);
    eprintln!("broken stop verified {:?}", start.elapsed());
}

fn main() {
    #[cfg(windows)]
    space_shell::run_if_host();
    #[cfg(windows)]
    let shortcuts = if flag("--broken-worker") {
        None
    } else {
        match shortcut_ipc::listen_or_forward() {
            Ok(rx) => rx,
            Err(()) => return,
        }
    };
    let portable = updater::portable()
        .then(|| std::env::current_exe().ok()?.parent().map(PathBuf::from))
        .flatten();
    let (mut cfg, theme) = preferences::load(portable);
    if !cfg.remember_window_size || cfg.window_width < 800. || cfg.window_height < 550. {
        cfg.window_width = 1250.;
        cfg.window_height = 790.;
    }
    if let Some((w, h)) = arg("--ui-size=").and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
    }) {
        cfg.window_width = w;
        cfg.window_height = h;
    }
    i18n::set_language(&cfg.language);
    disksora_engine::external_tools::set_config_dir(cfg.config_dir());
    if cfg.thread_number > 0 {
        let _ = rayon::ThreadPoolBuilder::new()
            .num_threads(cfg.thread_number.min(256))
            .build_global();
    }
    let ffmpeg = disksora_engine::external_tools::apply(
        disksora_engine::external_tools::ExternalTool::Ffmpeg,
    );
    disksora_engine::init_czkawka_paths();
    disksora_engine::set_cache_override(cfg.cache_dir());
    if flag("--broken-worker") {
        std::process::exit(if broken_worker::worker(cfg).is_ok() {
            0
        } else {
            1
        });
    }
    #[cfg(debug_assertions)]
    if let Some(path) = arg("--test-broken-stop=") {
        return check_broken_stop(path.into());
    }
    gpui_kit::application()
        .with_assets(ui::icons::Icons)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let bounds = Bounds::centered(
                None,
                size(
                    px(cfg.window_width.clamp(830., 1700.)),
                    px(cfg.window_height.clamp(610., 1080.)),
                ),
                cx,
            );
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(830.), px(570.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(disksora_engine::PRODUCT_NAME.into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| {
                    #[cfg(windows)]
                    if let Some(rx) = shortcuts {
                        Desktop::listen_shortcuts(rx, window, cx);
                    }
                    Desktop::new(cfg, ffmpeg, theme, window, cx)
                })
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[cfg(test)]
mod tests {
    use super::{Page, ToolKind};

    #[test]
    fn space_lists_open_with_partial_or_complete_results_even_when_empty() {
        use disksora_engine::tools::free_space::FreeSpaceBundle;
        let disk = Page::Scan(ToolKind::DiskUsage);
        let mut results = std::collections::HashMap::new();
        for &tool in ToolKind::all() {
            let tab = Page::Scan(tool);
            if !tool.is_free_space() || tool == ToolKind::DiskUsage {
                assert!(tab.available_or_disk(&results) == tab);
                continue;
            }
            assert!(tab.available_or_disk(&results) == disk);
            for incomplete in [true, false] {
                let mut bundle = FreeSpaceBundle {
                    incomplete,
                    ..Default::default()
                };
                results.insert(tool, super::Results::new(bundle.take_result(tool).unwrap()));
                assert_eq!(results[&tool].partial, incomplete);
                assert!(tab.available_or_disk(&results) == tab, "{tool:?}");
                results.clear();
                assert!(tab.available_or_disk(&results) == disk);
            }
        }
    }

    #[test]
    fn startup_opens_overview_unless_a_scan_is_requested() {
        assert!(Page::startup(None, false) == Page::Overview);
        assert!(Page::startup(None, true) == Page::Scan(ToolKind::DiskUsage));
        assert!(Page::startup(Some("overview"), true) == Page::Overview);
        assert!(Page::startup(Some("disk_usage"), false) == Page::Scan(ToolKind::DiskUsage));
        assert!(Page::startup(Some("duplicates"), true) == Page::Scan(ToolKind::Duplicates));
    }
}
