use super::*;
use crate::space_menu;
use component::input::InputState;
use std::sync::Arc;
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Target {
    File,
    Directory,
    Group,
    Result,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Command {
    Run(&'static str),
    Explorer,
    Branch(i32),
    Native(i32),
    Notice,
}
use Command::*;
#[derive(Clone)]
pub(super) struct Entry {
    pub action: Command,
    pub label: String,
    pub access: String,
    pub hint: String,
    pub symbol: String,
    pub divider: bool,
    pub enabled: bool,
    pub checked: bool,
    pub image: Option<Arc<RenderImage>>,
}
impl Entry {
    pub fn new(action: Command, key: &str, symbol: &str, key_hint: &str) -> Self {
        let mut label = t(key).trim_end_matches(['…', '.']).to_string();
        if key == "menu.choose_app" {
            label.push('…')
        }
        if !key_hint.is_empty() {
            label.push_str(&format!("({key_hint})"))
        }
        Self {
            action,
            label,
            access: key_hint.to_lowercase(),
            symbol: symbol.to_owned(),
            hint: String::new(),
            divider: false,
            enabled: action != Notice,
            checked: false,
            image: None,
        }
    }
    fn group(mut self) -> Self {
        self.divider = true;
        self
    }
    fn hint(mut self, text: &str) -> Self {
        self.hint = text.into();
        self
    }
    fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    fn branch(&self) -> bool {
        matches!(self.action, Branch(_) | Explorer)
    }
}
fn commands(path: &Path, target: Target, locked: bool) -> Vec<Entry> {
    let e = Entry::new;
    if target == Target::Group {
        return vec![
            e(Run("space.open"), "label.ctx_open", "open", "O").hint("Enter"),
            e(
                Run("label.ctx_copy_full"),
                "space.copy_folder",
                "copy-path",
                "A",
            ),
        ];
    }
    if target == Target::Result {
        return [
            "label.ctx_open",
            "label.ctx_open_parent",
            "label.ctx_remove",
            "label.ctx_remove_folder",
            "label.ctx_check_folder",
            "btn.rename",
            "label.ctx_copy_name",
            "label.ctx_copy_parent",
            "label.ctx_copy_full",
            "label.ctx_exclude",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, key)| {
            let mut entry = e(Run(key), key, "", "").enabled(!locked || key != "btn.rename");
            entry.divider = matches!(i, 2 | 6 | 9);
            entry
        })
        .collect();
    }
    let name = space_menu::archive_name(path, target == Target::Directory);
    let short = if name.chars().count() > 24 {
        format!("{}…", name.chars().take(23).collect::<String>())
    } else {
        name
    };
    let mut archive = e(Run("menu.zip"), "menu.zip", "archive", "P")
        .group()
        .enabled(path.file_name().is_some());
    archive.label = format!("{}(P)", i18n::tf("menu.zip", &[("name", &short)]));
    vec![
        e(Run("menu.cut"), "menu.cut", "cut", "").enabled(!locked && cfg!(windows)),
        e(Run("menu.copy"), "menu.copy", "copy", "").enabled(cfg!(windows)),
        e(Run("btn.rename"), "btn.rename", "rename", "").enabled(!locked),
        e(Run("menu.delete"), "menu.delete", "delete-item", "").enabled(!locked),
        e(Run("space.open"), "space.open", "open", "O")
            .hint("Enter")
            .group(),
        e(Run("btn.permanent"), "menu.permanent", "delete-item", "")
            .hint("Shift+Del")
            .enabled(!locked),
        archive,
        e(Run("menu.move"), "menu.move", "move", "F").enabled(!locked),
        e(Branch(-1), "space.open_with", "applications", "H")
            .group()
            .enabled(target == Target::File && cfg!(windows)),
        e(
            Run("menu.add_favorite"),
            "menu.add_favorite",
            "favorite",
            "Q",
        ),
        e(Run("menu.add_shelf"), "menu.add_shelf", "shelf", "L").hint("Ctrl+Shift+A"),
        e(
            Run("label.ctx_copy_full"),
            "label.ctx_copy",
            "copy-path",
            "A",
        ),
        e(
            Explorer,
            if cfg!(windows) {
                "menu.explorer"
            } else {
                "menu.reveal"
            },
            "reveal-menu",
            "X",
        ),
        e(
            Run("space.properties"),
            "space.properties",
            "properties",
            "R",
        )
        .hint("Alt+Enter")
        .enabled(cfg!(windows)),
        e(Branch(0), "space.shell_more", "more", "I")
            .group()
            .enabled(!locked && cfg!(windows)),
    ]
}
fn explorer(path: &Path) -> Vec<Entry> {
    let mut rows = Vec::new();
    if cfg!(windows) {
        rows.push(Entry::new(
            Run("menu.reveal"),
            "menu.reveal_item",
            "reveal",
            "",
        ))
    }
    if path.parent().is_some() {
        rows.push(Entry::new(
            Run("label.ctx_open_parent"),
            "label.ctx_open_parent",
            "parent",
            "",
        ))
    }
    rows.push(
        Entry::new(
            Run("label.ctx_copy_name"),
            "space.copy_name",
            "copy-name",
            "",
        )
        .group(),
    );
    if path.parent().is_some() {
        rows.push(Entry::new(
            Run("label.ctx_copy_parent"),
            "label.ctx_copy_parent",
            "copy-parent",
            "",
        ))
    }
    rows
}

pub(super) struct Pane {
    entries: Vec<Entry>,
    active: Option<usize>,
    scroll: ScrollHandle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    top: bool,
    result: bool,
    offsets: Vec<f32>,
    pub source: Option<i32>,
}
impl Pane {
    fn new(
        entries: Vec<Entry>,
        at: (f32, f32),
        size: (f32, f32),
        target: Option<Target>,
        parents: &[Pane],
    ) -> Self {
        let top = matches!(target, Some(Target::Directory | Target::File));
        let result = target == Some(Target::Result);
        let mut w: f32 = if top {
            286.
        } else if result {
            248.
        } else {
            240.
        };
        let mut h: f32 = if top {
            51.
        } else if result {
            24.
        } else {
            0.
        };
        let mut offsets = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            if top && i < 4 {
                offsets.push(0.);
                continue;
            }
            if e.divider {
                h += 9.
            }
            offsets.push(h);
            h += if result { 34. } else { 30. };
            let width: f32 = e
                .label
                .chars()
                .map(|ch| if ch.is_ascii() { 7.4 } else { 14. })
                .sum();
            w = w.max(width + if e.branch() { 68. } else { 54. } + e.hint.len() as f32 * 6.);
        }
        w = w.min(410.).min(size.0 - 16.);
        h = (h + if result { 16. } else { 8. }).min(size.1 - 16.);
        let (mut x, mut y) = at;
        if let Some(parent) = parents.last() {
            let right = parent.x + parent.w - 2.;
            let left = parent.x - w + 2.;
            let opening_left = parents.iter().rev().nth(1).is_some_and(|p| p.x > parent.x);
            x = if left >= 8. && (opening_left || right + w > size.0 - 8.) {
                left
            } else {
                right
            };
            y = parent.y
                + parent.offsets[parent.active.unwrap()]
                + f32::from(parent.scroll.offset().y);
        }
        Self {
            entries,
            active: None,
            top,
            result,
            x: x.min(size.0 - w - 8.).max(8.),
            y: y.min(size.1 - h - 8.).max(8.),
            w,
            h,
            offsets,
            scroll: ScrollHandle::new(),
            source: None,
        }
    }
}

