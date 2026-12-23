//! Keep the session off the UI thread. Only display rows and replies cross the dialog channel.
#![cfg(windows)]
use super::*;
use component::input::{InputEvent, InputState};
use disksora_software::{
    Entry, OperationReport, Progress, PromptKind, Request, Selection, Session, View, page, t,
};
use std::sync::{Arc, atomic::AtomicBool};

#[derive(Debug, PartialEq)]
pub enum Reply {
    Dismiss,
    Confirm,
    Restore(Vec<usize>),
}

pub struct RestorePicker {
    pub batch_id: String,
    pub items: Vec<(disksora_uninstall::ops::ItemKind, String)>,
    pub selected: std::collections::BTreeSet<usize>,
    pub review: bool,
}

pub struct Dialog {
    pub title: Option<(String, PromptKind)>,
    pub rows: Vec<Entry>,
    pub text: String,
    pub confirming: bool,
    pub picker: Option<RestorePicker>,
    pub answer: Option<std::sync::mpsc::SyncSender<Reply>>,
}

impl Dialog {
    pub fn notice(title: String, text: String) -> Self {
        Self {
            title: Some((title, PromptKind::Message)),
            rows: vec![],
            text,
            confirming: false,
            picker: None,
            answer: None,
        }
    }
}

enum Event {
    Progress(Progress),
    Dialog(Dialog),
    Finished(std::io::Result<Option<View>>),
}

#[derive(Default)]
pub struct Panel {
    session: Arc<parking_lot::Mutex<Session>>,
    pub view: Option<View>,
    pub loading: Option<disksora_software::Page>,
    pub selection: Selection,
    pub search: Option<Entity<InputState>>,
    pub inputs: Vec<Entity<InputState>>,
    pub primary: Option<usize>,
    pub quiet: bool,
    pub skip_scan: bool,
    pub expanded: bool,
    pub progress: Option<Activity>,
    pub shortcut_active: bool,
    pending_shortcut: Option<String>,
    pub report: Option<OperationReport>,
    pub manual: bool,
    pub adding: bool,
    pub target: i32,
    pub prefs: Option<Prefs>,
    pub dialog: Option<Dialog>,
    pub cancel: Option<(Arc<AtomicBool>, &'static str)>,
    icons: HashMap<String, Option<Arc<RenderImage>>>,
    loading_icon: bool,
    language: String,
    idle_key: Option<&'static str>,
}

pub const SHORTCUT_STEPS: [&str; 9] = [
    "shortcut.resolve",
    "shortcut.inventory",
    "shortcut.components",
    "shortcut.match",
    "shortcut.uninstaller",
    "shortcut.files",
    "shortcut.links",
    "shortcut.data",
    "shortcut.registry",
];

pub struct Activity {
    pub lookup: Option<usize>,
    pub start: std::time::Instant,
    pub stage: &'static str,
    pub hint: &'static str,
    pub item: String,
    pub queue: Vec<Entry>,
    pub outcomes: Vec<bool>,
    pub output: String,
    pub scroll: UniformListScrollHandle,
    pub position: Option<(usize, usize)>,
    pub stop: Option<&'static str>,
    // Dropping the activity stops its repaint timer.
    _timer: Task<()>,
}

impl Activity {
    pub(crate) fn new(cx: &mut Context<Desktop>) -> Self {
        Self {
            lookup: None,
            start: std::time::Instant::now(),
            stage: "busy",
            hint: "busy",
            item: String::new(),
            queue: Vec::new(),
            outcomes: Vec::new(),
            output: String::new(),
            scroll: UniformListScrollHandle::new(),
            position: None,
            stop: None,
            _timer: cx.spawn(async move |weak, cx| {
                loop {
                    async_io::Timer::after(Duration::from_millis(80)).await;
                    if weak.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }),
        }
    }
}

pub struct Prefs {
    pub profile: disksora_software::preferences::Profile,
    pub url: Entity<InputState>,
    pub model: Entity<InputState>,
    pub key: Entity<InputState>,
    pub clear: bool,
}

pub fn field(
    window: &mut Window,
    cx: &mut Context<Desktop>,
    key: &str,
    initial: String,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(t(key))
            .default_value(initial)
    })
}