pub(crate) struct Popup {
    items: Vec<(PathBuf, Target)>,
    path: PathBuf,
    target: Target,
    pub(super) panes: Vec<Pane>,
    size: (f32, f32),
    hover: Option<(usize, usize, Task<()>)>,
    _blur: Subscription,
    _resize: Subscription,
    #[cfg(windows)]
    pub(super) shell: Option<shell_popup::Shell>,
}
impl Popup {
    pub(super) fn push(&mut self, entries: Vec<Entry>, source: Option<i32>) {
        let mut pane = Pane::new(entries, (0., 0.), self.size, None, &self.panes);
        pane.source = source;
        self.panes.push(pane)
    }
    fn pick(&mut self, depth: usize, index: usize, click: bool) -> Option<Command> {
        self.hover = None;
        let pane = self.panes.get_mut(depth)?;
        let entry = pane.entries.get(index)?;
        let action = entry.action;
        let enabled = entry.enabled;
        let same = pane.active == Some(index) && entry.branch();
        pane.active = Some(index);
        if same && self.panes.len() > depth + 1 {
            return None;
        }
        self.panes.truncate(depth + 1);
        if !enabled {
            return None;
        }
        match action {
            Explorer => self.push(explorer(&self.path), None),
            #[cfg(windows)]
            Branch(token) => {
                let rows = self.shell.as_mut()?.rows(token);
                self.push(rows, Some(token))
            }
            Run(_) | Native(_) if click => return Some(action),
            _ => {}
        }
        None
    }
}

impl Desktop {
    pub(super) fn open_demo_menu(
        &mut self,
        k: ToolKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = if k == DiskUsage {
            self.disk.as_ref().and_then(|d| {
                d.rows
                    .iter()
                    .find(|r| d.node(r.0).folder.is_none())
                    .or_else(|| d.rows.iter().find(|r| r.0 != d.focus))
                    .map(|r| d.path(r.0))
            })
        } else {
            self.results
                .get(&k)
                .and_then(|r| (0..r.rows.len()).find_map(|i| r.entry(i).map(|e| e.path.to_owned())))
        };
        if let Some(path) = path {
            if k == DiskUsage {
                self.selected = self
                    .disk
                    .as_ref()
                    .and_then(|d| d.tree.subtree(d.focus, &path));
                self.group_selected = false;
            } else if let Some(r) = self.results.get(&k) {
                self.selected =
                    (0..r.rows.len()).find(|&i| r.entry(i).is_some_and(|e| e.path == path));
            }
            let dir = path.is_dir();
            self.menu(
                path,
                if k != DiskUsage {
                    Target::Result
                } else if dir {
                    Target::Directory
                } else {
                    Target::File
                },
                point(
                    window.viewport_size().width - px(28.),
                    window.viewport_size().height - px(32.),
                ),
                window,
                cx,
            )
        }
    }
    pub(crate) fn menu(
        &mut self,
        path: PathBuf,
        target: Target,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.running() {
            return;
        }
        self.show_items(vec![(path, target)], at, window, cx)
    }
    fn tree_items(&self) -> Vec<(PathBuf, Target)> {
        let Some(d) = &self.disk else { return vec![] };
        if d.is_live() {
            return vec![];
        }
        let mut items: Vec<_> = d
            .picked
            .iter()
            .map(|&id| {
                (
                    d.path(id),
                    if d.node(id).folder.is_some() {
                        Target::Directory
                    } else {
                        Target::File
                    },
                )
            })
            .collect();
        items.sort_by(|a, b| a.0.cmp(&b.0));
        items
    }
    pub(in crate::ui) fn tree_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.running() {
            self.show_items(self.tree_items(), at, window, cx);
        }
    }
    pub(in crate::ui) fn tree_delete(&mut self, permanent: bool, cx: &mut Context<Self>) {
        let items = self.tree_items();
        if self.running() || items.is_empty() {
            return;
        }
        if items.iter().any(|(path, _)| self.menu_locked(path)) {
            self.status = t("space.open_blocked");
        } else {
            self.prompt = Some(Prompt::delete(items, permanent));
        }
        cx.notify();
    }
    fn show_items(
        &mut self,
        items: Vec<(PathBuf, Target)>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((path, target)) = items.first().cloned() else {
            return;
        };
        let many = items.len() > 1;
        let locked = items.iter().any(|(p, _)| self.menu_locked(p));
        let size = window.viewport_size();
        let size = (size.width.into(), size.height.into());
        let mut entries = commands(&path, target, locked);
        if many {
            entries.retain(|e| {
                matches!(
                    e.action,
                    Run("menu.copy"
                        | "menu.cut"
                        | "menu.delete"
                        | "btn.permanent"
                        | "menu.add_favorite"
                        | "menu.add_shelf"
                        | "label.ctx_copy_full")
                )
            });
        }
        let root = Pane::new(
            entries,
            (at.x.into(), at.y.into()),
            size,
            (!many).then_some(target),
            &[],
        );
        let blur = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.popup = None;
                cx.notify()
            }
        });
        #[cfg(windows)]
        let shell = (!many && matches!(target, Target::File | Target::Directory))
            .then(|| shell_popup::Shell::start(&path, cx));
        self.keyboard.focus(window, cx);
        self.popup =
            Some(Popup {
                items,
                path,
                target,
                panes: vec![root],
                size,
                hover: None,
                _blur: blur,
                _resize: cx.observe_window_bounds(window, |this, window, cx| {
                    let bounds = window.viewport_size();
                    if this.popup.as_ref().is_some_and(|popup| {
                        popup.size != (bounds.width.into(), bounds.height.into())
                    }) {
                        this.popup = None;
                        cx.notify()
                    }
                }),
                #[cfg(windows)]
                shell,
            });
        cx.notify();
    }
    fn menu_pick(
        &mut self,
        depth: usize,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = &mut self.popup else { return };
        let action = menu.pick(depth, index, true);
        cx.notify();
        let Some(action) = action else { return };
        let menu = self.popup.take().unwrap();
        match action {
            #[cfg(windows)]
            Native(token) => {
                if let Some(shell) = &menu.shell {
                    shell.invoke(token)
                }
            }
            Run(key @ ("menu.delete" | "btn.permanent")) => {
                self.prompt = Some(Prompt::delete(menu.items, key == "btn.permanent"));
            }
            Run(key @ ("btn.rename" | "menu.move")) => {
                let input = Some({
                    let initial = if key == "menu.move" {
                        t("menu.new_folder")
                    } else {
                        menu.path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    };
                    let input = cx.new(|cx| InputState::new(window, cx).default_value(initial));
                    input.update(cx, |s, cx| {
                        s.focus(window, cx);
                        s.select_all(window, cx)
                    });
                    input
                });
                self.prompt = Some(Prompt {
                    items: menu.items,
                    key,
                    input,
                    permanent: false,
                    second: false,
                    invalid: false,
                });
            }
            Run(key) if menu.items.len() > 1 => self.batch_action(menu.items, key, cx),
            Run(key) => self.context_action(menu.path, menu.target, key, String::new(), cx),
            _ => {}
        }
    }
    pub(in crate::ui) fn menu_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = &mut self.popup else { return };
        cx.stop_propagation();
        menu.hover = None;
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let depth = menu.panes.len() - 1;
        let pane = &mut menu.panes[depth];
        match key {
            "escape" | "left" => {
                if depth == 0 {
                    self.popup = None
                } else {
                    menu.panes.pop();
                }
                cx.notify();
                return;
            }
            "up" | "down" => {
                let n = pane.entries.len();
                let down = key == "down";
                let from = pane.active.unwrap_or(if down { n - 1 } else { 0 });
                for step in 1..=n {
                    let i = if down {
                        (from + step) % n
                    } else {
                        (from + n - step) % n
                    };
                    if pane.entries[i].enabled {
                        pane.active = Some(i);
                        let y = pane.offsets[i];
                        let current = -f32::from(pane.scroll.offset().y);
                        pane.scroll.set_offset(point(
                            px(0.),
                            -px(current.min(y).max(y + 40. - pane.h).max(0.)),
                        ));
                        break;
                    }
                }
                cx.notify();
                return;
            }
            _ => {}
        }
        let shortcut = match key {
            "enter" if mods.alt => Some("space.properties"),
            "a" if mods.control && mods.shift => Some("menu.add_shelf"),
            "x" if mods.control => Some("menu.cut"),
            "c" if mods.control => Some("menu.copy"),
            "delete" if mods.shift => Some("btn.permanent"),
            "delete" => Some("menu.delete"),
            "f2" => Some("btn.rename"),
            "enter" if depth == 0 && pane.active.is_none() => {
                Some(if menu.target == Target::Result {
                    "label.ctx_open"
                } else {
                    "space.open"
                })
            }
            _ => None,
        };
        let (depth, index) = if let Some(key) = shortcut {
            (
                0,
                menu.panes[0]
                    .entries
                    .iter()
                    .position(|e| e.action == Run(key) && e.enabled),
            )
        } else if matches!(key, "enter" | "right") {
            (
                depth,
                pane.active
                    .filter(|&i| key == "enter" || pane.entries[i].branch()),
            )
        } else {
            (
                depth,
                pane.entries.iter().position(|e| {
                    e.enabled && !e.access.is_empty() && e.access.eq_ignore_ascii_case(key)
                }),
            )
        };
        if let Some(index) = index {
            self.menu_pick(depth, index, window, cx)
        }
    }
    fn hover_entry(&mut self, depth: usize, index: usize, cx: &mut Context<Self>) {
        let Some(menu) = self.popup.as_mut() else {
            return;
        };
        if depth >= menu.panes.len() || index >= menu.panes[depth].entries.len() {
            return;
        }
        menu.hover = None;
        if menu.panes[depth].active == Some(index)
            && (!menu.panes[depth].entries[index].branch() || menu.panes.len() > depth + 1)
        {
            return;
        }
        menu.hover = Some((
            depth,
            index,
            cx.spawn(async move |weak, cx| {
                async_io::Timer::after(std::time::Duration::from_millis(155)).await;
                let _ = weak.update(cx, |this, cx| {
                    if let Some(menu) = this.popup.as_mut() {
                        menu.pick(depth, index, false);
                        cx.notify();
                    }
                });
            }),
        ));
    }
    pub(super) fn popup_view(
        &self,
        menu: &Popup,
        dark: bool,
        c: Colors,
        cx: &Context<Self>,
    ) -> Div {
        let pick = |light, night| Hsla::from(rgb(if dark { night } else { light }));
        let ink = pick(0x1b1b1b, 0xf3f5f8);
        let muted = pick(0x696969, 0xbec5d0);
        let hover = pick(0xf1f1f1, 0x3a4350);
        let mut overlay = div()
            .absolute()
            .inset_0()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                        this.popup = None;
                        cx.stop_propagation();
                        cx.notify()
                    })),
            );
        for (depth, pane) in menu.panes.iter().enumerate() {
            let mut list = col()
                .size_full()
                .id(("popup-list", depth))
                .overflow_y_scroll()
                .track_scroll(&pane.scroll);
            if pane.result {
                list = list.child(
                    div()
                        .flex_none()
                        .h(px(24.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.muted)
                        .child(t("label.ctx_title")),
                )
            }
            let mut strip = row().flex_none().gap_0().h(px(51.));
            for (i, entry) in pane.entries.iter().enumerate() {
                let top = pane.top && i < 4;
                if entry.divider {
                    list = list.child(
                        div()
                            .h(px(1.))
                            .my(px(4.))
                            .mx(px(5.))
                            .flex_none()
                            .bg(pick(0xe8e8e8, 0x424a56)),
                    )
                }
                let mut item = if top {
                    col()
                        .flex_1()
                        .h_full()
                        .items_center()
                        .justify_center()
                        .gap(px(2.))
                        .text_size(px(12.))
                } else {
                    row()
                        .w_full()
                        .px(px(8.))
                        .flex_none()
                        .h(px(if pane.result { 34. } else { 30. }))
                        .text_size(px(14.))
                };
                if !pane.result {
                    let mut symbol = div().size(px(16.)).flex_none();
                    if let Some(pic) = &entry.image {
                        symbol = symbol.child(img(pic.clone()).size_full())
                    } else if entry.checked {
                        symbol = symbol.child(icon("check", ink))
                    } else if !entry.symbol.is_empty() {
                        symbol = symbol.child(
                            svg()
                                .path(format!("menu/{}.svg", entry.symbol))
                                .size_full()
                                .text_color(if top { ink } else { pick(0x4d4d4d, 0xd6dae2) }),
                        )
                    }
                    item = item.child(symbol);
                }
                let label = entry.label.clone();
                if top {
                    item = item.child(div().max_w_full().truncate().child(label))
                } else {
                    item = item.child(grow().child(label));
                    if entry.branch() {
                        item = item.child(icon("chevron-right", muted))
                    } else if !entry.hint.is_empty() {
                        item = item.child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .text_color(muted)
                                .child(entry.hint.clone()),
                        )
                    }
                }
                let item = item
                    .id((SharedString::from(format!("popup-{depth}")), i))
                    .rounded(px(7.))
                    .when(
                        matches!(entry.action, Run("label.ctx_exclude" | "btn.permanent")),
                        |d| d.text_color(rgb(0xd54b49)),
                    )
                    .when(!entry.enabled, |d| d.opacity(0.48))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over {
                            this.hover_entry(depth, i, cx)
                        } else if let Some(menu) = &mut this.popup
                            && menu
                                .hover
                                .as_ref()
                                .is_some_and(|(d, n, _)| (*d, *n) == (depth, i))
                        {
                            menu.hover = None
                        }
                    }))
                    .when(entry.enabled, |d| {
                        d.when(pane.active == Some(i), |d| d.bg(hover))
                            .hover(move |d| d.bg(hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.menu_pick(depth, i, window, cx)
                            }))
                    });
                if top {
                    strip = strip.child(item);
                    if i == 3 {
                        list = list.child(std::mem::replace(&mut strip, row()))
                    }
                } else {
                    list = list.child(item)
                }
            }
            overlay = overlay.child(
                div()
                    .absolute()
                    .occlude()
                    .left(px(pane.x))
                    .top(px(pane.y))
                    .w(px(pane.w))
                    .h(px(pane.h))
                    .rounded(px(12.))
                    .shadow_lg()
                    .border_1()
                    .border_color(pick(0xdadada, 0x464e5b))
                    .bg(pick(0xffffff, 0x252b35))
                    .text_color(ink)
                    .p(px(if pane.result { 7. } else { 3. }))
                    .child(list),
            );
        }
        overlay
    }
}