impl Panel {
    pub fn id(&self) -> &'static str {
        self.view.as_ref().map_or("apps", |v| v.page.id)
    }

    // Keep the old view intact until the worker succeeds. It is safe to show during
    // refresh, but switching tabs must never show the previous tab's rows.
    pub fn show_placeholders(&self) -> bool {
        self.loading.is_some_and(|target| {
            self.view
                .as_ref()
                .is_none_or(|v| v.page != target || v.rows.is_empty())
        })
    }

    fn begin_list_load(&mut self, target: disksora_software::Page) -> &'static str {
        self.loading = Some(target);
        if !self.show_placeholders() {
            return "loading.refresh";
        }
        match target.id {
            "startup" => "loading.startup",
            "trace" => "loading.trace",
            "quarantine" => "loading.quarantine",
            _ if target.program() => "loading.apps",
            _ => "loading.list",
        }
    }

    pub fn associating(&self) -> bool {
        self.id() == "associate"
    }

    fn display(&mut self, view: View) {
        self.language = i18n::language();
        self.idle_key = ["local", "updates.offline", "review.local"]
            .into_iter()
            .find(|key| t(key) == view.status);
        self.selection.filter("", &view.rows);
        self.selection.select(&view.rows, true);
        self.primary = None;
        self.quiet = false;
        self.skip_scan = false;
        self.manual = false;
        self.target = 0;
        self.adding = false;
        self.search = None;
        self.inputs.clear();
        self.view = Some(view);
    }

    fn filter(&mut self, query: &str) {
        let Some(view) = &self.view else { return };
        self.selection.search(view.page, query, &view.rows);
    }

    pub fn init_fields(&mut self, window: &mut Window, cx: &mut Context<Desktop>) {
        let Some(v) = &self.view else { return };
        if self.search.is_some() {
            return;
        }
        let search = field(window, cx, "search", String::new());
        cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && this.apps.search.as_ref() == Some(&input) {
                this.apps.filter(&input.read(cx).value());
                this.scroll = UniformListScrollHandle::new();
                cx.notify()
            }
        })
        .detach();
        self.search = Some(search);
        // A language change rebuilds the search field but must keep unsaved form values.
        if !self.inputs.is_empty() {
            return;
        }
        self.inputs = match v.page.id {
            "quarantine" => vec![field(
                window,
                cx,
                "days",
                v.days
                    .unwrap_or(disksora_uninstall::quarantine::DEFAULT_DAYS)
                    .to_string(),
            )],
            "associate" => vec![field(
                window,
                cx,
                "trace.custom",
                v.custom_name.clone().unwrap_or_default(),
            )],
            "startup" => vec![
                field(window, cx, "startup.name", String::new()),
                field(window, cx, "startup.args", String::new()),
            ],
            _ => vec![],
        };
    }

    pub fn icon(&mut self, key: &str, cx: &mut Context<Desktop>) -> Option<Arc<RenderImage>> {
        if let Some(cached) = self.icons.get(key) {
            return cached.clone();
        }
        if key.is_empty() || self.loading_icon {
            return None;
        }
        self.loading_icon = true;
        let key = key.to_owned();
        let worker = cx.background_executor().spawn(async move {
            use disksora_uninstall::icons::{SIZE, rgba};
            let rendered = rgba(&key).and_then(|mut pixels| {
                for pixel in pixels.chunks_exact_mut(4) {
                    pixel.swap(0, 2);
                }
                image::RgbaImage::from_raw(SIZE, SIZE, pixels)
                    .map(|img| Arc::new(RenderImage::new(vec![image::Frame::new(img)])))
            });
            (key, rendered)
        });
        cx.spawn(async move |weak, cx| {
            let (key, icon) = worker.await;
            let _ = weak.update(cx, |this, cx| {
                let panel = &mut this.apps;
                panel.loading_icon = false;
                if panel.icons.len() >= 512 {
                    panel.icons.clear();
                }
                panel.icons.insert(key, icon);
                if this.page == Page::Software {
                    cx.notify();
                }
            });
        })
        .detach();
        None
    }
}