pub(crate) struct Prompt {
    items: Vec<(PathBuf, Target)>,
    key: &'static str,
    input: Option<Entity<InputState>>,
    permanent: bool,
    second: bool,
    invalid: bool,
}
impl Prompt {
    fn delete(items: Vec<(PathBuf, Target)>, permanent: bool) -> Self {
        Self {
            items,
            key: "menu.delete",
            input: None,
            permanent,
            second: permanent,
            invalid: false,
        }
    }
}
impl Desktop {
    pub(in crate::ui) fn accept_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut prompt) = self.prompt.take() else {
            return;
        };
        let mut data = String::new();
        if let Some(input) = &prompt.input {
            data = input.read(cx).value().to_string();
            if !space_menu::valid_name(&data) {
                prompt.invalid = true;
                self.prompt = Some(prompt);
                cx.notify();
                return;
            }
        } else if prompt.permanent && !prompt.second {
            prompt.second = true;
            self.prompt = Some(prompt);
            cx.notify();
            return;
        }
        self.keyboard.focus(window, cx);
        if prompt.input.is_none() {
            self.batch_action(
                prompt.items,
                if prompt.second {
                    "btn.permanent"
                } else {
                    "menu.delete"
                },
                cx,
            );
        } else if let Some((path, target)) = prompt.items.into_iter().next() {
            self.context_action(path, target, prompt.key, data, cx)
        }
    }
    pub(super) fn prompt_dialog(&self, prompt: &Prompt, c: Colors, cx: &Context<Self>) -> Div {
        let mut body = col()
            .w(px(470.))
            .p_5()
            .rounded_lg()
            .gap_3()
            .shadow_lg()
            .bg(c.bg)
            .border_1()
            .border_color(c.border)
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(if prompt.second {
                        "label.confirm_perm_title"
                    } else {
                        prompt.key
                    })),
            )
            .when(prompt.items.len() > 1, |body| {
                body.child(i18n::tf(
                    "menu.selection",
                    &[("n", &prompt.items.len().to_string())],
                ))
            })
            .child(
                col()
                    .id("confirmed-paths")
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .text_color(c.muted)
                    .children(
                        prompt
                            .items
                            .iter()
                            .map(|(path, _)| div().flex_none().child(path.display().to_string())),
                    ),
            );
        if let Some(input) = &prompt.input {
            body = body.child(Input::new(input)).when(prompt.invalid, |d| {
                d.child(div().text_color(rgb(0xdd4747)).child(t("menu.invalid")))
            })
        } else if prompt.second {
            body = body.child(
                div()
                    .text_color(rgb(0xdd4747))
                    .child(t("menu.permanent_warning")),
            )
        } else {
            body = body.child(
                row().child(grow().child(t("btn.trash"))).child(
                    component::checkbox::Checkbox::new("permanent")
                        .checked(prompt.permanent)
                        .label(t("btn.permanent"))
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            if let Some(p) = &mut this.prompt {
                                p.permanent = *on;
                                cx.notify()
                            }
                        })),
                ),
            );
        }
        let accept = if prompt.second {
            "btn.confirm_perm"
        } else if prompt.input.is_some() {
            prompt.key
        } else {
            "btn.confirm"
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(black().opacity(0.22))
            .flex()
            .items_center()
            .justify_center()
            .child(
                body.child(
                    row()
                        .justify_end()
                        .child(
                            button("cancel-name")
                                .label(t("btn.cancel"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.prompt = None;
                                    this.keyboard.focus(window, cx);
                                    cx.notify()
                                })),
                        )
                        .child(
                            button("apply-name")
                                .label(t(accept))
                                .when(prompt.permanent, |b| b.text_color(rgb(0xd13c39)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.accept_prompt(window, cx)
                                })),
                        ),
                ),
            )
    }
}

#[cfg(debug_assertions)]
mod input_test;
#[cfg(test)]
mod tests;