impl Desktop {
    #[cfg(debug_assertions)]
    pub(crate) fn software_fixture(
        &mut self,
        mode: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let restore = matches!(mode, "restore" | "restore-test" | "restore-review");
        let mut rows = [
            "Alpha Studio",
            "Birch Reader",
            "Canvas Tools",
            "Delta Notes",
            "Elm Music",
            "Flow Editor",
            "Glass Suite",
            "Haze Drive",
            "Ink Paper",
            "Jet Studio",
            "Kiwi Browser",
            "Lime Vault",
        ]
        .iter()
        .map(|name| Entry {
            title: name.to_string(),
            subtitle: format!(r"Example Labs   ·   C:\Program Files\{name}"),
            meta: "1.2.0   ·   2026-08-24   ·   108 MiB".into(),
            tag: "Windows".into(),
            can_toggle: true,
            can_remove: true,
            ..Default::default()
        })
        .collect::<Vec<_>>();
        let update_demo = mode.starts_with("update-");
        if mode == "updates" || update_demo {
            for (i, row) in rows.iter_mut().enumerate() {
                let (name, source) = [
                    ("@example/cli", "npm"),
                    ("Birch Reader", "WinGet"),
                    ("image-tools", "pip"),
                    ("canvas-core", "Cargo"),
                    ("Delta Notes", "Scoop"),
                    ("flow-sdk", ".NET Tool"),
                    ("parser", "vcpkg"),
                    ("Lime Vault", "Chocolatey"),
                    ("frost", "pip"),
                    ("@example/preview", "npm"),
                    ("Jet Studio", "WinGet"),
                    ("Kiwi Browser", "WinGet"),
                ][i];
                row.title = name.into();
                row.tag = source.into();
                row.subtitle = format!("{}:{name}", source.to_uppercase());
                row.meta = "1.2.0  →  1.3.4".into();
            }
        }
        let count = match mode {
            "many" | "update-confirm" | "update-click" => rows.len(),
            "update-check" => 0,
            _ if update_demo => 5,
            "progress" | "queue" | "stop-batch" | "result" | "log" => 4,
            _ => 1,
        };
        let targets = rows[..count].to_vec();
        self.page = Page::Software;
        self.apps.display(View {
            page: page(if restore {
                "quarantine"
            } else if update_demo {
                "updates"
            } else {
                mode
            })
            .unwrap_or_else(|| page("apps").unwrap()),
            rows,
            status: t("local"),
            empty: String::new(),
            days: None,
            shortcut_review: false,
            custom_name: None,
        });
        self.apps.selection.marked.extend(0..count);
        self.status = t("local");
        if matches!(mode, "loading" | "refreshing" | "switching") {
            if mode == "loading" {
                self.apps.view = None;
            }
            let target = if mode == "switching" {
                "startup"
            } else {
                "apps"
            };
            self.status = t(self.apps.begin_list_load(page(target).unwrap()));
            self.busy = true;
            return;
        }
        if update_demo {
            let (answer, receiver) = std::sync::mpsc::sync_channel(1);
            self.busy = true;
            self.apps.cancel = Some((Arc::new(AtomicBool::new(false)), "stop.update"));
            self.apps.dialog = Some(Dialog {
                title: None,
                rows: targets.clone(),
                text: t(if count == 0 {
                    "updates.network"
                } else {
                    "updates.agreement"
                }),
                confirming: true,
                picker: None,
                answer: Some(answer),
            });
            if mode == "update-click" {
                self.test_update_confirm(receiver, window, cx);
            } else if matches!(
                mode,
                "update-progress" | "update-queue" | "update-stop" | "update-log"
            ) {
                self.answer_software(true, cx);
                for i in 0..3 {
                    self.software_progress(
                        Progress::Updating {
                            name: targets[i].title.clone(),
                            done: i,
                            total: count,
                        },
                        cx,
                    );
                    if i < 2 {
                        self.software_progress(Progress::Updated(i == 0), cx);
                    }
                }
                self.software_progress(
                    Progress::UpdateOutput(
                        "Downloading image_tools-1.3.4-py3-none-any.whl (1.2 MB)".into(),
                    ),
                    cx,
                );
                self.apps.expanded = matches!(mode, "update-queue" | "update-log");
                if mode == "update-stop" {
                    self.test_batch_stop(window, cx);
                }
                if mode == "update-log" {
                    let mut view = self.apps.view.take().unwrap();
                    view.rows.remove(0);
                    self.apps.display(view);
                    self.software_progress(
                        Progress::Report(OperationReport {
                            updates: true,
                            verified: vec![targets[0].title.clone()],
                            issues: vec![format!("{} · 17", targets[1].title)],
                            skipped: targets[2..].iter().map(|r| r.title.clone()).collect(),
                            ..Default::default()
                        }),
                        cx,
                    );
                    self.busy = false;
                    self.apps.selection.marked.clear();
                    self.apps.cancel = None;
                    self.apps.progress = None;
                    self.status = t("updates.report");
                }
            }
            return;
        }
        if mode == "updates" {
            self.apps.selection.marked.clear();
            if flag("--ui-message-test") {
                self.test_update_messages(window, cx);
            }
            self.status = format!(
                "{}{}",
                t("updates.count").replace("{}", "12"),
                t("updates.warnings")
                    .replacen("{}", "2", 1)
                    .replace("{}", "scoop: unavailable\nchocolatey: unavailable")
            );
        }
        if matches!(
            mode,
            "progress" | "single" | "queue" | "stop-batch" | "result" | "log"
        ) {
            self.busy = true;
            self.apps.cancel = Some((Arc::new(AtomicBool::new(false)), "stop.uninstall"));
            let done = if count == 1 { 0 } else { 1 };
            self.software_progress(
                Progress::Checking {
                    name: targets[done].title.clone(),
                    done,
                    total: count,
                },
                cx,
            );
            self.software_progress(
                Progress::Running {
                    quiet: false,
                    steam: false,
                },
                cx,
            );
            self.apps.progress.as_mut().unwrap().queue = targets.clone();
            self.apps.expanded = matches!(mode, "queue" | "log");
            if matches!(mode, "result" | "log") {
                let mut updated = self.apps.view.take().unwrap();
                updated.rows.remove(0);
                self.apps.display(updated);
                self.software_progress(Progress::Verifying, cx);
                self.software_progress(
                    Progress::Report(OperationReport {
                        verified: vec![targets[0].title.clone()],
                        issues: vec![t("uninstall.still").replace("{}", &targets[1].title)],
                        skipped: targets[2..].iter().map(|r| r.title.clone()).collect(),
                        ..Default::default()
                    }),
                    cx,
                );
                self.busy = false;
                self.apps.selection.marked.clear();
                self.apps.cancel = None;
                self.apps.progress = None;
                self.status = t("uninstall.report");
            } else if mode == "stop-batch" {
                self.test_batch_stop(window, cx);
            }
            return;
        }
        if mode == "list" || page(mode).is_some() {
            self.apps.adding = mode == "startup";
            return;
        }
        if restore {
            use disksora_uninstall::ops::ItemKind::*;
            let (answer, receiver) = std::sync::mpsc::sync_channel(1);
            let mut items = vec![
                (Path, r"D:\Programs\Alpha Studio".to_string()),
                (
                    Path,
                    r"C:\Users\Example\AppData\Roaming\Alpha Studio".to_string(),
                ),
                (
                    RegistryKey,
                    r"HKCU\Software\Example Labs\Alpha Studio".to_string(),
                ),
                (
                    RegistryValue,
                    r"HKCU\Software\Example Labs → Reader".to_string(),
                ),
                (Service, "Birch Update Service".to_string()),
                (Task, r"\Example Labs\Reader\Check for updates".to_string()),
            ];
            for entry in &targets {
                items.push((Path, format!(r"D:\Apps\{}\Data", entry.title)));
            }
            for i in 0..6 {
                items.push((Path, format!(r"D:\Apps\Birch Reader\Extensions\Module-{i}")));
            }
            let mut picker = RestorePicker {
                items,
                batch_id: "1797857414309716600-49424".into(),
                selected: Default::default(),
                review: mode == "restore-review",
            };
            if mode != "restore-test" {
                picker.selected.extend([1, 2]);
            }
            self.apps.dialog = Some(Dialog {
                title: None,
                rows: vec![],
                text: "Alpha Studio、Birch Reader、Canvas Tools".into(),
                confirming: false,
                picker: Some(picker),
                answer: Some(answer),
            });
            self.busy = true;
            if mode == "restore-test" {
                self.test_restore(receiver, window);
            }
            return;
        }
        let confirming = mode != "details";
        let (answer, receiver) = std::sync::mpsc::sync_channel(1);
        self.apps.dialog = Some(Dialog {
            title: None,
            rows: targets,
            picker: None,
            confirming,
            text: if confirming {
                t("uninstall.confirm").replace("{}", &count.to_string())
            } else {
                "Example Labs\nC:\\Program Files\\Alpha Studio\n1.2.0".into()
            },
            answer: Some(answer),
        });
        if mode == "cancel" {
            self.test_uninstall_cancel(receiver, window, cx);
        }
    }

    fn software_progress(&mut self, event: Progress, cx: &mut Context<Self>) {
        if self.apps.progress.is_none() {
            if !matches!(event, Progress::Shortcut { stage, .. } if (stage as usize) < disksora_uninstall::scan::ShortcutStage::Files as usize)
            {
                self.apps.report = None;
            }
            self.apps.expanded = false;
        }
        let activity = self.apps.progress.get_or_insert_with(|| Activity::new(cx));
        match event {
            Progress::Shortcut { stage, path } => {
                let step = stage as usize;
                activity.lookup = Some(step);
                activity.stage = SHORTCUT_STEPS[step];
                activity.item = path;
                activity.stop = Some("shortcut.stop");
                activity.hint = "shortcut.hint";
            }
            Progress::Updating { name, done, total } => {
                activity.scroll.scroll_to_item(done, ScrollStrategy::Center);
                activity.item = name;
                activity.output.clear();
                activity.position = Some((done, total));
                activity.stage = "updates.installing";
                activity.hint = "updates.hint_install";
                activity.stop = (done + 1 < total).then_some("stop.update");
            }
            Progress::UpdateOutput(text) => activity.output = text,
            Progress::Updated(ok) => activity.outcomes.push(ok),
            Progress::Checking { name, done, total } => {
                activity.scroll.scroll_to_item(done, ScrollStrategy::Center);
                activity.item = name;
                activity.position = Some((done, total));
                activity.stage = "uninstall.check";
                activity.hint = "uninstall.check_hint";
                activity.stop = Some("uninstall.stop");
            }
            Progress::Running { quiet, steam } => {
                activity.stage = if quiet {
                    "uninstall.silent"
                } else {
                    "uninstall.running"
                };
                activity.hint = if quiet {
                    "uninstall.silent_hint"
                } else if steam {
                    "uninstall.steam_hint"
                } else {
                    "uninstall.vendor_hint"
                };
                activity.stop = if steam {
                    Some("uninstall.stop_wait")
                } else if activity
                    .position
                    .is_some_and(|(done, total)| done + 1 < total)
                {
                    Some("stop.uninstall")
                } else {
                    None
                };
            }
            Progress::Verifying | Progress::Scanning | Progress::Moving => {
                activity.lookup = None;
                activity.item.clear();
                activity.position = None;
                activity.stop = None;
                (activity.stage, activity.hint) = match event {
                    Progress::Verifying => ("uninstall.verify", "uninstall.verify_hint"),
                    Progress::Moving => ("uninstall.move", "progress.move"),
                    _ => ("uninstall.scan", "uninstall.scan_hint"),
                };
            }
            Progress::Report(report) => {
                self.apps.report = Some(report);
                return;
            }
        }
        self.status = t(activity.stage);
    }

    pub(crate) fn listen_shortcuts(
        rx: async_channel::Receiver<String>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |weak, cx| {
            while let Ok(path) = rx.recv().await {
                if weak
                    .update_in(cx, |this, window, cx| {
                        window.activate_window();
                        if path.is_empty() {
                            return;
                        }
                        // Opening the installed list is read-only. Finish it before
                        // using the same session for a forwarded Explorer request.
                        if this.apps.loading.is_some_and(|page| page.program())
                            && this.apps.dialog.is_none()
                            && this.apps.pending_shortcut.is_none()
                        {
                            this.apps.pending_shortcut = Some(path);
                            this.status = t("shortcut.queued");
                            cx.notify();
                            return;
                        }
                        if this.running()
                            || this.apps.dialog.is_some()
                            || this.apps.associating()
                            || this.apps.prefs.is_some()
                            || this.sheet.is_some()
                            || this.prompt.is_some()
                        {
                            this.status = t("shortcut.busy");
                            cx.notify();
                            return;
                        }
                        if this.page != Page::Software {
                            this.switch_page(Page::Software, cx, false);
                        }
                        this.start_software("apps", "shortcut", path, None, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn software_launch(&mut self, cx: &mut Context<Self>) {
        use disksora_uninstall::shell::{Launch, launch};
        let args = std::env::args().skip(1).collect::<Vec<_>>();
        let (id, verb, path) = match launch(&args) {
            Some(Launch::Trace(file)) => ("trace", "install", file),
            Some(Launch::UninstallShortcut(file)) => ("apps", "shortcut", file),
            None => {
                let Some(target) = arg("--tool=uninst_").as_deref().and_then(page) else {
                    return;
                };
                if target.id == "associate" {
                    return;
                }
                (target.id, "load", String::new())
            }
        };
        self.page = Page::Software;
        self.start_software(id, verb, path, None, cx);
    }

    pub fn enter_software(&mut self, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        if self.apps.language != i18n::language()
            && let Some(view) = self.apps.view.as_mut()
        {
            let session = self.apps.session.lock();
            view.rows = session.rows(view.page, view.days.unwrap_or_default());
            view.empty = match view.page.id {
                "leftovers" if session.has_review() => t("review.none"),
                "updates" if session.has_updates_report() => t("updates.none"),
                _ => view.page.label("empty"),
            };
            if let Some(key) = self.apps.idle_key {
                view.status = t(key);
            }
            self.apps.language = i18n::language();
            self.apps.selection.filter("", &view.rows);
            self.apps.search = None;
        }
        if let Some(v) = &self.apps.view {
            self.status = v.status.clone();
        } else {
            self.software_action("apps", "load", cx);
        }
    }

    pub fn software_action(&mut self, id: &str, verb: &'static str, cx: &mut Context<Self>) {
        self.start_software(id, verb, String::new(), None, cx);
    }

    pub fn software_details(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.apps.selection.visible.binary_search(&index).is_ok() {
            self.start_software(self.apps.id(), "details", String::new(), Some(index), cx);
        }
    }

    fn start_software(
        &mut self,
        id: &str,
        verb: &'static str,
        launch_path: String,
        single: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        #[cfg(debug_assertions)]
        if flag("--portable") && arg("--ui-software-demo=").is_some() {
            return;
        }
        let Some(target) = page(id) else { return };
        if self.page != Page::Software || self.running() || self.apps.prefs.is_some() {
            return;
        }
        let panel = &self.apps;
        if panel.associating()
            && (target.id != "associate" || !matches!(verb, "save-record" | "discard" | "details"))
        {
            self.status = t("trace.finish");
            cx.notify();
            return;
        }
        let loading = matches!(verb, "load" | "shortcut" | "recheck") || !launch_path.is_empty();
        if !loading && panel.id() != target.id {
            return;
        }
        if verb == "expire"
            && panel
                .view
                .as_ref()
                .is_none_or(|v| panel.selection.visible.len() != v.rows.len())
        {
            return;
        }
        let input = |i: usize| {
            panel
                .inputs
                .get(i)
                .map(|f| f.read(cx).value().to_string())
                .unwrap_or_default()
        };
        let indices = if loading {
            vec![]
        } else if let Some(index) = single {
            vec![index]
        } else {
            panel.selection.marked.iter().copied().collect()
        };
        let (tx, rx) = async_channel::unbounded();
        let sender = tx.clone();
        let ask = move |title, rows, text, confirming| {
            let (answer, wait) = std::sync::mpsc::sync_channel(1);
            sender
                .try_send(Event::Dialog(Dialog {
                    title,
                    rows,
                    text,
                    picker: None,
                    confirming,
                    answer: Some(answer),
                }))
                .is_ok()
                && matches!(wait.recv(), Ok(Reply::Confirm))
        };
        let prompt = ask.clone();
        let request = Request {
            prompt: Some(Box::new(move |title, text, kind| {
                let confirming = !matches!(kind, PromptKind::Message);
                prompt(
                    Some((title.to_owned(), kind)),
                    vec![],
                    text.to_owned(),
                    confirming,
                )
            })),
            dialog: Box::new(move |rows, text, confirming| ask(None, rows, text, confirming)),
            page: target,
            action: verb.into(),
            indices,
            launch_path,
            quiet: panel.quiet,
            scan_after: !panel.skip_scan,
            manual: panel.manual,
            main_index: if loading { None } else { panel.primary },
            custom_name: if id == "associate" {
                input(0)
            } else {
                String::new()
            },
            days: if id == "quarantine" {
                input(0)
            } else {
                String::new()
            },
            startup_target: panel.target,
            startup_name: if id == "startup" {
                input(0)
            } else {
                String::new()
            },
            startup_args: input(1),
        };
        let session = panel.session.clone();
        self.apps.shortcut_active = verb == "shortcut";
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = match verb {
            "install" | "append" => Some("stop.trace"),
            "uninstall" => Some("stop.uninstall"),
            "shortcut" => Some("shortcut.stop"),
            "upgrade" => Some("stop.update"),
            _ => None,
        };
        let cancel_requested = cancel.clone();
        self.apps.cancel = stop.map(|key| (cancel.clone(), key));
        let old = std::mem::replace(
            &mut self.status,
            t(match (verb, target.id) {
                ("install" | "append", _) => "progress.trace",
                ("uninstall", _) => "progress.uninstall",
                ("shortcut", _) => "shortcut.resolve",
                ("quarantine", _) => "progress.move",
                ("force", _) => "progress.force",
                ("refresh", "updates") => "progress.update",
                ("refresh", "leftovers") => "progress.scan",
                ("load" | "refresh" | "recheck", _) => self.apps.begin_list_load(target),
                _ => "busy",
            }),
        );
        self.busy = true;
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut session = session.lock();
                if verb == "details"
                    && target.id == "quarantine"
                    && let Some(index) = single
                {
                    return session.review_batch(index, |text, batch_id, items| {
                        let (answer, wait) = std::sync::mpsc::sync_channel(1);
                        let picker = RestorePicker {
                            batch_id,
                            items,
                            selected: Default::default(),
                            review: false,
                        };
                        tx.try_send(Event::Dialog(Dialog {
                            title: None,
                            rows: Vec::new(),
                            text,
                            confirming: false,
                            picker: Some(picker),
                            answer: Some(answer),
                        }))
                        .ok()?;
                        match wait.recv().ok()? {
                            Reply::Restore(indices) => Some(indices),
                            _ => None,
                        }
                    });
                }
                session.run_with_progress(request, &cancel, &|progress| {
                    let _ = tx.try_send(Event::Progress(progress));
                })
            }))
            .unwrap_or_else(|_| Err(std::io::Error::other(t("aborted"))));
            let _ = tx.try_send(Event::Finished(result));
        });
        cx.spawn(async move |weak, cx| {
            while let Ok(event) = rx.recv().await {
                if weak
                    .update(cx, |this, cx| {
                        match event {
                            Event::Progress(progress) => this.software_progress(progress, cx),
                            Event::Dialog(dialog) => {
                                if verb == "shortcut" {
                                    this.apps.progress = None;
                                    this.apps.expanded = false;
                                }
                                this.status = if verb == "shortcut" {
                                    dialog.title.as_ref().map_or_else(
                                        || t("uninstall.title"),
                                        |(title, _)| title.clone(),
                                    )
                                } else {
                                    old.clone()
                                };
                                this.apps.dialog = Some(dialog);
                            }
                            Event::Finished(result) => {
                                this.apps.loading = None;
                                this.apps.shortcut_active = false;
                                this.busy = false;
                                if this.apps.progress.take().is_some() || this.apps.report.is_none()
                                {
                                    this.apps.expanded = false;
                                }
                                this.apps.cancel = None;
                                this.apps.dialog = None;
                                match result {
                                    Ok(Some(view)) => {
                                        if matches!(
                                            verb,
                                            "load"
                                                | "refresh"
                                                | "recheck"
                                                | "details"
                                                | "restore"
                                                | "purge"
                                                | "expire"
                                                | "force"
                                                | "review-record"
                                        ) {
                                            this.apps.expanded = false;
                                            this.apps.report = None;
                                        }
                                        if verb == "shortcut" && view.shortcut_review {
                                            this.apps.report = None;
                                        }
                                        this.status = view.status.clone();
                                        this.apps.display(view);
                                        this.scroll = UniformListScrollHandle::new();
                                        if verb == "recheck"
                                            && let Some(&i) = this.apps.selection.marked.first()
                                        {
                                            this.scroll.scroll_to_item(i, ScrollStrategy::Center);
                                        }
                                    }
                                    Ok(None)
                                        if verb == "shortcut"
                                            && cancel_requested
                                                .load(std::sync::atomic::Ordering::Relaxed) =>
                                    {
                                        this.status = t("shortcut.cancelled")
                                    }
                                    Ok(None) => this.status = old.clone(),
                                    Err(e) => {
                                        this.status = if target.id == "quarantine" && verb == "load"
                                        {
                                            format!("{}\n{e}", i18n::t("prefs.quarantine_access"))
                                        } else {
                                            e.to_string()
                                        };
                                        this.apps.dialog =
                                            Some(Dialog::notice(t("failed"), this.status.clone()));
                                    }
                                }
                                if let Some(path) = this.apps.pending_shortcut.take()
                                    && this.apps.dialog.is_none()
                                {
                                    this.start_software("apps", "shortcut", path, None, cx);
                                } else if verb == "shortcut"
                                    && this.apps.view.is_none()
                                    && this.apps.dialog.is_none()
                                {
                                    this.enter_software(cx);
                                }
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::Panel;
    use disksora_software::{Entry, View, page};

    fn view(id: &str) -> View {
        View {
            page: page(id).unwrap(),
            rows: ["Alpha", "Beta"]
                .into_iter()
                .map(|name| Entry {
                    title: name.into(),
                    ..Default::default()
                })
                .collect(),
            status: String::new(),
            empty: String::new(),
            days: None,
            shortcut_review: false,
            custom_name: None,
        }
    }

    #[test]
    fn loading_hides_stale_rows_but_preserves_the_same_list_on_refresh() {
        let mut panel = Panel::default();
        let apps = page("apps").unwrap();
        assert_eq!(panel.begin_list_load(apps), "loading.apps");
        assert!(panel.show_placeholders());
        panel.display(view("apps"));
        assert_eq!(panel.begin_list_load(apps), "loading.refresh");
        assert!(!panel.show_placeholders());
        assert_eq!(
            panel.begin_list_load(page("startup").unwrap()),
            "loading.startup"
        );
        assert!(panel.show_placeholders());
        panel.loading = None;
        assert!(!panel.show_placeholders());
        assert_eq!(panel.id(), "apps");
        panel.view.as_mut().unwrap().rows.clear();
        panel.begin_list_load(apps);
        assert!(panel.show_placeholders());
    }

    #[test]
    fn refreshing_or_switching_clears_old_selections_and_quiet_mode() {
        let mut panel = Panel::default();
        panel.display(view("apps"));
        panel.filter("beta");
        assert_eq!(panel.selection.toggle(0), Some(1));
        panel.quiet = true;
        panel.display(view("apps"));
        assert_eq!(panel.selection.visible, [0, 1]);
        assert!(panel.selection.marked.is_empty());
        assert!(!panel.quiet);
        panel.selection.toggle(0);
        panel.display(view("quarantine"));
        assert!(panel.selection.marked.is_empty());
    }

    #[test]
    fn trace_association_is_the_only_cross_search_selection() {
        let mut panel = Panel::default();
        for id in [
            "apps",
            "updates",
            "leftovers",
            "startup",
            "quarantine",
            "associate",
        ] {
            panel.display(view(id));
            panel.selection.toggle(0);
            panel.filter("beta");
            assert_eq!(panel.selection.marked.contains(&0), id == "associate");
        }
    }
}
